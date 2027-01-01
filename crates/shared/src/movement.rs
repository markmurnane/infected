//! Character movement. Runs on the server for everyone and on each client for
//! its own player, so it may only depend on input, position and velocity.

use crate::GameLayer;
use crate::config::{PlayerConfig, WeaponsConfig};
use crate::protocol::{Player, PlayerInput, PlayerLook};
use crate::survival::Life;
use crate::weapons::Loadout;
use avian3d::prelude::*;
use bevy::prelude::*;
use lightyear::prelude::input::native::ActionState;
use lightyear::prelude::*;

pub const PLAYER_RADIUS: f32 = 0.35;
pub const PLAYER_HEIGHT: f32 = 1.8;
/// Eye height above the body centre of someone standing.
pub const EYE_OFFSET: f32 = 0.7;

const GROUND_PROBE: f32 = 0.05;
const MIN_GROUND_NORMAL_Y: f32 = 0.7;

/// What players cannot move through.
const SOLID: [GameLayer; 2] = [GameLayer::World, GameLayer::Barrier];

pub fn player_collider() -> Collider {
    Collider::capsule(PLAYER_RADIUS, PLAYER_HEIGHT - 2.0 * PLAYER_RADIUS)
}

/// Physics needed wherever a player is simulated. Interpolated remote players
/// must not get this.
pub fn player_physics() -> impl Bundle {
    (
        RigidBody::Kinematic,
        // Move-and-slide moves the body; avian must not also integrate it.
        CustomPositionIntegration,
        player_collider(),
        // Players do not block each other: remote players are shown slightly in
        // the past, so colliding with them would cause mispredictions.
        CollisionLayers::new(GameLayer::Player, SOLID),
    )
}

/// Horizontal direction the input asks for, in world space, length 0 or 1.
pub fn wish_direction(input: &PlayerInput) -> Vec3 {
    let local = Vec3::new(input.right.signum() as f32, 0.0, -input.forward.signum() as f32);
    let yaw = PlayerLook::sanitized(input.yaw, 0.0).yaw;
    Quat::from_rotation_y(yaw) * local.normalize_or_zero()
}

/// New velocity after one tick, before collisions. `input` must be what is
/// left of it after [`Life::filter`] and `Loadout::free_to_sprint`. `aim` goes from 0 to 1.
pub fn next_velocity(
    velocity: Vec3,
    input: &PlayerInput,
    life: Life,
    aim: f32,
    grounded: bool,
    config: &PlayerConfig,
    dt: f32,
) -> Vec3 {
    let speed = match life {
        Life::Downed => config.crawl_speed,
        _ if input.wants_to_sprint() => config.sprint_speed,
        _ => config.walk_speed.lerp(config.aim_speed, aim),
    };
    let wish = wish_direction(input);
    let horizontal = velocity.with_y(0.0);
    let (target, acceleration) = if grounded {
        (wish * speed, config.ground_acceleration)
    } else if wish == Vec3::ZERO {
        (Vec3::ZERO, config.air_drag)
    } else {
        // Jumps can be steered, but whatever speed they began with is kept.
        (wish * speed.max(horizontal.length()), config.air_acceleration)
    };
    let horizontal = horizontal.move_towards(target, acceleration * dt);
    let vertical = match (grounded, input.jump) {
        (true, true) => config.jump_speed,
        (true, false) => 0.0,
        (false, _) => (velocity.y - config.gravity * dt).max(-config.terminal_speed),
    };
    horizontal.with_y(vertical)
}

pub struct MovementPlugin;

impl Plugin for MovementPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, move_players);
    }
}

/// Players simulated by this app: everyone on the server, oneself on a client.
pub type Simulated = (With<Player>, Or<(With<Predicted>, With<Replicate>)>);

struct Move {
    player: Entity,
    position: Vec3,
    velocity: Vec3,
    input: PlayerInput,
    life: Life,
    aim: f32,
    collider: Collider,
}

pub fn move_players(
    time: Res<Time>,
    config: Res<PlayerConfig>,
    weapons: Res<WeaponsConfig>,
    // `MoveAndSlide` reads the position of every collider, players included, so
    // it cannot be borrowed while players are being written.
    mut params: ParamSet<(
        Query<
            (Entity, &Position, &LinearVelocity, &ActionState<PlayerInput>, &Life, &Loadout, &Collider),
            Simulated,
        >,
        MoveAndSlide,
        Query<(&mut Position, &mut LinearVelocity, Option<&mut PlayerLook>, Has<Replicate>), Simulated>,
    )>,
) {
    let mut moves: Vec<Move> = params
        .p0()
        .iter()
        .map(|(player, position, velocity, input, life, loadout, collider)| {
            let mut input = life.filter(&input.0);
            input.sprint &= loadout.free_to_sprint(&input);
            Move {
                player,
                position: position.0,
                velocity: velocity.0,
                input,
                life: *life,
                aim: loadout.aim(&weapons),
                collider: collider.clone(),
            }
        })
        .collect();

    let mover = params.p1();
    for m in &mut moves {
        simulate(m, &mover, &config, &time);
    }

    let mut players = params.p2();
    for m in moves {
        let Ok((mut position, mut velocity, look, is_authority)) = players.get_mut(m.player) else {
            continue;
        };
        position.set_if_neq(Position(m.position));
        velocity.set_if_neq(LinearVelocity(m.velocity));
        if is_authority && let Some(mut look) = look {
            look.set_if_neq(PlayerLook::sanitized(m.input.yaw, m.input.pitch));
        }
    }
}

fn simulate(m: &mut Move, mover: &MoveAndSlide, config: &PlayerConfig, time: &Time) {
    let filter = SpatialQueryFilter::from_mask(SOLID);
    let slide = MoveAndSlideConfig::default();
    // Moving upwards means a jump just started, even if the floor is close.
    let grounded = m.velocity.y <= 0.01
        && mover
            .cast_move(
                &m.collider,
                m.position,
                Quat::IDENTITY,
                Vec3::NEG_Y * GROUND_PROBE,
                slide.skin_width,
                &filter,
            )
            .is_some_and(|hit| hit.normal1.y.abs() >= MIN_GROUND_NORMAL_Y);

    let wanted = next_velocity(m.velocity, &m.input, m.life, m.aim, grounded, config, time.delta_secs());
    let moved = mover.move_and_slide(
        &m.collider,
        m.position,
        Quat::IDENTITY,
        wanted,
        time.delta(),
        &slide,
        &filter,
        |_| MoveAndSlideHitResponse::Accept,
    );
    m.position = moved.position;
    m.velocity = moved.projected_velocity;
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 64.0;

    fn run(input: &PlayerInput, ticks: usize) -> Vec3 {
        let config = PlayerConfig::embedded();
        (0..ticks).fold(Vec3::ZERO, |v, _| next_velocity(v, input, Life::Up, 0.0, true, &config, DT))
    }

    #[test]
    fn sprint_is_faster_and_only_forwards() {
        let c = PlayerConfig::embedded();
        let walk = PlayerInput { forward: 1, ..default() };
        let sprint = PlayerInput { sprint: true, ..walk.clone() };
        let downed = next_velocity(Vec3::ZERO, &walk, Life::Downed, 1.0, true, &c, 1.0);
        assert!((downed.length() - c.crawl_speed).abs() < 1e-3);
        let aiming = next_velocity(Vec3::ZERO, &walk, Life::Up, 1.0, true, &c, 1.0);
        assert!((aiming.length() - c.aim_speed).abs() < 1e-3);
        let backwards = PlayerInput { forward: -1, sprint: true, ..default() };
        assert!((run(&walk, 64).length() - c.walk_speed).abs() < 1e-3);
        assert!((run(&sprint, 64).length() - c.sprint_speed).abs() < 1e-3);
        assert!((run(&backwards, 64).length() - c.walk_speed).abs() < 1e-3);
    }

    #[test]
    fn diagonal_and_oversized_input_give_no_speed_boost() {
        let c = PlayerConfig::embedded();
        let cheat = PlayerInput { forward: 127, right: 127, ..default() };
        assert!((run(&cheat, 64).length() - c.walk_speed).abs() < 1e-3);
    }

    #[test]
    fn yaw_zero_faces_negative_z_and_quarter_turn_faces_negative_x() {
        let ahead = wish_direction(&PlayerInput { forward: 1, ..default() });
        assert!(ahead.distance(Vec3::NEG_Z) < 1e-5);
        let yaw = core::f32::consts::FRAC_PI_2;
        let left = wish_direction(&PlayerInput { forward: 1, yaw, ..default() });
        assert!(left.distance(Vec3::NEG_X) < 1e-5);
    }

    #[test]
    fn jump_needs_ground_and_gravity_pulls_down() {
        let c = PlayerConfig::embedded();
        let jump = PlayerInput { jump: true, ..default() };
        assert_eq!(next_velocity(Vec3::ZERO, &jump, Life::Up, 0.0, true, &c, DT).y, c.jump_speed);
        assert!(next_velocity(Vec3::ZERO, &jump, Life::Up, 0.0, false, &c, DT).y < 0.0);
    }

    #[test]
    fn jumps_keep_their_momentum() {
        let c = PlayerConfig::embedded();
        let start = Vec3::NEG_Z * c.sprint_speed;
        let fly = |input: &PlayerInput, seconds: f32| {
            (0..(seconds / DT) as u32)
                .fold(start, |v, _| next_velocity(v, input, Life::Up, 0.0, false, &c, DT))
                .with_y(0.0)
        };
        // As long as a jump on level ground takes.
        let jump = 2.0 * c.jump_speed / c.gravity;
        let let_go = fly(&PlayerInput::default(), jump);
        assert!(let_go.length() > c.sprint_speed * 0.6 && let_go.length() < c.sprint_speed, "{let_go}");
        // Letting go of sprint alone changes nothing until landing.
        let walk = PlayerInput { forward: 1, ..default() };
        assert!((fly(&walk, jump) - start).length() < 1e-3);
        // Steering works, without gaining speed.
        let aside = fly(&PlayerInput { right: 1, ..default() }, jump);
        assert!(aside.x > 3.0 && aside.length() <= c.sprint_speed + 1e-3, "{aside}");
        // On the ground everyone stops at once.
        let landed = (0..10)
            .fold(start, |v, _| next_velocity(v, &PlayerInput::default(), Life::Up, 0.0, true, &c, DT));
        assert!(landed.length() < 0.1);
    }

    #[test]
    fn nan_yaw_does_not_poison_velocity() {
        let input = PlayerInput { forward: 1, yaw: f32::NAN, ..default() };
        assert!(run(&input, 10).is_finite());
    }
}
