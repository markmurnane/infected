//! Authoritative game logic. The dedicated server binary and the client's solo
//! mode both run exactly this plugin.

mod combat;
#[cfg(feature = "dedicated")]
pub mod dedicated;
#[cfg(feature = "dedicated")]
mod join_http;
mod nav;
mod rounds;
mod shop;
mod survival;
mod windows;
mod zombies;

use avian3d::prelude::*;
use bevy::prelude::*;
use lightyear::prelude::input::native::ActionState;
use lightyear::prelude::server::*;
use lightyear::prelude::*;
use shared::config::WeaponsConfig;
use shared::movement::player_physics;
use shared::protocol::{Player, PlayerInput, PlayerLook, Tally};
use shared::rounds::MatchState;
use shared::shop::EconomyConfig;
use shared::survival::{Life, SurvivalConfig};
use shared::{MAX_PLAYERS, SEND_INTERVAL};

#[derive(Default)]
pub struct GameServerPlugin {
    pub options: MatchOptions,
}

/// Shortcuts for testing a match. By default nothing is changed.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MatchOptions {
    /// Lowers the number of zombies alive at once.
    pub max_zombies: Option<usize>,
    pub start_round: Option<u32>,
    pub start_points: Option<u32>,
}

impl MatchOptions {
    pub const USAGE: &str = "[--zombies N] [--round N] [--points N]";

    /// Sets an option by name. Returns `None` if there is no such option or
    /// the value is not a number.
    pub fn set(&mut self, name: &str, value: &str) -> Option<()> {
        match name {
            "zombies" => self.max_zombies = Some(value.parse().ok()?),
            "round" => self.start_round = Some(value.parse().ok()?),
            "points" => self.start_points = Some(value.parse().ok()?),
            _ => return None,
        }
        Some(())
    }
}

impl Plugin for GameServerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ReplicationMetadata::new(SEND_INTERVAL));
        app.insert_resource(self.options);
        app.add_plugins((
            zombies::ZombiePlugin,
            combat::CombatPlugin,
            rounds::RoundsPlugin,
            shop::ShopPlugin,
            survival::SurvivalPlugin,
        ));
        app.add_observer(prepare_link);
        app.add_observer(spawn_player);
    }
}

fn prepare_link(link: On<Add<LinkOf>>, mut commands: Commands) {
    commands.entity(link.entity).insert(ReplicationSender);
}

/// Lowest player slot nobody is using.
pub fn free_slot(used: impl Iterator<Item = u8>) -> Option<u8> {
    let used: Vec<u8> = used.collect();
    (0..MAX_PLAYERS as u8).find(|slot| !used.contains(slot))
}

fn spawn_player(
    connected: On<Add<Connected>>,
    clients: Query<&RemoteId, With<ClientOf>>,
    players: Query<&Player>,
    weapons: Res<WeaponsConfig>,
    economy: Res<EconomyConfig>,
    survival: Res<SurvivalConfig>,
    options: Res<MatchOptions>,
    state: Query<&MatchState>,
    mut commands: Commands,
) {
    let Ok(&RemoteId(peer)) = clients.get(connected.entity) else {
        return;
    };
    let Some(slot) = free_slot(players.iter().map(|p| p.slot)) else {
        warn!("no free slot for {peer}; disconnecting");
        commands.trigger(Disconnect { entity: connected.entity });
        return;
    };
    info!("player {} joined ({peer})", slot + 1);
    let mut player = commands.spawn((
        Player { slot },
        PlayerLook::default(),
        survival::new_life(slot, &weapons, &survival),
        (start_tally(&options, &economy), windows::Repairs::default()),
        ActionState::<PlayerInput>::default(),
        Rotation::default(),
        player_physics(),
        Replicate::to_clients(NetworkTarget::All),
        PredictionTarget::to_clients(NetworkTarget::Single(peer)),
        InterpolationTarget::to_clients(NetworkTarget::AllExceptSingle(peer)),
        // Despawns the player when its client disconnects.
        ControlledBy { owner: connected.entity, lifetime: default() },
    ));
    // Too late for this match: wait with the others for the next one.
    if state.iter().any(|state| state.over) {
        player.insert(Life::Dead);
    }
}

fn start_tally(options: &MatchOptions, economy: &EconomyConfig) -> Tally {
    Tally { points: options.start_points.unwrap_or(economy.start_points), ..default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_set_by_name() {
        let mut options = MatchOptions::default();
        assert_eq!(options.set("round", "7"), Some(()));
        assert_eq!(options, MatchOptions { start_round: Some(7), ..default() });
        assert_eq!(options.set("points", "many"), None);
        assert_eq!(options.set("room", "7"), None);
    }

    #[test]
    fn slots_are_reused_and_capped() {
        assert_eq!(free_slot([].into_iter()), Some(0));
        assert_eq!(free_slot([0, 2].into_iter()), Some(1));
        assert_eq!(free_slot([0, 1, 2, 3].into_iter()), None);
    }
}
