//! Life support on the server: the air in the ship, the doors, the vents, the
//! holes, and the bodies that depend on all of it.

use bevy::prelude::*;
use lightyear::prelude::input::native::ActionState;
use lightyear::prelude::*;
use spessman_body::{
    Airway, BODY_STEP, Blood, BodyPools, Condition, ImplantedIn, Organs, human_organs, run_bodies,
};
use spessman_crew::{CrewBody, Target};
use spessman_matter::Substance;
use spessman_ship::air::{Atmosphere, Zone};
use spessman_ship::grid::{CELL, Grid, centre_of};
use spessman_ship::hull::{Damage, Hull, nearest_outer_wall};
use spessman_ship::layout::ShipLayout;
use spessman_ship::vents::{AirTank, run_vent};

use crate::TICK_RATE;
use crate::protocol::*;
use crate::save::{Account, SavedShip};
use crate::server::{Used, somebody_is_playing};

/// Ticks between updates of the air.
const AIR_TICKS: u64 = 12;
const AIR_STEP: f64 = AIR_TICKS as f64 / TICK_RATE;
/// Ticks between updates of every body.
const BODY_TICKS: u64 = (BODY_STEP * TICK_RATE) as u64;
/// How fast a door slides, in door widths per second.
const DOOR_SPEED: f32 = 2.0;
/// Doors warn about air with less oxygen than this, in kPa.
const THIN_AIR: f64 = 14.0;
/// Seconds between patches while the button is held.
const PATCH_TIME: f32 = 0.4;
/// The most leaks that players are shown.
const SHOWN_LEAKS: usize = 16;
const NORMAL_PRESSURE: f64 = 101.3;

/// Set in `FixedUpdate` where everything here happens.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LifeSystems;

/// Ticks that have been played, which decides when the slower updates run.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub(crate) struct Clock(pub u64);

/// How far open a door is right now, from 0 to 1.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Openness(pub f32);

/// What a crew member's hands are busy with.
#[derive(Component, Default)]
pub(crate) struct Hands {
    patch_wait: f32,
    breach_was_pressed: bool,
}

pub(crate) struct LifePlugin;

impl Plugin for LifePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Clock>()
            .add_systems(FixedPreUpdate, reshape_air.run_if(somebody_is_playing))
            .add_systems(
                FixedUpdate,
                (
                    use_devices,
                    slide_doors,
                    patch_holes,
                    test_breaches,
                    (work_vents, move_air, publish_air)
                        .chain()
                        .run_if(every(AIR_TICKS)),
                    (breathe, run_bodies(), publish_vitals)
                        .chain()
                        .run_if(every(BODY_TICKS)),
                    replace_bodies,
                    |mut clock: ResMut<Clock>| clock.0 += 1,
                )
                    .chain()
                    .in_set(LifeSystems)
                    .run_if(somebody_is_playing),
            );
    }
}

fn every(ticks: u64) -> impl Fn(Res<Clock>) -> bool + Clone {
    move |clock| clock.0.is_multiple_of(ticks)
}

/// The parts of a ship that keep people alive.
pub(crate) fn ship_life(layout: &ShipLayout, saved: SavedShip) -> impl Bundle {
    let mut air = match &saved.air {
        None => Atmosphere::fresh(layout, &saved.damage),
        Some(_) => Atmosphere::empty(layout, &saved.damage),
    };
    for (cell, mixture) in saved.air.into_iter().flatten() {
        if let Some(zone) = air.at_mut(cell) {
            zone.air.add(mixture);
        }
    }
    (saved.damage, air, saved.tank, ShipAir::default())
}

pub(crate) fn spawn_devices(commands: &mut Commands, layout: &ShipLayout, saved: &SavedShip) {
    for number in 0..layout.doors.len() {
        let (open, openness) = saved.doors.get(number).copied().unwrap_or((true, 1.0));
        commands.spawn((
            Name::from(format!("Door {number}")),
            Door {
                number: number as u8,
                open,
                warning: false,
            },
            Openness(openness),
            Replicate::to_clients(NetworkTarget::All),
        ));
    }
    for number in 0..layout.vents.len() {
        commands.spawn((
            Name::from(format!("Vent {number}")),
            Vent {
                number: number as u8,
                mode: saved.vents.get(number).copied().unwrap_or_default(),
            },
            Replicate::to_clients(NetworkTarget::All),
        ));
    }
}

fn reshape_air(
    layout: Res<ShipLayout>,
    mut ships: Query<(Ref<Damage>, &mut Atmosphere), Changed<Damage>>,
) {
    for (damage, mut air) in &mut ships {
        // A new ship's air already has the right shape.
        if !damage.is_added() {
            air.reshape(&layout, &damage);
        }
    }
}

fn use_devices(
    mut used: MessageReader<Used>,
    layout: Res<ShipLayout>,
    hull: Res<Hull>,
    crew: Query<&CrewState>,
    mut doors: Query<&mut Door>,
    mut vents: Query<&mut Vent>,
) {
    for Used { by, what } in used.read() {
        let in_reach = crew
            .get(*by)
            .is_ok_and(|user| what.is_in_reach(user, &layout, &hull));
        if !in_reach {
            continue;
        }
        match *what {
            Target::Door(number) => {
                let Some(mut door) = doors.iter_mut().find(|door| door.number == number) else {
                    continue;
                };
                let blocked = layout.doors[usize::from(number)]
                    .cells()
                    .any(|cell| crew.iter().any(|body| body.is_in(cell)));
                if !(door.open && blocked) {
                    door.open = !door.open;
                }
            }
            Target::Vent(number) => {
                if let Some(mut vent) = vents.iter_mut().find(|vent| vent.number == number) {
                    vent.mode = vent.mode.switched();
                }
            }
            // Sitting down is part of moving, and patching takes more than one press.
            Target::Seat | Target::Hole(_) => {}
        }
    }
}

fn slide_doors(time: Res<Time>, mut doors: Query<(&Door, &mut Openness)>) {
    let step = DOOR_SPEED * time.delta_secs();
    for (door, mut openness) in &mut doors {
        let target = f32::from(u8::from(door.open));
        openness.0 += (target - openness.0).clamp(-step, step);
    }
}

/// Holding the button on a hole closes it one block at a time.
fn patch_holes(
    time: Res<Time>,
    layout: Res<ShipLayout>,
    hull: Res<Hull>,
    mut ship: Single<&mut Damage>,
    mut crew: Query<(&CrewState, &ActionState<PlayerInput>, &mut Hands)>,
    bodies: Query<&CrewState>,
) {
    for (body, input, mut hands) in &mut crew {
        hands.patch_wait = (hands.patch_wait - time.delta_secs()).max(0.0);
        let Some(Target::Hole(cell)) = input.0.crew.interact else {
            continue;
        };
        let can_patch = hands.patch_wait == 0.0
            && !body.down
            && !body.seated
            && ship.contains(cell)
            && Target::Hole(cell).is_in_reach(body, &layout, &hull)
            && !bodies.iter().any(|body| body.is_in(cell));
        if can_patch {
            ship.patch(cell);
            hands.patch_wait = PATCH_TIME;
        }
    }
}

fn test_breaches(
    layout: Res<ShipLayout>,
    hull: Res<Hull>,
    mut ship: Single<&mut Damage>,
    mut crew: Query<(&CrewState, &ActionState<PlayerInput>, &mut Hands)>,
) {
    for (body, input, mut hands) in &mut crew {
        let pressed = input.0.test_breach && !hands.breach_was_pressed;
        hands.breach_was_pressed = input.0.test_breach;
        if pressed && let Some(cell) = nearest_outer_wall(body.eye(), &layout, &hull) {
            ship.break_around(centre_of(cell), 0.0, &layout);
        }
    }
}

fn work_vents(
    layout: Res<ShipLayout>,
    ship: Single<(&mut Atmosphere, &mut AirTank)>,
    mut vents: Query<&mut Vent>,
) {
    let (mut air, mut tank) = ship.into_inner();
    // Always in the same order, so that a loaded game carries on exactly the same.
    for mut vent in vents
        .iter_mut()
        .sort_unstable_by_key::<&Vent, _>(|vent| vent.number)
    {
        let place = layout.vents[usize::from(vent.number)] + Vec3::Y * 0.1;
        if let Some(zone) = air.at_mut(Grid::cell_at(place)) {
            let next = run_vent(vent.mode, zone, &mut tank.0, AIR_STEP);
            let number = vent.number;
            vent.set_if_neq(Vent { number, mode: next });
        }
    }
}

fn move_air(mut air: Single<&mut Atmosphere>, doors: Query<(&Door, &Openness)>) {
    let mut openness = [0.0; u8::MAX as usize + 1];
    for (door, open) in &doors {
        openness[usize::from(door.number)] = open.0;
    }
    air.flow(|door| openness[door], AIR_STEP);
}

fn publish_air(
    layout: Res<ShipLayout>,
    ship: Single<(&Atmosphere, &AirTank, &mut ShipAir)>,
    mut doors: Query<&mut Door>,
) {
    let (air, tank, mut shown) = ship.into_inner();
    let mut leaks: Vec<LeakSpot> = air
        .leaks()
        .map(|leak| LeakSpot {
            cell: leak.cell,
            outwards: leak.outwards,
            strength: ((leak.pressure / NORMAL_PRESSURE * 20.0).round() / 20.0) as f32,
        })
        .filter(|leak| leak.strength > 0.0)
        .collect();
    leaks.sort_by(|a, b| b.strength.total_cmp(&a.strength));
    leaks.truncate(SHOWN_LEAKS);
    shown.set_if_neq(ShipAir {
        tank: ((tank.oxygen_left() * 200.0).round() / 200.0) as f32,
        leaks,
    });

    let oxygen = Substance::oxygen();
    for mut door in &mut doors {
        let doorway = layout.doors[usize::from(door.number)];
        let size = doorway.max - doorway.min;
        let through = if size.x < size.z { IVec3::X } else { IVec3::Z };
        let warning = [doorway.min - through, doorway.max + through]
            .into_iter()
            .filter_map(|cell| air.at(cell))
            .any(|zone| zone.air.partial_pressure(oxygen, zone.volume()) < THIN_AIR);
        let new = Door { warning, ..*door };
        door.set_if_neq(new);
    }
}

fn breathe(mut air: Single<&mut Atmosphere>, mut crew: Query<(&Account, &CrewState, &mut Airway)>) {
    let in_order = crew
        .iter_mut()
        .sort_unstable_by_key::<&Account, _>(|account| account.0);
    for (_, body, mut airway) in in_order {
        let around = air.at_mut(Grid::cell_at(body.face())).map(|zone| {
            let volume = zone.volume();
            (&mut zone.air, volume)
        });
        airway.breathe(around, BODY_STEP);
    }
}

fn publish_vitals(
    air: Single<&Atmosphere>,
    mut crew: Query<(&CrewState, &Condition, &mut Vitals)>,
) {
    for (body, condition, mut vitals) in &mut crew {
        vitals.set_if_neq(Vitals::new(condition, read_air(&air, body)));
    }
}

/// What a gauge would say where somebody is breathing.
fn read_air(air: &Atmosphere, body: &CrewBody) -> AirReading {
    let Some(zone) = air.at(Grid::cell_at(body.face())) else {
        return AirReading::default();
    };
    let part = |substance| zone.air.partial_pressure(substance, zone.volume()) as f32;
    AirReading {
        pressure: zone.pressure() as f32,
        oxygen: part(Substance::oxygen()),
        carbon_dioxide: part(Substance::carbon_dioxide()),
    }
}

/// Gives whoever has given up a new body. Later this is the cloning pod's job,
/// and the old body will stay where it fell.
fn replace_bodies(
    layout: Res<ShipLayout>,
    hull: Res<Hull>,
    air: Single<&Atmosphere>,
    mut crew: Query<(
        Entity,
        &PlayerNumber,
        &ActionState<PlayerInput>,
        &Condition,
        &mut CrewState,
        &mut Vitals,
        &Organs,
    )>,
    mut commands: Commands,
) {
    for (entity, number, input, condition, mut state, mut vitals, organs) in &mut crew {
        if !input.0.succumb || condition.awake {
            continue;
        }
        info!("Player {} succumbed", number.0 + 1);
        for organ in organs.iter() {
            commands.entity(organ).despawn();
        }
        let pools = BodyPools::human();
        state.0 = CrewBody::at(safest_place(&layout, &hull, &air));
        *vitals = Vitals::new(&pools.condition, read_air(&air, &state));
        commands.entity(entity).insert(pools);
        for (kind, organ) in human_organs() {
            let organ = kind.spawn(organ, &mut commands);
            commands.entity(organ).insert(ImplantedIn(entity));
        }
    }
}

/// Where in the ship there is room to stand and the most oxygen. The usual
/// starting places come first if they are as good as anywhere.
fn safest_place(layout: &ShipLayout, hull: &Hull, air: &Atmosphere) -> Vec3 {
    let oxygen = |place: Vec3| {
        let body = CrewBody::at(place);
        let kpa = air
            .at(Grid::cell_at(body.face()))
            .map_or(0.0, |zone: &Zone| {
                zone.air
                    .partial_pressure(Substance::oxygen(), zone.volume())
            });
        // Whole kPa, so that tiny differences don't matter.
        if body.fits(hull) { kpa.round() } else { -1.0 }
    };
    let on_deck = layout.indoors.iter().filter(|cell| cell.y == 1);
    let anywhere = on_deck.map(|&cell| centre_of(cell) - Vec3::Y * CELL / 2.0);
    let mut best = layout.crew_starts[0];
    for place in layout.crew_starts.iter().copied().chain(anywhere) {
        if oxygen(place) > oxygen(best) {
            best = place;
        }
    }
    best
}

/// What a body is made of, for saving it.
pub(crate) type Insides = (
    &'static Airway,
    &'static Blood,
    &'static Condition,
    Option<&'static Organs>,
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_body_wakes_where_there_is_air() {
        let layout = ShipLayout::starter();
        let hull = Hull(layout.grid.clone());
        let damage = Damage::default();
        let mut air = Atmosphere::fresh(&layout, &damage);
        assert_eq!(safest_place(&layout, &hull, &air), layout.crew_starts[0]);

        // Empty the hall, where everybody starts.
        let first_hall_row = layout
            .crew_starts
            .iter()
            .map(|s| s.z)
            .fold(f32::MAX, f32::min)
            - 1.5;
        for cell in layout
            .indoors
            .iter()
            .filter(|c| centre_of(**c).z > first_hall_row)
        {
            air.at_mut(*cell).unwrap().air = default();
        }
        let place = safest_place(&layout, &hull, &air);
        assert!(place.z < first_hall_row, "{place}");
    }
}
