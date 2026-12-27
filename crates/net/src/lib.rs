//! Two or more players in one ship.
//!
//! The server owns the simulation ([`server`]). Each client predicts its own
//! crew member and draws everything else a moment in the past ([`client`]).
//! Crew positions are sent in the ship's own space, so the network never has to
//! agree on a crew member's place in the world while the ship is moving.

pub mod bot;
pub mod client;
mod life;
pub mod protocol;
pub mod save;
pub mod server;

use std::time::Duration;

/// Movement and physics steps per second.
pub const TICK_RATE: f64 = 60.0;

/// Port the server listens on unless told otherwise.
pub const DEFAULT_PORT: u16 = 5888;

/// Most players in one game.
pub const MAX_PLAYERS: usize = 8;

/// Changes whenever old clients can no longer talk to new servers.
pub(crate) const PROTOCOL_ID: u64 = 2;

/// Silence for this long means the other side is gone. Long enough to sit out
/// the pause while a slow computer prepares its graphics.
pub(crate) const TIMEOUT_SECONDS: i32 = 10;

/// There are no accounts yet, so anyone who can reach the port can join.
pub(crate) const PRIVATE_KEY: [u8; 32] = [0; 32];

pub fn tick_duration() -> Duration {
    Duration::from_secs_f64(1.0 / TICK_RATE)
}
