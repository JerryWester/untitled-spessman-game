//! The game: `spessman host`, `spessman join <address>` and friends.

mod aim;
mod camera;
mod controls;
mod crew_view;
mod cutaway;
mod devices;
mod hud;
mod ship_view;
mod sky;
mod storage;

use std::error::Error;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bevy::app::{ScheduleRunnerPlugin, TerminalCtrlCHandlerPlugin};
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use clap::{Args, Parser, Subcommand};
use spessman_net::DEFAULT_PORT;
use spessman_net::bot::{Bot, BotPlugin};
use spessman_net::client::{GameClientPlugin, join};
use spessman_net::save::{AutosavePlugin, SavedGame};
use spessman_net::server::{GameServerPlugin, StartFrom, listen};

#[derive(Parser)]
#[command(version, about = "Fly a ship with friends, and keep the air in it")]
struct Cli {
    #[command(subcommand)]
    mode: Option<Mode>,
}

#[derive(Subcommand)]
enum Mode {
    /// Start a game that others can join, and play in it (the default)
    Host {
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
        #[command(flatten)]
        world: WorldChoice,
        #[command(flatten)]
        player: PlayerChoice,
    },
    /// Join somebody else's game
    Join {
        /// Their address, such as 192.168.1.20 or 192.168.1.20:5888
        #[arg(value_parser = parse_address)]
        address: SocketAddr,
        #[command(flatten)]
        player: PlayerChoice,
    },
    /// Run a game without playing in it or opening a window
    Server {
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
        #[command(flatten)]
        world: WorldChoice,
    },
    /// Join as a scripted player without a window, for company while testing
    Bot {
        /// Address of the game to join
        #[arg(value_parser = parse_address, default_value = "127.0.0.1")]
        address: SocketAddr,
        /// Take the helm and fly hard, instead of walking laps
        #[arg(long)]
        pilot: bool,
    },
}

#[derive(Args)]
struct WorldChoice {
    /// Which saved world to carry on with. A new name starts a new world
    #[arg(long, value_name = "NAME", value_parser = storage::parse_name, default_value = "first")]
    world: String,
}

#[derive(Args)]
struct PlayerChoice {
    /// Who to play as, to run two copies of the game on one computer
    #[arg(long = "as", value_name = "NAME", value_parser = storage::parse_name, default_value = "me")]
    player: String,
}

fn main() -> Result<AppExit, Box<dyn Error>> {
    // Without a command, host. The defaults come from the same place either way.
    let mode = Cli::parse()
        .mode
        .or_else(|| Cli::parse_from(["spessman", "host"]).mode)
        .expect("host is a command");
    Ok(match mode {
        Mode::Host {
            port,
            world,
            player,
        } => {
            let account = storage::account(&player.player)?;
            // Hosting is a server on this machine that you also happen to join.
            let start = Start::read(port, &world.world)?;
            let stop = Arc::new(AtomicBool::new(false));
            let stopped = stop.clone();
            let server = std::thread::spawn(move || {
                let mut app = server(start);
                app.add_systems(Update, move |mut exit: MessageWriter<AppExit>| {
                    if stopped.load(Ordering::Relaxed) {
                        exit.write(AppExit::Success);
                    }
                });
                app.run()
            });
            let exit = play(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port), account);
            // It saves on its way out, so wait for it.
            stop.store(true, Ordering::Relaxed);
            server.join().map_err(|_| "the game server crashed")?;
            exit
        }
        Mode::Join { address, player } => play(address, storage::account(&player.player)?),
        Mode::Server { port, world } => {
            let mut app = server(Start::read(port, &world.world)?);
            app.add_plugins((LogPlugin::default(), TerminalCtrlCHandlerPlugin));
            info!("Listening on UDP port {port}");
            app.run()
        }
        Mode::Bot { address, pilot } => {
            let bot = if pilot { Bot::Pilot } else { Bot::Walker };
            let mut app = headless();
            app.add_plugins((LogPlugin::default(), GameClientPlugin, BotPlugin(bot)));
            connect(&mut app, address, rand::random());
            app.run()
        }
    })
}

fn play(address: SocketAddr, account: u64) -> AppExit {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Untitled Spessman Game".into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins(GameClientPlugin)
    .add_plugins((
        aim::AimPlugin,
        camera::CameraPlugin,
        controls::ControlsPlugin,
        cutaway::CutawayPlugin,
        ship_view::ShipViewPlugin,
        crew_view::CrewViewPlugin,
        devices::DevicesPlugin,
        sky::SkyPlugin,
        hud::HudPlugin,
    ));
    connect(&mut app, address, account);
    app.run()
}

/// What a server needs to know before it starts.
struct Start {
    port: u16,
    save_file: PathBuf,
    save: Option<SavedGame>,
}

impl Start {
    /// Reads the save first, so that a bad one is reported before a window opens
    /// and is never overwritten.
    fn read(port: u16, world: &str) -> Result<Self, Box<dyn Error>> {
        let save_file = storage::world_path(world)?;
        let save = SavedGame::read(&save_file)?;
        Ok(Self {
            port,
            save_file,
            save,
        })
    }
}

fn server(start: Start) -> App {
    let mut app = headless();
    if let Some(save) = start.save {
        app.insert_resource(StartFrom(save));
    }
    app.add_plugins((GameServerPlugin, AutosavePlugin(start.save_file)));
    app.add_systems(PostStartup, move |world: &mut World| {
        listen(world, start.port)
    });
    app
}

fn connect(app: &mut App, address: SocketAddr, account: u64) {
    app.add_systems(PostStartup, move |world: &mut World| {
        join(world, address, account)
    });
}

/// An app with no window that wakes up often enough never to be late for a tick.
fn headless() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(4))),
        StatesPlugin,
        TransformPlugin,
    ));
    app
}

/// Accepts an address or a host name, with or without a port.
fn parse_address(text: &str) -> Result<SocketAddr, String> {
    if let Ok(ip) = text.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, DEFAULT_PORT));
    }
    text.to_socket_addrs()
        .or_else(|_| (text, DEFAULT_PORT).to_socket_addrs())
        .map_err(|error| format!("can't find that address: {error}"))?
        // The client listens on IPv4.
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| "no IPv4 address found".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_get_the_default_port_only_when_they_have_none() {
        let parsed = |text| parse_address(text).unwrap().to_string();
        assert_eq!(parsed("10.0.0.7"), "10.0.0.7:5888");
        assert_eq!(parsed("10.0.0.7:99"), "10.0.0.7:99");
        assert_eq!(parsed("localhost"), "127.0.0.1:5888");
        assert!(parse_address("not an address").is_err());
    }

    #[test]
    fn command_line_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
