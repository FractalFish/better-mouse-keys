//! Movement system - smooth interpolated mouse movement with multi-key direction combining

use crate::config::{Binding, Config, VkCode};
use std::time::Instant;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

/// Check if a key is currently pressed.
///
/// Bound movement keys are suppressed by the keyboard hook, and a suppressed key
/// is not reported by `GetAsyncKeyState`, so we consult the hook's own held-key
/// tracking first. Modifiers (Shift/Ctrl) are not suppressed and pass through, so
/// `GetAsyncKeyState` still covers those.
fn is_key_pressed(vk: VkCode) -> bool {
    crate::input::is_pressed(vk)
        || unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

/// Direction vector from held keys
#[derive(Debug, Clone, Copy, Default)]
pub struct Direction {
    pub x: f64,
    pub y: f64,
}

impl Direction {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn zero() -> Self {
        Self { x: 0.0, y: 0.0 }
    }

    pub fn magnitude(&self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    pub fn normalized(&self) -> Self {
        let mag = self.magnitude();
        if mag > 0.0 {
            Self {
                x: self.x / mag,
                y: self.y / mag,
            }
        } else {
            Self::zero()
        }
    }

    /// Combine with another direction (for multi-key input)
    pub fn add(&self, other: &Direction) -> Self {
        Self {
            x: self.x + other.x,
            y: self.y + other.y,
        }
    }

    /// Smoothly interpolate towards target direction
    pub fn lerp(&self, target: &Direction, t: f64) -> Self {
        Self {
            x: self.x + (target.x - self.x) * t,
            y: self.y + (target.y - self.y) * t,
        }
    }

    pub fn is_zero(&self) -> bool {
        self.x.abs() < 0.001 && self.y.abs() < 0.001
    }
}

/// Movement state machine (uses polling - no event tracking needed)
pub struct MovementState {
    pub current_velocity: Direction,
    pub target_direction: Direction,
    pub accel_progress: f64,
    pub accel_start: Option<Instant>,
    /// (when decel started, progress at that moment)
    pub decel_start: Option<(Instant, f64)>,
    pub accumulated_x: f64,
    pub accumulated_y: f64,
}

impl Default for MovementState {
    fn default() -> Self {
        Self {
            current_velocity: Direction::zero(),
            target_direction: Direction::zero(),
            accel_progress: 0.0,
            accel_start: None,
            decel_start: None,
            accumulated_x: 0.0,
            accumulated_y: 0.0,
        }
    }
}

impl MovementState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Calculate direction by polling currently pressed keys (combo-aware)
    pub fn calculate_direction(&self, config: &Config) -> Direction {
        let mut dir = Direction::zero();

        // A binding is active when ALL keys in its combo are held simultaneously
        let binding_active = |bindings: &[Binding]| -> bool {
            bindings.iter().any(|b| {
                b.is_active() && b.vk_codes().iter().all(|&vk| is_key_pressed(vk))
            })
        };

        if binding_active(&config.keys.move_up)        { dir = dir.add(&Direction::new( 0.0, -1.0)); }
        if binding_active(&config.keys.move_down)       { dir = dir.add(&Direction::new( 0.0,  1.0)); }
        if binding_active(&config.keys.move_left)       { dir = dir.add(&Direction::new(-1.0,  0.0)); }
        if binding_active(&config.keys.move_right)      { dir = dir.add(&Direction::new( 1.0,  0.0)); }
        if binding_active(&config.keys.move_up_left)    { dir = dir.add(&Direction::new(-1.0, -1.0)); }
        if binding_active(&config.keys.move_up_right)   { dir = dir.add(&Direction::new( 1.0, -1.0)); }
        if binding_active(&config.keys.move_down_left)  { dir = dir.add(&Direction::new(-1.0,  1.0)); }
        if binding_active(&config.keys.move_down_right) { dir = dir.add(&Direction::new( 1.0,  1.0)); }

        dir.normalized()
    }

    /// Get current speed multiplier from held fast/slow modifier bindings
    pub fn get_speed_multiplier(&self, config: &Config) -> f64 {
        let all_held = |b: &Binding| -> bool {
            b.is_active() && b.vk_codes().iter().all(|&vk| is_key_pressed(vk))
        };

        let fast_held = all_held(&config.keys.fast_modifier);
        let slow_held = all_held(&config.keys.slow_modifier);

        if fast_held && slow_held { 1.0 }
        else if fast_held         { config.speed.fast_multiplier }
        else if slow_held         { config.speed.slow_multiplier }
        else                      { 1.0 }
    }

    /// Update movement state and return the movement delta
    pub fn update(&mut self, config: &Config, dt: f64) -> (f64, f64) {
        // Calculate target direction from held keys
        let new_direction = self.calculate_direction(config);
        
        // Debug: log if direction changes
        if !new_direction.is_zero() && self.target_direction.is_zero() {
            log::debug!("Movement started: ({:.2}, {:.2})", new_direction.x, new_direction.y);
        } else if new_direction.is_zero() && !self.target_direction.is_zero() {
            log::debug!("Movement stopped");
        }
        
        self.target_direction = new_direction;

        // Handle acceleration / deceleration
        if !self.target_direction.is_zero() {
            // Acceleration phase — cancel any active deceleration
            self.decel_start = None;
            if self.accel_start.is_none() {
                self.accel_start = Some(Instant::now());
            }

            let elapsed = self.accel_start.unwrap().elapsed().as_millis() as f64;
            let accel_time = config.speed.acceleration_time_ms as f64;
            let raw_progress = (elapsed / accel_time.max(1.0)).min(1.0);
            let t = apply_easing(raw_progress, config.speed.acceleration_curve);
            let min_frac = config.speed.min_speed_fraction.clamp(0.0, 1.0);
            self.accel_progress = min_frac + (1.0 - min_frac) * t;
        } else {
            // Deceleration phase
            self.accel_start = None;
            if self.accel_progress > 0.001 {
                if self.decel_start.is_none() {
                    self.decel_start = Some((Instant::now(), self.accel_progress));
                }
                let (t0, start_p) = self.decel_start.unwrap();
                let elapsed = t0.elapsed().as_millis() as f64;
                let decel_time = config.speed.deceleration_time_ms as f64;
                let raw = (elapsed / decel_time.max(1.0)).min(1.0);
                let t = apply_easing(raw, config.speed.deceleration_curve);
                self.accel_progress = start_p * (1.0 - t);
                if self.accel_progress < 0.001 {
                    self.accel_progress = 0.0;
                    self.decel_start = None;
                }
            }
        }

        // Smooth direction changes
        self.current_velocity = self.current_velocity.lerp(
            &self.target_direction,
            config.interpolation.direction_smoothing,
        );

        // Calculate final velocity
        let speed = config.speed.base_speed * self.get_speed_multiplier(config) * self.accel_progress;
        let dx = self.current_velocity.x * speed * dt;
        let dy = self.current_velocity.y * speed * dt;

        // Accumulate sub-pixel movement
        self.accumulated_x += dx;
        self.accumulated_y += dy;

        // Extract whole pixels
        let move_x = self.accumulated_x.trunc();
        let move_y = self.accumulated_y.trunc();

        self.accumulated_x -= move_x;
        self.accumulated_y -= move_y;

        (move_x, move_y)
    }

    /// Clear movement state
    pub fn clear(&mut self) {
        self.current_velocity = Direction::zero();
        self.target_direction = Direction::zero();
        self.accel_progress = 0.0;
        self.accel_start = None;
        self.decel_start = None;
        self.accumulated_x = 0.0;
        self.accumulated_y = 0.0;
    }
}

/// Apply easing function to a 0-1 progress value
fn apply_easing(t: f64, curve: f64) -> f64 {
    // curve > 1: ease-in (slow start)
    // curve < 1: ease-out (slow end)
    // curve = 1: linear
    t.powf(curve)
}
