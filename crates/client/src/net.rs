//! Connects to a match, or hosts one in-process for solo play, and sets up the
//! local player. Contains no rendering, so tests can run it headless.

use crate::DevOptions;
use crate::input::InputPlugin;
use avian3d::prelude::Position;
use bevy::prelude::*;
use core::net::{Ipv4Addr, SocketAddr};
use core::time::Duration;
use lightyear::frame_interpolation::{FrameInterpolate, FrameInterpolationPlugin};
use lightyear::netcode::ConnectToken;
use lightyear::prelude::client::*;
use lightyear::prelude::server::{ServerPlugins, Started};
use lightyear::prelude::*;
use shared::join::{JoinTicket, from_hex};
use shared::movement::player_physics;
use shared::protocol::Player;
use shared::zombie::Zombie;
use shared::{SharedPlugin, tick_duration};

pub enum GameMode {
    Solo,
    Online {
        /// `host:port`, as typed by the player.
        server: String,
        ticket: JoinTicket,
    },
}

/// Player-facing connection state.
#[derive(Resource, Clone, Debug, PartialEq)]
pub enum ConnectionStatus {
    Connecting,
    Connected,
    Failed(String),
}

/// The link entity, whose components hold ping statistics.
#[derive(Resource)]
pub struct ClientLink(pub Entity);

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);

pub struct NetPlugin {
    pub mode: GameMode,
    pub dev: DevOptions,
}

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        let solo = matches!(self.mode, GameMode::Solo);
        // Same order as lightyear's host-client setup: server plugins first.
        if solo {
            app.add_plugins(ServerPlugins { tick_duration: tick_duration() });
        }
        app.add_plugins(ClientPlugins { tick_duration: tick_duration() });
        app.add_plugins(SharedPlugin);
        if solo {
            app.add_plugins(::server::GameServerPlugin { options: self.dev.game });
            app.add_observer(smooth_solo_zombie);
        }
        if !app.is_plugin_added::<FrameInterpolationPlugin>() {
            app.add_plugins(FrameInterpolationPlugin);
        }
        app.insert_resource(self.dev);
        app.insert_resource(ConnectionStatus::Connecting);
        app.insert_resource(PredictionManager::default());
        // A shooter should feel instant: cover all latency with prediction.
        app.insert_resource(
            InputTimelineConfig::default().with_input_delay(InputDelayConfig::no_input_delay()),
        );
        app.add_plugins(InputPlugin);
        app.add_observer(setup_predicted_player);
        app.add_observer(on_connected);
        app.add_observer(on_disconnected);
        app.add_systems(Update, (give_up_connecting, snap_after_teleport));

        let link = match &self.mode {
            GameMode::Solo => spawn_solo(app),
            GameMode::Online { server, ticket } => {
                match spawn_online(app.world_mut(), server, ticket, self.dev.lag_ms) {
                    Ok(link) => link,
                    Err(message) => {
                        app.insert_resource(ConnectionStatus::Failed(message));
                        return;
                    }
                }
            }
        };
        app.insert_resource(ClientLink(link));
        app.add_systems(Startup, move |mut commands: Commands| commands.trigger(Connect { entity: link }));
    }
}

/// A server with no transport, plus a client that lives in the same world.
fn spawn_solo(app: &mut App) -> Entity {
    let world = app.world_mut();
    let server = world.spawn((Name::from("Solo server"), Server)).id();
    let client = world.spawn((Name::from("Solo client"), Client, LinkOf { endpoint: server })).id();
    // lightyear stops a started server whose link is down, and links start out
    // down. Nothing will ever bring this one up, so do it here, in order.
    app.add_systems(PreStartup, move |mut commands: Commands| {
        commands.entity(server).insert(Linked);
        commands.entity(server).insert(Started);
    });
    client
}

fn spawn_online(world: &mut World, server: &str, ticket: &JoinTicket, lag_ms: u64) -> Result<Entity, String> {
    let token = from_hex(&ticket.token)
        .and_then(|bytes| ConnectToken::try_from_bytes(&bytes).ok())
        .ok_or("The server sent an invalid ticket")?;
    let netcode = NetcodeClient::new(Authentication::Token(token), NetcodeConfig::default())
        .map_err(|e| format!("Invalid ticket: {e}"))?;
    let lag = (lag_ms > 0).then(|| {
        RecvLinkConditioner::new(LinkConditionerConfig {
            incoming_latency: Duration::from_millis(lag_ms),
            incoming_jitter: Duration::from_millis(lag_ms / 10),
            ..default()
        })
    });
    // `localhost` may resolve to IPv6, which the server does not listen on.
    let host = server.replacen("localhost", "127.0.0.1", 1);
    let address = host.parse().unwrap_or(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 0));
    Ok(world
        .spawn((
            Name::from("Client"),
            Client,
            ReplicationReceiver,
            Link::default().with_conditioner(lag),
            PeerAddr(address),
            netcode,
            WebTransportClientIo {
                certificate_digest: ticket.cert_digest.clone(),
                target: Some(format!("https://{host}")),
            },
        ))
        .id())
}

/// The local player is simulated here too. In solo play the server already
/// attached the physics, and re-adding identical components is harmless.
fn setup_predicted_player(
    added: On<Add<(Player, Predicted)>>,
    players: Query<(), (With<Player>, With<Predicted>, Without<FrameInterpolate>)>,
    mut commands: Commands,
) {
    if players.contains(added.entity) {
        commands.entity(added.entity).insert((player_physics(), FrameInterpolate));
    }
}

/// Corrections are smoothed out over a moment, which looks wrong when the
/// server put the player somewhere else entirely.
fn snap_after_teleport(corrections: Query<(Entity, &VisualCorrection<Position>)>, mut commands: Commands) {
    for (player, correction) in &corrections {
        if correction.error.length() > 2.0 {
            commands.entity(player).remove::<VisualCorrection<Position>>();
        }
    }
}

/// Solo zombies are the server's own entities, which only move once per tick.
/// Online, interpolation already moves them every frame.
fn smooth_solo_zombie(added: On<Add<Zombie>>, mut commands: Commands) {
    commands.entity(added.entity).insert(FrameInterpolate);
}

fn on_connected(
    connected: On<Add<Connected>>,
    clients: Query<(), With<Client>>,
    mut status: ResMut<ConnectionStatus>,
) {
    if clients.contains(connected.entity) {
        info!("connected");
        *status = ConnectionStatus::Connected;
    }
}

fn on_disconnected(
    disconnected: On<Add<Disconnected>>,
    clients: Query<&Disconnected, With<Client>>,
    mut status: ResMut<ConnectionStatus>,
) {
    let Ok(Disconnected { reason }) = clients.get(disconnected.entity) else {
        return;
    };
    // `Unknown` is the initial state, before any attempt was made.
    if *reason != DisconnectedReason::Unknown && !matches!(*status, ConnectionStatus::Failed(_)) {
        *status = ConnectionStatus::Failed(match *status {
            ConnectionStatus::Connected => format!("Disconnected ({reason})"),
            _ => format!("Could not connect ({reason})"),
        });
    }
}

fn give_up_connecting(
    time: Res<Time<Real>>,
    link: Option<Res<ClientLink>>,
    mut waited: Local<Duration>,
    mut status: ResMut<ConnectionStatus>,
    mut commands: Commands,
) {
    if *status != ConnectionStatus::Connecting {
        return;
    }
    // The first frames can take seconds while shaders compile. The server had
    // no chance to be heard in that time, so it doesn't count.
    *waited += time.delta().min(Duration::from_millis(100));
    if *waited > CONNECT_TIMEOUT {
        *status = ConnectionStatus::Failed("Could not connect: the server did not answer".into());
        // Otherwise a late answer would start a game behind the error message.
        if let Some(link) = link {
            commands.trigger(Disconnect { entity: link.0 });
        }
    }
}
