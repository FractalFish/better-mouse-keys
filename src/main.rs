#![windows_subsystem = "windows"]  // no console window; runs from the system tray

//! Better Mouse Keys - Smooth, configurable mouse control via keyboard

mod config;
mod input;
mod movement;
mod settings_ui;
mod tray;

use crate::config::Config;
use crate::input::{
    collect_bound_keys, collect_action_combos, collect_toggle_combo,
    set_bound_keys, set_action_combos, set_toggle_combo,
    set_mode_enabled, uninstall_hook, is_key_held,
    InputEvent, MouseButton,
};
use crate::movement::MovementState;
use crate::settings_ui::open_settings_window;
use crate::tray::{create_tray, update_tray_state, TrayAction};
use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::sync::mpsc;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
};

/// Application state (shared between threads)
struct AppState {
    config: Config,
    enabled: bool,
    movement: MovementState,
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
    {
        let t = &config.keys.toggle_mode;
        log::info!("Toggle: combo={:?} enabled={} vk_codes={:?}", t.combo, t.enabled, t.vk_codes());
        log::info!("Move-up bindings: {:?}", config.keys.move_up.iter().map(|b| (&b.combo, b.enabled, b.vk_codes())).collect::<Vec<_>>());
    }

    // Set up bound keys for the hook
    let bound_keys = collect_bound_keys(&config);
    let action_combos = collect_action_combos(&config);
    {
        let mut sorted_vks: Vec<u32> = bound_keys.iter().copied().collect();
        sorted_vks.sort_unstable();
        log::info!("Bound {} VKs: {:?}", bound_keys.len(),
            sorted_vks.iter().map(|v| format!("0x{:02X}", v)).collect::<Vec<_>>());
        log::info!("Action combos ({}): {:?}", action_combos.len(),
            action_combos.iter().map(|(t, r)| (format!("0x{:02X}", t), r.iter().map(|v| format!("0x{:02X}", v)).collect::<Vec<_>>())).collect::<Vec<_>>());
    }
    set_bound_keys(bound_keys);
    set_action_combos(action_combos);
    set_toggle_combo(collect_toggle_combo(&config));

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
    let (input_tx, input_rx) = mpsc::channel();

    // Channel for settings window to push updated configs back
    let (settings_tx, settings_rx) = mpsc::channel::<Config>();

    // Install keyboard hook (must be on thread with message pump - main thread)
    input::install_hook(input_tx)?;
    log::info!("Keyboard hook installed");

    {
        let s = state.lock().unwrap();
        log::info!("Toggle hotkey: {}", s.config.keys.toggle_mode.combo);
    }

    // Running flag
    let running = Arc::new(AtomicBool::new(true));

    // Spawn movement thread
    let state_clone = Arc::clone(&state);
    let running_clone = Arc::clone(&running);
    let movement_thread = std::thread::spawn(move || {
        movement_loop(state_clone, running_clone);
    });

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

        // Handle tray menu actions
        while let Ok(action) = tray_rx.try_recv() {
            match action {
                TrayAction::Toggle => {
                    let mut s = state.lock().unwrap();
                    s.enabled = !s.enabled;
                    set_mode_enabled(s.enabled);
                    let _ = update_tray_state(&tray, s.enabled);
                }
                TrayAction::Settings => {
                    let config = state.lock().unwrap().config.clone();
                    open_settings_window(config, settings_tx.clone());
                }
                TrayAction::ReloadConfig => {
                    let mut s = state.lock().unwrap();
                    if let Err(e) = s.reload_config() {
                        log::error!("Failed to reload config: {}", e);
                    } else {
                        set_bound_keys(collect_bound_keys(&s.config));
                        set_action_combos(collect_action_combos(&s.config));
                        set_toggle_combo(collect_toggle_combo(&s.config));
                    }
                }
                TrayAction::Exit => {
                    running.store(false, Ordering::SeqCst);
                }
            }
        }

        // Apply config pushed from settings window
        while let Ok(new_config) = settings_rx.try_recv() {
            let mut s = state.lock().unwrap();
            s.config = new_config;
            set_bound_keys(collect_bound_keys(&s.config));
            set_action_combos(collect_action_combos(&s.config));
            set_toggle_combo(collect_toggle_combo(&s.config));
        }

        // Process input events from keyboard hook
        while let Ok(event) = input_rx.try_recv() {
            log::info!("[INPUT] received {:?}", event);
            let mut s = state.lock().unwrap();
            match event {
                // Toggle must work regardless of current mode, so it is handled
                // before (outside) the enabled gate.
                InputEvent::ToggleMode => {
                    s.enabled = !s.enabled;
                    set_mode_enabled(s.enabled);
                    let _ = update_tray_state(&tray, s.enabled);
                    log::info!("[TOGGLE] main handled — mouse keys mode {}",
                        if s.enabled { "enabled" } else { "disabled" });
                    if !s.enabled {
                        s.movement.clear();
                    }
                }
                _ if s.enabled => handle_input_event(&mut s, event),
                _ => log::info!("[INPUT] dropped — mode disabled"),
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
        // Handled before the enabled gate in the main loop; never reaches here.
        InputEvent::ToggleMode => {}
    }
}

/// Returns true if the binding's trigger VK matches `vk` and all required keys are held
fn binding_triggered(vk: u32, b: &crate::config::Binding) -> bool {
    if !b.is_active() { return false; }
    let vks = b.vk_codes();
    if vks.is_empty() { return false; }
    *vks.last().unwrap() == vk
        && vks[..vks.len() - 1].iter().all(|&rv| is_key_held(rv))
}

fn handle_action_key_down(state: &mut AppState, vk: u32) {
    let k = &state.config.keys;

    if binding_triggered(vk, &k.left_click) {
        if !state.left_held {
            input::mouse_down(MouseButton::Left);
            state.left_held = true;
        }
        return;
    }
    if binding_triggered(vk, &k.right_click) {
        if !state.right_held {
            input::mouse_down(MouseButton::Right);
            state.right_held = true;
        }
        return;
    }
    if binding_triggered(vk, &k.middle_click) {
        if !state.middle_held {
            input::mouse_down(MouseButton::Middle);
            state.middle_held = true;
        }
        return;
    }
    if binding_triggered(vk, &k.double_click) {
        input::mouse_double_click(MouseButton::Left);
        return;
    }
    if binding_triggered(vk, &k.scroll_up)    { input::mouse_scroll( 120, false); return; }
    if binding_triggered(vk, &k.scroll_down)  { input::mouse_scroll(-120, false); return; }
    if binding_triggered(vk, &k.scroll_left)  { input::mouse_scroll(-120, true);  return; }
    if binding_triggered(vk, &k.scroll_right) { input::mouse_scroll( 120, true);  return; }
}

fn handle_action_key_up(state: &mut AppState, vk: u32) {
    let k = &state.config.keys;

    if binding_triggered(vk, &k.left_click) && state.left_held {
        input::mouse_up(MouseButton::Left);
        state.left_held = false;
        return;
    }
    if binding_triggered(vk, &k.right_click) && state.right_held {
        input::mouse_up(MouseButton::Right);
        state.right_held = false;
        return;
    }
    if binding_triggered(vk, &k.middle_click) && state.middle_held {
        input::mouse_up(MouseButton::Middle);
        state.middle_held = false;
    }
}
