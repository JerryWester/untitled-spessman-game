//! How the helm turns into motion.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Fastest a ship may go, in m/s.
pub const MAX_SPEED: f32 = 100.0;
/// Acceleration from the thrusters, in m/s².
pub const THRUST: f32 = 12.0;
/// Fastest turn, in rad/s.
pub const MAX_TURN: f32 = 0.7;
/// How quickly a turn builds up, in rad/s².
pub const TURN_ACCELERATION: f32 = 0.9;

/// What the pilot asks for. Every axis runs from -1 to 1 in the ship's frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Reflect)]
pub struct FlightInput {
    /// +X starboard, +Y up, +Z astern.
    pub thrust: Vec3,
    /// Turn about +X (nose up), +Y (nose to port) and +Z (roll to port).
    pub turn: Vec3,
}

impl FlightInput {
    /// Limits what arrives from a client to what a pilot could really ask for.
    pub fn sanitised(self) -> Self {
        let limit = |v: Vec3| {
            if v.is_finite() {
                v.clamp(Vec3::NEG_ONE, Vec3::ONE)
            } else {
                Vec3::ZERO
            }
        };
        Self {
            thrust: limit(self.thrust),
            turn: limit(self.turn),
        }
    }
}

/// Velocity after `dt` seconds of flying. Velocities are in the ship's frame.
///
/// The flight computer brakes any axis the pilot leaves alone, so letting go of
/// the controls brings the ship to rest.
pub fn fly(input: FlightInput, linear: Vec3, angular: Vec3, dt: f32) -> (Vec3, Vec3) {
    let step = THRUST * dt;
    let mut new_linear = linear;
    for axis in 0..3 {
        new_linear[axis] = if input.thrust[axis] == 0.0 {
            approach(linear[axis], 0.0, step)
        } else {
            linear[axis] + input.thrust[axis] * step
        };
    }
    let new_linear = new_linear.clamp_length_max(MAX_SPEED);

    let mut new_angular = angular;
    for axis in 0..3 {
        new_angular[axis] = approach(
            angular[axis],
            input.turn[axis] * MAX_TURN,
            TURN_ACCELERATION * dt,
        );
    }
    (new_linear, new_angular)
}

fn approach(value: f32, target: f32, step: f32) -> f32 {
    value + (target - value).clamp(-step, step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letting_go_brings_the_ship_to_rest() {
        let mut linear = Vec3::ZERO;
        let mut angular = Vec3::ZERO;
        let full = FlightInput {
            thrust: Vec3::NEG_Z,
            turn: Vec3::Y,
        };
        for _ in 0..1200 {
            (linear, angular) = fly(full, linear, angular, 1.0 / 60.0);
        }
        assert!((linear.length() - MAX_SPEED).abs() < 0.5);
        assert!((angular.y - MAX_TURN).abs() < 1e-3);
        for _ in 0..1200 {
            (linear, angular) = fly(FlightInput::default(), linear, angular, 1.0 / 60.0);
        }
        assert_eq!((linear, angular), (Vec3::ZERO, Vec3::ZERO));
    }

    #[test]
    fn nonsense_input_is_ignored() {
        let input = FlightInput {
            thrust: Vec3::new(f32::NAN, 0.0, 0.0),
            turn: Vec3::splat(900.0),
        }
        .sanitised();
        assert_eq!(input.thrust, Vec3::ZERO);
        assert_eq!(input.turn, Vec3::ONE);
    }
}
