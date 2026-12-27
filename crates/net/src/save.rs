//! Saving the game to a file and carrying on from it.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::math::DVec3;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use spessman_body::{
    Airway, Blood, BodyPools, Condition, ImplantedIn, Organ, OrganKind, human_organs,
};
use spessman_crew::CrewBody;
use spessman_matter::Mixture;
use spessman_ship::air::Atmosphere;
use spessman_ship::flight::FlightInput;
use spessman_ship::hull::Damage;
use spessman_ship::physics::{AngularVelocity, Controls, LinearVelocity, Position, Rotation};
use spessman_ship::vents::{AirTank, VentMode};

use crate::life::{Clock, Hands, Insides, Openness};
use crate::protocol::*;
use crate::server::somebody_is_playing;

/// Changes when old saves can no longer be read.
const VERSION: u32 = 1;
const AUTOSAVE_SECONDS: u64 = 60;

/// Everything worth keeping about a game.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedGame {
    version: u32,
    pub(crate) ticks: u64,
    pub(crate) ship: SavedShip,
    /// Everybody who has played, by account.
    pub(crate) people: BTreeMap<u64, Person>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct SavedShip {
    pub position: DVec3,
    pub rotation: Quat,
    pub velocity: Vec3,
    pub spin: Vec3,
    /// What the helm is locked to, if it is.
    pub held_course: Option<FlightInput>,
    pub damage: Damage,
    /// The first cell of each zone, and its air. A new ship has none yet.
    pub air: Option<Vec<(IVec3, Mixture)>>,
    pub tank: AirTank,
    /// Whether each door is open, and how far it has moved.
    pub doors: Vec<(bool, f32)>,
    pub vents: Vec<VentMode>,
}

/// A crew member, with what is inside them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Person {
    pub body: CrewBody,
    airway: Airway,
    blood: Blood,
    condition: Condition,
    /// Each organ and how healthy it is.
    organs: Vec<(OrganKind, f32)>,
}

impl Person {
    pub fn healthy(body: CrewBody) -> Self {
        let pools = BodyPools::human();
        Self {
            body,
            airway: pools.airway,
            blood: pools.blood,
            condition: pools.condition,
            organs: human_organs()
                .map(|(kind, organ)| (kind, organ.condition))
                .collect(),
        }
    }

    fn new(body: CrewBody, insides: InsidesItem, organs: &Query<(&OrganKind, &Organ)>) -> Self {
        let (airway, blood, condition, implanted) = insides;
        Self {
            body,
            airway: airway.clone(),
            blood: blood.clone(),
            condition: *condition,
            organs: implanted
                .into_iter()
                .flat_map(|implanted| implanted.iter())
                .filter_map(|organ| organs.get(organ).ok())
                .map(|(kind, organ)| (*kind, organ.condition))
                .collect(),
        }
    }

    /// Puts their insides into a crew member that has none yet.
    pub fn inhabit(self, crew: Entity, commands: &mut Commands) {
        commands.entity(crew).insert((
            Hands::default(),
            Vitals::new(&self.condition, AirReading::default()),
            BodyPools::new(self.airway, self.blood, self.condition),
        ));
        for (kind, condition) in self.organs {
            let organ = kind.spawn(Organ { condition }, commands);
            commands.entity(organ).insert(ImplantedIn(crew));
        }
    }
}

type InsidesItem<'a> = (
    &'a Airway,
    &'a Blood,
    &'a Condition,
    Option<&'a spessman_body::Organs>,
);

/// Whose crew member this is, whether or not they are playing.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Account(pub u64);

/// Crew members whose players are away.
#[derive(Resource, Debug, Default)]
pub(crate) struct Absent(pub BTreeMap<u64, Person>);

impl SavedGame {
    /// How long the game has been played, in simulation steps.
    pub fn ticks(&self) -> u64 {
        self.ticks
    }

    /// Reads a save, or nothing if there is no such file yet.
    pub fn read(path: &Path) -> Result<Option<Self>, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("can't open {}: {error}", path.display())),
        };
        #[derive(Deserialize)]
        struct Header {
            version: u32,
        }
        let bad = |error| format!("{} is not a save that works: {error}", path.display());
        let Header { version } = ron::from_str(&text).map_err(bad)?;
        if version != VERSION {
            return Err(format!(
                "{} was saved by a different version of the game",
                path.display()
            ));
        }
        ron::from_str(&text).map(Some).map_err(bad)
    }

    /// Writes to one side first, so that a crash can't leave half a save.
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::new().depth_limit(3))
            .map_err(std::io::Error::other)?;
        let unfinished = path.with_extension("tmp");
        let mut file = fs::File::create(&unfinished)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(unfinished, path)
    }

    /// Everything as it is right now.
    pub fn of(world: &mut World) -> Self {
        world
            .run_system_cached(take_snapshot)
            .expect("the server has a ship")
    }
}

fn take_snapshot(
    clock: Res<Clock>,
    absent: Res<Absent>,
    ship: Single<(
        (&Position, &Rotation, &LinearVelocity, &AngularVelocity),
        (&Helm, &Controls),
        (&Damage, &Atmosphere, &AirTank),
    )>,
    doors: Query<(&Door, &Openness)>,
    vents: Query<&Vent>,
    crew: Query<(&Account, &CrewState, Insides)>,
    organs: Query<(&OrganKind, &Organ)>,
) -> SavedGame {
    let (motion, (helm, controls), (damage, air, tank)) = *ship;
    let mut doors: Vec<_> = doors.iter().collect();
    doors.sort_by_key(|(door, _)| door.number);
    let mut vents: Vec<_> = vents.iter().collect();
    vents.sort_by_key(|vent| vent.number);
    let mut people = absent.0.clone();
    people.extend(
        crew.iter()
            .map(|(account, state, insides)| (account.0, Person::new(state.0, insides, &organs))),
    );

    SavedGame {
        version: VERSION,
        ticks: clock.0,
        ship: SavedShip {
            position: motion.0.0,
            rotation: motion.1.0,
            velocity: motion.2.0,
            spin: motion.3.0,
            held_course: helm.holding_course.then_some(controls.0),
            damage: damage.clone(),
            air: Some(
                air.zones()
                    .iter()
                    .map(|zone| (zone.first_cell(), zone.air.clone()))
                    .collect(),
            ),
            tank: tank.clone(),
            doors: doors
                .iter()
                .map(|(door, openness)| (door.open, openness.0))
                .collect(),
            vents: vents.iter().map(|vent| vent.mode).collect(),
        },
        people,
    }
}

/// Remembers a crew member when their player leaves, and clears up their organs.
pub(crate) fn remember_leaver(
    leaving: On<Remove<Account>>,
    crew: Query<(&Account, &CrewState, Insides)>,
    organs: Query<(&OrganKind, &Organ)>,
    mut absent: ResMut<Absent>,
    mut commands: Commands,
) {
    let Ok((account, state, insides)) = crew.get(leaving.entity) else {
        return;
    };
    for organ in insides.3.into_iter().flat_map(|organs| organs.iter()) {
        commands.entity(organ).despawn();
    }
    let person = Person::new(state.0, insides, &organs);
    absent.0.insert(account.0, person);
}

/// Saves once a minute while somebody is playing, whenever somebody leaves, and
/// when the server stops.
pub struct AutosavePlugin(pub PathBuf);

#[derive(Resource)]
struct SavePath(PathBuf);

impl Plugin for AutosavePlugin {
    fn build(&self, app: &mut App) {
        let regularly =
            bevy::time::common_conditions::on_timer(Duration::from_secs(AUTOSAVE_SECONDS));
        app.insert_resource(SavePath(self.0.clone())).add_systems(
            Last,
            save.run_if(
                on_message::<AppExit>
                    .or_else(resource_changed::<Absent>)
                    .or_else(regularly.and_then(somebody_is_playing)),
            ),
        );
    }
}

fn save(world: &mut World) {
    let path = world.resource::<SavePath>().0.clone();
    match SavedGame::of(world).write(&path) {
        Ok(()) => debug!("Saved to {}", path.display()),
        Err(error) => error!("Couldn't save to {}: {error}", path.display()),
    }
}
