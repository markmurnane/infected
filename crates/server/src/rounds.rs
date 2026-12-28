//! Runs the match: breaks, rounds, and starting over when asked to after a game
//! over, or once everyone has left.

use crate::nav::NavMap;
use crate::survival::new_life;
use crate::zombies::ZombieSystems;
use crate::{MatchOptions, start_tally};
use bevy::prelude::*;
use lightyear::prelude::input::native::ActionState;
use lightyear::prelude::*;
use shared::config::WeaponsConfig;
use shared::map;
use shared::protocol::{Player, PlayerInput, Tally};
use shared::rounds::{MatchState, RoundsConfig};
use shared::shop::EconomyConfig;
use shared::survival::SurvivalConfig;
use shared::zombie::Zombie;

pub struct RoundsPlugin;

impl Plugin for RoundsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(RoundsConfig::embedded());
        app.init_resource::<RoundClock>();
        app.add_systems(Startup, create_match);
        app.add_systems(FixedUpdate, (reset_match, run_rounds, open_nav).chain().before(ZombieSystems));
    }
}

/// What the server knows about the round beyond [`MatchState`].
#[derive(Resource, Default)]
pub struct RoundClock {
    /// Zombies of this round that have not appeared yet.
    pub to_spawn: u32,
    /// Seconds until the next round, during a break.
    pause: f32,
    /// Seconds since the game over.
    over_for: f32,
}

impl RoundClock {
    /// Moves the match along. `alive` is the number of zombies on the map.
    fn advance(
        &mut self,
        state: &mut MatchState,
        alive: u32,
        players: usize,
        dt: f32,
        config: &RoundsConfig,
    ) {
        if state.over {
            self.over_for += dt;
            return;
        }
        if state.zombies_left > 0 {
            state.zombies_left = self.to_spawn + alive;
            if state.zombies_left == 0 {
                self.pause = config.break_between;
            }
            return;
        }
        self.pause -= dt;
        if self.pause <= 0.0 {
            state.round += 1;
            self.to_spawn = config.zombie_count(state.round, players);
            state.zombies_left = self.to_spawn;
        }
    }
}

fn first_state(options: &MatchOptions) -> MatchState {
    MatchState { round: options.start_round.unwrap_or(1).max(1) - 1, ..default() }
}

fn create_match(options: Res<MatchOptions>, mut commands: Commands) {
    commands.spawn((first_state(&options), Replicate::to_clients(NetworkTarget::All)));
}

fn reset_match(
    mut players: Query<(Entity, &Player, &ActionState<PlayerInput>, &mut Tally)>,
    zombies: Query<Entity, With<Zombie>>,
    options: Res<MatchOptions>,
    (config, weapons, economy, survival): (
        Res<RoundsConfig>,
        Res<WeaponsConfig>,
        Res<EconomyConfig>,
        Res<SurvivalConfig>,
    ),
    mut clock: ResMut<RoundClock>,
    mut state: Single<&mut MatchState>,
    mut commands: Commands,
) {
    let again = state.over
        && clock.over_for >= survival.restart_delay
        && players.iter().any(|(_, _, input, _)| input.0.interact);
    if !again && !players.is_empty() {
        return;
    }
    zombies.iter().for_each(|zombie| commands.entity(zombie).despawn());
    state.set_if_neq(first_state(&options));
    *clock = RoundClock { pause: config.first_break, ..default() };
    for (player, &Player { slot }, _, mut tally) in &mut players {
        *tally = start_tally(&options, &economy);
        commands.entity(player).insert(new_life(slot, &weapons, &survival));
    }
}

fn run_rounds(
    time: Res<Time>,
    config: Res<RoundsConfig>,
    players: Query<(), With<Player>>,
    zombies: Query<(), With<Zombie>>,
    mut clock: ResMut<RoundClock>,
    mut state: Single<&mut MatchState>,
) {
    let players = players.iter().len();
    if players == 0 {
        return;
    }
    let mut next = **state;
    clock.advance(&mut next, zombies.iter().len() as u32, players, time.delta_secs(), &config);
    if next.round != state.round {
        info!("round {} with {} zombies", next.round, next.zombies_left);
    }
    state.set_if_neq(next);
}

/// Lets zombies through the doorway exactly when the door is open.
fn open_nav(state: Single<Ref<MatchState>>, mut nav: ResMut<NavMap>, mut was_open: Local<bool>) {
    if state.is_changed() && state.door_open != *was_open {
        *was_open = state.door_open;
        *nav = nav_for(state.door_open);
    }
}

pub fn nav_for(door_open: bool) -> NavMap {
    let mut boxes = map::boxes();
    if !door_open {
        boxes.push(map::door());
    }
    NavMap::build(&boxes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 64.0;

    /// Plays with a crowd that is spawned and killed one per tick, and returns
    /// how many zombies each round had.
    fn play(rounds: usize, players: usize) -> Vec<u32> {
        let config = RoundsConfig::embedded();
        let mut state = MatchState::default();
        let mut clock = RoundClock { pause: config.first_break, ..default() };
        let (mut alive, mut killed, mut totals) = (0, 0, Vec::new());
        while totals.len() < rounds {
            let before = state;
            clock.advance(&mut state, alive, players, DT, &config);
            if before.zombies_left > 0 && state.zombies_left == 0 {
                totals.push(killed);
                killed = 0;
            }
            if alive > 0 {
                alive -= 1;
                killed += 1;
            } else if clock.to_spawn > 0 {
                clock.to_spawn -= 1;
                alive += 1;
            }
        }
        totals
    }

    #[test]
    fn a_round_ends_when_all_its_zombies_are_dead() {
        assert_eq!(play(3, 1), [6, 9, 12]);
        assert_eq!(play(2, 2), [9, 14]);
    }

    #[test]
    fn breaks_last_as_long_as_configured() {
        let config = RoundsConfig::embedded();
        let mut state = MatchState::default();
        let mut clock = RoundClock { pause: config.first_break, ..default() };
        let wait = |state: &mut MatchState, clock: &mut RoundClock| {
            let round = state.round;
            (1..).find(|_| {
                clock.advance(state, 0, 1, DT, &config);
                state.round != round
            })
        };
        let ticks = |seconds: f32| Some((seconds / DT) as i32);
        assert_eq!(wait(&mut state, &mut clock), ticks(config.first_break));
        assert_eq!((state.round, state.zombies_left), (1, 6));
        // Everything dies at once: one tick to notice, then the longer break.
        clock.to_spawn = 0;
        clock.advance(&mut state, 0, 1, DT, &config);
        assert_eq!(state.zombies_left, 0);
        assert_eq!(wait(&mut state, &mut clock), ticks(config.break_between));
        assert_eq!(state.round, 2);
    }

    #[test]
    fn zombies_left_counts_those_still_to_come() {
        let config = RoundsConfig::embedded();
        let mut state = MatchState { round: 9, zombies_left: 30, ..default() };
        let mut clock = RoundClock { to_spawn: 6, ..default() };
        clock.advance(&mut state, 24, 1, DT, &config);
        assert_eq!((state.round, state.zombies_left), (9, 30));
        clock.advance(&mut state, 20, 1, DT, &config);
        assert_eq!(state.zombies_left, 26);
    }

    #[test]
    fn nothing_happens_after_a_game_over() {
        let config = RoundsConfig::embedded();
        for zombies_left in [0, 5] {
            let mut state = MatchState { round: 4, zombies_left, over: true, ..default() };
            let mut clock = RoundClock::default();
            let before = state;
            (0..1000).for_each(|_| clock.advance(&mut state, 0, 1, DT, &config));
            assert_eq!(state, before);
            assert!(clock.over_for > 15.0);
        }
    }
}
