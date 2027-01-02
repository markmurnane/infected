//! Sells weapons, ammo and the door.

use avian3d::prelude::*;
use bevy::prelude::*;
use lightyear::prelude::input::native::ActionState;
use shared::config::WeaponsConfig;
use shared::protocol::{PlayerInput, PlayerLook, Tally};
use shared::rounds::MatchState;
use shared::shop::{EconomyConfig, Goods, offer};
use shared::survival::{Life, SurvivalConfig, revive_target};
use shared::weapons::{Loadout, use_weapons};

pub struct ShopPlugin;

impl Plugin for ShopPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, sell.after(use_weapons));
    }
}

/// Repeated requests are harmless: whatever was bought is no longer offered.
/// Next to a downed player the button helps them instead.
fn sell(
    economy: Res<EconomyConfig>,
    weapons: Res<WeaponsConfig>,
    survival: Res<SurvivalConfig>,
    mut state: Single<&mut MatchState>,
    mut players: Query<(&Position, &ActionState<PlayerInput>, &Life, &mut Loadout, &mut Tally)>,
) {
    let downed: Vec<_> = players
        .iter()
        .filter(|(_, _, life, ..)| **life == Life::Downed)
        .map(|(position, ..)| ((), position.0))
        .collect();
    for (position, input, life, mut loadout, mut tally) in &mut players {
        let wants = life.filter(&input.0).interact;
        if !wants || revive_target(position.0, downed.iter().copied(), &survival).is_some() {
            continue;
        }
        let look = PlayerLook::sanitized(input.0.yaw, input.0.pitch);
        let Some(offer) = offer(position.0, look, &loadout, state.door_open, &economy, &weapons) else {
            continue;
        };
        let Some(points) = tally.points.checked_sub(offer.price) else {
            continue;
        };
        tally.points = points;
        match offer.goods {
            Goods::Weapon(kind) => loadout.give(kind, &weapons),
            Goods::Ammo(kind) => loadout.refill(kind, &weapons),
            Goods::Door => state.door_open = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::weapons::WeaponKind;

    /// Two players with `points` each, both at the door and pressing the button.
    fn world(points: u32) -> (World, [Entity; 2], Entity) {
        let mut world = World::new();
        world.insert_resource(EconomyConfig::embedded());
        world.insert_resource(WeaponsConfig::embedded());
        world.insert_resource(SurvivalConfig::embedded());
        let state = world.spawn(MatchState::default()).id();
        let loadout = Loadout::new(&WeaponsConfig::embedded());
        // Looking towards +X, at the door.
        let input = PlayerInput { interact: true, yaw: -core::f32::consts::FRAC_PI_2, ..Default::default() };
        let players = [-1.0, 1.0].map(|z| {
            let tally = Tally { points, ..Default::default() };
            world
                .spawn((
                    Position(Vec3::new(-1.0, 0.9, z)),
                    ActionState(input.clone()),
                    Life::Up,
                    loadout,
                    tally,
                ))
                .id()
        });
        (world, players, state)
    }

    fn points(world: &World, player: Entity) -> u32 {
        world.get::<Tally>(player).unwrap().points
    }

    #[test]
    fn the_door_is_paid_for_once() {
        let (mut world, players, state) = world(800);
        for _ in 0..3 {
            world.run_system_cached(sell).unwrap();
        }
        assert!(world.get::<MatchState>(state).unwrap().door_open);
        let mut left = players.map(|player| points(&world, player));
        left.sort();
        assert_eq!(left, [50, 800]);
    }

    #[test]
    fn only_players_on_their_feet_buy_and_helping_comes_first() {
        let (mut world, [one, two], state) = world(800);
        for (life, at) in [(Life::Downed, 1.0), (Life::Dead, 1.0), (Life::Downed, -0.4)] {
            // The other one is either too far away to help, or close enough.
            *world.get_mut::<Life>(one).unwrap() = life;
            world.get_mut::<Position>(two).unwrap().0.z = at;
            world.get_mut::<ActionState<PlayerInput>>(two).unwrap().0.interact = at < 0.0;
            world.run_system_cached(sell).unwrap();
            assert!(!world.get::<MatchState>(state).unwrap().door_open);
        }
    }

    #[test]
    fn nothing_is_sold_on_credit() {
        let (mut world, players, state) = world(749);
        world.run_system_cached(sell).unwrap();
        assert!(!world.get::<MatchState>(state).unwrap().door_open);
        assert_eq!(players.map(|player| points(&world, player)), [749, 749]);
    }

    #[test]
    fn a_held_button_buys_a_weapon_but_no_needless_ammo() {
        let (mut world, [player, other], _) = world(5000);
        world.despawn(other);
        // In front of the rifle, looking towards -Z.
        world.get_mut::<Position>(player).unwrap().0 = Vec3::new(6.9, 0.9, -0.5);
        world.get_mut::<ActionState<PlayerInput>>(player).unwrap().0.yaw = 0.0;
        for _ in 0..10 {
            world.run_system_cached(sell).unwrap();
        }
        assert_eq!(points(&world, player), 4000);
        assert!(world.get::<Loadout>(player).unwrap().owns(WeaponKind::Rifle));
    }
}
