//! Tuning data from `assets/config`, compiled into both sides.

use crate::weapons::WeaponKind;
use bevy::prelude::*;
use serde::Deserialize;

#[derive(Resource, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct PlayerConfig {
    pub walk_speed: f32,
    pub sprint_speed: f32,
    pub sprint_fov: f32,
    pub crawl_speed: f32,
    pub aim_speed: f32,
    pub ground_acceleration: f32,
    pub air_acceleration: f32,
    pub air_drag: f32,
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
    pub speed_variation: f32,
    pub turn_speed: f32,
    pub stop_distance: f32,
    pub attack: AttackConfig,
    pub tear_interval: f32,
    pub climb_time: f32,
    pub repath_interval: f32,
    pub max_active: usize,
    pub spawn_interval: f32,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct AttackConfig {
    pub damage: f32,
    pub reach: f32,
    pub windup: f32,
    pub interval: f32,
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
    pub sprint_out: f32,
    pub sprint_again: f32,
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
    pub spread: f32,
    pub aim_time: f32,
    pub zoom: f32,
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
        assert!(c.sprint_speed > c.walk_speed && c.walk_speed > c.aim_speed);
        assert!(c.aim_speed > c.crawl_speed && c.crawl_speed > 0.0);
        assert!((0.0..30.0).contains(&c.sprint_fov));
        assert!(c.air_drag < c.air_acceleration);
        assert!(c.gravity > 0.0 && c.jump_speed > 0.0);
    }

    #[test]
    fn embedded_zombie_config_is_valid() {
        let c = ZombieConfig::embedded();
        assert!((0.0..1.0).contains(&c.speed_variation));
        assert!(c.stop_distance > PLAYER_RADIUS + ZOMBIE_RADIUS);
        assert!(c.attack.reach > c.stop_distance);
        assert!(c.attack.windup < c.attack.interval);
        assert_eq!(c.max_active, 24);
    }

    #[test]
    fn embedded_weapons_config_is_valid() {
        let c = WeaponsConfig::embedded();
        for gun in [&c.pistol, &c.rifle] {
            assert!(gun.damage > 0 && gun.magazine > 0 && gun.range > 0.0);
            assert!((0.0..10.0).contains(&gun.spread) && gun.zoom >= 1.0 && gun.aim_time > 0.0);
            // Otherwise switching back and forth would fire faster.
            assert!(gun.draw_time > gun.fire_interval);
        }
        // A swing has to reach a zombie that has walked up to the player.
        assert!(c.melee.range > ZombieConfig::embedded().stop_distance);
    }
}
