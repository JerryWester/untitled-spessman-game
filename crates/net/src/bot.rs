//! Players that play by themselves, for trying things out alone and for tests.

use bevy::prelude::*;
use spessman_crew::{CrewInput, Target};
use spessman_ship::flight::FlightInput;

use crate::client::{LocalCrew, LocalInput};
use crate::protocol::{CrewState, PlayerInput};

/// Drives the local player by script.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bot {
    /// Walks laps of the main hall.
    Walker,
    /// Takes the seat, then flies in changing turns.
    Pilot,
    /// Does nothing, so that whoever adds it can press its buttons themselves.
    Idle,
}

/// Corners of the lap around the hall, in the ship's space.
const LAP: [Vec2; 4] = [
    Vec2::new(-3.0, 2.0),
    Vec2::new(3.0, 2.0),
    Vec2::new(3.0, 5.0),
    Vec2::new(-3.0, 5.0),
];

/// Way from the hall, up the corridor, to the pilot's seat.
const TO_THE_SEAT: [Vec2; 2] = [Vec2::new(0.25, 1.8), Vec2::new(0.25, -5.2)];

pub struct BotPlugin(pub Bot);

impl Plugin for BotPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0)
            .add_systems(FixedPreUpdate, think.before(crate::client::SendInput));
    }
}

fn think(
    bot: Res<Bot>,
    time: Res<Time>,
    crew: Option<Single<&CrewState, LocalCrew>>,
    mut input: ResMut<LocalInput>,
    mut next: Local<usize>,
) {
    let Some(crew) = crew else { return };
    let route = match *bot {
        Bot::Idle => return,
        Bot::Walker => &LAP[..],
        Bot::Pilot => &TO_THE_SEAT[..],
    };

    let here = Vec2::new(crew.position.x, crew.position.z);
    let looping = *bot == Bot::Walker;
    if *next < route.len() && here.distance(route[*next]) < 0.4 {
        *next += 1;
        if looping {
            *next %= route.len();
        }
    }

    input.0 = if let Some(&target) = route.get(*next) {
        let way = target - here;
        PlayerInput {
            crew: CrewInput {
                walk: Vec2::Y,
                yaw: f32::atan2(-way.x, -way.y),
                ..default()
            },
            ..default()
        }
    } else {
        PlayerInput {
            crew: CrewInput {
                interact: (!crew.seated).then_some(Target::Seat),
                ..default()
            },
            flight: manoeuvre(time.elapsed_secs()),
            ..default()
        }
    };
}

/// Hard flying that never settles: thrust and turns on every axis.
pub fn manoeuvre(seconds: f32) -> FlightInput {
    let swing = |period: f32| (seconds * std::f32::consts::TAU / period).sin();
    FlightInput {
        thrust: Vec3::new(swing(7.0), swing(5.0) * 0.5, -1.0),
        turn: Vec3::new(swing(11.0), 1.0, swing(13.0)),
    }
}
