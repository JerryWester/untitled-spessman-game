//! Some amount of each substance, all at one temperature.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{ROOM_TEMPERATURE, Substance};

/// The gas constant, in kPa·m³ for each mole and kelvin.
const GAS_CONSTANT: f64 = 8.314_462_618e-3;

/// Moles of each substance, and the heat they hold between them.
///
/// Nothing here creates or destroys matter: what leaves one mixture is returned,
/// with its heat, so that it can go into another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "Saved", into = "Saved")]
pub struct Mixture {
    /// Indexed by substance.
    moles: Vec<f64>,
    /// Joules above absolute zero.
    heat: f64,
}

impl Default for Mixture {
    fn default() -> Self {
        Self {
            moles: vec![0.0; Substance::all().count()],
            heat: 0.0,
        }
    }
}

impl Mixture {
    pub fn new(contents: impl IntoIterator<Item = (Substance, f64)>, temperature: f64) -> Self {
        let mut mixture = Self::default();
        for (substance, moles) in contents {
            mixture.moles[index(substance)] += moles;
        }
        mixture.heat = mixture.heat_capacity() * temperature;
        mixture
    }

    /// Gas that fills `volume` m³ with the given pressures, in kPa.
    pub fn gas(
        pressures: impl IntoIterator<Item = (Substance, f64)>,
        temperature: f64,
        volume: f64,
    ) -> Self {
        let contents = pressures
            .into_iter()
            .map(|(s, kpa)| (s, moles_of_gas(kpa, temperature, volume)));
        Self::new(contents, temperature)
    }

    /// What people expect to breathe, enough for `volume` m³.
    pub fn fresh_air(volume: f64) -> Self {
        Self::gas(fresh_air_pressures(), ROOM_TEMPERATURE, volume)
    }

    pub fn moles(&self, substance: Substance) -> f64 {
        self.moles[index(substance)]
    }

    pub fn total_moles(&self) -> f64 {
        self.moles.iter().sum()
    }

    /// Joules to warm all of it by one degree.
    fn heat_capacity(&self) -> f64 {
        Substance::all()
            .map(|s| self.moles(s) * s.heat_capacity())
            .sum()
    }

    /// In kelvin. Something empty counts as room temperature.
    pub fn temperature(&self) -> f64 {
        let capacity = self.heat_capacity();
        if capacity > 0.0 {
            self.heat / capacity
        } else {
            ROOM_TEMPERATURE
        }
    }

    /// Pressure in kPa when it fills `volume` m³ as a gas.
    pub fn pressure(&self, volume: f64) -> f64 {
        self.total_moles() * GAS_CONSTANT * self.temperature() / volume
    }

    /// The part of the pressure, in kPa, that comes from one substance.
    pub fn partial_pressure(&self, substance: Substance, volume: f64) -> f64 {
        self.moles(substance) * GAS_CONSTANT * self.temperature() / volume
    }

    pub fn add(&mut self, other: Mixture) {
        for (mine, theirs) in self.moles.iter_mut().zip(other.moles) {
            *mine += theirs;
        }
        self.heat += other.heat;
    }

    /// Takes out up to `moles` of one substance, with its share of the heat.
    pub fn take(&mut self, substance: Substance, moles: f64) -> Mixture {
        let taken = moles.clamp(0.0, self.moles(substance));
        let part = Mixture::new([(substance, taken)], self.temperature());
        self.moles[index(substance)] -= taken;
        self.heat = (self.heat - part.heat).max(0.0);
        part
    }

    /// Takes out an even share of everything.
    pub fn take_share(&mut self, share: f64) -> Mixture {
        let share = share.clamp(0.0, 1.0);
        let mut part = self.clone();
        for (left, taken) in self.moles.iter_mut().zip(&mut part.moles) {
            *taken *= share;
            *left -= *taken;
        }
        part.heat *= share;
        self.heat -= part.heat;
        part
    }

    /// Turns up to `moles` of one substance into as much of another, at the same
    /// temperature. Returns how much was turned.
    pub fn convert(&mut self, from: Substance, to: Substance, moles: f64) -> f64 {
        let temperature = self.temperature();
        let turned = self.take(from, moles).moles(from);
        self.add(Mixture::new([(to, turned)], temperature));
        turned
    }

    /// Lets two bodies of gas mix through the gap between them.
    ///
    /// `swept` is the volume of gas, in m³, that crosses the gap each way. Each
    /// side sends some of what it has, so gas moves from high pressure to low,
    /// into a vacuum, and from a stale room to a fresh one, all by the same rule.
    /// However large `swept` is, the two sides never go past being equal.
    pub fn mix(&mut self, my_volume: f64, other: &mut Mixture, volume: f64, swept: f64) {
        let settled = 1.0 - (-swept * (1.0 / my_volume + 1.0 / volume)).exp();
        let whole = my_volume + volume;
        let flow = |mine: f64, theirs: f64| (mine * volume - theirs * my_volume) / whole * settled;
        for (mine, theirs) in self.moles.iter_mut().zip(&mut other.moles) {
            let moved = flow(*mine, *theirs);
            *mine -= moved;
            *theirs += moved;
        }
        let moved = flow(self.heat, other.heat);
        self.heat -= moved;
        other.heat += moved;
    }

    /// Lets gas out into empty space through a gap. Returns what was lost.
    pub fn vent(&mut self, my_volume: f64, swept: f64) -> Mixture {
        self.take_share(1.0 - (-swept / my_volume).exp())
    }
}

/// Oxygen and nitrogen as they are at sea level, in kPa.
pub fn fresh_air_pressures() -> [(Substance, f64); 2] {
    [(Substance::oxygen(), 21.3), (Substance::nitrogen(), 80.0)]
}

/// Moles of gas that give a pressure of `kpa` in `volume` m³.
pub fn moles_of_gas(kpa: f64, temperature: f64, volume: f64) -> f64 {
    kpa * volume / (GAS_CONSTANT * temperature)
}

fn index(substance: Substance) -> usize {
    usize::from(substance.0)
}

/// How a mixture is written to a save file: by name, so that adding substances
/// to the game doesn't spoil old saves.
#[derive(Serialize, Deserialize)]
struct Saved {
    heat: f64,
    moles: BTreeMap<Substance, f64>,
}

impl From<Mixture> for Saved {
    fn from(mixture: Mixture) -> Self {
        Self {
            heat: mixture.heat,
            moles: Substance::all()
                .map(|s| (s, mixture.moles(s)))
                .filter(|(_, moles)| *moles > 0.0)
                .collect(),
        }
    }
}

impl From<Saved> for Mixture {
    fn from(saved: Saved) -> Self {
        let mut mixture = Self::default();
        for (substance, moles) in saved.moles {
            mixture.moles[index(substance)] = moles;
        }
        mixture.heat = saved.heat;
        mixture
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9 * a.abs().max(b.abs()).max(1.0)
    }

    #[test]
    fn fresh_air_is_at_one_atmosphere() {
        let air = Mixture::fresh_air(8.0);
        assert!(close(air.pressure(8.0), 101.3));
        assert!(close(air.temperature(), ROOM_TEMPERATURE));
    }

    #[test]
    fn mixing_loses_nothing_and_ends_even() {
        let oxygen = Substance::oxygen();
        let mut hot = Mixture::new([(oxygen, 100.0)], 500.0);
        let mut cold = Mixture::new([(Substance::nitrogen(), 30.0)], 250.0);
        let heat = hot.heat + cold.heat;
        for _ in 0..200 {
            hot.mix(2.0, &mut cold, 6.0, 0.3);
            assert!(close(hot.total_moles() + cold.total_moles(), 130.0));
            assert!(close(hot.heat + cold.heat, heat));
        }
        assert!(close(hot.moles(oxygen), 25.0));
        assert!(close(hot.pressure(2.0), cold.pressure(6.0)));
        assert!(close(hot.temperature(), cold.temperature()));

        let before = hot.clone();
        hot.mix(2.0, &mut cold, 6.0, 1e9);
        assert!(close(hot.total_moles(), before.total_moles()));
    }

    #[test]
    fn taking_leaves_the_temperature_alone() {
        let mut air = Mixture::fresh_air(1.0);
        let all = air.moles(Substance::oxygen());
        let taken = air.take(Substance::oxygen(), 1e9);
        assert!(close(taken.total_moles(), all));
        assert_eq!(air.moles(Substance::oxygen()), 0.0);
        assert!(close(air.temperature(), ROOM_TEMPERATURE));
        assert!(close(taken.temperature(), ROOM_TEMPERATURE));
    }

    #[test]
    fn saving_keeps_every_digit() {
        let mut air = Mixture::fresh_air(0.7);
        air.take_share(0.123_456_789);
        let text = ron::to_string(&air).unwrap();
        assert!(text.contains("oxygen"), "{text}");
        assert_eq!(ron::from_str::<Mixture>(&text).unwrap(), air);
    }
}
