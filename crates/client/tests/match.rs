//! Runs real matches headless: a dedicated server and clients talking over
//! WebTransport on localhost, and the in-process solo server.

use ::client::DevOptions;
use ::client::input::{LocalLook, MouseCaptured};
use ::client::join::request_ticket;
use ::client::net::{ConnectionStatus, GameMode, NetPlugin};
use ::server::MatchOptions;
use ::server::dedicated::{ServerInfo, ServerOptions, build_app};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use lightyear::prelude::*;
use shared::config::{WeaponsConfig, ZombieConfig};
use shared::movement::EYE_OFFSET;
use shared::protocol::{Player, PlayerLook, Tally};
use shared::rounds::{MatchState, RoundsConfig};
use shared::survival::{Life, SurvivalConfig, Vitals};
use shared::weapons::{Loadout, WeaponKind, ray_hits_zombie};
use shared::windows::{BOARDS, WINDOWS};
use shared::zombie::Zombie;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant};

fn headless_client(mode: GameMode, dev: DevOptions) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        StatesPlugin,
        bevy::diagnostic::DiagnosticsPlugin,
        NetPlugin { mode, dev },
    ));
    ready(&mut app);
    if app.world().contains_resource::<RoundsConfig>() {
        hurry(&mut app);
    }
    app
}

/// What the app runner normally does before the first update.
fn ready(app: &mut App) {
    app.finish();
    app.cleanup();
}

/// At most this many zombies at once.
fn zombie_limit(max: usize) -> MatchOptions {
    MatchOptions { max_zombies: Some(max), ..default() }
}

/// Starts rounds soon, and with zombies fast enough to see them move. They are
/// harmless unless `dangerous`, and quick to get in.
fn hurry(app: &mut App) {
    let mut rounds = app.world_mut().resource_mut::<RoundsConfig>();
    (rounds.first_break, rounds.break_between, rounds.speed) = (0.5, 0.5, 3.0);
    let mut zombies = app.world_mut().resource_mut::<ZombieConfig>();
    zombies.attack.damage = 0.0;
    // The boards should not take long either.
    (zombies.tear_interval, zombies.climb_time) = (0.1, 0.4);
}

fn start_server(max_zombies: usize) -> (App, String) {
    start_server_with(zombie_limit(max_zombies))
}

fn start_server_with(game: MatchOptions) -> (App, String) {
    // Not a port chosen by the system: it would be free for TCP, but some
    // client could be using the same one for UDP. Clients get higher ones.
    static NEXT_PORT: AtomicU16 = AtomicU16::new(0);
    let first = 10_000 + (std::process::id() * 100 % 20_000) as u16;
    let mut app = (0..100)
        .find_map(|_| {
            let port = first + NEXT_PORT.fetch_add(1, Ordering::Relaxed);
            build_app(ServerOptions { port, room: Some("TEST".into()), game }).ok()
        })
        .expect("no free port");
    hurry(&mut app);
    ready(&mut app);
    let address = format!("127.0.0.1:{}", app.world().resource::<ServerInfo>().port);
    (app, address)
}

fn online(address: &str, dev: DevOptions) -> App {
    let ticket = request_ticket(address, "test").unwrap();
    headless_client(GameMode::Online { server: address.into(), ticket }, dev)
}

/// What an app knows, to explain a timeout.
fn describe(app: &mut App) -> String {
    let status = app.world().get_resource::<ConnectionStatus>().cloned();
    let (state, players, zombies) = (match_state(app), player_count(app), zombies(app));
    format!("{status:?}, {players} players, zombies at {zombies:?}, {state:?}")
}

/// Updates every app until `done`, or panics with `what` after 15 seconds.
fn run_until(apps: &mut [&mut App], what: &str, mut done: impl FnMut(&mut [&mut App]) -> bool) {
    let start = Instant::now();
    while !done(apps) {
        if start.elapsed() > Duration::from_secs(15) {
            let seen: Vec<String> = apps.iter_mut().map(|app| describe(app)).collect();
            panic!("timed out waiting until {what}\n{}", seen.join("\n"));
        }
        apps.iter_mut().for_each(|app| app.update());
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn run_for(apps: &mut [&mut App], duration: Duration) {
    let start = Instant::now();
    run_until(apps, "time passed", |_| start.elapsed() >= duration);
}

fn position<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> Option<Vec3> {
    let world = app.world_mut();
    world.query_filtered::<&avian3d::prelude::Position, (With<Player>, F)>().iter(world).next().map(|p| p.0)
}

fn player_count(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query_filtered::<(), With<Player>>().iter(world).count()
}

#[test]
fn two_clients_see_each_other_move() {
    let (mut server, address) = start_server(0);
    // One client walks, with 40 ms of extra delay so prediction has work to do.
    let mut walker = online(&address, DevOptions { bot: true, lag_ms: 40, ..default() });
    let mut watcher = online(&address, DevOptions::default());
    let apps = &mut [&mut server, &mut walker, &mut watcher];

    run_until(apps, "both clients show both players", |apps| {
        apps[1..].iter_mut().all(|app| {
            position::<With<Predicted>>(app).is_some() && position::<With<Interpolated>>(app).is_some()
        })
    });
    assert_eq!(*apps[1].world().resource::<ConnectionStatus>(), ConnectionStatus::Connected);

    let before = position::<With<Interpolated>>(apps[2]).unwrap();
    let watcher_before = position::<With<Predicted>>(apps[2]).unwrap();
    run_for(apps, Duration::from_secs(1));
    let after = position::<With<Interpolated>>(apps[2]).unwrap();
    assert!(before.distance(after) > 0.5, "watcher saw no movement: {before} -> {after}");

    // The idle player stays put, standing on the floor.
    let watcher_after = position::<With<Predicted>>(apps[2]).unwrap();
    assert!(watcher_before.xz().distance(watcher_after.xz()) < 0.05);
    assert!((watcher_after.y - 0.9).abs() < 0.1, "not on the floor: {watcher_after}");

    // The prediction leads what the watcher sees, but only by the latency.
    let predicted = position::<With<Predicted>>(apps[1]).unwrap();
    let seen = position::<With<Interpolated>>(apps[2]).unwrap();
    assert!(predicted.distance(seen) < 2.0, "prediction diverged: {predicted} vs {seen}");
}

#[test]
fn leaving_removes_the_player_and_frees_the_slot() {
    let (mut server, address) = start_server(0);
    let mut stays = online(&address, DevOptions::default());
    let mut leaves = online(&address, DevOptions::default());
    run_until(&mut [&mut server, &mut stays, &mut leaves], "both joined", |apps| player_count(apps[1]) == 2);

    let link = leaves.world().resource::<::client::net::ClientLink>().0;
    leaves.world_mut().trigger(lightyear::prelude::client::Disconnect { entity: link });
    run_until(&mut [&mut server, &mut stays, &mut leaves], "the player is gone", |apps| {
        player_count(apps[0]) == 1 && player_count(apps[1]) == 1
    });
}

#[test]
fn wrong_room_code_is_refused() {
    let (_server, address) = start_server(0);
    assert_eq!(request_ticket(&address, "NOPE").unwrap_err(), "Wrong room code");
}

#[test]
fn solo_runs_the_server_logic_in_process() {
    let mut app =
        headless_client(GameMode::Solo, DevOptions { bot: true, game: zombie_limit(0), ..default() });
    run_until(&mut [&mut app], "the solo player exists", |apps| {
        position::<With<Predicted>>(apps[0]).is_some()
    });
    let before = position::<With<Predicted>>(&mut app).unwrap();
    run_for(&mut [&mut app], Duration::from_secs(1));
    let after = position::<With<Predicted>>(&mut app).unwrap();
    let speed = before.xz().distance(after.xz());
    // Circling at walking speed; more would mean movement runs twice per tick.
    assert!((1.0..5.0).contains(&speed), "moved {speed} m in one second");
    assert_eq!(player_count(&mut app), 1);
}

fn zombies(app: &mut App) -> Vec<Vec3> {
    let world = app.world_mut();
    let mut zombies = world.query_filtered::<&avian3d::prelude::Position, With<Zombie>>();
    zombies.iter(world).map(|p| p.0).collect()
}

/// Distance from the first zombie to the nearest player.
fn zombie_gap(app: &mut App) -> f32 {
    let zombie = zombies(app)[0];
    let world = app.world_mut();
    let mut players = world.query_filtered::<&avian3d::prelude::Position, With<Player>>();
    players.iter(world).map(|p| p.0.distance(zombie)).min_by(f32::total_cmp).unwrap()
}

#[test]
fn zombies_chase_players_and_every_client_sees_the_same() {
    let (mut server, address) = start_server(2);
    let mut one = online(&address, DevOptions::default());
    let mut two = online(&address, DevOptions::default());
    let apps = &mut [&mut server, &mut one, &mut two];

    run_until(apps, "both clients show both zombies", |apps| {
        apps[1..].iter_mut().all(|app| zombies(app).len() == 2)
    });
    // How soon depends on where it spawned: some have to walk around a wall.
    let before = zombie_gap(apps[1]);
    run_until(apps, "the zombie came closer", |apps| zombie_gap(apps[1]) < before - 2.0);
    // With the limit reached, no more appear.
    run_for(apps, Duration::from_millis(1500));
    assert_eq!(zombies(apps[0]).len(), 2);

    // Clients see zombies slightly in the past, but in the same place.
    let truth = zombies(apps[0]);
    for (client, app) in apps.iter_mut().enumerate().skip(1) {
        for seen in zombies(app) {
            let error = truth.iter().map(|z| z.distance(seen)).min_by(f32::total_cmp).unwrap();
            assert!(error < 1.0, "client {client} sees a zombie {error} m away from any real one");
        }
    }
}

#[test]
fn zombies_disappear_when_everyone_has_left() {
    let (mut server, address) = start_server(1);
    let mut client = online(&address, DevOptions::default());
    run_until(&mut [&mut server, &mut client], "a zombie spawned", |apps| !zombies(apps[0]).is_empty());
    let link = client.world().resource::<::client::net::ClientLink>().0;
    client.world_mut().trigger(lightyear::prelude::client::Disconnect { entity: link });
    run_until(&mut [&mut server, &mut client], "the match is empty", |apps| zombies(apps[0]).is_empty());
}

#[test]
fn solo_has_zombies_too() {
    let mut app = headless_client(GameMode::Solo, DevOptions { game: zombie_limit(1), ..default() });
    run_until(&mut [&mut app], "a zombie spawned", |apps| !zombies(apps[0]).is_empty());
    let before = zombies(&mut app)[0];
    run_for(&mut [&mut app], Duration::from_secs(1));
    // Twice this fast would mean zombies are simulated twice per tick.
    let walked = before.distance(zombies(&mut app)[0]);
    assert!((1.0..4.0).contains(&walked), "walked {walked} m in one second");
}

/// Watches a walking zombie as drawn by the last app, on many more frames than
/// there are ticks or server updates. Returns the share it stood still in.
fn frozen_frames(apps: &mut [&mut App]) -> f32 {
    const FRAMES: u32 = 200;
    // Slow enough to keep walking all the while, before it gets to a window.
    apps[0].world_mut().resource_mut::<RoundsConfig>().speed = 1.0;
    let drawn = |apps: &mut [&mut App]| {
        let world = apps.last_mut().unwrap().world_mut();
        let mut zombies = world.query_filtered::<&Transform, With<Zombie>>();
        zombies.iter(world).next().map(|at| at.translation)
    };
    run_until(apps, "a zombie appears", |apps| drawn(apps).is_some());
    run_for(apps, Duration::from_millis(500));
    let (mut last, mut frozen) = (drawn(apps), 0);
    for _ in 0..FRAMES {
        std::thread::sleep(Duration::from_millis(4));
        apps.iter_mut().for_each(|app| app.update());
        let now = drawn(apps);
        frozen += u32::from(now.unwrap().distance(last.unwrap()) < 1e-4);
        last = now;
    }
    frozen as f32 / FRAMES as f32
}

#[test]
fn zombies_move_smoothly_between_updates() {
    let mut solo = headless_client(GameMode::Solo, DevOptions { game: zombie_limit(1), ..default() });
    let frozen = frozen_frames(&mut [&mut solo]);
    assert!(frozen < 0.2, "solo: stood still in {frozen} of frames");

    let (mut server, address) = start_server(1);
    let mut client = online(&address, DevOptions::default());
    let frozen = frozen_frames(&mut [&mut server, &mut client]);
    assert!(frozen < 0.2, "online: stood still in {frozen} of frames");
}

/// Gives a headless client the buttons a window would provide.
fn take_controls(app: &mut App) {
    app.insert_resource(ButtonInput::<KeyCode>::default());
    app.insert_resource(ButtonInput::<MouseButton>::default());
    app.insert_resource(MouseCaptured(true));
    // Presses only count as new for one frame.
    app.add_systems(
        Last,
        |mut keys: ResMut<ButtonInput<KeyCode>>, mut mouse: ResMut<ButtonInput<MouseButton>>| {
            keys.clear();
            mouse.clear();
        },
    );
}

fn tap(app: &mut App, key: KeyCode) {
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.release(key);
    keys.press(key);
}

/// Taps a key of one app until `done`, like a player would. On a busy machine a
/// single tap can reach the server after its tick, which then ignores it.
fn tap_until(
    apps: &mut [&mut App],
    tapping: usize,
    key: KeyCode,
    what: &str,
    mut done: impl FnMut(&mut [&mut App]) -> bool,
) {
    let mut next = Instant::now();
    run_until(apps, what, |apps| {
        let done = done(apps);
        if !done && Instant::now() >= next {
            tap(apps[tapping], key);
            next += Duration::from_secs(1);
        }
        done
    });
}

/// Hands out a rifle on the server, as if it had been bought.
fn give_rifle(server: &mut App, slot: u8) {
    let config = server.world().resource::<WeaponsConfig>().clone();
    let world = server.world_mut();
    let mut players = world.query::<(&Player, &mut Loadout)>();
    let (_, mut loadout) = players.iter_mut(world).find(|(player, _)| player.slot == slot).unwrap();
    loadout.give(WeaponKind::Rifle, &config);
}

fn match_state(app: &mut App) -> MatchState {
    let world = app.world_mut();
    world.query::<&MatchState>().single(world).copied().unwrap_or_default()
}

fn set_trigger(app: &mut App, down: bool) {
    let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    if down { buttons.press(MouseButton::Left) } else { buttons.release(MouseButton::Left) }
}

fn set_aim(app: &mut App, on: bool) {
    let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    if on { buttons.press(MouseButton::Right) } else { buttons.release(MouseButton::Right) }
}

/// The local player's own component, or on the server the given player's.
fn of_slot<C: Component + Copy>(app: &mut App, slot: u8) -> C {
    let world = app.world_mut();
    let mut players = world.query::<(&Player, &C)>();
    *players.iter(world).find(|(player, _)| player.slot == slot).expect("no such player").1
}

fn my_slot(app: &mut App) -> u8 {
    let world = app.world_mut();
    world.query_filtered::<&Player, With<Predicted>>().single(world).unwrap().slot
}

/// Looks at the chest of the first zombie as this client draws it. Returns the
/// eye position and the view direction.
fn aim_at_zombie(app: &mut App) -> Option<(Vec3, Vec3)> {
    let eye = position::<With<Predicted>>(app)? + Vec3::Y * EYE_OFFSET;
    let chest = *zombies(app).first()? + Vec3::Y * 0.4;
    let to = (chest - eye).normalize();
    let look = PlayerLook { yaw: f32::atan2(-to.x, -to.z), pitch: to.y.asin() };
    app.world_mut().resource_mut::<LocalLook>().0 = look;
    Some((eye, look.rotation() * Vec3::NEG_Z))
}

#[test]
fn shooting_responds_before_the_server_and_agrees_with_it() {
    let (mut server, address) = start_server(0);
    let mut shooter = online(&address, DevOptions { lag_ms: 150, ..default() });
    let mut other = online(&address, DevOptions::default());
    take_controls(&mut shooter);
    let apps = &mut [&mut server, &mut shooter, &mut other];
    run_until(apps, "everyone sees both players", |apps| apps.iter_mut().all(|app| player_count(app) == 2));
    run_for(apps, Duration::from_secs(1));

    let me = my_slot(apps[1]);
    set_trigger(apps[1], true);
    let pressed = Instant::now();
    run_until(apps, "the shot is predicted", |apps| of_slot::<Loadout>(apps[1], me).shots == 1);
    // Any answer from the server takes at least 150 ms.
    assert!(pressed.elapsed() < Duration::from_millis(140), "took {:?}", pressed.elapsed());
    assert_eq!(of_slot::<Loadout>(apps[1], me).ammo().magazine, 11);
    set_trigger(apps[1], false);

    // The other client learns about it too, which is what draws the tracer.
    run_until(apps, "the other client sees the shot", |apps| of_slot::<Loadout>(apps[2], me).shots == 1);
    run_for(apps, Duration::from_millis(800));
    let [server, shooter, other] = apps;
    let truth = of_slot::<Loadout>(server, me);
    assert_eq!(truth.shots, 1);
    assert_eq!(of_slot::<Loadout>(shooter, me), truth);
    assert_eq!(of_slot::<Loadout>(other, me), truth);
}

/// Whether a position is inside the outer walls, and not in a window.
fn is_inside(at: Vec3) -> bool {
    (-16.0..24.0).contains(&at.x) && at.z.abs() < 8.0 && at.y < 0.95
}

/// Moves something on the server, as if it had walked there.
fn put<F: bevy::ecs::query::QueryFilter>(server: &mut App, x: f32, z: f32) {
    let world = server.world_mut();
    let mut found = world.query_filtered::<&mut avian3d::prelude::Position, F>();
    for mut position in found.iter_mut(world) {
        (position.0.x, position.0.z) = (x, z);
    }
}

/// A zombie crosses the shooter's view, 200 ms of lag away from where it is.
#[test]
fn laggy_players_hit_what_they_see() {
    let (mut server, address) = start_server(1);
    server.world_mut().resource_mut::<RoundsConfig>().health = 1_000_000;
    let mut bait = online(&address, DevOptions::default());
    run_until(&mut [&mut server, &mut bait], "the bait joined", |apps| player_count(apps[1]) == 1);
    put::<With<Player>>(&mut server, -1.0, -4.9);
    let mut shooter = online(&address, DevOptions { lag_ms: 200, ..default() });
    take_controls(&mut shooter);
    let apps = &mut [&mut server, &mut bait, &mut shooter];
    run_until(apps, "the shooter sees the zombie", |apps| {
        position::<With<Predicted>>(apps[2]).is_some() && !zombies(apps[2]).is_empty()
    });
    run_until(apps, "the zombie climbed in", |apps| {
        zombies(apps[0]).iter().chain(&zombies(apps[2])).all(|zombie| is_inside(*zombie))
    });
    let me = my_slot(apps[2]);
    // The clocks of a new connection need a few seconds to settle.
    run_for(apps, Duration::from_secs(3));
    put_player(apps[0], me, -5.8, 7.0);
    give_rifle(apps[0], me);
    run_for(apps, Duration::from_millis(500));
    set_aim(apps[2], true);
    // From here it walks past the far beds towards the bait.
    put::<With<Zombie>>(apps[0], -10.7, -4.9);
    run_for(apps, Duration::from_millis(700));

    set_trigger(apps[2], true);
    let (mut frames, mut uncompensated_misses) = (0, 0);
    let start = Instant::now();
    run_until(apps, "time to shoot is over", |apps| {
        let (eye, direction) = aim_at_zombie(apps[2]).unwrap();
        frames += 1;
        uncompensated_misses += ray_hits_zombie(eye, direction, zombies(apps[0])[0]).is_none() as u32;
        start.elapsed() > Duration::from_millis(1300)
    });
    set_trigger(apps[2], false);
    run_for(apps, Duration::from_millis(500));

    let shots = of_slot::<Loadout>(apps[0], me).shots;
    let hits = of_slot::<Tally>(apps[0], me).hits;
    let missed = uncompensated_misses as f32 / frames as f32;
    println!("{hits} of {shots} shots hit; without compensation {:.0}% would miss", missed * 100.0);
    assert!(shots >= 10, "only {shots} shots");
    assert!(missed > 0.8, "the zombie did not move enough to prove anything");
    assert!(hits as f32 >= shots as f32 * 0.9, "only {hits} of {shots} shots hit");
    assert_eq!(of_slot::<Tally>(apps[2], me).hits, hits);
}

#[test]
fn solo_players_can_kill_zombies() {
    let mut app = headless_client(GameMode::Solo, DevOptions { game: zombie_limit(1), ..default() });
    take_controls(&mut app);
    run_until(&mut [&mut app], "a zombie spawned", |apps| !zombies(apps[0]).is_empty());
    give_rifle(&mut app, 0);
    set_trigger(&mut app, true);
    run_until(&mut [&mut app], "a zombie was killed", |apps| {
        aim_at_zombie(apps[0]);
        of_slot::<Tally>(apps[0], 0).kills == 1
    });
    // The next one takes its place.
    set_trigger(&mut app, false);
    run_until(&mut [&mut app], "another one spawned", |apps| !zombies(apps[0]).is_empty());
}

/// Places a player on the server. Clients follow.
fn put_player(server: &mut App, slot: u8, x: f32, z: f32) {
    let world = server.world_mut();
    let mut players = world.query::<(&Player, &mut avian3d::prelude::Position)>();
    let (_, mut at) = players.iter_mut(world).find(|(player, _)| player.slot == slot).unwrap();
    (at.0.x, at.0.z) = (x, z);
}

#[test]
fn buying_the_door_opens_it_for_everyone() {
    let game = MatchOptions { start_points: Some(1800), ..zombie_limit(0) };
    let (mut server, address) = start_server_with(game);
    let mut buyer = online(&address, DevOptions { lag_ms: 50, ..default() });
    let mut other = online(&address, DevOptions::default());
    take_controls(&mut buyer);
    let apps = &mut [&mut server, &mut buyer, &mut other];
    run_until(apps, "everyone sees both players", |apps| apps.iter_mut().all(|app| player_count(app) == 2));
    let me = my_slot(apps[1]);
    let east = PlayerLook::sanitized(-core::f32::consts::FRAC_PI_2, 0.0);
    apps[1].world_mut().resource_mut::<LocalLook>().0 = east;
    put_player(apps[0], me, -1.5, 0.0);

    // Closed, the door stops the buyer, on the server and in the prediction.
    let walk = |app: &mut App, on: bool| {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        if on { keys.press(KeyCode::KeyW) } else { keys.release(KeyCode::KeyW) }
    };
    walk(apps[1], true);
    run_for(apps, Duration::from_secs(1));
    for app in &mut apps[..2] {
        assert!(
            of_slot::<avian3d::prelude::Position>(app, me).0.x < -0.3,
            "they walked through a closed door"
        );
    }
    walk(apps[1], false);

    tap_until(apps, 1, KeyCode::KeyF, "everyone sees the open door", |apps| {
        apps.iter_mut().all(|app| match_state(app).door_open)
    });
    run_until(apps, "everyone sees the bill", |apps| {
        apps.iter_mut().all(|app| of_slot::<Tally>(app, me).points == 1050)
    });
    walk(apps[1], true);
    run_until(apps, "the buyer reaches the rifle", |apps| {
        of_slot::<avian3d::prelude::Position>(apps[1], me).0.x > 6.0
    });
    walk(apps[1], false);
    // It hangs on the wall to the left.
    apps[1].world_mut().resource_mut::<LocalLook>().0 = PlayerLook::default();
    run_for(apps, Duration::from_millis(200));
    tap_until(apps, 1, KeyCode::KeyF, "everyone sees the rifle", |apps| {
        apps.iter_mut().all(|app| of_slot::<Loadout>(app, me).active == WeaponKind::Rifle)
    });
    run_for(apps, Duration::from_millis(300));
    assert_eq!(of_slot::<Tally>(apps[0], me).points, 50);
}

#[test]
fn killing_a_round_pays_and_starts_the_next() {
    let mut app = headless_client(GameMode::Solo, DevOptions { game: zombie_limit(3), ..default() });
    {
        let mut rounds = app.world_mut().resource_mut::<RoundsConfig>();
        (rounds.zombies, rounds.zombies_per_round) = (2, 1);
    }
    take_controls(&mut app);
    let apps = &mut [&mut app];
    run_until(apps, "round 1 began", |apps| match_state(apps[0]).round == 1);
    assert_eq!(match_state(apps[0]).zombies_left, 2);
    give_rifle(apps[0], 0);
    set_trigger(apps[0], true);
    run_until(apps, "round 2 began", |apps| {
        aim_at_zombie(apps[0]);
        match_state(apps[0]).round == 2
    });
    set_trigger(apps[0], false);
    // Two zombies, two hits and a kill each, on top of the starting points.
    let tally = of_slot::<Tally>(apps[0], 0);
    assert_eq!((tally.kills, tally.hits, tally.points), (2, 6, 500 + 2 * (10 + 10 + 60)));
    assert_eq!(match_state(apps[0]).zombies_left, 3);
}

#[test]
fn an_empty_match_starts_over() {
    let (mut server, address) = start_server_with(MatchOptions { start_round: Some(4), ..zombie_limit(1) });
    let mut client = online(&address, DevOptions::default());
    run_until(&mut [&mut server, &mut client], "round 4 began", |apps| {
        apps.iter_mut().all(|app| match_state(app).round == 4) && !zombies(apps[0]).is_empty()
    });
    let world = server.world_mut();
    world.query::<&mut MatchState>().single_mut(world).unwrap().door_open = true;
    let link = client.world().resource::<::client::net::ClientLink>().0;
    client.world_mut().trigger(lightyear::prelude::client::Disconnect { entity: link });
    run_until(&mut [&mut server, &mut client], "the match is reset", |apps| {
        match_state(apps[0]) == MatchState { round: 3, ..default() } && zombies(apps[0]).is_empty()
    });
}

#[test]
fn a_silent_server_is_reported_once() {
    let (server, address) = start_server(0);
    let mut client = online(&address, DevOptions::default());
    drop(server);
    run_until(&mut [&mut client], "the client gives up", |apps| {
        matches!(apps[0].world().resource(), ConnectionStatus::Failed(_))
    });
    let reported = client.world().resource::<ConnectionStatus>().clone();
    run_for(&mut [&mut client], Duration::from_secs(1));
    assert_eq!(*client.world().resource::<ConnectionStatus>(), reported);
    assert_eq!(player_count(&mut client), 0);
}

/// Makes every hit on this server take `damage`.
fn dangerous(server: &mut App, damage: f32) {
    server.world_mut().resource_mut::<ZombieConfig>().attack.damage = damage;
}

/// Removes all zombies on the map, as if they had been killed.
fn remove_zombies(server: &mut App) {
    let world = server.world_mut();
    let zombies: Vec<Entity> = world.query_filtered::<Entity, With<Zombie>>().iter(world).collect();
    zombies.into_iter().for_each(|zombie| {
        world.despawn(zombie);
    });
}

fn set_life(server: &mut App, slot: u8, life: Life, vitals: Vitals) {
    let world = server.world_mut();
    let mut players = world.query::<(&Player, &mut Life, &mut Vitals)>();
    let (_, mut old_life, mut old) = players.iter_mut(world).find(|(p, ..)| p.slot == slot).unwrap();
    (*old_life, *old) = (life, vitals);
}

#[test]
fn solo_ends_when_downed_and_starts_again_on_request() {
    let game = MatchOptions { start_round: Some(3), ..zombie_limit(4) };
    let mut app = headless_client(GameMode::Solo, DevOptions { game, ..default() });
    app.world_mut().resource_mut::<SurvivalConfig>().restart_delay = 0.3;
    dangerous(&mut app, 34.0);
    take_controls(&mut app);
    let apps = &mut [&mut app];
    run_until(apps, "a zombie hits", |apps| {
        position::<With<Predicted>>(apps[0]).is_some() && of_slot::<Vitals>(apps[0], 0).health == 66.0
    });
    assert_eq!(of_slot::<Life>(apps[0], 0), Life::Up);
    run_until(apps, "the match is over", |apps| match_state(apps[0]).over);
    assert_eq!(of_slot::<Life>(apps[0], 0), Life::Dead);

    // Nothing goes on, and the dead cannot act.
    let (state, before) = (match_state(apps[0]), position::<With<Predicted>>(apps[0]).unwrap());
    let shots = of_slot::<Loadout>(apps[0], 0).shots;
    set_trigger(apps[0], true);
    apps[0].world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyW);
    run_for(apps, Duration::from_millis(500));
    set_trigger(apps[0], false);
    apps[0].world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::KeyW);
    assert_eq!(match_state(apps[0]), state);
    assert_eq!(of_slot::<Loadout>(apps[0], 0).shots, shots);
    assert!(position::<With<Predicted>>(apps[0]).unwrap().distance(before) < 0.1);

    tap_until(apps, 0, KeyCode::KeyF, "a new match started", |apps| !match_state(apps[0]).over);
    run_until(apps, "the player is back", |apps| of_slot::<Life>(apps[0], 0) == Life::Up);
    assert!(zombies(apps[0]).is_empty());
    assert_eq!(of_slot::<Tally>(apps[0], 0), Tally { points: 500, ..default() });
    assert_eq!(of_slot::<Vitals>(apps[0], 0).health, 100.0);
    run_until(apps, "round 3 began", |apps| match_state(apps[0]).round == 3);
}

#[test]
fn a_teammate_can_help_a_downed_player_up() {
    let (mut server, address) = start_server(0);
    let mut victim = online(&address, DevOptions { lag_ms: 50, ..default() });
    let mut helper = online(&address, DevOptions { lag_ms: 50, ..default() });
    take_controls(&mut victim);
    take_controls(&mut helper);
    server.world_mut().resource_mut::<SurvivalConfig>().revive_time = 1.0;
    let apps = &mut [&mut server, &mut victim, &mut helper];
    run_until(apps, "everyone sees both players", |apps| apps.iter_mut().all(|app| player_count(app) == 2));
    let (down, up) = (my_slot(apps[1]), my_slot(apps[2]));
    put_player(apps[0], down, -6.0, 0.0);
    put_player(apps[0], up, -6.0, 5.5);
    set_life(apps[0], down, Life::Downed, Vitals { bleed_out: 20.0, ..default() });
    run_until(apps, "everyone sees who is down", |apps| {
        apps.iter_mut().all(|app| of_slot::<Life>(app, down) == Life::Downed)
    });
    assert!(!match_state(apps[0]).over);

    // Crawling is slow, for the server and in the prediction alike.
    let press = |app: &mut App, key, on: bool| {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        if on { keys.press(key) } else { keys.release(key) }
    };
    run_for(apps, Duration::from_millis(500));
    let start = position::<With<Predicted>>(apps[1]).unwrap();
    press(apps[1], KeyCode::KeyW, true);
    run_for(apps, Duration::from_secs(1));
    press(apps[1], KeyCode::KeyW, false);
    let crawled = position::<With<Predicted>>(apps[1]).unwrap().distance(start);
    assert!((0.5..1.5).contains(&crawled), "crawled {crawled} m in one second");

    // Holding the key does nothing from afar. Up close it takes a while.
    press(apps[2], KeyCode::KeyF, true);
    run_for(apps, Duration::from_millis(1300));
    assert_eq!(of_slot::<Life>(apps[0], down), Life::Downed);
    let at = of_slot::<avian3d::prelude::Position>(apps[0], down).0;
    put_player(apps[0], up, at.x + 1.0, at.z);
    run_until(apps, "the helper sees progress", |apps| of_slot::<Vitals>(apps[2], down).revive > 0.2);
    run_until(apps, "everyone sees them up", |apps| {
        apps.iter_mut().all(|app| of_slot::<Life>(app, down) == Life::Up)
    });
    assert_eq!(of_slot::<Vitals>(apps[0], down).health, 50.0);
}

#[test]
fn the_dead_return_after_the_round_and_all_dead_ends_the_match() {
    let (mut server, address) = start_server(1);
    {
        // One zombie is the whole round.
        let mut rounds = server.world_mut().resource_mut::<RoundsConfig>();
        (rounds.zombies, rounds.zombies_per_extra_player) = (1, 0.0);
    }
    let mut one = online(&address, DevOptions { lag_ms: 50, ..default() });
    let mut two = online(&address, DevOptions::default());
    let apps = &mut [&mut server, &mut one, &mut two];
    run_until(apps, "round 1 began", |apps| {
        apps.iter_mut().all(|app| player_count(app) == 2 && match_state(app).round == 1)
    });
    let (dead, alive) = (my_slot(apps[1]), my_slot(apps[2]));
    put_player(apps[0], dead, -5.0, 0.0);
    set_life(apps[0], dead, Life::Downed, Vitals { bleed_out: 0.2, ..default() });
    run_until(apps, "everyone sees one dead", |apps| {
        apps.iter_mut().all(|app| of_slot::<Life>(app, dead) == Life::Dead)
    });
    run_for(apps, Duration::from_millis(500));

    run_until(apps, "the zombie is there", |apps| !zombies(apps[0]).is_empty());
    assert_eq!(of_slot::<Life>(apps[0], dead), Life::Dead);
    remove_zombies(apps[0]);
    run_until(apps, "everyone sees them back", |apps| {
        apps.iter_mut().all(|app| of_slot::<Life>(app, dead) == Life::Up)
    });
    // The view jumps back to the start instead of gliding there.
    run_for(apps, Duration::from_millis(100));
    let start = shared::map::spawn_point(dead);
    let seen = drawn_self(apps[1]);
    assert!(seen.xz().distance(start.xz()) < 0.2, "drawn at {seen} instead of {start}");

    set_life(apps[0], dead, Life::Downed, Vitals { bleed_out: 20.0, ..default() });
    set_life(apps[0], alive, Life::Downed, Vitals { bleed_out: 20.0, ..default() });
    run_until(apps, "everyone sees the game over", |apps| {
        apps.iter_mut().all(|app| match_state(app).over && of_slot::<Life>(app, alive) == Life::Dead)
    });
}

/// Where the local player is drawn.
fn drawn_self(app: &mut App) -> Vec3 {
    let world = app.world_mut();
    world.query_filtered::<&Transform, (With<Player>, With<Predicted>)>().single(world).unwrap().translation
}

#[test]
fn firing_cuts_a_sprint_off_and_both_sides_agree_where_bullets_stray() {
    let (mut server, address) = start_server(0);
    let mut shooter = online(&address, DevOptions { lag_ms: 80, ..default() });
    take_controls(&mut shooter);
    let apps = &mut [&mut server, &mut shooter];
    run_until(apps, "the shooter exists", |apps| apps.iter_mut().all(|app| player_count(app) == 1));
    run_for(apps, Duration::from_secs(1));
    give_rifle(apps[0], 0);
    run_for(apps, Duration::from_secs(1));

    let press = |app: &mut App, key, on: bool| {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        if on { keys.press(key) } else { keys.release(key) }
    };
    press(apps[1], KeyCode::KeyW, true);
    press(apps[1], KeyCode::ShiftLeft, true);
    run_for(apps, Duration::from_millis(500));
    let speed = |app: &mut App| of_slot::<avian3d::prelude::LinearVelocity>(app, 0).0.xz().length();
    assert!(speed(apps[1]) > 6.5, "not sprinting: {} m/s", speed(apps[1]));

    // The sprint key stays down.
    set_trigger(apps[1], true);
    run_until(apps, "shots are fired", |apps| of_slot::<Loadout>(apps[1], 0).shots >= 3);
    assert!(speed(apps[1]) < 5.0, "still sprinting: {} m/s", speed(apps[1]));
    // Shooting while sprint is held, on the server as well.
    run_until(apps, "the server agrees", |apps| of_slot::<Loadout>(apps[0], 0).shots >= 5);
    assert!(speed(apps[0]) < 5.0);
    set_trigger(apps[1], false);
    press(apps[1], KeyCode::KeyW, false);
    press(apps[1], KeyCode::ShiftLeft, false);
    run_for(apps, Duration::from_secs(1));
    // Equal in every detail, including where the last bullet went.
    let truth = of_slot::<Loadout>(apps[0], 0);
    assert!(truth.shots >= 5);
    assert_eq!(of_slot::<Loadout>(apps[1], 0), truth);
    let ahead = PlayerLook::default();
    assert!(truth.bullet_direction(ahead).angle_between(Vec3::NEG_Z) > 1e-3);
}

/// What the server tells about a window.
fn boards(app: &mut App, window: usize) -> u8 {
    match_state(app).boards(window)
}

#[test]
fn zombies_tear_the_boards_off_and_climb_in() {
    let (mut server, address) = start_server(1);
    let mut client = online(&address, DevOptions::default());
    let apps = &mut [&mut server, &mut client];
    run_until(apps, "a zombie spawned", |apps| !zombies(apps[1]).is_empty());
    assert!(!is_inside(zombies(apps[0])[0]) && !is_inside(zombies(apps[1])[0]));
    assert_eq!(match_state(apps[0]).torn, [0; WINDOWS.len()]);

    // The boards go one by one, and nobody gets past the last one.
    let (mut seen, mut highest) = (vec![BOARDS], 0.0f32);
    run_until(apps, "the client sees it inside", |apps| {
        let left = (0..WINDOWS.len()).map(|window| boards(apps[0], window)).min().unwrap();
        if seen.last() != Some(&left) {
            seen.push(left);
        }
        let at = zombies(apps[0])[0];
        assert!(left == 0 || !is_inside(at));
        highest = highest.max(at.y);
        is_inside(zombies(apps[1])[0])
    });
    assert_eq!(seen, [5, 4, 3, 2, 1, 0]);
    assert!((1.5..1.8).contains(&highest), "climbed {highest} m high");
    assert_eq!(match_state(apps[1]).torn, match_state(apps[0]).torn);
}

#[test]
fn players_repair_windows_but_cannot_leave_through_them() {
    let (mut server, address) = start_server(0);
    let mut builder = online(&address, DevOptions { lag_ms: 50, ..default() });
    let mut other = online(&address, DevOptions::default());
    take_controls(&mut builder);
    let apps = &mut [&mut server, &mut builder, &mut other];
    run_until(apps, "everyone sees both players", |apps| apps.iter_mut().all(|app| player_count(app) == 2));
    let me = my_slot(apps[1]);
    let world = apps[0].world_mut();
    world.query::<&mut MatchState>().single_mut(world).unwrap().torn[0] = BOARDS;
    run_until(apps, "everyone sees the open window", |apps| apps.iter_mut().all(|app| boards(app, 0) == 0));

    let press = |app: &mut App, key, on: bool| {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        if on { keys.press(key) } else { keys.release(key) }
    };
    let at = |app: &mut App| of_slot::<avian3d::prelude::Position>(app, me).0;
    // Jumping at the opening does not help: the sill is low enough, but there
    // is a barrier.
    let window = WINDOWS[0];
    put_player(apps[0], me, window.at.x, -6.0);
    run_for(apps, Duration::from_millis(300));
    press(apps[1], KeyCode::KeyW, true);
    press(apps[1], KeyCode::Space, true);
    run_for(apps, Duration::from_secs(2));
    press(apps[1], KeyCode::Space, false);
    for app in &mut apps[..2] {
        let z = at(app).z;
        assert!((-7.7..-7.5).contains(&z), "stopped at z = {z}");
    }
    // Sliding along the wall, its pieces and the barrier are one surface.
    put_player(apps[0], me, window.at.x - 2.0, -7.6);
    let diagonal = PlayerLook::sanitized(-core::f32::consts::FRAC_PI_4, 0.0);
    apps[1].world_mut().resource_mut::<LocalLook>().0 = diagonal;
    run_for(apps, Duration::from_millis(1800));
    press(apps[1], KeyCode::KeyW, false);
    for app in &mut apps[..2] {
        let slid = at(app).x - (window.at.x - 2.0);
        // All the way from one bed to the next.
        assert!(slid > 3.5, "got stuck after {slid} m");
    }

    put_player(apps[0], me, window.at.x, -6.8);
    apps[1].world_mut().resource_mut::<LocalLook>().0 = PlayerLook::default();
    run_for(apps, Duration::from_millis(300));
    let before = of_slot::<Tally>(apps[0], me).points;
    press(apps[1], KeyCode::KeyF, true);
    run_until(apps, "everyone sees it boarded up", |apps| {
        apps.iter_mut().all(|app| boards(app, 0) == BOARDS)
    });
    press(apps[1], KeyCode::KeyF, false);
    run_until(apps, "the builder is paid", |apps| {
        of_slot::<Tally>(apps[1], me).points == before + 10 * BOARDS as u32
    });
}
