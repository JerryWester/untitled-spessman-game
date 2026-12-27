//! How a crew member moves inside a ship.
//!
//! Everything here happens in the ship's own space. The ship's motion through
//! the world is not an input, so walking is the same whether the ship is parked,
//! turning or accelerating. The server and the predicting client run the same
//! [`step`] and get the same answer.

mod reach;

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use spessman_ship::grid::{CELL, Grid, cells_between};

pub use reach::Target;

/// Height of a crew member, in metres.
pub const HEIGHT: f32 = 1.8;
/// Height of the eyes above the feet, standing.
pub const EYE_HEIGHT: f32 = 1.62;
/// Height of the eyes above the feet, in the pilot's seat.
pub const SEATED_EYE_HEIGHT: f32 = 1.35;
/// Half the width of the space a crew member needs.
const HALF_WIDTH: f32 = 0.3;

pub const WALK_SPEED: f32 = 3.5;
pub const RUN_SPEED: f32 = 6.0;
/// Speed gained per second on the deck. High, so that walking feels crisp.
const GROUND_ACCELERATION: f32 = 50.0;
const AIR_ACCELERATION: f32 = 8.0;
/// Clears a 0.5 m crate with a little to spare.
const JUMP_SPEED: f32 = 4.2;
/// Pull of the ship's gravity generator, straight down through the deck.
const GRAVITY: f32 = 12.0;
/// Slow enough that nobody can cross a whole cell in one step.
const MAX_FALL_SPEED: f32 = 20.0;

/// Gap kept between a body and a wall, so that touching is not overlapping.
const SKIN: f32 = 1e-3;

/// The furthest you can look up or down.
pub const MAX_PITCH: f32 = 1.54;

/// Where a crew member is and what they are doing, in the ship's space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Reflect)]
pub struct CrewBody {
    /// The point on the deck between their feet.
    pub position: Vec3,
    pub velocity: Vec3,
    /// Turn about +Y. Zero faces the bow.
    pub yaw: f32,
    pub pitch: f32,
    pub on_deck: bool,
    pub seated: bool,
    /// Passed out on the deck.
    pub down: bool,
    /// Whether "use" was held last step, so that one press does one thing.
    using: bool,
}

impl CrewBody {
    pub fn at(position: Vec3) -> Self {
        Self {
            position,
            ..default()
        }
    }

    pub fn eye(&self) -> Vec3 {
        let height = if self.seated {
            SEATED_EYE_HEIGHT
        } else {
            EYE_HEIGHT
        };
        self.position + Vec3::Y * height
    }

    /// The body part of the way from `self` to `later`, for drawing between updates.
    pub fn blend(self, later: Self, t: f32) -> Self {
        let turn = (later.yaw - self.yaw + PI).rem_euclid(TAU) - PI;
        Self {
            position: self.position.lerp(later.position, t),
            velocity: self.velocity.lerp(later.velocity, t),
            yaw: self.yaw + turn * t,
            pitch: self.pitch.lerp(later.pitch, t),
            ..if t < 1.0 { self } else { later }
        }
    }

    /// Where they see and breathe from. Lower down when they are lying on the deck.
    pub fn face(&self) -> Vec3 {
        if self.down {
            self.position + Vec3::Y * 0.2
        } else {
            self.eye()
        }
    }

    /// Whether they are at least partly in this cell.
    pub fn is_in(&self, cell: IVec3) -> bool {
        let (min, max) = bounds(self.position);
        cell.cmpge(Grid::cell_at(min)).all() && cell.cmple(Grid::cell_at(max)).all()
    }

    /// Whether there is room for them where they are.
    pub fn fits(&self, grid: &Grid) -> bool {
        !overlaps(self.position, grid)
    }
}

/// What a player asks their body to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Reflect)]
pub struct CrewInput {
    /// +X right, +Y forward, relative to where they are looking.
    pub walk: Vec2,
    pub yaw: f32,
    pub pitch: f32,
    pub run: bool,
    pub jump: bool,
    /// The thing they are using, for as long as they hold the button.
    pub interact: Option<Target>,
}

impl CrewInput {
    /// Limits what arrives from a client to what a body could really do.
    pub fn sanitised(self) -> Self {
        let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
        Self {
            walk: if self.walk.is_finite() {
                self.walk.clamp_length_max(1.0)
            } else {
                Vec2::ZERO
            },
            yaw: finite(self.yaw),
            pitch: finite(self.pitch).clamp(-MAX_PITCH, MAX_PITCH),
            ..self
        }
    }
}

/// Everything that decides how a body can move.
pub struct Surroundings<'a> {
    pub grid: &'a Grid,
    /// Corners of the space with gravity in it. Outside it you drift.
    pub gravity: (Vec3, Vec3),
    pub seat: Vec3,
    /// False while somebody else is sitting in it.
    pub seat_is_free: bool,
    /// Whether they are conscious.
    pub awake: bool,
    /// How much of their strength they have, from 0 to 1.
    pub vigour: f32,
}

/// Advances one body by `dt` seconds. Returns what they started using, if it is
/// something other than the seat.
pub fn step(
    body: &mut CrewBody,
    input: CrewInput,
    around: &Surroundings,
    dt: f32,
) -> Option<Target> {
    let mut input = input.sanitised();
    body.down = !around.awake;
    if body.down {
        body.seated = false;
        input = CrewInput {
            yaw: body.yaw,
            pitch: body.pitch,
            ..default()
        };
    }
    body.yaw = input.yaw;
    body.pitch = input.pitch;

    let pressed = input.interact.filter(|_| !body.using);
    body.using = input.interact.is_some();
    let mut used = None;
    match pressed {
        Some(_) if body.seated => body.seated = false,
        Some(Target::Seat) => {
            body.seated =
                around.seat_is_free && reach::is_close(body, around.seat, around.seat + Vec3::Y);
        }
        other => used = other,
    }
    if body.seated {
        body.position = around.seat;
        body.velocity = Vec3::ZERO;
        body.on_deck = true;
        return used;
    }

    let (lowest, highest) = around.gravity;
    let weightless = body.position.cmplt(lowest).any() || body.position.cmpgt(highest).any();
    if weightless {
        body.on_deck = false;
        body.position += body.velocity * dt;
        return used;
    }

    let speed = if input.run { RUN_SPEED } else { WALK_SPEED } * around.vigour;
    let heading = Quat::from_rotation_y(input.yaw);
    let wanted = heading * Vec3::new(input.walk.x, 0.0, -input.walk.y) * speed;
    let acceleration = if body.on_deck {
        GROUND_ACCELERATION
    } else {
        AIR_ACCELERATION
    };
    let across =
        Vec3::new(body.velocity.x, 0.0, body.velocity.z).move_towards(wanted, acceleration * dt);

    let mut up = body.velocity.y;
    if body.on_deck && input.jump {
        up = JUMP_SPEED;
    }
    up = (up - GRAVITY * dt).max(-MAX_FALL_SPEED);
    body.velocity = Vec3::new(across.x, up, across.z);

    // One axis at a time, so that walking into a wall at an angle slides along it.
    body.on_deck = false;
    for axis in [0, 2, 1] {
        let travel = body.velocity[axis] * dt;
        if slide(&mut body.position, axis, travel, around.grid) {
            body.on_deck |= axis == 1 && travel < 0.0;
            body.velocity[axis] = 0.0;
        }
    }
    used
}

/// Moves along one axis and stops at the first solid cell. Returns whether it hit.
fn slide(position: &mut Vec3, axis: usize, travel: f32, grid: &Grid) -> bool {
    position[axis] += travel;
    if !overlaps(*position, grid) {
        return false;
    }
    let (min, max) = bounds(*position);
    // A step is shorter than a cell, so only the leading face can have crossed
    // into a new one. Put that face back on the boundary it crossed.
    if travel > 0.0 {
        let wall = (max[axis] / CELL).floor() * CELL;
        position[axis] += wall - SKIN - max[axis];
    } else {
        let wall = ((min[axis] / CELL).floor() + 1.0) * CELL;
        position[axis] += wall + SKIN - min[axis];
    }
    true
}

fn bounds(position: Vec3) -> (Vec3, Vec3) {
    let half = Vec3::new(HALF_WIDTH, 0.0, HALF_WIDTH);
    (position - half, position + half + Vec3::Y * HEIGHT)
}

fn overlaps(position: Vec3, grid: &Grid) -> bool {
    let (min, max) = bounds(position);
    cells_between(Grid::cell_at(min), Grid::cell_at(max)).any(|c| grid.is_solid(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use spessman_ship::layout::ShipLayout;

    const DT: f32 = 1.0 / 60.0;

    fn around(ship: &ShipLayout) -> Surroundings<'_> {
        Surroundings {
            grid: &ship.grid,
            gravity: ship.gravity,
            seat: ship.seat,
            seat_is_free: true,
            awake: true,
            vigour: 1.0,
        }
    }

    #[test]
    fn standing_still_stays_exactly_still() {
        let ship = ShipLayout::starter();
        let mut body = CrewBody::at(ship.crew_starts[0]);
        for _ in 0..60 {
            step(&mut body, CrewInput::default(), &around(&ship), DT);
        }
        let settled = body;
        assert!(settled.on_deck);
        for _ in 0..600 {
            step(&mut body, CrewInput::default(), &around(&ship), DT);
            assert_eq!(body, settled);
        }
    }

    /// Wanders around at random for ten minutes and never ends up in a wall or outside.
    #[test]
    fn nobody_gets_into_or_through_the_hull() {
        let ship = ShipLayout::starter();
        let mut body = CrewBody::at(ship.crew_starts[0]);
        let mut state = 1u32;
        let mut input = CrewInput::default();
        let mut furthest = (body.position, body.position);
        for tick in 0..36_000 {
            if tick % 20 == 0 {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                input = CrewInput {
                    walk: Vec2::new((state >> 8 & 3) as f32 - 1.5, (state >> 10 & 7) as f32),
                    yaw: (state >> 13 & 1023) as f32 * 0.01,
                    run: state >> 24 & 1 == 0,
                    jump: state >> 25 & 3 == 0,
                    ..default()
                };
            }
            step(&mut body, input, &around(&ship), DT);
            assert!(body.fits(&ship.grid), "in a wall at {body:?}");
            furthest.0 = furthest.0.min(body.position);
            furthest.1 = furthest.1.max(body.position);
        }
        assert!(furthest.0.y >= CELL, "fell through the deck");
        let explored = furthest.1 - furthest.0;
        assert!(explored.x > 6.0 && explored.z > 6.0, "explored {explored}");
    }

    #[test]
    fn can_jump_onto_a_crate_but_not_walk_onto_it() {
        let mut grid = Grid::default();
        for cell in cells_between(IVec3::new(-4, 0, -12), IVec3::new(4, 0, 4)) {
            grid.set(cell, spessman_ship::grid::Block::Deck);
        }
        for cell in cells_between(IVec3::new(-4, 1, -12), IVec3::new(4, 1, -4)) {
            grid.set(cell, spessman_ship::grid::Block::Crate);
        }
        let around = Surroundings {
            grid: &grid,
            gravity: (Vec3::splat(-50.0), Vec3::splat(50.0)),
            seat: Vec3::splat(100.0),
            seat_is_free: true,
            awake: true,
            vigour: 1.0,
        };
        let forward = CrewInput {
            walk: Vec2::Y,
            ..default()
        };
        let mut body = CrewBody::at(Vec3::new(0.0, 0.5, 0.0));
        for _ in 0..90 {
            step(&mut body, forward, &around, DT);
        }
        assert!(body.position.y < 0.6);
        let jump = CrewInput {
            jump: true,
            ..forward
        };
        for _ in 0..40 {
            step(&mut body, jump, &around, DT);
        }
        for _ in 0..90 {
            step(&mut body, CrewInput::default(), &around, DT);
        }
        assert!((body.position.y - 1.0).abs() < 0.01, "{body:?}");
    }

    #[test]
    fn one_press_sits_and_the_next_stands() {
        let ship = ShipLayout::starter();
        let mut body = CrewBody::at(ship.seat + Vec3::Z);
        let press = CrewInput {
            interact: Some(Target::Seat),
            ..default()
        };
        for _ in 0..10 {
            step(&mut body, press, &around(&ship), DT);
            assert!(body.seated);
        }
        step(&mut body, CrewInput::default(), &around(&ship), DT);
        step(&mut body, press, &around(&ship), DT);
        assert!(!body.seated);
        assert!(body.fits(&ship.grid));

        let mut late = CrewBody::at(ship.seat + Vec3::Z);
        let taken = Surroundings {
            seat_is_free: false,
            ..around(&ship)
        };
        step(&mut late, press, &taken, DT);
        assert!(!late.seated);
    }

    #[test]
    fn passing_out_drops_you_and_frees_the_seat() {
        let ship = ShipLayout::starter();
        let mut body = CrewBody::at(ship.seat);
        body.seated = true;
        let out_cold = Surroundings {
            awake: false,
            ..around(&ship)
        };
        let run = CrewInput {
            walk: Vec2::Y,
            interact: Some(Target::Door(0)),
            ..default()
        };
        for _ in 0..60 {
            assert_eq!(step(&mut body, run, &out_cold, DT), None);
        }
        assert!(body.down && !body.seated);
        assert!(body.position.distance(ship.seat) < 0.1, "{body:?}");

        assert_eq!(
            step(&mut body, run, &around(&ship), DT),
            Some(Target::Door(0))
        );
        assert!(!body.down);
    }

    #[test]
    fn outside_the_ship_you_drift() {
        let ship = ShipLayout::starter();
        let mut body = CrewBody::at(ship.gravity.0 - 1.0);
        body.velocity = Vec3::new(0.0, -2.0, 0.5);
        let push = CrewInput {
            walk: Vec2::Y,
            jump: true,
            ..default()
        };
        for _ in 0..60 {
            step(&mut body, push, &around(&ship), DT);
        }
        assert_eq!(body.velocity, Vec3::new(0.0, -2.0, 0.5));
    }
}
