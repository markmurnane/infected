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

    fn start(&mut self, hands: Hands, seconds: f32) {
        self.hands = hands;
        self.busy = ticks(seconds);
    }

    /// Advances one tick and returns the attack made in it, if any.
    pub fn step(&mut self, input: &PlayerInput, config: &WeaponsConfig) -> Option<AttackKind> {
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

        // Melee and switching weapons may interrupt a reload, which then has
        // to start over.
        let free = matches!(self.hands, Hands::Ready | Hands::Reloading);
        if input.melee && free {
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
        if self.hands != Hands::Ready {
            return None;
        }

        let gun = config.gun(self.active);
        let ammo = self.ammo();
        // An empty magazine reloads by itself.
        let wants_reload = ammo.magazine == 0 || (input.reload && ammo.magazine < gun.magazine);
        if wants_reload && ammo.reserve > 0 {
            self.start(Hands::Reloading, gun.reload_time);
            return None;
        }
        if input.fire
            && ammo.magazine > 0
            && (gun.automatic || !self.trigger_spent)
            && let Some(ammo) = self.slot_mut(self.active)
        {
            ammo.magazine -= 1;
            self.trigger_spent = true;
            self.shots = self.shots.wrapping_add(1);
            self.start(Hands::Firing, gun.fire_interval);
            return Some(AttackKind::Shot(self.active));
        }
        None
    }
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
            attacks.write(Attack {
                player,
                kind,
                origin: position.0 + Vec3::Y * life.eye_offset(),
                look: PlayerLook::sanitized(input.0.yaw, input.0.pitch),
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
