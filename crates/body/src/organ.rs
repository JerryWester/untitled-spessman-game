//! Organs: what they are, and the functions they can have.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use bevy::prelude::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use spessman_matter::Substance;

/// On the organ: which body it is in. Removing this component is removing the organ.
#[derive(Component, Clone, Copy, Debug)]
#[relationship(relationship_target = Organs)]
pub struct ImplantedIn(pub Entity);

/// On the body: kept up to date by Bevy. Any number, of any kind.
#[derive(Component, Debug, Default)]
#[relationship_target(relationship = ImplantedIn)]
pub struct Organs(Vec<Entity>);

/// Every organ has this. 1.0 is healthy and 0.0 is dead.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Organ {
    pub condition: f32,
}

/// Moves gas between the airway and the blood, towards equal pressure. In thin
/// air that takes oxygen out of the blood.
#[derive(Component, Clone, Copy, Debug, Deserialize)]
pub struct GasExchange {
    pub absorbs: Substance,
    pub expels: Substance,
    /// Moles per second for each kPa of difference.
    pub rate: f64,
}

/// Pushes blood round the body.
#[derive(Component, Clone, Copy, Debug, Deserialize)]
pub struct Pump {
    pub strength: f32,
}

/// Somebody lives in here.
#[derive(Component, Clone, Copy, Debug, Deserialize)]
pub struct Mind();

/// Living flesh, which takes what it needs from the blood.
#[derive(Component, Clone, Copy, Debug, Deserialize)]
pub struct Tissue {
    pub uses: Substance,
    pub makes: Substance,
    /// Moles per second.
    pub rate: f64,
    /// Seconds it lasts with nothing at all.
    pub endures: f64,
}

/// What the content file says about a kind of organ.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
#[derive(Default)]
struct Entry {
    gas_exchange: Option<GasExchange>,
    pump: Option<Pump>,
    mind: Option<Mind>,
    tissue: Option<Tissue>,
}

static ENTRIES: LazyLock<BTreeMap<String, Entry>> =
    LazyLock::new(|| ron::from_str(include_str!("organs.ron")).expect("organs.ron is valid"));

/// Which entry of the content file an organ was made from. Saved by name.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrganKind(&'static str);

impl OrganKind {
    pub fn named(name: &str) -> Option<Self> {
        ENTRIES
            .get_key_value(name)
            .map(|(name, _)| Self(name.as_str()))
    }

    pub fn all() -> impl Iterator<Item = Self> {
        ENTRIES.keys().map(|name| Self(name.as_str()))
    }

    /// Makes an organ of this kind. It isn't in a body until it is given an [`ImplantedIn`].
    pub fn spawn(self, organ: Organ, commands: &mut Commands) -> Entity {
        let entry = &ENTRIES[self.0];
        let mut entity = commands.spawn((Name::from(self.0), self, organ));
        if let Some(part) = entry.gas_exchange {
            entity.insert(part);
        }
        if let Some(part) = entry.pump {
            entity.insert(part);
        }
        if let Some(part) = entry.mind {
            entity.insert(part);
        }
        if let Some(part) = entry.tissue {
            entity.insert(part);
        }
        entity.id()
    }
}

impl Serialize for OrganKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for OrganKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::named(&name)
            .ok_or_else(|| serde::de::Error::custom(format!("no organ is called {name:?}")))
    }
}
