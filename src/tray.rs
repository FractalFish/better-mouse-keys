//! System tray - tray icon and menu

use anyhow::Result;
use std::sync::mpsc as std_mpsc;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// Tray menu actions
#[derive(Debug, Clone, PartialEq)]
pub enum TrayAction {
    Toggle,
    Settings,
    ReloadConfig,
    Exit,
}

/// Create the system tray icon and menu
pub fn create_tray(enabled: bool) -> Result<(TrayIcon, std_mpsc::Receiver<TrayAction>)> {
    let (tx, rx) = std_mpsc::channel();

    // Create menu
    let menu = Menu::new();

    let toggle_item = MenuItem::with_id(
        "toggle",
        if enabled {
            "Disable Mouse Keys"
        } else {
            "Enable Mouse Keys"
        },
        true,
        None,
    );
    let settings_item = MenuItem::with_id("settings", "Settings...", true, None);
    let reload_item = MenuItem::with_id("reload", "Reload Config", true, None);
    let exit_item = MenuItem::with_id("exit", "Exit", true, None);

    menu.append(&toggle_item)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&settings_item)?;
    menu.append(&reload_item)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&exit_item)?;

    // Create icon (embedded or generated)
    let icon = create_icon(enabled)?;

    // Build tray
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(if enabled {
            "Better Mouse Keys (Active)"
        } else {
            "Better Mouse Keys (Inactive)"
        })
        .with_icon(icon)
        .build()?;

    // Spawn menu event handler
    let tx_clone = tx.clone();
    std::thread::spawn(move || {
        loop {
            if let Ok(event) = MenuEvent::receiver().recv() {
                let action = match event.id.0.as_str() {
                    "toggle" => TrayAction::Toggle,
                    "settings" => TrayAction::Settings,
                    "reload" => TrayAction::ReloadConfig,
                    "exit" => TrayAction::Exit,
                    _ => continue,
                };
                if tx_clone.send(action).is_err() {
                    break;
                }
            }
        }
    });

    Ok((tray, rx))
}

/// Create tray icon (green when enabled, gray when disabled)
fn create_icon(enabled: bool) -> Result<Icon> {
    // Create a simple 32x32 icon
    let size = 32u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];

    let (r, g, b) = if enabled {
        (0x4C, 0xAF, 0x50) // Green
    } else {
        (0x9E, 0x9E, 0x9E) // Gray
    };

    // Draw a circle
    let center = size as f64 / 2.0;
    let radius = center - 2.0;

    for y in 0..size {
        for x in 0..size {
            let dx = x as f64 - center;
            let dy = y as f64 - center;
            let dist = (dx * dx + dy * dy).sqrt();

            let idx = ((y * size + x) * 4) as usize;

            if dist <= radius {
                // Inside circle
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = 255;
            } else if dist <= radius + 1.0 {
                // Anti-aliased edge
                let alpha = ((radius + 1.0 - dist) * 255.0) as u8;
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = alpha;
            } else {
                // Outside - transparent
                rgba[idx + 3] = 0;
            }
        }
    }

    // Draw a small cursor shape in the center
    let cursor_color = if enabled {
        (0xFF, 0xFF, 0xFF) // White
    } else {
        (0x60, 0x60, 0x60) // Dark gray
    };

    // Draw arrow cursor shape in center
    for y in 8..26 {
        for x in 12..24 {
            // Check if point is inside arrow (simplified)
            let in_arrow = is_point_in_arrow(x, y);
            if in_arrow {
                let idx = ((y * size + x) * 4) as usize;
                rgba[idx] = cursor_color.0;
                rgba[idx + 1] = cursor_color.1;
                rgba[idx + 2] = cursor_color.2;
                rgba[idx + 3] = 255;
            }
        }
    }

    Icon::from_rgba(rgba, size, size).map_err(|e| anyhow::anyhow!("Failed to create icon: {}", e))
}

/// Check if a point is inside the cursor arrow shape
fn is_point_in_arrow(x: u32, y: u32) -> bool {
    let x = x as i32;
    let y = y as i32;

    // Main arrow body (triangle)
    if x >= 14 && x <= 16 && y >= 10 && y <= 20 {
        return true;
    }
    // Diagonal part
    if y >= 10 && y <= 20 {
        let max_x = 14 + (y - 10) / 3;
        if x >= 14 && x <= max_x {
            return true;
        }
    }
    // Arrow point at bottom
    if y >= 18 && y <= 22 && x >= 16 && x <= 20 {
        return true;
    }

    false
}

/// Update tray icon and tooltip based on enabled state
pub fn update_tray_state(tray: &TrayIcon, enabled: bool) -> Result<()> {
    let icon = create_icon(enabled)?;
    tray.set_icon(Some(icon))?;
    tray.set_tooltip(Some(if enabled {
        "Better Mouse Keys (Active)"
    } else {
        "Better Mouse Keys (Inactive)"
    }))?;

    Ok(())
}
