# Infected

A first-person, round-based co-op zombie survival game for the browser, written
in Rust. Bevy 0.20, avian3d 0.8, lightyear 0.31.

**Status: milestone 3.** Up to four players share a two-room map and fight the
zombies chasing them with a pistol, a rifle and melee. Zombies don't attack yet,
and there are no rounds or points.

## Run it

You need [Trunk](https://trunkrs.dev) and the `wasm32-unknown-unknown` target.

```sh
cargo run -p server -- --room TEST     # terminal 1: dedicated server
trunk serve --release                  # terminal 2: browser client
```

Open <http://localhost:8080/?room=TEST> in Chrome or Edge and press **Join match**,
or **Play solo**, which needs no server. Without `--room` the server makes up a
code and prints it.

Native client, for faster debugging:

```sh
cargo run -p client -- --solo
cargo run -p client -- --server 127.0.0.1:5577 --room TEST
```

Controls: click to capture the mouse, then WASD to move, Shift to sprint, Space to
jump, left button to fire, R to reload, V for melee, 1 / 2 or the wheel to switch
weapon, Esc to release the mouse.

## Test it

```sh
cargo test --workspace
```

`crates/client/tests/match.rs` plays real matches headless, over WebTransport.

Development options: `bot=1` walks in circles and `lag=MS` delays everything
received. In the browser they go in the URL, with `auto=online` or `auto=solo` to
skip the form; natively they are `--bot` and `--lag MS`.

Up to 24 zombies are alive at once. To test with fewer (or none), start the
server with `--zombies N`; in solo play use `zombies=N` or `--zombies N`.

## Layout

| Path | Contents |
|---|---|
| `crates/shared` | Protocol, map, tuning, movement: identical on both sides |
| `crates/server` | Authoritative game logic, zombies and navmesh (library) and the headless server (binary) |
| `crates/client` | Rendering, input, prediction; embeds the server library for solo play |
| `assets/config` | RON tuning files, compiled into both sides |

## How zombies work

Only the server logic simulates zombies; clients receive and interpolate their
positions. They walk on a navmesh built at startup from the same boxes as the map
(`crates/shared/src/map.rs`), so changing the map needs no extra step. All ground
is flat: zombies cannot climb onto crates.

## How shooting works

Weapon handling (`crates/shared/src/weapons.rs`) runs on the client and the server
alike, so firing, ammo and reloading respond at once. Only the server decides what
was hit. Players see zombies slightly in the past, so the server keeps each
zombie's last half second of positions and judges a shot by where the shooter saw
them (`crates/server/src/combat.rs`). Tracers and impacts are the client's guess;
the crosshair flashes yellow (hit) or red (kill) once the server confirms.

## How joining works

The server listens on one port number (5577) for both TCP and UDP. The client
asks `http://SERVER/join?room=CODE`; if the code is right it gets a short-lived
connect token and the hash of the server's self-signed certificate, then opens a
WebTransport session with them. The certificate is new on every server start, so
there is nothing to install or renew.

Browsers only offer WebTransport on `localhost` or HTTPS pages.

## Version pins

`wasm-bindgen` and its sibling crates are held at 0.2.130, because `governor`
0.10.4 (used by lightyear) does not compile against 0.2.131.

The default renderer is WebGL2. For WebGPU, add
`data-cargo-no-default-features data-cargo-features="webgpu"` to the Rust link in
`index.html`.
