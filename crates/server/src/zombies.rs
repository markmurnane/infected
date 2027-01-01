//! Zombie spawning and chasing. They walk on the navmesh rather than using
//! physics, which keeps a full crowd cheap in the browser.

use crate::MatchOptions;
use crate::combat::{Health, Trail};
use crate::nav::NavMap;
use crate::rounds::{RoundClock, nav_for};
use crate::survival::Claws;
use crate::windows::{Entering, enter, repair};
use avian3d::prelude::*;
use bevy::prelude::*;
use core::f32::consts::{PI, TAU};
use lightyear::prelude::*;
use rand::rngs::SmallRng;
use rand::seq::IteratorRandom;
use rand::{Rng, RngExt};
use shared::config::ZombieConfig;
use shared::protocol::Player;
use shared::rounds::{MatchState, RoundsConfig};
use shared::survival::Life;
use shared::windows::WINDOWS;
use shared::zombie::{Swings, ZOMBIE_HEIGHT, ZOMBIE_RADIUS, Zombie};

/// The most a zombie can be moved by others getting in its way, in m/s.
const PUSH_SPEED: f32 = 8.0;

/// Everything that moves zombies.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ZombieSystems;

pub struct ZombiePlugin;

impl Plugin for ZombiePlugin {
    fn build(&self, app: &mut App) {
        let config = ZombieConfig::embedded();
        let options = app.world().resource::<MatchOptions>();
        let limit = options.max_zombies.unwrap_or(config.max_active).min(config.max_active);
        app.insert_resource(Spawner { limit, wait: 0.0, rng: rand::make_rng() });
        app.insert_resource(config);
        app.insert_resource(nav_for(false));
        app.add_systems(
            FixedUpdate,
            (spawn_zombies, choose_routes, walk, enter, repair).chain().in_set(ZombieSystems),
        );
    }
}

#[derive(Resource)]
struct Spawner {
    limit: usize,
    /// Seconds until the next spawn.
    wait: f32,
    rng: SmallRng,
}

/// Server-only state of one zombie.
#[derive(Component)]
pub struct Brain {
    pub speed: f32,
    pub yaw: f32,
    target: Option<Entity>,
    /// Corners still to visit, in reverse: the last one is next, the first one
    /// is the target.
    corners: Vec<Vec2>,
    /// Seconds until the next route.
    repath_in: f32,
}

impl Brain {
    fn new(speed: f32) -> Self {
        Self { speed, yaw: 0.0, target: None, corners: Vec::new(), repath_in: 0.0 }
    }
}

/// Everything about a zombie except its networking.
fn zombie(at: Vec2, speed: f32) -> impl Bundle {
    (
        Zombie,
        Brain::new(speed),
        RigidBody::Kinematic,
        // `walk` moves the body. Its velocity is only there for clients, whose
        // interpolation uses it.
        CustomPositionIntegration,
        Position(on_ground(at)),
        Rotation::default(),
    )
}

/// Body centre for a zombie standing at `at`.
fn on_ground(at: Vec2) -> Vec3 {
    Vec3::new(at.x, ZOMBIE_HEIGHT / 2.0, at.y)
}

fn spawn_zombies(
    time: Res<Time>,
    config: Res<ZombieConfig>,
    rounds: Res<RoundsConfig>,
    state: Single<&MatchState>,
    nav: Res<NavMap>,
    mut clock: ResMut<RoundClock>,
    mut spawner: ResMut<Spawner>,
    players: Query<(&Position, &Life), With<Player>>,
    zombies: Query<&Position, With<Zombie>>,
    mut commands: Commands,
) {
    spawner.wait -= time.delta_secs();
    if spawner.wait > 0.0 || clock.to_spawn == 0 || zombies.iter().len() >= spawner.limit {
        return;
    }
    let players = standing(&players);
    let zombies: Vec<Vec2> = zombies.iter().map(|p| p.xz()).collect();
    // With every point taken, this tries again next tick.
    let Some((window, at)) = choose_spawn(&players, &zombies, &nav, &mut spawner.rng) else {
        return;
    };
    spawner.wait = config.spawn_interval;
    clock.to_spawn -= 1;
    let variation = spawner.rng.random_range(-config.speed_variation..=config.speed_variation);
    commands.spawn((
        zombie(at, rounds.zombie_speed(state.round) * (1.0 + variation)),
        Health(rounds.zombie_health(state.round)),
        Trail::default(),
        (Claws::default(), Swings::default(), Entering::new(window)),
        Replicate::to_clients(NetworkTarget::All),
        InterpolationTarget::to_clients(NetworkTarget::All),
    ));
}

/// A random free spawn point outside a window from which some player can be
/// reached, so nothing comes in behind a closed door.
fn choose_spawn(
    players: &[Vec2],
    zombies: &[Vec2],
    nav: &NavMap,
    rng: &mut impl Rng,
) -> Option<(usize, Vec2)> {
    let players: Vec<Vec2> = players.iter().filter_map(|at| nav.closest(*at)).collect();
    WINDOWS
        .iter()
        .enumerate()
        .filter(|(_, window)| players.iter().any(|p| nav.route(window.inside(), *p).is_some()))
        .flat_map(|(index, window)| window.spawns().map(|at| (index, at)))
        .filter(|(_, at)| zombies.iter().all(|z| z.distance(*at) >= ZOMBIE_RADIUS * 2.0))
        .choose(rng)
}

/// Where the players are that zombies care about.
fn standing<F: bevy::ecs::query::QueryFilter>(players: &Query<(&Position, &Life), F>) -> Vec<Vec2> {
    players.iter().filter(|(_, life)| **life == Life::Up).map(|(at, _)| at.xz()).collect()
}

/// Sends each zombie after the standing player it can reach soonest.
fn choose_routes(
    time: Res<Time>,
    config: Res<ZombieConfig>,
    nav: Res<NavMap>,
    players: Query<(Entity, &Position, &Life), With<Player>>,
    mut zombies: Query<(&Position, &mut Brain), Without<Entering>>,
) {
    let mut reachable: Option<Vec<(Entity, Vec2)>> = None;
    for (position, mut brain) in &mut zombies {
        brain.repath_in -= time.delta_secs();
        let standing = |(.., life): (Entity, &Position, &Life)| *life == Life::Up;
        let target_gone = brain.target.is_some_and(|target| !players.get(target).is_ok_and(standing));
        if brain.repath_in > 0.0 && !target_gone {
            continue;
        }
        brain.repath_in = config.repath_interval;
        let nearest = reachable
            .get_or_insert_with(|| {
                let players = players.iter().filter(|player| standing(*player));
                players.filter_map(|(e, p, _)| Some((e, nav.closest(p.xz())?))).collect()
            })
            .iter()
            .filter_map(|&(player, at)| Some((player, nav.route(position.xz(), at)?)))
            .min_by(|(_, a), (_, b)| a.length.total_cmp(&b.length));
        match nearest {
            Some((player, route)) => {
                brain.target = Some(player);
                brain.corners = route.corners;
                brain.corners.reverse();
            }
            None => {
                brain.target = None;
                brain.corners.clear();
            }
        }
    }
}

fn walk(
    time: Res<Time>,
    config: Res<ZombieConfig>,
    nav: Res<NavMap>,
    players: Query<(&Position, &Life), (With<Player>, Without<Brain>)>,
    mut zombies: Query<
        (&mut Brain, &mut Position, &mut Rotation, &mut LinearVelocity, &mut AngularVelocity),
        Without<Entering>,
    >,
) {
    let dt = time.delta_secs();
    if dt == 0.0 {
        return;
    }
    let mut facing = Vec::new();
    let mut next = Vec::new();
    for (mut brain, position, ..) in &mut zombies {
        let target = brain.target.and_then(|target| players.get(target).ok()).map(|(p, _)| p.xz());
        let from = position.xz();
        let (to, direction) = step(from, target, &mut brain, config.stop_distance, dt);
        next.push(to);
        facing.push(direction);
    }

    let players = standing(&players);
    push_apart(&mut next, &players, config.stop_distance);

    for (((mut brain, position, rotation, velocity, spin), to), direction) in
        zombies.iter_mut().zip(next).zip(facing)
    {
        let from = position.xz();
        // Nobody is pushed aside in an instant, like when climbing in right in
        // front of a player, nor into a wall.
        let to = from + (to - from).clamp_length_max(PUSH_SPEED * dt);
        let to = nav.closest(to).unwrap_or(from);
        let turn = turn_towards(brain.yaw, direction, config.turn_speed * dt);
        brain.yaw = (brain.yaw + turn).rem_euclid(TAU);
        place(on_ground(to), Quat::from_rotation_y(brain.yaw), dt, (position, rotation, velocity, spin));
    }
}

/// Moves a zombie's body. Clients interpolate with the velocities.
pub fn place(
    to: Vec3,
    facing: Quat,
    dt: f32,
    (mut position, mut rotation, mut velocity, mut spin): (
        Mut<Position>,
        Mut<Rotation>,
        Mut<LinearVelocity>,
        Mut<AngularVelocity>,
    ),
) {
    velocity.set_if_neq(LinearVelocity((to - position.0) / dt));
    let turned = facing * rotation.0.inverse();
    // The same rotation the short way round.
    let turned = if turned.w < 0.0 { -turned } else { turned };
    let turning = if facing == rotation.0 { Vec3::ZERO } else { turned.to_scaled_axis() / dt };
    spin.set_if_neq(AngularVelocity(turning));
    position.set_if_neq(Position(to));
    rotation.set_if_neq(Rotation(facing));
}

/// One tick of walking, ignoring other bodies. Returns the new position and
/// the direction to face.
fn step(from: Vec2, target: Option<Vec2>, brain: &mut Brain, stop_distance: f32, dt: f32) -> (Vec2, Vec2) {
    let Some(target) = target else {
        return (from, Vec2::ZERO);
    };
    let mut distance = brain.speed * dt;
    // One corner left means nothing is in the way of the target.
    if brain.corners.len() <= 1 {
        let gap = from.distance(target) - stop_distance;
        if gap <= 0.0 {
            return (from, target - from);
        }
        distance = distance.min(gap);
        // Keep up with the target between routes.
        if let Some(last) = brain.corners.first_mut() {
            *last = target;
        }
    }
    let to = follow(from, &mut brain.corners, distance);
    let direction = if to.distance_squared(from) > 1e-8 { to - from } else { target - from };
    (to, direction)
}

/// Walks `distance` along the corners, dropping the ones it passes.
fn follow(mut at: Vec2, corners: &mut Vec<Vec2>, mut distance: f32) -> Vec2 {
    while let Some(&corner) = corners.last() {
        let gap = at.distance(corner);
        if gap > distance {
            return at + (corner - at) * (distance / gap);
        }
        at = corner;
        distance -= gap;
        corners.pop();
    }
    at
}

/// Moves overlapping zombies away from each other, and keeps them `clearance`
/// away from players even when the crowd behind them pushes.
pub fn push_apart(zombies: &mut [Vec2], players: &[Vec2], clearance: f32) {
    // Direction from b to a, even if they are in exactly the same place.
    let away = |a: Vec2, b: Vec2, i: usize| (a - b).try_normalize().unwrap_or(Vec2::from_angle(i as f32));
    // A few rounds, because pushing one pair apart can squeeze another.
    for _ in 0..3 {
        for i in 1..zombies.len() {
            for j in 0..i {
                let (a, b) = (zombies[i], zombies[j]);
                let overlap = ZOMBIE_RADIUS * 2.0 - a.distance(b);
                if overlap > 0.0 {
                    let push = away(a, b, i) * (overlap / 2.0);
                    zombies[i] += push;
                    zombies[j] -= push;
                }
            }
        }
        for (i, zombie) in zombies.iter_mut().enumerate() {
            for player in players {
                let overlap = clearance - zombie.distance(*player);
                if overlap > 0.0 {
                    *zombie += away(*zombie, *player, i) * overlap;
                }
            }
        }
    }
}

/// How far to turn this tick, at most `limit`. Yaw 0 faces -Z.
pub fn turn_towards(yaw: f32, direction: Vec2, limit: f32) -> f32 {
    if direction == Vec2::ZERO {
        return 0.0;
    }
    let wanted = f32::atan2(-direction.x, -direction.y);
    ((wanted - yaw + PI).rem_euclid(TAU) - PI).clamp(-limit, limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::time::Duration;
    use rand::SeedableRng;

    const DT: Duration = Duration::from_micros(15_625);

    /// The real behaviour and map, without networking, physics or spawning.
    fn world(players: &[Vec2], zombies: &[Vec2]) -> (World, Schedule, Vec<Entity>) {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(ZombieConfig::embedded());
        world.insert_resource(nav_for(true));
        let players = players
            .iter()
            .map(|at| world.spawn((Player { slot: 0 }, Life::Up, Position(on_ground(*at)))).id())
            .collect();
        for at in zombies {
            world.spawn((zombie(*at, 3.0), LinearVelocity::ZERO, AngularVelocity::ZERO));
        }
        let mut schedule = Schedule::default();
        schedule.add_systems((choose_routes, walk).chain());
        (world, schedule, players)
    }

    #[test]
    fn only_standing_players_are_chased() {
        let (near, far) = (Vec2::new(-8.0, 0.0), Vec2::new(-14.0, 6.0));
        let (mut world, mut schedule, players) = world(&[near, far], &[Vec2::new(-6.0, 0.0)]);
        run(&mut world, &mut schedule, 2.0);
        assert!(positions(&mut world)[0].distance(near) < 1.2);
        *world.get_mut::<Life>(players[0]).unwrap() = Life::Downed;
        run(&mut world, &mut schedule, 5.0);
        assert!(positions(&mut world)[0].distance(far) < 1.2);
        // With nobody left to chase, it stays where it is.
        *world.get_mut::<Life>(players[1]).unwrap() = Life::Dead;
        let before = positions(&mut world)[0];
        run(&mut world, &mut schedule, 1.0);
        assert_eq!(positions(&mut world)[0], before);
    }

    /// Runs for `seconds`, checking every tick that nobody leaves the navmesh.
    fn run(world: &mut World, schedule: &mut Schedule, seconds: f32) {
        for _ in 0..(seconds / DT.as_secs_f32()) as usize {
            world.resource_mut::<Time>().advance_by(DT);
            schedule.run(world);
            let positions = positions(world);
            let nav = world.resource::<NavMap>();
            for at in positions {
                assert!(nav.contains(at), "a zombie left the walkable area at {at}");
            }
        }
    }

    fn positions(world: &mut World) -> Vec<Vec2> {
        world.query_filtered::<&Position, With<Zombie>>().iter(world).map(|p| p.xz()).collect()
    }

    #[test]
    fn a_zombie_walks_through_the_doorway_to_the_player() {
        let player = Vec2::new(-8.0, 3.0);
        // The far corner of the second room, behind its dividing wall.
        let (mut world, mut schedule, _) = world(&[player], &[Vec2::new(14.8, -6.8)]);
        run(&mut world, &mut schedule, 2.0);
        assert!(positions(&mut world)[0].distance(player) > 5.0, "arrived impossibly fast");
        run(&mut world, &mut schedule, 13.0);
        let gap = positions(&mut world)[0].distance(player);
        let stop = ZombieConfig::embedded().stop_distance;
        assert!((gap - stop).abs() < 0.05, "stopped {gap} m away");
    }

    #[test]
    fn a_full_crowd_gets_through_the_doorway_without_overlapping() {
        let player = Vec2::new(-8.0, 3.0);
        let crowd: Vec<Vec2> =
            (0..24).map(|i| Vec2::new(2.0 + (i % 5) as f32, -1.0 + (i / 5) as f32 * 1.2)).collect();
        let (mut world, mut schedule, _) = world(&[player], &crowd);
        run(&mut world, &mut schedule, 20.0);
        let at = positions(&mut world);
        for (i, a) in at.iter().enumerate() {
            assert!(a.distance(player) < 5.0, "zombie {i} got stuck at {a}");
            assert!(
                a.distance(player) > ZombieConfig::embedded().stop_distance - 0.1,
                "zombie {i} was pushed too close"
            );
            for b in &at[..i] {
                assert!(a.distance(*b) > ZOMBIE_RADIUS * 1.5, "zombies overlap at {a} and {b}");
            }
        }
    }

    #[test]
    fn the_nearest_player_is_chased_by_walking_distance() {
        // Just behind the wall, but a long way round, against further away in
        // the same room.
        let behind_wall = Vec2::new(-0.8, 7.0);
        let same_room = Vec2::new(6.0, 7.0);
        let (mut world, mut schedule, players) = world(&[behind_wall, same_room], &[Vec2::new(0.8, 7.0)]);
        run(&mut world, &mut schedule, 0.1);
        let target = |world: &mut World| world.query::<&Brain>().single(world).unwrap().target;
        assert_eq!(target(&mut world), Some(players[1]));

        // When that player leaves, the zombie goes after the other one.
        world.despawn(players[1]);
        run(&mut world, &mut schedule, 0.1);
        assert_eq!(target(&mut world), Some(players[0]));
        world.despawn(players[0]);
        run(&mut world, &mut schedule, 0.5);
        assert_eq!(target(&mut world), None);
    }

    #[test]
    fn a_player_on_a_crate_is_surrounded() {
        let on_crate = Vec2::new(-4.0, -4.0);
        let (mut world, mut schedule, _) = world(&[on_crate], &[Vec2::new(-14.0, 0.0), Vec2::new(4.0, 6.0)]);
        run(&mut world, &mut schedule, 10.0);
        for at in positions(&mut world) {
            assert!(at.distance(on_crate) < 2.2, "gave up at {at}");
        }
    }

    #[test]
    fn zombies_come_through_free_windows_of_open_rooms() {
        let mut rng = SmallRng::seed_from_u64(1);
        let player = Vec2::new(-14.0, 6.0);
        let mut windows = |nav: &NavMap| {
            let chosen = (0..300).map(|_| choose_spawn(&[player], &[], nav, &mut rng).unwrap().0);
            chosen.collect::<std::collections::BTreeSet<_>>()
        };
        let all: Vec<usize> = (0..WINDOWS.len()).collect();
        let west: Vec<usize> = all.iter().copied().filter(|i| WINDOWS[*i].at.x < 0.0).collect();
        assert!(windows(&nav_for(true)).into_iter().eq(all));
        // Nothing comes in behind the closed door.
        assert!(windows(&nav_for(false)).into_iter().eq(west));

        let nav = nav_for(true);
        let taken: Vec<Vec2> = WINDOWS.iter().flat_map(|window| window.spawns()).collect();
        assert_eq!(choose_spawn(&[player], &taken, &nav, &mut rng), None);
        assert_eq!(choose_spawn(&[player], &taken[1..], &nav, &mut rng), Some((0, taken[0])));
    }

    #[test]
    fn turning_takes_the_short_way_and_is_limited() {
        // Yaw 0 faces -Z, a quarter turn faces -X, the same as for players.
        assert!((turn_towards(0.0, Vec2::NEG_X, PI) - PI / 2.0).abs() < 1e-5);
        assert_eq!(turn_towards(0.0, Vec2::NEG_X, 0.1), 0.1);
        assert!(turn_towards(TAU - 0.1, Vec2::new(-0.1, -1.0), 1.0) > 0.0);
        assert_eq!(turn_towards(1.0, Vec2::ZERO, 1.0), 0.0);
    }
}
