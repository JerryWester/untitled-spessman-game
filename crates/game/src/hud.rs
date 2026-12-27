//! Words on the screen: what the ship is doing and which keys do what.

use bevy::prelude::*;
use bevy::text::FontSize;
use spessman_crew::Target;
use spessman_net::client::{ConnectionState, LocalCrew};
use spessman_net::protocol::{
    CrewState, Door, Helm, PlayerNumber, ShipAir, ShipPose, Vent, Vitals,
};
use spessman_ship::vents::VentMode;

use crate::aim::Aim;
use crate::camera::Orbit;

const WALKING_KEYS: &str = "WASD walk   Shift run   Space jump   F9 test breach";
const FLYING_KEYS: &str = "WASD thrust   Space / Ctrl up and down   Arrows turn   Q / E roll\n\
                           X hold course   F get up";
const THIRD_PERSON_KEYS: &str = "Right-drag look   Scroll zoom, all the way in for first person";
const FIRST_PERSON_KEYS: &str =
    "Mouse look   Hold Alt to free the mouse   Scroll out for third person";

#[derive(Component)]
struct ShipReadout;

/// What is wrong, if anything is.
#[derive(Component)]
struct Warnings;

/// Closes in as the player loses consciousness.
#[derive(Component)]
struct Darkness;

#[derive(Component)]
struct Prompt;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, build_hud).add_systems(
            Update,
            (update_readout, update_warnings, update_prompt, darken),
        );
    }
}

fn build_hud(mut commands: Commands) {
    let font = TextFont {
        font_size: FontSize::Px(18.0),
        ..default()
    };
    commands.spawn((
        Darkness,
        BackgroundColor(Color::NONE),
        GlobalZIndex(-1),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
    ));
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            top: px(14),
            left: px(16),
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            ..default()
        })
        .with_children(|column| {
            column.spawn((
                ShipReadout,
                Text::default(),
                font.clone(),
                TextShadow::default(),
            ));
            column.spawn((
                Warnings,
                Text::default(),
                font.clone(),
                TextColor(Color::srgb(1.0, 0.35, 0.25)),
                TextShadow::default(),
            ));
        });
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
    ship: Option<Single<(&ShipPose, &Helm, &ShipAir)>>,
    crew: Option<Single<&Vitals, LocalCrew>>,
    mut text: Single<&mut Text, With<ShipReadout>>,
) {
    let mut lines = ship.map_or(String::new(), |ship| {
        let (pose, helm, air) = *ship;
        let flown_by = match (helm.pilot, helm.holding_course) {
            (Some(PlayerNumber(n)), false) => format!("Player {} is flying", n + 1),
            (_, true) => "Holding course".into(),
            (None, false) => "Nobody at the helm".into(),
        };
        format!(
            "{:.0} m/s\n{flown_by}\nAir tank {:.0}%",
            pose.velocity.length(),
            air.tank * 100.0
        )
    });
    if let Some(vitals) = crew {
        let air = vitals.air;
        lines += &format!(
            "\n\nAir here {:.0} kPa\n  Oxygen {:.1} kPa\n  Carbon dioxide {:.1} kPa\nBlood oxygen {:.0}%",
            air.pressure,
            air.oxygen,
            air.carbon_dioxide,
            vitals.blood_oxygen * 100.0
        );
    }
    text.set_if_neq(Text(lines));
}

fn update_warnings(
    ship: Option<Single<&ShipAir>>,
    crew: Option<Single<&Vitals, LocalCrew>>,
    mut text: Single<&mut Text, With<Warnings>>,
) {
    let mut warnings = Vec::new();
    if let Some(ship) = ship {
        if !ship.leaks.is_empty() {
            warnings.push("Hull breach: air is escaping");
        }
        if ship.tank < 0.15 {
            warnings.push("The air tank is nearly empty");
        }
    }
    if let Some(vitals) = crew {
        if vitals.air.oxygen < 14.0 {
            warnings.push("Too little oxygen here");
        }
        if vitals.air.carbon_dioxide > 3.0 {
            warnings.push("The air here is stale");
        }
        if vitals.awake && vitals.awareness < 0.8 {
            warnings.push("You feel faint");
        }
    }
    text.set_if_neq(Text(warnings.join("\n")));
}

/// The view darkens as the player's mind goes, and stays a little see-through so
/// that they can watch for rescue.
fn darken(
    time: Res<Time>,
    crew: Option<Single<&Vitals, LocalCrew>>,
    mut darkness: Single<&mut BackgroundColor, With<Darkness>>,
) {
    let wanted = crew.map_or(0.0, |vitals| {
        if vitals.awake {
            (1.0 - vitals.awareness) * 0.75
        } else {
            0.85
        }
    });
    let now = darkness.0.alpha();
    let next = now + (wanted - now) * (time.delta_secs() * 3.0).min(1.0);
    if (next - now).abs() > 1e-4 {
        darkness.0 = Color::BLACK.with_alpha(next);
    }
}

/// What the use key would do.
fn describe(
    target: Target,
    seat_is_taken: bool,
    doors: &Query<&Door>,
    vents: &Query<&Vent>,
) -> &'static str {
    match target {
        Target::Seat if seat_is_taken => "Somebody is in the pilot's seat",
        Target::Seat => "F  Take the helm",
        Target::Door(number) => {
            let door = doors.iter().find(|door| door.number == number);
            match door.map(|door| (door.open, door.warning)) {
                Some((false, true)) => "F  Open the door (thin air on one side)",
                Some((false, false)) => "F  Open the door",
                _ => "F  Close the door",
            }
        }
        Target::Vent(number) => {
            let vent = vents.iter().find(|vent| vent.number == number);
            match vent.map(|vent| vent.mode) {
                Some(VentMode::Shut) => "F  Open the air vent and refill the room",
                Some(VentMode::Refilling) => "F  Shut the air vent (refilling the room)",
                _ => "F  Shut the air vent",
            }
        }
        Target::Hole(_) => "Hold F  Patch the hull",
    }
}

fn update_prompt(
    connection: ConnectionState,
    orbit: Res<Orbit>,
    aim: Res<Aim>,
    crew: Option<Single<(&CrewState, &Vitals), LocalCrew>>,
    helm: Option<Single<&Helm>>,
    doors: Query<&Door>,
    vents: Query<&Vent>,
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
        Some(crew) if !crew.1.alive => "You have died\nG  Wake up in a new body".into(),
        Some(crew) if !crew.1.awake => {
            "You passed out. You may come round if the air gets better\n\
             G  Give up and wake up in a new body"
                .into()
        }
        Some(crew) if crew.0.seated => format!("{FLYING_KEYS}\n{camera_keys}"),
        Some(_) => {
            let taken = helm.is_some_and(|helm| helm.pilot.is_some());
            let usable = aim
                .for_key
                .map_or("", |target| describe(target, taken, &doors, &vents));
            format!("{usable}\n{WALKING_KEYS}\n{camera_keys}")
        }
    };
    text.set_if_neq(Text(line));
}
