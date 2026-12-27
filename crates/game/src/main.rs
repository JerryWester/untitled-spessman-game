//! The game: `spessman host`, `spessman join <address>` and friends.

mod camera;
mod controls;
mod crew_view;
mod cutaway;
mod hud;
mod ship_view;
mod sky;

use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use clap::{Parser, Subcommand};
use spessman_net::DEFAULT_PORT;
use spessman_net::bot::{Bot, BotPlugin};
use spessman_net::client::{GameClientPlugin, join};
use spessman_net::server::{GameServerPlugin, listen};

#[derive(Parser)]
#[command(version, about = "Walk around inside a moving ship, with company")]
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
    },
    /// Join somebody else's game
    Join {
        /// Their address, such as 192.168.1.20 or 192.168.1.20:5888
        #[arg(value_parser = parse_address)]
        address: SocketAddr,
    },
    /// Run a game without playing in it or opening a window
    Server {
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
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

fn main() -> AppExit {
    let mode = Cli::parse()
        .mode
        .unwrap_or(Mode::Host { port: DEFAULT_PORT });
    match mode {
        Mode::Host { port } => {
            // Hosting is a server on this machine that you also happen to join.
            std::thread::spawn(move || server(port).run());
            play(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port))
        }
        Mode::Join { address } => play(address),
        Mode::Server { port } => {
            let mut app = server(port);
            app.add_plugins(LogPlugin::default());
            info!("Listening on UDP port {port}");
            app.run()
        }
        Mode::Bot { address, pilot } => {
            let bot = if pilot { Bot::Pilot } else { Bot::Walker };
            let mut app = headless();
            app.add_plugins((LogPlugin::default(), GameClientPlugin, BotPlugin(bot)));
            connect(&mut app, address);
            app.run()
        }
    }
}

fn play(address: SocketAddr) -> AppExit {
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
        camera::CameraPlugin,
        controls::ControlsPlugin,
        cutaway::CutawayPlugin,
        ship_view::ShipViewPlugin,
        crew_view::CrewViewPlugin,
        sky::SkyPlugin,
        hud::HudPlugin,
    ));
    connect(&mut app, address);
    app.run()
}

fn server(port: u16) -> App {
    let mut app = headless();
    app.add_plugins(GameServerPlugin);
    app.add_systems(PostStartup, move |world: &mut World| listen(world, port));
    app
}

fn connect(app: &mut App, address: SocketAddr) {
    app.add_systems(PostStartup, move |world: &mut World| join(world, address));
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
