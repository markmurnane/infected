//! Runs real matches headless: a dedicated server and clients talking over
//! WebTransport on localhost, and the in-process solo server.

use ::client::DevOptions;
use ::client::input::{LocalLook, MouseCaptured};
use ::client::join::request_ticket;
use ::client::net::{ConnectionStatus, GameMode, NetPlugin};
use ::server::dedicated::{ServerInfo, ServerOptions, build_app};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use lightyear::prelude::*;
use shared::config::ZombieConfig;
use shared::movement::EYE_OFFSET;
use shared::protocol::{Player, PlayerLook, Tally};
use shared::weapons::{Loadout, ray_hits_zombie};
use shared::zombie::Zombie;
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
    app
}

/// What the app runner normally does before the first update.
fn ready(app: &mut App) {
    app.finish();
    app.cleanup();
}

fn start_server(max_zombies: usize) -> (App, String) {
    let options = ServerOptions { port: 0, room: Some("TEST".into()), max_zombies: Some(max_zombies) };
    let mut app = build_app(options).unwrap();
    ready(&mut app);
    let address = format!("127.0.0.1:{}", app.world().resource::<ServerInfo>().port);
    (app, address)
}

fn online(address: &str, dev: DevOptions) -> App {
    let ticket = request_ticket(address, "test").unwrap();
    headless_client(GameMode::Online { server: address.into(), ticket }, dev)
}

/// Updates every app until `done`, or panics with `what` after 15 seconds.
fn run_until(apps: &mut [&mut App], what: &str, mut done: impl FnMut(&mut [&mut App]) -> bool) {
    let start = Instant::now();
    while !done(apps) {
        assert!(start.elapsed() < Duration::from_secs(15), "timed out waiting until {what}");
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
        headless_client(GameMode::Solo, DevOptions { bot: true, max_zombies: Some(0), ..default() });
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
    let mut app = headless_client(GameMode::Solo, DevOptions { max_zombies: Some(1), ..default() });
    run_until(&mut [&mut app], "a zombie spawned", |apps| !zombies(apps[0]).is_empty());
    let before = zombie_gap(&mut app);
    run_for(&mut [&mut app], Duration::from_secs(1));
    // Twice this fast would mean zombies are simulated twice per tick.
    let approached = before - zombie_gap(&mut app);
    assert!((1.0..4.0).contains(&approached), "came {approached} m closer in one second");
}

/// Watches a walking zombie as drawn by the last app, on many more frames than
/// there are ticks or server updates. Returns the share it stood still in.
fn frozen_frames(apps: &mut [&mut App]) -> f32 {
    const FRAMES: u32 = 200;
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
    let mut solo = headless_client(GameMode::Solo, DevOptions { max_zombies: Some(1), ..default() });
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

fn select_rifle(app: &mut App) {
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Digit2);
}

fn set_trigger(app: &mut App, down: bool) {
    let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    if down { buttons.press(MouseButton::Left) } else { buttons.release(MouseButton::Left) }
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
    assert!(pressed.elapsed() < Duration::from_millis(100), "took {:?}", pressed.elapsed());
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
    server.world_mut().resource_mut::<ZombieConfig>().health = 1_000_000;
    let mut bait = online(&address, DevOptions::default());
    run_until(&mut [&mut server, &mut bait], "the bait joined", |apps| player_count(apps[1]) == 1);
    put::<With<Player>>(&mut server, -1.5, -6.5);
    let mut shooter = online(&address, DevOptions { lag_ms: 200, ..default() });
    take_controls(&mut shooter);
    let apps = &mut [&mut server, &mut bait, &mut shooter];
    run_until(apps, "the shooter sees the zombie", |apps| {
        position::<With<Predicted>>(apps[2]).is_some() && !zombies(apps[2]).is_empty()
    });
    let me = my_slot(apps[2]);
    let world = apps[0].world_mut();
    let mut players = world.query::<(&Player, &mut avian3d::prelude::Position)>();
    let (_, mut at) = players.iter_mut(world).find(|(player, _)| player.slot == me).unwrap();
    (at.0.x, at.0.z) = (-6.0, 7.0);
    select_rifle(apps[2]);
    // The shooter's view glides to where the server just put them; wait for it.
    run_for(apps, Duration::from_millis(3000));
    // From here it walks along the far wall towards the bait.
    put::<With<Zombie>>(apps[0], -10.5, -6.8);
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
    let mut app = headless_client(GameMode::Solo, DevOptions { max_zombies: Some(1), ..default() });
    take_controls(&mut app);
    run_until(&mut [&mut app], "a zombie spawned", |apps| !zombies(apps[0]).is_empty());
    select_rifle(&mut app);
    set_trigger(&mut app, true);
    run_until(&mut [&mut app], "a zombie was killed", |apps| {
        aim_at_zombie(apps[0]);
        of_slot::<Tally>(apps[0], 0).kills == 1
    });
    // The next one takes its place.
    set_trigger(&mut app, false);
    run_until(&mut [&mut app], "another one spawned", |apps| !zombies(apps[0]).is_empty());
}
