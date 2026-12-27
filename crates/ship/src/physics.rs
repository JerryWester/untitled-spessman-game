//! Ships as rigid bodies. Only the server runs this.

use avian3d::prelude::*;
pub use avian3d::prelude::{
    AngularVelocity, LinearVelocity, Physics, PhysicsSystems, PhysicsTime, Position, Rotation,
};
use bevy::prelude::*;

use crate::flight::{FlightInput, fly};
use crate::grid::{CELL, Cuboid, Grid};
use crate::hull::{Damage, hole_from_impact};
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
            .add_systems(FixedUpdate, steer_ships.run_if(not(physics_is_paused)))
            .add_systems(FixedPreUpdate, reshape_ships)
            .add_systems(
                FixedPostUpdate,
                break_on_impact
                    .after(PhysicsSystems::Last)
                    .run_if(not(physics_is_paused)),
            );
    }
}

fn physics_is_paused(time: Res<Time<Physics>>) -> bool {
    time.is_paused()
}

/// The physical parts of a ship made of these blocks. It needs [`Controls`] too.
pub fn ship_body(blocks: &Grid) -> impl Bundle {
    (
        RigidBody::Dynamic,
        ship_collider(blocks),
        ColliderDensity(BLOCK_DENSITY),
        Restitution::new(0.2),
        SleepingDisabled,
    )
}

fn ship_collider(blocks: &Grid) -> Collider {
    let shapes = blocks
        .cuboids()
        .into_iter()
        .map(|Cuboid { centre, size }| shape(centre, size))
        .collect();
    Collider::compound(shapes)
}

/// Gives a ship a new shape when it loses blocks or gets them back.
fn reshape_ships(
    layout: Res<ShipLayout>,
    mut ships: Query<(Ref<Damage>, &mut Collider), Changed<Damage>>,
) {
    for (damage, mut collider) in &mut ships {
        if !damage.is_added() {
            *collider = ship_collider(&damage.apply_to(&layout));
        }
    }
}

/// Knocks a hole in a ship where it hits something hard enough.
fn break_on_impact(
    layout: Res<ShipLayout>,
    collisions: Collisions,
    mut ships: Query<(Entity, &Rotation, &ComputedCenterOfMass, &mut Damage)>,
) {
    for (ship, rotation, centre, mut damage) in &mut ships {
        let mut hardest: Option<(f32, Vec3)> = None;
        for pair in collisions.collisions_with(ship) {
            let ship_is_first = pair.collider1 == ship;
            for manifold in &pair.manifolds {
                for contact in &manifold.points {
                    let speed = -contact.normal_speed;
                    let pushed = contact.normal_impulse > 0.0;
                    if !pushed || hardest.is_some_and(|(most, _)| most >= speed) {
                        continue;
                    }
                    let (anchor, inwards) = if ship_is_first {
                        (contact.anchor1, -manifold.normal)
                    } else {
                        (contact.anchor2, manifold.normal)
                    };
                    // Contacts are on the surface, so go half a block deeper.
                    let point = rotation.0.inverse() * (anchor + inwards * CELL / 2.0) + centre.0;
                    hardest = Some((speed, point));
                }
            }
        }
        if let Some((speed, point)) = hardest
            && let Some(radius) = hole_from_impact(speed)
        {
            let mut after = damage.clone();
            let broken = after.break_around(point, radius, &layout);
            info!("Hit something at {speed:.0} m/s and lost {broken} blocks");
            damage.set_if_neq(after);
        }
    }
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
