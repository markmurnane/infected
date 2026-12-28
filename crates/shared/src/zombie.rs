//! What clients know about zombies. Their behaviour lives in the server crate.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

pub const ZOMBIE_RADIUS: f32 = 0.35;
pub const ZOMBIE_HEIGHT: f32 = 1.8;

#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Zombie;

/// Attacks so far. Clients show one whenever this goes up.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Swings(pub u8);
