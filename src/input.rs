//! Input handling - low-level keyboard hooks and mouse control

use crate::config::{Binding, Config, VkCode};
use anyhow::Result;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{LazyLock, Mutex, OnceLock};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, SetCursorPos, SetWindowsHookExW,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};
use windows::Win32::Foundation::POINT;

/// Input events sent to the main loop
#[derive(Debug, Clone)]
pub enum InputEvent {
    KeyDown(VkCode),
    KeyUp(VkCode),
    /// The toggle hotkey was pressed (detected in the hook, fires once per press)
    ToggleMode,
}

// ── Statics ───────────────────────────────────────────────────────────────────

static HOOK_HANDLE: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
static EVENT_SENDER: OnceLock<Sender<InputEvent>> = OnceLock::new();
static MODE_ENABLED: AtomicBool = AtomicBool::new(false);

/// All VKs from active bindings — blocked by the hook when mode is on
static BOUND_KEYS: Mutex<Option<HashSet<VkCode>>> = Mutex::new(None);

/// (trigger_vk, required_other_vks) for each active action binding
static ACTION_COMBOS: Mutex<Option<Vec<(VkCode, Vec<VkCode>)>>> = Mutex::new(None);

/// The toggle hotkey as (trigger_vk, required_modifier_vks). The trigger is
/// swallowed by the hook whenever the modifiers are held, so the toggle key
/// (e.g. `M` in Ctrl+Alt+M) never leaks to the focused app.
static TOGGLE_COMBO: Mutex<Option<(VkCode, Vec<VkCode>)>> = Mutex::new(None);

/// Edge-detection for the toggle trigger so a held combo fires exactly once.
static TOGGLE_TRIGGER_DOWN: AtomicBool = AtomicBool::new(false);

/// Bound keys currently held, as seen by the hook. Movement reads this instead of
/// polling `GetAsyncKeyState`, because the hook suppresses bound keys and a
/// suppressed key is not reported as down by `GetAsyncKeyState`.
static PRESSED_KEYS: LazyLock<Mutex<HashSet<VkCode>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

// ── Public setters ────────────────────────────────────────────────────────────

pub fn set_bound_keys(keys: HashSet<VkCode>) {
    *BOUND_KEYS.lock().unwrap() = Some(keys);
}

pub fn set_action_combos(combos: Vec<(VkCode, Vec<VkCode>)>) {
    *ACTION_COMBOS.lock().unwrap() = Some(combos);
}

pub fn set_toggle_combo(combo: Option<(VkCode, Vec<VkCode>)>) {
    *TOGGLE_COMBO.lock().unwrap() = combo;
}

pub fn set_mode_enabled(enabled: bool) {
    MODE_ENABLED.store(enabled, Ordering::SeqCst);
    // Drop any stale held-key state when the mode changes.
    PRESSED_KEYS.lock().unwrap().clear();
}

/// Whether a bound key is currently held, per the hook's own tracking.
pub fn is_pressed(vk: VkCode) -> bool {
    PRESSED_KEYS.lock().unwrap().contains(&vk)
}

// ── Internal helpers ──────────────────────────────────────────────────────────

fn is_bound_key(vk: VkCode) -> bool {
    BOUND_KEYS.lock().unwrap().as_ref().map(|s| s.contains(&vk)).unwrap_or(false)
}

/// The key a numpad digit sends when NumLock is off (e.g. Numpad7 -> Home).
fn numlock_off_vk(vk: VkCode) -> VkCode {
    const NAV: [VkCode; 10] = [0x2D, 0x23, 0x28, 0x22, 0x25, 0x0C, 0x27, 0x24, 0x26, 0x21];
    match vk {
        0x60..=0x69 => NAV[(vk - 0x60) as usize],
        _ => vk,
    }
}

fn vk_held(vk: VkCode) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

// ── Keyboard hook ─────────────────────────────────────────────────────────────

unsafe extern "system" fn keyboard_hook_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = kb.vkCode;
        let is_down = wparam.0 == WM_KEYDOWN as usize || wparam.0 == WM_SYSKEYDOWN as usize;
        let is_up   = wparam.0 == WM_KEYUP   as usize || wparam.0 == WM_SYSKEYUP   as usize;

        // Toggle hotkey: detected AND swallowed here. The hook is the only place
        // that reliably sees the trigger key — once it's suppressed, polling for it
        // elsewhere (GetAsyncKeyState) can't be relied on. We detect the trigger
        // directly via `vk == trigger` before suppressing, and the modifiers pass
        // through so `vk_held` reads them correctly. A bare trigger press with the
        // modifiers NOT held (e.g. typing the letter `m`) falls through untouched.
        if let Some((trigger, mods)) = TOGGLE_COMBO.lock().unwrap().as_ref() {
            if vk == *trigger {
                let mods_held = mods.iter().all(|&m| vk_held(m));
                if is_down && mods_held {
                    // Rising edge → request exactly one toggle, then swallow.
                    if !TOGGLE_TRIGGER_DOWN.swap(true, Ordering::SeqCst) {
                        if let Some(sender) = EVENT_SENDER.get() {
                            log::info!("[TOGGLE] hook sending ToggleMode");
                            let _ = sender.send(InputEvent::ToggleMode);
                        }
                    }
                    return LRESULT(1);
                }
                if is_up {
                    TOGGLE_TRIGGER_DOWN.store(false, Ordering::SeqCst);
                    // Swallow the key-up too while the modifiers are still held, so the
                    // app never sees a dangling release of the trigger key.
                    if mods_held {
                        return LRESULT(1);
                    }
                }
                // Otherwise (key-down without modifiers) fall through: `m` types normally.
            }
        }

        let mode_active = MODE_ENABLED.load(Ordering::SeqCst);
        // Modifier keys always pass through so other apps see them
        let is_modifier = matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C);

        // Numpad bindings work the same with NumLock on or off.
        let vk = if is_bound_key(vk) { vk } else { numlock_off_vk(vk) };

        if mode_active && !is_modifier && is_bound_key(vk) {
            // Track held state so movement (and combo checks) can read it without
            // GetAsyncKeyState, which can't see keys we suppress here.
            if is_down      { PRESSED_KEYS.lock().unwrap().insert(vk); }
            else if is_up   { PRESSED_KEYS.lock().unwrap().remove(&vk); }

            // For action bindings: send event only when the full combo is satisfied
            if let Some(ref combos) = *ACTION_COMBOS.lock().unwrap() {
                for (trigger, required) in combos {
                    if vk == *trigger && required.iter().all(|&rv| vk_held(rv)) {
                        if let Some(sender) = EVENT_SENDER.get() {
                            if is_down      { let _ = sender.send(InputEvent::KeyDown(vk)); }
                            else if is_up   { let _ = sender.send(InputEvent::KeyUp(vk)); }
                        }
                        break;
                    }
                }
            }
            return LRESULT(1); // Block all bound keys from reaching other apps
        }
    }

    CallNextHookEx(HHOOK(HOOK_HANDLE.load(Ordering::SeqCst)), code, wparam, lparam)
}

// ── Hook install / uninstall ──────────────────────────────────────────────────

pub fn install_hook(sender: Sender<InputEvent>) -> Result<()> {
    let _ = EVENT_SENDER.set(sender);
    unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), None, 0)?;
        HOOK_HANDLE.store(hook.0, Ordering::SeqCst);
    }
    Ok(())
}

pub fn uninstall_hook() {
    let hook = HOOK_HANDLE.swap(std::ptr::null_mut(), Ordering::SeqCst);
    if !hook.is_null() {
        unsafe { let _ = UnhookWindowsHookEx(HHOOK(hook)); }
    }
}

// ── Cursor / mouse ────────────────────────────────────────────────────────────

pub fn get_cursor_pos() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe { let _ = GetCursorPos(&mut p); }
    (p.x, p.y)
}

pub fn set_cursor_pos(x: i32, y: i32) {
    unsafe { let _ = SetCursorPos(x, y); }
}

pub fn move_cursor(dx: f64, dy: f64) {
    let (cx, cy) = get_cursor_pos();
    set_cursor_pos(cx + dx.round() as i32, cy + dy.round() as i32);
}

pub fn is_key_held(vk: VkCode) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

// ── Mouse button actions ──────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
pub enum MouseButton { Left, Right, Middle }

fn mi(flag: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flag, ..Default::default() } },
    }
}

fn send_inputs(inputs: &[INPUT]) {
    unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32); }
}

pub fn mouse_click(button: MouseButton) {
    let (down, up) = match button {
        MouseButton::Left   => (MOUSEEVENTF_LEFTDOWN,   MOUSEEVENTF_LEFTUP),
        MouseButton::Right  => (MOUSEEVENTF_RIGHTDOWN,  MOUSEEVENTF_RIGHTUP),
        MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    };
    send_inputs(&[mi(down), mi(up)]);
}

pub fn mouse_double_click(button: MouseButton) {
    mouse_click(button);
    std::thread::sleep(std::time::Duration::from_millis(50));
    mouse_click(button);
}

pub fn mouse_down(button: MouseButton) {
    log::info!("[CLICK] mouse_down {:?}", button);
    send_inputs(&[mi(match button {
        MouseButton::Left   => MOUSEEVENTF_LEFTDOWN,
        MouseButton::Right  => MOUSEEVENTF_RIGHTDOWN,
        MouseButton::Middle => MOUSEEVENTF_MIDDLEDOWN,
    })]);
}

pub fn mouse_up(button: MouseButton) {
    log::info!("[CLICK] mouse_up {:?}", button);
    send_inputs(&[mi(match button {
        MouseButton::Left   => MOUSEEVENTF_LEFTUP,
        MouseButton::Right  => MOUSEEVENTF_RIGHTUP,
        MouseButton::Middle => MOUSEEVENTF_MIDDLEUP,
    })]);
}

pub fn mouse_scroll(delta: i32, horizontal: bool) {
    let flag = if horizontal { MOUSEEVENTF_HWHEEL } else { MOUSEEVENTF_WHEEL };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dwFlags: flag, mouseData: delta as u32, ..Default::default() },
        },
    };
    send_inputs(&[input]);
}

// ── Config-driven key collection ──────────────────────────────────────────────

/// All VKs from active bindings — passed to set_bound_keys
pub fn collect_bound_keys(config: &Config) -> HashSet<VkCode> {
    let mut keys = HashSet::new();
    let k = &config.keys;

    let add_list = |keys: &mut HashSet<VkCode>, list: &[Binding]| {
        for b in list { if b.is_active() { keys.extend(b.vk_codes()); } }
    };
    let add = |keys: &mut HashSet<VkCode>, b: &Binding| {
        if b.is_active() { keys.extend(b.vk_codes()); }
    };

    add_list(&mut keys, &k.move_up);
    add_list(&mut keys, &k.move_down);
    add_list(&mut keys, &k.move_left);
    add_list(&mut keys, &k.move_right);
    add_list(&mut keys, &k.move_up_left);
    add_list(&mut keys, &k.move_up_right);
    add_list(&mut keys, &k.move_down_left);
    add_list(&mut keys, &k.move_down_right);
    add(&mut keys, &k.left_click);
    add(&mut keys, &k.right_click);
    add(&mut keys, &k.middle_click);
    add(&mut keys, &k.double_click);
    add(&mut keys, &k.scroll_up);
    add(&mut keys, &k.scroll_down);
    add(&mut keys, &k.scroll_left);
    add(&mut keys, &k.scroll_right);

    keys
}

/// The toggle hotkey as (trigger_vk, required_modifier_vks), or None if unbound.
pub fn collect_toggle_combo(config: &Config) -> Option<(VkCode, Vec<VkCode>)> {
    let b = &config.keys.toggle_mode;
    if !b.is_active() { return None; }
    let vks = b.vk_codes();
    if vks.is_empty() { return None; }
    let trigger = *vks.last().unwrap();
    let mods = vks[..vks.len() - 1].to_vec();
    Some((trigger, mods))
}

/// (trigger_vk, required_other_vks) for each active action binding
pub fn collect_action_combos(config: &Config) -> Vec<(VkCode, Vec<VkCode>)> {
    let mut out = Vec::new();
    let k = &config.keys;
    for b in [
        &k.left_click, &k.right_click, &k.middle_click, &k.double_click,
        &k.scroll_up, &k.scroll_down, &k.scroll_left, &k.scroll_right,
    ] {
        if !b.is_active() { continue; }
        let vks = b.vk_codes();
        if vks.is_empty() { continue; }
        let trigger = *vks.last().unwrap();
        let required = vks[..vks.len() - 1].to_vec();
        out.push((trigger, required));
    }
    out
}
