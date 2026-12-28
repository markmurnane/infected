//! Authoritative game logic. The dedicated server binary and the client's solo
//! mode both run exactly this plugin.

mod combat;
#[cfg(feature = "dedicated")]
pub mod dedicated;
#[cfg(feature = "dedicated")]
mod join_http;
mod nav;
mod zombies;

use avian3d::prelude::*;
use bevy::prelude::*;
use lightyear::prelude::input::native::ActionState;
use lightyear::prelude::server::*;
use lightyear::prelude::*;
use shared::config::WeaponsConfig;
use shared::movement::{PLAYER_HEIGHT, player_physics};
use shared::protocol::{Player, PlayerInput, PlayerLook, Tally};
use shared::weapons::Loadout;
use shared::{MAX_PLAYERS, SEND_INTERVAL, map};

#[derive(Default)]
pub struct GameServerPlugin {
    /// Lowers the number of zombies alive at once, for testing.
    pub max_zombies: Option<usize>,
}

impl Plugin for GameServerPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ReplicationMetadata::new(SEND_INTERVAL));
        app.add_plugins(zombies::ZombiePlugin { max_zombies: self.max_zombies });
        app.add_plugins(combat::CombatPlugin);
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
    let feet = map::spawn_point(slot);
    commands.spawn((
        Player { slot },
        PlayerLook::default(),
        Loadout::new(&weapons),
        Tally::default(),
        ActionState::<PlayerInput>::default(),
        // A little above the floor, so the body never starts inside it.
        Position(feet + Vec3::Y * (PLAYER_HEIGHT / 2.0 + 0.05)),
        Rotation::default(),
        LinearVelocity::ZERO,
        player_physics(),
        Replicate::to_clients(NetworkTarget::All),
        PredictionTarget::to_clients(NetworkTarget::Single(peer)),
        InterpolationTarget::to_clients(NetworkTarget::AllExceptSingle(peer)),
        // Despawns the player when its client disconnects.
        ControlledBy { owner: connected.entity, lifetime: default() },
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_reused_and_capped() {
        assert_eq!(free_slot([].into_iter()), Some(0));
        assert_eq!(free_slot([0, 2].into_iter()), Some(1));
        assert_eq!(free_slot([0, 1, 2, 3].into_iter()), None);
    }
}
