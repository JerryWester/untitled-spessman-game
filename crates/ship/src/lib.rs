//! Ships as data.
//!
//! Hull blocks live in compact arrays ([`grid`]), not as entities. Each ship is
//! its own small world: +X is starboard, +Y is up and -Z is forward, and the
//! crew's positions are measured in that frame.

pub mod air;
pub mod flight;
pub mod grid;
pub mod hull;
pub mod layout;
pub mod physics;
pub mod space;
pub mod vents;
