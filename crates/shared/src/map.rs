//! The greybox map: a start room (west) and a second room (east), joined by a
//! doorway that starts out closed. All ground is at y = 0; zombies rely on that.

use crate::rounds::MatchState;
use crate::weapons::WeaponKind;
use crate::{GameLayer, MAX_PLAYERS};
use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Surface {
    Floor,
    Wall,
    /// Marks the doorway between the rooms.
    DoorFrame,
    /// Closes the doorway until someone buys it.
    Door,
    /// Low enough to jump onto.
    Crate,
}

/// A static axis-aligned box. Not replicated: each side builds the same map.
#[derive(Component, Clone, Copy, Debug)]
pub struct MapBox {
    pub center: Vec3,
    pub size: Vec3,
    pub surface: Surface,
}

impl MapBox {
    pub fn min(&self) -> Vec3 {
        self.center - self.size / 2.0
    }

    pub fn max(&self) -> Vec3 {
        self.center + self.size / 2.0
    }
}

const WALL_HEIGHT: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StationKind {
    WallWeapon(WeaponKind),
    Door,
}

/// Somewhere to spend points.
#[derive(Clone, Copy, Debug)]
pub struct Station {
    pub kind: StationKind,
    pub at: Vec3,
    /// Points away from the wall it hangs on. Zero if usable from all sides.
    pub front: Vec3,
}

pub const STATIONS: [Station; 3] = [
    Station {
        kind: StationKind::WallWeapon(WeaponKind::Pistol),
        at: Vec3::new(-7.0, 1.4, -8.0),
        front: Vec3::Z,
    },
    Station {
        // Straight ahead when coming through the door.
        kind: StationKind::WallWeapon(WeaponKind::Rifle),
        at: Vec3::new(7.75, 1.4, -0.5),
        front: Vec3::NEG_X,
    },
    Station { kind: StationKind::Door, at: Vec3::new(0.0, 1.2, 0.0), front: Vec3::ZERO },
];

/// Where zombies appear, on the ground.
pub const ZOMBIE_SPAWNS: [Vec3; 8] = [
    Vec3::new(-1.6, 0.0, 6.8),
    Vec3::new(-14.8, 0.0, -6.8),
    Vec3::new(-1.6, 0.0, -6.8),
    Vec3::new(-14.8, 0.0, 6.8),
    Vec3::new(1.6, 0.0, -6.8),
    Vec3::new(1.6, 0.0, 6.8),
    Vec3::new(14.8, 0.0, -6.8),
    Vec3::new(14.8, 0.0, 6.8),
];

/// Everything that never changes.
pub fn boxes() -> Vec<MapBox> {
    use Surface::*;
    // Footprint from (x0, z0) to (x1, z1), between heights y0 and y1.
    let b = |surface, [x0, x1]: [f32; 2], [y0, y1]: [f32; 2], [z0, z1]: [f32; 2]| {
        let (min, max) = (Vec3::new(x0, y0, z0), Vec3::new(x1, y1, z1));
        MapBox { center: (min + max) / 2.0, size: max - min, surface }
    };
    let wall = |x, z| b(Wall, x, [0.0, WALL_HEIGHT], z);
    let low = |x, z| b(Crate, x, [0.0, 0.8], z);
    vec![
        // One floor for both rooms: a seam in the doorway could trip players.
        b(Floor, [-16.5, 16.5], [-1.0, 0.0], [-8.5, 8.5]),
        // Outer walls.
        wall([-16.5, 16.5], [-8.5, -8.0]),
        wall([-16.5, 16.5], [8.0, 8.5]),
        wall([-16.5, -16.0], [-8.5, 8.5]),
        wall([16.0, 16.5], [-8.5, 8.5]),
        // The wall between the rooms, with a 2.5 m doorway.
        wall([-0.25, 0.25], [-8.0, -1.25]),
        wall([-0.25, 0.25], [1.25, 8.0]),
        b(DoorFrame, [-0.3, 0.3], [2.3, WALL_HEIGHT], [-1.25, 1.25]),
        // Start room.
        wall([-11.0, -10.0], [-4.0, -3.0]),
        low([-5.0, -3.0], [-5.0, -3.0]),
        low([-3.5, -2.0], [4.0, 5.5]),
        // Second room: a dividing wall makes it a corridor and a back area.
        wall([7.75, 8.25], [-8.0, 2.0]),
        low([3.0, 5.0], [-4.0, -2.0]),
        low([11.0, 14.0], [-2.5, -1.5]),
        low([11.0, 12.5], [4.0, 5.5]),
    ]
}

pub fn door() -> MapBox {
    MapBox { center: Vec3::new(0.0, 1.15, 0.0), size: Vec3::new(0.3, 2.3, 2.5), surface: Surface::Door }
}

/// Feet position for each player slot.
pub fn spawn_point(slot: u8) -> Vec3 {
    let x = (slot as usize % MAX_PLAYERS) as f32 * 2.0 - 11.0;
    Vec3::new(x, 0.0, 3.0)
}

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_map);
        app.add_systems(Update, sync_door);
    }
}

fn spawn_map(mut commands: Commands) {
    for b in boxes() {
        commands.spawn(solid(b));
    }
    commands.spawn((Door, solid(door())));
}

fn solid(b: MapBox) -> impl Bundle {
    (
        b,
        RigidBody::Static,
        Collider::cuboid(b.size.x, b.size.y, b.size.z),
        CollisionLayers::new(GameLayer::World, LayerMask::ALL),
        Position(b.center),
        Rotation::default(),
        Transform::from_translation(b.center),
    )
}

#[derive(Component)]
struct Door;

/// Makes the door match the state of the match, on the server and on clients.
fn sync_door(
    state: Query<&MatchState, Changed<MatchState>>,
    doors: Query<Entity, With<Door>>,
    mut commands: Commands,
) {
    let Ok(state) = state.single() else { return };
    if state.door_open {
        doors.iter().for_each(|door| commands.entity(door).despawn());
    } else if doors.is_empty() {
        commands.spawn((Door, solid(door())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::{PLAYER_HEIGHT, PLAYER_RADIUS};
    use crate::zombie::{ZOMBIE_HEIGHT, ZOMBIE_RADIUS};

    fn assert_clear(feet: Vec3, radius: f32, height: f32) {
        let min = feet + Vec3::new(-radius, 0.05, -radius);
        let max = feet + Vec3::new(radius, height, radius);
        for b in boxes() {
            let overlaps = min.cmplt(b.max()).all() && max.cmpgt(b.min()).all();
            assert!(!overlaps, "{feet} is inside {b:?}");
        }
    }

    #[test]
    fn spawn_points_are_clear_and_distinct() {
        for slot in 0..MAX_PLAYERS as u8 {
            let p = spawn_point(slot);
            assert!((0..slot).all(|s| spawn_point(s).distance(p) > PLAYER_RADIUS * 2.0));
            assert_clear(p, PLAYER_RADIUS, PLAYER_HEIGHT);
        }
        for p in ZOMBIE_SPAWNS {
            assert_clear(p, ZOMBIE_RADIUS, ZOMBIE_HEIGHT);
        }
    }
}
