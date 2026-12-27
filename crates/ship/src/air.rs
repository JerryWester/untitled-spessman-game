//! The air in a ship.
//!
//! The space inside is divided into 2 m chunks, and each connected pocket inside
//! a chunk is one [`Zone`] of evenly mixed air. Zones trade air through the gaps
//! between them, so a leak is felt first next to the hole and then further away.
//!
//! A doorway is always its own zone. Closing the door shuts the gaps around it
//! and the zones stay as they are.

use std::collections::BTreeMap;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use spessman_matter::Mixture;

use crate::grid::{CELL, neighbours};
use crate::hull::Damage;
use crate::layout::ShipLayout;

/// Cells along one edge of a chunk.
const CHUNK: i32 = 4;
/// Smaller pockets than this join a neighbour. A one-cell zone would empty faster
/// than it can be simulated.
const SMALLEST_ZONE: usize = 8;
/// How fast air passes through a gap, in m/s. Much slower than real air, which
/// would empty a room before anybody could reach the door.
const AIR_SPEED: f64 = 6.0;
/// Air moves this many times in each update, which keeps fast leaks accurate.
const SUBSTEPS: u32 = 4;
/// A leaking zone with fewer moles than this is empty.
const TRACE: f64 = 1e-3;

const CELL_VOLUME: f64 = (CELL * CELL * CELL) as f64;
const FACE_AREA: f64 = (CELL * CELL) as f64;

/// One pocket of evenly mixed air.
#[derive(Clone, Debug)]
pub struct Zone {
    /// In a fixed order. The first one identifies the zone in a save file.
    cells: Vec<IVec3>,
    pub air: Mixture,
}

impl Zone {
    /// In m³.
    pub fn volume(&self) -> f64 {
        self.cells.len() as f64 * CELL_VOLUME
    }

    pub fn pressure(&self) -> f64 {
        self.air.pressure(self.volume())
    }

    pub fn first_cell(&self) -> IVec3 {
        self.cells[0]
    }
}

/// A gap that air passes through.
#[derive(Clone, Copy, Debug)]
struct Gap {
    from: usize,
    /// Nothing means open space.
    to: Option<usize>,
    /// In m².
    area: f64,
    /// The door that can close it.
    door: Option<usize>,
}

/// A place where the inside of the ship meets open space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leak {
    pub cell: IVec3,
    /// Which way is out.
    pub outwards: IVec3,
    /// Pressure behind it, in kPa.
    pub pressure: f64,
}

/// All the air in a ship.
#[derive(Component, Clone, Debug, Default)]
pub struct Atmosphere {
    zones: Vec<Zone>,
    zone_of: HashMap<IVec3, usize>,
    gaps: Vec<Gap>,
    /// Cell, way out and zone of every face that is open to space.
    holes: Vec<(IVec3, IVec3, usize)>,
}

impl Atmosphere {
    /// A ship full of fresh air.
    pub fn fresh(layout: &ShipLayout, damage: &Damage) -> Self {
        let mut atmosphere = Self::empty(layout, damage);
        for zone in &mut atmosphere.zones {
            zone.air = Mixture::fresh_air(zone.volume());
        }
        atmosphere
    }

    /// A ship with a vacuum inside.
    pub fn empty(layout: &ShipLayout, damage: &Damage) -> Self {
        let mut door_of: HashMap<IVec3, usize> = default();
        for (i, door) in layout.doors.iter().enumerate() {
            door_of.extend(door.cells().map(|cell| (cell, i)));
        }
        // Where a block used to be there is now room for air.
        let mut cells: Vec<IVec3> = layout
            .indoors
            .iter()
            .chain(damage.cells())
            .copied()
            .collect();
        cells.sort_by_key(IVec3::to_array);

        let zone_of = divide(&cells, &door_of);
        let count = zone_of.values().max().map_or(0, |last| last + 1);
        let mut zones = vec![
            Zone {
                cells: Vec::new(),
                air: Mixture::default(),
            };
            count
        ];
        let mut areas: BTreeMap<(usize, Option<usize>, Option<usize>), f64> = default();
        let mut holes = Vec::new();
        for &cell in &cells {
            let here = zone_of[&cell];
            zones[here].cells.push(cell);
            for next in neighbours(cell) {
                match zone_of.get(&next) {
                    // The other side counts this face too, so only one of them may.
                    Some(&there) if there <= here => {}
                    Some(&there) => {
                        let door = door_of.get(&cell).or(door_of.get(&next)).copied();
                        *areas.entry((here, Some(there), door)).or_default() += FACE_AREA;
                    }
                    None if layout.grid.is_solid(next) => {}
                    None => {
                        *areas.entry((here, None, None)).or_default() += FACE_AREA;
                        holes.push((cell, next - cell, here));
                    }
                }
            }
        }
        let gaps = areas
            .into_iter()
            .map(|((from, to, door), area)| Gap {
                from,
                to,
                area,
                door,
            })
            .collect();
        Self {
            zones,
            zone_of,
            gaps,
            holes,
        }
    }

    /// Works out the zones again after the hull changes, and puts the air back
    /// where it was.
    pub fn reshape(&mut self, layout: &ShipLayout, damage: &Damage) {
        let mut new = Self::empty(layout, damage);
        for zone in &mut self.zones {
            // Air from a cell that has been filled in goes to the rest of its
            // zone, or failing that to whatever is next to it.
            let mut homes: Vec<usize> = zone
                .cells
                .iter()
                .filter_map(|cell| new.zone_of.get(cell).copied())
                .collect();
            if homes.is_empty() {
                homes = zone
                    .cells
                    .iter()
                    .flat_map(|&cell| neighbours(cell))
                    .filter_map(|cell| new.zone_of.get(&cell).copied())
                    .collect();
            }
            let count = homes.len();
            for (i, home) in homes.into_iter().enumerate() {
                let share = zone.air.take_share(1.0 / (count - i) as f64);
                new.zones[home].air.add(share);
            }
        }
        *self = new;
    }

    /// Moves air for `dt` seconds. `openness` says how far open each door is, from 0 to 1.
    pub fn flow(&mut self, openness: impl Fn(usize) -> f32, dt: f64) {
        let dt = dt / f64::from(SUBSTEPS);
        for substep in 0..SUBSTEPS {
            for i in 0..self.gaps.len() {
                // Alternate the order, so that no direction is favoured.
                let i = if substep % 2 == 0 {
                    i
                } else {
                    self.gaps.len() - 1 - i
                };
                let gap = self.gaps[i];
                let open = gap.door.map_or(1.0, |door| f64::from(openness(door)));
                let swept = gap.area * open * AIR_SPEED * dt;
                if swept <= 0.0 {
                    continue;
                }
                let Some(to) = gap.to else {
                    let zone = &mut self.zones[gap.from];
                    zone.air.vent(zone.volume(), swept);
                    if zone.air.total_moles() < TRACE {
                        zone.air = Mixture::default();
                    }
                    continue;
                };
                let [from, to] = self
                    .zones
                    .get_disjoint_mut([gap.from, to])
                    .expect("a gap joins two zones");
                let (here, there) = (from.volume(), to.volume());
                from.air.mix(here, &mut to.air, there, swept);
            }
        }
    }

    pub fn zones(&self) -> &[Zone] {
        &self.zones
    }

    /// The air around a cell, or nothing if it is outside or solid.
    pub fn at(&self, cell: IVec3) -> Option<&Zone> {
        self.zone_of.get(&cell).map(|&zone| &self.zones[zone])
    }

    pub fn at_mut(&mut self, cell: IVec3) -> Option<&mut Zone> {
        self.zone_of.get(&cell).map(|&zone| &mut self.zones[zone])
    }

    /// Everywhere that air is escaping from.
    pub fn leaks(&self) -> impl Iterator<Item = Leak> + '_ {
        self.holes.iter().map(|&(cell, outwards, zone)| Leak {
            cell,
            outwards,
            pressure: self.zones[zone].pressure(),
        })
    }
}

/// Which zone each cell is in. Zones are numbered from 0 without gaps.
fn divide(cells: &[IVec3], door_of: &HashMap<IVec3, usize>) -> HashMap<IVec3, usize> {
    let mut zone_of: HashMap<IVec3, usize> = default();
    let all: bevy::platform::collections::HashSet<IVec3> = cells.iter().copied().collect();
    let pocket = |cell: IVec3| (cell.div_euclid(IVec3::splat(CHUNK)), door_of.get(&cell));

    let mut members: Vec<Vec<IVec3>> = Vec::new();
    for &start in cells {
        if zone_of.contains_key(&start) {
            continue;
        }
        let zone = members.len();
        zone_of.insert(start, zone);
        let mut found = vec![start];
        let mut next = 0;
        while let Some(&cell) = found.get(next) {
            next += 1;
            for beside in neighbours(cell) {
                // A doorway is one zone however many chunks it is in.
                let together = match (door_of.get(&cell), door_of.get(&beside)) {
                    (Some(a), Some(b)) => a == b,
                    _ => pocket(cell) == pocket(beside),
                };
                if together && all.contains(&beside) && !zone_of.contains_key(&beside) {
                    zone_of.insert(beside, zone);
                    found.push(beside);
                }
            }
        }
        members.push(found);
    }

    // Small pockets join the neighbour they touch most.
    for zone in 0..members.len() {
        let is_door = door_of.contains_key(&members[zone][0]);
        if members[zone].len() >= SMALLEST_ZONE || is_door {
            continue;
        }
        let mut touching: BTreeMap<usize, usize> = default();
        for beside in members[zone].iter().flat_map(|&cell| neighbours(cell)) {
            if let Some(&other) = zone_of.get(&beside)
                && other != zone
                && !door_of.contains_key(&beside)
            {
                *touching.entry(other).or_default() += 1;
            }
        }
        if let Some((&home, _)) = touching.iter().max_by_key(|&(_, faces)| faces) {
            let moving = std::mem::take(&mut members[zone]);
            for &cell in &moving {
                zone_of.insert(cell, home);
            }
            members[home].extend(moving);
        }
    }

    let kept = members.iter().filter(|cells| !cells.is_empty());
    for (number, cells) in kept.enumerate() {
        for &cell in cells {
            zone_of.insert(cell, number);
        }
    }
    zone_of
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{Grid, centre_of};
    use crate::hull::nearest_outer_wall;

    const DT: f64 = 0.2;

    fn total(air: &Atmosphere) -> f64 {
        air.zones().iter().map(|zone| zone.air.total_moles()).sum()
    }

    fn pressure_at(air: &Atmosphere, place: Vec3) -> f64 {
        air.at(Grid::cell_at(place + Vec3::Y * 1.6))
            .unwrap()
            .pressure()
    }

    /// Port side room, starboard side room, hall and cockpit.
    fn rooms(ship: &ShipLayout) -> [Vec3; 4] {
        [
            Vec3::new(-3.0, 0.5, -1.5),
            Vec3::new(3.0, 0.5, -1.0),
            ship.crew_starts[0],
            ship.seat,
        ]
    }

    fn hole_in(place: Vec3, ship: &ShipLayout) -> Damage {
        let mut damage = Damage::default();
        let wall = nearest_outer_wall(place + Vec3::Y * 1.6, ship, &ship.grid).unwrap();
        damage.break_around(centre_of(wall), 0.4, ship);
        damage
    }

    #[test]
    fn a_sealed_ship_keeps_all_its_air() {
        let ship = ShipLayout::starter();
        let mut air = Atmosphere::fresh(&ship, &Damage::default());
        assert_eq!(air.leaks().count(), 0);
        // Start uneven, so that there is something to move.
        air.zones[3].air = Mixture::default();
        let before = total(&air);
        for _ in 0..1500 {
            air.flow(|_| 1.0, DT);
        }
        assert!((total(&air) / before - 1.0).abs() < 1e-9);
        let pressures: Vec<f64> = air.zones().iter().map(Zone::pressure).collect();
        let highest = pressures.iter().copied().fold(0.0, f64::max);
        let lowest = pressures.iter().copied().fold(f64::MAX, f64::min);
        assert!(highest - lowest < 0.1, "{lowest} to {highest} kPa");
    }

    #[test]
    fn every_room_fails_alone_when_its_door_is_shut() {
        let ship = ShipLayout::starter();
        for (i, room) in rooms(&ship).into_iter().enumerate() {
            let mut air = Atmosphere::fresh(&ship, &Damage::default());
            air.reshape(&ship, &hole_in(room, &ship));
            for _ in 0..(300.0 / DT) as usize {
                air.flow(|_| 0.0, DT);
            }
            for (j, other) in rooms(&ship).into_iter().enumerate() {
                let kpa = pressure_at(&air, other);
                if i == j {
                    assert!(kpa < 5.0, "room {i} still has {kpa} kPa");
                } else {
                    assert!((kpa - 101.3).abs() < 1e-6, "room {j} is at {kpa} kPa");
                }
            }
        }
    }

    #[test]
    fn an_open_door_lets_the_whole_ship_drain_and_a_half_open_one_slows_it() {
        let ship = ShipLayout::starter();
        let [port, starboard, ..] = rooms(&ship);
        let left_after = |openness: f32| {
            let mut air = Atmosphere::fresh(&ship, &Damage::default());
            air.reshape(&ship, &hole_in(port, &ship));
            for _ in 0..(40.0 / DT) as usize {
                air.flow(|_| openness, DT);
            }
            pressure_at(&air, starboard)
        };
        let (open, ajar, shut) = (left_after(1.0), left_after(0.05), left_after(0.0));
        assert!(open < ajar && ajar < shut, "{open} {ajar} {shut}");
        assert!(open < 85.0, "{open}");
    }

    #[test]
    fn changing_the_hull_moves_no_air() {
        let ship = ShipLayout::starter();
        let mut air = Atmosphere::fresh(&ship, &Damage::default());
        let before = total(&air);
        let mut damage = Damage::default();
        // Half inside the ship and half in the wall, so that zones split and merge.
        damage.break_around(Vec3::new(-1.75, 1.5, -1.0), 1.3, &ship);
        air.reshape(&ship, &damage);
        assert!((total(&air) / before - 1.0).abs() < 1e-9);
        for cell in damage.cells().to_vec() {
            damage.patch(cell);
            air.reshape(&ship, &damage);
            assert!((total(&air) / before - 1.0).abs() < 1e-9);
        }
    }
}
