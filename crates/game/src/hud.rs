//! Words on the screen: what the ship is doing and which keys do what.

use bevy::prelude::*;
use bevy::text::FontSize;
use spessman_net::client::{ConnectionState, LocalCrew};
use spessman_net::protocol::{CrewState, Helm, PlayerNumber, ShipPose};
use spessman_ship::layout::ShipLayout;

use crate::camera::Orbit;

const WALKING_KEYS: &str = "WASD walk   Shift run   Space jump";
const FLYING_KEYS: &str = "WASD thrust   Space / Ctrl up and down   Arrows turn   Q / E roll\n\
                           X hold course   F get up";
const THIRD_PERSON_KEYS: &str = "Right-drag look   Scroll zoom, all the way in for first person";
const FIRST_PERSON_KEYS: &str =
    "Mouse look   Hold Alt to free the mouse   Scroll out for third person";

#[derive(Component)]
struct ShipReadout;

#[derive(Component)]
struct Prompt;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, build_hud)
            .add_systems(Update, (update_readout, update_prompt));
    }
}

fn build_hud(mut commands: Commands) {
    let font = TextFont {
        font_size: FontSize::Px(18.0),
        ..default()
    };
    commands.spawn((
        ShipReadout,
        Text::default(),
        font.clone(),
        TextShadow::default(),
        Node {
            position_type: PositionType::Absolute,
            top: px(14),
            left: px(16),
            ..default()
        },
    ));
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            bottom: px(20),
            width: percent(100),
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_child((
            Prompt,
            Text::default(),
            font,
            TextShadow::default(),
            TextLayout::justify(Justify::Center),
        ));
}

fn update_readout(
    ship: Option<Single<(&ShipPose, &Helm)>>,
    mut text: Single<&mut Text, With<ShipReadout>>,
) {
    let line = ship.map_or(String::new(), |ship| {
        let (pose, helm) = *ship;
        let flown_by = match (helm.pilot, helm.holding_course) {
            (Some(PlayerNumber(n)), false) => format!("Player {} is flying", n + 1),
            (_, true) => "Holding course".into(),
            (None, false) => "Nobody at the helm".into(),
        };
        format!("{:.0} m/s\n{flown_by}", pose.velocity.length())
    });
    text.set_if_neq(Text(line));
}

fn update_prompt(
    connection: ConnectionState,
    orbit: Res<Orbit>,
    layout: Res<ShipLayout>,
    crew: Option<Single<(&CrewState, &PlayerNumber), LocalCrew>>,
    helm: Option<Single<&Helm>>,
    mut text: Single<&mut Text, With<Prompt>>,
) {
    let camera_keys = if orbit.is_first_person() {
        FIRST_PERSON_KEYS
    } else {
        THIRD_PERSON_KEYS
    };
    let line = match crew {
        None if connection.failed() => {
            "No connection to the game. Close this and try again.".into()
        }
        None => "Joining the ship...".into(),
        Some(crew) if crew.0.seated => format!("{FLYING_KEYS}\n{camera_keys}"),
        Some(crew) => {
            let taken = helm.is_some_and(|helm| helm.pilot.is_some());
            let seat = match (crew.0.can_reach(layout.seat), taken) {
                (true, false) => "F  Take the helm\n",
                (true, true) => "Somebody is in the pilot's seat\n",
                (false, _) => "",
            };
            format!("{seat}{WALKING_KEYS}\n{camera_keys}")
        }
    };
    text.set_if_neq(Text(line));
}
