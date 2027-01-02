//! Code that must be identical on the client and the server: the network
//! protocol, the map, tuning data and the movement simulation.

pub mod config;
pub mod join;
pub mod map;
pub mod movement;
pub mod props;
pub mod protocol;
pub mod rounds;
pub mod shop;
pub mod survival;
pub mod weapons;
pub mod windows;
pub mod zombie;

use avian3d::prelude::*;
use bevy::prelude::*;
use core::time::Duration;
use lightyear::avian3d::plugin::{AvianReplicationMode, LightyearAvianPlugin};

pub const TICK_RATE: f64 = 64.0;
pub const MAX_PLAYERS: usize = 4;
pub const DEFAULT_PORT: u16 = 5577;
/// How often the server sends world updates.
pub const SEND_INTERVAL: Duration = Duration::from_millis(33);
/// Silence tolerated before a connection is dropped. Browsers stop running
/// hidden tabs, so this is deliberately generous.
pub const CONNECTION_TIMEOUT_SECS: i32 = 15;

pub fn tick_duration() -> Duration {
    Duration::from_secs_f64(1.0 / TICK_RATE)
}

#[derive(PhysicsLayer, Default, Clone, Copy, Debug)]
pub enum GameLayer {
    #[default]
    World,
    Player,
    /// Keeps players in, but nothing else: bullets and zombies pass.
    Barrier,
}

/// Simulation shared by every mode. Add it after lightyear's plugins.
pub struct SharedPlugin;

impl Plugin for SharedPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(protocol::ProtocolPlugin);
        app.add_plugins(LightyearAvianPlugin {
            replication_mode: AvianReplicationMode::Position { sync_to_transform: false },
            ..default()
        });
        app.add_plugins(
            PhysicsPlugins::default()
                .build()
                // lightyear owns Position <-> Transform sync and smoothing.
                .disable::<PhysicsTransformPlugin>()
                .disable::<PhysicsInterpolationPlugin>()
                // Sleeping bodies interfere with rollback.
                .disable::<IslandPlugin>()
                .disable::<IslandSleepingPlugin>(),
        );
        // Characters apply their own gravity in `movement`.
        app.insert_resource(Gravity(Vec3::ZERO));
        app.insert_resource(config::PlayerConfig::embedded());
        app.insert_resource(shop::EconomyConfig::embedded());
        app.insert_resource(survival::SurvivalConfig::embedded());
        app.add_plugins((map::MapPlugin, movement::MovementPlugin, weapons::WeaponsPlugin));
    }
}
