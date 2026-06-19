# Better Mouse Keys

Smooth, configurable mouse keys for Windows with interpolated movement and multi-key direction combining.

![Rust](https://img.shields.io/badge/rust-1.85%2B-orange.svg)
![Platform](https://img.shields.io/badge/platform-windows-blue.svg)

## Features

- **Smooth interpolated movement** - No jerky pixel-by-pixel motion, uses sub-pixel accumulation for fluid cursor control
- **Multi-key direction combining** - Press multiple arrow keys to move diagonally, or use dedicated diagonal keys for 8-directional movement
- **Configurable speed modifiers** - Hold Shift for fast movement, Ctrl for slow/precise control
- **Settings UI** - A built-in window to rebind every key, tune speed/acceleration, and preview the speed curve — no manual file editing required
- **Configurable keybindings** - Every key rebindable from the settings window or the JSON config file
- **Click actions** - Left, right, middle click and double-click (hold the click key to drag)
- **Scroll support** - Vertical and horizontal scrolling via keybinds
- **System tray** - Toggle mode, open config, reload config, or exit from tray menu
- **Auto-detect refresh rate** - Optimizes interpolation to your display's refresh rate

## Installation

### From Release

Download the latest binary from the [Releases](https://github.com/FractalFish/better-mouse-keys/releases) page and run `better-mouse-keys.exe`.

### From Source

This project builds with the **GNU (mingw-w64) toolchain** — no Visual Studio / MSVC required.

Prerequisites:

- [mingw-w64 GCC](https://www.msys2.org/) on `PATH` (e.g. `C:\msys64\mingw64\bin`)
- The GNU Rust toolchain: `rustup toolchain install stable-x86_64-pc-windows-gnu`

```bash
git clone https://github.com/FractalFish/better-mouse-keys.git
cd better-mouse-keys
cargo +stable-x86_64-pc-windows-gnu build --release
# Binary at target/release/better-mouse-keys.exe
```

> The included `mise.toml` pins the GNU toolchain automatically if you use [mise](https://mise.jdx.dev/).

## Usage

1. Run the application - it will start minimized to the system tray
2. Press **Ctrl+Alt+M** to toggle mouse keys mode on/off
3. Use **Arrow keys** to move the mouse
4. Press **Space** for left click, **Enter** for right click
5. To drag, hold the left-click key while moving — the button stays down until you release the key
6. Right-click the tray icon and choose **Settings...** to rebind keys and tune speed/acceleration in a GUI

### Speed Modifiers

- **Shift** - 3x faster movement
- **Ctrl** - 0.2x slower (precise control)
- **Both held** - Base speed

### Scroll Keys

- **PageUp/PageDown** - Vertical scroll

## Default Keybindings

| Action | Keys |
|--------|------|
| Toggle Mode | Ctrl+Alt+M |
| Move Up | Up |
| Move Down | Down |
| Move Left | Left |
| Move Right | Right |
| Fast Mode | Shift (hold) |
| Slow Mode | Ctrl (hold) |
| Left Click | Space |
| Right Click | Enter |
| Scroll Up | PageUp |
| Scroll Down | PageDown |

## Configuration

Config file location: `%APPDATA%\better-mouse-keys\config.json`

The app auto-creates a default config on first run.

### Config Structure

Each binding is an object with a `combo` (a `+`-joined key list; the last key is
the trigger, any others must be held with it) and an `enabled` flag. An empty
`combo` or `enabled: false` disables that action. Movement actions take a list of
bindings so you can assign several keys to one direction.

```json
{
  "start_enabled": false,
  "speed": {
    "base_speed": 800.0,
    "fast_multiplier": 3.0,
    "slow_multiplier": 0.2,
    "acceleration_curve": 2.0,
    "acceleration_time_ms": 300,
    "deceleration_curve": 2.0,
    "deceleration_time_ms": 200,
    "min_speed_fraction": 0.0
  },
  "interpolation": {
    "auto_detect_fps": true,
    "target_fps": 60,
    "easing_function": "smooth_step",
    "direction_smoothing": 0.3
  },
  "keys": {
    "toggle_mode": { "combo": "Ctrl+Alt+M", "enabled": true },
    "move_up": [ { "combo": "Up", "enabled": true } ],
    "move_down": [ { "combo": "Down", "enabled": true } ],
    "move_left": [ { "combo": "Left", "enabled": true } ],
    "move_right": [ { "combo": "Right", "enabled": true } ],
    "fast_modifier": { "combo": "Shift", "enabled": true },
    "slow_modifier": { "combo": "Ctrl", "enabled": true },
    "left_click": { "combo": "Space", "enabled": true },
    "right_click": { "combo": "Enter", "enabled": true },
    "scroll_up": { "combo": "PageUp", "enabled": true },
    "scroll_down": { "combo": "PageDown", "enabled": true }
  },
  "show_notifications": true,
  "play_sounds": false
}
```

### Supported Key Names

- Letters: A-Z
- Numbers: 0-9
- Arrows: Left, Up, Right, Down
- Modifiers: Shift, Ctrl, Alt, Win
- Numpad: Numpad0-9, NumpadMultiply, NumpadAdd, NumpadSubtract, NumpadDecimal, NumpadDivide, NumpadEnter
- Function: F1-F16
- Special: Space, Enter, Tab, Escape, Backspace, Delete, Insert, Home, End, PageUp, PageDown

## Architecture

```
src/
├── main.rs        # App entry, message loop, state management
├── config.rs      # Config loading/saving, key name to VK mapping
├── input.rs       # Keyboard hook, mouse input via SendInput
├── movement.rs    # Movement state machine, direction calculation
├── settings_ui.rs # egui settings window (rebind keys, tune speed)
└── tray.rs        # System tray icon and menu
```

- **Movement**: Reads held keys from the keyboard hook's tracking set (a key the hook suppresses is invisible to `GetAsyncKeyState`), falling back to `GetAsyncKeyState` for pass-through modifiers — smooth, missed-event-free tracking
- **Actions**: Low-level keyboard hook intercepts clicks/scrolls and blocks them from other apps
- **Smoothness**: Sub-pixel accumulation + interpolation at display refresh rate

## Requirements

- Windows 10/11
- Rust 1.85+
- No admin rights required (hooks own process only)

## License

MIT License - see [LICENSE](LICENSE) file.