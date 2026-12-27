//! What a crew member can use, and from how far away.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use spessman_ship::grid::{Grid, centre_of};
use spessman_ship::hull::{Damage, cell_corners};
use spessman_ship::layout::ShipLayout;

use crate::CrewBody;

/// How far you can reach from the middle of your body.
const REACH: f32 = 1.6;
/// How far a patch can be placed. Far enough for a hole in the ceiling.
const PATCH_REACH: f32 = 2.6;
/// Height of the middle of the body above the feet.
const CHEST: f32 = 1.0;

/// Something in the ship that a crew member can use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Reflect)]
pub enum Target {
    Seat,
    /// Numbered as in the ship's layout.
    Door(u8),
    Vent(u8),
    /// A cell where a block is missing.
    Hole(IVec3),
}

impl Target {
    /// Corners of the space it takes up, or nothing if the ship has no such thing.
    pub fn corners(self, layout: &ShipLayout) -> Option<(Vec3, Vec3)> {
        match self {
            Self::Seat => Some((
                layout.seat - Vec3::new(0.4, 0.0, 0.4),
                layout.seat + Vec3::new(0.4, 1.3, 0.5),
            )),
            Self::Door(i) => Some(layout.doors.get(usize::from(i))?.corners()),
            Self::Vent(i) => {
                let place = *layout.vents.get(usize::from(i))?;
                Some((
                    place - Vec3::new(0.25, 0.0, 0.25),
                    place + Vec3::new(0.25, 0.1, 0.25),
                ))
            }
            Self::Hole(cell) => Some(cell_corners(cell)),
        }
    }

    /// Whether somebody could use it from where they are.
    pub fn is_in_reach(self, body: &CrewBody, layout: &ShipLayout, hull: &Grid) -> bool {
        let Some((min, max)) = self.corners(layout) else {
            return false;
        };
        match self {
            Self::Hole(cell) => {
                self.distance(body, layout) < PATCH_REACH
                    && !body.is_in(cell)
                    && hull.is_clear_between(body.eye(), centre_of(cell))
            }
            _ => is_close(body, min, max),
        }
    }

    /// Metres from the middle of somebody's body.
    pub fn distance(self, body: &CrewBody, layout: &ShipLayout) -> f32 {
        self.corners(layout)
            .map_or(f32::MAX, |(min, max)| distance_to_box(body, min, max))
    }

    /// Everything somebody could use right now, nearest first.
    pub fn all_in_reach(
        body: &CrewBody,
        layout: &ShipLayout,
        damage: &Damage,
        hull: &Grid,
    ) -> Vec<Self> {
        let doors = (0..layout.doors.len() as u8).map(Self::Door);
        let vents = (0..layout.vents.len() as u8).map(Self::Vent);
        let holes = damage.cells().iter().copied().map(Self::Hole);
        let mut found: Vec<Self> = [Self::Seat]
            .into_iter()
            .chain(doors)
            .chain(vents)
            .chain(holes)
            .filter(|target| target.is_in_reach(body, layout, hull))
            .collect();
        found.sort_by(|a, b| {
            a.distance(body, layout)
                .total_cmp(&b.distance(body, layout))
        });
        found
    }
}

pub(crate) fn is_close(body: &CrewBody, min: Vec3, max: Vec3) -> bool {
    distance_to_box(body, min, max) < REACH
}

fn distance_to_box(body: &CrewBody, min: Vec3, max: Vec3) -> f32 {
    let chest = body.position + Vec3::Y * CHEST;
    chest.distance(chest.clamp(min, max))
}

#[cfg(test)]
mod tests {
    use super::*;
    use spessman_ship::hull::{Hull, nearest_outer_wall};

    #[test]
    fn a_hole_can_be_patched_from_inside_but_not_through_a_wall() {
        let ship = ShipLayout::starter();
        let body = CrewBody::at(ship.vents[2] + Vec3::new(0.3, 0.0, 0.3));
        let wall = nearest_outer_wall(body.eye(), &ship, &ship.grid).unwrap();
        let mut damage = Damage::default();
        damage.break_around(centre_of(wall), 0.4, &ship);
        let hull = Hull::new(&ship, &damage, |_| false);
        let found = Target::all_in_reach(&body, &ship, &damage, &hull);
        assert!(found.contains(&Target::Hole(wall)), "{found:?}");

        let elsewhere = CrewBody::at(ship.crew_starts[0]);
        assert!(!Target::Hole(wall).is_in_reach(&elsewhere, &ship, &hull));
    }

    #[test]
    fn things_that_do_not_exist_are_out_of_reach() {
        let ship = ShipLayout::starter();
        let body = CrewBody::at(ship.seat);
        assert!(!Target::Door(200).is_in_reach(&body, &ship, &ship.grid));
        assert!(!Target::Vent(200).is_in_reach(&body, &ship, &ship.grid));
    }
}
