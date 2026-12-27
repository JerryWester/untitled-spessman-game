# Untitled Spessman Game

A third-person 3D space survival game, built in Rust with Bevy. It is at its second milestone: you and up to seven others live in a ship that holds real air. Hit an asteroid and the air rushes out of the hole, whoever is in that room suffocates, and a closed door saves everybody else.

## Playing it

You need [Rust](https://rustup.rs). On Linux you also need [Bevy's system packages](https://github.com/bevyengine/bevy/blob/main/docs/linux_dependencies.md). The first build takes several minutes.

```sh
cargo run --release                         # host a game and play in it
cargo run --release -- join 192.168.1.20    # join somebody else's
cargo run --release -- bot                  # add a scripted player who walks around
cargo run --release -- bot --pilot          # add one who takes the helm and flies hard
cargo run --release -- server               # run a game without a window
cargo run --release -- host --world second  # start or carry on with another world
```

The game saves once a minute, whenever somebody leaves and when the host quits, and it carries on from there next time. The world stands still while nobody is playing. Saves are in `untitled-spessman-game` in your data folder: `%APPDATA%` on Windows, `~/.local/share` on Linux and `~/Library/Application Support` on a Mac.

Servers know you by a number in the same folder, and give you your old body back. To run two copies on one computer, give the second one another name with `join 127.0.0.1 --as somebody`.

The host needs UDP port 5888 open for others to join. There are no accounts or passwords yet, so anyone who can reach that port can join.

| Where | Keys |
| --- | --- |
| Camera | Right-drag to look, scroll to zoom. Scroll all the way in for first person, and hold Alt there to free the mouse |
| On foot | WASD walk, Shift run, Space jump |
| Using things | F uses the nearest thing, and a left click uses what you point at: doors, air vents, the helm. Hold on a hole to patch it |
| Passed out | G gives up and wakes you in a new body |
| Trying it out | F9 knocks a hole in the nearest bit of hull |
| At the helm | WASD thrust, Space and Ctrl up and down, arrows turn, Q and E roll, X hold course, F get up |

Hold course keeps the ship thrusting and turning after you leave the seat, so the pilot can walk around too. While you fly, zooming out far enough shows the ship from outside.

## Staying alive

- The top left shows the air around you, the oxygen in your blood and what is wrong.
- Lights over a door turn red when there is too little air on one side of it.
- Vents keep the air fresh from the ship's tank. A vent shuts by itself when its room loses its air, to save the tank. Patch the hole, then use the vent to refill the room.
- Hitting something at more than 6 m/s makes a hole, and a harder hit makes a bigger one.

## Finding your way around the code

| Crate | What it does |
| --- | --- |
| `crates/matter` | The list of substances, and the mixtures that rooms, tanks, lungs and blood all hold |
| `crates/body` | Organs, and the blood and breath they work on |
| `crates/ship` | Ships as data: the block grid, the starter ship, damage, air, vents, flight, and rigid-body physics on the server |
| `crates/crew` | How a body moves inside a ship, and what it can reach |
| `crates/net` | The server, saving, the client that predicts its own player, and the messages between them |
| `crates/game` | The window: camera, controls and drawing |

Only `crates/game` needs a graphics card. `cargo test --workspace` runs the rest from the command line, including tests that play with two people over a bad connection. They measure jitter, suffocate somebody behind a closed door, and save and load in the middle of a disaster.

Substances are listed in `crates/matter/src/substances.ron` and organs in `crates/body/src/organs.ron`.

## License

Use this project however you like, including commercially, under the [Apache License, Version 2.0](LICENSE).

See [CONTRIBUTING.md](CONTRIBUTING.md) for the terms that apply to contributions.
