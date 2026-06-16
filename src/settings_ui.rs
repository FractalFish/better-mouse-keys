//! Settings UI — egui-based configuration window

use crate::config::{canonical_combo, Binding, Config};
use eframe::egui;
use egui::{Color32, Modifiers, Pos2, Sense, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use winit::platform::windows::EventLoopBuilderExtWindows;

static SETTINGS_OPEN: AtomicBool = AtomicBool::new(false);

// ── Bind target ───────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq, Debug)]
enum BindTarget {
    MoveUp, MoveDown, MoveLeft, MoveRight,
    MoveUpLeft, MoveUpRight, MoveDownLeft, MoveDownRight,
    FastModifier, SlowModifier, ToggleModeKey,
    LeftClick, RightClick, MiddleClick, DoubleClick,
    ScrollUp, ScrollDown, ScrollLeft, ScrollRight,
}

// ── Listen state ──────────────────────────────────────────────────────────────

#[derive(Default)]
struct ListenState {
    /// Keys accumulated (in press order) — never shrinks during a session
    accumulated: Vec<String>,
    /// Non-modifier keys currently held
    held_nonmod: HashSet<String>,
    /// Modifier state as of the previous frame
    prev_mods: Modifiers,
}

impl ListenState {
    fn reset(&mut self) {
        self.accumulated.clear();
        self.held_nonmod.clear();
        self.prev_mods = Modifiers::default();
    }

    /// Returns true when the user has built a combo and released everything
    fn is_complete(&self) -> bool {
        !self.accumulated.is_empty()
            && self.held_nonmod.is_empty()
            && !self.prev_mods.any()
    }

    fn live_display(&self) -> String {
        if self.accumulated.is_empty() {
            "hold keys…".to_string()
        } else {
            self.accumulated.join("+")
        }
    }

    fn finalize(&self) -> String {
        canonical_combo(&self.accumulated)
    }
}

// ── open_settings_window ──────────────────────────────────────────────────────

pub fn open_settings_window(config: Config, reload_tx: mpsc::Sender<Config>) {
    if SETTINGS_OPEN
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let options = eframe::NativeOptions {
                viewport: egui::ViewportBuilder::default()
                    .with_title("Better Mouse Keys — Settings")
                    .with_inner_size([540.0, 780.0])
                    .with_resizable(true)
                    .with_maximize_button(false),
                event_loop_builder: Some(Box::new(|builder| {
                    builder.with_any_thread(true);
                })),
                ..Default::default()
            };
            let _ = eframe::run_native(
                "Better Mouse Keys Settings",
                options,
                Box::new(move |_cc| Ok(Box::new(SettingsApp::new(config, reload_tx)))),
            );
        }));
        if let Err(e) = result {
            log::error!("Settings window panicked: {:?}", e);
        }
        SETTINGS_OPEN.store(false, Ordering::SeqCst);
    });
}

// ── SettingsApp ───────────────────────────────────────────────────────────────

struct SettingsApp {
    config: Config,
    reload_tx: mpsc::Sender<Config>,
    status: Option<String>,
    listening: Option<BindTarget>,
    listen: ListenState,
}

impl SettingsApp {
    fn new(config: Config, reload_tx: mpsc::Sender<Config>) -> Self {
        Self {
            config,
            reload_tx,
            status: None,
            listening: None,
            listen: ListenState::default(),
        }
    }

    fn cancel_listen(&mut self) {
        self.listening = None;
        self.listen.reset();
    }

    fn apply_combo(&mut self, combo: String) {
        let k = &mut self.config.keys;
        let push_if_new = |list: &mut Vec<Binding>, combo: String| {
            if !list.iter().any(|b| b.combo == combo) {
                list.push(Binding::new(combo));
            }
        };
        match self.listening.clone() {
            Some(BindTarget::MoveUp)        => push_if_new(&mut k.move_up, combo),
            Some(BindTarget::MoveDown)      => push_if_new(&mut k.move_down, combo),
            Some(BindTarget::MoveLeft)      => push_if_new(&mut k.move_left, combo),
            Some(BindTarget::MoveRight)     => push_if_new(&mut k.move_right, combo),
            Some(BindTarget::MoveUpLeft)    => push_if_new(&mut k.move_up_left, combo),
            Some(BindTarget::MoveUpRight)   => push_if_new(&mut k.move_up_right, combo),
            Some(BindTarget::MoveDownLeft)  => push_if_new(&mut k.move_down_left, combo),
            Some(BindTarget::MoveDownRight) => push_if_new(&mut k.move_down_right, combo),
            Some(BindTarget::FastModifier)  => k.fast_modifier.combo = combo,
            Some(BindTarget::SlowModifier)  => k.slow_modifier.combo = combo,
            Some(BindTarget::ToggleModeKey) => k.toggle_mode.combo = combo,
            Some(BindTarget::LeftClick)     => k.left_click.combo = combo,
            Some(BindTarget::RightClick)    => k.right_click.combo = combo,
            Some(BindTarget::MiddleClick)   => k.middle_click.combo = combo,
            Some(BindTarget::DoubleClick)   => k.double_click.combo = combo,
            Some(BindTarget::ScrollUp)      => k.scroll_up.combo = combo,
            Some(BindTarget::ScrollDown)    => k.scroll_down.combo = combo,
            Some(BindTarget::ScrollLeft)    => k.scroll_left.combo = combo,
            Some(BindTarget::ScrollRight)   => k.scroll_right.combo = combo,
            None => {}
        }
        self.listening = None;
        self.listen.reset();
    }

    /// Build a map: combo_string → list of field labels that use it (for conflict detection)
    fn conflict_map(&self) -> HashMap<String, Vec<&'static str>> {
        let mut map: HashMap<String, Vec<&'static str>> = HashMap::new();
        let k = &self.config.keys;

        let ins = |map: &mut HashMap<String, Vec<&'static str>>, label: &'static str, b: &Binding| {
            if b.is_active() { map.entry(b.combo.clone()).or_default().push(label); }
        };

        for b in &k.move_up        { ins(&mut map, "Up",         b); }
        for b in &k.move_down      { ins(&mut map, "Down",       b); }
        for b in &k.move_left      { ins(&mut map, "Left",       b); }
        for b in &k.move_right     { ins(&mut map, "Right",      b); }
        for b in &k.move_up_left   { ins(&mut map, "Up-Left",    b); }
        for b in &k.move_up_right  { ins(&mut map, "Up-Right",   b); }
        for b in &k.move_down_left { ins(&mut map, "Down-Left",  b); }
        for b in &k.move_down_right{ ins(&mut map, "Down-Right", b); }
        ins(&mut map, "Fast modifier",  &k.fast_modifier);
        ins(&mut map, "Slow modifier",  &k.slow_modifier);
        ins(&mut map, "Toggle mode",    &k.toggle_mode);
        ins(&mut map, "Left click",     &k.left_click);
        ins(&mut map, "Right click",    &k.right_click);
        ins(&mut map, "Middle click",   &k.middle_click);
        ins(&mut map, "Double click",   &k.double_click);
        ins(&mut map, "Scroll up",      &k.scroll_up);
        ins(&mut map, "Scroll down",    &k.scroll_down);
        ins(&mut map, "Scroll left",    &k.scroll_left);
        ins(&mut map, "Scroll right",   &k.scroll_right);

        // Only keep entries with conflicts (> 1 user)
        map.retain(|_, v| v.len() > 1);
        map
    }

    /// Returns conflict label for a given combo, if any
    fn conflict_for<'a>(
        conflicts: &'a HashMap<String, Vec<&'static str>>,
        combo: &str,
    ) -> Option<&'a Vec<&'static str>> {
        if combo.is_empty() { return None; }
        conflicts.get(combo)
    }
}

// ── eframe::App ───────────────────────────────────────────────────────────────

impl eframe::App for SettingsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // ── Event-based combo capture ──────────────────────────────────────
        if self.listening.is_some() {
            let mut cancel = false;
            let mut finalized: Option<String> = None;

            ctx.input(|i| {
                let curr_mods = i.modifiers;
                let prev_mods = self.listen.prev_mods;

                // Detect modifier key changes between frames.
                // NOTE: egui's `command` field equals `ctrl` on Windows — do NOT use it
                // for Win-key detection or it will spuriously add "Win" to every Ctrl combo.
                for (name, now, was) in [
                    ("Ctrl",  curr_mods.ctrl,  prev_mods.ctrl),
                    ("Shift", curr_mods.shift, prev_mods.shift),
                    ("Alt",   curr_mods.alt,   prev_mods.alt),
                ] {
                    if now && !was {
                        // Modifier just pressed
                        let n = name.to_string();
                        if !self.listen.accumulated.contains(&n) {
                            self.listen.accumulated.push(n);
                        }
                    }
                    // Modifier release is detected via is_complete() below
                }
                self.listen.prev_mods = curr_mods;

                // Non-modifier key events
                for event in &i.events {
                    if let egui::Event::Key { key, pressed, repeat: false, .. } = event {
                        if *key == egui::Key::Escape {
                            cancel = true;
                            return;
                        }
                        if let Some(name) = egui_key_to_name(key) {
                            let n = name.to_string();
                            if *pressed {
                                if !self.listen.accumulated.contains(&n) {
                                    self.listen.accumulated.push(n.clone());
                                }
                                self.listen.held_nonmod.insert(n);
                            } else {
                                self.listen.held_nonmod.remove(&n);
                            }
                        }
                    }
                }
            });

            if cancel {
                self.cancel_listen();
            } else if self.listen.is_complete() {
                finalized = Some(self.listen.finalize());
            }

            if let Some(combo) = finalized {
                self.apply_combo(combo);
            }

            ctx.request_repaint();
        }

        // ── Build conflict map + live display string once per frame ──────
        let conflicts = self.conflict_map();
        let live_display = self.listen.live_display();

        // ── UI ────────────────────────────────────────────────────────────
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Better Mouse Keys — Settings");

            if self.listening.is_some() {
                ui.add_space(2.0);
                ui.colored_label(
                    Color32::from_rgb(255, 210, 60),
                    "⌨  Release all keys to set  ·  Esc to cancel",
                );
            } else if !conflicts.is_empty() {
                ui.colored_label(
                    Color32::from_rgb(255, 120, 40),
                    format!("⚠  {} conflict(s) detected — see highlighted fields", conflicts.len()),
                );
            }

            ui.separator();

            egui::ScrollArea::vertical().show(ui, |ui| {
                // ── Movement Keys ─────────────────────────────────────────
                egui::CollapsingHeader::new("Movement Keys")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.small("＋ adds a key combo for that direction  ·  click a chip's ✕ to remove");
                        ui.add_space(4.0);
                        let listening = &mut self.listening;
                        let k = &mut self.config.keys;
                        egui::Grid::new("mv").num_columns(2).min_col_width(90.0).spacing([8.0, 6.0]).show(ui, |ui| {
                            key_list_row(ui, "Up",         &mut k.move_up,         BindTarget::MoveUp,        listening, &conflicts, &live_display);
                            key_list_row(ui, "Down",       &mut k.move_down,       BindTarget::MoveDown,      listening, &conflicts, &live_display);
                            key_list_row(ui, "Left",       &mut k.move_left,       BindTarget::MoveLeft,      listening, &conflicts, &live_display);
                            key_list_row(ui, "Right",      &mut k.move_right,      BindTarget::MoveRight,     listening, &conflicts, &live_display);
                            key_list_row(ui, "Up-Left",    &mut k.move_up_left,    BindTarget::MoveUpLeft,    listening, &conflicts, &live_display);
                            key_list_row(ui, "Up-Right",   &mut k.move_up_right,   BindTarget::MoveUpRight,   listening, &conflicts, &live_display);
                            key_list_row(ui, "Down-Left",  &mut k.move_down_left,  BindTarget::MoveDownLeft,  listening, &conflicts, &live_display);
                            key_list_row(ui, "Down-Right", &mut k.move_down_right, BindTarget::MoveDownRight, listening, &conflicts, &live_display);
                        });
                    });

                ui.add_space(6.0);

                // ── Speed Modifiers ───────────────────────────────────────
                egui::CollapsingHeader::new("Speed Modifiers")
                    .default_open(true)
                    .show(ui, |ui| {
                        let listening = &mut self.listening;
                        let k = &mut self.config.keys;
                        egui::Grid::new("mods").num_columns(2).min_col_width(90.0).spacing([8.0, 6.0]).show(ui, |ui| {
                            key_bind_row(ui, "Fast (hold)",  &mut k.fast_modifier,   BindTarget::FastModifier,  listening, &conflicts, &live_display);
                            key_bind_row(ui, "Slow (hold)",  &mut k.slow_modifier,   BindTarget::SlowModifier,  listening, &conflicts, &live_display);
                            key_bind_row(ui, "Toggle Mode",  &mut k.toggle_mode,     BindTarget::ToggleModeKey, listening, &conflicts, &live_display);
                        });
                    });

                ui.add_space(6.0);

                // ── Action Keys ───────────────────────────────────────────
                egui::CollapsingHeader::new("Action Keys")
                    .default_open(true)
                    .show(ui, |ui| {
                        let listening = &mut self.listening;
                        let k = &mut self.config.keys;
                        egui::Grid::new("act").num_columns(2).min_col_width(90.0).spacing([8.0, 6.0]).show(ui, |ui| {
                            key_bind_row(ui, "Left Click",   &mut k.left_click,   BindTarget::LeftClick,   listening, &conflicts, &live_display);
                            key_bind_row(ui, "Right Click",  &mut k.right_click,  BindTarget::RightClick,  listening, &conflicts, &live_display);
                            key_bind_row(ui, "Middle Click", &mut k.middle_click, BindTarget::MiddleClick, listening, &conflicts, &live_display);
                            key_bind_row(ui, "Double Click", &mut k.double_click, BindTarget::DoubleClick, listening, &conflicts, &live_display);
                            key_bind_row(ui, "Scroll Up",    &mut k.scroll_up,    BindTarget::ScrollUp,    listening, &conflicts, &live_display);
                            key_bind_row(ui, "Scroll Down",  &mut k.scroll_down,  BindTarget::ScrollDown,  listening, &conflicts, &live_display);
                            key_bind_row(ui, "Scroll Left",  &mut k.scroll_left,  BindTarget::ScrollLeft,  listening, &conflicts, &live_display);
                            key_bind_row(ui, "Scroll Right", &mut k.scroll_right, BindTarget::ScrollRight, listening, &conflicts, &live_display);
                        });
                    });

                ui.add_space(6.0);

                // ── Speed ─────────────────────────────────────────────────
                egui::CollapsingHeader::new("Speed")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.add(egui::Slider::new(&mut self.config.speed.base_speed, 100.0..=3000.0).text("Base Speed (px/s)"));
                        ui.add(egui::Slider::new(&mut self.config.speed.fast_multiplier, 1.0..=10.0).text("Fast Multiplier"));
                        ui.add(egui::Slider::new(&mut self.config.speed.slow_multiplier, 0.01..=1.0).text("Slow Multiplier"));

                        let mut accel_ms = self.config.speed.acceleration_time_ms as f64;
                        if ui.add(egui::Slider::new(&mut accel_ms, 0.0..=1000.0).text("Acceleration Time (ms)")).changed() {
                            self.config.speed.acceleration_time_ms = accel_ms as u64;
                        }

                        ui.add(egui::Slider::new(&mut self.config.speed.acceleration_curve, 0.5..=5.0).text("Accel Curve"));
                        ui.add(egui::Slider::new(&mut self.config.speed.deceleration_curve, 0.5..=5.0).text("Decel Curve"));

                        let mut decel_ms = self.config.speed.deceleration_time_ms as f64;
                        if ui.add(egui::Slider::new(&mut decel_ms, 0.0..=1000.0).text("Decel Time (ms)")).changed() {
                            self.config.speed.deceleration_time_ms = decel_ms as u64;
                        }

                        let mut min_pct = self.config.speed.min_speed_fraction * 100.0;
                        if ui.add(egui::Slider::new(&mut min_pct, 0.0..=80.0).text("Starting Speed (%)").suffix("%")).changed() {
                            self.config.speed.min_speed_fraction = min_pct / 100.0;
                        }
                        ui.small("Starting Speed: how fast the cursor begins moving (0% = from rest)");

                        ui.add_space(6.0);
                        draw_accel_curve(
                            ui,
                            self.config.speed.acceleration_curve,
                            self.config.speed.acceleration_time_ms,
                            self.config.speed.deceleration_curve,
                            self.config.speed.deceleration_time_ms,
                            self.config.speed.min_speed_fraction,
                        );
                    });

                ui.add_space(6.0);

                // ── Smoothing & FPS ───────────────────────────────────────
                egui::CollapsingHeader::new("Smoothing & FPS")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.add(egui::Slider::new(&mut self.config.interpolation.direction_smoothing, 0.01..=1.0).text("Direction Smoothing"));
                        ui.checkbox(&mut self.config.interpolation.auto_detect_fps, "Auto-detect display refresh rate");
                        if !self.config.interpolation.auto_detect_fps {
                            let mut fps = self.config.interpolation.target_fps as f64;
                            if ui.add(egui::Slider::new(&mut fps, 30.0..=360.0).text("Target FPS")).changed() {
                                self.config.interpolation.target_fps = fps as u32;
                            }
                        }
                    });

                ui.add_space(6.0);

                // ── Misc ──────────────────────────────────────────────────
                egui::CollapsingHeader::new("Misc")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.checkbox(&mut self.config.start_enabled, "Start with mouse keys enabled");
                        ui.checkbox(&mut self.config.show_notifications, "Show tray notifications");
                    });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    if ui.button("  Save & Apply  ").clicked() {
                        match self.config.save() {
                            Ok(()) => {
                                let _ = self.reload_tx.send(self.config.clone());
                                self.status = Some("Saved and applied.".to_string());
                            }
                            Err(e) => self.status = Some(format!("Save failed: {e}")),
                        }
                    }
                    if ui.button("Reset to Defaults").clicked() {
                        self.config = Config::default();
                        self.status = Some("Reset to defaults — click Save & Apply to confirm.".to_string());
                    }
                });

                if let Some(ref msg) = self.status {
                    ui.label(msg);
                }
            });
        });
    }
}

// ── Widget helpers ────────────────────────────────────────────────────────────

/// Single-key binding row: enable toggle + bind button + clear
fn key_bind_row(
    ui: &mut egui::Ui,
    label: &str,
    binding: &mut Binding,
    target: BindTarget,
    listening: &mut Option<BindTarget>,
    conflicts: &HashMap<String, Vec<&'static str>>,
    live: &str,
) {
    ui.label(label);
    ui.horizontal(|ui| {
        // Enable/disable toggle
        let was_enabled = binding.enabled;
        let toggle_color = if binding.enabled { Color32::from_rgb(60, 160, 60) } else { Color32::from_gray(80) };
        let toggle_label = if binding.enabled { "●" } else { "○" };
        if ui.add(egui::Button::new(toggle_label).fill(toggle_color).min_size(Vec2::new(20.0, 20.0))).on_hover_text(
            if binding.enabled { "Enabled — click to disable" } else { "Disabled — click to enable" }
        ).clicked() {
            binding.enabled = !was_enabled;
        }

        if listening.as_ref() == Some(&target) {
            let display = if live.is_empty() { "hold keys…" } else { live };
            let btn = egui::Button::new(
                egui::RichText::new(format!("  {}  ", display))
                    .color(Color32::from_rgb(255, 210, 60))
                    .monospace()
            ).fill(Color32::from_rgb(55, 45, 15));
            if ui.add(btn).clicked() { *listening = None; }
        } else {
            let has_conflict = SettingsApp::conflict_for(conflicts, &binding.combo).is_some();
            let display = if binding.combo.is_empty() { "— unbound —" } else { &binding.combo };
            let fill = if has_conflict {
                Color32::from_rgb(80, 40, 10)
            } else if binding.combo.is_empty() {
                Color32::from_gray(40)
            } else {
                Color32::from_gray(58)
            };
            let mut text = egui::RichText::new(format!("  {}  ", display)).monospace();
            if !binding.enabled { text = text.color(Color32::from_gray(100)); }
            let btn = egui::Button::new(text).fill(fill);
            let mut resp = ui.add(btn).on_hover_text("Click to rebind");
            if has_conflict {
                if let Some(users) = SettingsApp::conflict_for(conflicts, &binding.combo) {
                    resp = resp.on_hover_text(format!("⚠ Conflict: also bound to: {}", users.join(", ")));
                }
            }
            if resp.clicked() { *listening = Some(target); }

            if !binding.combo.is_empty() {
                if ui.small_button("✕").on_hover_text("Clear binding").clicked() {
                    binding.combo.clear();
                }
            }
        }
    });
    ui.end_row();
}

/// Multi-key list row (movement directions): enable per-chip + chips + add button
fn key_list_row(
    ui: &mut egui::Ui,
    label: &str,
    bindings: &mut Vec<Binding>,
    target: BindTarget,
    listening: &mut Option<BindTarget>,
    conflicts: &HashMap<String, Vec<&'static str>>,
    live: &str,
) {
    ui.label(label);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;

        let mut remove_idx: Option<usize> = None;

        for (i, b) in bindings.iter_mut().enumerate() {
            // Enable/disable dot
            let dot = if b.enabled { "●" } else { "○" };
            let dot_col = if b.enabled { Color32::from_rgb(60, 160, 60) } else { Color32::from_gray(80) };
            if ui.add(egui::Button::new(dot).fill(dot_col).min_size(Vec2::new(16.0, 16.0))).clicked() {
                b.enabled = !b.enabled;
            }

            let has_conflict = SettingsApp::conflict_for(conflicts, &b.combo).is_some();
            let chip_bg = if has_conflict { Color32::from_rgb(80, 40, 10) } else { Color32::from_gray(58) };
            let text_col = if b.enabled { Color32::from_gray(220) } else { Color32::from_gray(110) };

            // Chip label
            let chip_label = egui::RichText::new(format!(" {} ✕", b.combo)).monospace().color(text_col);
            let chip = egui::Button::new(chip_label).fill(chip_bg);
            let mut resp = ui.add(chip).on_hover_text("Click to remove");
            if has_conflict {
                if let Some(users) = SettingsApp::conflict_for(conflicts, &b.combo) {
                    resp = resp.on_hover_text(format!("⚠ Conflict: {}", users.join(", ")));
                }
            }
            if resp.clicked() { remove_idx = Some(i); }
        }
        if let Some(idx) = remove_idx { bindings.remove(idx); }

        // Add button or listening indicator
        if listening.as_ref() == Some(&target) {
            let display = if live.is_empty() { "hold keys…" } else { live };
            let btn = egui::Button::new(
                egui::RichText::new(format!("  {}  ", display))
                    .color(Color32::from_rgb(255, 210, 60))
                    .monospace()
            ).fill(Color32::from_rgb(55, 45, 15));
            if ui.add(btn).clicked() { *listening = None; }
        } else if ui.small_button("＋").on_hover_text("Add a key combo").clicked() {
            *listening = Some(target);
        }
    });
    ui.end_row();
}

// ── Acceleration curve graph ──────────────────────────────────────────────────

fn draw_accel_curve(
    ui: &mut egui::Ui,
    accel_curve: f64,
    accel_ms: u64,
    decel_curve: f64,
    decel_ms: u64,
    min_speed: f64,
) {
    let w = ui.available_width().min(480.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 100.0), Sense::hover());
    if !ui.is_rect_visible(rect) { return; }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_gray(28));
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0, Color32::from_gray(50)));

    let pad = 2.0f32;
    let inner = egui::Rect::from_min_max(
        Pos2::new(rect.left() + pad, rect.top() + pad),
        Pos2::new(rect.right() - pad, rect.bottom() - pad),
    );

    // Grid lines
    for frac in [0.25f32, 0.5, 0.75] {
        let y = inner.top() + inner.height() * (1.0 - frac);
        painter.line_segment(
            [Pos2::new(inner.left(), y), Pos2::new(inner.right(), y)],
            Stroke::new(1.0, Color32::from_gray(40)),
        );
    }

    // Proportion of graph width for each phase
    let total_ms = (accel_ms + decel_ms).max(1) as f64;
    let accel_frac = accel_ms as f64 / total_ms;
    let decel_frac = 1.0 - accel_frac;

    // Separator between phases
    let sep_x = inner.left() + inner.width() * accel_frac as f32;
    painter.line_segment(
        [Pos2::new(sep_x, inner.top()), Pos2::new(sep_x, inner.bottom())],
        Stroke::new(1.0, Color32::from_rgba_premultiplied(200, 200, 80, 100)),
    );

    const STEPS: usize = 200;
    let min = min_speed.clamp(0.0, 1.0) as f32;

    let speed_at = |i: usize| -> f32 {
        let x_frac = i as f64 / STEPS as f64; // 0..1 over full graph
        if x_frac <= accel_frac {
            // Acceleration half: min_speed → 1.0
            let t = if accel_frac > 0.0 { x_frac / accel_frac } else { 1.0 };
            let s = t.powf(accel_curve) as f32;
            min + (1.0 - min) * s
        } else {
            // Deceleration half: 1.0 → 0.0
            let t = if decel_frac > 0.0 { (x_frac - accel_frac) / decel_frac } else { 1.0 };
            let s = t.powf(decel_curve) as f32;
            1.0 - s
        }
    };

    let pts: Vec<Pos2> = (0..=STEPS).map(|i| {
        let x = inner.left() + inner.width() * (i as f32 / STEPS as f32);
        let y = inner.bottom() - inner.height() * speed_at(i);
        Pos2::new(x, y)
    }).collect();

    // Fill under curve
    for p in &pts {
        painter.line_segment(
            [*p, Pos2::new(p.x, inner.bottom())],
            Stroke::new(1.0, Color32::from_rgba_premultiplied(80, 140, 220, 18)),
        );
    }
    // Curve line
    for w in pts.windows(2) {
        painter.line_segment([w[0], w[1]], Stroke::new(2.0, Color32::from_rgb(90, 170, 255)));
    }
    // Min-speed baseline (dotted visual hint)
    if min > 0.001 {
        let y_min = inner.bottom() - inner.height() * min;
        painter.line_segment(
            [Pos2::new(inner.left(), y_min), Pos2::new(sep_x, y_min)],
            Stroke::new(1.0, Color32::from_rgba_premultiplied(255, 200, 60, 120)),
        );
    }

    // Labels
    let font = egui::FontId::proportional(9.5);
    let lc = Color32::from_gray(130);
    let yc = Color32::from_rgba_premultiplied(200, 200, 80, 200);
    painter.text(Pos2::new(inner.left() + 2.0, inner.bottom() - 1.0), egui::Align2::LEFT_BOTTOM, "0", font.clone(), lc);
    painter.text(Pos2::new(inner.right() - 2.0, inner.top() + 1.0), egui::Align2::RIGHT_TOP, "max speed", font.clone(), lc);

    let accel_label = if accel_ms == 0 { "instant".to_string() } else { format!("{}ms", accel_ms) };
    let decel_label = if decel_ms == 0 { "instant".to_string() } else { format!("{}ms", decel_ms) };
    painter.text(Pos2::new(sep_x - 3.0, inner.bottom() - 1.0), egui::Align2::RIGHT_BOTTOM, &accel_label, font.clone(), yc);
    painter.text(Pos2::new(sep_x + 3.0, inner.bottom() - 1.0), egui::Align2::LEFT_BOTTOM, &decel_label, font.clone(), yc);
}

// ── egui Key → name ───────────────────────────────────────────────────────────

fn egui_key_to_name(key: &egui::Key) -> Option<&'static str> {
    use egui::Key::*;
    Some(match key {
        ArrowUp => "Up", ArrowDown => "Down", ArrowLeft => "Left", ArrowRight => "Right",
        Space => "Space", Enter => "Enter", Tab => "Tab",
        Backspace => "Backspace", Delete => "Delete", Insert => "Insert",
        Home => "Home", End => "End", PageUp => "PageUp", PageDown => "PageDown",
        Escape => return None,
        Minus => "Minus",
        A => "A", B => "B", C => "C", D => "D", E => "E", F => "F",
        G => "G", H => "H", I => "I", J => "J", K => "K", L => "L",
        M => "M", N => "N", O => "O", P => "P", Q => "Q", R => "R",
        S => "S", T => "T", U => "U", V => "V", W => "W", X => "X",
        Y => "Y", Z => "Z",
        Num0 => "0", Num1 => "1", Num2 => "2", Num3 => "3", Num4 => "4",
        Num5 => "5", Num6 => "6", Num7 => "7", Num8 => "8", Num9 => "9",
        F1  => "F1",  F2  => "F2",  F3  => "F3",  F4  => "F4",
        F5  => "F5",  F6  => "F6",  F7  => "F7",  F8  => "F8",
        F9  => "F9",  F10 => "F10", F11 => "F11", F12 => "F12",
        F13 => "F13", F14 => "F14", F15 => "F15", F16 => "F16",
        F17 => "F17", F18 => "F18", F19 => "F19", F20 => "F20",
        _ => return None,
    })
}
