//! Where zombies can walk. Works on the ground plane: `Vec2` is (x, z).

use bevy::prelude::*;
use shared::map::{MapBox, Surface};
use shared::zombie::{ZOMBIE_HEIGHT, ZOMBIE_RADIUS};
use vleue_navigator::{NavMesh, Triangulation};

/// Points count as walkable up to this far outside the mesh, which absorbs
/// rounding errors along its edges.
const TOLERANCE: f32 = 0.05;
/// How far `closest` searches. Enough for someone in the middle of a crate.
const SEARCH_RADIUS: f32 = 2.5;

#[derive(Resource)]
pub struct NavMap(NavMesh);

/// A walkable route that starts at the point it was requested from.
pub struct Route {
    pub length: f32,
    /// Corners in walking order, ending at the destination.
    pub corners: Vec<Vec2>,
}

impl NavMap {
    pub fn build(boxes: &[MapBox]) -> Self {
        let outline = |b: &MapBox| {
            let (min, max) = (b.min().xz(), b.max().xz());
            [min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
        };
        let floor = boxes.iter().find(|b| b.surface == Surface::Floor).expect("the map has no floor");
        let mut area = Triangulation::from_outer_edges(&outline(floor));
        // Things high enough to walk under, like the door frame, don't count.
        area.add_obstacles(
            boxes
                .iter()
                .filter(|b| b.surface != Surface::Floor && b.min().y < ZOMBIE_HEIGHT && b.max().y > 0.0)
                .map(outline),
        );
        area.set_agent_radius(ZOMBIE_RADIUS);
        let mut mesh = area.as_navmesh();
        while mesh.merge_polygons() {}
        mesh.set_search_delta(TOLERANCE);
        mesh.set_search_steps((SEARCH_RADIUS / TOLERANCE) as u32);
        mesh.bake();
        Self(NavMesh::from_polyanya_mesh(mesh))
    }

    pub fn contains(&self, point: Vec2) -> bool {
        self.0.is_in_mesh(point)
    }

    /// `point` itself if it is walkable, otherwise the nearest walkable point.
    pub fn closest(&self, point: Vec2) -> Option<Vec2> {
        if self.contains(point) {
            return Some(point);
        }
        self.0.get().get_closest_point(point).map(|found| found.position())
    }

    pub fn route(&self, from: Vec2, to: Vec2) -> Option<Route> {
        let path = self.0.path(from, to)?;
        Some(Route { length: path.length, corners: path.path })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rounds::nav_for;
    use shared::MAX_PLAYERS;
    use shared::map::{STATIONS, StationKind, boxes, spawn_point};
    use shared::windows::WINDOWS;

    /// The middle of the desk in the ward.
    const DESK: Vec2 = Vec2::new(-7.6, -0.9);

    #[test]
    fn every_window_leads_to_every_player_spawn_but_not_outside() {
        let nav = NavMap::build(&boxes());
        for window in WINDOWS {
            let from = window.inside();
            assert!(!nav.contains(window.outside()));
            for slot in 0..MAX_PLAYERS as u8 {
                let to = spawn_point(slot).xz();
                assert!(nav.contains(from) && nav.contains(to));
                let route = nav.route(from, to).unwrap_or_else(|| panic!("no route {from} -> {to}"));
                assert!(route.length >= from.distance(to) - 0.01);
                assert!(route.corners.last().unwrap().distance(to) < 0.01);
            }
        }
    }

    #[test]
    fn routes_between_rooms_use_the_doorway() {
        let nav = NavMap::build(&boxes());
        let mut at = Vec2::new(4.0, 6.0);
        let route = nav.route(at, Vec2::new(-4.0, 6.0)).unwrap();
        let mut crossed = false;
        for corner in route.corners {
            // Where this leg crosses the wall between the rooms, if it does.
            if at.x > 0.0 && corner.x <= 0.0 {
                let z = at.lerp(corner, at.x / (at.x - corner.x)).y;
                assert!(z.abs() <= 1.25 - ZOMBIE_RADIUS + TOLERANCE, "crossed the wall at z = {z}");
                crossed = true;
            }
            at = corner;
        }
        assert!(crossed);
    }

    #[test]
    fn the_closed_door_only_blocks_the_doorway() {
        let nav = nav_for(false);
        let start = spawn_point(0).xz();
        assert!(!nav.contains(Vec2::ZERO));
        assert!(nav.route(Vec2::new(4.0, 6.0), start).is_none());
        // Players can stand in front of everything they may buy.
        for station in STATIONS {
            let front = if station.kind == StationKind::Door { Vec3::NEG_X } else { station.front };
            let at = (station.at + front * 1.2).xz();
            let behind_door = station.at.x > 0.5;
            assert_eq!(nav.route(start, at).is_none(), behind_door, "{station:?}");
            assert!(nav_for(true).route(start, at).is_some(), "{station:?}");
        }
    }

    #[test]
    fn walls_and_props_are_not_walkable_but_the_doorway_is() {
        let nav = NavMap::build(&boxes());
        assert!(nav.contains(Vec2::ZERO));
        for blocked in [Vec2::new(0.0, 5.0), Vec2::new(-10.2, -3.4), DESK] {
            assert!(!nav.contains(blocked), "{blocked}");
        }
        // Someone standing on the desk is still given a reachable spot beside it.
        let beside = nav.closest(DESK).unwrap();
        assert!(beside.distance(DESK) < 1.3);
        assert!(nav.route(Vec2::new(4.0, 6.0), beside).is_some());
        // Nor is anyone safe on top of anything else.
        for top in boxes().iter().filter(|b| b.surface == Surface::Prop && b.max().y < 1.9) {
            for (x, z) in (0..=10).flat_map(|x| (0..=10).map(move |z| (x as f32 / 10.0, z as f32 / 10.0))) {
                let at = top.min().xz() + Vec2::new(x, z) * top.size.xz();
                let gap = nav.closest(at).unwrap().distance(at);
                assert!(gap < 1.35, "{at} on {top:?} is {gap} m from any zombie");
            }
        }
        // Outside the map there is nothing to walk on.
        assert!(nav.closest(Vec2::new(-30.0, 0.0)).is_none());
    }
}
