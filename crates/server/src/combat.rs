//! Decides what attacks hit, as seen by the attacker.

use crate::zombies::ZombieSystems;
use avian3d::prelude::*;
use bevy::prelude::*;
use lightyear::prelude::*;
use shared::TICK_RATE;
use shared::config::WeaponsConfig;
use shared::protocol::Tally;
use shared::shop::EconomyConfig;
use shared::weapons::{Attack, AttackKind, melee_target, trace_shot, use_weapons};
use shared::zombie::Zombie;
use std::collections::VecDeque;

/// How far back shots can be judged. Clients report their own delay, so this
/// also limits what a cheater could claim.
const HISTORY_TICKS: usize = (TICK_RATE / 2.0) as usize;

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            (record_trails, resolve_attacks).chain().after(ZombieSystems).after(use_weapons),
        );
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Health(pub u32);

impl Health {
    /// Returns whether this was the killing blow.
    pub fn damage(&mut self, amount: u32) -> bool {
        let was_alive = self.0 > 0;
        self.0 = self.0.saturating_sub(amount);
        was_alive && self.0 == 0
    }
}

/// Where a zombie was during the last ticks, oldest first.
#[derive(Component, Default)]
pub struct Trail(VecDeque<(Tick, Vec3)>);

impl Trail {
    fn record(&mut self, tick: Tick, at: Vec3) {
        if self.0.len() == HISTORY_TICKS {
            self.0.pop_front();
        }
        self.0.push_back((tick, at));
    }

    /// The position `overstep` of the way from `tick` to the next one, or the
    /// nearest known position.
    fn at(&self, tick: Tick, overstep: f32) -> Option<Vec3> {
        let next = self.0.iter().position(|(recorded, _)| *recorded > tick);
        match next {
            None => self.0.back().map(|(_, at)| *at),
            Some(0) => self.0.front().map(|(_, at)| *at),
            Some(next) => Some(self.0[next - 1].1.lerp(self.0[next].1, overstep)),
        }
    }
}

fn record_trails(timeline: Res<LocalTimeline>, mut zombies: Query<(&Position, &mut Trail)>) {
    for (position, mut trail) in &mut zombies {
        trail.record(timeline.tick(), position.0);
    }
}

fn resolve_attacks(
    timeline: Res<LocalTimeline>,
    config: Res<WeaponsConfig>,
    economy: Res<EconomyConfig>,
    space: SpatialQuery,
    mut attacks: MessageReader<Attack>,
    mut players: Query<(&ControlledBy, &mut Tally)>,
    delays: Query<&InterpolationDelay>,
    mut zombies: Query<(Entity, &Trail, &mut Health), With<Zombie>>,
    mut commands: Commands,
) {
    for attack in attacks.read() {
        let Ok((client, mut tally)) = players.get_mut(attack.player) else {
            continue;
        };
        // Solo players have no delay: they see zombies where they are.
        let delay = delays.get(client.owner).copied().unwrap_or_default();
        let (tick, overstep) = delay.tick_and_overstep(timeline.tick());
        let targets = zombies
            .iter()
            .filter(|(.., health)| health.0 > 0)
            .filter_map(|(zombie, trail, _)| Some((zombie, trail.at(tick, overstep)?)));

        let (target, damage) = match attack.kind {
            AttackKind::Shot(weapon) => {
                let gun = config.gun(weapon);
                let Ok(direction) = Dir3::new(attack.look.rotation() * Vec3::NEG_Z) else {
                    continue;
                };
                (trace_shot(&space, attack.origin, direction, gun.range, targets).zombie, gun.damage)
            }
            AttackKind::Melee => (
                melee_target(&space, attack.origin, attack.look, &config.melee, targets),
                config.melee.damage,
            ),
        };
        if let Some(target) = target
            && let Ok((.., mut health)) = zombies.get_mut(target)
        {
            tally.hits += 1;
            let killed = health.damage(damage);
            tally.points = tally.points.saturating_add(economy.reward(attack.kind, killed));
            if killed {
                tally.kills += 1;
                commands.entity(target).despawn();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightyear::core::time::TickDelta;
    use shared::protocol::PlayerLook;
    use shared::weapons::WeaponKind;

    #[test]
    fn damage_kills_exactly_once() {
        let mut health = Health(100);
        assert!(!health.damage(60));
        assert!(health.damage(60));
        assert_eq!(health, Health(0));
        assert!(!health.damage(60));
    }

    #[test]
    fn weapons_need_the_intended_number_of_hits() {
        let config = WeaponsConfig::embedded();
        let full = shared::rounds::RoundsConfig::embedded().zombie_health(1);
        let hits = |damage| {
            let mut health = Health(full);
            (1..).find(|_| health.damage(damage)).unwrap()
        };
        assert_eq!(hits(config.pistol.damage), 4);
        assert_eq!(hits(config.rifle.damage), 3);
        assert_eq!(hits(config.melee.damage), 2);
    }

    #[test]
    fn trails_interpolate_and_forget() {
        let mut trail = Trail::default();
        assert_eq!(trail.at(Tick(5), 0.0), None);
        for tick in 0..100 {
            trail.record(Tick(tick), Vec3::X * tick as f32);
        }
        assert_eq!(trail.0.len(), HISTORY_TICKS);
        assert_eq!(trail.at(Tick(90), 0.0), Some(Vec3::X * 90.0));
        assert!((trail.at(Tick(90), 0.25).unwrap().x - 90.25).abs() < 1e-4);
        // Too old or too new: as close as possible.
        assert_eq!(trail.at(Tick(3), 0.0), Some(Vec3::X * (100 - HISTORY_TICKS) as f32));
        assert_eq!(trail.at(Tick(200), 0.5), Some(Vec3::X * 99.0));
    }

    /// One shot down the -Z axis at a zombie that crossed it `ago` ticks
    /// before and has walked 2 m sideways since. Returns the hits.
    fn shoot_with_delay(delay_ticks: i32, ago: i32) -> u32 {
        const NOW: i32 = 40;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, PhysicsPlugins::default()));
        app.insert_resource(WeaponsConfig::embedded()).insert_resource(EconomyConfig::embedded());
        app.add_message::<Attack>();
        app.finish();
        let world = app.world_mut();
        let mut timeline = LocalTimeline::default();
        timeline.apply_delta(NOW);
        world.insert_resource(timeline);
        let mut trail = Trail::default();
        for tick in 0..=NOW {
            let x = (tick - (NOW - ago)) as f32 * 2.0 / ago as f32;
            trail.record(Tick(tick as u32), Vec3::new(x, 0.9, -8.0));
        }
        world.spawn((Zombie, trail, Health(100)));
        let client = world.spawn(InterpolationDelay { delay: TickDelta::from(delay_ticks).into() }).id();
        let player =
            world.spawn((ControlledBy { owner: client, lifetime: default() }, Tally::default())).id();
        world.write_message(Attack {
            player,
            kind: AttackKind::Shot(WeaponKind::Pistol),
            origin: Vec3::new(0.0, 1.2, 0.0),
            look: PlayerLook::default(),
        });
        world.run_system_cached(resolve_attacks).unwrap();
        let tally = world.get::<Tally>(player).unwrap();
        assert_eq!(tally.points, tally.hits * 10);
        tally.hits
    }

    #[test]
    fn shots_are_judged_by_what_the_shooter_saw() {
        // The shooter sees 15 ticks into the past, when the zombie was in line.
        assert_eq!(shoot_with_delay(15, 15), 1);
        // Without compensation the same shot misses: the zombie has moved on.
        assert_eq!(shoot_with_delay(0, 15), 0);
    }
}
