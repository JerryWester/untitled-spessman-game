//! The authoritative simulation. It runs without a window or a graphics card.

use std::net::{Ipv4Addr, SocketAddr};

use bevy::prelude::*;
use lightyear::connection::client::Connected;
use lightyear::netcode::NetcodeServer;
use lightyear::prelude::input::native::ActionState;
use lightyear::prelude::server::*;
use lightyear::prelude::*;
use spessman_crew::{CrewBody, Surroundings, step};
use spessman_ship::layout::ShipLayout;
use spessman_ship::physics::{
    Controls, LinearVelocity, PhysicsSystems, Position, Rotation, ShipPhysicsPlugin, ship_body,
    steer_ships,
};

use crate::protocol::*;
use crate::{MAX_PLAYERS, PRIVATE_KEY, PROTOCOL_ID, TIMEOUT_SECONDS, tick_duration};

/// Runs the game world. Call [`listen`] to let players in.
pub struct GameServerPlugin;

impl Plugin for GameServerPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ServerPlugins {
            tick_duration: tick_duration(),
        })
        .add_plugins((ProtocolPlugin, ShipPhysicsPlugin))
        .insert_resource(ReplicationMetadata::new(tick_duration()))
        .add_observer(send_updates_to_new_link)
        .add_observer(welcome_player)
        .add_systems(Startup, launch_ship)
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

fn launch_ship(mut commands: Commands, layout: Res<ShipLayout>) {
    commands.spawn((
        Name::from("Ship"),
        ship_body(&layout),
        Position::default(),
        ShipPose::default(),
        Helm::default(),
        HelmMemory::default(),
        Replicate::to_clients(NetworkTarget::All),
        InterpolationTarget::to_clients(NetworkTarget::All),
    ));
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

    let start = layout.crew_starts[usize::from(number) % layout.crew_starts.len()];
    commands.spawn((
        Name::from(format!("Player {}", number + 1)),
        PlayerNumber(number),
        Aboard(*ship),
        CrewState(CrewBody::at(start)),
        ActionState::<PlayerInput>::default(),
        Replicate::to_clients(NetworkTarget::All),
        PredictionTarget::to_clients(NetworkTarget::Single(peer)),
        InterpolationTarget::to_clients(NetworkTarget::AllExceptSingle(peer)),
        // Leaving the game takes the crew member with you, until there are saves.
        ControlledBy {
            owner: connected.entity,
            lifetime: Lifetime::SessionBased,
        },
    ));
}

fn move_crew(
    time: Res<Time>,
    layout: Res<ShipLayout>,
    mut crew: Query<(&PlayerNumber, &mut CrewState, &ActionState<PlayerInput>)>,
) {
    let mut pilot = crew.iter().find(|(_, c, _)| c.seated).map(|(n, ..)| *n);
    for (&number, mut state, input) in &mut crew {
        let around = Surroundings {
            grid: &layout.grid,
            seat: layout.seat,
            seat_is_free: pilot.is_none(),
        };
        step(&mut state.0, input.0.crew, &around, time.delta_secs());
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
