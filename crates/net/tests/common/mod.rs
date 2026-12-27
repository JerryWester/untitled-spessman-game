//! A real server and real clients in one process.
//!
//! The clock is stepped by hand and the packets go through a pretend bad
//! connection, so a test can play for minutes in seconds.

// Each test file uses a different part of this.
#![allow(dead_code)]

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use bevy::app::PluginsState;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use lightyear::crossbeam::CrossbeamIo;
use lightyear::prelude::server::{NetcodeServer, Start};
use lightyear::prelude::*;
use mock_instant::global::MockClock;
use spessman_net::TICK_RATE;
use spessman_net::bot::{Bot, BotPlugin};
use spessman_net::client::{GameClientPlugin, client_link, netcode_client};
use spessman_net::save::SavedGame;
use spessman_net::server::{GameServerPlugin, StartFrom, netcode_server};

/// Drawn frames per second. Not a multiple of the tick rate, as on most screens.
pub const FRAME_RATE: f64 = 144.0;

/// One way. A round trip is 100 ms with up to 20 ms of variation, and one packet
/// in fifty is lost.
fn bad_connection() -> RecvLinkConditioner {
    RecvLinkConditioner::new(
        LinkConditionerConfig::default()
            .with_incoming_latency(Duration::from_millis(50))
            .with_incoming_jitter(Duration::from_millis(5))
            .with_fixed_loss(0.02),
    )
}

/// The pretend clock is shared by the whole process, so tests take turns.
static CLOCK: Mutex<()> = Mutex::new(());

pub struct Game {
    pub server: App,
    server_entity: Entity,
    pub clients: Vec<App>,
    now: Instant,
    _turn: MutexGuard<'static, ()>,
}

impl Game {
    pub fn new(bots: &[Bot]) -> Self {
        Self::load(bots, None)
    }

    /// Carries on from a save. The first bot has account 1, the next has 2 and so on.
    pub fn load(bots: &[Bot], save: Option<SavedGame>) -> Self {
        let turn = CLOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();

        let mut server = headless_app();
        if let Some(save) = save {
            server.insert_resource(StartFrom(save));
        }
        server.add_plugins(GameServerPlugin);
        let server_entity = server.world_mut().spawn(netcode_server()).id();
        assert!(server.world().get::<NetcodeServer>(server_entity).is_some());

        let mut clients = Vec::new();
        for (i, &bot) in bots.iter().enumerate() {
            let (client_io, server_io) = CrossbeamIo::new_pair();
            let address = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 1000 + i as u16);
            server.world_mut().spawn((
                LinkOf {
                    endpoint: server_entity,
                },
                Link::default().with_conditioner(Some(bad_connection())),
                PeerAddr(address),
                Linked,
                server_io,
            ));

            let mut client = headless_app();
            client.add_plugins((GameClientPlugin, BotPlugin(bot)));
            start(&mut client, now);
            let link = client
                .world_mut()
                .spawn((
                    netcode_client(address, i as u64 + 1).unwrap(),
                    client_link(Some(bad_connection())),
                    client_io,
                ))
                .id();
            client.world_mut().trigger(Connect { entity: link });
            clients.push(client);
        }

        Self {
            server,
            server_entity,
            clients,
            now,
            _turn: turn,
        }
    }

    pub fn start(&mut self) {
        start(&mut self.server, self.now);
        self.server.world_mut().trigger(Start {
            entity: self.server_entity,
        });
    }

    pub fn frame(&mut self) {
        self.advance(Duration::from_secs_f64(1.0 / FRAME_RATE));
    }

    fn advance(&mut self, step: Duration) {
        self.now += step;
        MockClock::advance(step);
        for app in self.clients.iter_mut().chain([&mut self.server]) {
            app.insert_resource(TimeUpdateStrategy::ManualInstant(self.now));
            app.update();
        }
    }

    /// Like `run`, but with only one frame for each step of the simulation. For long waits.
    pub fn skip(&mut self, seconds: f64) {
        for _ in 0..(seconds * TICK_RATE) as usize {
            self.advance(Duration::from_secs_f64(1.0 / TICK_RATE));
        }
    }

    pub fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * FRAME_RATE) as usize {
            self.frame();
        }
    }
}

fn headless_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, TransformPlugin));
    app
}

fn start(app: &mut App, now: Instant) {
    while app.plugins_state() == PluginsState::Adding {
        std::thread::yield_now();
    }
    app.finish();
    app.cleanup();
    app.world_mut()
        .resource_mut::<Time<Real>>()
        .update_with_instant(now);
}
