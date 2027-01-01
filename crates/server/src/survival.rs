//! Zombies hurting players, and players recovering, helping each other up or
//! dying.

use crate::windows::Entering;
use crate::zombies::ZombieSystems;
use avian3d::prelude::*;
use bevy::prelude::*;
use lightyear::prelude::input::native::ActionState;
use shared::config::{WeaponsConfig, ZombieConfig};
use shared::map;
use shared::movement::{EYE_OFFSET, PLAYER_HEIGHT};
use shared::protocol::{Player, PlayerInput};
use shared::rounds::MatchState;
use shared::survival::{Life, SurvivalConfig, Vitals, revive_target};
use shared::weapons::{Loadout, clear_line, use_weapons};
use shared::zombie::{Swings, Zombie};

pub struct SurvivalPlugin;

impl Plugin for SurvivalPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            (bring_back_the_dead, attack_players, tend_players, end_match)
                .chain()
                .after(ZombieSystems)
                .after(use_weapons),
        );
    }
}

/// Everything a player starts a life with.
pub fn new_life(slot: u8, weapons: &WeaponsConfig, survival: &SurvivalConfig) -> impl Bundle + use<> {
    (
        Life::Up,
        Vitals::full(survival),
        SinceHit(f32::INFINITY),
        Loadout::new(weapons),
        // A little above the floor, so the body never starts inside it.
        Position(map::spawn_point(slot) + Vec3::Y * (PLAYER_HEIGHT / 2.0 + 0.05)),
        LinearVelocity::ZERO,
    )
}

/// Seconds since a player was last hit.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SinceHit(f32);

/// A zombie's attack, in seconds.
#[derive(Component, Default)]
pub struct Claws {
    /// Until the swing that has started lands.
    lands_in: Option<f32>,
    /// Until the next swing may start.
    wait: f32,
}

#[derive(Debug, PartialEq)]
enum Swing {
    None,
    Starts,
    Lands,
}

impl Claws {
    /// Swings `interval` apart for as long as something is in reach.
    fn step(&mut self, in_reach: bool, interval: f32, windup: f32, dt: f32) -> Swing {
        self.wait -= dt;
        if let Some(left) = &mut self.lands_in {
            *left -= dt;
            if *left <= 0.0 {
                self.lands_in = None;
                return Swing::Lands;
            }
        } else if in_reach && self.wait <= 0.0 {
            self.lands_in = Some(windup);
            self.wait = interval;
            return Swing::Starts;
        }
        Swing::None
    }
}

/// Swings at the nearest player in reach, even through a window, or else at the
/// boards. The swing lands a moment later, on whoever is still there.
fn attack_players(
    time: Res<Time>,
    config: Res<ZombieConfig>,
    survival: Res<SurvivalConfig>,
    space: SpatialQuery,
    mut state: Single<&mut MatchState>,
    mut zombies: Query<(&Position, &mut Claws, &mut Swings, Option<&Entering>), With<Zombie>>,
    mut players: Query<(Entity, &Position, &mut Life, &mut Vitals, &mut SinceHit), With<Player>>,
) {
    let anyone = players.iter().any(|(_, _, life, ..)| *life == Life::Up);
    for (zombie, mut claws, mut swings, entering) in &mut zombies {
        let busy = entering.is_some_and(Entering::is_climbing);
        let victim = players
            .iter()
            .filter(|(_, _, life, ..)| !busy && **life == Life::Up)
            .map(|(player, at, ..)| (player, at.0, at.xz().distance(zombie.xz())))
            .filter(|(_, at, gap)| *gap <= config.attack.reach && (at.y - zombie.y).abs() < 2.0)
            // Heads are above crates, but not above walls.
            .filter(|(_, at, _)| {
                clear_line(&space, zombie.0 + Vec3::Y * EYE_OFFSET, *at + Vec3::Y * EYE_OFFSET)
            })
            .min_by(|(.., a), (.., b)| a.total_cmp(b))
            .map(|(player, ..)| player);
        let boarded = entering
            .and_then(|entering| entering.tears_at(zombie.xz()))
            .filter(|window| anyone && victim.is_none() && state.boards(*window) > 0);
        let interval = if victim.is_some() { config.attack.interval } else { config.tear_interval };
        let in_reach = victim.is_some() || boarded.is_some();
        match claws.step(in_reach, interval, config.attack.windup, time.delta_secs()) {
            Swing::None => {}
            Swing::Starts => swings.0 = swings.0.wrapping_add(1),
            Swing::Lands => {
                if let Some((_, _, mut life, mut vitals, mut since)) =
                    victim.and_then(|victim| players.get_mut(victim).ok())
                {
                    hurt(&mut life, &mut vitals, &mut since, config.attack.damage, &survival);
                } else if let Some(window) = boarded {
                    state.torn[window] += 1;
                }
            }
        }
    }
}

fn hurt(life: &mut Life, vitals: &mut Vitals, since: &mut SinceHit, damage: f32, config: &SurvivalConfig) {
    if *life != Life::Up || since.0 < config.mercy {
        return;
    }
    since.0 = 0.0;
    vitals.health = (vitals.health - damage).max(0.0);
    if vitals.health == 0.0 {
        *life = Life::Downed;
        *vitals = Vitals { bleed_out: config.bleed_out, ..default() };
    }
}

fn tend_players(
    time: Res<Time>,
    config: Res<SurvivalConfig>,
    mut players: Query<(Entity, &Position, &ActionState<PlayerInput>, &mut Life, &mut Vitals, &mut SinceHit)>,
) {
    let downed: Vec<(Entity, Vec3)> = players
        .iter()
        .filter(|(_, _, _, life, ..)| **life == Life::Downed)
        .map(|(player, at, ..)| (player, at.0))
        .collect();
    let helped: Vec<Entity> = players
        .iter()
        .filter(|(_, _, input, life, ..)| life.filter(&input.0).interact_held)
        .filter_map(|(_, at, ..)| revive_target(at.0, downed.iter().copied(), &config))
        .collect();
    for (player, _, _, mut life, mut vitals, mut since) in &mut players {
        let (mut next_life, mut next) = (*life, *vitals);
        recover(&mut next_life, &mut next, &mut since, helped.contains(&player), time.delta_secs(), &config);
        // Only what changed goes over the network.
        life.set_if_neq(next_life);
        vitals.set_if_neq(next);
    }
}

/// One tick of healing, bleeding out or being helped up.
fn recover(
    life: &mut Life,
    vitals: &mut Vitals,
    since: &mut SinceHit,
    helped: bool,
    dt: f32,
    config: &SurvivalConfig,
) {
    since.0 += dt;
    match life {
        Life::Up if since.0 >= config.regen_delay => {
            vitals.health = (vitals.health + config.regen_per_second * dt).min(config.health);
        }
        Life::Downed if helped => {
            vitals.revive += dt;
            if vitals.revive >= config.revive_time {
                *life = Life::Up;
                *vitals = Vitals { health: config.revive_health, ..default() };
                since.0 = 0.0;
            }
        }
        Life::Downed => {
            vitals.revive = 0.0;
            vitals.bleed_out -= dt;
            if vitals.bleed_out <= 0.0 {
                *life = Life::Dead;
                *vitals = Vitals::default();
            }
        }
        _ => {}
    }
}

/// Between rounds nobody has to sit out.
fn bring_back_the_dead(
    state: Single<&MatchState>,
    weapons: Res<WeaponsConfig>,
    survival: Res<SurvivalConfig>,
    players: Query<(Entity, &Player, &Life)>,
    mut commands: Commands,
) {
    if state.zombies_left > 0 || state.over {
        return;
    }
    for (player, &Player { slot }, life) in &players {
        if *life == Life::Dead {
            commands.entity(player).insert(new_life(slot, &weapons, &survival));
        }
    }
}

/// The match is lost when nobody is left standing to help the others.
fn end_match(mut state: Single<&mut MatchState>, mut players: Query<&mut Life, With<Player>>) {
    if state.over || players.is_empty() || players.iter().any(|life| *life == Life::Up) {
        return;
    }
    info!("game over in round {}", state.round);
    state.over = true;
    for mut life in &mut players {
        life.set_if_neq(Life::Dead);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 64.0;

    struct Patient(Life, Vitals, SinceHit, SurvivalConfig);

    impl Patient {
        fn new() -> Self {
            let config = SurvivalConfig::embedded();
            Self(Life::Up, Vitals::full(&config), SinceHit(f32::INFINITY), config)
        }

        fn hurt(&mut self, damage: f32) {
            hurt(&mut self.0, &mut self.1, &mut self.2, damage, &self.3);
        }

        fn wait(&mut self, seconds: f32, helped: bool) {
            for _ in 0..(seconds / DT).round() as u32 {
                recover(&mut self.0, &mut self.1, &mut self.2, helped, DT, &self.3);
            }
        }
    }

    #[test]
    fn health_returns_after_a_pause_and_stops_at_the_maximum() {
        let mut p = Patient::new();
        p.hurt(60.0);
        p.wait(p.3.regen_delay - 0.1, false);
        assert_eq!(p.1.health, 40.0);
        p.wait(1.1, false);
        assert!((p.1.health - 70.0).abs() < 2.0, "{}", p.1.health);
        // A new hit starts the pause again.
        p.hurt(10.0);
        let hurt = p.1.health;
        p.wait(1.0, false);
        assert_eq!(p.1.health, hurt);
        p.wait(20.0, false);
        assert_eq!(p.1.health, p.3.health);
    }

    #[test]
    fn hits_at_the_same_moment_count_once() {
        let mut p = Patient::new();
        for _ in 0..24 {
            p.hurt(34.0);
        }
        assert_eq!((p.0, p.1.health), (Life::Up, 66.0));
        p.wait(p.3.mercy + 0.05, false);
        p.hurt(34.0);
        p.wait(p.3.mercy + 0.05, false);
        p.hurt(34.0);
        assert_eq!(p.0, Life::Downed);
    }

    #[test]
    fn a_downed_player_bleeds_out() {
        let mut p = Patient::new();
        p.hurt(1000.0);
        assert_eq!((p.0, p.1.health, p.1.bleed_out), (Life::Downed, 0.0, p.3.bleed_out));
        p.hurt(1000.0);
        p.wait(p.3.bleed_out - 0.1, false);
        assert_eq!(p.0, Life::Downed);
        p.wait(0.2, false);
        assert_eq!(p.0, Life::Dead);
        // Too late for help.
        p.wait(10.0, true);
        assert_eq!(p.0, Life::Dead);
    }

    #[test]
    fn a_revive_has_to_be_uninterrupted() {
        let mut p = Patient::new();
        p.hurt(1000.0);
        p.wait(1.0, false);
        let left = p.1.bleed_out;
        p.wait(p.3.revive_time - 0.1, true);
        assert_eq!((p.0, p.1.bleed_out), (Life::Downed, left));
        p.wait(0.1, false);
        assert_eq!(p.1.revive, 0.0);
        p.wait(p.3.revive_time - 0.1, true);
        assert_eq!(p.0, Life::Downed);
        p.wait(0.2, true);
        assert_eq!((p.0, p.1.health), (Life::Up, p.3.revive_health));
    }

    #[test]
    fn swings_land_after_the_windup_and_repeat_at_the_interval() {
        let config = ZombieConfig::embedded();
        let mut claws = Claws::default();
        let mut times = |swing| {
            (0..(3.0 * config.attack.interval / DT) as u32)
                .filter(|_| claws.step(true, config.attack.interval, config.attack.windup, DT) == swing)
                .map(|tick| tick as f32 * DT)
                .collect::<Vec<_>>()
        };
        assert_eq!(times(Swing::Starts).len(), 3);
        let lands = times(Swing::Lands);
        assert!((lands[1] - lands[0] - config.attack.interval).abs() < 0.05, "{lands:?}");
        // Nobody in reach, no swings.
        let mut idle = Claws::default();
        assert!(
            (0..500)
                .all(|_| idle.step(false, config.attack.interval, config.attack.windup, DT) == Swing::None)
        );
    }

    fn lives(players: &[Life]) -> (World, Vec<Entity>) {
        let mut world = World::new();
        world.insert_resource(WeaponsConfig::embedded());
        world.insert_resource(SurvivalConfig::embedded());
        world.spawn(MatchState { round: 3, zombies_left: 5, ..default() });
        let players = players
            .iter()
            .enumerate()
            .map(|(slot, life)| world.spawn((Player { slot: slot as u8 }, *life)).id())
            .collect();
        (world, players)
    }

    fn over(world: &mut World) -> bool {
        world.run_system_cached(end_match).unwrap();
        world.query::<&MatchState>().single(world).unwrap().over
    }

    #[test]
    fn the_match_ends_when_nobody_is_standing() {
        assert!(!over(&mut lives(&[]).0));
        assert!(!over(&mut lives(&[Life::Downed, Life::Up, Life::Dead]).0));
        let (mut world, players) = lives(&[Life::Downed, Life::Dead]);
        assert!(over(&mut world));
        assert!(players.iter().all(|p| world.get::<Life>(*p) == Some(&Life::Dead)));
    }

    #[test]
    fn the_dead_return_when_the_round_is_over() {
        let (mut world, players) = lives(&[Life::Up, Life::Dead, Life::Downed]);
        let mut after = |left| {
            world.query::<&mut MatchState>().single_mut(&mut world).unwrap().zombies_left = left;
            world.run_system_cached(bring_back_the_dead).unwrap();
            players.iter().map(|p| *world.get::<Life>(*p).unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(after(1), [Life::Up, Life::Dead, Life::Downed]);
        assert_eq!(after(0), [Life::Up, Life::Up, Life::Downed]);
    }
}
