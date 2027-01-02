//! Draws stains that could not be found anywhere, and adds transparency to
//! those that could.

use bevy::math::{FloatExt, Vec2, Vec3};
use image::imageops::{FilterType, resize};
use image::{Rgba, RgbaImage};
use scenery::Stain;
use std::fs;
use std::path::Path;

const SIZE: u32 = 512;

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(668_265_263)
        ^ seed.wrapping_mul(2_246_822_519);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
}

/// Smooth noise from 0 to 1.
fn noise(at: Vec2, seed: u32) -> f32 {
    let (cell, f) = (at.floor(), at.fract_gl());
    let f = f * f * (3.0 - 2.0 * f);
    let (x, y) = (cell.x as i32, cell.y as i32);
    let corner = |dx, dy| hash(x + dx, y + dy, seed);
    corner(0, 0).lerp(corner(1, 0), f.x).lerp(corner(0, 1).lerp(corner(1, 1), f.x), f.y)
}

/// Noise with detail at several scales.
fn rough(at: Vec2, seed: u32) -> f32 {
    (0..5).map(|i| noise(at * 2f32.powi(i), seed + i as u32) * 0.5f32.powi(i + 1)).sum()
}

fn step(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Draws with a function from a point, -1 to 1 both ways, to a colour and how
/// opaque it is.
fn draw(path: &Path, paint: impl Fn(Vec2) -> (Vec3, f32)) {
    let picture = RgbaImage::from_fn(SIZE, SIZE, |x, y| {
        let at = (Vec2::new(x as f32, y as f32) + 0.5) / SIZE as f32 * 2.0 - 1.0;
        let (color, alpha) = paint(at);
        // Nothing may touch the border, or the edge of the picture would show.
        let border = step(1.0, 0.9, at.abs().max_element());
        let [r, g, b] = (color.clamp(Vec3::ZERO, Vec3::ONE) * 255.0).to_array().map(|c| c as u8);
        Rgba([r, g, b, (alpha.clamp(0.0, 1.0) * border * 255.0) as u8])
    });
    picture.save(path).unwrap();
}

/// Old blood: dark where it is thick, brown where it is thin.
fn blood(thickness: f32, at: Vec2) -> Vec3 {
    let thin = Vec3::new(0.30, 0.055, 0.03);
    let thick = Vec3::new(0.13, 0.012, 0.01);
    thin.lerp(thick, thickness.clamp(0.0, 1.0)) * (0.75 + 0.5 * rough(at * 6.0, 9))
}

/// How deep inside a set of drops a point is: above 1 is inside.
fn drops(at: Vec2, drops: &[(Vec2, f32)]) -> f32 {
    drops.iter().map(|(middle, radius)| radius * radius / at.distance_squared(*middle).max(1e-6)).sum()
}

pub fn stains(originals: &Path, assets: &Path) {
    let folder = assets.join("stains");
    fs::create_dir_all(&folder).unwrap();
    let random = |i: i32, seed| hash(i, 7, seed);
    for stain in Stain::ALL {
        let path = folder.join(format!("{}.png", stain.file()));
        match stain {
            Stain::BloodPool => draw(&path, |at| {
                let bent = at + (Vec2::new(rough(at * 2.0, 1), rough(at * 2.0, 2)) - 0.5) * 0.7;
                let depth = 0.62 - bent.length();
                let satellites = drops(
                    at,
                    &[
                        (Vec2::new(0.72, 0.3), 0.06),
                        (Vec2::new(-0.6, -0.66), 0.05),
                        (Vec2::new(0.5, -0.74), 0.035),
                    ],
                );
                let alpha = step(0.0, 0.05, depth).max(step(0.9, 1.3, satellites)) * 0.95;
                (blood(depth * 3.0, at), alpha)
            }),
            Stain::BloodSplash => {
                let mut blobs = Vec::new();
                for i in 0..150 {
                    let angle = random(i, 1) * core::f32::consts::TAU;
                    let far = random(i, 2).powf(0.7) * 0.85;
                    let radius = 0.045 * (1.0 - far).powf(1.3) * random(i, 3) + 0.006;
                    blobs.push((Vec2::from_angle(angle) * far, radius));
                    // Drops leave a tail that points outwards.
                    for k in 1..4 {
                        let along = far + k as f32 * radius * 1.2;
                        blobs.push((Vec2::from_angle(angle) * along, radius * (1.0 - k as f32 * 0.25)));
                    }
                }
                draw(&path, |at| {
                    let bent = at + (Vec2::new(rough(at * 9.0, 3), rough(at * 9.0, 4)) - 0.5) * 0.06;
                    let inside = drops(bent, &blobs);
                    (blood(inside * 0.25, at), step(0.95, 1.5, inside) * 0.92)
                });
            }
            Stain::BloodTrail => draw(&path, |at| {
                let wobble = (rough(Vec2::new(at.x * 1.5, 0.3), 5) - 0.5) * 0.7;
                let across = (at.y - wobble).abs();
                let streaks = rough(Vec2::new(at.x * 1.2, at.y * 16.0), 6);
                let fade = step(-1.0, -0.5, at.x) * step(1.0, 0.1, at.x);
                let inside = step(0.55, 0.15, across) * fade;
                let alpha = step(0.42, 0.75, streaks * 0.75 + inside * 0.55) * inside;
                (blood(inside * streaks, at), alpha * 0.9)
            }),
            Stain::Hand => {
                let finger = |from: Vec2, to: Vec2, radius: f32| (from, to, radius);
                let parts = [
                    finger(Vec2::new(-0.16, 0.32), Vec2::new(0.2, 0.3), 0.3),
                    finger(Vec2::new(-0.36, 0.0), Vec2::new(-0.5, -0.5), 0.085),
                    finger(Vec2::new(-0.13, -0.06), Vec2::new(-0.17, -0.72), 0.09),
                    finger(Vec2::new(0.1, -0.05), Vec2::new(0.14, -0.7), 0.088),
                    finger(Vec2::new(0.32, 0.02), Vec2::new(0.44, -0.46), 0.075),
                    finger(Vec2::new(0.35, 0.42), Vec2::new(0.74, 0.1), 0.095),
                ];
                draw(&path, |at| {
                    let distance = parts
                        .iter()
                        .map(|(from, to, radius)| {
                            let (way, to_point) = (*to - *from, at - *from);
                            let along = (to_point.dot(way) / way.length_squared()).clamp(0.0, 1.0);
                            (to_point - way * along).length() - radius
                        })
                        .fold(f32::INFINITY, f32::min);
                    let patchy = step(0.3, 0.55, rough(at * 5.0, 8));
                    // Blood that ran down from the palm.
                    let runs =
                        step(0.05, 0.02, (at.x - 0.02).abs()) * step(0.5, 0.6, at.y) * step(0.95, 0.7, at.y);
                    (blood(0.4, at), (step(0.03, -0.03, distance) * (0.35 + 0.65 * patchy)).max(runs) * 0.85)
                });
            }
            Stain::Damp => draw(&path, |at| {
                let bent = at.length() + (rough(at * 2.5, 11) - 0.5) * 0.9;
                let inside = step(0.75, 0.55, bent);
                // Each time it dried, it left a ring.
                let ring = step(0.06, 0.0, (bent - 0.66).abs()) + 0.6 * step(0.04, 0.0, (bent - 0.42).abs());
                let brown =
                    Vec3::new(0.20, 0.13, 0.06).lerp(Vec3::new(0.05, 0.05, 0.03), step(0.5, 0.1, bent));
                (brown, inside * (0.35 + 0.3 * rough(at * 7.0, 12)) + ring * 0.45)
            }),
            Stain::Puddle => draw(&path, |at| {
                let bent = at.length() + (rough(at * 1.8, 14) - 0.5) * 1.1;
                (Vec3::new(0.05, 0.045, 0.035), step(0.62, 0.5, bent) * 0.72)
            }),
            Stain::Leak(number) => {
                let name = ["Leaking001", "Leaking004", "Leaking008"][number as usize];
                let open = |kind: &str| {
                    let picture = image::open(originals.join(format!("decals/{name}_{kind}.png")));
                    let picture = picture.expect("run tools/fetch_assets.py first").into_rgb8();
                    resize(&picture, SIZE, SIZE, FilterType::Triangle)
                };
                let (color, opacity) = (open("color"), open("opacity"));
                let picture = RgbaImage::from_fn(SIZE, SIZE, |x, y| {
                    // The last one grows out of the ground, which is no use
                    // below a ceiling.
                    let from = if number == 2 { SIZE - 1 - y } else { y };
                    let [r, g, b] = color.get_pixel(x, from).0;
                    let side = (x as f32 / SIZE as f32 * 2.0 - 1.0).abs();
                    let alpha = opacity.get_pixel(x, from).0[0] as f32 * step(1.0, 0.7, side);
                    Rgba([r, g, b, alpha as u8])
                });
                picture.save(&path).unwrap();
            }
        }
    }
}
