//! The visible sides of everything in the map, and their place on the lightmap.

use crate::rooms::{Material, ROOMS, nearest_room};
use bevy::math::{Rect, Vec2, Vec3, Vec3Swizzles};
use shared::map::{MapBox, Surface, WALL_HEIGHT, boxes};

/// Width and height of the lightmap, in pixels.
pub const ATLAS: u32 = 1024;
/// Pixels per metre on the lightmap.
const INDOORS: f32 = 18.0;
const OUTDOORS: f32 = 0.8;

/// A rectangle. Seen from the front, `right` and `up` are its full width and
/// height.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub corner: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub material: Material,
    /// Its pixels on the lightmap: left, top, width, height.
    pub pixels: [u32; 4],
}

impl Face {
    fn new(corner: Vec3, right: Vec3, up: Vec3, material: Material) -> Self {
        Self { corner, right, up, material, pixels: [0; 4] }
    }

    pub fn normal(&self) -> Vec3 {
        self.right.cross(self.up).normalize()
    }

    /// `at` goes from 0 to 1 to the right and up.
    pub fn point(&self, at: Vec2) -> Vec3 {
        self.corner + self.right * at.x + self.up * at.y
    }

    /// The inverse of `point`, for anything in front of or behind the face.
    pub fn locate(&self, point: Vec3) -> Vec2 {
        let to = point - self.corner;
        Vec2::new(
            to.dot(self.right) / self.right.length_squared(),
            to.dot(self.up) / self.up.length_squared(),
        )
    }

    /// Texture coordinates in metres. They line up across neighbouring faces.
    pub fn metres(&self, at: Vec2) -> Vec2 {
        let point = self.point(at);
        Vec2::new(point.dot(self.right.normalize()), -point.dot(self.up.normalize()))
    }

    /// Coordinates on the lightmap. The outermost pixels are centred on the
    /// edges, so that nothing bleeds in from the neighbours on the map.
    pub fn light(&self, at: Vec2) -> Vec2 {
        let at = at.clamp(Vec2::ZERO, Vec2::ONE);
        let [x, y, w, h] = self.pixels.map(|n| n as f32);
        Vec2::new(x + 0.5 + at.x * (w - 1.0), y + 0.5 + (1.0 - at.y) * (h - 1.0)) / ATLAS as f32
    }

    fn outdoors(&self) -> bool {
        matches!(self.material, Material::Ground | Material::Outside)
    }
}

fn inside(b: &MapBox, at: Vec3) -> bool {
    at.cmpgt(b.min()).all() && at.cmplt(b.max()).all()
}

/// Everything there is to see of the building. The order never changes.
pub fn faces() -> Vec<Face> {
    let boxes = boxes();
    let mut faces = Vec::new();
    let flat = |area: Rect, y: f32, up: bool, material| {
        let size = area.size();
        if up {
            let corner = Vec3::new(area.min.x, y, area.max.y);
            Face::new(corner, Vec3::X * size.x, Vec3::NEG_Z * size.y, material)
        } else {
            let corner = Vec3::new(area.min.x, y, area.min.y);
            Face::new(corner, Vec3::X * size.x, Vec3::Z * size.y, material)
        }
    };
    for room in &ROOMS {
        faces.push(flat(room.area, 0.0, true, room.floor));
        faces.push(flat(room.area, WALL_HEIGHT, false, Material::CeilingPlaster));
    }
    for b in &boxes {
        let area = Rect { min: b.min().xz(), max: b.max().xz() };
        match b.surface {
            Surface::Ground => faces.push(flat(area, b.max().y, true, Material::Ground)),
            Surface::Ceiling => faces.push(flat(area, b.max().y, true, Material::Outside)),
            // The threshold in a doorway, and what is above it.
            Surface::Lintel => {
                faces.push(flat(area, 0.0, true, Material::Concrete));
                faces.push(flat(area, b.min().y, false, Material::Plaster));
                sides(b, &boxes, &mut faces);
            }
            Surface::WindowFrame => {
                let sill = b.min().y == 0.0;
                faces.push(flat(area, if sill { b.max().y } else { b.min().y }, sill, Material::Concrete));
                sides(b, &boxes, &mut faces);
            }
            Surface::Wall => sides(b, &boxes, &mut faces),
            Surface::Floor | Surface::Door | Surface::Prop => {}
        }
    }
    place(&mut faces);
    faces
}

/// The four sides of a wall, cut up where rooms or materials change.
fn sides(b: &MapBox, boxes: &[MapBox], faces: &mut Vec<Face>) {
    let building = boxes.iter().find(|b| b.surface == Surface::Floor).unwrap();
    for normal in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
        let right = Vec3::Y.cross(normal);
        let middle = b.center + normal * (b.size * normal).length() / 2.0;
        let half = (b.size * right).length() / 2.0;
        // The strip between `from` and `to` metres right of the middle.
        let mut strip = |from: f32, to: f32, low: f32, high: f32, material| {
            let (low, high) = (low.max(b.min().y), high.min(b.max().y));
            if to - from > 0.01 && high - low > 0.01 {
                let corner = (middle + right * from).with_y(low);
                faces.push(Face::new(corner, right * (to - from), Vec3::Y * (high - low), material));
            }
        };
        let front = middle + normal * 0.05;
        if (front.xz() - building.center.xz()).abs().cmpge(building.size.xz() / 2.0).any() {
            strip(-half, half, 0.0, WALL_HEIGHT, Material::Outside);
            continue;
        }
        let mut in_room = false;
        for room in &ROOMS {
            let edges = [room.area.min, room.area.max]
                .map(|corner| (Vec3::new(corner.x, 0.0, corner.y) - middle).dot(right).clamp(-half, half));
            let depth = front.xz() * normal.xz().abs();
            let (min, max) = (room.area.min * normal.xz().abs(), room.area.max * normal.xz().abs());
            if depth.cmplt(min).any() || depth.cmpgt(max).any() {
                continue;
            }
            let (from, to) = (edges[0].min(edges[1]), edges[0].max(edges[1]));
            strip(from, to, 0.0, room.split, room.low);
            strip(from, to, room.split, WALL_HEIGHT, room.high);
            in_room |= to - from > 0.01;
        }
        // What is left faces a doorway or a window, or touches another wall.
        if !in_room && !boxes.iter().any(|other| inside(other, front)) {
            let room = nearest_room(front.xz());
            // Only as high as the opening is.
            let touching = |y: f32| boxes.iter().find(|other| inside(other, front.with_y(y)));
            let low = touching(0.1).map_or(0.0, |below| below.max().y);
            let high = touching(WALL_HEIGHT - 0.1).map_or(WALL_HEIGHT, |above| above.min().y);
            strip(-half, half, low, high.min(room.split), room.low);
            strip(-half, half, low.max(room.split), high, room.high);
        }
    }
}

/// Packs all faces onto the lightmap in rows, tallest first.
fn place(faces: &mut [Face]) {
    for face in faces.iter_mut() {
        let density = if face.outdoors() { OUTDOORS } else { INDOORS };
        let pixels = |length: f32| ((length * density).ceil() as u32 + 1).max(2);
        face.pixels = [0, 0, pixels(face.right.length()), pixels(face.up.length())];
    }
    let mut order: Vec<usize> = (0..faces.len()).collect();
    order.sort_by_key(|i| core::cmp::Reverse(faces[*i].pixels[3]));
    let (mut x, mut y, mut row) = (0, 0, 0);
    for i in order {
        let [left, top, width, height] = &mut faces[i].pixels;
        if x + *width > ATLAS {
            (x, y, row) = (0, y + row, 0);
        }
        (*left, *top) = (x, y);
        x += *width;
        row = row.max(*height);
        assert!(x <= ATLAS && y + row <= ATLAS, "the lightmap is too small");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_go_both_ways_and_stay_on_the_lightmap() {
        for face in faces() {
            let at = Vec2::new(0.25, 0.75);
            assert!(face.locate(face.point(at) + face.normal()).distance(at) < 1e-3);
            for at in [Vec2::ZERO, Vec2::ONE] {
                let light = face.light(at) * ATLAS as f32;
                let [x, y, w, h] = face.pixels.map(|n| n as f32);
                assert!(light.x > x && light.x < x + w && light.y > y && light.y < y + h);
            }
        }
    }

    #[test]
    fn faces_look_into_the_open_and_cover_all_walls() {
        let (boxes, faces) = (boxes(), faces());
        for face in &faces {
            let front = face.point(Vec2::splat(0.5)) + face.normal() * 0.02;
            let hidden = boxes.iter().any(|b| b.surface != Surface::Prop && inside(b, front));
            assert!(!hidden, "{face:?} is inside something");
        }
        // Look around from the middle of each room, and see faces everywhere.
        for room in &ROOMS {
            let eye = room.area.center().extend(1.7).xzy();
            for i in 0..200 {
                let angle = i as f32 * 0.1;
                let ray = Vec3::new(angle.cos(), (i as f32 * 0.37).sin() * 0.5, angle.sin()).normalize();
                let hit = |point: Vec3, normal: Vec3| {
                    let to = (point - eye).dot(normal) / ray.dot(normal);
                    (to > 0.0).then_some(to)
                };
                let wall = boxes
                    .iter()
                    .filter(|b| !matches!(b.surface, Surface::Prop | Surface::Floor))
                    .filter_map(|b| {
                        let (a, c) = ((b.min() - eye) / ray, (b.max() - eye) / ray);
                        let (near, far) = (a.min(c).max_element(), a.max(c).min_element());
                        (near < far && near > 0.0).then_some(near)
                    })
                    .fold(f32::INFINITY, f32::min);
                let seen = faces
                    .iter()
                    .filter(|face| face.normal().dot(ray) < 0.0)
                    .filter_map(|face| {
                        let distance = hit(face.corner, face.normal())?;
                        let at = face.locate(eye + ray * distance);
                        let covered =
                            at.cmpge(Vec2::splat(-1e-3)).all() && at.cmple(Vec2::splat(1.001)).all();
                        covered.then_some(distance)
                    })
                    .fold(f32::INFINITY, f32::min);
                assert!(
                    // Out of a window there may be nothing at all.
                    seen < wall + 0.02 || wall == f32::INFINITY,
                    "from {eye} towards {ray}: wall at {wall} but something to see at {seen}"
                );
            }
        }
    }
}
