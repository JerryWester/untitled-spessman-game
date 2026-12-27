//! What the server and clients say to each other.

use bevy::ecs::entity::MapEntities;
use bevy::math::DVec3;
use bevy::prelude::*;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};
use spessman_body::Condition;
use spessman_crew::{CrewBody, CrewInput};
use spessman_ship::flight::FlightInput;
use spessman_ship::hull::{Damage, Hull};
use spessman_ship::layout::ShipLayout;
use spessman_ship::vents::VentMode;

/// Everything a player can ask for in one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Reflect)]
pub struct PlayerInput {
    pub crew: CrewInput,
    /// Only listened to while they are in the pilot's seat.
    pub flight: FlightInput,
    /// Press to keep the ship doing what it is doing, and again to let go.
    pub hold_course: bool,
    /// Give up on a body that has passed out, and wake up in a new one.
    pub succumb: bool,
    /// Press to knock a hole in the hull nearby. There to try out breaches with.
    pub test_breach: bool,
}

impl MapEntities for PlayerInput {
    fn map_entities<M: EntityMapper>(&mut self, _: &mut M) {}
}

/// Where a ship is in the world, and how fast it is going.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Reflect)]
pub struct ShipPose {
    pub position: DVec3,
    pub rotation: Quat,
    /// In world space.
    pub velocity: Vec3,
}

impl ShipPose {
    /// The pose between two updates. Uses the velocities, so that a ship under
    /// thrust follows a smooth curve and not a chain of straight lines.
    fn between(from: Self, to: Self, context: InterpolationSampleContext) -> Self {
        let t = context.t;
        let dt = context.sample_delta_secs.unwrap_or(0.0);
        let (t2, t3) = (t * t, t * t * t);
        let along = (to.position - from.position) * f64::from(3.0 * t2 - 2.0 * t3);
        let lean = from.velocity * dt * (t3 - 2.0 * t2 + t) + to.velocity * dt * (t3 - t2);
        Self {
            position: from.position + along + lean.as_dvec3(),
            rotation: from.rotation.slerp(to.rotation, t),
            velocity: from.velocity.lerp(to.velocity, t),
        }
    }
}

/// Who is flying a ship.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Reflect)]
pub struct Helm {
    pub pilot: Option<PlayerNumber>,
    /// The controls are locked where the last pilot left them.
    pub holding_course: bool,
}

/// Identifies one player for as long as they stay connected.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Reflect)]
pub struct PlayerNumber(pub u8);

/// The ship a crew member is in. Their [`CrewState`] is in its space.
#[derive(Component, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Aboard(#[entities] pub Entity);

impl MapEntities for Aboard {
    fn map_entities<M: EntityMapper>(&mut self, mapper: &mut M) {
        self.0 = mapper.get_mapped(self.0);
    }
}

/// One crew member, in their ship's space.
#[derive(
    Component,
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Serialize,
    Deserialize,
    Reflect,
    Deref,
    DerefMut,
)]
pub struct CrewState(pub CrewBody);

impl CrewState {
    fn between(from: Self, to: Self, t: f32) -> Self {
        Self(from.0.blend(to.0, t))
    }

    /// Whether a prediction was wrong by enough to be worth redoing.
    fn differs(confirmed: &Self, predicted: &Self) -> bool {
        confirmed.position.distance(predicted.position) > 0.005
            || confirmed.velocity.distance(predicted.velocity) > 0.05
            || confirmed.seated != predicted.seated
            || confirmed.down != predicted.down
            || confirmed.on_deck != predicted.on_deck
    }
}

/// When a prediction was wrong, the picture eases over to the right position.
/// Only position needs it: players see their own look direction directly.
impl Diffable<Vec3> for CrewState {
    fn base_value() -> Self {
        Self::default()
    }

    fn diff(&self, new: &Self) -> Vec3 {
        new.position - self.position
    }

    fn apply_diff(&mut self, delta: &Vec3) {
        self.position += *delta;
    }
}

/// The air somebody is in, in kPa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Reflect)]
pub struct AirReading {
    pub pressure: f32,
    pub oxygen: f32,
    pub carbon_dioxide: f32,
}

/// How a crew member is doing. Everybody can see everybody's.
#[derive(Component, Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Reflect)]
pub struct Vitals {
    pub air: AirReading,
    /// See [`Condition`].
    pub blood_oxygen: f32,
    pub awareness: f32,
    pub awake: bool,
    pub alive: bool,
}

impl Vitals {
    /// Rounded, so that they are only sent when there is something to notice.
    pub(crate) fn new(condition: &Condition, air: AirReading) -> Self {
        let round = |value: f32, step: f32| (value / step).round() * step;
        Self {
            air: AirReading {
                pressure: round(air.pressure, 1.0),
                oxygen: round(air.oxygen, 0.1),
                carbon_dioxide: round(air.carbon_dioxide, 0.1),
            },
            blood_oxygen: round(condition.blood_oxygen, 0.01),
            awareness: round(condition.awareness, 0.05),
            awake: condition.awake,
            alive: condition.alive,
        }
    }

    /// How much of their strength they have, from 0 to 1.
    pub fn vigour(&self) -> f32 {
        0.4 + 0.6 * self.awareness
    }
}

/// A door in a ship. Where it is comes from the layout.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Reflect)]
pub struct Door {
    pub number: u8,
    pub open: bool,
    /// There is too little air to breathe on at least one side.
    pub warning: bool,
}

/// An air vent in a ship. Where it is comes from the layout.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Reflect)]
pub struct Vent {
    pub number: u8,
    pub mode: VentMode,
}

/// How a ship's life support is doing.
#[derive(Component, Clone, Debug, Default, PartialEq, Serialize, Deserialize, Reflect)]
pub struct ShipAir {
    /// Oxygen left in the tank, as a share of what it held when full.
    pub tank: f32,
    pub leaks: Vec<LeakSpot>,
}

/// A place where air is rushing out.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Reflect)]
pub struct LeakSpot {
    pub cell: IVec3,
    pub outwards: IVec3,
    /// Pressure behind it, as a share of normal.
    pub strength: f32,
}

/// Keeps [`Hull`] in step with the holes and the doors. The server and the client
/// both do this, so that they agree about what is in the way.
fn update_hull(
    layout: Res<ShipLayout>,
    damage: Query<&Damage>,
    doors: Query<&Door>,
    changed_damage: Query<(), Changed<Damage>>,
    changed_doors: Query<(), Changed<Door>>,
    mut hull: ResMut<Hull>,
) {
    if changed_damage.is_empty() && changed_doors.is_empty() {
        return;
    }
    let intact = Damage::default();
    let damage = damage.iter().next().unwrap_or(&intact);
    *hull = Hull::new(&layout, damage, |number| {
        doors
            .iter()
            .any(|door| usize::from(door.number) == number && !door.open)
    });
}

/// Registers the messages. Add it after lightyear's own plugins.
pub(crate) struct ProtocolPlugin;

impl Plugin for ProtocolPlugin {
    fn build(&self, app: &mut App) {
        let layout = ShipLayout::starter();
        app.insert_resource(Hull(layout.grid.clone()))
            .insert_resource(layout)
            .add_systems(FixedPreUpdate, update_hull);
        app.add_plugins(input::native::InputPlugin::<PlayerInput>::default());

        app.component::<PlayerNumber>().replicate();
        app.component::<Aboard>().replicate();
        app.component::<Helm>().replicate();
        app.component::<Damage>().replicate();
        app.component::<ShipAir>().replicate();
        app.component::<Door>().replicate();
        app.component::<Vent>().replicate();
        app.component::<Vitals>().replicate();
        app.component::<ShipPose>()
            .replicate()
            .add_interpolation_with_context(ShipPose::between);
        app.component::<CrewState>()
            .replicate()
            .predict()
            .with_rollback_condition(CrewState::differs)
            .add_interpolation_with(CrewState::between)
            .add_linear_correction::<Vec3>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Constant acceleration is a curve that the interpolation can follow exactly.
    #[test]
    fn a_ship_under_thrust_is_drawn_on_its_true_path() {
        let truth = |t: f32| ShipPose {
            position: DVec3::X * f64::from(3.0 * t + 6.0 * t * t),
            velocity: Vec3::X * (3.0 + 12.0 * t),
            ..default()
        };
        let (from, to) = (truth(1.0), truth(1.1));
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let context = InterpolationSampleContext::new(t, Some(0.1));
            let drawn = ShipPose::between(from, to, context);
            let error = drawn.position.distance(truth(1.0 + 0.1 * t).position);
            assert!(error < 1e-5, "{error} m off at {t}");
        }
    }
}
