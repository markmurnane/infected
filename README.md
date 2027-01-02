# Infected

A first-person, round-based co-op zombie survival game for the browser, written
in Rust. Bevy 0.20, avian3d 0.8, lightyear 0.31.

**Status: milestone 5, the complete core loop.** Up to four players fight rounds of ever more, tougher and
faster zombies, and spend the points they earn on a rifle, ammo and the door to
the second room. Zombies tear the boards off the windows and climb in, unless players
keep boarding them up. Zombies hurt players, health comes back after a few seconds
without a hit, and teammates can help each other up. The match ends when nobody is
left standing.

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
jump, left button to fire, right button (held) to aim, R to reload, V for melee, F to buy or (held) to board
up a window or help a teammate up, 1 / 2 or the wheel to switch weapon, Esc to release the mouse.

## Test it

```sh
cargo test --workspace
```

`crates/client/tests/match.rs` plays real matches headless, over WebTransport.

Development options: `bot=1` walks in circles and `lag=MS` delays everything
received. In the browser they go in the URL, with `auto=online` or `auto=solo` to
skip the form; natively they are `--bot` and `--lag MS`.

To test a later part of the game, start the server with any of:

| Option | Effect |
|---|---|
| `--round N` | Start in round N |
| `--points N` | Give every player N points when they join |
| `--zombies N` | At most N zombies alive at once, up to the usual 24. With 0, rounds never end |

In solo play they work the same natively, and in the browser as `round=N&points=N`.
A match starts over once everyone has left, or when someone presses F after a
game over.

## Layout

| Path | Contents |
|---|---|
| `crates/shared` | Protocol, map, tuning, movement: identical on both sides |
| `crates/server` | Authoritative game logic, zombies and navmesh (library) and the headless server (binary) |
| `crates/scenery` | What surfaces are made of, lamps and stains, and the tool that bakes the light |
| `crates/client` | Rendering, input, prediction; embeds the server library for solo play |
| `assets/config` | RON tuning files, compiled into both sides |

## The hospital

| What | Where |
| --- | --- |
| Walls, doors, openings | `crates/shared/src/map.rs`, windows in `windows.rs` |
| Furniture that blocks the way | `crates/shared/src/props.rs` |
| Things that are only looked at | `crates/client/src/props.rs` |
| Which room has which floor and walls | `crates/scenery/src/rooms.rs` |
| Lamps | `crates/scenery/src/lamps.rs` |
| Blood, damp and puddles | `crates/scenery/src/decals.rs` |
| Fog, exposure, moon, colours | `crates/client/src/lighting.rs` |

The light on walls and floors is calculated ahead of time and stored in
`assets/lightmap.png`. It is out of date after any change to walls, furniture, room
materials or lamps, so run one of these, from the repository root:

```
cargo run -p scenery --features tools -- draft   # noisy, about half a minute
cargo run -p scenery --features tools -- bake    # final, several minutes
```

Lamps that flicker, and everything that moves, are lit while playing.

`assets/` holds all textures and models in the size the game uses. To add some, put
their names into `tools/fetch_assets.py` and run

```
python3 tools/fetch_assets.py
cargo run -p scenery --features tools -- import
cargo run -p scenery --features tools -- paint   # only for stains
```

Textures and models are from [Poly Haven](https://polyhaven.com), water stains from
[ambientCG](https://ambientcg.com), all CC0 (public domain). Blood, damp patches and
puddles are drawn by `crates/scenery/src/paint.rs`.

The first visit takes longer because the browser has to compile the shaders. It keeps
them for the next time.

## How zombies work

Only the server logic simulates zombies; clients receive and interpolate their
positions. They walk on a navmesh built from the same boxes as the map
(`crates/shared/src/map.rs`), so changing the map needs no extra step. It is built
at startup and again when the door opens; until then no zombies come through the
windows of the second room. All ground is flat: zombies cannot climb onto crates.

## Windows

Zombies appear outside and come in through windows in the outer walls. Each window
has five boards. Zombies in front of it tear them off one at a time, and once they
are gone climb through one by one. They also hit players who stand right behind
a window. Bullets pass between the boards and through the openings, players do not.

Holding F next to a damaged window puts back one board after another, and a tap
puts back one. Each board pays a few points, up to a limit per player and round, so
that the last zombie of a round cannot be used to earn points forever. Nothing can be
put back while a zombie is climbing through. Damage stays from round to round.

Windows are placed in `crates/shared/src/windows.rs`; the gaps in the walls and
everything else follow from that. Times and points are in `zombie.ron`
(`tear_interval`, `climb_time`) and `economy.ron` (`repair`). Zombies at a window
are moved by `crates/server/src/windows.rs`, and by the navmesh once inside.

## Tuning

| File | Contents |
|---|---|
| `rounds.ron` | Breaks, and how many zombies each round has, their health and speed |
| `economy.ron` | Points for hits, kills and repairs, and all prices |
| `weapons.ron` | Damage, fire rate, ammo, reload times, melee |
| `zombie.ron` | Zombie behaviour, attack, spawn rate and the limit of 24 at once |
| `survival.ron` | Health, regeneration, bleeding out, revives |
| `player.ron` | Movement |

They are in `assets/config` and compiled in, so changes need a rebuild. Wall
weapons and the door are placed in `crates/shared/src/map.rs`, windows in `windows.rs`.

## How shooting works

Weapon handling (`crates/shared/src/weapons.rs`) runs on the client and the server
alike, so firing, ammo and reloading respond at once. Only the server decides what
was hit. Players see zombies slightly in the past, so the server keeps each
zombie's last half second of positions and judges a shot by where the shooter saw
them (`crates/server/src/combat.rs`). Tracers and impacts are the client's guess;
the crosshair flashes yellow (hit) or red (kill) once the server confirms.

## Staying alive

Hits, healing and revives are decided by the server (`crates/server/src/survival.rs`).
At 0 health a player is downed: they can crawl and shoot, and a teammate can help
them up by holding F next to them. Without help they die, watch a teammate, and
return with a pistol and their points when the round is over. Once nobody is on
their feet the match is over, so a solo player who goes down has lost.

## Aiming and sprinting

Shots from the hip stray at random, within the circle that the crosshair shows.
Holding the right mouse button looks down the sights: shots go exactly where they
point, at the price of walking slower. Sprinting takes both arms, so shooting,
aiming, melee and reloading cut it off. The view widens a little while it lasts
(`sprint_fov`). It resumes by itself if the key is still
held. Pressing sprint during a reload interrupts the reload, which then has to start
over. After a sprint the weapon needs a moment to come up before it fires.

Jumps keep the speed they began with. It fades slowly when no direction is held.

The numbers are in `weapons.ron` (`spread`, `aim_time`, `zoom`, `sprint_out`,
`sprint_again`) and `player.ron` (`aim_speed`, `air_acceleration`, `air_drag`).

The client and the server each work out where a bullet strays, from the number of
the shot and the exact view direction, so the tracer shows the real path.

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
