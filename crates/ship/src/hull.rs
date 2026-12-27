//! What has happened to a ship since it was built: holes, and closed doors.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::grid::{Block, CELL, Grid, cells_between, centre_of};
use crate::layout::ShipLayout;

/// The slowest impact that breaks anything, in m/s.
const TOUGHNESS: f32 = 6.0;
/// Radius of the hole from the gentlest impact that makes one, in metres.
const SMALLEST_HOLE: f32 = 0.4;
const LARGEST_HOLE: f32 = 1.8;
/// How much wider the hole gets for each m/s above that.
const HOLE_PER_SPEED: f32 = 0.025;

/// The blocks that are gone from a ship, in a fixed order.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
pub struct Damage {
    broken: Vec<IVec3>,
}

impl Damage {
    pub fn cells(&self) -> &[IVec3] {
        &self.broken
    }

    pub fn contains(&self, cell: IVec3) -> bool {
        self.broken
            .binary_search_by_key(&cell.to_array(), IVec3::to_array)
            .is_ok()
    }

    /// Breaks every block whose middle is within `radius` of a point.
    /// Returns how many that was.
    pub fn break_around(&mut self, point: Vec3, radius: f32, layout: &ShipLayout) -> usize {
        let before = self.broken.len();
        let reach = Vec3::splat(radius);
        let near = cells_between(Grid::cell_at(point - reach), Grid::cell_at(point + reach));
        for cell in near {
            if centre_of(cell).distance(point) <= radius
                && layout.grid.is_solid(cell)
                && !self.contains(cell)
            {
                self.broken.push(cell);
            }
        }
        // Even a small hit takes out the block it lands on.
        let struck = Grid::cell_at(point);
        if self.broken.len() == before && layout.grid.is_solid(struck) && !self.contains(struck) {
            self.broken.push(struck);
        }
        let count = self.broken.len() - before;
        self.broken.sort_by_key(IVec3::to_array);
        count
    }

    /// Puts one block back. Returns whether it was missing.
    pub fn patch(&mut self, cell: IVec3) -> bool {
        let before = self.broken.len();
        self.broken.retain(|&broken| broken != cell);
        self.broken.len() < before
    }

    /// The ship's blocks without the broken ones. Doors aren't in it.
    pub fn apply_to(&self, layout: &ShipLayout) -> Grid {
        let mut grid = layout.grid.clone();
        for &cell in &self.broken {
            grid.set(cell, Block::Empty);
        }
        grid
    }
}

/// Everything solid in the ship right now, closed doors included. This is what
/// crew bump into.
#[derive(Resource, Clone, Default, Deref)]
pub struct Hull(pub Grid);

impl Hull {
    /// `shut` says which of the layout's doors are in the way.
    pub fn new(layout: &ShipLayout, damage: &Damage, shut: impl Fn(usize) -> bool) -> Self {
        let mut grid = damage.apply_to(layout);
        for (i, door) in layout.doors.iter().enumerate() {
            if shut(i) {
                for cell in door.cells() {
                    grid.set(cell, Block::Door);
                }
            }
        }
        Self(grid)
    }
}

/// Radius of the hole that an impact at `speed` m/s makes, if it makes one.
pub fn hole_from_impact(speed: f32) -> Option<f32> {
    (speed > TOUGHNESS)
        .then(|| (SMALLEST_HOLE + (speed - TOUGHNESS) * HOLE_PER_SPEED).min(LARGEST_HOLE))
}

/// The hull block nearest to somebody inside that has nothing but space behind it,
/// and that they have a clear view of.
pub fn nearest_outer_wall(from: Vec3, layout: &ShipLayout, hull: &Grid) -> Option<IVec3> {
    let is_outside = |cell: IVec3| {
        !layout.grid.is_solid(cell)
            && layout
                .indoors
                .binary_search_by_key(&cell.to_array(), IVec3::to_array)
                .is_err()
    };
    hull.blocks()
        .map(|(cell, _)| cell)
        .filter(|&cell| crate::grid::neighbours(cell).any(is_outside))
        .filter(|&cell| hull.is_clear_between(from, centre_of(cell)))
        .min_by(|a, b| {
            let distance = |cell: &IVec3| centre_of(*cell).distance_squared(from);
            distance(a)
                .total_cmp(&distance(b))
                .then_with(|| a.to_array().cmp(&b.to_array()))
        })
}

/// Corners of one cell, in metres.
pub fn cell_corners(cell: IVec3) -> (Vec3, Vec3) {
    let min = cell.as_vec3() * CELL;
    (min, min + CELL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes_can_be_made_and_patched() {
        let ship = ShipLayout::starter();
        let mut damage = Damage::default();
        let wall = nearest_outer_wall(ship.crew_starts[0], &ship, &ship.grid).unwrap();
        assert!(damage.break_around(centre_of(wall), 0.6, &ship) > 1);
        assert!(!damage.apply_to(&ship).is_solid(wall));
        assert_eq!(damage.break_around(centre_of(wall), 0.6, &ship), 0);

        for cell in damage.cells().to_vec() {
            assert!(damage.patch(cell));
            assert!(!damage.patch(cell));
        }
        assert_eq!(damage, Damage::default());
    }

    #[test]
    fn harder_hits_make_bigger_holes() {
        assert_eq!(hole_from_impact(TOUGHNESS), None);
        assert!(hole_from_impact(20.0) < hole_from_impact(40.0));
        assert_eq!(hole_from_impact(1e6), Some(LARGEST_HOLE));
    }

    #[test]
    fn only_shut_doors_are_solid() {
        let ship = ShipLayout::starter();
        let hull = Hull::new(&ship, &Damage::default(), |door| door == 1);
        assert!(ship.doors[1].cells().all(|cell| hull.is_solid(cell)));
        assert!(!ship.doors[0].cells().any(|cell| hull.is_solid(cell)));
    }
}
