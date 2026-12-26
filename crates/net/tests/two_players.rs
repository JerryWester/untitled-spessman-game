//! Milestone 0: two people walk around inside a ship while it turns and
//! accelerates, with no jitter.
//!
//! Runs the real server and real clients in one process. The clock is stepped
//! by hand and the packets go through a pretend bad connection. What each
//! player would see is measured on every frame they would draw.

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
use spessman_crew::WALK_SPEED;
use spessman_net::bot::{Bot, BotPlugin, manoeuvre};
use spessman_net::client::{GameClientPlugin, LocalCrew, client_link, netcode_client};
use spessman_net::protocol::{CrewState, Helm, PlayerNumber, ShipPose};
use spessman_net::server::{GameServerPlugin, netcode_server};
use spessman_ship::flight::MAX_TURN;
use spessman_ship::physics::{Controls, steer_ships};

/// Drawn frames per second. Not a multiple of the tick rate, as on most screens.
const FRAME_RATE: f64 = 144.0;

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

struct Game {
    server: App,
    server_entity: Entity,
    clients: Vec<App>,
    now: Instant,
    _turn: MutexGuard<'static, ()>,
}

impl Game {
    fn new(bots: &[Bot]) -> Self {
        let turn = CLOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();

        let mut server = headless_app();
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

    fn start(&mut self) {
        start(&mut self.server, self.now);
        self.server.world_mut().trigger(Start {
            entity: self.server_entity,
        });
    }

    fn frame(&mut self) {
        let step = Duration::from_secs_f64(1.0 / FRAME_RATE);
        self.now += step;
        MockClock::advance(step);
        for app in self.clients.iter_mut().chain([&mut self.server]) {
            app.insert_resource(TimeUpdateStrategy::ManualInstant(self.now));
            app.update();
        }
    }

    fn run(&mut self, seconds: f64) {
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

fn crew_seen_by(client: &mut App) -> Vec<(u8, CrewState)> {
    let mut query = client.world_mut().query::<(&PlayerNumber, &CrewState)>();
    let mut seen: Vec<_> = query
        .iter(client.world())
        .map(|(number, state)| (number.0, *state))
        .collect();
    seen.sort_by_key(|(number, _)| *number);
    seen
}

fn ship_seen_by(client: &mut App) -> ShipPose {
    let mut query = client.world_mut().query::<&ShipPose>();
    *query.single(client.world()).expect("one ship")
}

/// What one player saw move, frame by frame.
#[derive(Default)]
struct Film {
    crew: [Vec<Vec3>; 2],
    ship: Vec<ShipPose>,
}

#[test]
fn walking_is_steady_while_the_ship_turns_and_accelerates() {
    let mut game = Game::new(&[Bot::Walker, Bot::Walker]);
    game.server.add_systems(
        FixedUpdate,
        (|time: Res<Time>, mut ship: Single<&mut Controls>| {
            ship.0 = manoeuvre(time.elapsed_secs());
        })
        .before(steer_ships),
    );
    // The helm lets go of the controls every tick unless the course is held.
    game.server
        .add_systems(PostStartup, |mut helm: Single<&mut Helm>| {
            helm.holding_course = true
        });
    game.start();
    game.run(5.0);

    let mut films = [Film::default(), Film::default()];
    for _ in 0..(20.0 * FRAME_RATE) as usize {
        game.frame();
        for (client, film) in game.clients.iter_mut().zip(&mut films) {
            let crew = crew_seen_by(client);
            assert_eq!(crew.len(), 2, "both players are in the ship");
            for (track, (_, state)) in film.crew.iter_mut().zip(crew) {
                track.push(state.position);
            }
            film.ship.push(ship_seen_by(client));
        }
    }

    for (viewer, film) in films.iter().enumerate() {
        for (walker, track) in film.crew.iter().enumerate() {
            let who = if viewer == walker { "self" } else { "crewmate" };
            check_walk(track, &format!("player {viewer} watching {who}"));
        }
        check_flight(&film.ship);
    }
}

/// Steady walking means every frame moves you as far as the last one did. The
/// only exceptions are the corners of the lap.
fn check_walk(track: &[Vec3], what: &str) {
    let dt = (1.0 / FRAME_RATE) as f32;
    let velocities: Vec<Vec3> = track.windows(2).map(|w| (w[1] - w[0]) / dt).collect();

    let mut straight = 0;
    let mut worst = 0.0f32;
    let window = (0.15 * FRAME_RATE) as usize;
    for i in window..velocities.len() - window {
        let before = (track[i] - track[i - window]).normalize_or_zero();
        let after = (track[i + window] - track[i]).normalize_or_zero();
        let speed = velocities[i].length();
        assert!(
            speed < WALK_SPEED * 1.25,
            "{what}: jumped at {speed} m/s on frame {i}: {:?}",
            velocities[i - 12..i + 12]
                .iter()
                .map(|v| v.length())
                .collect::<Vec<_>>()
        );
        if before.dot(after) > 0.9999 {
            straight += 1;
            worst = worst.max((velocities[i] - before * WALK_SPEED).length());
        }
    }
    println!("{what}: {straight} straight frames, worst error {worst:.3} m/s");
    assert!(
        straight * 2 > velocities.len(),
        "{what}: only {straight} of {} frames were steady",
        velocities.len()
    );
    // At 144 frames a second, 0.35 m/s is a slip of 2.4 mm.
    assert!(worst < 0.35, "{what}: speed was off by {worst} m/s");
}

/// The world outside must glide past too, and the ship must really be flying.
fn check_flight(poses: &[ShipPose]) {
    let dt = (1.0 / FRAME_RATE) as f32;
    let mut turned = 0.0;
    let mut fastest = 0.0f32;
    let mut speed_change = 0.0f32;
    let mut last_turn_rate: Option<f32> = None;
    let mut worst_turn_change = 0.0f32;
    for pair in poses.windows(2) {
        let moved = (pair[1].position - pair[0].position).as_vec3() / dt;
        let error = moved.distance((pair[0].velocity + pair[1].velocity) / 2.0);
        // Timelines speed up or slow down by a few percent to stay in step.
        assert!(
            error < 0.5 + moved.length() * 0.08,
            "the ship jumped: moved at {moved}, should be {}",
            pair[1].velocity
        );
        fastest = fastest.max(moved.length());
        speed_change = speed_change.max(pair[0].velocity.distance(poses[0].velocity));

        let rate = pair[0].rotation.angle_between(pair[1].rotation) / dt;
        turned += rate * dt;
        if let Some(last) = last_turn_rate.replace(rate) {
            worst_turn_change = worst_turn_change.max((rate - last).abs());
        }
    }
    println!(
        "ship: turned {turned:.1} rad, up to {fastest:.0} m/s, \
         velocity changed by {speed_change:.0} m/s, turn rate steps {worst_turn_change:.3} rad/s"
    );
    assert!(turned > std::f32::consts::TAU, "only turned {turned} rad");
    assert!(
        speed_change > 50.0,
        "velocity only changed by {speed_change}"
    );
    assert!(
        worst_turn_change < MAX_TURN * 0.15,
        "the turn stuttered by {worst_turn_change} rad/s"
    );
}

#[test]
fn one_flies_while_the_other_walks() {
    let mut game = Game::new(&[Bot::Pilot, Bot::Walker]);
    game.start();
    game.run(15.0);

    let ship = ship_seen_by(&mut game.clients[1]);
    assert!(ship.velocity.length() > 5.0, "{ship:?}");

    for client in &mut game.clients {
        let mut helms = client.world_mut().query::<&Helm>();
        let pilot = helms.single(client.world()).unwrap().pilot;
        let mut crew = client.world_mut().query::<(&PlayerNumber, &CrewState)>();
        let seated: Vec<_> = crew
            .iter(client.world())
            .filter(|(_, state)| state.seated)
            .map(|(number, _)| *number)
            .collect();
        assert_eq!(seated.len(), 1);
        assert_eq!(pilot, Some(seated[0]));
    }
    let own = |client: &mut App| {
        let mut own = client.world_mut().query_filtered::<&CrewState, LocalCrew>();
        *own.single(client.world()).unwrap()
    };
    assert!(own(&mut game.clients[0]).seated);
    assert!(!own(&mut game.clients[1]).seated);
}
