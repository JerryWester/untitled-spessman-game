//! The starter ship, drawn as a floor plan.

use bevy::platform::collections::HashSet;
use bevy::prelude::*;

use crate::grid::{Block, CELL, Grid, cells_between, neighbours};

/// The ship seen from above, bow at the top. One character is one 0.5 m cell.
///
/// `#` hull, `W` inner wall, `G` window, `D` door, `.` deck, `c` low crate,
/// `C` tall crate, `P` console, `S` pilot's seat, `o` crew start, `E` engine,
/// `v` air vent in the deck.
const STARTER_PLAN: &[&str] = &[
    "      #GGGGG#      ",
    "    ###.PPP.###    ",
    "   ##....S....##   ",
    "   G...........G   ",
    "   G...........G   ",
    "   G...........G   ",
    "   #v..........#   ",
    "   WWWWDDDDDWWWW   ",
    "#######....v#######",
    "#v....W.....W....C#",
    "G.....W.....W...cC#",
    "G.....D.....D.....G",
    "G.....D.....D.....G",
    "G.....D.....D.....G",
    "#.....W.....W.....#",
    "#c....W.....W....v#",
    "#WWWWWWDDDDDWWWWWW#",
    "#v................#",
    "#.......o.o.......#",
    "G.................G",
    "G.......o.o.......G",
    "G.................G",
    "#.......o.o.......#",
    "#.................#",
    "#.......o.o.......#",
    "#Cc.............vc#",
    "###################",
    " EEEEE  EEE  EEEEE ",
    " EEEEE  EEE  EEEEE ",
];

/// Cells between the deck and the ceiling.
const HEADROOM: i32 = 5;

/// Height of the underside of the ceiling, in the ship's space.
pub const CEILING: f32 = (HEADROOM + 1) as f32 * CELL;

/// Everything within this distance of the ship is in reach of its gravity.
const GRAVITY_MARGIN: f32 = 0.5;

/// A ship design: its blocks, and the places in it that mean something.
///
/// Positions are in the ship's own space, at deck height. This never changes
/// while playing. What has happened to the ship since is in [`crate::hull`].
#[derive(Clone, Resource)]
pub struct ShipLayout {
    /// Every block except the doors.
    pub grid: Grid,
    pub seat: Vec3,
    pub crew_starts: Vec<Vec3>,
    pub doors: Vec<Doorway>,
    /// Where the air vents are.
    pub vents: Vec<Vec3>,
    /// Every open cell inside the hull, doorways included, in a fixed order.
    pub indoors: Vec<IVec3>,
    /// Corners of the space that the ship's gravity fills.
    pub gravity: (Vec3, Vec3),
}

/// A gap in a wall that a door can close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Doorway {
    /// First and last cell of the gap.
    pub min: IVec3,
    pub max: IVec3,
}

impl Doorway {
    pub fn cells(&self) -> impl Iterator<Item = IVec3> + use<> {
        cells_between(self.min, self.max)
    }

    /// Corners of the gap, in metres.
    pub fn corners(&self) -> (Vec3, Vec3) {
        (
            self.min.as_vec3() * CELL,
            (self.max + IVec3::ONE).as_vec3() * CELL,
        )
    }
}

impl ShipLayout {
    pub fn starter() -> Self {
        Self::from_plan(STARTER_PLAN)
    }

    fn from_plan(plan: &[&str]) -> Self {
        let width = plan[0].len() as i32;
        let length = plan.len() as i32;
        // Put the origin near the middle of the ship so it turns about itself.
        let corner = IVec3::new(-width / 2, 0, -length / 2);

        let mut grid = Grid::default();
        let mut seat = Vec3::ZERO;
        let mut crew_starts = Vec::new();
        let mut doors: Vec<Doorway> = Vec::new();
        let mut vents = Vec::new();

        for (row, line) in plan.iter().enumerate() {
            assert_eq!(
                line.len() as i32,
                width,
                "plan row {row} has the wrong width"
            );
            for (column, symbol) in line.chars().enumerate() {
                let base = corner + IVec3::new(column as i32, 0, row as i32);
                let stand = (base.as_vec3() + Vec3::new(0.5, 1.0, 0.5)) * CELL;
                let mut fill = |from: i32, to: i32, block: Block| {
                    for y in from..=to {
                        grid.set(base + IVec3::Y * y, block);
                    }
                };

                if symbol == ' ' {
                    continue;
                }
                if symbol == 'E' {
                    fill(1, HEADROOM, Block::Engine);
                    continue;
                }

                fill(0, 0, Block::Deck);
                fill(HEADROOM + 1, HEADROOM + 1, Block::Hull);
                match symbol {
                    '#' => fill(0, HEADROOM, Block::Hull),
                    'W' => fill(1, HEADROOM, Block::Wall),
                    'G' => {
                        fill(0, HEADROOM, Block::Hull);
                        fill(2, 4, Block::Glass);
                    }
                    'D' => {
                        fill(HEADROOM, HEADROOM, Block::Wall);
                        let (min, max) = (base + IVec3::Y, base + IVec3::Y * (HEADROOM - 1));
                        // Joins the door that the cell to the left or above belongs to.
                        let joined = doors
                            .iter_mut()
                            .find(|d| d.max == max - IVec3::X || d.max == max - IVec3::Z);
                        match joined {
                            Some(door) => door.max = max,
                            None => doors.push(Doorway { min, max }),
                        }
                    }
                    'c' => fill(1, 1, Block::Crate),
                    'C' => fill(1, 2, Block::Crate),
                    'P' => fill(1, 2, Block::Console),
                    'S' => seat = stand,
                    'o' => crew_starts.push(stand),
                    'v' => vents.push(stand),
                    '.' => {}
                    other => panic!("unknown symbol {other:?} in the ship plan"),
                }
            }
        }

        Self {
            indoors: open_cells_from(Grid::cell_at(seat), &grid),
            gravity: (
                corner.as_vec3() * CELL - GRAVITY_MARGIN,
                (corner + IVec3::new(width, HEADROOM + 2, length)).as_vec3() * CELL
                    + GRAVITY_MARGIN,
            ),
            grid,
            seat,
            crew_starts,
            doors,
            vents,
        }
    }
}

/// Every cell that air could spread to from `start`.
fn open_cells_from(start: IVec3, grid: &Grid) -> Vec<IVec3> {
    let mut seen: HashSet<IVec3> = [start].into_iter().collect();
    let mut open = vec![start];
    while let Some(cell) = open.pop() {
        assert!(cell.abs().max_element() < 1000, "the hull has a hole in it");
        open.extend(neighbours(cell).filter(|&next| !grid.is_solid(next) && seen.insert(next)));
    }
    let mut cells: Vec<IVec3> = seen.into_iter().collect();
    cells.sort_by_key(|cell| cell.to_array());
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_ship_is_sealed_and_connected() {
        // Building it already checks that the hull has no holes.
        let ship = ShipLayout::starter();
        assert_eq!(ship.crew_starts.len(), 8, "one start per player");
        for place in ship.crew_starts.iter().chain(&ship.vents) {
            assert!(
                ship.indoors
                    .contains(&Grid::cell_at(*place + Vec3::Y * 0.1))
            );
        }
    }

    #[test]
    fn starter_ship_has_four_doors() {
        let ship = ShipLayout::starter();
        let mut widths: Vec<_> = ship
            .doors
            .iter()
            .map(|door| {
                let size = door.max - door.min + IVec3::ONE;
                assert!(door.cells().all(|cell| ship.indoors.contains(&cell)));
                assert_eq!(size.y, 4);
                (size.x, size.z)
            })
            .collect();
        widths.sort();
        assert_eq!(widths, [(1, 3), (1, 3), (5, 1), (5, 1)]);
    }
}
