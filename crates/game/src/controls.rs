//! The keyboard, turned into what the player asks for.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use spessman_crew::{CrewInput, Target};
use spessman_net::client::{LocalCrew, LocalInput};
use spessman_net::protocol::{CrewState, PlayerInput};
use spessman_ship::flight::FlightInput;

use crate::aim::{Aim, AimSystems};
use crate::camera::{CameraInput, Orbit};

/// How fast a body turns to face the way it is walking, in rad/s.
const TURN_SPEED: f32 = 12.0;

pub struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PreUpdate,
            read_controls.after(CameraInput).after(AimSystems),
        );
    }
}

fn read_controls(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    orbit: Res<Orbit>,
    aim: Res<Aim>,
    crew: Option<Single<&CrewState, LocalCrew>>,
    mut facing: Local<f32>,
    mut input: ResMut<LocalInput>,
) {
    let axis = |minus: KeyCode, plus: KeyCode| {
        f32::from(u8::from(keys.pressed(plus))) - f32::from(u8::from(keys.pressed(minus)))
    };
    let sideways = axis(KeyCode::KeyA, KeyCode::KeyD);
    let ahead = axis(KeyCode::KeyS, KeyCode::KeyW);

    let mut asked = PlayerInput::default();
    asked.crew.pitch = orbit.pitch;
    asked.succumb = keys.pressed(KeyCode::KeyG);
    asked.test_breach = keys.pressed(KeyCode::F9);

    let seated = crew.is_some_and(|crew| crew.seated);
    asked.crew.interact = if keys.pressed(KeyCode::KeyF) {
        // In the seat, using anything at all means getting up.
        aim.for_key.or(seated.then_some(Target::Seat))
    } else if mouse.pressed(MouseButton::Left) {
        aim.pointed
    } else {
        None
    };

    if seated {
        *facing = 0.0;
        asked.flight = FlightInput {
            thrust: Vec3::new(sideways, axis(KeyCode::ControlLeft, KeyCode::Space), -ahead),
            turn: Vec3::new(
                axis(KeyCode::ArrowDown, KeyCode::ArrowUp),
                axis(KeyCode::ArrowRight, KeyCode::ArrowLeft),
                axis(KeyCode::KeyE, KeyCode::KeyQ),
            ),
        };
        asked.hold_course = keys.pressed(KeyCode::KeyX);
    } else {
        let wanted = Vec2::new(sideways, ahead).clamp_length_max(1.0);
        *facing = if orbit.is_first_person() {
            orbit.yaw
        } else if wanted != Vec2::ZERO {
            let heading = orbit.yaw - wanted.x.atan2(wanted.y);
            turn_towards(*facing, heading, TURN_SPEED * time.delta_secs())
        } else {
            *facing
        };
        asked.crew = CrewInput {
            walk: relative_to_body(wanted, orbit.yaw, *facing),
            yaw: *facing,
            run: keys.pressed(KeyCode::ShiftLeft),
            jump: keys.pressed(KeyCode::Space),
            ..asked.crew
        };
    }
    input.0 = asked;
}

/// Keys push you relative to the camera, and bodies walk relative to themselves.
fn relative_to_body(wanted: Vec2, camera_yaw: f32, body_yaw: f32) -> Vec2 {
    Vec2::from_angle(camera_yaw - body_yaw).rotate(wanted)
}

/// Turns the short way round, by at most `step`.
fn turn_towards(from: f32, to: f32, step: f32) -> f32 {
    let difference = (to - from + PI).rem_euclid(TAU) - PI;
    from + difference.clamp(-step, step)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whichever way the body faces, W must go away from the camera and D to its right.
    #[test]
    fn walking_follows_the_camera() {
        let travel = |wanted: Vec2, camera: f32, body: f32| {
            let walk = relative_to_body(wanted, camera, body);
            Quat::from_rotation_y(body) * Vec3::new(walk.x, 0.0, -walk.y)
        };
        for camera in [0.0, 1.0, 4.0] {
            let view = Quat::from_rotation_y(camera);
            for body in [0.0, 2.0, 5.5] {
                assert!(travel(Vec2::Y, camera, body).distance(view * Vec3::NEG_Z) < 1e-5);
                assert!(travel(Vec2::X, camera, body).distance(view * Vec3::X) < 1e-5);
            }
        }
    }

    #[test]
    fn a_body_turns_to_face_the_way_it_walks() {
        for (wanted, camera) in [(Vec2::Y, 1.0), (Vec2::X, 0.5), (Vec2::new(-1.0, -1.0), 3.0)] {
            let heading = camera - wanted.x.atan2(wanted.y);
            let facing = turn_towards(0.0, heading, 10.0);
            let walk = relative_to_body(wanted.normalize(), camera, facing);
            assert!(walk.distance(Vec2::Y) < 1e-5, "{walk}");
        }
    }
}
