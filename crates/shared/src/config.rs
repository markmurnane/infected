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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_player_config_is_valid() {
        let c = PlayerConfig::embedded();
        assert!(c.sprint_speed > c.walk_speed && c.walk_speed > 0.0);
        assert!(c.gravity > 0.0 && c.jump_speed > 0.0);
    }
}
