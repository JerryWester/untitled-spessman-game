//! What things are made of.
//!
//! There is one list of substances and one kind of [`Mixture`]. A room, a tank,
//! a pair of lungs and a bloodstream all hold mixtures, so anything that can be
//! in one of them can get into the others.

mod mixture;

use std::sync::LazyLock;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub use mixture::{Mixture, fresh_air_pressures, moles_of_gas};

/// Room temperature, in kelvin.
pub const ROOM_TEMPERATURE: f64 = 293.15;

/// What the content file says about a substance.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    heat_capacity: f64,
    #[serde(default)]
    drowsy_above: Option<f64>,
}

static ENTRIES: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    ron::from_str(include_str!("substances.ron")).expect("substances.ron is valid")
});

/// One entry in the list of substances. Saved by name, so the list can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Substance(u8);

impl Substance {
    pub fn named(name: &str) -> Option<Self> {
        let index = ENTRIES.iter().position(|entry| entry.name == name)?;
        Some(Self(index as u8))
    }

    pub fn all() -> impl Iterator<Item = Self> {
        (0..ENTRIES.len() as u8).map(Self)
    }

    pub fn oxygen() -> Self {
        Self::named("oxygen").expect("the game needs oxygen")
    }

    pub fn nitrogen() -> Self {
        Self::named("nitrogen").expect("the game needs nitrogen")
    }

    pub fn carbon_dioxide() -> Self {
        Self::named("carbon dioxide").expect("the game needs carbon dioxide")
    }

    pub fn name(self) -> &'static str {
        &self.entry().name
    }

    /// Joules to warm one mole by one degree.
    pub fn heat_capacity(self) -> f64 {
        self.entry().heat_capacity
    }

    /// Pressure in the blood, in kPa, above which it dulls the mind.
    pub fn drowsy_above(self) -> Option<f64> {
        self.entry().drowsy_above
    }

    fn entry(self) -> &'static Entry {
        &ENTRIES[usize::from(self.0)]
    }
}

impl Serialize for Substance {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for Substance {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::named(&name)
            .ok_or_else(|| serde::de::Error::custom(format!("no substance is called {name:?}")))
    }
}
