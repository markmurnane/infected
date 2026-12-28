//! Runs real matches headless: a dedicated server and clients talking over
//! WebTransport on localhost, and the in-process solo server.

use ::client::DevOptions;
use ::client::join::request_ticket;
use ::client::net::{ConnectionStatus, GameMode, NetPlugin};
use ::server::dedicated::{ServerInfo, ServerOptions, build_app};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use lightyear::prelude::*;
use shared::protocol::Player;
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

fn start_server() -> (App, String) {
    let mut app = build_app(ServerOptions { port: 0, room: Some("TEST".into()) }).unwrap();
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
    let (mut server, address) = start_server();
    // One client walks, with 40 ms of extra delay so prediction has work to do.
    let mut walker = online(&address, DevOptions { bot: true, lag_ms: 40 });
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
    let (mut server, address) = start_server();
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
    let (_server, address) = start_server();
    assert_eq!(request_ticket(&address, "NOPE").unwrap_err(), "Wrong room code");
}

#[test]
fn solo_runs_the_server_logic_in_process() {
    let mut app = headless_client(GameMode::Solo, DevOptions { bot: true, lag_ms: 0 });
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
