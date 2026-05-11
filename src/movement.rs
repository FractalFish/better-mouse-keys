//! Movement system - smooth interpolated mouse movement with multi-key direction combining

use crate::config::{key_name_to_vk, Config, VkCode};
use crate::input::is_modifier_held;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

/// Check if a key is currently pressed (polling approach - no missed events)
fn is_key_pressed(vk: VkCode) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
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
    /// Current velocity (smoothed)
    pub current_velocity: Direction,
    /// Target direction from keys
    pub target_direction: Direction,
    /// Acceleration progress (0.0 to 1.0)
    pub accel_progress: f64,
    /// When acceleration started
    pub accel_start: Option<Instant>,
    /// Accumulated sub-pixel movement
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
            accumulated_x: 0.0,
            accumulated_y: 0.0,
        }
    }
}

impl MovementState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Calculate direction by polling currently pressed keys (no event tracking)
    pub fn calculate_direction(&self, config: &Config) -> Direction {
        let mut dir = Direction::zero();

        // Helper to check if any key in a list is pressed
        let any_pressed = |keys: &[String]| -> bool {
            keys.iter().any(|name| {
                key_name_to_vk(name).map(is_key_pressed).unwrap_or(false)
            })
        };

        // Poll each direction
        if any_pressed(&config.keys.move_up) {
            dir = dir.add(&Direction::new(0.0, -1.0));
        }
        if any_pressed(&config.keys.move_down) {
            dir = dir.add(&Direction::new(0.0, 1.0));
        }
        if any_pressed(&config.keys.move_left) {
            dir = dir.add(&Direction::new(-1.0, 0.0));
        }
        if any_pressed(&config.keys.move_right) {
            dir = dir.add(&Direction::new(1.0, 0.0));
        }
        if any_pressed(&config.keys.move_up_left) {
            dir = dir.add(&Direction::new(-1.0, -1.0));
        }
        if any_pressed(&config.keys.move_up_right) {
            dir = dir.add(&Direction::new(1.0, -1.0));
        }
        if any_pressed(&config.keys.move_down_left) {
            dir = dir.add(&Direction::new(-1.0, 1.0));
        }
        if any_pressed(&config.keys.move_down_right) {
            dir = dir.add(&Direction::new(1.0, 1.0));
        }

        dir.normalized()
    }

    /// Get the current speed multiplier based on modifiers
    pub fn get_speed_multiplier(&self, config: &Config) -> f64 {
        let fast_vk = key_name_to_vk(&config.keys.fast_modifier);
        let slow_vk = key_name_to_vk(&config.keys.slow_modifier);

        let fast_held = fast_vk.map(|vk| is_modifier_held(vk)).unwrap_or(false);
        let slow_held = slow_vk.map(|vk| is_modifier_held(vk)).unwrap_or(false);

        if fast_held && slow_held {
            // Both held - use base speed
            1.0
        } else if fast_held {
            config.speed.fast_multiplier
        } else if slow_held {
            config.speed.slow_multiplier
        } else {
            1.0
        }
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

        // Handle acceleration
        if !self.target_direction.is_zero() {
            // Start or continue acceleration
            if self.accel_start.is_none() {
                self.accel_start = Some(Instant::now());
            }

            let elapsed = self.accel_start.unwrap().elapsed().as_millis() as f64;
            let accel_time = config.speed.acceleration_time_ms as f64;
            let raw_progress = (elapsed / accel_time).min(1.0);

            // Apply acceleration curve
            self.accel_progress = apply_easing(raw_progress, config.speed.acceleration_curve);
        } else {
            // Decelerate quickly when no keys held
            self.accel_start = None;
            self.accel_progress *= 0.8; // Quick decay
            if self.accel_progress < 0.01 {
                self.accel_progress = 0.0;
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
