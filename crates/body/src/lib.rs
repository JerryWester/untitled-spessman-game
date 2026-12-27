//! Bodies as machines.
//!
//! A body is a set of shared pools: the air in its airway and the blood in its
//! veins. An organ is an entity that works on the pools of whatever it is
//! [`ImplantedIn`]. Organs never look for each other and nothing checks what
//! kind of body they are in, so any organ runs in any body.
//!
//! Bodies run a hundred times faster than real ones and hold a hundred times as
//! much gas. Somebody shut in a small room uses up its air in about an hour and
//! not in days, and still blacks out within seconds of losing it.

mod organ;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use spessman_matter::{Mixture, Substance, fresh_air_pressures};

pub use organ::{GasExchange, ImplantedIn, Mind, Organ, OrganKind, Organs, Pump, Tissue};

/// Seconds between updates of every body.
pub const BODY_STEP: f64 = 0.5;

/// Gas that an airway holds, in m³.
const AIRWAY_VOLUME: f64 = 0.5;
/// How fast breathing swaps it with the air outside, in m³ per second.
const BREATHING: f64 = 1.0;
/// Moles of a gas that human blood takes up for each kPa of its pressure.
const BLOOD_CAPACITY: f64 = 0.211;
/// Pressure of oxygen in the blood, in kPa, below which tissue starts to starve.
const STARVING: f64 = 6.4;
/// Between these pressures, a brain goes from passing out to thinking clearly.
const FAINT: f64 = 5.3;
const CLEAR: f64 = 14.0;
/// Somebody who passed out comes round only once they are this well again.
const FALLS_BELOW: f32 = 0.1;
const WAKES_ABOVE: f32 = 0.35;
/// Seconds for a fully fed organ to recover from the brink of death.
const HEALING: f64 = 300.0;

/// What the body is breathing.
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Airway(pub Mixture);

/// What is in the veins. It is a closed container: gas gets in or out only
/// through an organ.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Blood(pub Mixture);

/// How well blood is moving. 1.0 is one healthy heart.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Circulation(pub f32);

/// How the body is doing, as the person in it would notice.
#[derive(Component, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Condition {
    /// From 0, knocked out, to 1, clear-headed.
    pub awareness: f32,
    pub awake: bool,
    /// Whether there is a living mind in it.
    pub alive: bool,
    /// Oxygen in the blood, as a share of the most that fresh air can put there.
    pub blood_oxygen: f32,
}

/// Everything that makes an entity a body. Its organs are separate entities.
#[derive(Bundle)]
pub struct BodyPools {
    pub airway: Airway,
    pub blood: Blood,
    pub circulation: Circulation,
    pub condition: Condition,
    /// The limbs and torso, which need oxygen too.
    pub flesh: Tissue,
}

impl BodyPools {
    pub fn new(airway: Airway, blood: Blood, condition: Condition) -> Self {
        Self {
            airway,
            blood,
            circulation: Circulation::default(),
            condition,
            flesh: Tissue {
                uses: Substance::oxygen(),
                makes: Substance::carbon_dioxide(),
                rate: 0.012,
                endures: f64::INFINITY,
            },
        }
    }

    /// A healthy human, breathing fresh air.
    pub fn human() -> Self {
        let blood = [
            (Substance::oxygen(), 19.8 * BLOOD_CAPACITY),
            (Substance::carbon_dioxide(), 1.5 * BLOOD_CAPACITY),
        ];
        Self::new(
            Airway(Mixture::fresh_air(AIRWAY_VOLUME)),
            Blood(Mixture::new(blood, 310.0)),
            Condition {
                awareness: 1.0,
                awake: true,
                alive: true,
                blood_oxygen: 0.93,
            },
        )
    }
}

/// The organs of a healthy human.
pub fn human_organs() -> impl Iterator<Item = (OrganKind, Organ)> {
    ["human lungs", "human heart", "human brain"]
        .into_iter()
        .map(|name| {
            let kind = OrganKind::named(name).expect("organs.ron has the human organs");
            (kind, Organ { condition: 1.0 })
        })
}

impl Blood {
    /// Pressure of a gas in the blood, in kPa.
    pub fn pressure(&self, substance: Substance) -> f64 {
        self.0.moles(substance) / BLOOD_CAPACITY
    }
}

impl Airway {
    /// Breathes for `seconds`. `around` is the air they are in and its volume in
    /// m³, or nothing in open space.
    pub fn breathe(&mut self, around: Option<(&mut Mixture, f64)>, seconds: f64) {
        let swept = BREATHING * seconds;
        match around {
            Some((air, volume)) => self.0.mix(AIRWAY_VOLUME, air, volume, swept),
            None => {
                self.0.vent(AIRWAY_VOLUME, swept);
            }
        }
    }
}

/// Runs every organ for one [`BODY_STEP`], as a chain of systems. Breathing comes
/// first and is up to the caller, who knows what air the body is in.
///
/// The order is fixed: circulate, exchange, use up, then feel it.
pub fn run_bodies() -> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::ScheduleSystem> {
    (circulate, exchange_gas, feed_flesh, feed_organs, feel).chain()
}

fn circulate(
    pumps: Query<(&Organ, &Pump, &ImplantedIn)>,
    mut bodies: Query<(Entity, &mut Circulation)>,
) {
    for (body, mut circulation) in &mut bodies {
        circulation.0 = pumps
            .iter()
            .filter(|(.., host)| host.0 == body)
            .map(|(organ, pump, _)| pump.strength * organ.condition)
            .sum();
    }
}

fn exchange_gas(
    lungs: Query<(&Organ, &GasExchange)>,
    mut bodies: Query<(&Organs, &mut Airway, &mut Blood, &Circulation)>,
) {
    // A host with no airway or no blood is not in this query: its lungs do nothing.
    for (organs, mut airway, mut blood, circulation) in &mut bodies {
        for (organ, lung) in organs.iter().filter_map(|organ| lungs.get(organ).ok()) {
            let rate = lung.rate * f64::from(organ.condition * circulation.0) * BODY_STEP;
            for gas in [lung.absorbs, lung.expels] {
                let outside = airway.0.partial_pressure(gas, AIRWAY_VOLUME);
                let inwards = (outside - blood.pressure(gas)) * rate;
                if inwards > 0.0 {
                    // Never past the point where the two are equal.
                    let room = outside * BLOOD_CAPACITY - blood.0.moles(gas);
                    blood.0.add(airway.0.take(gas, inwards.min(room)));
                } else {
                    let spare = blood.0.moles(gas) - outside * BLOOD_CAPACITY;
                    airway.0.add(blood.0.take(gas, (-inwards).min(spare)));
                }
            }
        }
    }
}

/// Takes what some tissue needs from the blood. Returns how much of its need
/// was not met, from 0 to 1.
fn feed(tissue: &Tissue, blood: &mut Blood, circulation: Circulation) -> f64 {
    let reaching = blood.pressure(tissue.uses) * f64::from(circulation.0.clamp(0.0, 1.0));
    let fed = (reaching / STARVING).clamp(0.0, 1.0);
    let needed = tissue.rate * BODY_STEP;
    let used = blood.0.convert(tissue.uses, tissue.makes, needed * fed);
    1.0 - used / needed
}

fn feed_flesh(mut bodies: Query<(&Tissue, &mut Blood, &Circulation)>) {
    for (flesh, mut blood, circulation) in &mut bodies {
        feed(flesh, &mut blood, *circulation);
    }
}

/// Goes through each body's organs in the order they were put in. When there isn't
/// enough for all of them the order matters, and it has to survive saving.
fn feed_organs(
    mut tissues: Query<(&mut Organ, &Tissue)>,
    mut hosts: Query<(&Organs, Option<(&mut Blood, &Circulation)>)>,
) {
    for (organs, mut supply) in &mut hosts {
        for entity in organs.iter() {
            let Ok((mut organ, tissue)) = tissues.get_mut(entity) else {
                continue;
            };
            // The dead need nothing, and don't come back by being fed.
            if organ.condition <= 0.0 {
                continue;
            }
            let hunger = match &mut supply {
                Some((blood, circulation)) => feed(tissue, blood, **circulation),
                None => 1.0,
            };
            // Nearly fed counts as fed, because the last digits of a sum are noise.
            let change = if hunger < 1e-6 {
                BODY_STEP / HEALING
            } else {
                -hunger * BODY_STEP / tissue.endures
            };
            organ.condition = (organ.condition + change as f32).clamp(0.0, 1.0);
        }
    }
}

fn feel(
    minds: Query<(&Organ, &ImplantedIn), With<Mind>>,
    mut bodies: Query<(Entity, &Blood, &Circulation, &mut Condition)>,
) {
    for (body, blood, circulation, mut condition) in &mut bodies {
        let mind = minds
            .iter()
            .filter(|(_, host)| host.0 == body)
            .map(|(organ, _)| organ.condition)
            .fold(0.0, f32::max);
        let oxygen = blood.pressure(Substance::oxygen());
        let [(_, fresh), _] = fresh_air_pressures();

        let reaching = oxygen * f64::from(circulation.0.clamp(0.0, 1.0));
        let supplied = ((reaching - FAINT) / (CLEAR - FAINT)).clamp(0.0, 1.0);
        let clear_of_drugs: f64 = Substance::all()
            .filter_map(|substance| {
                let limit = substance.drowsy_above()?;
                // Twice the limit is enough to knock anybody out.
                Some((2.0 - blood.pressure(substance) / limit).clamp(0.0, 1.0))
            })
            .product();

        let awareness = (supplied * clear_of_drugs) as f32 * mind;
        let alive = mind > 0.0;
        let threshold = if condition.awake {
            FALLS_BELOW
        } else {
            WAKES_ABOVE
        };
        condition.set_if_neq(Condition {
            awareness,
            awake: alive && awareness > threshold,
            alive,
            blood_oxygen: (oxygen / fresh).min(1.0) as f32,
        });
    }
}

#[cfg(test)]
mod tests;
