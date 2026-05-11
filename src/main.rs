//! Better Mouse Keys - Smooth, configurable mouse control via keyboard
//!
//! Features:
//! - Smooth interpolated movement (no jerky pixel-by-pixel)
//! - Multi-key direction combining for any angle
//! - Configurable speed with Shift (fast), Ctrl (slow) modifiers
//! - All keys configurable via JSON config file

mod config;
mod input;
mod movement;
mod tray;

use crate::config::{key_name_to_vk, Config};
use crate::input::{
    collect_bound_keys, collect_action_keys, set_bound_keys, set_action_keys, set_mode_enabled, uninstall_hook,
    InputEvent, MouseButton,
};
use crate::movement::MovementState;
use crate::tray::{create_tray, update_tray_state, TrayAction};
use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::sync::mpsc as std_mpsc;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
};

/// Application state (shared between threads)
struct AppState {
    config: Config,
    enabled: bool,
    movement: MovementState,
    is_dragging: bool,
    last_update: Instant,
    // Track which mouse buttons are held via keyboard
    left_held: bool,
    right_held: bool,
    middle_held: bool,
}

impl AppState {
    fn new(config: Config) -> Self {
        Self {
            enabled: config.start_enabled,
            config,
            movement: MovementState::new(),
            is_dragging: false,
            last_update: Instant::now(),
            left_held: false,
            right_held: false,
            middle_held: false,
        }
    }

    fn reload_config(&mut self) -> Result<()> {
        self.config = Config::load()?;
        log::info!("Config reloaded");
        Ok(())
    }
}

fn main() -> Result<()> {
    // Initialize logging
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    log::info!("Better Mouse Keys starting...");

    // Load config
    let config = Config::load()?;
    log::info!("Config loaded from {:?}", Config::config_path()?);

    // Set up bound keys for the hook
    let bound_keys = collect_bound_keys(&config);
    let action_keys = collect_action_keys(&config);
    log::info!("Bound {} keys, {} action keys", bound_keys.len(), action_keys.len());
    
    // Log click key mappings for debugging
    log::info!("Click key bindings:");
    log::info!("  left_click: '{}' -> {:?}", config.keys.left_click, key_name_to_vk(&config.keys.left_click));
    log::info!("  right_click: '{}' -> {:?}", config.keys.right_click, key_name_to_vk(&config.keys.right_click));
    log::info!("  drag_toggle: '{}' -> {:?}", config.keys.drag_toggle, key_name_to_vk(&config.keys.drag_toggle));
    log::info!("Action keys in set: {:?}", action_keys.iter().map(|vk| format!("0x{:X}", vk)).collect::<Vec<_>>());
    
    set_bound_keys(bound_keys);
    set_action_keys(action_keys);

    // Create app state
    let state = Arc::new(Mutex::new(AppState::new(config)));

    // Set initial mode state
    {
        let s = state.lock().unwrap();
        set_mode_enabled(s.enabled);
    }

    // Create system tray (must be on main thread for Windows)
    let enabled = state.lock().unwrap().enabled;
    let (tray, tray_rx) = create_tray(enabled)?;
    log::info!("System tray created");

    // Create channel for input events
    let (input_tx, input_rx) = std_mpsc::channel();

    // Install keyboard hook (must be on thread with message pump - main thread)
    install_hook_std(input_tx)?;
    log::info!("Keyboard hook installed");

    // Log toggle hotkey
    {
        let s = state.lock().unwrap();
        let toggle_key = &s.config.keys.toggle_mode;
        log::info!(
            "Toggle hotkey: {:?}+{:?}",
            toggle_key.modifiers,
            toggle_key.key
        );
    }

    // Running flag
    let running = Arc::new(AtomicBool::new(true));

    // Spawn movement thread
    let state_clone = Arc::clone(&state);
    let running_clone = Arc::clone(&running);
    let movement_thread = std::thread::spawn(move || {
        movement_loop(state_clone, running_clone);
    });

    // Track toggle hotkey state
    let mut toggle_modifiers_held = false;
    let mut last_toggle_check = Instant::now();

    log::info!("Entering main loop (message pump)");

    // Main thread runs the Windows message pump
    let mut msg = MSG::default();
    while running.load(Ordering::SeqCst) {
        // Process Windows messages (non-blocking)
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        // Check toggle hotkey periodically
        let now = Instant::now();
        if now.duration_since(last_toggle_check) > Duration::from_millis(50) {
            last_toggle_check = now;
            
            let mut s = state.lock().unwrap();
            if check_toggle_hotkey(&s.config, &mut toggle_modifiers_held) {
                s.enabled = !s.enabled;
                set_mode_enabled(s.enabled);
                let _ = update_tray_state(&tray, s.enabled);
                log::info!(
                    "Mouse keys mode {}",
                    if s.enabled { "enabled" } else { "disabled" }
                );

                if !s.enabled {
                    s.movement.clear();
                }
            }
        }

        // Handle tray menu actions
        while let Ok(action) = tray_rx.try_recv() {
            let mut s = state.lock().unwrap();
            match action {
                TrayAction::Toggle => {
                    s.enabled = !s.enabled;
                    set_mode_enabled(s.enabled);
                    let _ = update_tray_state(&tray, s.enabled);
                    log::info!(
                        "Mouse keys mode {}",
                        if s.enabled { "enabled" } else { "disabled" }
                    );
                }
                TrayAction::OpenConfig => {
                    let _ = Config::open_in_editor();
                }
                TrayAction::ReloadConfig => {
                    if let Err(e) = s.reload_config() {
                        log::error!("Failed to reload config: {}", e);
                    } else {
                        let bound_keys = collect_bound_keys(&s.config);
                        let action_keys = collect_action_keys(&s.config);
                        set_bound_keys(bound_keys);
                        set_action_keys(action_keys);
                    }
                }
                TrayAction::Exit => {
                    running.store(false, Ordering::SeqCst);
                }
            }
        }

        // Process input events from keyboard hook
        while let Ok(event) = input_rx.try_recv() {
            let mut s = state.lock().unwrap();
            if s.enabled {
                handle_input_event(&mut s, event);
            }
        }

        // Small sleep to avoid busy-waiting
        std::thread::sleep(Duration::from_millis(1));
    }

    // Cleanup
    let _ = movement_thread.join();
    uninstall_hook();
    log::info!("Better Mouse Keys exiting");

    Ok(())
}

/// Movement loop running on separate thread
fn movement_loop(state: Arc<Mutex<AppState>>, running: Arc<AtomicBool>) {
    while running.load(Ordering::SeqCst) {
        let frame_start = Instant::now();
        
        let frame_interval = {
            let mut s = state.lock().unwrap();
            let interval = Duration::from_secs_f64(1.0 / s.config.interpolation.target_fps as f64);
            
            if s.enabled {
                let now = Instant::now();
                let dt = now.duration_since(s.last_update).as_secs_f64();
                s.last_update = now;

                // Movement only - polling-based
                let config = s.config.clone();
                let (dx, dy) = s.movement.update(&config, dt);
                if dx.abs() > 0.0 || dy.abs() > 0.0 {
                    input::move_cursor(dx, dy);
                }
            }
            
            interval
        };

        // Sleep until next frame
        let elapsed = frame_start.elapsed();
        if elapsed < frame_interval {
            std::thread::sleep(frame_interval - elapsed);
        }
    }
}

/// Install keyboard hook using std channel instead of tokio
fn install_hook_std(sender: std_mpsc::Sender<InputEvent>) -> Result<()> {
    // Convert std sender to the format our input module expects
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    
    // Spawn a thread to forward events
    std::thread::spawn(move || {
        while let Some(event) = rx.blocking_recv() {
            if sender.send(event).is_err() {
                break;
            }
        }
    });
    
    input::install_hook(tx)
}

/// Check if the toggle hotkey is pressed
fn check_toggle_hotkey(config: &Config, prev_modifiers_held: &mut bool) -> bool {
    let toggle = &config.keys.toggle_mode;

    // Check if all modifier keys are held
    let modifiers_held = toggle.modifiers.iter().all(|m| {
        if let Some(vk) = key_name_to_vk(m) {
            input::is_modifier_held(vk)
        } else {
            false
        }
    });

    // Check if main key is pressed
    let main_key_pressed = if let Some(vk) = key_name_to_vk(&toggle.key) {
        input::is_modifier_held(vk)
    } else {
        false
    };

    // Detect rising edge (key just pressed while modifiers held)
    let triggered = modifiers_held && main_key_pressed && !*prev_modifiers_held;
    *prev_modifiers_held = modifiers_held && main_key_pressed;

    triggered
}

/// Handle an input event
fn handle_input_event(state: &mut AppState, event: InputEvent) {
    match event {
        InputEvent::KeyDown(vk) => {
            log::debug!("Key down: 0x{:X}", vk);
            // Movement is handled by polling in movement loop - no tracking needed
            // Only handle action keys (clicks, etc.)
            handle_action_key_down(state, vk);
        }
        InputEvent::KeyUp(vk) => {
            log::debug!("Key up: 0x{:X}", vk);
            // Handle release of click keys
            handle_action_key_up(state, vk);
        }
    }
}

/// Handle action key presses (clicks use press-and-hold, not repeated clicks)
fn handle_action_key_down(state: &mut AppState, vk: u32) {
    let config = &state.config;

    // Left click - press down (ignore key repeat if already held)
    if key_name_to_vk(&config.keys.left_click) == Some(vk) {
        if !state.left_held {
            log::info!("Left mouse down (vk: 0x{:X})", vk);
            input::mouse_down(MouseButton::Left);
            state.left_held = true;
        }
        return;
    }

    // Right click - press down
    if key_name_to_vk(&config.keys.right_click) == Some(vk) {
        if !state.right_held {
            log::info!("Right mouse down (vk: 0x{:X})", vk);
            input::mouse_down(MouseButton::Right);
            state.right_held = true;
        }
        return;
    }

    // Middle click - press down
    if key_name_to_vk(&config.keys.middle_click) == Some(vk) {
        if !state.middle_held {
            log::info!("Middle mouse down (vk: 0x{:X})", vk);
            input::mouse_down(MouseButton::Middle);
            state.middle_held = true;
        }
        return;
    }

    // Double click - still fires immediately (no hold semantics)
    if key_name_to_vk(&config.keys.double_click) == Some(vk) {
        log::info!("Double click triggered (vk: 0x{:X})", vk);
        input::mouse_double_click(MouseButton::Left);
        return;
    }

    // Drag toggle - toggles drag state
    if key_name_to_vk(&config.keys.drag_toggle) == Some(vk) {
        if state.is_dragging {
            input::mouse_up(MouseButton::Left);
            state.is_dragging = false;
            log::info!("Drag ended (vk: 0x{:X})", vk);
        } else {
            input::mouse_down(MouseButton::Left);
            state.is_dragging = true;
            log::info!("Drag started (vk: 0x{:X})", vk);
        }
        return;
    }

    // Scroll up
    if key_name_to_vk(&config.keys.scroll_up) == Some(vk) {
        input::mouse_scroll(120, false);
        return;
    }

    // Scroll down
    if key_name_to_vk(&config.keys.scroll_down) == Some(vk) {
        input::mouse_scroll(-120, false);
        return;
    }

    // Scroll left
    if key_name_to_vk(&config.keys.scroll_left) == Some(vk) {
        input::mouse_scroll(-120, true);
        return;
    }

    // Scroll right
    if key_name_to_vk(&config.keys.scroll_right) == Some(vk) {
        input::mouse_scroll(120, true);
        return;
    }
}

/// Handle action key releases (complete the click on release)
fn handle_action_key_up(state: &mut AppState, vk: u32) {
    let config = &state.config;

    // Left click release
    if key_name_to_vk(&config.keys.left_click) == Some(vk) {
        if state.left_held {
            log::info!("Left mouse up (vk: 0x{:X})", vk);
            input::mouse_up(MouseButton::Left);
            state.left_held = false;
        }
        return;
    }

    // Right click release
    if key_name_to_vk(&config.keys.right_click) == Some(vk) {
        if state.right_held {
            log::info!("Right mouse up (vk: 0x{:X})", vk);
            input::mouse_up(MouseButton::Right);
            state.right_held = false;
        }
        return;
    }

    // Middle click release
    if key_name_to_vk(&config.keys.middle_click) == Some(vk) {
        if state.middle_held {
            log::info!("Middle mouse up (vk: 0x{:X})", vk);
            input::mouse_up(MouseButton::Middle);
            state.middle_held = false;
        }
        return;
    }
}
