//! Input handling - low-level keyboard hooks and mouse control

use crate::config::{key_name_to_vk, Config, VkCode};
use anyhow::Result;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use tokio::sync::mpsc;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, SetCursorPos, SetWindowsHookExW,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};
use windows::Win32::Foundation::POINT;

/// Input events sent to the main loop
#[derive(Debug, Clone)]
pub enum InputEvent {
    KeyDown(VkCode),
    KeyUp(VkCode),
}

/// Static storage for the hook and channel
static HOOK_HANDLE: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
static mut EVENT_SENDER: Option<mpsc::UnboundedSender<InputEvent>> = None;
static MODE_ENABLED: AtomicBool = AtomicBool::new(false);
static mut BOUND_KEYS: Option<HashSet<VkCode>> = None;
static mut ACTION_KEYS: Option<HashSet<VkCode>> = None;

/// Set the keys we should intercept when mode is enabled
pub fn set_bound_keys(keys: HashSet<VkCode>) {
    unsafe {
        BOUND_KEYS = Some(keys);
    }
}

/// Set the action keys that should be blocked (clicks, scrolls, etc. - NOT movement)
pub fn set_action_keys(keys: HashSet<VkCode>) {
    unsafe {
        ACTION_KEYS = Some(keys);
    }
}

/// Set whether mouse keys mode is enabled
pub fn set_mode_enabled(enabled: bool) {
    MODE_ENABLED.store(enabled, Ordering::SeqCst);
}

/// Check if a VK code is one of our bound keys
fn is_bound_key(vk: VkCode) -> bool {
    unsafe {
        if let Some(ref keys) = BOUND_KEYS {
            keys.contains(&vk)
        } else {
            false
        }
    }
}

/// Check if a VK code is an action key (should be blocked)
fn is_action_key(vk: VkCode) -> bool {
    unsafe {
        if let Some(ref keys) = ACTION_KEYS {
            keys.contains(&vk)
        } else {
            false
        }
    }
}

/// Low-level keyboard hook procedure
unsafe extern "system" fn keyboard_hook_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code >= 0 {
        let kb_struct = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = kb_struct.vkCode;
        let is_key_down = wparam.0 == WM_KEYDOWN as usize || wparam.0 == WM_SYSKEYDOWN as usize;
        let is_key_up = wparam.0 == WM_KEYUP as usize || wparam.0 == WM_SYSKEYUP as usize;

        // Check if mode is enabled and this is a bound key
        let mode_active = MODE_ENABLED.load(Ordering::SeqCst);

        // Always pass through modifier keys so they work normally
        let is_modifier = matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C);

        if mode_active && !is_modifier {
            // For action keys (clicks, scrolls), we need to send events AND block
            if is_action_key(vk) {
                if let Some(ref sender) = EVENT_SENDER {
                    if is_key_down {
                        log::debug!("Hook: action key DOWN vk=0x{:X}", vk);
                        let _ = sender.send(InputEvent::KeyDown(vk));
                    } else if is_key_up {
                        log::debug!("Hook: action key UP vk=0x{:X}", vk);
                        let _ = sender.send(InputEvent::KeyUp(vk));
                    }
                }
                // Block action keys from reaching other apps
                return LRESULT(1);
            }
            // Movement keys: DON'T block - we poll them with GetAsyncKeyState
            // Just let them pass through so GetAsyncKeyState sees them
        }
    }

    CallNextHookEx(HHOOK(HOOK_HANDLE.load(Ordering::SeqCst)), code, wparam, lparam)
}

/// Install the keyboard hook
pub fn install_hook(sender: mpsc::UnboundedSender<InputEvent>) -> Result<()> {
    unsafe {
        EVENT_SENDER = Some(sender);

        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), None, 0)?;

        HOOK_HANDLE.store(hook.0, Ordering::SeqCst);
    }

    Ok(())
}

/// Uninstall the keyboard hook
pub fn uninstall_hook() {
    let hook = HOOK_HANDLE.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !hook.is_null() {
        unsafe {
            let _ = UnhookWindowsHookEx(HHOOK(hook));
        }
    }
}

/// Get current cursor position
pub fn get_cursor_pos() -> (i32, i32) {
    let mut point = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut point);
    }
    (point.x, point.y)
}

/// Set cursor position
pub fn set_cursor_pos(x: i32, y: i32) {
    unsafe {
        let _ = SetCursorPos(x, y);
    }
}

/// Move cursor by delta (for smooth movement)
pub fn move_cursor(dx: f64, dy: f64) {
    let (cx, cy) = get_cursor_pos();
    let nx = cx + dx.round() as i32;
    let ny = cy + dy.round() as i32;
    set_cursor_pos(nx, ny);
}

/// Check if a modifier key is currently held
pub fn is_modifier_held(vk: VkCode) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

/// Mouse button actions
#[derive(Debug, Clone, Copy)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Perform a mouse click
pub fn mouse_click(button: MouseButton) {
    let (down_flag, up_flag) = match button {
        MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    };

    let inputs = [
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: down_flag,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: up_flag,
                    ..Default::default()
                },
            },
        },
    ];

    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Perform a double-click
pub fn mouse_double_click(button: MouseButton) {
    mouse_click(button);
    std::thread::sleep(std::time::Duration::from_millis(50));
    mouse_click(button);
}

/// Press mouse button down (for drag)
pub fn mouse_down(button: MouseButton) {
    let flag = match button {
        MouseButton::Left => MOUSEEVENTF_LEFTDOWN,
        MouseButton::Right => MOUSEEVENTF_RIGHTDOWN,
        MouseButton::Middle => MOUSEEVENTF_MIDDLEDOWN,
    };

    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flag,
                ..Default::default()
            },
        },
    };

    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

/// Release mouse button (for drag)
pub fn mouse_up(button: MouseButton) {
    let flag = match button {
        MouseButton::Left => MOUSEEVENTF_LEFTUP,
        MouseButton::Right => MOUSEEVENTF_RIGHTUP,
        MouseButton::Middle => MOUSEEVENTF_MIDDLEUP,
    };

    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flag,
                ..Default::default()
            },
        },
    };

    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

/// Scroll the mouse wheel
pub fn mouse_scroll(delta: i32, horizontal: bool) {
    let flag = if horizontal {
        MOUSEEVENTF_HWHEEL
    } else {
        MOUSEEVENTF_WHEEL
    };

    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flag,
                mouseData: delta as u32,
                ..Default::default()
            },
        },
    };

    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

/// Collect all VK codes that should be intercepted based on config
pub fn collect_bound_keys(config: &Config) -> HashSet<VkCode> {
    let mut keys = HashSet::new();

    // Helper to add key by name
    let mut add_key = |name: &str| {
        if !name.is_empty() {
            if let Some(vk) = key_name_to_vk(name) {
                keys.insert(vk);
            }
        }
    };

    // Movement keys
    for k in &config.keys.move_up {
        add_key(k);
    }
    for k in &config.keys.move_down {
        add_key(k);
    }
    for k in &config.keys.move_left {
        add_key(k);
    }
    for k in &config.keys.move_right {
        add_key(k);
    }
    for k in &config.keys.move_up_left {
        add_key(k);
    }
    for k in &config.keys.move_up_right {
        add_key(k);
    }
    for k in &config.keys.move_down_left {
        add_key(k);
    }
    for k in &config.keys.move_down_right {
        add_key(k);
    }

    // Click keys
    add_key(&config.keys.left_click);
    add_key(&config.keys.right_click);
    add_key(&config.keys.middle_click);
    add_key(&config.keys.double_click);
    add_key(&config.keys.drag_toggle);

    // Scroll keys
    add_key(&config.keys.scroll_up);
    add_key(&config.keys.scroll_down);
    add_key(&config.keys.scroll_left);
    add_key(&config.keys.scroll_right);

    keys
}

/// Collect action keys that should be BLOCKED (clicks, scrolls, drag - NOT movement)
pub fn collect_action_keys(config: &Config) -> HashSet<VkCode> {
    let mut keys = HashSet::new();

    let mut add_key = |name: &str| {
        if !name.is_empty() {
            if let Some(vk) = key_name_to_vk(name) {
                keys.insert(vk);
            }
        }
    };

    // Only action keys - these need to be blocked from other apps
    add_key(&config.keys.left_click);
    add_key(&config.keys.right_click);
    add_key(&config.keys.middle_click);
    add_key(&config.keys.double_click);
    add_key(&config.keys.drag_toggle);
    add_key(&config.keys.scroll_up);
    add_key(&config.keys.scroll_down);
    add_key(&config.keys.scroll_left);
    add_key(&config.keys.scroll_right);

    keys
}
