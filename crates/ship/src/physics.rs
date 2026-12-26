//! Ships as rigid bodies. Only the server runs this.

use avian3d::prelude::*;
pub use avian3d::prelude::{LinearVelocity, PhysicsSystems, Position, Rotation};
use bevy::prelude::*;

use crate::flight::{FlightInput, fly};
use crate::grid::Cuboid;
use crate::layout::ShipLayout;
use crate::space::asteroid_field;

/// Average density of a block, in kg/m³. Blocks are mostly air and thin plate.
const BLOCK_DENSITY: f32 = 400.0;

/// What the ship is being told to do right now.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Controls(pub FlightInput);

/// Moves ships and stops them passing through asteroids.
pub struct ShipPhysicsPlugin;

impl Plugin for ShipPhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PhysicsPlugins::default())
            .insert_resource(Gravity::ZERO)
            .add_systems(Startup, spawn_asteroids)
            .add_systems(FixedUpdate, steer_ships);
    }
}

/// The physical parts of a ship.
pub fn ship_body(layout: &ShipLayout) -> impl Bundle {
    let shapes = layout
        .grid
        .cuboids()
        .into_iter()
        .map(|Cuboid { centre, size }| shape(centre, size))
        .collect();
    (
        RigidBody::Dynamic,
        Collider::compound(shapes),
        ColliderDensity(BLOCK_DENSITY),
        Restitution::new(0.2),
        SleepingDisabled,
        Controls::default(),
    )
}

fn shape(centre: Vec3, size: Vec3) -> (Position, Rotation, Collider) {
    (
        Position(centre.as_dvec3()),
        Rotation::default(),
        Collider::cuboid(size.x, size.y, size.z),
    )
}

fn spawn_asteroids(mut commands: Commands) {
    for asteroid in asteroid_field() {
        let shapes = asteroid
            .lumps
            .iter()
            .map(|&(centre, size)| shape(centre, size))
            .collect();
        commands.spawn((
            RigidBody::Static,
            Collider::compound(shapes),
            Position(asteroid.position),
            Rotation(asteroid.rotation),
        ));
    }
}

pub fn steer_ships(
    time: Res<Time>,
    mut ships: Query<(
        &Controls,
        &Rotation,
        &mut LinearVelocity,
        &mut AngularVelocity,
    )>,
) {
    for (controls, rotation, mut linear, mut angular) in &mut ships {
        let to_world = rotation.0;
        let to_ship = to_world.inverse();
        let (new_linear, new_angular) = fly(
            controls.0,
            to_ship * linear.0,
            to_ship * angular.0,
            time.delta_secs(),
        );
        linear.0 = to_world * new_linear;
        angular.0 = to_world * new_angular;
    }
}
