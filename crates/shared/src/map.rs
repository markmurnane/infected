//! The map, an abandoned hospital: a ward in the west, where players start, and
//! behind a door that starts out closed, a corridor with rooms on both sides. The outer walls have boarded windows, which
//! zombies climb through (see `windows`). All ground is at y = 0; zombies rely on that.

use crate::props::PROPS;
use crate::rounds::MatchState;
use crate::weapons::WeaponKind;
use crate::windows::{WALL_THICKNESS, WINDOW_SILL, WINDOW_TOP, WINDOW_WIDTH, WINDOWS, Window};
use crate::{GameLayer, MAX_PLAYERS};
use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Surface {
    Floor,
    /// Outside, where only zombies go.
    Ground,
    Wall,
    /// Above and below a window.
    WindowFrame,
    Ceiling,
    /// Above an opening between rooms.
    Lintel,
    /// Closes the doorway until someone buys it.
    Door,
    /// What `props` are made of, as far as bumping into them goes.
    Prop,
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

pub const WALL_HEIGHT: f32 = 3.4;
/// The edges of the building, in the middle of its outer walls.
const WEST: f32 = -16.25;
const EAST: f32 = 24.25;
const SIDE: f32 = 8.25;
const DOOR_HEIGHT: f32 = 2.3;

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
        kind: StationKind::WallWeapon(WeaponKind::Rifle),
        at: Vec3::new(6.9, 1.4, -1.6),
        front: Vec3::Z,
    },
    Station { kind: StationKind::Door, at: Vec3::new(0.0, 1.2, 0.0), front: Vec3::ZERO },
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
    let (west, east, side) = (WEST - 0.25, EAST + 0.25, SIDE + 0.25);
    let mut boxes = vec![
        // One floor for all rooms: a seam in a doorway could trip players.
        b(Floor, [west, east], [-1.0, 0.0], [-side, side]),
        // Slightly lower, so that the two do not flicker where they overlap.
        b(Ground, [-46.0, 54.0], [-1.02, -0.02], [-38.0, 38.0]),
        b(Ceiling, [west, east], [WALL_HEIGHT, WALL_HEIGHT + 0.2], [-side, side]),
        // The wall behind the ward, with a 2.5 m doorway.
        wall([-0.25, 0.25], [-8.0, -1.25]),
        wall([-0.25, 0.25], [1.25, 8.0]),
        b(Lintel, [-0.25, 0.25], [DOOR_HEIGHT, WALL_HEIGHT], [-1.25, 1.25]),
    ];
    // Pillars of the ward.
    for (x, z) in [(-10.2, -3.4), (-4.6, -3.4), (-10.2, 4.3), (-4.6, 4.3)] {
        boxes.push(wall([x - 0.25, x + 0.25], [z - 0.25, z + 0.25]));
    }
    // Walls with openings: along x at a z range, and the other way round.
    let mut row =
        |[from, to]: [f32; 2], gaps: &[[f32; 2]], place: &dyn Fn([f32; 2]) -> ([f32; 2], [f32; 2])| {
            let mut at = from;
            for gap in gaps {
                let (x, z) = place([at, gap[0]]);
                boxes.push(wall(x, z));
                let (x, z) = place(*gap);
                boxes.push(b(Lintel, x, [DOOR_HEIGHT, WALL_HEIGHT], z));
                at = gap[1];
            }
            let (x, z) = place([at, to]);
            boxes.push(wall(x, z));
        };
    // Both sides of the corridor.
    row([0.25, 18.5], &[[2.8, 4.8], [9.4, 11.2], [15.6, 17.4]], &|x| (x, [-1.9, -1.6]));
    row([0.25, 24.0], &[[3.0, 5.4], [9.6, 12.0], [15.5, 17.7], [20.6, 22.8]], &|x| (x, [1.6, 1.9]));
    // Pharmacy, operating theatre, waiting area.
    row([-8.0, -1.9], &[[-5.6, -3.6]], &|z| ([7.6, 7.9], z));
    row([-8.0, -1.9], &[], &|z| ([18.2, 18.5], z));
    // Reception, morgue.
    row([1.9, 8.0], &[[5.0, 7.0]], &|z| ([13.9, 14.2], z));
    boxes.extend(PROPS.iter().map(|prop| prop.solid()));
    boxes.extend(outer_walls());
    boxes
}

/// The four outer walls, with a gap for each window.
fn outer_walls() -> Vec<MapBox> {
    let mut boxes = Vec::new();
    // The long walls include the corners.
    let (long, short) = ((EAST - WEST + WALL_THICKNESS) / 2.0, SIDE - WALL_THICKNESS / 2.0);
    // The middle of each wall, and half its length.
    for (middle, half) in [
        (Vec3::new((WEST + EAST) / 2.0, 0.0, -SIDE), long),
        (Vec3::new((WEST + EAST) / 2.0, 0.0, SIDE), long),
        (Vec3::new(WEST, 0.0, 0.0), short),
        (Vec3::new(EAST, 0.0, 0.0), short),
    ] {
        let along = if middle.z != 0.0 { Vec3::X } else { Vec3::Z };
        let across = Vec3::ONE - along - Vec3::Y;
        // A piece of this wall, `from` and `to` metres from its middle.
        let mut piece = |surface, [from, to]: [f32; 2], [low, high]: [f32; 2]| {
            boxes.push(MapBox {
                center: middle + along * ((from + to) / 2.0) + Vec3::Y * ((low + high) / 2.0),
                size: along * (to - from) + across * WALL_THICKNESS + Vec3::Y * (high - low),
                surface,
            });
        };
        let mut gaps: Vec<f32> = WINDOWS
            .iter()
            .filter(|window| (window.at - middle).dot(across) == 0.0)
            .map(|window| (window.at - middle).dot(along))
            .collect();
        gaps.sort_by(f32::total_cmp);
        let mut from = -half;
        for gap in gaps {
            let (start, end) = (gap - WINDOW_WIDTH / 2.0, gap + WINDOW_WIDTH / 2.0);
            piece(Surface::Wall, [from, start], [0.0, WALL_HEIGHT]);
            piece(Surface::WindowFrame, [start, end], [0.0, WINDOW_SILL]);
            piece(Surface::WindowFrame, [start, end], [WINDOW_TOP, WALL_HEIGHT]);
            from = end;
        }
        piece(Surface::Wall, [from, half], [0.0, WALL_HEIGHT]);
    }
    boxes
}

/// Fills a window, so that players cannot leave through it.
fn barrier(window: &Window) -> impl Bundle {
    let size =
        window.along().abs() * WINDOW_WIDTH + window.inward.abs() * WALL_THICKNESS + Vec3::Y * WALL_HEIGHT;
    let center = window.at + Vec3::Y * (WALL_HEIGHT / 2.0);
    (
        RigidBody::Static,
        Collider::cuboid(size.x, size.y, size.z),
        CollisionLayers::new(GameLayer::Barrier, LayerMask::ALL),
        Position(center),
        Rotation::default(),
        Transform::from_translation(center),
    )
}

pub fn door() -> MapBox {
    MapBox { center: Vec3::new(0.0, 1.15, 0.0), size: Vec3::new(0.12, 2.3, 2.5), surface: Surface::Door }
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
    for window in &WINDOWS {
        commands.spawn(barrier(window));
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
        for window in WINDOWS {
            for at in window.spawns().into_iter().chain([window.outside(), window.inside()]) {
                assert_clear(Vec3::new(at.x, 0.0, at.y), ZOMBIE_RADIUS, ZOMBIE_HEIGHT);
            }
        }
    }

    #[test]
    fn every_window_is_a_gap_in_an_otherwise_closed_wall() {
        let solid_at = |at: Vec3| boxes().iter().any(|b| at.cmpgt(b.min()).all() && at.cmplt(b.max()).all());
        for window in WINDOWS {
            let at = |side: f32, y: f32| window.at + window.along() * side + Vec3::Y * y;
            let edge = WINDOW_WIDTH / 2.0;
            for side in [0.0, edge - 0.01, 0.01 - edge] {
                assert!(!solid_at(at(side, WINDOW_SILL + 0.01)) && !solid_at(at(side, WINDOW_TOP - 0.01)));
                assert!(solid_at(at(side, WINDOW_SILL - 0.01)) && solid_at(at(side, WINDOW_TOP + 0.01)));
            }
            for side in [edge + 0.01, -edge - 0.01] {
                assert!(solid_at(at(side, 1.5)));
            }
        }
        for corner in [Vec2::new(EAST, SIDE), Vec2::new(WEST, SIDE), Vec2::new(EAST, -SIDE)] {
            assert!(solid_at(Vec3::new(corner.x, 1.5, corner.y)));
        }
        // Nobody can buy something and repair a window at the same time.
        for station in STATIONS {
            assert!(WINDOWS.iter().all(|window| window.at.distance(station.at) > 4.5), "{station:?}");
        }
    }
}
