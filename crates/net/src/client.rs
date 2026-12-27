//! Joining a game. Works with or without a window.

use std::net::{Ipv4Addr, SocketAddr};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use lightyear::frame_interpolation::FrameInterpolationSystems;
use lightyear::netcode::NetcodeClient;
use lightyear::netcode::client_plugin::NetcodeConfig;
use lightyear::prelude::client::input::InputSystems;
use lightyear::prelude::client::*;
use lightyear::prelude::input::native::{ActionState, InputMarker};
use lightyear::prelude::*;
use spessman_crew::{Surroundings, step};
use spessman_ship::hull::Hull;
use spessman_ship::layout::ShipLayout;

use crate::protocol::*;
use crate::{PRIVATE_KEY, PROTOCOL_ID, TIMEOUT_SECONDS, tick_duration};

/// How far in the past other people and the ship are drawn, in server updates.
///
/// Several updates in a row can be lost or late and there is still a later one
/// to move towards.
/// Less than this and crewmates visibly stop and jump on a poor connection.
const UPDATES_IN_HAND: f32 = 6.0;

/// What the local player is asking for. Whoever reads the keyboard writes here.
#[derive(Resource, Clone, Copy, Debug, Default, Deref, DerefMut)]
pub struct LocalInput(pub PlayerInput);

/// Set in `FixedPreUpdate` where [`LocalInput`] is read for the coming tick.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SendInput;

/// Set in `PostUpdate` where the frame's [`CrewState`] and [`ShipPose`] are ready
/// to draw: between ticks, and with any correction eased in.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DrawSystems;

/// How joining the game is going.
#[derive(SystemParam)]
pub struct ConnectionState<'w, 's> {
    lost: Query<'w, 's, (), (With<Client>, With<Disconnected>)>,
}

impl ConnectionState<'_, '_> {
    /// Whether the server never answered, turned us away or went quiet.
    pub fn failed(&self) -> bool {
        !self.lost.is_empty()
    }
}

/// Marks the crew member that this client controls.
pub type LocalCrew = (With<CrewState>, With<Controlled>);

/// Receives the game world and predicts the local player. Call [`join`] to connect.
pub struct GameClientPlugin;

impl Plugin for GameClientPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ClientPlugins {
            tick_duration: tick_duration(),
        })
        .add_plugins(ProtocolPlugin)
        .init_resource::<LocalInput>()
        .insert_resource(PredictionManager::default())
        .insert_resource(
            InputTimelineConfig::default().with_input_delay(InputDelayConfig::no_input_delay()),
        )
        .insert_resource(InterpolationConfig::default().with_send_interval_ratio(UPDATES_IN_HAND))
        .add_observer(take_control)
        .add_systems(
            FixedPreUpdate,
            send_input
                .in_set(InputSystems::WriteClientInputs)
                .in_set(SendInput),
        )
        .add_systems(FixedUpdate, predict_own_crew)
        .configure_sets(
            PostUpdate,
            DrawSystems
                .after(FrameInterpolationSystems::Interpolate)
                .after(RollbackSystems::VisualCorrection),
        );
    }
}

/// Connects to a server over UDP. The server knows the player by `account`, and gives
/// them back the body they had last time.
pub fn join(world: &mut World, server: SocketAddr, account: u64) -> Result {
    let client = world
        .spawn((
            netcode_client(server, account)?,
            LocalAddr(SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
            PeerAddr(server),
            UdpIo::default(),
            client_link(None),
        ))
        .id();
    world.trigger(Connect { entity: client });
    Ok(())
}

/// Identifies this client to the server, over whatever carries the packets.
pub fn netcode_client(server: SocketAddr, client_id: u64) -> Result<NetcodeClient> {
    let auth = Authentication::Manual {
        server_addr: server,
        client_id,
        private_key: PRIVATE_KEY,
        protocol_id: PROTOCOL_ID,
    };
    let config = NetcodeConfig {
        token_expire_secs: -1,
        client_timeout_secs: TIMEOUT_SECONDS,
        ..default()
    };
    Ok(NetcodeClient::new(auth, config)?)
}

/// The rest of what a connection needs. `conditioner` imitates a worse network.
pub fn client_link(conditioner: Option<RecvLinkConditioner>) -> impl Bundle {
    (
        Name::from("Client"),
        Client,
        ReplicationReceiver,
        Link::default().with_conditioner(conditioner),
    )
}

fn take_control(
    controlled: On<Add<Controlled>>,
    crew: Query<(), With<CrewState>>,
    mut commands: Commands,
) {
    if crew.contains(controlled.entity) {
        commands
            .entity(controlled.entity)
            .insert(InputMarker::<PlayerInput>::default());
    }
}

fn send_input(
    input: Res<LocalInput>,
    mut crew: Query<&mut ActionState<PlayerInput>, With<InputMarker<PlayerInput>>>,
) {
    for mut action in &mut crew {
        action.0 = input.0;
    }
}

/// Runs the same step as the server, without waiting for its answer.
fn predict_own_crew(
    time: Res<Time>,
    layout: Res<ShipLayout>,
    hull: Res<Hull>,
    helms: Query<&Helm>,
    mut crew: Query<
        (
            &PlayerNumber,
            &Aboard,
            &mut CrewState,
            &ActionState<PlayerInput>,
            Option<&Vitals>,
        ),
        With<Predicted>,
    >,
) {
    for (number, aboard, mut state, input, vitals) in &mut crew {
        let pilot = helms.get(aboard.0).ok().and_then(|helm| helm.pilot);
        let around = Surroundings {
            grid: &hull,
            gravity: layout.gravity,
            seat: layout.seat,
            seat_is_free: pilot.is_none_or(|p| p == *number),
            awake: vitals.is_none_or(|v| v.awake),
            vigour: vitals.map_or(1.0, Vitals::vigour),
        };
        step(&mut state.0, input.0.crew, &around, time.delta_secs());
    }
}
