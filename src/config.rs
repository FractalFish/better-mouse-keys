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

/// A key binding — single key or combo like "Ctrl+Space" or "1+2".
/// The last key in the combo is the trigger; all others must be held simultaneously.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Binding {
    /// "+"-joined key names, modifiers first. Empty = unbound.
    #[serde(default)]
    pub combo: String,
    /// Whether this binding is currently active
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Binding {
    pub fn new(combo: impl Into<String>) -> Self {
        Self { combo: combo.into(), enabled: true }
    }
    pub fn is_active(&self) -> bool {
        self.enabled && !self.combo.is_empty()
    }
    pub fn key_names(&self) -> Vec<&str> {
        if self.combo.is_empty() { return vec![]; }
        self.combo.split('+').map(str::trim).collect()
    }
    pub fn vk_codes(&self) -> Vec<VkCode> {
        self.key_names().iter().filter_map(|k| key_name_to_vk(k)).collect()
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
    /// Acceleration curve exponent (1.0 = linear, >1 = ease-in)
    pub acceleration_curve: f64,
    /// Time to reach max speed in milliseconds
    pub acceleration_time_ms: u64,
    /// Deceleration curve exponent (1.0 = linear, >1 = ease-in)
    #[serde(default = "default_decel_curve")]
    pub deceleration_curve: f64,
    /// Time to stop after releasing keys in milliseconds
    #[serde(default = "default_decel_time")]
    pub deceleration_time_ms: u64,
    /// Fraction of base speed to start from (0.0 = from rest, 0.5 = half speed instantly)
    #[serde(default)]
    pub min_speed_fraction: f64,
}

fn default_decel_curve() -> f64 { 2.0 }
fn default_decel_time() -> u64 { 200 }

impl Default for SpeedSettings {
    fn default() -> Self {
        Self {
            base_speed: 800.0,
            fast_multiplier: 3.0,
            slow_multiplier: 0.2,
            acceleration_curve: 2.0,
            acceleration_time_ms: 300,
            deceleration_curve: 2.0,
            deceleration_time_ms: 200,
            min_speed_fraction: 0.0,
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
    pub toggle_mode: Binding,

    pub move_up: Vec<Binding>,
    pub move_down: Vec<Binding>,
    pub move_left: Vec<Binding>,
    pub move_right: Vec<Binding>,
    pub move_up_left: Vec<Binding>,
    pub move_up_right: Vec<Binding>,
    pub move_down_left: Vec<Binding>,
    pub move_down_right: Vec<Binding>,

    pub fast_modifier: Binding,
    pub slow_modifier: Binding,

    pub left_click: Binding,
    pub right_click: Binding,
    pub middle_click: Binding,
    pub double_click: Binding,

    pub scroll_up: Binding,
    pub scroll_down: Binding,
    pub scroll_left: Binding,
    pub scroll_right: Binding,
}

impl Default for KeyBindings {
    fn default() -> Self {
        Self {
            toggle_mode: Binding::new("Ctrl+Alt+M"),
            move_up: vec![Binding::new("Up")],
            move_down: vec![Binding::new("Down")],
            move_left: vec![Binding::new("Left")],
            move_right: vec![Binding::new("Right")],
            move_up_left: vec![],
            move_up_right: vec![],
            move_down_left: vec![],
            move_down_right: vec![],
            fast_modifier: Binding::new("Shift"),
            slow_modifier: Binding::new("Ctrl"),
            left_click: Binding::new("Space"),
            right_click: Binding::new("Enter"),
            middle_click: Binding::default(),
            double_click: Binding::default(),
            scroll_up: Binding::new("PageUp"),
            scroll_down: Binding::new("PageDown"),
            scroll_left: Binding::default(),
            scroll_right: Binding::default(),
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
            match serde_json::from_str::<Config>(&content) {
                Ok(c) => c,
                Err(e) => {
                    log::warn!("Config parse failed ({}), resetting to defaults", e);
                    let default = Config::default();
                    let _ = default.save();
                    default
                }
            }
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

/// Build a canonical combo string: Ctrl → Shift → Alt → Win → other keys in given order
pub fn canonical_combo(keys: &[String]) -> String {
    const MOD_ORDER: &[&str] = &["Ctrl", "Shift", "Alt", "Win"];
    let mut mods: Vec<(usize, &String)> = Vec::new();
    let mut others: Vec<&String> = Vec::new();
    for k in keys {
        let lower = k.to_lowercase();
        if let Some(pos) = MOD_ORDER.iter().position(|m| m.to_lowercase() == lower) {
            mods.push((pos, k));
        } else {
            others.push(k);
        }
    }
    mods.sort_by_key(|(pos, _)| *pos);
    mods.iter().map(|(_, k)| k.as_str())
        .chain(others.iter().map(|k| k.as_str()))
        .collect::<Vec<_>>()
        .join("+")
}

