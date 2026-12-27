//! Vents keep a room's air fresh, out of the ship's air tank.
//!
//! There are no pipes yet, so every vent reaches the tank directly.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use spessman_matter::{Mixture, ROOM_TEMPERATURE, Substance, fresh_air_pressures, moles_of_gas};

use crate::air::Zone;

/// The most a vent moves, in moles per second, while it keeps the air fresh. Too
/// little to keep up with even a small breach.
const FLOW: f64 = 2.0;
/// The same while it refills a room.
const REFILL_FLOW: f64 = 40.0;
/// A working vent that finds less pressure than this, in kPa, takes it for a
/// breach and shuts, to save what is in the tank.
const BREACH: f64 = 50.0;
/// A room being refilled is full at this pressure, in kPa.
const REFILLED: f64 = 95.0;
/// Enough to refill the starter ship about four times.
const TANK_MOLES: f64 = 40_000.0;

/// What a vent is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
pub enum VentMode {
    /// Keeps the air fresh, and shuts by itself if the room loses its air.
    #[default]
    Auto,
    /// Keeps blowing however low the pressure is, until the room is full.
    Refilling,
    Shut,
}

impl VentMode {
    /// What a vent changes to when somebody uses it.
    pub fn switched(self) -> Self {
        match self {
            Self::Auto | Self::Refilling => Self::Shut,
            Self::Shut => Self::Refilling,
        }
    }
}

/// The ship's store of air. What the vents take out of rooms comes back here.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AirTank(pub Mixture);

impl Default for AirTank {
    fn default() -> Self {
        let air = fresh_air_pressures();
        let whole: f64 = air.iter().map(|(_, kpa)| kpa).sum();
        Self(Mixture::new(
            air.map(|(substance, kpa)| (substance, TANK_MOLES * kpa / whole)),
            ROOM_TEMPERATURE,
        ))
    }
}

impl AirTank {
    /// How much of the oxygen it started with is left, from 0 to 1.
    pub fn oxygen_left(&self) -> f64 {
        let oxygen = Substance::oxygen();
        (self.0.moles(oxygen) / Self::default().0.moles(oxygen)).min(1.0)
    }
}

/// Runs one vent for `dt` seconds. It adds what the room is short of and takes
/// away what doesn't belong there. Returns what it does next.
pub fn run_vent(mode: VentMode, room: &mut Zone, tank: &mut Mixture, dt: f64) -> VentMode {
    let pressure = room.pressure();
    let mode = match mode {
        VentMode::Auto if pressure < BREACH => VentMode::Shut,
        VentMode::Refilling if pressure > REFILLED => VentMode::Auto,
        same => same,
    };
    let flow = match mode {
        VentMode::Auto => FLOW,
        VentMode::Refilling => REFILL_FLOW,
        VentMode::Shut => return mode,
    };

    let volume = room.volume();
    let wanted: Vec<(Substance, f64)> = Substance::all()
        .map(|substance| {
            let kpa = fresh_air_pressures()
                .into_iter()
                .find(|(s, _)| *s == substance)
                .map_or(0.0, |(_, kpa)| kpa);
            let target = moles_of_gas(kpa, ROOM_TEMPERATURE, volume);
            (substance, target - room.air.moles(substance))
        })
        .collect();
    let work: f64 = wanted.iter().map(|(_, moles)| moles.abs()).sum();
    let share = (flow * dt / work.max(f64::MIN_POSITIVE)).min(1.0);
    for (substance, moles) in wanted {
        if moles > 0.0 {
            room.air.add(tank.take(substance, moles * share));
        } else {
            tank.add(room.air.take(substance, -moles * share));
        }
    }
    mode
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::air::Atmosphere;
    use crate::grid::Grid;
    use crate::hull::Damage;
    use crate::layout::ShipLayout;

    fn sealed_ship(full: bool) -> (Atmosphere, AirTank, IVec3) {
        let ship = ShipLayout::starter();
        let damage = Damage::default();
        let air = if full {
            Atmosphere::fresh(&ship, &damage)
        } else {
            Atmosphere::empty(&ship, &damage)
        };
        (air, AirTank::default(), Grid::cell_at(ship.vents[0]))
    }

    #[test]
    fn a_vent_swaps_stale_air_for_fresh() {
        let (mut air, mut tank, vent) = sealed_ship(true);
        let (oxygen, waste) = (Substance::oxygen(), Substance::carbon_dioxide());
        let room = air.at_mut(vent).unwrap();
        let breathed = room.air.convert(oxygen, waste, 10.0);
        let before = room.air.total_moles() + tank.0.total_moles();
        for _ in 0..50 {
            assert_eq!(
                run_vent(VentMode::Auto, room, &mut tank.0, 0.2),
                VentMode::Auto
            );
        }
        assert!(room.air.moles(waste) < 1e-6);
        assert!((room.air.partial_pressure(oxygen, room.volume()) - 21.3).abs() < 1e-6);
        assert!((room.air.total_moles() + tank.0.total_moles() - before).abs() < 1e-6);
        assert!((tank.0.moles(waste) - breathed).abs() < 1e-6);
    }

    #[test]
    fn a_vent_shuts_in_a_breach_and_can_be_told_to_refill() {
        let (mut air, mut tank, vent) = sealed_ship(false);
        let room = air.at_mut(vent).unwrap();
        let mut mode = run_vent(VentMode::Auto, room, &mut tank.0, 0.2);
        assert_eq!(mode, VentMode::Shut);
        assert_eq!(room.air.total_moles(), 0.0);

        mode = mode.switched();
        for _ in 0..100 {
            mode = run_vent(mode, room, &mut tank.0, 0.2);
        }
        assert_eq!(mode, VentMode::Auto);
        assert!((room.pressure() - 101.3).abs() < 0.1);
    }

    #[test]
    fn an_empty_tank_gives_nothing() {
        let (mut air, _, vent) = sealed_ship(false);
        let room = air.at_mut(vent).unwrap();
        let mut tank = Mixture::default();
        assert_eq!(
            run_vent(VentMode::Refilling, room, &mut tank, 0.2),
            VentMode::Refilling
        );
        assert_eq!(room.air.total_moles(), 0.0);
    }
}
