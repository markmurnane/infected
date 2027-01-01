//! How hard each round is. See `assets/config/rounds.ron`.

use crate::windows::{BOARDS, WINDOWS};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Health grows by a fixed amount until this round, and by a factor after it.
const COMPOUND_FROM: u32 = 10;

/// The state of the match, replicated to everyone. There is exactly one.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MatchState {
    /// 0 before the first round.
    pub round: u32,
    /// Zombies still to kill in this round. 0 during a break.
    pub zombies_left: u32,
    pub door_open: bool,
    /// Everyone is dead. The rest stays as it was, to look back at.
    pub over: bool,
    /// Boards missing from each window.
    pub torn: [u8; WINDOWS.len()],
}

impl MatchState {
    /// Boards left on a window.
    pub fn boards(&self, window: usize) -> u8 {
        BOARDS.saturating_sub(self.torn[window])
    }
}

#[derive(Resource, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct RoundsConfig {
    pub first_break: f32,
    pub break_between: f32,
    pub zombies: u32,
    pub zombies_per_round: u32,
    pub zombies_per_extra_player: f32,
    pub health: u32,
    pub health_per_round: u32,
    pub health_growth: f32,
    pub speed: f32,
    pub speed_per_round: f32,
    pub max_speed: f32,
}

impl RoundsConfig {
    pub fn embedded() -> Self {
        ron::from_str(include_str!("../../../assets/config/rounds.ron"))
            .expect("assets/config/rounds.ron is invalid")
    }

    /// Zombies to kill in a round, of which only some are alive at once.
    pub fn zombie_count(&self, round: u32, players: usize) -> u32 {
        let alone = self.zombies.saturating_add(self.zombies_per_round.saturating_mul(round.max(1) - 1));
        let extra = players.saturating_sub(1) as f32 * self.zombies_per_extra_player;
        (alone as f32 * (1.0 + extra)).round() as u32
    }

    pub fn zombie_health(&self, round: u32) -> u32 {
        let linear = round.clamp(1, COMPOUND_FROM) - 1;
        let base = (self.health + self.health_per_round * linear) as f32;
        // Saturates in the end, so very late rounds stay valid.
        (base * self.health_growth.powf(round.saturating_sub(COMPOUND_FROM) as f32)).round() as u32
    }

    pub fn zombie_speed(&self, round: u32) -> f32 {
        (self.speed + self.speed_per_round * (round.max(1) - 1) as f32).min(self.max_speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{PlayerConfig, ZombieConfig};

    #[test]
    fn rounds_grow_with_round_and_players() {
        let c = RoundsConfig::embedded();
        assert_eq!([1, 2, 3].map(|round| c.zombie_count(round, 1)), [6, 9, 12]);
        assert_eq!([1, 2, 3, 4].map(|players| c.zombie_count(1, players)), [6, 9, 12, 15]);
        // Later rounds are bigger than what may be alive at once.
        assert!(c.zombie_count(10, 1) as usize > ZombieConfig::embedded().max_active);
    }

    #[test]
    fn health_adds_up_first_and_compounds_later() {
        let c = RoundsConfig::embedded();
        assert_eq!([1, 2, 10].map(|round| c.zombie_health(round)), [100, 130, 370]);
        assert_eq!(c.zombie_health(11), 407);
        assert_eq!(c.zombie_health(12), 448);
    }

    #[test]
    fn every_round_is_at_least_as_hard_as_the_one_before() {
        let c = RoundsConfig::embedded();
        // Around round 170 health reaches the largest number there is.
        for round in 1..150 {
            assert!(c.zombie_count(round + 1, 1) > c.zombie_count(round, 1));
            assert!(c.zombie_health(round + 1) > c.zombie_health(round));
            assert!(c.zombie_speed(round + 1) >= c.zombie_speed(round));
        }
    }

    #[test]
    fn even_the_fastest_zombie_can_be_outrun() {
        let fastest = RoundsConfig::embedded().zombie_speed(1000);
        let variation = ZombieConfig::embedded().speed_variation;
        assert!(fastest * (1.0 + variation) < PlayerConfig::embedded().sprint_speed);
    }

    #[test]
    fn absurd_rounds_do_not_overflow() {
        let c = RoundsConfig::embedded();
        assert_eq!(c.zombie_health(u32::MAX), u32::MAX);
        assert!(c.zombie_count(u32::MAX, 4) > 0);
        assert_eq!(c.zombie_count(0, 1), c.zombie_count(1, 1));
    }
}
