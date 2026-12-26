//! The starter ship, drawn as a floor plan.

use bevy::prelude::*;

use crate::grid::{Block, CELL, Grid};

/// The ship seen from above, bow at the top. One character is one 0.5 m cell.
///
/// `#` hull, `W` inner wall, `G` window, `D` doorway, `.` deck, `c` low crate,
/// `C` tall crate, `P` console, `S` pilot's seat, `o` crew start, `E` engine.
const STARTER_PLAN: &[&str] = &[
    "      #GGGGG#      ",
    "    ###.PPP.###    ",
    "   ##....S....##   ",
    "   G...........G   ",
    "   G...........G   ",
    "   G...........G   ",
    "   #...........#   ",
    "   WWWWDDDDDWWWW   ",
    "#######.....#######",
    "#.....W.....W....C#",
    "G.....W.....W...cC#",
    "G.....D.....D.....G",
    "G.....D.....D.....G",
    "G.....D.....D.....G",
    "#.....W.....W.....#",
    "#c....W.....W.....#",
    "#WWWWWW.....WWWWWW#",
    "#.................#",
    "#.......o.o.......#",
    "G.................G",
    "G.......o.o.......G",
    "G.................G",
    "#.......o.o.......#",
    "#.................#",
    "#.......o.o.......#",
    "#Cc..............c#",
    "###################",
    " EEEEE  EEE  EEEEE ",
    " EEEEE  EEE  EEEEE ",
];

/// Cells between the deck and the ceiling.
const HEADROOM: i32 = 5;

/// Height of the underside of the ceiling, in the ship's space.
pub const CEILING: f32 = (HEADROOM + 1) as f32 * CELL;

/// A ship design: its blocks, and the places in it that mean something.
///
/// Positions are in the ship's own space, at deck height.
#[derive(Clone, Resource)]
pub struct ShipLayout {
    pub grid: Grid,
    pub seat: Vec3,
    pub crew_starts: Vec<Vec3>,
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
                    'D' => fill(HEADROOM, HEADROOM, Block::Wall),
                    'c' => fill(1, 1, Block::Crate),
                    'C' => fill(1, 2, Block::Crate),
                    'P' => fill(1, 2, Block::Console),
                    'S' => seat = stand,
                    'o' => crew_starts.push(stand),
                    '.' => {}
                    other => panic!("unknown symbol {other:?} in the ship plan"),
                }
            }
        }

        Self {
            grid,
            seat,
            crew_starts,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::platform::collections::HashSet;

    /// Floods the open space from the seat. If it gets outside, the hull leaks.
    #[test]
    fn starter_ship_is_sealed_and_connected() {
        let ship = ShipLayout::starter();
        let mut open = vec![Grid::cell_at(ship.seat + Vec3::Y * 0.1)];
        let mut seen: HashSet<IVec3> = open.iter().copied().collect();
        while let Some(cell) = open.pop() {
            assert!(cell.abs().max_element() < 40, "the hull has a hole in it");
            for step in [IVec3::X, IVec3::Y, IVec3::Z] {
                for next in [cell + step, cell - step] {
                    if !ship.grid.is_solid(next) && seen.insert(next) {
                        open.push(next);
                    }
                }
            }
        }
        assert_eq!(ship.crew_starts.len(), 8, "one start per player");
        for start in &ship.crew_starts {
            assert!(seen.contains(&Grid::cell_at(*start + Vec3::Y * 0.1)));
        }
    }
}
