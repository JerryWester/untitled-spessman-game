//! What the player is pointing at, and what is close enough to use.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use spessman_crew::{CrewBody, Target};
use spessman_net::client::LocalCrew;
use spessman_net::protocol::CrewState;
use spessman_ship::hull::{Damage, Hull};
use spessman_ship::layout::ShipLayout;

use crate::camera::{CameraInput, Orbit};
use crate::ship_view::ShipView;

/// The things in reach that a button would use right now.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Aim {
    /// Under the mouse, or in the middle of the screen in first person.
    pub pointed: Option<Target>,
    /// What the use key acts on.
    pub for_key: Option<Target>,
}

/// Set in `PreUpdate` that works out [`Aim`].
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct AimSystems;

pub struct AimPlugin;

impl Plugin for AimPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Aim>()
            .add_systems(PreUpdate, take_aim.in_set(AimSystems).after(CameraInput))
            .add_systems(Update, outline);
    }
}

fn take_aim(
    orbit: Res<Orbit>,
    layout: Res<ShipLayout>,
    hull: Res<Hull>,
    damage: Query<&Damage>,
    crew: Option<Single<&CrewState, LocalCrew>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    view: Single<&Transform, With<ShipView>>,
    mut aim: ResMut<Aim>,
) {
    let mut now = Aim::default();
    if let Some(crew) = crew
        && !crew.down
        && !crew.seated
        && let Some(damage) = damage.iter().next()
    {
        let near = Target::all_in_reach(&crew, &layout, damage, &hull);
        let sight = if orbit.is_first_person() {
            Some(Ray3d::new(crew.eye(), orbit.looking()))
        } else {
            let (camera, place) = *camera;
            window
                .cursor_position()
                .and_then(|cursor| camera.viewport_to_world(place, cursor).ok())
                .map(|ray| {
                    // The ship is drawn at the origin, turned.
                    let to_ship = view.rotation.inverse();
                    Ray3d::new(to_ship * ray.origin, to_ship * ray.direction)
                })
        };
        now.pointed = sight.and_then(|ray| first_hit(ray, &near, &crew, &layout));
        now.for_key = if orbit.is_first_person() {
            now.pointed.or(near.first().copied())
        } else {
            near.first().copied()
        };
    }
    aim.set_if_neq(now);
}

/// The first of these things along a line of sight.
fn first_hit(
    ray: Ray3d,
    targets: &[Target],
    body: &CrewBody,
    layout: &ShipLayout,
) -> Option<Target> {
    targets
        .iter()
        .filter_map(|target| {
            let (min, max) = target.corners(layout)?;
            // A little generous, because vents are small and flat.
            let distance = distance_to_box(ray, min - 0.05, max + 0.05)?;
            Some((distance, target.distance(body, layout), *target))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|(.., target)| target)
}

/// How far along the ray a box starts, if the ray goes through it.
fn distance_to_box(ray: Ray3d, min: Vec3, max: Vec3) -> Option<f32> {
    let to_min = (min - ray.origin) / *ray.direction;
    let to_max = (max - ray.origin) / *ray.direction;
    let enter = to_min.min(to_max).max_element();
    let leave = to_min.max(to_max).min_element();
    (enter <= leave && leave >= 0.0).then_some(enter.max(0.0))
}

/// Draws a box around the thing that would be used.
fn outline(
    aim: Res<Aim>,
    layout: Res<ShipLayout>,
    view: Single<&Transform, With<ShipView>>,
    mut gizmos: Gizmos,
) {
    let mut draw = |target: Target, color: Color| {
        if let Some((min, max)) = target.corners(&layout) {
            let shape = Transform::from_translation((min + max) / 2.0).with_scale(max - min);
            gizmos.cube(**view * shape, color);
        }
    };
    if let Some(target) = aim.pointed {
        draw(target, Color::WHITE);
    }
    if let Some(target) = aim.for_key.filter(|_| aim.for_key != aim.pointed) {
        draw(target, Color::srgba(1.0, 1.0, 1.0, 0.25));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_sight_finds_boxes_in_front_only() {
        let (min, max) = (Vec3::new(-1.0, -1.0, -4.0), Vec3::new(1.0, 1.0, -3.0));
        let ahead = Ray3d::new(Vec3::ZERO, Dir3::NEG_Z);
        assert_eq!(distance_to_box(ahead, min, max), Some(3.0));
        assert_eq!(
            distance_to_box(Ray3d::new(Vec3::ZERO, Dir3::Z), min, max),
            None
        );
        let beside = Ray3d::new(Vec3::X * 1.5, Dir3::NEG_Z);
        assert_eq!(distance_to_box(beside, min, max), None);
        let inside = Ray3d::new(Vec3::NEG_Z * 3.5, Dir3::Y);
        assert_eq!(distance_to_box(inside, min, max), Some(0.0));
    }
}
