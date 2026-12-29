//! Weapons, ammo and hit geometry. Like movement, weapon handling runs on the
//! server for everyone and on each client for its own player, so shooting
//! responds instantly. Only the server decides what was hit.

use crate::config::{GunConfig, MeleeConfig, WeaponsConfig};
use crate::movement::{Simulated, move_players};
use crate::protocol::{PlayerInput, PlayerLook};
use crate::survival::Life;
use crate::zombie::{ZOMBIE_HEIGHT, ZOMBIE_RADIUS};
use crate::{GameLayer, TICK_RATE};
use avian3d::prelude::*;
use bevy::prelude::*;
use core::f32::consts::TAU;
use lightyear::prelude::input::native::ActionState;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum WeaponKind {
    #[default]
    Pistol,
    Rifle,
}

impl WeaponKind {
    pub fn other(self) -> Self {
        match self {
            Self::Pistol => Self::Rifle,
            Self::Rifle => Self::Pistol,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ammo {
    pub magazine: u16,
    pub reserve: u16,
}

impl Ammo {
    fn full(gun: &GunConfig) -> Self {
        Self { magazine: gun.magazine, reserve: gun.reserve }
    }
}

/// What a player's hands are doing.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hands {
    Ready,
    Firing,
    Reloading,
    Drawing,
    Swinging,
}

/// A player's weapons. Times are counted in ticks, so that the client and the
/// server agree exactly.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loadout {
    pub active: WeaponKind,
    pistol: Option<Ammo>,
    rifle: Option<Ammo>,
    pub hands: Hands,
    /// Ticks until the hands are ready again.
    busy: u16,
    /// The trigger has fired and was not released since.
    trigger_spent: bool,
    /// Ticks until the weapon is up again after sprinting.
    lowered: u16,
    /// The trigger was pulled before the weapon was up. It fires once it is.
    queued: bool,
    /// Reload was pressed while the hands were busy. It starts once they are
    /// free.
    reload_queued: bool,
    /// Ticks until sprinting may resume after a shot.
    sprint_wait: u16,
    /// The sprint key was down when the reload began and was not released since.
    sprint_spent: bool,
    /// Ticks spent bringing the sights to the eye.
    aimed: u16,
    /// How far the last bullet strayed to the right and up.
    stray: [i16; 2],
    /// Attacks so far. Clients play an effect whenever these go up.
    pub shots: u32,
    pub swings: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackKind {
    Shot(WeaponKind),
    Melee,
}

impl Loadout {
    pub fn new(config: &WeaponsConfig) -> Self {
        Self {
            active: WeaponKind::Pistol,
            pistol: Some(Ammo::full(&config.pistol)),
            rifle: None,
            hands: Hands::Ready,
            busy: 0,
            trigger_spent: false,
            lowered: 0,
            queued: false,
            reload_queued: false,
            sprint_wait: 0,
            sprint_spent: false,
            aimed: 0,
            stray: [0; 2],
            shots: 0,
            swings: 0,
        }
    }

    fn slot(&self, kind: WeaponKind) -> &Option<Ammo> {
        match kind {
            WeaponKind::Pistol => &self.pistol,
            WeaponKind::Rifle => &self.rifle,
        }
    }

    fn slot_mut(&mut self, kind: WeaponKind) -> &mut Option<Ammo> {
        match kind {
            WeaponKind::Pistol => &mut self.pistol,
            WeaponKind::Rifle => &mut self.rifle,
        }
    }

    /// Ammo of the weapon in hand.
    pub fn ammo(&self) -> Ammo {
        self.slot(self.active).unwrap_or(Ammo { magazine: 0, reserve: 0 })
    }

    pub fn owns(&self, kind: WeaponKind) -> bool {
        self.slot(kind).is_some()
    }

    /// Whether `refill` would do anything.
    pub fn needs_ammo(&self, kind: WeaponKind, config: &WeaponsConfig) -> bool {
        self.slot(kind).is_some_and(|ammo| ammo.reserve < config.gun(kind).reserve)
    }

    /// Adds a weapon with full ammo and takes it in hand.
    pub fn give(&mut self, kind: WeaponKind, config: &WeaponsConfig) {
        let gun = config.gun(kind);
        *self.slot_mut(kind) = Some(Ammo::full(gun));
        self.active = kind;
        self.start(Hands::Drawing, gun.draw_time);
    }

    /// Tops up the reserve. The magazine still has to be reloaded.
    pub fn refill(&mut self, kind: WeaponKind, config: &WeaponsConfig) {
        if let Some(ammo) = self.slot_mut(kind) {
            ammo.reserve = config.gun(kind).reserve;
        }
    }

    /// How far the sights are up: 0 when firing from the hip, 1 when aiming.
    pub fn aim(&self, config: &WeaponsConfig) -> f32 {
        (self.aimed as f32 / ticks(config.gun(self.active).aim_time) as f32).min(1.0)
    }

    /// How far the weapon is out of the way because of sprinting, 0 to 1.
    pub fn lowered(&self, config: &WeaponsConfig) -> f32 {
        self.lowered as f32 / ticks(config.sprint_out) as f32
    }

    /// Shooting, aiming, melee and reloading cut a sprint off. It resumes by
    /// itself afterwards if the player still wants to sprint. Pressing sprint
    /// anew during a reload interrupts the reload instead.
    pub fn free_to_sprint(&self, input: &PlayerInput) -> bool {
        let using = input.fire || input.aim || input.melee || self.queued;
        !using
            && match self.hands {
                Hands::Ready | Hands::Drawing => self.sprint_wait == 0,
                Hands::Reloading => !self.sprint_spent,
                Hands::Firing | Hands::Swinging => false,
            }
    }

    /// The largest angle by which a bullet could stray now, in radians.
    pub fn spread(&self, config: &WeaponsConfig) -> f32 {
        config.gun(self.active).spread.to_radians() * (1.0 - self.aim(config))
    }

    /// Where the last bullet went, for someone looking along `look`.
    pub fn bullet_direction(&self, look: PlayerLook) -> Dir3 {
        let [right, up] = self.stray.map(|offset| offset as f32 / STRAY_UNITS);
        Dir3::new(look.rotation() * Vec3::new(right, up, -1.0)).unwrap_or(Dir3::NEG_Z)
    }

    fn start(&mut self, hands: Hands, seconds: f32) {
        self.hands = hands;
        self.busy = ticks(seconds);
        self.queued = false;
        self.reload_queued = false;
    }

    /// Advances one tick and returns the attack made in it, if any.
    pub fn step(&mut self, input: &PlayerInput, config: &WeaponsConfig) -> Option<AttackKind> {
        // First, so that it is judged by the same state as in `move_players`.
        let sprinting = input.wants_to_sprint() && self.free_to_sprint(input);
        self.sprint_spent &= input.wants_to_sprint();
        if sprinting && self.hands == Hands::Reloading {
            self.hands = Hands::Ready;
            self.busy = 0;
            self.sprint_wait = 0;
        }
        self.sprint_wait = self.sprint_wait.saturating_sub(1);
        self.busy = self.busy.saturating_sub(1);
        if self.busy == 0 {
            let size = config.gun(self.active).magazine;
            if self.hands == Hands::Reloading
                && let Some(ammo) = self.slot_mut(self.active)
            {
                let moved = (size - ammo.magazine.min(size)).min(ammo.reserve);
                ammo.magazine += moved;
                ammo.reserve -= moved;
            }
            self.hands = Hands::Ready;
        }
        self.trigger_spent &= input.fire;
        if sprinting {
            self.lowered = ticks(config.sprint_out);
        } else {
            self.lowered = self.lowered.saturating_sub(1);
        }
        let full = ticks(config.gun(self.active).aim_time);
        let steady = matches!(self.hands, Hands::Ready | Hands::Firing);
        self.aimed = if input.aim && steady {
            (self.aimed + 1).min(full)
        } else {
            self.aimed.min(full).saturating_sub(1)
        };

        let can_queue = matches!(self.hands, Hands::Ready | Hands::Drawing) && self.ammo().magazine > 0;
        if input.fire && !self.trigger_spent && self.lowered > 0 && can_queue {
            self.queued = true;
        }

        // Melee and switching weapons may interrupt a reload, which then has
        // to start over.
        let free = matches!(self.hands, Hands::Ready | Hands::Reloading);
        if input.melee && (free || self.hands == Hands::Firing) {
            self.start(Hands::Swinging, config.melee.interval);
            self.swings = self.swings.wrapping_add(1);
            return Some(AttackKind::Melee);
        }
        if let Some(wanted) = input.select
            && wanted != self.active
            && self.owns(wanted)
            && (free || self.hands == Hands::Firing)
        {
            self.active = wanted;
            self.start(Hands::Drawing, config.gun(wanted).draw_time);
        }
        // Presses last a single tick, so one that comes too early has to be
        // remembered. While reloading it would be pointless.
        self.reload_queued |= input.reload && self.hands != Hands::Reloading;
        if self.hands != Hands::Ready {
            return None;
        }

        let gun = config.gun(self.active);
        let ammo = self.ammo();
        // An empty magazine reloads by itself, but not in the middle of a sprint.
        let wants_reload =
            (ammo.magazine == 0 && !sprinting) || (self.reload_queued && ammo.magazine < gun.magazine);
        // A shot that was clicked first goes first.
        if wants_reload && !self.queued && ammo.reserve > 0 {
            self.start(Hands::Reloading, gun.reload_time);
            self.sprint_spent = input.wants_to_sprint();
            return None;
        }
        let pulled = input.fire && (gun.automatic || !self.trigger_spent);
        if (pulled || self.queued)
            && self.lowered == 0
            && ammo.magazine > 0
            && let Some(ammo) = self.slot_mut(self.active)
        {
            ammo.magazine -= 1;
            self.trigger_spent = true;
            self.shots = self.shots.wrapping_add(1);
            self.sprint_wait = ticks(config.sprint_again);
            self.stray = stray(self.spread(config), self.shots, input);
            let reload = self.reload_queued;
            self.start(Hands::Firing, gun.fire_interval);
            self.reload_queued = reload;
            return Some(AttackKind::Shot(self.active));
        }
        // Nothing to reload, so forget about it.
        self.reload_queued &= self.queued;
        None
    }
}

/// `Loadout::stray` counts in this fraction of the distance flown.
const STRAY_UNITS: f32 = 10_000.0;

/// A random point in a circle. The client and the server have to agree on it,
/// so the only source of chance is what both know: the shot's number and the
/// exact view direction, which is never the same twice.
fn stray(spread: f32, shot: u32, input: &PlayerInput) -> [i16; 2] {
    let mut state = (shot as u64) << 32 ^ (input.yaw.to_bits() as u64) << 16 ^ input.pitch.to_bits() as u64;
    // SplitMix64.
    let mut random = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    };
    // The square root spreads the points evenly over the circle.
    let distance = spread.tan() * random().sqrt() * STRAY_UNITS;
    let direction = Vec2::from_angle(random() * TAU) * distance;
    [direction.x as i16, direction.y as i16]
}

fn ticks(seconds: f32) -> u16 {
    ((seconds as f64 * TICK_RATE).round() as u16).max(1)
}

/// An attack the server still has to resolve. Never written on clients that
/// play online.
#[derive(Message, Clone, Copy, Debug)]
pub struct Attack {
    pub player: Entity,
    pub kind: AttackKind,
    /// The attacker's eyes.
    pub origin: Vec3,
    pub look: PlayerLook,
    /// Where the bullet goes, if it is a shot.
    pub direction: Dir3,
}

pub struct WeaponsPlugin;

impl Plugin for WeaponsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(WeaponsConfig::embedded());
        app.add_message::<Attack>();
        app.add_systems(FixedUpdate, use_weapons.after(move_players));
    }
}

pub fn use_weapons(
    config: Res<WeaponsConfig>,
    mut players: Query<
        (Entity, &Position, &ActionState<PlayerInput>, &Life, &mut Loadout, Has<Replicate>),
        Simulated,
    >,
    mut attacks: MessageWriter<Attack>,
) {
    for (player, position, input, life, mut loadout, is_authority) in &mut players {
        let mut next = *loadout;
        let attack = next.step(&life.filter(&input.0), &config);
        loadout.set_if_neq(next);
        if let Some(kind) = attack
            && is_authority
        {
            let look = PlayerLook::sanitized(input.0.yaw, input.0.pitch);
            attacks.write(Attack {
                player,
                kind,
                origin: position.0 + Vec3::Y * life.eye_offset(),
                look,
                direction: next.bullet_direction(look),
            });
        }
    }
}

/// Where a bullet ended up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impact<T> {
    pub distance: f32,
    pub zombie: Option<T>,
    /// False if it flew its full range without hitting anything.
    pub hit: bool,
}

/// Follows a bullet to the first wall or zombie. `zombies` are body centres.
pub fn trace_shot<T>(
    space: &SpatialQuery,
    origin: Vec3,
    direction: Dir3,
    range: f32,
    zombies: impl IntoIterator<Item = (T, Vec3)>,
) -> Impact<T> {
    let wall = distance_to_wall(space, origin, direction, range);
    let nearest = zombies
        .into_iter()
        .filter_map(|(zombie, at)| Some((zombie, ray_hits_zombie(origin, *direction, at)?)))
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .filter(|(_, distance)| *distance <= wall.unwrap_or(range));
    match nearest {
        Some((zombie, distance)) => Impact { distance, zombie: Some(zombie), hit: true },
        None => Impact { distance: wall.unwrap_or(range), zombie: None, hit: wall.is_some() },
    }
}

fn distance_to_wall(space: &SpatialQuery, origin: Vec3, direction: Dir3, range: f32) -> Option<f32> {
    let walls = SpatialQueryFilter::from_mask(GameLayer::World);
    space.cast_ray(origin, direction, range, true, &walls).map(|hit| hit.distance)
}

/// Whether nothing solid is between two points.
pub fn clear_line(space: &SpatialQuery, from: Vec3, to: Vec3) -> bool {
    let to = to - from;
    Dir3::new(to).is_ok_and(|dir| distance_to_wall(space, from, dir, to.length()).is_none())
}

/// The closest zombie within reach of a melee swing and not behind a wall.
pub fn melee_target<T>(
    space: &SpatialQuery,
    origin: Vec3,
    look: PlayerLook,
    config: &MeleeConfig,
    zombies: impl IntoIterator<Item = (T, Vec3)>,
) -> Option<T> {
    zombies
        .into_iter()
        .filter_map(|(zombie, at)| Some((zombie, at, melee_reach(origin, look, config, at)?)))
        .filter(|(_, at, _)| clear_line(space, origin, *at))
        .min_by(|(.., a), (.., b)| a.total_cmp(b))
        .map(|(zombie, ..)| zombie)
}

/// Horizontal distance to a zombie if a swing reaches it.
fn melee_reach(origin: Vec3, look: PlayerLook, config: &MeleeConfig, at: Vec3) -> Option<f32> {
    let to = at - origin;
    let distance = to.xz().length();
    let ahead = (Quat::from_rotation_y(look.yaw) * Vec3::NEG_Z).xz();
    let in_front = to.xz().normalize_or(ahead).dot(ahead) >= config.angle.to_radians().cos();
    let level = to.y.abs() < ZOMBIE_HEIGHT;
    (distance <= config.range && in_front && level).then_some(distance)
}

/// Distance along a ray to an upright zombie-sized capsule centred on `at`.
/// `direction` must have length 1.
pub fn ray_hits_zombie(origin: Vec3, direction: Vec3, at: Vec3) -> Option<f32> {
    let half = ZOMBIE_HEIGHT / 2.0 - ZOMBIE_RADIUS;
    let from = origin - at;
    // Closest point on the capsule's axis, for a ray that starts inside it.
    let nearest_on_axis = Vec3::Y * from.y.clamp(-half, half);
    if from.distance(nearest_on_axis) <= ZOMBIE_RADIUS {
        return Some(0.0);
    }
    // First time the ray is within the radius of `offset`, for a = |d|².
    let enter = |offset: Vec3, along: Vec3| {
        let (a, b) = (along.length_squared(), offset.dot(along));
        let discriminant = b * b - a * (offset.length_squared() - ZOMBIE_RADIUS * ZOMBIE_RADIUS);
        (a > 1e-9 && discriminant >= 0.0).then(|| (-b - discriminant.sqrt()) / a).filter(|t| *t >= 0.0)
    };
    // The straight side, seen from above, then the two round ends.
    let side =
        enter(from.with_y(0.0), direction.with_y(0.0)).filter(|t| (from.y + direction.y * t).abs() <= half);
    let ends = [half, -half].map(|y| enter(from - Vec3::Y * y, direction));
    [side, ends[0], ends[1]].into_iter().flatten().min_by(f32::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Loadout, WeaponsConfig) {
        let config = WeaponsConfig::embedded();
        (Loadout::new(&config), config)
    }

    fn fire() -> PlayerInput {
        PlayerInput { fire: true, ..default() }
    }

    /// Repeats an input and counts the attacks it caused.
    fn hold(loadout: &mut Loadout, config: &WeaponsConfig, input: &PlayerInput, seconds: f32) -> usize {
        (0..ticks(seconds)).filter(|_| loadout.step(input, config).is_some()).count()
    }

    #[test]
    fn pistol_fires_once_per_click_and_uses_ammo() {
        let (mut loadout, config) = setup();
        assert_eq!(hold(&mut loadout, &config, &fire(), 1.0), 1);
        assert_eq!(hold(&mut loadout, &config, &PlayerInput::default(), 0.1), 0);
        assert_eq!(hold(&mut loadout, &config, &fire(), 1.0), 1);
        assert_eq!(loadout.ammo().magazine, config.pistol.magazine - 2);
        assert_eq!(loadout.shots, 2);
    }

    #[test]
    fn rifle_fires_at_its_rate_while_held() {
        let (mut loadout, config) = setup();
        loadout.rifle = Some(Ammo::full(&config.rifle));
        let select = PlayerInput { select: Some(WeaponKind::Rifle), ..default() };
        assert_eq!(hold(&mut loadout, &config, &select, config.rifle.draw_time + 0.05), 0);
        assert_eq!(loadout.active, WeaponKind::Rifle);
        let shots = hold(&mut loadout, &config, &fire(), 1.0);
        assert!((10..=11).contains(&shots), "{shots} shots in one second");
    }

    #[test]
    fn a_weapon_has_to_be_bought_before_it_can_be_drawn() {
        let (mut loadout, config) = setup();
        let select = PlayerInput { select: Some(WeaponKind::Rifle), ..default() };
        hold(&mut loadout, &config, &select, 1.0);
        assert_eq!(loadout.active, WeaponKind::Pistol);
        loadout.give(WeaponKind::Rifle, &config);
        assert_eq!((loadout.active, loadout.hands), (WeaponKind::Rifle, Hands::Drawing));
        assert_eq!(loadout.ammo(), Ammo::full(&config.rifle));
    }

    #[test]
    fn switching_weapons_does_not_skip_the_wait() {
        let (mut loadout, config) = setup();
        loadout.rifle = Some(Ammo::full(&config.rifle));
        let both = PlayerInput { select: Some(WeaponKind::Rifle), ..fire() };
        assert_eq!(hold(&mut loadout, &config, &both, config.rifle.draw_time - 0.05), 0);
    }

    #[test]
    fn reloading_takes_time_and_moves_ammo_from_the_reserve() {
        let (mut loadout, config) = setup();
        loadout.step(&fire(), &config);
        hold(&mut loadout, &config, &PlayerInput::default(), 0.5);
        let reload = PlayerInput { reload: true, ..default() };
        loadout.step(&reload, &config);
        assert_eq!(loadout.hands, Hands::Reloading);
        // Firing is impossible until it is done.
        assert_eq!(hold(&mut loadout, &config, &fire(), config.pistol.reload_time - 0.1), 0);
        hold(&mut loadout, &config, &PlayerInput::default(), 0.2);
        let full = Ammo { magazine: config.pistol.magazine, reserve: config.pistol.reserve - 1 };
        assert_eq!(loadout.ammo(), full);
        // A full magazine cannot be reloaded.
        loadout.step(&reload, &config);
        assert_eq!(loadout.hands, Hands::Ready);
    }

    #[test]
    fn an_empty_magazine_reloads_itself_until_nothing_is_left() {
        let (mut loadout, config) = setup();
        loadout.pistol = Some(Ammo { magazine: 1, reserve: 5 });
        loadout.step(&fire(), &config);
        hold(&mut loadout, &config, &PlayerInput::default(), config.pistol.reload_time + 0.3);
        assert_eq!(loadout.ammo(), Ammo { magazine: 5, reserve: 0 });
        loadout.pistol = Some(Ammo { magazine: 0, reserve: 0 });
        assert_eq!(hold(&mut loadout, &config, &fire(), 3.0), 0);
        assert_eq!(loadout.hands, Hands::Ready);
    }

    #[test]
    fn melee_interrupts_a_reload_and_has_its_own_pace() {
        let (mut loadout, config) = setup();
        loadout.step(&fire(), &config);
        hold(&mut loadout, &config, &PlayerInput::default(), 0.5);
        loadout.step(&PlayerInput { reload: true, ..default() }, &config);
        let melee = PlayerInput { melee: true, ..default() };
        assert_eq!(loadout.step(&melee, &config), Some(AttackKind::Melee));
        assert_eq!(hold(&mut loadout, &config, &melee, config.melee.interval - 0.05), 0);
        assert_eq!(loadout.ammo().magazine, config.pistol.magazine - 1);
    }

    /// The angle between the view and each bullet of a rifle magazine.
    fn strays(aim: bool) -> Vec<f32> {
        let (mut loadout, config) = setup();
        loadout.rifle = Some(Ammo::full(&config.rifle));
        loadout.active = WeaponKind::Rifle;
        let mut input = PlayerInput { aim, yaw: 1.0, pitch: 0.4, ..default() };
        hold(&mut loadout, &config, &input, 0.5);
        input.fire = true;
        let mut strays = Vec::new();
        while strays.len() < 30 {
            if loadout.step(&input, &config).is_some() {
                let look = PlayerLook::sanitized(input.yaw, input.pitch);
                strays.push(loadout.bullet_direction(look).angle_between(look.rotation() * Vec3::NEG_Z));
            }
        }
        strays
    }

    #[test]
    fn only_shots_from_the_hip_stray() {
        assert!(strays(true).iter().all(|angle| *angle < 1e-3));
        let hip = strays(false);
        let spread = WeaponsConfig::embedded().rifle.spread.to_radians();
        assert!(hip.iter().all(|angle| *angle <= spread + 1e-3), "{hip:?}");
        // They use the whole circle rather than one spot.
        assert!(hip.iter().filter(|angle| **angle > spread * 0.7).count() > 5, "{hip:?}");
        assert!(hip.iter().filter(|angle| **angle < spread * 0.7).count() > 5, "{hip:?}");
    }

    #[test]
    fn aiming_takes_a_moment_and_stops_for_other_things() {
        let (mut loadout, config) = setup();
        let aim = PlayerInput { aim: true, ..default() };
        loadout.step(&aim, &config);
        assert!(loadout.aim(&config) > 0.0 && loadout.aim(&config) < 0.5);
        hold(&mut loadout, &config, &aim, config.pistol.aim_time);
        assert_eq!((loadout.aim(&config), loadout.spread(&config)), (1.0, 0.0));
        // Neither firing nor holding the sprint key lowers the sights.
        hold(&mut loadout, &config, &PlayerInput { fire: true, ..aim.clone() }, 0.3);
        assert_eq!((loadout.aim(&config), loadout.shots), (1.0, 1));
        let sprint = PlayerInput { sprint: true, forward: 1, ..aim.clone() };
        hold(&mut loadout, &config, &sprint, 0.5);
        assert_eq!((loadout.aim(&config), loadout.lowered(&config)), (1.0, 0.0));
        // Reloading does.
        hold(&mut loadout, &config, &PlayerInput { reload: true, ..aim }, 0.5);
        assert_eq!((loadout.hands, loadout.aim(&config)), (Hands::Reloading, 0.0));
    }

    fn sprint() -> PlayerInput {
        PlayerInput { sprint: true, forward: 1, ..default() }
    }

    /// Someone who has been sprinting for a while.
    fn sprinter() -> (Loadout, WeaponsConfig) {
        let (mut loadout, config) = setup();
        // One bullet short, so that reloading does something.
        loadout.pistol = Some(Ammo { magazine: 11, reserve: 120 });
        hold(&mut loadout, &config, &sprint(), 1.0);
        assert_eq!(loadout.lowered(&config), 1.0);
        (loadout, config)
    }

    #[test]
    fn a_click_while_sprinting_fires_once_the_weapon_is_up() {
        let (mut loadout, config) = sprinter();
        // As short as a click can be, and the sprint key stays down.
        assert_eq!(loadout.step(&PlayerInput { fire: true, ..sprint() }, &config), None);
        assert!(!loadout.free_to_sprint(&sprint()));
        assert_eq!(hold(&mut loadout, &config, &sprint(), config.sprint_out - 0.05), 0);
        assert_eq!(hold(&mut loadout, &config, &sprint(), 0.1), 1);
        // The sprint resumes a moment after the shot, and nothing more is fired.
        assert!(!loadout.free_to_sprint(&sprint()));
        assert_eq!(hold(&mut loadout, &config, &sprint(), config.sprint_again + 0.1), 0);
        assert!(loadout.free_to_sprint(&sprint()));
        assert_eq!(loadout.lowered(&config), 1.0);
    }

    #[test]
    fn holding_the_trigger_keeps_the_sprint_off() {
        let (mut loadout, config) = sprinter();
        loadout.give(WeaponKind::Rifle, &config);
        hold(&mut loadout, &config, &sprint(), 1.0);
        let shots = hold(&mut loadout, &config, &PlayerInput { fire: true, ..sprint() }, 1.0);
        assert!((7..=9).contains(&shots), "{shots} shots");
        assert_eq!(loadout.lowered(&config), 0.0);
    }

    #[test]
    fn aiming_melee_and_reloading_cut_a_sprint_off() {
        let (mut loadout, config) = sprinter();
        hold(&mut loadout, &config, &PlayerInput { aim: true, ..sprint() }, 0.5);
        assert_eq!((loadout.aim(&config), loadout.lowered(&config)), (1.0, 0.0));
        assert!(loadout.free_to_sprint(&sprint()));

        for (action, seconds) in [
            (PlayerInput { melee: true, ..sprint() }, config.melee.interval),
            (PlayerInput { reload: true, ..sprint() }, config.pistol.reload_time),
        ] {
            let (mut loadout, config) = sprinter();
            loadout.step(&action, &config);
            assert_eq!(hold(&mut loadout, &config, &sprint(), seconds - 0.1), 0);
            assert!(!loadout.free_to_sprint(&sprint()), "{action:?}");
            assert_eq!(loadout.lowered(&config), 0.0);
            hold(&mut loadout, &config, &sprint(), 0.2);
            assert_eq!(loadout.lowered(&config), 1.0, "{action:?}");
        }
    }

    #[test]
    fn keys_pressed_right_after_a_shot_are_not_lost() {
        let reload = PlayerInput { reload: true, ..default() };
        let melee = PlayerInput { melee: true, ..default() };
        let idle = PlayerInput::default();
        // From the same tick as the shot until the hands are free again.
        for wait in 0..12 {
            let (mut loadout, config) = setup();
            if wait == 0 {
                loadout.step(&PlayerInput { reload: true, ..fire() }, &config);
            } else {
                loadout.step(&fire(), &config);
                (1..wait).for_each(|_| assert!(loadout.step(&idle, &config).is_none()));
                loadout.step(&reload, &config);
            }
            hold(&mut loadout, &config, &idle, config.pistol.fire_interval + 0.05);
            assert_eq!(loadout.hands, Hands::Reloading, "reload pressed {wait} ticks after the shot");
            hold(&mut loadout, &config, &idle, config.pistol.reload_time);
            assert_eq!(loadout.ammo(), Ammo { magazine: 12, reserve: 119 });

            let (mut loadout, config) = setup();
            loadout.step(&fire(), &config);
            (0..wait).for_each(|_| assert!(loadout.step(&idle, &config).is_none()));
            assert_eq!(loadout.step(&melee, &config), Some(AttackKind::Melee), "{wait} ticks after the shot");
        }
    }

    #[test]
    fn a_reload_waits_for_the_shot_that_was_clicked_first() {
        let (mut loadout, config) = setup();
        hold(&mut loadout, &config, &sprint(), 1.0);
        loadout.step(&PlayerInput { fire: true, ..sprint() }, &config);
        loadout.step(&PlayerInput { reload: true, ..sprint() }, &config);
        assert_eq!(hold(&mut loadout, &config, &sprint(), config.sprint_out + 0.2), 1);
        assert_eq!(loadout.hands, Hands::Reloading);
    }

    #[test]
    fn a_click_during_a_reload_does_not_fire_after_it() {
        let (mut loadout, config) = sprinter();
        loadout.step(&PlayerInput { reload: true, ..sprint() }, &config);
        loadout.step(&fire(), &config);
        assert_eq!(hold(&mut loadout, &config, &PlayerInput::default(), config.pistol.reload_time + 0.5), 0);
        assert_eq!(loadout.ammo().magazine, 12);
    }

    #[test]
    fn reload_works_while_the_trigger_is_held_and_is_forgotten_if_useless() {
        let (mut loadout, config) = setup();
        loadout.rifle = Some(Ammo::full(&config.rifle));
        loadout.active = WeaponKind::Rifle;
        hold(&mut loadout, &config, &fire(), 0.5);
        loadout.step(&PlayerInput { reload: true, ..fire() }, &config);
        hold(&mut loadout, &config, &fire(), config.rifle.fire_interval + 0.03);
        assert_eq!(loadout.hands, Hands::Reloading);

        // With a full magazine there is nothing to do, not even after a later shot.
        let (mut loadout, config) = setup();
        loadout.step(&PlayerInput { melee: true, ..default() }, &config);
        loadout.step(&PlayerInput { reload: true, ..default() }, &config);
        hold(&mut loadout, &config, &PlayerInput::default(), 1.0);
        loadout.step(&fire(), &config);
        hold(&mut loadout, &config, &PlayerInput::default(), 0.5);
        assert_eq!((loadout.hands, loadout.ammo().magazine), (Hands::Ready, 11));
    }

    #[test]
    fn pressing_sprint_anew_interrupts_a_reload() {
        let (mut loadout, config) = setup();
        loadout.pistol = Some(Ammo { magazine: 0, reserve: 50 });
        hold(&mut loadout, &config, &PlayerInput::default(), 0.5);
        assert_eq!(loadout.hands, Hands::Reloading);
        hold(&mut loadout, &config, &sprint(), 3.0);
        assert_eq!((loadout.hands, loadout.lowered(&config)), (Hands::Ready, 1.0));
        assert_eq!(loadout.ammo(), Ammo { magazine: 0, reserve: 50 });
        // The empty magazine is reloaded once the sprint is over.
        loadout.step(&PlayerInput::default(), &config);
        assert_eq!(loadout.hands, Hands::Reloading);

        // Holding the key since before the reload does not interrupt it.
        let (mut held, config) = sprinter();
        held.step(&PlayerInput { reload: true, ..sprint() }, &config);
        hold(&mut held, &config, &sprint(), 0.5);
        assert_eq!(held.hands, Hands::Reloading);
        // Letting go and pressing it again does.
        held.step(&PlayerInput::default(), &config);
        held.step(&sprint(), &config);
        assert_eq!(held.hands, Hands::Ready);
    }

    #[test]
    fn rays_hit_the_capsule_and_not_the_air_around_it() {
        let at = Vec3::new(0.0, 0.9, -10.0);
        let shoot = |origin: Vec3, aim: Vec3| ray_hits_zombie(origin, (aim - origin).normalize(), at);
        let eye = Vec3::new(0.0, 1.6, 0.0);
        let near = |found: Option<f32>, wanted: f32| (found.unwrap() - wanted).abs() < 0.02;
        assert!(near(shoot(eye.with_y(0.9), at), 10.0 - ZOMBIE_RADIUS));
        // Straight down onto the head, and up from below the feet.
        assert!(near(ray_hits_zombie(at + Vec3::Y * 5.0, Vec3::NEG_Y, at), 5.0 - ZOMBIE_HEIGHT / 2.0));
        assert!(near(ray_hits_zombie(at - Vec3::Y * 5.0, Vec3::Y, at), 5.0 - ZOMBIE_HEIGHT / 2.0));
        // Just inside and outside the shoulder and the top of the head.
        assert!(shoot(eye, at + Vec3::X * (ZOMBIE_RADIUS - 0.02)).is_some());
        assert!(shoot(eye, at + Vec3::X * (ZOMBIE_RADIUS + 0.02)).is_none());
        assert!(shoot(eye.with_y(1.79), at.with_y(1.79)).is_some());
        assert!(shoot(eye.with_y(1.82), at.with_y(1.82)).is_none());
        // The square corner of the bounding box is empty.
        assert!(shoot(eye.with_y(1.75), at.with_y(1.75) + Vec3::X * 0.3).is_none());
        // Behind the shooter does not count, inside does.
        assert!(ray_hits_zombie(eye, Vec3::Z, at).is_none());
        assert_eq!(ray_hits_zombie(at, Vec3::Z, at), Some(0.0));
    }

    #[test]
    fn melee_only_reaches_what_is_close_and_in_front() {
        let config = WeaponsConfig::embedded().melee;
        let eye = Vec3::new(0.0, 1.6, 0.0);
        let reach = |x, z| melee_reach(eye, PlayerLook::default(), &config, Vec3::new(x, 0.9, z));
        assert!(reach(0.0, -1.5).is_some());
        assert!(reach(0.9, -1.2).is_some());
        assert!(reach(0.0, -config.range - 0.1).is_none());
        assert!(reach(0.0, 1.0).is_none());
        assert!(reach(1.5, -0.5).is_none());
    }
}
