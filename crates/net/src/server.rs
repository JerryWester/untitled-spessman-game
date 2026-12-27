//! The authoritative simulation. It runs without a window or a graphics card.

use std::net::{Ipv4Addr, SocketAddr};

use bevy::prelude::*;
use lightyear::connection::client::Connected;
use lightyear::netcode::NetcodeServer;
use lightyear::prelude::input::native::ActionState;
use lightyear::prelude::server::*;
use lightyear::prelude::*;
use spessman_crew::{CrewBody, Surroundings, Target, step};
use spessman_ship::hull::Hull;
use spessman_ship::layout::ShipLayout;
use spessman_ship::physics::{
    AngularVelocity, Controls, LinearVelocity, Physics, PhysicsSystems, PhysicsTime, Position,
    Rotation, ShipPhysicsPlugin, ship_body, steer_ships,
};

use crate::life::{Clock, LifePlugin, LifeSystems, ship_life, spawn_devices};
use crate::protocol::*;
use crate::save::{Absent, Account, Person, SavedGame, remember_leaver};
use crate::{MAX_PLAYERS, PRIVATE_KEY, PROTOCOL_ID, TIMEOUT_SECONDS, tick_duration};

/// Runs the game world. Call [`listen`] to let players in.
///
/// Insert a [`StartFrom`] first to carry on from a save.
pub struct GameServerPlugin;

/// The save that the server starts from.
#[derive(Resource)]
pub struct StartFrom(pub SavedGame);

/// What a crew member started using this tick.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct Used {
    pub by: Entity,
    pub what: Target,
}

/// Run condition: the world stands still while nobody is playing.
pub(crate) fn somebody_is_playing(crew: Query<(), With<CrewState>>) -> bool {
    !crew.is_empty()
}

impl Plugin for GameServerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ServerPlugins {
            tick_duration: tick_duration(),
        })
        .add_plugins((ProtocolPlugin, ShipPhysicsPlugin, LifePlugin))
        .init_resource::<Absent>()
        .add_message::<Used>()
        .insert_resource(ReplicationMetadata::new(tick_duration()))
        .add_observer(send_updates_to_new_link)
        .add_observer(welcome_player)
        .add_observer(remember_leaver)
        .add_systems(Startup, launch_ship)
        .configure_sets(
            FixedUpdate,
            LifeSystems.after(move_crew).before(take_the_helm),
        )
        .add_systems(FixedPreUpdate, pause_when_empty)
        .add_systems(
            FixedUpdate,
            (move_crew, take_the_helm).chain().before(steer_ships),
        )
        .add_systems(
            FixedPostUpdate,
            publish_ship_pose.after(PhysicsSystems::Last),
        );
    }
}

/// Opens a UDP port for players to join on.
pub fn listen(world: &mut World, port: u16) {
    let server = world
        .spawn((
            Name::from("Server"),
            netcode_server(),
            LocalAddr(SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), port)),
            ServerUdpIo,
        ))
        .id();
    world.trigger(Start { entity: server });
}

/// Handles who is connected, over whatever carries the packets.
pub fn netcode_server() -> NetcodeServer {
    NetcodeServer::new(NetcodeConfig {
        max_clients: MAX_PLAYERS,
        protocol_id: PROTOCOL_ID,
        private_key: PRIVATE_KEY,
        client_timeout_secs: TIMEOUT_SECONDS,
        // The address players dial depends on their network, so it can't be checked here.
        server_addr_check: false,
        ..default()
    })
}

/// Server-only memory of the pilot's controls.
#[derive(Component, Default)]
struct HelmMemory {
    hold_was_pressed: bool,
}

fn launch_ship(world: &mut World) {
    let saved = world.remove_resource::<StartFrom>();
    let layout = world.resource::<ShipLayout>().clone();
    let SavedGame {
        ticks,
        ship,
        people,
        ..
    } = saved.map_or_else(default, |StartFrom(game)| game);
    world.insert_resource(Absent(people));
    world.insert_resource(Clock(ticks));

    let mut commands = world.commands();
    spawn_devices(&mut commands, &layout, &ship);
    commands.spawn((
        Name::from("Ship"),
        ship_body(&ship.damage.apply_to(&layout)),
        Position(ship.position),
        Rotation(ship.rotation),
        LinearVelocity(ship.velocity),
        AngularVelocity(ship.spin),
        Controls(ship.held_course.unwrap_or_default()),
        ShipPose {
            position: ship.position,
            rotation: ship.rotation,
            velocity: ship.velocity,
        },
        Helm {
            pilot: None,
            holding_course: ship.held_course.is_some(),
        },
        HelmMemory::default(),
        ship_life(&layout, ship),
        Replicate::to_clients(NetworkTarget::All),
        InterpolationTarget::to_clients(NetworkTarget::All),
    ));
    world.flush();
}

fn pause_when_empty(crew: Query<(), With<CrewState>>, mut physics: ResMut<Time<Physics>>) {
    if crew.is_empty() {
        physics.pause();
    } else if physics.is_paused() {
        physics.unpause();
    }
}

fn send_updates_to_new_link(link: On<Add<LinkOf>>, mut commands: Commands) {
    commands.entity(link.entity).insert(ReplicationSender);
}

fn welcome_player(
    connected: On<Add<Connected>>,
    clients: Query<&RemoteId, With<ClientOf>>,
    ship: Single<Entity, With<Helm>>,
    players: Query<&PlayerNumber>,
    layout: Res<ShipLayout>,
    hull: Res<Hull>,
    mut absent: ResMut<Absent>,
    mut commands: Commands,
) {
    let Ok(&RemoteId(peer)) = clients.get(connected.entity) else {
        return;
    };
    let Some(number) = (0..MAX_PLAYERS as u8).find(|n| !players.iter().any(|p| p.0 == *n)) else {
        warn!("{peer:?} connected, but the crew is full");
        return;
    };
    info!("{peer:?} joined as player {}", number + 1);

    let account = Account(peer.to_bits());
    let mut person = absent.0.remove(&account.0).unwrap_or_else(|| {
        let start = layout.crew_starts[usize::from(number) % layout.crew_starts.len()];
        Person::healthy(CrewBody::at(start))
    });
    // A door may have shut where they were, or somebody else may be in the seat.
    person.body.seated = false;
    if !person.body.fits(&hull) {
        person.body = CrewBody::at(layout.crew_starts[0]);
    }

    let crew = commands
        .spawn((
            Name::from(format!("Player {}", number + 1)),
            PlayerNumber(number),
            Aboard(*ship),
            account,
            CrewState(person.body),
            ActionState::<PlayerInput>::default(),
            Replicate::to_clients(NetworkTarget::All),
            PredictionTarget::to_clients(NetworkTarget::Single(peer)),
            InterpolationTarget::to_clients(NetworkTarget::AllExceptSingle(peer)),
            // Leaving the game takes the crew member with you. `Absent` remembers them.
            ControlledBy {
                owner: connected.entity,
                lifetime: Lifetime::SessionBased,
            },
        ))
        .id();
    person.inhabit(crew, &mut commands);
}

fn move_crew(
    time: Res<Time>,
    layout: Res<ShipLayout>,
    hull: Res<Hull>,
    mut crew: Query<(
        Entity,
        &PlayerNumber,
        &mut CrewState,
        &ActionState<PlayerInput>,
        &Vitals,
    )>,
    mut used: MessageWriter<Used>,
) {
    let mut pilot = crew
        .iter()
        .find(|(_, _, state, ..)| state.seated)
        .map(|(_, number, ..)| *number);
    for (entity, &number, mut state, input, vitals) in &mut crew {
        let around = Surroundings {
            grid: &hull,
            gravity: layout.gravity,
            seat: layout.seat,
            seat_is_free: pilot.is_none(),
            awake: vitals.awake,
            vigour: vitals.vigour(),
        };
        let what = step(&mut state.0, input.0.crew, &around, time.delta_secs());
        used.write_batch(what.map(|what| Used { by: entity, what }));
        // Two people can reach for the seat in the same tick. The first one gets it.
        if state.seated {
            pilot = Some(number);
        } else if pilot == Some(number) {
            pilot = None;
        }
    }
}

fn take_the_helm(
    mut ships: Query<(Entity, &mut Helm, &mut HelmMemory, &mut Controls)>,
    crew: Query<(
        &PlayerNumber,
        &Aboard,
        &CrewState,
        &ActionState<PlayerInput>,
    )>,
) {
    for (ship, mut helm, mut memory, mut controls) in &mut ships {
        let pilot = crew
            .iter()
            .find(|(_, aboard, state, _)| aboard.0 == ship && state.seated);
        let input = pilot.map(|(.., input)| input.0).unwrap_or_default();

        let mut now = Helm {
            pilot: pilot.map(|(number, ..)| *number),
            ..*helm
        };
        if input.hold_course && !memory.hold_was_pressed {
            now.holding_course = !now.holding_course;
        }
        memory.hold_was_pressed = input.hold_course;

        if !now.holding_course {
            controls.0 = input.flight.sanitised();
        }
        helm.set_if_neq(now);
    }
}

fn publish_ship_pose(mut ships: Query<(&Position, &Rotation, &LinearVelocity, &mut ShipPose)>) {
    for (position, rotation, velocity, mut pose) in &mut ships {
        pose.set_if_neq(ShipPose {
            position: position.0,
            rotation: rotation.0,
            velocity: velocity.0,
        });
    }
}
