# Better Mouse Keys

Smooth, configurable mouse keys for Windows with interpolated movement and multi-key direction combining.

![Rust](https://img.shields.io/badge/rust-1.85%2B-orange.svg)
![Platform](https://img.shields.io/badge/platform-windows-blue.svg)

## Features

- **Smooth interpolated movement** - No jerky pixel-by-pixel motion, uses sub-pixel accumulation for fluid cursor control
- **Multi-key direction combining** - Press multiple arrow keys to move diagonally, or use dedicated diagonal keys for 8-directional movement
- **Configurable speed modifiers** - Hold Shift for fast movement, Ctrl for slow/precise control
- **Configurable keybindings** - All keys rebindable via JSON config file
- **Click actions** - Left, right, middle click; double-click; drag toggle
- **Scroll support** - Vertical and horizontal scrolling via keybinds
- **System tray** - Toggle mode, open config, reload config, or exit from tray menu
- **Auto-detect refresh rate** - Optimizes interpolation to your display's refresh rate

## Installation

### From Release

Download the latest binary from the [Releases](https://github.com/yourusername/better-mouse-keys/releases) page and run `better-mouse-keys.exe`.

### From Source

```bash
cargo install better-mouse-keys
```

Or build manually:

```bash
git clone https://github.com/yourusername/better-mouse-keys.git
cd better-mouse-keys
cargo build --release
# Binary at target/release/better-mouse-keys.exe
```

## Usage

1. Run the application - it will start minimized to the system tray
2. Press **Ctrl+Alt+M** to toggle mouse keys mode on/off
3. Use **Arrow keys** to move the mouse
4. Press **Space** for left click, **Enter** for right click
5. Press **D** to toggle drag mode (hold left mouse button)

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
| Drag Toggle | D |
| Scroll Up | PageUp |
| Scroll Down | PageDown |

## Configuration

Config file location: `%APPDATA%\better-mouse-keys\config.json`

The app auto-creates a default config on first run.

### Config Structure

```json
{
  "start_enabled": false,
  "speed": {
    "base_speed": 800.0,
    "fast_multiplier": 3.0,
    "slow_multiplier": 0.2,
    "acceleration_curve": 2.0,
    "acceleration_time_ms": 300
  },
  "interpolation": {
    "target_fps": 60,
    "easing_function": "smooth_step",
    "direction_smoothing": 0.3
  },
  "keys": {
    "toggle_mode": { "key": "M", "modifiers": ["Ctrl", "Alt"] },
    "move_up": ["Up"],
    "move_down": ["Down"],
    "move_left": ["Left"],
    "move_right": ["Right"],
    "left_click": "Space",
    "right_click": "Enter",
    "drag_toggle": "D",
    "scroll_up": "PageUp",
    "scroll_down": "PageDown"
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
├── main.rs      # App entry, message loop, state management
├── config.rs    # Config loading/saving, key name to VK mapping
├── input.rs     # Keyboard hook, mouse input via SendInput
├── movement.rs # Movement state machine, direction calculation
└── tray.rs     # System tray icon and menu
```

- **Movement**: Polls keys with `GetAsyncKeyState` for smooth, missed-event-free tracking
- **Actions**: Low-level keyboard hook intercepts clicks/scrolls and blocks them from other apps
- **Smoothness**: Sub-pixel accumulation + interpolation at display refresh rate

## Requirements

- Windows 10/11
- Rust 1.85+
- No admin rights required (hooks own process only)

## License

MIT License - see [LICENSE](LICENSE) file.