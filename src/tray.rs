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

/// Create the tray icon: a pointer-cursor glyph, green when enabled, gray when off.
fn create_icon(enabled: bool) -> Result<Icon> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];

    let (fr, fg, fb) = if enabled {
        (0x4C, 0xAF, 0x50) // Green — active
    } else {
        (0x9E, 0x9E, 0x9E) // Gray — inactive
    };
    let outline = (0x14u8, 0x16u8, 0x1Au8);

    // Classic arrow-pointer outline in the 32×32 grid (tip at upper-left).
    let arrow: [(f32, f32); 7] = [
        (8.0, 4.0),   // tip
        (8.0, 26.0),  // bottom of the left edge
        (13.5, 20.5), // inner notch (left of the tail)
        (17.5, 28.5), // tail bottom
        (20.5, 27.0),
        (16.5, 19.0), // inner notch (right of the tail)
        (22.0, 18.5), // right shoulder
    ];

    // Even-odd ray-cast point-in-polygon test.
    let inside = |px: f32, py: f32| -> bool {
        let mut hit = false;
        let mut j = arrow.len() - 1;
        for i in 0..arrow.len() {
            let (xi, yi) = arrow[i];
            let (xj, yj) = arrow[j];
            if ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi) {
                hit = !hit;
            }
            j = i;
        }
        hit
    };

    // Interior mask (sampled at pixel centres).
    let mut mask = vec![false; size * size];
    for y in 0..size {
        for x in 0..size {
            mask[y * size + x] = inside(x as f32 + 0.5, y as f32 + 0.5);
        }
    }

    // Fill the interior; draw a 1px dark outline around it for contrast on any taskbar.
    for y in 0..size {
        for x in 0..size {
            let idx = (y * size + x) * 4;
            if mask[y * size + x] {
                rgba[idx] = fr;
                rgba[idx + 1] = fg;
                rgba[idx + 2] = fb;
                rgba[idx + 3] = 255;
            } else {
                let mut border = false;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let nx = x as i32 + dx;
                        let ny = y as i32 + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < size && (ny as usize) < size
                            && mask[ny as usize * size + nx as usize]
                        {
                            border = true;
                        }
                    }
                }
                if border {
                    rgba[idx] = outline.0;
                    rgba[idx + 1] = outline.1;
                    rgba[idx + 2] = outline.2;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }

    Icon::from_rgba(rgba, size as u32, size as u32).map_err(|e| anyhow::anyhow!("Failed to create icon: {}", e))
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
