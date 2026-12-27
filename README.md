# Untitled Spessman Game

A third-person 3D space survival game, built in Rust with Bevy. It is at its first milestone: you and up to seven others can walk around inside a ship while one of you flies it.

## Playing it

You need [Rust](https://rustup.rs). On Linux you also need [Bevy's system packages](https://github.com/bevyengine/bevy/blob/main/docs/linux_dependencies.md). The first build takes several minutes.

```sh
cargo run --release                         # host a game and play in it
cargo run --release -- join 192.168.1.20    # join somebody else's
cargo run --release -- bot                  # add a scripted player who walks around
cargo run --release -- bot --pilot          # add one who takes the helm and flies hard
cargo run --release -- server               # run a game without a window
```

The host needs UDP port 5888 open for others to join. There are no accounts or passwords yet, so anyone who can reach that port can join.

| Where | Keys |
| --- | --- |
| Camera | Right-drag to look, scroll to zoom. Scroll all the way in for first person, and hold Alt there to free the mouse |
| On foot | WASD walk, Shift run, Space jump, F take the helm |
| At the helm | WASD thrust, Space and Ctrl up and down, arrows turn, Q and E roll, X hold course, F get up |

Hold course keeps the ship thrusting and turning after you leave the seat, so the pilot can walk around too. While you fly, zooming out far enough shows the ship from outside.

## Finding your way around the code

| Crate | What it does |
| --- | --- |
| `crates/ship` | Ships as data: the block grid, the starter ship, flight, and rigid-body physics on the server |
| `crates/crew` | How a body moves inside a ship |
| `crates/net` | The server, the client that predicts its own player, and the messages between them |
| `crates/game` | The window: camera, controls and drawing |

Only `crates/game` needs a graphics card. `cargo test --workspace` runs the rest from the command line, including a test that measures jitter for two players over a bad connection.

## License

Use this project however you like, including commercially, under the [Apache License, Version 2.0](LICENSE).

See [CONTRIBUTING.md](CONTRIBUTING.md) for the terms that apply to contributions.
