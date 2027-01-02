use crate::rounds::MatchState;
use crate::survival::{Life, Vitals};
use crate::weapons::{Loadout, WeaponKind};
use crate::zombie::{Swings, Zombie};
use bevy::curve::{Curve, Ease, FunctionCurve, Interval};
use bevy::ecs::entity::{EntityMapper, MapEntities};
use bevy::prelude::*;
use core::f32::consts::{FRAC_PI_2, PI, TAU};
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};

/// Identifies incompatible builds: bump it when the protocol changes.
pub const PROTOCOL_ID: u64 = 11;

/// A player character. `slot` is 0..MAX_PLAYERS and picks the colour.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Player {
    pub slot: u8,
}

/// What the server has credited a player with.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub hits: u32,
    pub kills: u32,
    /// Unspent points.
    pub points: u32,
}

/// Where a player is looking. Physics bodies never rotate, so this is separate
/// from avian's `Rotation`.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerLook {
    pub yaw: f32,
    pub pitch: f32,
}

impl PlayerLook {
    pub const MAX_PITCH: f32 = FRAC_PI_2 - 0.02;

    /// Clamps values that came over the network.
    pub fn sanitized(yaw: f32, pitch: f32) -> Self {
        let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
        Self {
            yaw: finite(yaw).rem_euclid(TAU),
            pitch: finite(pitch).clamp(-Self::MAX_PITCH, Self::MAX_PITCH),
        }
    }

    pub fn rotation(self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }
}

impl Ease for PlayerLook {
    fn interpolating_curve_unbounded(start: Self, end: Self) -> impl Curve<Self> {
        // Turn the short way round when yaw wraps past 0/TAU.
        let delta = (end.yaw - start.yaw + PI).rem_euclid(TAU) - PI;
        FunctionCurve::new(Interval::EVERYWHERE, move |t| PlayerLook {
            yaw: start.yaw + delta * t,
            pitch: start.pitch + (end.pitch - start.pitch) * t,
        })
    }
}

/// One tick of player input. Everything the server learns from a client.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Reflect)]
pub struct PlayerInput {
    /// -1, 0 or 1.
    pub forward: i8,
    /// -1, 0 or 1.
    pub right: i8,
    pub sprint: bool,
    pub jump: bool,
    pub fire: bool,
    /// Look down the sights for as long as this is held.
    pub aim: bool,
    pub reload: bool,
    pub melee: bool,
    /// Buy what is in reach, or start a new match.
    pub interact: bool,
    /// Keep helping a downed player up, or boarding up a window.
    pub interact_held: bool,
    pub select: Option<WeaponKind>,
    pub yaw: f32,
    pub pitch: f32,
}

impl PlayerInput {
    /// Sprinting only works forwards. Using a weapon cuts it off, which is up
    /// to `Loadout::free_to_sprint`.
    pub fn wants_to_sprint(&self) -> bool {
        self.sprint && self.forward > 0
    }
}

impl MapEntities for PlayerInput {
    fn map_entities<M: EntityMapper>(&mut self, _: &mut M) {}
}

pub struct ProtocolPlugin;

impl Plugin for ProtocolPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(input::native::InputPlugin::<PlayerInput> {
            // Clients report how far in the past they see everyone else, so the
            // server can judge shots by what the shooter saw. Off by default.
            config: input::InputConfig { lag_compensation: true, ..default() },
        });
        app.component::<Player>().replicate();
        app.component::<Zombie>().replicate();
        app.component::<Swings>().replicate();
        app.component::<Vitals>().replicate();
        app.component::<Life>().replicate().predict();
        app.component::<Tally>().replicate();
        app.component::<MatchState>().replicate();
        app.component::<Loadout>().replicate().predict();
        app.component::<PlayerLook>().replicate().add_linear_interpolation();
        // Position and LinearVelocity are registered by LightyearAvianPlugin.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_takes_the_short_way_round() {
        let a = PlayerLook { yaw: TAU - 0.1, pitch: 0.0 };
        let b = PlayerLook { yaw: 0.1, pitch: 0.0 };
        let mid = PlayerLook::interpolating_curve_unbounded(a, b).sample_unchecked(0.5);
        assert!((mid.yaw - TAU).abs() < 1e-4, "{mid:?}");
    }

    #[test]
    fn hostile_look_values_are_sanitized() {
        let look = PlayerLook::sanitized(f32::NAN, f32::INFINITY);
        assert_eq!(look, PlayerLook::default());
        assert!(PlayerLook::sanitized(0.0, 9.0).pitch < FRAC_PI_2);
    }
}
