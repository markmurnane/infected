//! Earning and spending points. The client uses the same rules to show what
//! can be bought; only the server sells.

use crate::config::WeaponsConfig;
use crate::map::{STATIONS, StationKind};
use crate::protocol::PlayerLook;
use crate::weapons::{AttackKind, Loadout, WeaponKind};
use bevy::prelude::*;
use serde::Deserialize;

/// How close a player has to be to buy or repair something.
const REACH: f32 = 2.2;

#[derive(Resource, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct EconomyConfig {
    pub start_points: u32,
    pub hit: u32,
    pub kill: u32,
    pub melee_kill: u32,
    pub door: u32,
    pub pistol: WeaponPrices,
    pub rifle: WeaponPrices,
    pub repair: RepairConfig,
}

/// Boarding up windows.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct RepairConfig {
    /// Points per board.
    pub points: u32,
    pub max_per_round: u32,
    /// Seconds per board.
    pub interval: f32,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct WeaponPrices {
    pub price: u32,
    pub ammo: u32,
}

impl EconomyConfig {
    pub fn embedded() -> Self {
        ron::from_str(include_str!("../../../assets/config/economy.ron"))
            .expect("assets/config/economy.ron is invalid")
    }

    pub fn weapon(&self, kind: WeaponKind) -> &WeaponPrices {
        match kind {
            WeaponKind::Pistol => &self.pistol,
            WeaponKind::Rifle => &self.rifle,
        }
    }

    /// Points for an attack that hit a zombie.
    pub fn reward(&self, attack: AttackKind, killed: bool) -> u32 {
        match (killed, attack) {
            (false, _) => self.hit,
            (true, AttackKind::Shot(_)) => self.kill,
            (true, AttackKind::Melee) => self.melee_kill,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goods {
    Weapon(WeaponKind),
    Ammo(WeaponKind),
    Door,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub goods: Goods,
    pub price: u32,
}

/// Whether a player is close to something and turned towards it. `front` points
/// away from the wall it is on, or is zero if it can be used from all sides.
pub fn within_reach(at: Vec3, front: Vec3, position: Vec3, look: PlayerLook) -> bool {
    let ahead = (Quat::from_rotation_y(look.yaw) * Vec3::NEG_Z).xz();
    let to = (at - position).xz();
    let in_front = front == Vec3::ZERO || to.dot(front.xz()) < 0.0;
    in_front && to.length() <= REACH && to.normalize_or(ahead).dot(ahead) >= 0.5
}

/// What a player standing at `position` can buy right now, whether or not
/// they can afford it. Nothing is ever offered twice: not an open door, nor
/// ammo that is already full.
pub fn offer(
    position: Vec3,
    look: PlayerLook,
    loadout: &Loadout,
    door_open: bool,
    economy: &EconomyConfig,
    weapons: &WeaponsConfig,
) -> Option<Offer> {
    let station = STATIONS
        .iter()
        .filter(|station| within_reach(station.at, station.front, position, look))
        .min_by(|a, b| a.at.distance(position).total_cmp(&b.at.distance(position)))?;
    let (goods, price) = match station.kind {
        StationKind::Door => (!door_open).then_some((Goods::Door, economy.door)),
        StationKind::WallWeapon(kind) => {
            let prices = economy.weapon(kind);
            if !loadout.owns(kind) {
                Some((Goods::Weapon(kind), prices.price))
            } else {
                loadout.needs_ammo(kind, weapons).then_some((Goods::Ammo(kind), prices.ammo))
            }
        }
    }?;
    Some(Offer { goods, price })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PlayerInput;

    /// Stands `distance` in front of a station, looking at it.
    fn at(kind: StationKind, distance: f32) -> (Vec3, PlayerLook) {
        let station = STATIONS.iter().find(|station| station.kind == kind).unwrap();
        let front = if station.front == Vec3::ZERO { Vec3::NEG_X } else { station.front };
        let yaw = f32::atan2(front.x, front.z);
        (station.at + front * distance, PlayerLook::sanitized(yaw, 0.0))
    }

    #[test]
    fn hits_kills_and_melee_kills_pay_differently() {
        let e = EconomyConfig::embedded();
        let shot = AttackKind::Shot(WeaponKind::Pistol);
        assert_eq!(e.reward(shot, false), 10);
        assert_eq!(e.reward(AttackKind::Melee, false), 10);
        assert_eq!(e.reward(shot, true), 60);
        assert_eq!(e.reward(AttackKind::Melee, true), 110);
    }

    #[test]
    fn the_first_round_pays_for_the_door() {
        let e = EconomyConfig::embedded();
        // Even if every kill is a single shot.
        let round = crate::rounds::RoundsConfig::embedded().zombie_count(1, 1) * e.kill;
        assert!(e.start_points < e.door && e.start_points + round >= e.door);
    }

    #[test]
    fn a_wall_weapon_is_sold_first_and_its_ammo_later() {
        let (e, weapons) = (EconomyConfig::embedded(), WeaponsConfig::embedded());
        let mut loadout = Loadout::new(&weapons);
        let (position, look) = at(StationKind::WallWeapon(WeaponKind::Rifle), 1.0);
        let sold = |loadout: &Loadout| offer(position, look, loadout, true, &e, &weapons);
        assert_eq!(sold(&loadout), Some(Offer { goods: Goods::Weapon(WeaponKind::Rifle), price: 1000 }));
        loadout.give(WeaponKind::Rifle, &weapons);
        assert_eq!(sold(&loadout), None, "ammo is full");

        // Fire the whole magazine, so that it reloads from the reserve.
        let fire = PlayerInput { fire: true, ..default() };
        for _ in 0..64 * 6 {
            loadout.step(&fire, &weapons);
        }
        assert_eq!(sold(&loadout), Some(Offer { goods: Goods::Ammo(WeaponKind::Rifle), price: 500 }));
        loadout.refill(WeaponKind::Rifle, &weapons);
        assert_eq!(sold(&loadout), None);
    }

    #[test]
    fn the_door_is_sold_once_and_only_nearby() {
        let (e, weapons) = (EconomyConfig::embedded(), WeaponsConfig::embedded());
        let loadout = Loadout::new(&weapons);
        let (position, look) = at(StationKind::Door, 1.0);
        assert_eq!(
            offer(position, look, &loadout, false, &e, &weapons),
            Some(Offer { goods: Goods::Door, price: 750 })
        );
        assert_eq!(offer(position, look, &loadout, true, &e, &weapons), None);
        let away = PlayerLook::sanitized(look.yaw + core::f32::consts::PI, 0.0);
        assert_eq!(offer(position, away, &loadout, false, &e, &weapons), None);
        let (far, look) = at(StationKind::Door, REACH + 0.2);
        assert_eq!(offer(far, look, &loadout, false, &e, &weapons), None);
    }

    #[test]
    fn wall_weapons_cannot_be_reached_through_their_wall() {
        let (e, weapons) = (EconomyConfig::embedded(), WeaponsConfig::embedded());
        let loadout = Loadout::new(&weapons);
        let (behind, look) = at(StationKind::WallWeapon(WeaponKind::Rifle), -1.0);
        let turned = PlayerLook::sanitized(look.yaw + core::f32::consts::PI, 0.0);
        assert_eq!(offer(behind, turned, &loadout, true, &e, &weapons), None);
    }
}
