//! The milestone 1 test yard: a walled floor with crates to jump on.
//! The real two-room map replaces this in milestone 2.

use crate::{GameLayer, MAX_PLAYERS};
use avian3d::prelude::*;
use bevy::prelude::*;

/// Half the side length of the walled area.
pub const HALF_SIZE: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Surface {
    Floor,
    Wall,
    Crate,
}

/// A static axis-aligned box. Not replicated: each side builds the same map.
#[derive(Component, Clone, Copy, Debug)]
pub struct MapBox {
    pub center: Vec3,
    pub size: Vec3,
    pub surface: Surface,
}

pub fn boxes() -> Vec<MapBox> {
    let b = |x, y, z, sx, sy, sz, surface| MapBox {
        center: Vec3::new(x, y, z),
        size: Vec3::new(sx, sy, sz),
        surface,
    };
    let (h, len) = (HALF_SIZE, HALF_SIZE * 2.0 + 1.0);
    vec![
        b(0.0, -0.5, 0.0, len, 1.0, len, Surface::Floor),
        b(0.0, 1.5, -h, len, 3.0, 1.0, Surface::Wall),
        b(0.0, 1.5, h, len, 3.0, 1.0, Surface::Wall),
        b(-h, 1.5, 0.0, 1.0, 3.0, len, Surface::Wall),
        b(h, 1.5, 0.0, 1.0, 3.0, len, Surface::Wall),
        b(0.0, 1.5, -5.0, 6.0, 3.0, 0.5, Surface::Wall),
        b(5.0, 0.4, 2.0, 2.0, 0.8, 2.0, Surface::Crate),
        b(7.0, 0.8, 2.0, 2.0, 1.6, 2.0, Surface::Crate),
        b(-6.0, 0.4, 3.0, 1.5, 0.8, 1.5, Surface::Crate),
    ]
}

/// Feet position for each player slot.
pub fn spawn_point(slot: u8) -> Vec3 {
    let x = (slot as usize % MAX_PLAYERS) as f32 * 2.0 - 3.0;
    Vec3::new(x, 0.0, 6.0)
}

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_map);
    }
}

fn spawn_map(mut commands: Commands) {
    for b in boxes() {
        commands.spawn((
            b,
            RigidBody::Static,
            Collider::cuboid(b.size.x, b.size.y, b.size.z),
            CollisionLayers::new(GameLayer::World, LayerMask::ALL),
            Position(b.center),
            Rotation::default(),
            Transform::from_translation(b.center),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::{PLAYER_HEIGHT, PLAYER_RADIUS};

    #[test]
    fn spawn_points_are_clear_and_distinct() {
        for slot in 0..MAX_PLAYERS as u8 {
            let p = spawn_point(slot);
            assert!((0..slot).all(|s| spawn_point(s).distance(p) > PLAYER_RADIUS * 2.0));
            let (min, max) = (
                p + Vec3::new(-PLAYER_RADIUS, 0.05, -PLAYER_RADIUS),
                p + Vec3::new(PLAYER_RADIUS, PLAYER_HEIGHT, PLAYER_RADIUS),
            );
            for b in boxes() {
                let (bmin, bmax) = (b.center - b.size / 2.0, b.center + b.size / 2.0);
                let overlaps = min.cmplt(bmax).all() && max.cmpgt(bmin).all();
                assert!(!overlaps, "slot {slot} spawns inside {b:?}");
            }
        }
    }
}
