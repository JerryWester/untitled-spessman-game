//! Milestone 1: a breach in one room suffocates whoever is in it, a closed door
//! saves the rest, and a game in the middle of it all can be saved.

mod common;

use bevy::prelude::*;
use common::Game;
use spessman_body::Organ;
use spessman_crew::{CrewBody, Target};
use spessman_net::bot::Bot;
use spessman_net::client::{LocalCrew, LocalInput};
use spessman_net::protocol::{CrewState, Door, PlayerInput, PlayerNumber, ShipAir, Vitals};
use spessman_net::save::SavedGame;
use spessman_ship::hull::{Damage, Hull};
use spessman_ship::layout::ShipLayout;
use spessman_ship::physics::LinearVelocity;

/// Next to the door of the port side room, on the inside.
const PORT_ROOM: Vec3 = Vec3::new(-2.6, 0.5, -1.25);
const HALL: Vec3 = Vec3::new(0.25, 0.5, 4.0);

fn port_door() -> u8 {
    let doors = ShipLayout::starter().doors;
    let nearest = (0..doors.len()).min_by(|&a, &b| {
        let distance = |i: usize| {
            let (min, max) = doors[i].corners();
            ((min + max) / 2.0).distance(PORT_ROOM)
        };
        distance(a).total_cmp(&distance(b))
    });
    nearest.unwrap() as u8
}

/// The number of a client's own player. Clients don't always join in order.
fn number_of(client: &mut App) -> u8 {
    let mut own = client
        .world_mut()
        .query_filtered::<&PlayerNumber, LocalCrew>();
    own.single(client.world()).expect("it has joined").0
}

fn put(game: &mut Game, client: usize, place: Vec3) {
    let player = number_of(&mut game.clients[client]);
    let mut crew = game
        .server
        .world_mut()
        .query::<(&PlayerNumber, &mut CrewState)>();
    let (_, mut state) = crew
        .iter_mut(game.server.world_mut())
        .find(|(number, _)| number.0 == player)
        .unwrap();
    state.0 = CrewBody::at(place);
}

/// Holds some buttons for a moment and lets go.
fn press(game: &mut Game, client: usize, input: PlayerInput) {
    game.clients[client].insert_resource(LocalInput(input));
    game.run(0.3);
    game.clients[client].insert_resource(LocalInput::default());
    game.run(0.3);
}

fn use_thing(target: Target) -> PlayerInput {
    let mut input = PlayerInput::default();
    input.crew.interact = Some(target);
    input
}

fn breach() -> PlayerInput {
    PlayerInput {
        test_breach: true,
        ..default()
    }
}

/// How one client's player is doing, as another client sees it.
fn vitals_of(game: &mut Game, client: usize, seen_by: usize) -> Vitals {
    let player = number_of(&mut game.clients[client]);
    let world = game.clients[seen_by].world_mut();
    let mut crew = world.query::<(&PlayerNumber, &Vitals)>();
    let found = crew.iter(world).find(|(number, _)| number.0 == player);
    *found.expect("they are in the ship").1
}

/// Two players: the first in the port side room and the second in the hall.
fn two_rooms() -> Game {
    let mut game = Game::new(&[Bot::Idle, Bot::Idle]);
    game.start();
    game.run(3.0);
    put(&mut game, 0, PORT_ROOM);
    put(&mut game, 1, HALL);
    game.run(1.0);
    game
}

#[test]
fn a_breach_suffocates_one_room_and_a_closed_door_saves_the_rest() {
    let mut game = two_rooms();
    let door = port_door();
    press(&mut game, 0, use_thing(Target::Door(door)));
    for client in &mut game.clients {
        let mut doors = client.world_mut().query::<&Door>();
        let shut: Vec<u8> = doors
            .iter(client.world())
            .filter(|door| !door.open)
            .map(|door| door.number)
            .collect();
        assert_eq!(shut, [door], "both players see which door is shut");
        let hull = client.world().resource::<Hull>();
        let layout = client.world().resource::<ShipLayout>();
        let mut cells = layout.doors[usize::from(door)].cells();
        assert!(cells.all(|cell| hull.is_solid(cell)));
    }

    press(&mut game, 0, breach());
    let mut leaks = game.clients[1].world_mut().query::<&ShipAir>();
    let leaks = &leaks.single(game.clients[1].world()).unwrap().leaks;
    assert!(!leaks.is_empty(), "the other player can see the leak");

    game.skip(150.0);
    let inside = vitals_of(&mut game, 0, 1);
    let outside = vitals_of(&mut game, 1, 1);
    assert!(inside.air.pressure < 10.0, "{inside:?}");
    assert!(!inside.awake && !inside.alive, "{inside:?}");
    assert!((outside.air.pressure - 101.3).abs() < 1.0, "{outside:?}");
    assert_eq!(outside.awareness, 1.0, "{outside:?}");

    let mut doors = game.clients[1].world_mut().query::<&Door>();
    for seen in doors.iter(game.clients[1].world()) {
        assert_eq!(seen.warning, seen.number == door, "{seen:?}");
    }

    // The one who died gives up, and wakes where there is air.
    let give_up = PlayerInput {
        succumb: true,
        ..default()
    };
    press(&mut game, 0, give_up);
    game.run(1.0);
    let back = vitals_of(&mut game, 0, 0);
    assert!(back.awake && back.air.pressure > 100.0, "{back:?}");
    let organs = game
        .server
        .world_mut()
        .query::<&Organ>()
        .iter(game.server.world())
        .count();
    assert_eq!(organs, 6, "the old organs are gone");
}

#[test]
fn an_open_door_shares_the_trouble_and_a_patch_ends_it() {
    let mut game = two_rooms();
    press(&mut game, 0, breach());
    game.skip(60.0);
    let hall = vitals_of(&mut game, 1, 1);
    assert!(hall.air.pressure < 90.0, "{hall:?}");

    let world = game.server.world_mut();
    let hole = world.query::<&Damage>().single(world).unwrap().cells()[0];
    // Wherever the hole is, stand in the open next to it.
    let layout = world.resource::<ShipLayout>().clone();
    let hull = world.resource::<Hull>().clone();
    let spot = layout
        .indoors
        .iter()
        .filter(|cell| cell.y == 1)
        .map(|cell| (cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5)) * 0.5)
        .find(|&place| {
            let body = CrewBody::at(place);
            body.fits(&hull) && Target::Hole(hole).is_in_reach(&body, &layout, &hull)
        })
        .expect("the hole can be reached");
    put(&mut game, 1, spot);
    press(&mut game, 1, use_thing(Target::Hole(hole)));
    for app in game.clients.iter_mut().chain([&mut game.server]) {
        let mut damage = app.world_mut().query::<&Damage>();
        let damage = damage.single(app.world()).unwrap();
        assert!(damage.cells().is_empty(), "{damage:?}");
    }
    let before = vitals_of(&mut game, 1, 1).air.pressure;
    game.skip(60.0);
    let after = vitals_of(&mut game, 1, 1).air.pressure;
    assert!(after > before + 5.0, "from {before} to {after} kPa");
}

#[test]
fn a_disaster_carries_on_the_same_after_loading() {
    let folder = std::env::temp_dir().join(format!("spessman-test-{}", std::process::id()));
    let path = folder.join("disaster.ron");

    let mut game = Game::new(&[Bot::Idle]);
    game.start();
    game.run(3.0);
    put(&mut game, 0, PORT_ROOM);
    game.run(0.5);
    press(&mut game, 0, use_thing(Target::Door(port_door())));
    press(&mut game, 0, breach());
    game.run(10.0);
    let saved = SavedGame::of(game.server.world_mut());
    saved.write(&path).unwrap();
    let saved_at = saved.ticks();
    let finish = |game: &mut Game| {
        loop {
            game.frame();
            let now = SavedGame::of(game.server.world_mut());
            if now.ticks() >= saved_at + 1500 {
                return now;
            }
        }
    };
    let carried_on = finish(&mut game);
    let vitals = vitals_of(&mut game, 0, 0);
    assert!(vitals.blood_oxygen < 0.6, "it is a disaster: {vitals:?}");
    drop(game);

    let loaded = SavedGame::read(&path).unwrap().expect("a save");
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(loaded, saved);

    // With nobody there, nothing happens.
    let mut empty = Game::load(&[], Some(loaded.clone()));
    empty.start();
    empty.run(0.1);
    assert_eq!(SavedGame::of(empty.server.world_mut()), loaded);
    // Not even to a ship that was on the move.
    let world = empty.server.world_mut();
    let mut speed = world
        .query_filtered::<&mut LinearVelocity, With<Damage>>()
        .single_mut(world)
        .unwrap();
    speed.0 = Vec3::X * 20.0;
    let before = SavedGame::of(world);
    empty.run(5.0);
    assert_eq!(SavedGame::of(empty.server.world_mut()), before);
    drop(empty);

    let mut game = Game::load(&[Bot::Idle], Some(loaded));
    game.start();
    assert_eq!(finish(&mut game), carried_on);
}

#[test]
fn leaving_and_coming_back_gives_you_the_same_body() {
    let mut game = Game::new(&[Bot::Idle]);
    game.start();
    game.run(3.0);
    put(&mut game, 0, PORT_ROOM);
    game.run(0.5);

    let client = game.clients.remove(0);
    drop(client);
    game.skip(15.0);
    let world = game.server.world_mut();
    assert_eq!(world.query::<&CrewState>().iter(world).count(), 0);
    assert_eq!(world.query::<&Organ>().iter(world).count(), 0);
    let save = SavedGame::of(world);
    drop(game);

    let mut game = Game::load(&[Bot::Idle], Some(save));
    game.start();
    game.run(3.0);
    let world = game.clients[0].world_mut();
    let mut own = world.query_filtered::<&CrewState, LocalCrew>();
    let own = own.single(world).unwrap();
    assert!(own.position.distance(PORT_ROOM) < 0.1, "{own:?}");
}
