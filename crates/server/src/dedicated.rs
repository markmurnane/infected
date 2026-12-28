//! Headless dedicated server: one process hosts one match with one room code.

use crate::GameServerPlugin;
use crate::join_http::{JoinDesk, serve_joins};
use bevy::app::ScheduleRunnerPlugin;
use bevy::diagnostic::DiagnosticsPlugin;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use core::net::{Ipv4Addr, SocketAddr};
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use lightyear::netcode::{Key, generate_key};
use lightyear::prelude::server::*;
use lightyear::prelude::*;
use shared::protocol::{PROTOCOL_ID, Player};
use shared::{CONNECTION_TIMEOUT_SECS, MAX_PLAYERS, SharedPlugin, tick_duration};
use std::net::TcpListener;
use std::sync::Arc;

pub struct ServerOptions {
    /// Used for both UDP (WebTransport) and TCP (join endpoint). 0 picks one.
    pub port: u16,
    /// Generated when absent.
    pub room: Option<String>,
    /// Lowers the number of zombies alive at once, for testing.
    pub max_zombies: Option<usize>,
}

#[derive(Resource)]
struct PlayerCount(Arc<AtomicUsize>);

/// Where the server ended up listening.
#[derive(Resource, Clone, Debug)]
pub struct ServerInfo {
    pub port: u16,
    pub room: String,
}

pub fn build_app(options: ServerOptions) -> std::io::Result<App> {
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, options.port))?;
    let port = listener.local_addr()?.port();
    let room = shared::join::normalize_room(&options.room.unwrap_or_else(random_room));

    // A fresh certificate and key every start. Browsers only accept pinned
    // certificates valid for at most 14 days, so there is nothing to store.
    let certificate = Identity::self_signed(["localhost", "127.0.0.1"]).map_err(std::io::Error::other)?;
    let cert_digest = shared::join::to_hex(certificate.certificate_chain().as_slice()[0].hash().as_ref());
    let private_key: Key = generate_key();
    let players = Arc::new(AtomicUsize::new(0));

    serve_joins(
        listener,
        JoinDesk { room: room.clone(), cert_digest, private_key, players: players.clone() },
    );

    let mut app = App::new();
    app.add_plugins((
        // Poll faster than the tick rate, so ticks start on time.
        MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(4))),
        TransformPlugin,
        StatesPlugin,
        DiagnosticsPlugin,
        ServerPlugins { tick_duration: tick_duration() },
        SharedPlugin,
        GameServerPlugin { max_zombies: options.max_zombies },
    ));
    app.insert_resource(PlayerCount(players));
    app.insert_resource(ServerInfo { port, room });
    app.add_systems(PostUpdate, publish_player_count);

    let server = app
        .world_mut()
        .spawn((
            Name::from("Server"),
            LocalAddr(SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), port)),
            WebTransportEndpoint { certificate },
            NetcodeServer::new(NetcodeConfig {
                max_clients: MAX_PLAYERS,
                protocol_id: PROTOCOL_ID,
                private_key,
                client_timeout_secs: CONNECTION_TIMEOUT_SECS,
                // The address players type can differ from the one we bind. The
                // key is unique to this process, so tokens can't be used elsewhere.
                server_addr_check: false,
                ..default()
            }),
        ))
        .id();
    app.add_systems(Startup, move |mut commands: Commands| commands.trigger(Start { entity: server }));
    Ok(app)
}

fn publish_player_count(count: Res<PlayerCount>, players: Query<(), With<Player>>) {
    count.0.store(players.iter().len(), Ordering::Relaxed);
}

fn random_room() -> String {
    // No letters that are easily confused when read out loud or typed.
    const LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
    generate_key()[..4].iter().map(|b| LETTERS[*b as usize % LETTERS.len()] as char).collect()
}
