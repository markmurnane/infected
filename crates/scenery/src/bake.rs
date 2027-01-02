//! Calculates how light from the lamps and the night sky spreads through the
//! building, by following random rays. The result is a picture that the client
//! lays over all surfaces.

use bevy::math::{Mat3, Vec2, Vec3};
use image::{Rgb, RgbImage};
use scenery::{ATLAS, Face, LAMPS, LIGHTMAP_WHITE, Lamp, LampState, Material, faces, rooms::nearest_room};
use shared::map::{Surface, boxes};
use shared::props::{PROPS, PropKind};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Rays per pixel, normally and for a quick look.
const RAYS: u32 = 320;
const DRAFT_RAYS: u32 = 40;
/// How often light bounces.
const BOUNCES: u32 = 4;
/// Luminance of the sky, in cd/m². Brighter than any real night.
const SKY: Vec3 = Vec3::new(0.55, 0.85, 1.25);

/// Something that light bounces off.
struct Block {
    min: Vec3,
    max: Vec3,
    /// None means to ask the room.
    albedo: Option<Vec3>,
}

/// The part of a piece of furniture that matters for its shadow. Boxes as
/// middle and size, standing on the ground with no rotation.
fn parts(kind: PropKind) -> Vec<(Vec3, Vec3)> {
    let b = |x, y, z, w, h, d| (Vec3::new(x, y, z), Vec3::new(w, h, d));
    let table = |w: f32, top: f32, d: f32| {
        let mut parts = vec![b(0.0, top, 0.0, w, 0.05, d)];
        for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            parts.push(b(x * (w / 2.0 - 0.03), top / 2.0, z * (d / 2.0 - 0.03), 0.04, top, 0.04));
        }
        parts
    };
    let size = kind.size();
    match kind {
        PropKind::Bed => {
            let mut parts = table(0.88, 0.5, 1.95);
            parts.push(b(0.0, 0.58, 0.0, 0.84, 0.14, 1.9));
            parts.push(b(0.0, 0.95, -0.98, 0.5, 0.35, 0.03));
            parts
        }
        PropKind::Desk => vec![
            b(0.0, 0.77, 0.0, 2.0, 0.04, 0.92),
            b(-0.72, 0.45, 0.0, 0.45, 0.55, 0.8),
            b(0.72, 0.45, 0.0, 0.45, 0.55, 0.8),
        ],
        PropKind::Rack => (0..4).map(|i| b(0.0, 0.15 + i as f32 * 0.58, 0.0, 0.9, 0.04, 0.56)).collect(),
        PropKind::Trolley => {
            let mut parts = table(1.1, 0.88, 0.65);
            parts.push(b(0.0, 0.25, 0.0, 1.1, 0.05, 0.65));
            parts
        }
        PropKind::Chairs => (-1..=1).map(|i| b(i as f32 * 0.6, 0.45, 0.0, 0.45, 0.05, 0.45)).collect(),
        PropKind::OperatingTable => {
            vec![b(0.0, 0.84, 0.0, 0.66, 0.14, 1.96), b(0.0, 0.4, 0.0, 0.3, 0.8, 0.5)]
        }
        PropKind::Wheelchair => {
            vec![b(0.0, 0.5, 0.0, 0.45, 0.06, 0.45), b(0.0, 0.75, -0.22, 0.45, 0.5, 0.05)]
        }
        PropKind::StorageCart | PropKind::Cabinet | PropKind::Drawers => {
            vec![(Vec3::Y * size.y / 2.0, size)]
        }
    }
}

fn blocks() -> Vec<Block> {
    let mut blocks: Vec<Block> = boxes()
        .iter()
        .filter(|b| b.surface != Surface::Prop)
        .map(|b| Block {
            min: b.min(),
            max: b.max(),
            albedo: (b.surface == Surface::Ground).then(|| Material::Ground.albedo()),
        })
        .collect();
    for prop in &PROPS {
        let turn = Mat3::from_quat(prop.rotation());
        for (middle, size) in parts(prop.kind) {
            let (middle, half) = (prop.at + turn * middle, (turn * size).abs() / 2.0);
            blocks.push(Block { min: middle - half, max: middle + half, albedo: Some(Vec3::splat(0.25)) });
        }
    }
    blocks
}

/// Blocks sorted into a tree, so that a ray only has to look at a few.
struct Tree {
    nodes: Vec<Node>,
    blocks: Vec<Block>,
}

struct Node {
    min: Vec3,
    max: Vec3,
    /// Blocks `from..to` in a leaf, otherwise the two children.
    from: usize,
    to: usize,
    leaf: bool,
}

fn enters(min: Vec3, max: Vec3, origin: Vec3, inverse: Vec3, limit: f32) -> Option<(f32, f32)> {
    let (a, b) = ((min - origin) * inverse, (max - origin) * inverse);
    let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
    (near <= far && far > 0.0 && near < limit).then_some((near, far))
}

impl Tree {
    fn new(blocks: Vec<Block>) -> Self {
        let mut tree = Self { nodes: Vec::new(), blocks };
        let count = tree.blocks.len();
        tree.split(0, count);
        tree
    }

    fn split(&mut self, from: usize, to: usize) -> usize {
        let blocks = &mut self.blocks[from..to];
        let min = blocks.iter().fold(Vec3::INFINITY, |min, b| min.min(b.min));
        let max = blocks.iter().fold(Vec3::NEG_INFINITY, |max, b| max.max(b.max));
        let node = self.nodes.len();
        let leaf = to - from <= 3;
        if !leaf {
            let axis = (max - min).max_position();
            blocks.sort_by(|a, b| (a.min + a.max)[axis].total_cmp(&(b.min + b.max)[axis]));
        }
        self.nodes.push(Node { min, max, from, to, leaf });
        if !leaf {
            let middle = (from + to) / 2;
            let left = self.split(from, middle);
            let right = self.split(middle, to);
            (self.nodes[node].from, self.nodes[node].to) = (left, right);
        }
        node
    }

    /// The first block a ray hits from outside, and how far away.
    fn hit(&self, origin: Vec3, direction: Vec3, mut limit: f32, any: bool) -> Option<(usize, f32)> {
        let inverse = direction.recip();
        let mut stack = [0; 48];
        let (mut depth, mut found) = (1, None);
        while depth > 0 {
            depth -= 1;
            let node = &self.nodes[stack[depth]];
            if enters(node.min, node.max, origin, inverse, limit).is_none() {
                continue;
            }
            if !node.leaf {
                (stack[depth], stack[depth + 1]) = (node.from, node.to);
                depth += 2;
                continue;
            }
            for (i, block) in self.blocks.iter().enumerate().take(node.to).skip(node.from) {
                if let Some((near, _)) = enters(block.min, block.max, origin, inverse, limit)
                    && near > 0.0
                {
                    (limit, found) = (near, Some((i, near)));
                    if any {
                        return found;
                    }
                }
            }
        }
        found
    }

    fn contains(&self, at: Vec3) -> bool {
        self.blocks.iter().any(|b| at.cmpgt(b.min).all() && at.cmplt(b.max).all())
    }
}

/// A small and fast random number generator.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Around `normal`, more often straight up than sideways.
    fn bounce(&mut self, normal: Vec3) -> Vec3 {
        let (u, angle) = (self.next(), self.next() * core::f32::consts::TAU);
        let (x, y) = normal.any_orthonormal_pair();
        (x * angle.cos() + y * angle.sin()) * u.sqrt() + normal * (1.0 - u).sqrt()
    }
}

struct Scene {
    tree: Tree,
    lamps: Vec<Lamp>,
}

impl Scene {
    /// How bright a white surface at `at` looks in the light that comes
    /// straight from one lamp.
    fn direct(&self, lamp: &Lamp, at: Vec3, normal: Vec3, random: &mut Random) -> Vec3 {
        let (across, along) = if lamp.towards.y.abs() > 0.5 {
            (Vec3::X, Vec3::Z)
        } else {
            (Vec3::Y.cross(lamp.towards), Vec3::Y)
        };
        let target = lamp.at
            + across * (random.next() - 0.5) * lamp.size.x
            + along * (random.next() - 0.5) * lamp.size.y;
        let to = target - at;
        let distance = to.length();
        let direction = to / distance;
        let (receives, gives) = (direction.dot(normal), -direction.dot(lamp.towards));
        if receives <= 0.0 || gives <= 0.0 || self.tree.hit(at, direction, distance, true).is_some() {
            return Vec3::ZERO;
        }
        // Luminous flux / (pi * area) is the luminance of a flat lamp. Its area
        // cancels out.
        let pi = core::f32::consts::PI;
        lamp.color * (lamp.lumens / (pi * pi) * receives * gives / (distance * distance).max(0.05))
    }

    /// Light that arrives at `at` from all directions, as the luminance of a
    /// white surface there.
    fn arriving(&self, mut at: Vec3, mut normal: Vec3, random: &mut Random) -> Vec3 {
        let (mut total, mut weight) = (Vec3::ZERO, Vec3::ONE);
        for bounce in 0..=BOUNCES {
            if bounce == 0 {
                for lamp in &self.lamps {
                    total += self.direct(lamp, at, normal, random);
                }
            } else {
                // One lamp stands for all of them.
                let pick = (random.next() * self.lamps.len() as f32) as usize % self.lamps.len();
                let light = self.direct(&self.lamps[pick], at, normal, random) * self.lamps.len() as f32;
                // Rare but very bright paths would show up as dots.
                total += (weight * light).min(Vec3::splat(40.0));
            }
            let direction = random.bounce(normal);
            let Some((block, distance)) = self.tree.hit(at, direction, 200.0, false) else {
                if direction.y > 0.0 {
                    total += weight * SKY;
                }
                break;
            };
            let point = at + direction * distance;
            let block = &self.tree.blocks[block];
            // The side that was hit is the one the point is closest to.
            let (middle, half) = ((block.min + block.max) / 2.0, (block.max - block.min) / 2.0);
            let depth = (point - middle).abs() - half;
            let axis = depth.max_position();
            normal = Vec3::ZERO;
            normal[axis] = -direction[axis].signum();
            weight *= block.albedo.unwrap_or_else(|| {
                let room = nearest_room(Vec2::new(point.x + normal.x * 0.1, point.z + normal.z * 0.1));
                match (normal.y > 0.5, normal.y < -0.5, point.y < room.split) {
                    (true, ..) => room.floor,
                    (_, true, _) => Material::CeilingPlaster,
                    (.., true) => room.low,
                    _ => room.high,
                }
                .albedo()
            });
            at = point + normal * 1e-3;
        }
        total
    }
}

/// Calculates one face. Pixels inside furniture are None.
fn light(scene: &Scene, face: &Face, rays: u32, seed: u64) -> Vec<Option<Vec3>> {
    let [_, _, w, h] = face.pixels;
    let normal = face.normal();
    let margin = Vec2::new(0.02 / face.right.length(), 0.02 / face.up.length());
    let rays = if matches!(face.material, Material::Ground | Material::Outside) { rays / 4 } else { rays };
    let mut random = Random(seed.wrapping_mul(0x1234_5678_9ABC_DEF1));
    let mut pixels = Vec::with_capacity((w * h) as usize);
    for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
        let at = Vec2::new(x as f32 / (w - 1) as f32, 1.0 - y as f32 / (h - 1) as f32);
        let middle = face.point(at.clamp(margin, 1.0 - margin)) + normal * 2e-3;
        if scene.tree.contains(middle) {
            pixels.push(None);
            continue;
        }
        let mut sum = Vec3::ZERO;
        for _ in 0..rays {
            let shift = (Vec2::new(random.next(), random.next()) - 0.5) / Vec2::new(w as f32, h as f32);
            let at = face.point((at + shift).clamp(margin, 1.0 - margin)) + normal * 2e-3;
            sum += scene.arriving(at, normal, &mut random);
        }
        pixels.push(Some(sum / rays as f32));
    }
    let blurred = smooth(&pixels, w as i32, h as i32);
    fill(blurred, w as i32, h as i32)
}

/// Evens out noise, but not where there is a real edge.
fn smooth(pixels: &[Option<Vec3>], w: i32, h: i32) -> Vec<Option<Vec3>> {
    let get = |x: i32, y: i32| {
        ((0..w).contains(&x) && (0..h).contains(&y)).then(|| pixels[(y * w + x) as usize]).flatten()
    };
    let at = |x: i32, y: i32| {
        let middle = get(x, y)?;
        let (mut sum, mut weights) = (Vec3::ZERO, 0.0);
        for (dx, dy) in (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (dx, dy))) {
            if let Some(other) = get(x + dx, y + dy) {
                let change = (other - middle).length() / (middle.length() + 0.05);
                let weight = (-(dx * dx + dy * dy) as f32 / 4.0 - (change * change) * 30.0).exp();
                sum += other * weight;
                weights += weight;
            }
        }
        Some(sum / weights)
    };
    (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect()
}

/// Gives pixels inside furniture the light of their neighbours, because they
/// shine through at its edges.
fn fill(mut pixels: Vec<Option<Vec3>>, w: i32, h: i32) -> Vec<Option<Vec3>> {
    for _ in 0..3 {
        let before = pixels.clone();
        for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
            if before[(y * w + x) as usize].is_some() {
                continue;
            }
            let near = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (x + dx, y + dy)));
            let near: Vec<Vec3> = near
                .filter(|(x, y)| (0..w).contains(x) && (0..h).contains(y))
                .filter_map(|(x, y)| before[(y * w + x) as usize])
                .collect();
            if !near.is_empty() {
                pixels[(y * w + x) as usize] = Some(near.iter().sum::<Vec3>() / near.len() as f32);
            }
        }
    }
    pixels
}

fn encode(light: Vec3) -> Rgb<u8> {
    let srgb = |c: f32| {
        let c = (c / LIGHTMAP_WHITE).clamp(0.0, 1.0);
        let c = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (c * 255.0).round() as u8
    };
    Rgb(light.to_array().map(srgb))
}

pub fn bake(assets: &Path, draft: bool) {
    let rays = if draft { DRAFT_RAYS } else { RAYS };
    let lamps = LAMPS.into_iter().filter(|lamp| lamp.state == LampState::On).collect();
    let scene = Scene { tree: Tree::new(blocks()), lamps };
    let faces = faces();
    let next = AtomicUsize::new(0);
    // Leaves some of the machine for everything else.
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2).max(1));
    let results: Vec<(usize, Vec<Option<Vec3>>)> = std::thread::scope(|scope| {
        let work = || {
            let mut done = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(face) = faces.get(i) else { return done };
                done.push((i, light(&scene, face, rays, i as u64 + 1)));
            }
        };
        let workers: Vec<_> = (0..workers).map(|_| scope.spawn(work)).collect();
        workers.into_iter().flat_map(|worker| worker.join().unwrap()).collect()
    });
    let mut picture = RgbImage::new(ATLAS, ATLAS);
    for (i, pixels) in results {
        let [left, top, w, _] = faces[i].pixels;
        for (n, light) in pixels.into_iter().enumerate() {
            let n = n as u32;
            picture.put_pixel(left + n % w, top + n / w, encode(light.unwrap_or(Vec3::ZERO)));
        }
    }
    picture.save(assets.join("lightmap.png")).unwrap();
}
