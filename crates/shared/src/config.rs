//! Tuning data from `assets/config`, compiled into both sides.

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
    }
}
