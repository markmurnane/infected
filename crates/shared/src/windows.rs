//! Boarded windows in the outer walls. Zombies come from outside: they tear
//! the boards off and climb in, and players can put the boards back.

use crate::protocol::PlayerLook;
use crate::rounds::MatchState;
use crate::shop::within_reach;
use crate::zombie::ZOMBIE_HEIGHT;
use bevy::prelude::*;

/// Boards on a window that is whole.
pub const BOARDS: u8 = 5;
pub const WINDOW_WIDTH: f32 = 1.5;
/// Between which heights the opening is.
pub const WINDOW_SILL: f32 = 0.8;
pub const WINDOW_TOP: f32 = 2.4;
pub const WALL_THICKNESS: f32 = 0.5;

/// How far from the walls zombies stand before and after climbing through.
const STANDOFF: f32 = 0.4;
/// How far outside the walls zombies appear.
const SPAWN_DEPTH: f32 = 5.0;

#[derive(Clone, Copy, Debug)]
pub struct Window {
    /// On the ground, in the middle of the wall.
    pub at: Vec3,
    /// Points into the room.
    pub inward: Vec3,
}

const fn window(x: f32, z: f32, inward: Vec3) -> Window {
    Window { at: Vec3::new(x, 0.0, z), inward }
}

pub const WINDOWS: [Window; 8] = [
    // Ward.
    window(-12.0, -8.25, Vec3::Z),
    window(-16.25, 0.0, Vec3::X),
    window(-5.0, 8.25, Vec3::NEG_Z),
    // Pharmacy, operating theatre, the end of the corridor, reception, morgue.
    window(4.0, -8.25, Vec3::Z),
    window(13.5, -8.25, Vec3::Z),
    window(24.25, 0.0, Vec3::NEG_X),
    window(10.5, 8.25, Vec3::NEG_Z),
    window(19.0, 8.25, Vec3::NEG_Z),
];

impl Window {
    /// Along the wall, to the left for someone looking out.
    pub fn along(&self) -> Vec3 {
        self.inward.cross(Vec3::Y)
    }

    /// A point on the ground plane, `depth` metres out from the middle of the
    /// wall and `side` metres along it.
    fn point(&self, depth: f32, side: f32) -> Vec2 {
        (self.at - self.inward * depth + self.along() * side).xz()
    }

    /// The inverse of `point`.
    fn depth_and_side(&self, at: Vec2) -> (f32, f32) {
        let to = at - self.at.xz();
        (-to.dot(self.inward.xz()), to.dot(self.along().xz()))
    }

    /// Where zombies start to climb.
    pub fn outside(&self) -> Vec2 {
        self.point(WALL_THICKNESS / 2.0 + STANDOFF, 0.0)
    }

    /// Where they end up.
    pub fn inside(&self) -> Vec2 {
        self.point(-WALL_THICKNESS / 2.0 - STANDOFF, 0.0)
    }

    /// Where zombies for this window appear.
    pub fn spawns(&self) -> [Vec2; 3] {
        [-1.5, 0.0, 1.5].map(|side| self.point(WALL_THICKNESS / 2.0 + SPAWN_DEPTH, side))
    }

    /// Keeps a point out of the wall, and near this window.
    pub fn clamp_outside(&self, at: Vec2) -> Vec2 {
        let (depth, side) = self.depth_and_side(at);
        self.point(depth.max(WALL_THICKNESS / 2.0 + STANDOFF), side.clamp(-2.5, 2.5))
    }

    /// Whether a zombie standing outside at `at` can tear at the boards.
    pub fn in_front(&self, at: Vec2) -> bool {
        let (depth, side) = self.depth_and_side(at);
        depth < WALL_THICKNESS / 2.0 + STANDOFF + 0.3 && side.abs() < 0.9
    }

    /// Whether the zombie whose middle is at `zombie` is climbing through.
    fn occupied_by(&self, zombie: Vec3) -> bool {
        zombie.y > ZOMBIE_HEIGHT / 2.0 + 0.01 && zombie.xz().distance(self.at.xz()) < 1.0
    }
}

/// The window that a player standing at `position` can board up, if it has
/// boards missing and no zombie is in it.
pub fn repair_target(
    position: Vec3,
    look: PlayerLook,
    state: &MatchState,
    mut zombies: impl Iterator<Item = Vec3>,
) -> Option<usize> {
    let index = WINDOWS.iter().position(|window| {
        let face = window.at + window.inward * (WALL_THICKNESS / 2.0);
        within_reach(face, window.inward, position, look)
    })?;
    let blocked = state.torn[index] == 0 || zombies.any(|zombie| WINDOWS[index].occupied_by(zombie));
    (!blocked).then_some(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn looking(direction: Vec3) -> PlayerLook {
        PlayerLook::sanitized(f32::atan2(-direction.x, -direction.z), 0.0)
    }

    #[test]
    fn places_around_a_window_are_on_the_right_side_of_the_wall() {
        for window in WINDOWS {
            let depth = |at| window.depth_and_side(at).0;
            assert!(depth(window.outside()) > 0.5 && depth(window.inside()) < -0.5);
            assert!(window.in_front(window.outside()));
            for spawn in window.spawns() {
                assert!(depth(spawn) > 5.0 && !window.in_front(spawn));
                assert!(window.clamp_outside(spawn).distance(spawn) < 1e-4);
            }
            assert!(window.clamp_outside(window.inside()).distance(window.outside()) < 1e-4);
            // Outside means away from the middle of the map.
            assert!(window.outside().length() > window.inside().length());
        }
    }

    #[test]
    fn a_damaged_window_is_repaired_from_inside_and_up_close() {
        for (index, window) in WINDOWS.iter().enumerate() {
            let mut state = MatchState::default();
            let (out, near) = (looking(-window.inward), window.at + window.inward * 1.5 + Vec3::Y * 0.9);
            let target = |state: &MatchState, at, look| repair_target(at, look, state, [].into_iter());
            assert_eq!(target(&state, near, out), None, "nothing is missing");
            state.torn[index] = 1;
            assert_eq!(target(&state, near, out), Some(index));
            assert_eq!(target(&state, near, looking(window.inward)), None);
            assert_eq!(target(&state, near + window.inward * 2.0, out), None);
            assert_eq!(target(&state, near - window.inward * 3.0, looking(window.inward)), None);

            let zombie = |at: Vec2, y| [Vec3::new(at.x, y, at.y)].into_iter();
            let standing = zombie(window.outside(), ZOMBIE_HEIGHT / 2.0);
            assert_eq!(repair_target(near, out, &state, standing), Some(index));
            let climbing = zombie(window.at.xz(), 1.5);
            assert_eq!(repair_target(near, out, &state, climbing), None);
        }
    }
}
