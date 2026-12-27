//! The 0.5 m block grid, stored in chunks.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// Edge length of one cell, in metres.
pub const CELL: f32 = 0.5;

/// Cells along one edge of a chunk.
const CHUNK: i32 = 16;
const CHUNK_CELLS: usize = (CHUNK * CHUNK * CHUNK) as usize;

/// What fills a cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Block {
    #[default]
    Empty,
    Hull,
    Deck,
    Wall,
    Glass,
    Crate,
    Console,
    Engine,
    Rock,
    /// A closed door. It is only in the grid while it is in the way.
    Door,
}

impl Block {
    pub fn is_solid(self) -> bool {
        self != Block::Empty
    }

    /// Whether you can see through it, and so whether its neighbours need faces.
    pub fn is_see_through(self) -> bool {
        matches!(self, Block::Empty | Block::Glass)
    }
}

#[derive(Clone)]
struct Chunk(Box<[Block; CHUNK_CELLS]>);

impl Default for Chunk {
    fn default() -> Self {
        Self(Box::new([Block::Empty; CHUNK_CELLS]))
    }
}

/// A solid cuboid in grid space, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cuboid {
    pub centre: Vec3,
    pub size: Vec3,
}

/// Blocks addressed by cell. Cell `c` covers `c * CELL .. (c + 1) * CELL`.
#[derive(Clone, Default)]
pub struct Grid {
    chunks: HashMap<IVec3, Chunk>,
}

impl Grid {
    fn address(cell: IVec3) -> (IVec3, usize) {
        let chunk = cell.div_euclid(IVec3::splat(CHUNK));
        let local = cell.rem_euclid(IVec3::splat(CHUNK));
        let index = local.x + CHUNK * (local.y + CHUNK * local.z);
        (chunk, index as usize)
    }

    pub fn get(&self, cell: IVec3) -> Block {
        let (chunk, index) = Self::address(cell);
        self.chunks.get(&chunk).map_or(Block::Empty, |c| c.0[index])
    }

    pub fn set(&mut self, cell: IVec3, block: Block) {
        let (chunk, index) = Self::address(cell);
        self.chunks.entry(chunk).or_default().0[index] = block;
    }

    pub fn is_solid(&self, cell: IVec3) -> bool {
        self.get(cell).is_solid()
    }

    /// Whether nothing solid is between two points, apart from what is in the last cell.
    pub fn is_clear_between(&self, from: Vec3, to: Vec3) -> bool {
        let last = Self::cell_at(to);
        let steps = (from.distance(to) / (CELL * 0.1)).ceil() as i32;
        (0..steps)
            .map(|i| Self::cell_at(from.lerp(to, i as f32 / steps as f32)))
            .all(|cell| cell == last || !self.is_solid(cell))
    }

    /// The cell that contains a point given in metres.
    pub fn cell_at(point: Vec3) -> IVec3 {
        (point / CELL).floor().as_ivec3()
    }

    /// Every filled cell, in no particular order.
    pub fn blocks(&self) -> impl Iterator<Item = (IVec3, Block)> + '_ {
        self.chunks.iter().flat_map(|(chunk, cells)| {
            cells.0.iter().enumerate().filter_map(move |(i, &block)| {
                let i = i as i32;
                let local = IVec3::new(i % CHUNK, i / CHUNK % CHUNK, i / (CHUNK * CHUNK));
                block.is_solid().then_some((*chunk * CHUNK + local, block))
            })
        })
    }

    /// Covers the solid cells with a small set of cuboids that don't overlap,
    /// for the physics engine.
    pub fn cuboids(&self) -> Vec<Cuboid> {
        let mut cells: Vec<IVec3> = self.blocks().map(|(cell, _)| cell).collect();
        cells.sort_by_key(|c| (c.y, c.z, c.x));
        let mut left: bevy::platform::collections::HashSet<IVec3> = cells.iter().copied().collect();

        let mut cuboids = Vec::new();
        for start in cells {
            if !left.contains(&start) {
                continue;
            }
            // Grow along each axis in turn for as long as the whole next layer is there.
            let mut end = start;
            for axis in [IVec3::X, IVec3::Z, IVec3::Y] {
                loop {
                    let from = start * (IVec3::ONE - axis) + (end + axis) * axis;
                    let to = end + axis;
                    if !cells_between(from, to).all(|c| left.contains(&c)) {
                        break;
                    }
                    end = to;
                }
            }
            for cell in cells_between(start, end) {
                left.remove(&cell);
            }
            let min = start.as_vec3() * CELL;
            let max = (end + IVec3::ONE).as_vec3() * CELL;
            cuboids.push(Cuboid {
                centre: (min + max) / 2.0,
                size: max - min,
            });
        }
        cuboids
    }
}

/// The middle of a cell, in metres.
pub fn centre_of(cell: IVec3) -> Vec3 {
    (cell.as_vec3() + 0.5) * CELL
}

/// The six cells that share a face with this one.
pub fn neighbours(cell: IVec3) -> impl Iterator<Item = IVec3> {
    [IVec3::X, IVec3::Y, IVec3::Z]
        .into_iter()
        .flat_map(move |step| [cell + step, cell - step])
}

/// Every cell in the box from `min` to `max`, both included.
pub fn cells_between(min: IVec3, max: IVec3) -> impl Iterator<Item = IVec3> {
    (min.y..=max.y).flat_map(move |y| {
        (min.z..=max.z).flat_map(move |z| (min.x..=max.x).map(move |x| IVec3::new(x, y, z)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_read_back_across_chunk_edges() {
        let mut grid = Grid::default();
        let cells = [
            IVec3::new(-1, 0, 15),
            IVec3::new(0, -17, 16),
            IVec3::new(31, 32, -33),
        ];
        for cell in cells {
            grid.set(cell, Block::Hull);
        }
        for cell in cells {
            assert_eq!(grid.get(cell), Block::Hull);
        }
        assert_eq!(grid.get(IVec3::ZERO), Block::Empty);

        let mut found: Vec<_> = grid.blocks().map(|(cell, _)| cell.to_array()).collect();
        found.sort();
        let mut expected = cells.map(|c| c.to_array());
        expected.sort();
        assert_eq!(found, expected);
    }

    #[test]
    fn cuboids_cover_every_block_exactly_once() {
        let grid = crate::layout::ShipLayout::starter().grid;
        let cuboids = grid.cuboids();
        let volume: f32 = cuboids.iter().map(|c| c.size.element_product()).sum();
        let blocks = grid.blocks().count();
        assert!((volume - blocks as f32 * CELL.powi(3)).abs() < 1e-2);
        for (cell, _) in grid.blocks() {
            let centre = (cell.as_vec3() + 0.5) * CELL;
            let covering = cuboids
                .iter()
                .filter(|c| (centre - c.centre).abs().cmplt(c.size / 2.0).all())
                .count();
            assert_eq!(covering, 1, "{cell} is covered {covering} times");
        }
        assert!(cuboids.len() * 10 < blocks, "{} cuboids", cuboids.len());
    }
}
