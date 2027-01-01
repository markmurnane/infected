//! Zombies coming in through the windows, and players boarding them up.

use crate::zombies::{Brain, place, push_apart, turn_towards};
use avian3d::prelude::*;
use bevy::prelude::*;
use core::f32::consts::{PI, TAU};
use lightyear::prelude::input::native::ActionState;
use shared::config::ZombieConfig;
use shared::protocol::{PlayerInput, PlayerLook, Tally};
use shared::rounds::MatchState;
use shared::shop::EconomyConfig;
use shared::survival::{Life, SurvivalConfig, revive_target};
use shared::windows::{WINDOWS, Window, repair_target};
use shared::zombie::{ZOMBIE_HEIGHT, Zombie};

/// How high the middle of a zombie rises while climbing, and how far it leans
/// forward. Together they fit it through the opening.
const CLIMB_RISE: f32 = 0.75;
const CLIMB_LEAN: f32 = PI / 3.0;

/// A zombie that is not inside yet. Removed once it is, and from then on it
/// walks on the navmesh.
#[derive(Component, Debug)]
pub struct Entering {
    window: usize,
    /// How far it has climbed, from 0 to 1.
    climbed: Option<f32>,
}

impl Entering {
    pub fn new(window: usize) -> Self {
        Self { window, climbed: None }
    }

    pub fn is_climbing(&self) -> bool {
        self.climbed.is_some()
    }

    /// The window that a zombie standing at `at` can tear the boards off.
    pub fn tears_at(&self, at: Vec2) -> Option<usize> {
        (!self.is_climbing() && WINDOWS[self.window].in_front(at)).then_some(self.window)
    }
}

/// A zombie at a window, while deciding where it goes.
struct Outsider {
    at: Vec2,
    speed: f32,
    climbed: Option<f32>,
}

/// One tick of crowding around a window and climbing through it, one zombie at
/// a time.
fn crowd(window: &Window, zombies: &mut [Outsider], open: bool, climb_time: f32, dt: f32) {
    let spot = window.outside();
    for zombie in zombies.iter_mut() {
        zombie.at = zombie.at.move_towards(spot, zombie.speed * dt);
    }
    // Whoever climbs, or else the nearest one, makes the others give way.
    let climber = zombies.iter().position(|zombie| zombie.climbed.is_some());
    let first = climber.or_else(|| {
        let gap = |i: &usize| zombies[*i].at.distance(spot);
        (0..zombies.len()).min_by(|a, b| gap(a).total_cmp(&gap(b)))
    });
    let Some(first) = first else { return };
    let leader = &mut zombies[first];
    if leader.climbed.is_none() && open && leader.at.distance(spot) < 0.01 {
        leader.climbed = Some(0.0);
    }
    if let Some(climbed) = &mut leader.climbed {
        *climbed = (*climbed + dt / climb_time).min(1.0);
        leader.at = spot.lerp(window.inside(), *climbed);
    }

    let mut pushed: Vec<Vec2> = zombies.iter().map(|zombie| zombie.at).collect();
    push_apart(&mut pushed, &[], 0.0);
    for (i, zombie) in zombies.iter_mut().enumerate() {
        if i != first {
            zombie.at = window.clamp_outside(pushed[i]);
        }
    }
}

/// Moves the zombies that are not inside yet. After a game over they stop.
pub fn enter(
    time: Res<Time>,
    config: Res<ZombieConfig>,
    state: Single<&MatchState>,
    mut zombies: Query<(
        Entity,
        &mut Brain,
        &mut Entering,
        &mut Position,
        &mut Rotation,
        &mut LinearVelocity,
        &mut AngularVelocity,
    )>,
    mut commands: Commands,
) {
    let dt = time.delta_secs();
    if dt == 0.0 {
        return;
    }
    for (index, window) in WINDOWS.iter().enumerate() {
        let mut outsiders: Vec<Outsider> = zombies
            .iter()
            .filter(|(_, _, entering, ..)| entering.window == index)
            .map(|(_, brain, entering, at, ..)| Outsider {
                at: at.xz(),
                speed: brain.speed,
                climbed: entering.climbed,
            })
            .collect();
        if !state.over {
            crowd(window, &mut outsiders, state.boards(index) == 0, config.climb_time, dt);
        }
        let here = zombies.iter_mut().filter(|(_, _, entering, ..)| entering.window == index);
        for ((zombie, mut brain, mut entering, position, rotation, velocity, spin), outsider) in
            here.zip(outsiders)
        {
            if entering.climbed != outsider.climbed {
                entering.climbed = outsider.climbed;
            }
            let arc = outsider.climbed.map_or(0.0, |climbed| (climbed * PI).sin().max(0.0));
            if outsider.climbed == Some(1.0) {
                commands.entity(zombie).remove::<Entering>();
            }
            let to = Vec3::new(outsider.at.x, ZOMBIE_HEIGHT / 2.0 + arc * CLIMB_RISE, outsider.at.y);
            let direction = window.inside() - outsider.at;
            brain.yaw =
                (brain.yaw + turn_towards(brain.yaw, direction, config.turn_speed * dt)).rem_euclid(TAU);
            let facing = Quat::from_rotation_y(brain.yaw) * Quat::from_rotation_x(-arc * CLIMB_LEAN);
            place(to, facing, dt, (position, rotation, velocity, spin));
        }
    }
}

/// What a player has done for the windows.
#[derive(Component, Default)]
pub struct Repairs {
    /// Seconds until the next board.
    wait: f32,
    round: u32,
    /// Points earned in that round.
    earned: u32,
}

/// Puts back one board after another while the button is held. Next to a
/// downed player it helps them instead.
pub fn repair(
    time: Res<Time>,
    economy: Res<EconomyConfig>,
    survival: Res<SurvivalConfig>,
    mut state: Single<&mut MatchState>,
    mut players: Query<(&Position, &ActionState<PlayerInput>, &Life, &mut Tally, &mut Repairs)>,
    zombies: Query<&Position, With<Zombie>>,
) {
    let downed: Vec<_> = players
        .iter()
        .filter(|(_, _, life, ..)| **life == Life::Downed)
        .map(|(position, ..)| ((), position.0))
        .collect();
    for (position, input, life, mut tally, mut repairs) in &mut players {
        if repairs.round != state.round {
            (repairs.round, repairs.earned) = (state.round, 0);
        }
        repairs.wait = (repairs.wait - time.delta_secs()).max(0.0);
        let wants = life.filter(&input.0).interact_held && repairs.wait == 0.0;
        if !wants || revive_target(position.0, downed.iter().copied(), &survival).is_some() {
            continue;
        }
        let look = PlayerLook::sanitized(input.0.yaw, input.0.pitch);
        let Some(window) = repair_target(position.0, look, &state, zombies.iter().map(|at| at.0)) else {
            continue;
        };
        state.torn[window] -= 1;
        repairs.wait = economy.repair.interval;
        let points = economy.repair.points.min(economy.repair.max_per_round.saturating_sub(repairs.earned));
        repairs.earned += points;
        if points > 0 {
            tally.points = tally.points.saturating_add(points);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::time::Duration;
    use shared::windows::BOARDS;
    use shared::zombie::ZOMBIE_RADIUS;

    const DT: f32 = 1.0 / 64.0;

    fn outsiders(window: &Window, count: usize) -> Vec<Outsider> {
        let at = |i: usize| window.spawns()[i % 3] - window.inward.xz() * (i / 3) as f32;
        (0..count).map(|i| Outsider { at: at(i), speed: 2.0, climbed: None }).collect()
    }

    #[test]
    fn a_crowd_waits_at_the_boards_without_overlapping() {
        for window in &WINDOWS {
            let mut zombies = outsiders(window, 8);
            (0..64 * 10).for_each(|_| crowd(window, &mut zombies, false, 1.0, DT));
            let in_front = zombies.iter().filter(|zombie| window.in_front(zombie.at)).count();
            assert!((1..=4).contains(&in_front), "{in_front} can reach the boards");
            assert!(zombies.iter().any(|zombie| zombie.at.distance(window.outside()) < 0.01));
            for (i, zombie) in zombies.iter().enumerate() {
                assert_eq!(zombie.climbed, None);
                assert!(window.clamp_outside(zombie.at).distance(zombie.at) < 1e-3, "in the wall");
                for other in &zombies[..i] {
                    assert!(zombie.at.distance(other.at) > ZOMBIE_RADIUS * 1.5);
                }
            }
        }
    }

    #[test]
    fn an_open_window_lets_everyone_in_one_by_one() {
        let window = &WINDOWS[0];
        let (mut zombies, mut entered, mut time) = (outsiders(window, 8), 0, 0.0);
        while !zombies.is_empty() {
            crowd(window, &mut zombies, true, 1.0, DT);
            assert!(zombies.iter().filter(|zombie| zombie.climbed.is_some()).count() <= 1);
            time += DT;
            let waiting = zombies.len();
            zombies.retain(|zombie| {
                let done = zombie.climbed == Some(1.0);
                assert!(!done || zombie.at.distance(window.inside()) < 1e-3);
                !done
            });
            entered += waiting - zombies.len();
            assert!(time < 20.0, "only {entered} got in");
        }
        assert!(time > 8.0, "8 climbs of a second each took {time} s");
    }

    /// Two players at the first window, which has lost all its boards.
    fn world() -> (World, [Entity; 2], Entity) {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(EconomyConfig::embedded());
        world.insert_resource(SurvivalConfig::embedded());
        let mut state = MatchState { round: 1, ..default() };
        state.torn[0] = BOARDS;
        let state = world.spawn(state).id();
        // Yaw 0 looks along -Z, straight at it.
        let input = PlayerInput { interact: true, interact_held: true, ..default() };
        let players = [-0.5, 0.5].map(|x| {
            let at = WINDOWS[0].at + Vec3::new(x, 0.9, 1.2);
            world
                .spawn((
                    Position(at),
                    ActionState(input.clone()),
                    Life::Up,
                    Tally::default(),
                    Repairs::default(),
                ))
                .id()
        });
        (world, players, state)
    }

    fn hold(world: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT).round() as usize {
            world.resource_mut::<Time>().advance_by(Duration::from_secs_f32(DT));
            world.run_system_cached(repair).unwrap();
        }
    }

    fn boards(world: &World, state: Entity) -> u8 {
        world.get::<MatchState>(state).unwrap().boards(0)
    }

    #[test]
    fn holding_the_button_puts_back_board_after_board() {
        let (mut world, [one, two], state) = world();
        world.despawn(two);
        let interval = EconomyConfig::embedded().repair.interval;
        // The first one goes up at once, so a tap is enough for it.
        hold(&mut world, DT);
        assert_eq!(boards(&world, state), 1);
        hold(&mut world, interval * 0.9);
        assert_eq!(boards(&world, state), 1);
        hold(&mut world, interval * 0.2);
        assert_eq!(boards(&world, state), 2);
        hold(&mut world, interval * 10.0);
        assert_eq!(boards(&world, state), BOARDS);
        assert_eq!(world.get::<Tally>(one).unwrap().points, 10 * BOARDS as u32);
    }

    #[test]
    fn repairs_pay_only_so_much_per_round() {
        let (mut world, [one, two], state) = world();
        world.despawn(two);
        let limit = EconomyConfig::embedded().repair.max_per_round;
        let damage = |world: &mut World| world.get_mut::<MatchState>(state).unwrap().torn[0] = BOARDS;
        for _ in 0..4 {
            damage(&mut world);
            hold(&mut world, 5.0);
            assert_eq!(boards(&world, state), BOARDS);
        }
        assert_eq!(world.get::<Tally>(one).unwrap().points, limit);
        world.get_mut::<MatchState>(state).unwrap().round = 2;
        damage(&mut world);
        hold(&mut world, 5.0);
        assert_eq!(world.get::<Tally>(one).unwrap().points, limit + 10 * BOARDS as u32);
    }

    #[test]
    fn helping_someone_up_and_climbing_zombies_come_first() {
        let (mut world, [one, _], state) = world();
        *world.get_mut::<Life>(one).unwrap() = Life::Downed;
        hold(&mut world, 1.0);
        assert_eq!(boards(&world, state), 0);
        *world.get_mut::<Life>(one).unwrap() = Life::Up;
        let climber = world.spawn((Zombie, Position(WINDOWS[0].at + Vec3::Y * 1.5))).id();
        hold(&mut world, 1.0);
        assert_eq!(boards(&world, state), 0);
        world.despawn(climber);
        hold(&mut world, DT);
        assert_eq!(boards(&world, state), 2);
    }
}
