//! Tuning data from `assets/config`, compiled into both sides.

use crate::weapons::WeaponKind;
use bevy::prelude::*;
use serde::Deserialize;

#[derive(Resource, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct PlayerConfig {
    pub walk_speed: f32,
    pub sprint_speed: f32,
    pub ground_acceleration: f32,
    pub air_acceleration: f32,
    pub jump_speed: f32,
    pub gravity: f32,
    pub terminal_speed: f32,
}

impl PlayerConfig {
    pub fn embedded() -> Self {
        ron::from_str(include_str!("../../../assets/config/player.ron"))
            .expect("assets/config/player.ron is invalid")
    }
}

/// See `assets/config/zombie.ron` for what each value means.
#[derive(Resource, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct ZombieConfig {
    pub health: u32,
    pub speed: f32,
    pub speed_variation: f32,
    pub turn_speed: f32,
    pub stop_distance: f32,
    pub repath_interval: f32,
    pub max_active: usize,
    pub spawn_interval: f32,
    pub min_spawn_distance: f32,
}

impl ZombieConfig {
    pub fn embedded() -> Self {
        ron::from_str(include_str!("../../../assets/config/zombie.ron"))
            .expect("assets/config/zombie.ron is invalid")
    }
}

/// See `assets/config/weapons.ron` for what each value means.
#[derive(Resource, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct WeaponsConfig {
    pub pistol: GunConfig,
    pub rifle: GunConfig,
    pub melee: MeleeConfig,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct GunConfig {
    pub automatic: bool,
    pub damage: u32,
    pub range: f32,
    pub fire_interval: f32,
    pub magazine: u16,
    pub reserve: u16,
    pub reload_time: f32,
    pub draw_time: f32,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct MeleeConfig {
    pub damage: u32,
    pub range: f32,
    pub angle: f32,
    pub interval: f32,
}

impl WeaponsConfig {
    pub fn embedded() -> Self {
        ron::from_str(include_str!("../../../assets/config/weapons.ron"))
            .expect("assets/config/weapons.ron is invalid")
    }

    pub fn gun(&self, kind: WeaponKind) -> &GunConfig {
        match kind {
            WeaponKind::Pistol => &self.pistol,
            WeaponKind::Rifle => &self.rifle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::PLAYER_RADIUS;
    use crate::zombie::ZOMBIE_RADIUS;

    #[test]
    fn embedded_player_config_is_valid() {
        let c = PlayerConfig::embedded();
        assert!(c.sprint_speed > c.walk_speed && c.walk_speed > 0.0);
        assert!(c.gravity > 0.0 && c.jump_speed > 0.0);
    }

    #[test]
    fn embedded_zombie_config_is_valid() {
        let c = ZombieConfig::embedded();
        assert!(c.speed > 0.0 && (0.0..1.0).contains(&c.speed_variation));
        // Players must be able to outrun the fastest zombie.
        assert!(c.speed * (1.0 + c.speed_variation) < PlayerConfig::embedded().sprint_speed);
        assert!(c.stop_distance > PLAYER_RADIUS + ZOMBIE_RADIUS);
        assert_eq!(c.max_active, 24);
        assert!(c.health > 0);
    }

    #[test]
    fn embedded_weapons_config_is_valid() {
        let c = WeaponsConfig::embedded();
        for gun in [&c.pistol, &c.rifle] {
            assert!(gun.damage > 0 && gun.magazine > 0 && gun.range > 0.0);
            // Otherwise switching back and forth would fire faster.
            assert!(gun.draw_time > gun.fire_interval);
        }
        // A swing has to reach a zombie that has walked up to the player.
        assert!(c.melee.range > ZombieConfig::embedded().stop_distance);
    }
}
