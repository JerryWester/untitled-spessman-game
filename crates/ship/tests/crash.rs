//! Flying into an asteroid knocks a hole in the ship, and bumping into one doesn't.

use std::time::Duration;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use spessman_ship::flight::FlightInput;
use spessman_ship::hull::Damage;
use spessman_ship::layout::ShipLayout;
use spessman_ship::physics::{Controls, ShipPhysicsPlugin, ship_body};
use spessman_ship::space::asteroid_field;

/// Flies bow first at an asteroid and returns the damage and the speed afterwards.
fn fly_into_an_asteroid(speed: f32) -> (Damage, f32) {
    let layout = ShipLayout::starter();
    let asteroid = asteroid_field()
        .into_iter()
        .max_by(|a, b| a.position.length().total_cmp(&b.position.length()))
        .unwrap();
    let start = asteroid.position + bevy::math::DVec3::Z * 45.0;

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, ShipPhysicsPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )))
        .insert_resource(Time::<Fixed>::from_hz(60.0));
    let ship = app
        .world_mut()
        .spawn((
            ship_body(&layout.grid),
            Damage::default(),
            Position(start),
            LinearVelocity(Vec3::NEG_Z * speed),
            // The least there is, so that the flight computer doesn't brake.
            Controls(FlightInput {
                thrust: Vec3::NEG_Z * 1e-6,
                ..default()
            }),
        ))
        .id();
    app.insert_resource(layout);
    app.finish();
    app.cleanup();
    for _ in 0..(60.0 * 50.0 / speed) as usize {
        app.update();
    }
    let world = app.world();
    (
        world.get::<Damage>(ship).unwrap().clone(),
        world.get::<LinearVelocity>(ship).unwrap().length(),
    )
}

#[test]
fn a_crash_breaks_the_bow() {
    let (damage, speed) = fly_into_an_asteroid(40.0);
    assert!(damage.cells().len() > 5, "{damage:?}");
    assert!(damage.cells().iter().any(|cell| cell.z < -8), "{damage:?}");
    assert!(speed < 35.0, "it still flies at {speed} m/s");
}

#[test]
fn a_bump_breaks_nothing() {
    let (damage, speed) = fly_into_an_asteroid(4.0);
    assert_eq!(damage, Damage::default());
    assert!(speed < 4.0, "it never touched the asteroid");
}
