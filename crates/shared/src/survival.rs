//! Health, being downed, and revives. See `assets/config/survival.ron`.

use crate::protocol::PlayerInput;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Resource, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct SurvivalConfig {
    pub health: f32,
    pub regen_delay: f32,
    pub regen_per_second: f32,
    pub mercy: f32,
    pub bleed_out: f32,
    pub revive_time: f32,
    pub revive_reach: f32,
    pub revive_health: f32,
    pub restart_delay: f32,
}

impl SurvivalConfig {
    pub fn embedded() -> Self {
        ron::from_str(include_str!("../../../assets/config/survival.ron"))
            .expect("assets/config/survival.ron is invalid")
    }
}

/// What a player is able to do. Clients predict with it, so it is kept apart
/// from the numbers in [`Vitals`], which change much more often.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Life {
    #[default]
    Up,
    /// On the ground: can crawl and shoot, and be revived.
    Downed,
    /// Out until the round ends.
    Dead,
}

impl Life {
    /// Eye height above the middle of the body.
    pub fn eye_offset(self) -> f32 {
        match self {
            Self::Up => crate::movement::EYE_OFFSET,
            Self::Downed | Self::Dead => -0.35,
        }
    }

    /// Drops everything a player in this state cannot do.
    pub fn filter(self, input: &PlayerInput) -> PlayerInput {
        let input = input.clone();
        match self {
            Self::Up => input,
            Self::Downed => PlayerInput {
                sprint: false,
                jump: false,
                melee: false,
                interact: false,
                interact_held: false,
                ..input
            },
            Self::Dead => PlayerInput { yaw: input.yaw, pitch: input.pitch, ..default() },
        }
    }
}

#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Vitals {
    pub health: f32,
    /// Seconds a downed player has left.
    pub bleed_out: f32,
    /// Seconds a downed player has been helped for.
    pub revive: f32,
}

impl Vitals {
    pub fn full(config: &SurvivalConfig) -> Self {
        Self { health: config.health, ..default() }
    }
}

/// The downed player that someone standing at `position` can help.
pub fn revive_target<T>(
    position: Vec3,
    downed: impl IntoIterator<Item = (T, Vec3)>,
    config: &SurvivalConfig,
) -> Option<T> {
    downed
        .into_iter()
        .map(|(player, at)| (player, at.distance(position)))
        .filter(|(_, distance)| *distance <= config.revive_reach)
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(player, _)| player)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ZombieConfig;

    #[test]
    fn embedded_survival_config_is_valid() {
        let c = SurvivalConfig::embedded();
        assert!(c.revive_health > 0.0 && c.revive_health <= c.health);
        assert!(c.revive_time < c.bleed_out);
        // One hit never downs a healthy player, but standing still does.
        let attack = ZombieConfig::embedded().attack;
        assert!(attack.damage < c.health);
        assert!(attack.damage / attack.interval > c.regen_per_second);
        assert!(c.mercy < attack.interval);
    }

    #[test]
    fn downed_players_can_only_crawl_and_shoot() {
        let all = PlayerInput {
            forward: 1,
            right: 1,
            sprint: true,
            jump: true,
            fire: true,
            aim: true,
            reload: true,
            melee: true,
            interact: true,
            interact_held: true,
            yaw: 1.0,
            ..default()
        };
        assert_eq!(Life::Up.filter(&all), all);
        let downed = Life::Downed.filter(&all);
        assert!(downed.fire && downed.aim && downed.reload && downed.forward == 1);
        assert!(!(downed.sprint || downed.jump || downed.melee || downed.interact || downed.interact_held));
        assert_eq!(Life::Dead.filter(&all), PlayerInput { yaw: 1.0, ..default() });
    }

    #[test]
    fn the_nearest_downed_player_in_reach_is_helped() {
        let c = SurvivalConfig::embedded();
        let downed = [('a', Vec3::X * 1.5), ('b', Vec3::NEG_X), ('c', Vec3::Z * 9.0)];
        assert_eq!(revive_target(Vec3::ZERO, downed, &c), Some('b'));
        assert_eq!(revive_target(Vec3::Z * 5.0, downed, &c), None);
    }
}
