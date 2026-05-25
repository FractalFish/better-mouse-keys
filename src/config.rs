//! Configuration module - everything is configurable via JSON

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};

/// Detect system's primary display refresh rate dynamically
pub fn detect_system_refresh_rate() -> u32 {
    unsafe {
        let mut devmode: DEVMODEW = std::mem::zeroed();
        devmode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        
        if EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut devmode).as_bool() {
            let rate = devmode.dmDisplayFrequency;
            if rate > 0 && rate <= 360 {
                return rate;
            }
        }
    }
    // Fallback to common default
    60
}

fn default_true() -> bool {
    true
}

/// Virtual key code type (Windows VK codes)
pub type VkCode = u32;

/// Key combination for hotkeys
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    /// Main key (VK code or key name)
    pub key: String,
    /// Modifier keys required
    #[serde(default)]
    pub modifiers: Vec<String>,
}

impl Default for KeyCombo {
    fn default() -> Self {
        Self {
            key: String::new(),
            modifiers: Vec::new(),
        }
    }
}

/// Movement speed settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeedSettings {
    /// Base movement speed in pixels per second
    pub base_speed: f64,
    /// Multiplier when holding fast modifier (default: Shift)
    pub fast_multiplier: f64,
    /// Multiplier when holding slow modifier (default: Ctrl)
    pub slow_multiplier: f64,
    /// Acceleration curve (1.0 = linear, >1 = ease-in, <1 = ease-out)
    pub acceleration_curve: f64,
    /// Time to reach max speed in milliseconds
    pub acceleration_time_ms: u64,
}

impl Default for SpeedSettings {
    fn default() -> Self {
        Self {
            base_speed: 800.0,
            fast_multiplier: 3.0,
            slow_multiplier: 0.2,
            acceleration_curve: 2.0,
            acceleration_time_ms: 300,
        }
    }
}

/// Interpolation/animation settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterpolationSettings {
    /// Automatically use the display's actual refresh rate; set false to use target_fps manually
    #[serde(default = "default_true")]
    pub auto_detect_fps: bool,
    /// Target FPS for smooth movement (higher = smoother but more CPU)
    pub target_fps: u32,
    /// Easing function: "linear", "ease_in", "ease_out", "ease_in_out", "smooth_step"
    pub easing_function: String,
    /// Smoothing factor for direction changes (0-1, higher = more responsive)
    pub direction_smoothing: f64,
}

impl Default for InterpolationSettings {
    fn default() -> Self {
        Self {
            auto_detect_fps: true,
            target_fps: 60,
            easing_function: "smooth_step".to_string(),
            direction_smoothing: 0.3,
        }
    }
}

/// Key bindings for all actions
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyBindings {
    /// Hotkey to toggle mouse keys mode on/off
    pub toggle_mode: KeyCombo,

    /// Movement keys (arrow keys by default)
    pub move_up: Vec<String>,
    pub move_down: Vec<String>,
    pub move_left: Vec<String>,
    pub move_right: Vec<String>,
    pub move_up_left: Vec<String>,
    pub move_up_right: Vec<String>,
    pub move_down_left: Vec<String>,
    pub move_down_right: Vec<String>,

    /// Modifier keys for speed
    pub fast_modifier: String,
    pub slow_modifier: String,

    /// Click actions
    pub left_click: String,
    pub right_click: String,
    pub middle_click: String,
    pub double_click: String,
    pub drag_toggle: String,

    /// Scroll actions
    pub scroll_up: String,
    pub scroll_down: String,
    pub scroll_left: String,
    pub scroll_right: String,
}

impl Default for KeyBindings {
    fn default() -> Self {
        Self {
            // Ctrl+Alt+M to toggle
            toggle_mode: KeyCombo {
                key: "M".to_string(),
                modifiers: vec!["Ctrl".to_string(), "Alt".to_string()],
            },

            // Arrow key movement (combine keys for diagonals)
            move_up: vec!["Up".to_string()],
            move_down: vec!["Down".to_string()],
            move_left: vec!["Left".to_string()],
            move_right: vec!["Right".to_string()],
            move_up_left: vec![],    // Use Up+Left together
            move_up_right: vec![],   // Use Up+Right together
            move_down_left: vec![],  // Use Down+Left together
            move_down_right: vec![], // Use Down+Right together

            // Modifiers
            fast_modifier: "Shift".to_string(),
            slow_modifier: "Ctrl".to_string(),

            // Clicks - using Space/Enter for common actions
            left_click: "Space".to_string(),
            right_click: "Enter".to_string(),
            middle_click: "".to_string(),       // Unbound
            double_click: "".to_string(),       // Unbound
            drag_toggle: "D".to_string(),

            // Scroll - Page keys
            scroll_up: "PageUp".to_string(),
            scroll_down: "PageDown".to_string(),
            scroll_left: "".to_string(),
            scroll_right: "".to_string(),
        }
    }
}

/// Main configuration structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Whether mouse keys mode starts enabled
    pub start_enabled: bool,

    /// Speed settings
    pub speed: SpeedSettings,

    /// Interpolation/animation settings
    pub interpolation: InterpolationSettings,

    /// Key bindings
    pub keys: KeyBindings,

    /// Show notification when toggling mode
    pub show_notifications: bool,

    /// Play sound when toggling mode
    pub play_sounds: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            start_enabled: false,
            speed: SpeedSettings::default(),
            interpolation: InterpolationSettings::default(),
            keys: KeyBindings::default(),
            show_notifications: true,
            play_sounds: false,
        }
    }
}

impl Config {
    /// Get the config file path
    pub fn config_path() -> Result<PathBuf> {
        let config_dir = dirs::config_dir()
            .context("Could not find config directory")?
            .join("better-mouse-keys");

        Ok(config_dir.join("config.json"))
    }

    /// Load config from file, or create default if not exists
    pub fn load() -> Result<Self> {
        let path = Self::config_path()?;

        let mut config = if path.exists() {
            let content = fs::read_to_string(&path)
                .with_context(|| format!("Failed to read config from {:?}", path))?;
            serde_json::from_str(&content)
                .with_context(|| "Failed to parse config JSON")?
        } else {
            let config = Config::default();
            config.save()?;
            config
        };

        if config.interpolation.auto_detect_fps {
            let detected = detect_system_refresh_rate();
            log::info!("Auto-detected display refresh rate: {}Hz", detected);
            config.interpolation.target_fps = detected;
        }

        Ok(config)
    }

    /// Save config to file
    pub fn save(&self) -> Result<()> {
        let path = Self::config_path()?;

        // Create directory if needed
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create config directory {:?}", parent))?;
        }

        let content = serde_json::to_string_pretty(self)
            .context("Failed to serialize config")?;
        fs::write(&path, content)
            .with_context(|| format!("Failed to write config to {:?}", path))?;

        Ok(())
    }

    /// Open config file in default editor
    pub fn open_in_editor() -> Result<()> {
        let path = Self::config_path()?;
        
        // Ensure config exists
        if !path.exists() {
            Config::default().save()?;
        }

        // Open with default app on Windows
        std::process::Command::new("cmd")
            .args(["/C", "start", "", path.to_str().unwrap()])
            .spawn()
            .context("Failed to open config in editor")?;

        Ok(())
    }
}

/// Map key name strings to Windows Virtual Key codes (case-insensitive)
pub fn key_name_to_vk(name: &str) -> Option<VkCode> {
    let name_lower = name.trim().to_lowercase();
    
    // Build lookup with lowercase keys for case-insensitive matching
    let map: HashMap<&str, VkCode> = [
        // Letters (lowercase for matching)
        ("a", 0x41), ("b", 0x42), ("c", 0x43), ("d", 0x44), ("e", 0x45),
        ("f", 0x46), ("g", 0x47), ("h", 0x48), ("i", 0x49), ("j", 0x4A),
        ("k", 0x4B), ("l", 0x4C), ("m", 0x4D), ("n", 0x4E), ("o", 0x4F),
        ("p", 0x50), ("q", 0x51), ("r", 0x52), ("s", 0x53), ("t", 0x54),
        ("u", 0x55), ("v", 0x56), ("w", 0x57), ("x", 0x58), ("y", 0x59),
        ("z", 0x5A),

        // Numbers
        ("0", 0x30), ("1", 0x31), ("2", 0x32), ("3", 0x33), ("4", 0x34),
        ("5", 0x35), ("6", 0x36), ("7", 0x37), ("8", 0x38), ("9", 0x39),

        // Numpad (lowercase for matching)
        ("numpad0", 0x60), ("numpad1", 0x61), ("numpad2", 0x62),
        ("numpad3", 0x63), ("numpad4", 0x64), ("numpad5", 0x65),
        ("numpad6", 0x66), ("numpad7", 0x67), ("numpad8", 0x68),
        ("numpad9", 0x69),
        ("numpadmultiply", 0x6A), ("numpadadd", 0x6B),
        ("numpadsubtract", 0x6D), ("numpaddecimal", 0x6E),
        ("numpaddivide", 0x6F),
        // NumpadEnter sends VK_RETURN (0x0D) with extended flag - we use separate code
        ("numpadenter", 0x0D),

        // Arrow keys
        ("left", 0x25), ("up", 0x26), ("right", 0x27), ("down", 0x28),

        // Modifiers
        ("shift", 0x10), ("lshift", 0xA0), ("rshift", 0xA1),
        ("ctrl", 0x11), ("lctrl", 0xA2), ("rctrl", 0xA3),
        ("alt", 0x12), ("lalt", 0xA4), ("ralt", 0xA5),
        ("win", 0x5B), ("lwin", 0x5B), ("rwin", 0x5C),

        // Function keys
        ("f1", 0x70), ("f2", 0x71), ("f3", 0x72), ("f4", 0x73),
        ("f5", 0x74), ("f6", 0x75), ("f7", 0x76), ("f8", 0x77),
        ("f9", 0x78), ("f10", 0x79), ("f11", 0x7A), ("f12", 0x7B),
        ("f13", 0x7C), ("f14", 0x7D), ("f15", 0x7E), ("f16", 0x7F),

        // Special keys
        ("space", 0x20), ("enter", 0x0D), ("tab", 0x09),
        ("escape", 0x1B), ("backspace", 0x08), ("delete", 0x2E),
        ("insert", 0x2D), ("home", 0x24), ("end", 0x23),
        ("pageup", 0x21), ("pagedown", 0x22),
        ("numlock", 0x90), ("capslock", 0x14), ("scrolllock", 0x91),
        ("printscreen", 0x2C), ("pause", 0x13),

        // Punctuation
        ("semicolon", 0xBA), ("equals", 0xBB), ("comma", 0xBC),
        ("minus", 0xBD), ("period", 0xBE), ("slash", 0xBF),
        ("backtick", 0xC0), ("leftbracket", 0xDB), ("backslash", 0xDC),
        ("rightbracket", 0xDD), ("quote", 0xDE),
    ].into_iter().collect();

    map.get(name_lower.as_str()).copied()
}

/// Convert VK code to key name
pub fn vk_to_key_name(vk: VkCode) -> Option<&'static str> {
    match vk {
        0x41 => Some("A"), 0x42 => Some("B"), 0x43 => Some("C"), 0x44 => Some("D"),
        0x45 => Some("E"), 0x46 => Some("F"), 0x47 => Some("G"), 0x48 => Some("H"),
        0x49 => Some("I"), 0x4A => Some("J"), 0x4B => Some("K"), 0x4C => Some("L"),
        0x4D => Some("M"), 0x4E => Some("N"), 0x4F => Some("O"), 0x50 => Some("P"),
        0x51 => Some("Q"), 0x52 => Some("R"), 0x53 => Some("S"), 0x54 => Some("T"),
        0x55 => Some("U"), 0x56 => Some("V"), 0x57 => Some("W"), 0x58 => Some("X"),
        0x59 => Some("Y"), 0x5A => Some("Z"),
        
        0x60 => Some("Numpad0"), 0x61 => Some("Numpad1"), 0x62 => Some("Numpad2"),
        0x63 => Some("Numpad3"), 0x64 => Some("Numpad4"), 0x65 => Some("Numpad5"),
        0x66 => Some("Numpad6"), 0x67 => Some("Numpad7"), 0x68 => Some("Numpad8"),
        0x69 => Some("Numpad9"),
        0x6A => Some("NumpadMultiply"), 0x6B => Some("NumpadAdd"),
        0x6D => Some("NumpadSubtract"), 0x6E => Some("NumpadDecimal"),
        0x6F => Some("NumpadDivide"),
        
        0x25 => Some("Left"), 0x26 => Some("Up"), 0x27 => Some("Right"), 0x28 => Some("Down"),
        
        0x10 => Some("Shift"), 0x11 => Some("Ctrl"), 0x12 => Some("Alt"),
        
        _ => None,
    }
}
