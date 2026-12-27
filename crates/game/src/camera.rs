//! The camera: behind the player by default, or out of their eyes.
//!
//! Hold the right mouse button and drag to look around. Scroll to zoom, and
//! scroll all the way in for first person. First person holds the mouse in the
//! middle of the screen, and holding Alt lets go of it. The camera goes through
//! walls, and [`crate::cutaway`] keeps them from hiding the player.

use std::f32::consts::TAU;

use bevy::input::InputSystems;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
use spessman_crew::MAX_PITCH;
use spessman_net::client::{DrawSystems, LocalCrew};
use spessman_net::protocol::{CrewState, ShipPose};
use spessman_ship::layout::CEILING;

use crate::cutaway::Cutaway;
use crate::ship_view::ShipView;

/// Radians of turn for each unit the mouse moves.
const MOUSE_SENSITIVITY: f32 = 0.0022;
/// Closest the camera gets before it is in first person.
const NEAREST: f32 = 1.0;
/// Furthest it gets, which shows the whole ship and what is around it.
const FURTHEST: f32 = 60.0;
/// Each notch of the wheel changes the distance by this much of itself.
const ZOOM_STEP: f32 = 0.18;
/// Radius of the hole that shows the player through walls and ceilings.
const HOLE: f32 = 1.8;
/// The hole and the roof close between these distances, so that from far away you see the
/// ship and not the inside of it.
const HOLE_CLOSES: (f32, f32) = (14.0, 20.0);

/// Where the player wants the camera.
#[derive(Resource)]
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    /// How far behind the head. Zero is first person.
    distance: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: -0.3,
            distance: 5.0,
        }
    }
}

impl Orbit {
    pub fn is_first_person(&self) -> bool {
        self.distance == 0.0
    }

    /// The direction the camera points in, in the ship's space.
    pub fn looking(&self) -> Dir3 {
        Dir3::new(self.rotation() * Vec3::NEG_Z).unwrap_or(Dir3::NEG_Z)
    }

    fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }

    /// Zooms by some notches of the wheel. Positive is closer.
    fn zoom(&mut self, notches: f32) {
        self.distance = if self.is_first_person() {
            if notches < 0.0 { NEAREST } else { 0.0 }
        } else {
            let wanted = self.distance * (1.0 - ZOOM_STEP).powf(notches);
            if wanted < NEAREST { 0.0 } else { wanted }
        };
        self.distance = self.distance.min(FURTHEST);
    }
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Orbit>()
            .init_resource::<HeldMouse>()
            .add_systems(Startup, spawn_camera)
            .add_systems(
                PreUpdate,
                (zoom, hold_mouse, look)
                    .chain()
                    .in_set(CameraInput)
                    .after(InputSystems),
            )
            .add_systems(
                PostUpdate,
                place_camera
                    .in_set(DrawSystems)
                    .before(TransformSystems::Propagate),
            );
    }
}

/// Set in `PreUpdate` that works out where the player is looking.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CameraInput;

fn spawn_camera(mut commands: Commands, ship: Single<Entity, With<ShipView>>) {
    commands.spawn((
        Camera3d::default(),
        Projection::from(PerspectiveProjection {
            fov: 70f32.to_radians(),
            near: 0.05,
            far: 6000.0,
            ..default()
        }),
        Transform::from_xyz(0.25, 2.1, 2.0),
        ChildOf(*ship),
    ));
}

fn zoom(scroll: Res<AccumulatedMouseScroll>, mut orbit: ResMut<Orbit>) {
    let notches = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 50.0,
    };
    if notches != 0.0 {
        orbit.zoom(notches);
    }
}

/// Whether the mouse is turning the camera right now, and where to put the
/// pointer back afterwards.
#[derive(Resource, Default)]
struct HeldMouse {
    held: bool,
    put_back: Option<Vec2>,
}

/// Holds the pointer still while the mouse is turning the camera.
fn hold_mouse(
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    orbit: Res<Orbit>,
    mut state: ResMut<HeldMouse>,
    window: Single<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
) {
    let (mut window, mut cursor) = window.into_inner();
    let first_person = orbit.is_first_person();
    let turning = if first_person {
        !keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight])
    } else {
        mouse.pressed(MouseButton::Right)
    };
    let hold = turning && window.focused;

    if hold && !state.held {
        state.put_back = window.cursor_position();
        cursor.grab_mode = CursorGrabMode::Locked;
        cursor.visible = false;
    } else if !hold && state.held {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
        window.set_cursor_position(state.put_back.take());
    }
    state.held = hold;

    // First person keeps the pointer in the middle. Some systems, X11 among
    // them, can't lock it at all, so there it is put back every frame.
    if hold {
        let still = if first_person {
            Some(window.size() / 2.0)
        } else {
            state.put_back
        };
        if window.cursor_position() != still {
            window.set_cursor_position(still);
        }
    }
}

fn look(motion: Res<AccumulatedMouseMotion>, mouse: Res<HeldMouse>, mut orbit: ResMut<Orbit>) {
    if !mouse.held || motion.delta == Vec2::ZERO {
        return;
    }
    let turn = motion.delta * MOUSE_SENSITIVITY;
    orbit.yaw = (orbit.yaw - turn.x).rem_euclid(TAU);
    orbit.pitch = (orbit.pitch - turn.y).clamp(-MAX_PITCH, MAX_PITCH);
}

fn place_camera(
    orbit: Res<Orbit>,
    crew: Option<Single<&CrewState, LocalCrew>>,
    ship: Option<Single<&ShipPose>>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut cutaway: ResMut<Cutaway>,
) {
    let (Some(crew), Some(ship)) = (crew, ship) else {
        return;
    };
    let head = crew.face();
    camera.rotation = orbit.rotation();
    camera.translation = head + camera.rotation * Vec3::Z * orbit.distance;

    // From above, keep the deck they stand on. From below, it is in the way.
    let feet = crew.position.y - head.y;
    let from_above = camera.translation.y > crew.position.y;
    let (closing, closed) = HOLE_CLOSES;
    let open = ((closed - orbit.distance) / (closed - closing)).clamp(0.0, 1.0);
    cutaway.set_if_neq(Cutaway {
        camera: ship.rotation * camera.translation,
        radius: if orbit.is_first_person() {
            0.0
        } else {
            HOLE * open
        },
        head: ship.rotation * head,
        keep_below: if from_above { feet + 0.1 } else { f32::MIN },
        up: ship.rotation * Vec3::Y,
        // The lamps hang just under the ceiling and go with it.
        ceiling: CEILING - 0.1 - head.y,
        roof_missing: open * ((camera.translation.y - CEILING + 0.1) / 0.25).clamp(0.0, 1.0),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_in_reaches_first_person_and_back() {
        let mut orbit = Orbit::default();
        for _ in 0..20 {
            orbit.zoom(1.0);
        }
        assert!(orbit.is_first_person());
        orbit.zoom(1.0);
        assert!(orbit.is_first_person());
        orbit.zoom(-1.0);
        assert!(!orbit.is_first_person());
        for _ in 0..50 {
            orbit.zoom(-1.0);
        }
        assert_eq!(orbit.distance, FURTHEST);
    }
}
