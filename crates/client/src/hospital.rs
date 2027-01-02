//! Floors, walls and ceilings with their baked light, and what lies on them.

use crate::textures::{Wanted, picture, textured};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageLoaderSettings, ImageSampler};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::Lightmap;
use bevy::prelude::*;
use core::f32::consts::TAU;
use rand::rngs::SmallRng;
use rand::{RngExt, SeedableRng};
use scenery::{DECALS, Face, LIGHTMAP_WHITE, Material, ROOMS, Stain, faces};
use shared::map::{Surface, boxes};

/// A mesh in the making. Everything in it can have baked light.
#[derive(Default)]
struct Shape {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    tangents: Vec<[f32; 4]>,
    uvs: Vec<Vec2>,
    lights: Vec<Vec2>,
    indices: Vec<u32>,
}

impl Shape {
    /// Four corners, starting at the bottom left and going round to the right.
    fn quad(&mut self, corners: [Vec3; 4], uvs: [Vec2; 4], lights: [Vec2; 4]) {
        let first = self.positions.len() as u32;
        let right = (corners[1] - corners[0]).normalize_or_zero();
        let normal = right.cross(corners[3] - corners[0]).normalize_or_zero();
        self.positions.extend(corners);
        self.normals.extend([normal; 4]);
        self.tangents.extend([right.extend(1.0).to_array(); 4]);
        self.uvs.extend(uvs);
        self.lights.extend(lights);
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }

    fn mesh(self) -> Mesh {
        let list = |vectors: Vec<Vec3>| vectors.iter().map(|v| v.to_array()).collect::<Vec<_>>();
        let pairs = |vectors: Vec<Vec2>| vectors.iter().map(|v| v.to_array()).collect::<Vec<_>>();
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, list(self.positions))
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, list(self.normals))
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, self.tangents)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, pairs(self.uvs))
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, pairs(self.lights))
            .with_inserted_indices(Indices::U32(self.indices))
    }
}

const CORNERS: [Vec2; 4] = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];

pub fn build(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut wanted: ResMut<Wanted>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let light: Handle<Image> = assets
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| settings.sampler = ImageSampler::linear())
        .load("lightmap.png");
    wanted.0.push(light.id().untyped());
    let lightmap = Lightmap { image: light, ..default() };
    let faces = faces();

    for kind in Material::ALL {
        let (texture, metres) = kind.texture();
        let mut shape = Shape::default();
        for face in faces.iter().filter(|face| face.material == kind) {
            let corners = CORNERS.map(|at| face.point(at));
            shape.quad(corners, CORNERS.map(|at| face.metres(at) / metres), CORNERS.map(|at| face.light(at)));
        }
        let mut material = textured(&assets, texture);
        material.lightmap_exposure = LIGHTMAP_WHITE;
        material.base_color = tint(kind);
        wanted.0.extend(material.base_color_texture.iter().map(|image| image.id().untyped()));
        commands.spawn((
            Mesh3d(meshes.add(shape.mesh())),
            MeshMaterial3d(materials.add(material)),
            lightmap.clone(),
            Transform::default(),
        ));
    }

    for stain in Stain::ALL {
        let mut shape = Shape::default();
        for (i, decal) in DECALS.iter().enumerate().filter(|(_, decal)| decal.stain == stain) {
            let on = |face: &&Face| {
                let at = face.locate(decal.at);
                face.normal().dot(decal.normal) > 0.99
                    && (decal.at - face.corner).dot(decal.normal).abs() < 1e-3
                    && at.cmpge(Vec2::ZERO).all()
                    && at.cmple(Vec2::ONE).all()
            };
            let Some(face) = faces.iter().find(on) else { continue };
            let (right, up) = (face.right.normalize(), face.up.normalize());
            // Each one a little further out, so that they do not flicker where
            // they overlap.
            let middle = decal.at + decal.normal * (0.004 + 0.0004 * i as f32);
            let corners = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y].map(|corner| {
                let at = Vec2::from_angle(decal.turn).rotate((corner - 0.5) * decal.size);
                middle + right * at.x + up * at.y
            });
            let lit = corners.map(|corner| face.light(face.locate(corner)));
            shape.quad(corners, [Vec2::Y, Vec2::ONE, Vec2::X, Vec2::ZERO], lit);
        }
        let image = picture(&assets, format!("stains/{}.png", stain.file()), true, false);
        let roughness = match stain {
            Stain::Puddle => 0.06,
            Stain::BloodPool => 0.18,
            Stain::BloodTrail | Stain::BloodSplash | Stain::Hand => 0.4,
            Stain::Leak(_) | Stain::Damp => 0.9,
        };
        commands.spawn((
            Mesh3d(meshes.add(shape.mesh())),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color_texture: Some(image),
                perceptual_roughness: roughness,
                alpha_mode: AlphaMode::Blend,
                lightmap_exposure: LIGHTMAP_WHITE,
                depth_bias: 10.0,
                ..default()
            })),
            lightmap.clone(),
            NotShadowCaster,
            Transform::default(),
        ));
    }

    litter(&mut commands, &assets, &mut meshes, &mut materials, &lightmap, &faces);
}

/// Most textures come from clean and bright places.
fn tint(material: Material) -> Color {
    let [r, g, b] = match material {
        Material::CheckeredTiles => [0.72, 0.74, 0.70],
        Material::WornTiles => [0.95, 0.95, 0.9],
        Material::Paint => [0.78, 0.72, 0.70],
        Material::Plaster => [0.72, 0.70, 0.62],
        Material::BrokenPlaster => [0.70, 0.66, 0.60],
        Material::WhiteTiles => [0.74, 0.76, 0.70],
        Material::CeilingPlaster => [0.80, 0.78, 0.72],
        Material::Concrete | Material::Ground | Material::Outside => [0.85, 0.85, 0.85],
    };
    Color::srgb(r, g, b)
}

/// Fallen plaster and papers, all over the floors.
fn litter(
    commands: &mut Commands,
    assets: &AssetServer,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    lightmap: &Lightmap,
    faces: &[Face],
) {
    // Always the same, for everyone.
    let mut random = SmallRng::seed_from_u64(13);
    let furniture: Vec<Rect> = boxes()
        .iter()
        .filter(|b| matches!(b.surface, Surface::Prop | Surface::Wall) && b.min().y < 0.1)
        .map(|b| Rect { min: b.min().xz() - 0.05, max: b.max().xz() + 0.05 })
        .collect();
    let (mut rubble, mut papers) = (Shape::default(), Shape::default());
    for room in &ROOMS {
        let Some(floor) = faces.iter().find(|face| {
            let at = face.locate(room.area.center().extend(0.0).xzy());
            face.normal().y > 0.9
                && face.corner.y == 0.0
                && at.cmpge(Vec2::ZERO).all()
                && at.cmple(Vec2::ONE).all()
        }) else {
            continue;
        };
        let size = room.area.size();
        // Plaster falls in heaps.
        let heaps = (size.x * size.y / 9.0) as usize;
        for _ in 0..heaps {
            let mut spot = || room.area.min + size * Vec2::new(random.random(), random.random());
            let (mut heap, paper) = (spot(), spot());
            // More often along the walls, where nobody walks.
            if random.random_bool(0.6) {
                let wall = (heap - room.area.min).min_element() < (room.area.max - heap).min_element();
                let axis = if random.random_bool(0.5) { Vec2::X } else { Vec2::Y };
                let edge = if wall { room.area.min + 0.25 } else { room.area.max - 0.25 };
                heap = heap * (Vec2::ONE - axis) + edge * axis;
            }
            for _ in 0..random.random_range(8..34) {
                let far: f32 = random.random::<f32>().powi(2) * 0.9;
                let at = heap + Vec2::from_angle(random.random_range(0.0..TAU)) * far;
                let size = random.random_range(0.008..0.05) * (1.2 - far);
                if room.area.contains(at) && !furniture.iter().any(|b| b.contains(at)) {
                    chip(&mut rubble, &mut random, at, size, floor.light(floor.locate(at.extend(0.0).xzy())));
                }
            }
            if random.random_bool(0.55) && !furniture.iter().any(|b| b.contains(paper)) {
                let turn = Quat::from_rotation_y(random.random_range(0.0..TAU));
                let lift = random.random_range(0.006..0.02);
                let light = floor.light(floor.locate(paper.extend(0.0).xzy()));
                let corner = |x: f32, z: f32, y: f32| {
                    Vec3::new(paper.x, 0.006 + y, paper.y) + turn * Vec3::new(x * 0.105, 0.0, z * 0.148)
                };
                let corners = [
                    corner(-1.0, 1.0, 0.0),
                    corner(1.0, 1.0, lift),
                    corner(1.0, -1.0, 0.0),
                    corner(-1.0, -1.0, lift / 2.0),
                ];
                papers.quad(corners, [Vec2::Y, Vec2::ONE, Vec2::X, Vec2::ZERO], [light; 4]);
            }
        }
    }
    let mut plaster = textured(assets, "worn_plaster_wall");
    plaster.base_color = Color::srgb(0.75, 0.72, 0.66);
    let paper = StandardMaterial {
        base_color: Color::srgb(0.52, 0.49, 0.40),
        perceptual_roughness: 0.9,
        ..default()
    };
    for (shape, mut material) in [(rubble, plaster), (papers, paper)] {
        material.lightmap_exposure = LIGHTMAP_WHITE;
        commands.spawn((
            Mesh3d(meshes.add(shape.mesh())),
            MeshMaterial3d(materials.add(material)),
            lightmap.clone(),
            NotShadowCaster,
            Transform::default(),
        ));
    }
}

/// A crooked little box.
fn chip(shape: &mut Shape, random: &mut SmallRng, at: Vec2, size: f32, light: Vec2) {
    let turn = Quat::from_euler(
        EulerRot::YXZ,
        random.random_range(0.0..TAU),
        random.random_range(-0.3..0.3),
        random.random_range(-0.3..0.3),
    );
    let half = Vec3::new(1.0, random.random_range(0.25..0.7), random.random_range(0.5..1.0)) * size;
    let corner = |x: f32, y: f32, z: f32| {
        // Narrower at the top.
        let narrow = if y > 0.0 { 0.72 } else { 1.0 };
        Vec3::new(at.x, half.y * 0.8, at.y) + turn * (half * Vec3::new(x * narrow, y, z * narrow))
    };
    let (l, r, b, t, n, f) = (-1.0, 1.0, -1.0, 1.0, 1.0, -1.0);
    for quad in [
        [(l, t, n), (r, t, n), (r, t, f), (l, t, f)],
        [(l, b, n), (r, b, n), (r, t, n), (l, t, n)],
        [(r, b, f), (l, b, f), (l, t, f), (r, t, f)],
        [(r, b, n), (r, b, f), (r, t, f), (r, t, n)],
        [(l, b, f), (l, b, n), (l, t, n), (l, t, f)],
    ] {
        let corners = quad.map(|(x, y, z)| corner(x, y, z));
        shape.quad(corners, CORNERS.map(|uv| uv * 0.05 + at), [light; 4]);
    }
}
