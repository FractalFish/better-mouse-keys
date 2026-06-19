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
                    .with_inner_size([560.0, 720.0])
                    .with_min_inner_size([440.0, 480.0])
                    .with_resizable(true)
                    .with_maximize_button(true),
                event_loop_builder: Some(Box::new(|builder| {
                    builder.with_any_thread(true);
                })),
                ..Default::default()
            };
            let _ = eframe::run_native(
                "Better Mouse Keys Settings",
                options,
                Box::new(move |cc| {
                    setup_style(&cc.egui_ctx);
                    Ok(Box::new(SettingsApp::new(config, reload_tx)))
                }),
            );
        }));
        if let Err(e) = result {
            log::error!("Settings window panicked: {:?}", e);
        }
        SETTINGS_OPEN.store(false, Ordering::SeqCst);
    });
}

// ── Theme ───────────────────────────────────────────────────────────────────────

/// Accent colour used for interactive/active elements.
const ACCENT: Color32 = Color32::from_rgb(96, 152, 248);

/// Apply a coherent dark theme: consistent spacing, rounding, type scale.
fn setup_style(ctx: &egui::Context) {
    use egui::{FontFamily::Proportional, FontFamily::Monospace, FontId, Rounding, TextStyle};

    let mut style = (*ctx.style()).clone();

    // Type scale
    style.text_styles = [
        (TextStyle::Heading,   FontId::new(19.0, Proportional)),
        (TextStyle::Body,      FontId::new(14.0, Proportional)),
        (TextStyle::Button,    FontId::new(14.0, Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, Monospace)),
        (TextStyle::Small,     FontId::new(11.5, Proportional)),
    ]
    .into();

    // Spacing — generous and uniform, scales with content rather than fixed cells
    let sp = &mut style.spacing;
    sp.item_spacing = Vec2::new(10.0, 8.0);
    sp.button_padding = Vec2::new(10.0, 5.0);
    sp.interact_size.y = 26.0;
    sp.indent = 16.0;
    sp.scroll.bar_width = 9.0;
    sp.scroll.bar_inner_margin = 4.0; // content gutter is handled by a frame margin
    sp.scroll.bar_outer_margin = 2.0;

    // Visuals — dark with rounded widgets and a single accent
    let v = &mut style.visuals;
    v.panel_fill = Color32::from_rgb(24, 25, 30);
    v.window_fill = Color32::from_rgb(24, 25, 30);
    v.extreme_bg_color = Color32::from_rgb(16, 17, 21);
    v.faint_bg_color = Color32::from_rgb(32, 34, 40);
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.40);
    v.selection.stroke = Stroke::new(1.0, ACCENT);

    let rounding = Rounding::same(7.0);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.rounding = rounding;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.6));
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);

    ctx.set_style(style);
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
        let panel_fill = ctx.style().visuals.panel_fill;

        // Top bar — title + contextual status, pinned
        egui::TopBottomPanel::top("header")
            .frame(egui::Frame::none().fill(panel_fill).inner_margin(egui::Margin::symmetric(16.0, 12.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Better Mouse Keys");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.listening.is_some() {
                            ui.colored_label(Color32::from_rgb(255, 210, 60), "⌨  Release keys to set · Esc to cancel");
                        } else if !conflicts.is_empty() {
                            ui.colored_label(Color32::from_rgb(255, 140, 60), format!("⚠  {} conflict(s)", conflicts.len()));
                        }
                    });
                });
            });

        // Bottom bar — pinned actions + status
        egui::TopBottomPanel::bottom("actions")
            .frame(egui::Frame::none().fill(panel_fill).inner_margin(egui::Margin::symmetric(16.0, 10.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Save & Apply").strong().color(Color32::WHITE)).fill(ACCENT)).clicked() {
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
                    if let Some(msg) = self.status.clone() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(msg).color(Color32::from_gray(170))).truncate());
                        });
                    }
                });
            });

        // Central scrollable content — fills the remaining space on resize
        egui::CentralPanel::default()
            .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(16.0, 12.0)).fill(ctx.style().visuals.window_fill))
            .show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                // Inset the content from the right edge so the scrollbar never
                // overlaps right-anchored controls (clear buttons, sliders).
                egui::Frame::none()
                    .inner_margin(egui::Margin { left: 0.0, right: 14.0, top: 0.0, bottom: 0.0 })
                    .show(ui, |ui| {
                // ── Movement Keys ─────────────────────────────────────────
                egui::CollapsingHeader::new("Movement Keys")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.small("＋ adds a key combo for that direction  ·  click a chip's ✕ to remove");
                        ui.add_space(4.0);
                        let listening = &mut self.listening;
                        let k = &mut self.config.keys;
                        key_list_row(ui, "Up",         &mut k.move_up,         BindTarget::MoveUp,        listening, &conflicts, &live_display);
                        key_list_row(ui, "Down",       &mut k.move_down,       BindTarget::MoveDown,      listening, &conflicts, &live_display);
                        key_list_row(ui, "Left",       &mut k.move_left,       BindTarget::MoveLeft,      listening, &conflicts, &live_display);
                        key_list_row(ui, "Right",      &mut k.move_right,      BindTarget::MoveRight,     listening, &conflicts, &live_display);
                        key_list_row(ui, "Up-Left",    &mut k.move_up_left,    BindTarget::MoveUpLeft,    listening, &conflicts, &live_display);
                        key_list_row(ui, "Up-Right",   &mut k.move_up_right,   BindTarget::MoveUpRight,   listening, &conflicts, &live_display);
                        key_list_row(ui, "Down-Left",  &mut k.move_down_left,  BindTarget::MoveDownLeft,  listening, &conflicts, &live_display);
                        key_list_row(ui, "Down-Right", &mut k.move_down_right, BindTarget::MoveDownRight, listening, &conflicts, &live_display);
                    });

                ui.add_space(6.0);

                // ── Speed Modifiers ───────────────────────────────────────
                egui::CollapsingHeader::new("Speed Modifiers")
                    .default_open(true)
                    .show(ui, |ui| {
                        let listening = &mut self.listening;
                        let k = &mut self.config.keys;
                        key_bind_row(ui, "Fast (hold)",  &mut k.fast_modifier,   BindTarget::FastModifier,  listening, &conflicts, &live_display);
                        key_bind_row(ui, "Slow (hold)",  &mut k.slow_modifier,   BindTarget::SlowModifier,  listening, &conflicts, &live_display);
                        key_bind_row(ui, "Toggle Mode",  &mut k.toggle_mode,     BindTarget::ToggleModeKey, listening, &conflicts, &live_display);
                    });

                ui.add_space(6.0);

                // ── Action Keys ───────────────────────────────────────────
                egui::CollapsingHeader::new("Action Keys")
                    .default_open(true)
                    .show(ui, |ui| {
                        let listening = &mut self.listening;
                        let k = &mut self.config.keys;
                        key_bind_row(ui, "Left Click",   &mut k.left_click,   BindTarget::LeftClick,   listening, &conflicts, &live_display);
                        key_bind_row(ui, "Right Click",  &mut k.right_click,  BindTarget::RightClick,  listening, &conflicts, &live_display);
                        key_bind_row(ui, "Middle Click", &mut k.middle_click, BindTarget::MiddleClick, listening, &conflicts, &live_display);
                        key_bind_row(ui, "Double Click", &mut k.double_click, BindTarget::DoubleClick, listening, &conflicts, &live_display);
                        key_bind_row(ui, "Scroll Up",    &mut k.scroll_up,    BindTarget::ScrollUp,    listening, &conflicts, &live_display);
                        key_bind_row(ui, "Scroll Down",  &mut k.scroll_down,  BindTarget::ScrollDown,  listening, &conflicts, &live_display);
                        key_bind_row(ui, "Scroll Left",  &mut k.scroll_left,  BindTarget::ScrollLeft,  listening, &conflicts, &live_display);
                        key_bind_row(ui, "Scroll Right", &mut k.scroll_right, BindTarget::ScrollRight, listening, &conflicts, &live_display);
                    });

                ui.add_space(6.0);

                // ── Speed ─────────────────────────────────────────────────
                egui::CollapsingHeader::new("Speed")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.spacing_mut().slider_width = (ui.available_width() - 230.0).max(160.0);
                        let sp = &mut self.config.speed;

                        ui.add(egui::Slider::new(&mut sp.base_speed, 100.0..=3000.0).text("Base speed (px/s)"));
                        ui.add(egui::Slider::new(&mut sp.fast_multiplier, 1.0..=10.0).suffix("×").text("Fast multiplier"));
                        ui.add(egui::Slider::new(&mut sp.slow_multiplier, 0.01..=1.0).suffix("×").text("Slow multiplier"));

                        // A single "Ramp time" drives both acceleration and deceleration.
                        // They remain separate config fields, so they can still be tuned
                        // independently by hand-editing config.json.
                        let mut ramp_ms = sp.acceleration_time_ms.max(sp.deceleration_time_ms) as f64;
                        if ui.add(egui::Slider::new(&mut ramp_ms, 0.0..=1000.0).suffix(" ms").text("Ramp time")).changed() {
                            sp.acceleration_time_ms = ramp_ms as u64;
                            sp.deceleration_time_ms = ramp_ms as u64;
                        }

                        ui.add(egui::Slider::new(&mut sp.acceleration_curve, 0.5..=5.0).text("Accel curve"));
                        ui.add(egui::Slider::new(&mut sp.deceleration_curve, 0.5..=5.0).text("Decel curve"));

                        let mut min_pct = sp.min_speed_fraction * 100.0;
                        if ui.add(egui::Slider::new(&mut min_pct, 0.0..=80.0).suffix("%").text("Starting speed")).changed() {
                            sp.min_speed_fraction = min_pct / 100.0;
                        }
                        ui.small("How fast the cursor begins moving (0% = from rest)");

                        ui.add_space(10.0);
                        draw_accel_curve(ui, sp);
                    });

                ui.add_space(6.0);

                // ── Smoothing & FPS ───────────────────────────────────────
                egui::CollapsingHeader::new("Smoothing & FPS")
                    .default_open(true)
                    .show(ui, |ui| {
                        ui.spacing_mut().slider_width = (ui.available_width() - 230.0).max(160.0);
                        ui.add(egui::Slider::new(&mut self.config.interpolation.direction_smoothing, 0.01..=1.0).text("Direction smoothing"));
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

                ui.add_space(4.0);
                });
            });
        });
    }
}

// ── Widget helpers ────────────────────────────────────────────────────────────

/// Fixed-width, left-aligned label column so every row's controls line up.
fn row_label(ui: &mut egui::Ui, text: &str) {
    let h = ui.spacing().interact_size.y;
    let w = (ui.available_width() * 0.30).clamp(92.0, 180.0);
    ui.allocate_ui_with_layout(Vec2::new(w, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_width(w);
        ui.add(egui::Label::new(text).truncate());
    });
}

/// A clickable status dot, drawn with the painter (no font glyph). Filled when
/// enabled, a hollow ring when disabled. Returns the click response.
fn dot_toggle(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
    let c = rect.center();
    let p = ui.painter();
    if enabled {
        p.circle_filled(c, 5.0, Color32::from_rgb(76, 184, 100));
    } else {
        p.circle_stroke(c, 4.6, Stroke::new(1.7, Color32::from_gray(130)));
    }
    resp.on_hover_text(if enabled { "Enabled — click to disable" } else { "Disabled — click to enable" })
}

/// A clickable "X", drawn with the painter. Returns the click response.
fn x_button(ui: &mut egui::Ui, hover: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
    let col = if resp.hovered() { Color32::from_gray(235) } else { Color32::from_gray(150) };
    let m = 4.5;
    let p = ui.painter();
    p.line_segment([egui::pos2(rect.left() + m, rect.top() + m), egui::pos2(rect.right() - m, rect.bottom() - m)], Stroke::new(1.7, col));
    p.line_segment([egui::pos2(rect.right() - m, rect.top() + m), egui::pos2(rect.left() + m, rect.bottom() - m)], Stroke::new(1.7, col));
    resp.on_hover_text(hover)
}

/// A small "+" pill that reads as an empty key slot — click to bind a new key.
fn add_slot(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 23.0), Sense::click());
    let bg = if active || resp.hovered() { Color32::from_gray(52) } else { Color32::from_gray(34) };
    let p = ui.painter();
    p.rect_filled(rect, egui::Rounding::same(11.0), bg);
    let c = rect.center();
    let arm = 5.0;
    let col = ACCENT;
    p.line_segment([egui::pos2(c.x - arm, c.y), egui::pos2(c.x + arm, c.y)], Stroke::new(1.9, col));
    p.line_segment([egui::pos2(c.x, c.y - arm), egui::pos2(c.x, c.y + arm)], Stroke::new(1.9, col));
    resp.on_hover_text("Bind another key")
}

/// Single-key binding row: label · enable dot · bind field (fills) · clear.
fn key_bind_row(
    ui: &mut egui::Ui,
    label: &str,
    binding: &mut Binding,
    target: BindTarget,
    listening: &mut Option<BindTarget>,
    conflicts: &HashMap<String, Vec<&'static str>>,
    live: &str,
) {
    ui.horizontal(|ui| {
        row_label(ui, label);
        if dot_toggle(ui, binding.enabled).clicked() {
            binding.enabled = !binding.enabled;
        }

        let is_listening = listening.as_ref() == Some(&target);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let h = ui.spacing().interact_size.y;

            if !is_listening && !binding.combo.is_empty() {
                if x_button(ui, "Clear binding").clicked() {
                    binding.combo.clear();
                }
            }

            let w = ui.available_width();
            if is_listening {
                let display = if live.is_empty() { "hold keys…" } else { live };
                let btn = egui::Button::new(
                    egui::RichText::new(display).color(Color32::from_rgb(255, 210, 60)).monospace(),
                )
                .fill(Color32::from_rgb(58, 48, 16));
                if ui.add_sized([w, h], btn).clicked() {
                    *listening = None;
                }
            } else {
                let has_conflict = SettingsApp::conflict_for(conflicts, &binding.combo).is_some();
                let display = if binding.combo.is_empty() { "— unbound —".to_string() } else { binding.combo.clone() };
                let fill = if has_conflict {
                    Color32::from_rgb(86, 44, 16)
                } else if binding.combo.is_empty() {
                    Color32::from_gray(44)
                } else {
                    Color32::from_gray(56)
                };
                let mut text = egui::RichText::new(display).monospace();
                if !binding.enabled {
                    text = text.color(Color32::from_gray(120));
                }
                let mut resp = ui.add_sized([w, h], egui::Button::new(text).fill(fill)).on_hover_text("Click to rebind");
                if let Some(users) = SettingsApp::conflict_for(conflicts, &binding.combo) {
                    resp = resp.on_hover_text(format!("⚠ Also bound to: {}", users.join(", ")));
                }
                if resp.clicked() {
                    *listening = Some(target);
                }
            }
        });
    });
}

/// What the user asked of a combo chip this frame.
enum ChipAction { None, ToggleEnabled, Remove }

/// A rounded pill for one key binding: status dot (toggle) · combo · remove (✕).
fn combo_chip(ui: &mut egui::Ui, b: &Binding, conflicts: &HashMap<String, Vec<&'static str>>) -> ChipAction {
    let mut action = ChipAction::None;
    let conflict = SettingsApp::conflict_for(conflicts, &b.combo);

    let bg = if conflict.is_some() {
        Color32::from_rgb(74, 40, 18)
    } else if b.enabled {
        Color32::from_gray(52)
    } else {
        Color32::from_gray(38)
    };
    let dot_col = if b.enabled { Color32::from_rgb(72, 174, 94) } else { Color32::from_gray(110) };
    let text_col = if b.enabled { Color32::from_gray(228) } else { Color32::from_gray(120) };
    let stroke = if conflict.is_some() { Stroke::new(1.0, Color32::from_rgb(232, 132, 60)) } else { Stroke::NONE };

    let _ = dot_col;
    egui::Frame::none()
        .fill(bg)
        .rounding(egui::Rounding::same(11.0))
        .stroke(stroke)
        .inner_margin(egui::Margin { left: 5.0, right: 3.0, top: 2.0, bottom: 2.0 })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;

                if dot_toggle(ui, b.enabled).clicked() {
                    action = ChipAction::ToggleEnabled;
                }

                let resp = ui.label(egui::RichText::new(&b.combo).monospace().color(text_col));
                if let Some(users) = conflict {
                    resp.on_hover_text(format!("⚠ Also bound to: {}", users.join(", ")));
                }

                if x_button(ui, "Remove").clicked() {
                    action = ChipAction::Remove;
                }
            });
        });

    action
}

/// Multi-key list row (movement directions): label · wrapping chips · add.
fn key_list_row(
    ui: &mut egui::Ui,
    label: &str,
    bindings: &mut Vec<Binding>,
    target: BindTarget,
    listening: &mut Option<BindTarget>,
    conflicts: &HashMap<String, Vec<&'static str>>,
    live: &str,
) {
    ui.horizontal_top(|ui| {
        row_label(ui, label);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);

            let mut remove_idx: Option<usize> = None;
            let mut toggle_idx: Option<usize> = None;
            for (i, b) in bindings.iter().enumerate() {
                match combo_chip(ui, b, conflicts) {
                    ChipAction::ToggleEnabled => toggle_idx = Some(i),
                    ChipAction::Remove => remove_idx = Some(i),
                    ChipAction::None => {}
                }
            }
            if let Some(i) = toggle_idx {
                bindings[i].enabled = !bindings[i].enabled;
            }
            if let Some(idx) = remove_idx {
                bindings.remove(idx);
            }

            if listening.as_ref() == Some(&target) {
                let display = if live.is_empty() { "hold keys…" } else { live };
                let btn = egui::Button::new(
                    egui::RichText::new(display).color(Color32::from_rgb(255, 210, 60)).monospace(),
                )
                .fill(Color32::from_rgb(58, 48, 16));
                if ui.add(btn).clicked() {
                    *listening = None;
                }
            } else if add_slot(ui, false).clicked() {
                *listening = Some(target);
            }
        });
    });
}

// ── Acceleration curve graph ──────────────────────────────────────────────────

/// Speed-over-time graph: shows the accel→decel envelope at the slow, normal and
/// fast multipliers, with a px/s vertical axis and a time horizontal axis.
fn draw_accel_curve(ui: &mut egui::Ui, sp: &crate::config::SpeedSettings) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 150.0), Sense::hover());
    if !ui.is_rect_visible(rect) { return; }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, Color32::from_gray(20));
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0, Color32::from_gray(48)));

    // Plot area, leaving room for the axes (labels).
    let plot = egui::Rect::from_min_max(
        Pos2::new(rect.left() + 48.0, rect.top() + 10.0),
        Pos2::new(rect.right() - 10.0, rect.bottom() - 18.0),
    );

    let base = sp.base_speed as f32;
    let fast = (sp.fast_multiplier as f32).max(1.0);
    let slow = (sp.slow_multiplier as f32).clamp(0.0, 1.0);
    let axis_max = (base * fast).max(1.0);

    let accel_ms = sp.acceleration_time_ms as f64;
    let decel_ms = sp.deceleration_time_ms as f64;
    let total = (accel_ms + decel_ms).max(1.0);
    let accel_frac = (accel_ms / total) as f32;
    let decel_frac = 1.0 - accel_frac;
    let min = sp.min_speed_fraction.clamp(0.0, 1.0) as f32;
    let ac = sp.acceleration_curve as f32;
    let dc = sp.deceleration_curve as f32;

    // Envelope shape in 0..1 (min → 1 over accel, 1 → 0 over decel).
    let shape = |xf: f32| -> f32 {
        if xf <= accel_frac {
            let t = if accel_frac > 0.0 { xf / accel_frac } else { 1.0 };
            min + (1.0 - min) * t.powf(ac)
        } else {
            let t = if decel_frac > 0.0 { (xf - accel_frac) / decel_frac } else { 1.0 };
            1.0 - t.powf(dc)
        }
    };

    let px = |xf: f32| plot.left() + plot.width() * xf.clamp(0.0, 1.0);
    let py = |vfrac: f32| plot.bottom() - plot.height() * vfrac.clamp(0.0, 1.0);

    let font = egui::FontId::proportional(10.0);

    // Phase separator
    let sep_x = px(accel_frac);
    painter.line_segment(
        [Pos2::new(sep_x, plot.top()), Pos2::new(sep_x, plot.bottom())],
        Stroke::new(1.0, Color32::from_rgba_premultiplied(200, 200, 80, 70)),
    );

    // Vertical-axis unit + zero
    painter.text(Pos2::new(rect.left() + 6.0, rect.top() + 4.0), egui::Align2::LEFT_TOP, "px/s", font.clone(), Color32::from_gray(110));
    painter.text(Pos2::new(plot.left() - 6.0, plot.bottom()), egui::Align2::RIGHT_CENTER, "0", font.clone(), Color32::from_gray(130));

    // One envelope per multiplier level, scaled to its peak speed.
    const STEPS: usize = 220;
    let levels = [
        (slow,    Color32::from_rgb(90, 195, 140), "slow"),
        (1.0f32,  ACCENT,                          "normal"),
        (fast,    Color32::from_rgb(242, 156, 73),  "fast"),
    ];
    for (m, color, name) in levels {
        let peak = (base * m) / axis_max; // 0..1 of the axis
        let gy = py(peak);

        // faint guide line + px/s label at this peak
        painter.line_segment([Pos2::new(plot.left(), gy), Pos2::new(plot.right(), gy)], Stroke::new(1.0, color.gamma_multiply(0.16)));
        painter.text(Pos2::new(plot.left() - 6.0, gy), egui::Align2::RIGHT_CENTER, format!("{}", (base * m).round() as i32), font.clone(), color.gamma_multiply(0.95));

        let pts: Vec<Pos2> = (0..=STEPS).map(|i| {
            let xf = i as f32 / STEPS as f32;
            Pos2::new(px(xf), py(peak * shape(xf)))
        }).collect();

        let is_normal = (m - 1.0).abs() < f32::EPSILON;
        if is_normal {
            for p in &pts {
                painter.line_segment([*p, Pos2::new(p.x, plot.bottom())], Stroke::new(1.0, color.gamma_multiply(0.10)));
            }
        }
        let stroke_w = if is_normal { 2.4 } else { 1.6 };
        for win in pts.windows(2) {
            painter.line_segment([win[0], win[1]], Stroke::new(stroke_w, color));
        }
        // name tag at the curve's plateau
        painter.text(Pos2::new(sep_x + 5.0, py(peak)), egui::Align2::LEFT_BOTTOM, name, font.clone(), color);
    }

    // Horizontal-axis (time) labels
    let tc = Color32::from_gray(130);
    let yc = Color32::from_rgba_premultiplied(200, 200, 80, 200);
    painter.text(Pos2::new(plot.left(), plot.bottom() + 3.0), egui::Align2::LEFT_TOP, "0", font.clone(), tc);
    painter.text(Pos2::new(sep_x, plot.bottom() + 3.0), egui::Align2::CENTER_TOP, format!("{} ms", accel_ms as u64), font.clone(), yc);
    painter.text(Pos2::new(plot.right(), plot.bottom() + 3.0), egui::Align2::RIGHT_TOP, format!("{} ms", total as u64), font.clone(), tc);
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
