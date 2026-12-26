//! What the server and clients say to each other.

use bevy::ecs::entity::MapEntities;
use bevy::math::DVec3;
use bevy::prelude::*;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};
use spessman_crew::{CrewBody, CrewInput};
use spessman_ship::flight::FlightInput;
use spessman_ship::layout::ShipLayout;

/// Everything a player can ask for in one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Reflect)]
pub struct PlayerInput {
    pub crew: CrewInput,
    /// Only listened to while they are in the pilot's seat.
    pub flight: FlightInput,
    /// Press to keep the ship doing what it is doing, and again to let go.
    pub hold_course: bool,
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

/// Registers the messages. Add it after lightyear's own plugins.
pub(crate) struct ProtocolPlugin;

impl Plugin for ProtocolPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ShipLayout::starter());
        app.add_plugins(input::native::InputPlugin::<PlayerInput>::default());

        app.component::<PlayerNumber>().replicate();
        app.component::<Aboard>().replicate();
        app.component::<Helm>().replicate();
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
