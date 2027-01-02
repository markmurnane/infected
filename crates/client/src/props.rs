//! Furniture, and things that are only there to look at.

use crate::effects::EffectArt;
use crate::textures::{Wanted, textured};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use core::f32::consts::{FRAC_PI_2, PI};
use shared::props::{PROPS, PropKind};
use std::collections::HashMap;

/// Models without a place in the simulation: position and turn to the left.
/// Nobody can bump into them, so they are small, high up, or behind something.
const DECORATION: &[(&str, [f32; 3], f32)] = &[
    // Ward.
    ("metal_stool_02", [-7.0, 0.0, 0.05], 0.4),
    ("medical_box", [-8.1, 0.79, -1.0], 0.5),
    ("wall_clock", [-0.28, 2.4, 2.6], -FRAC_PI_2),
    ("fire_alarm", [-0.26, 1.5, -2.2], -FRAC_PI_2),
    ("vintage_crutches_01", [-15.75, 0.0, -2.75], FRAC_PI_2),
    ("trashbag", [-15.5, 0.0, 7.5], 0.7),
    ("trashbag", [-0.75, 0.0, 7.5], 2.1),
    ("cardboard_box_01", [-15.66, 1.3, -3.6], 1.4),
    // Corridor and waiting area.
    ("WetFloorSign_01", [16.9, 0.0, 1.2], 0.5),
    ("power_box_01", [8.5, 1.6, 1.54], PI),
    ("fire_alarm", [12.3, 1.5, 1.59], PI),
    ("trashbag", [8.7, 0.0, -1.3], 0.2),
    ("trashbag", [8.35, 0.0, -1.35], 1.9),
    ("trashbag", [18.85, 0.0, -7.6], 1.2),
    ("wall_clock", [18.53, 2.4, -3.2], FRAC_PI_2),
    ("vintage_crutches_01", [23.75, 0.0, -6.0], -FRAC_PI_2),
    // Pharmacy.
    ("cardboard_box_01", [1.25, 1.32, -7.7], 0.3),
    ("cardboard_box_01", [0.6, 0.0, -6.6], 1.1),
    ("cardboard_box_01", [0.55, 0.34, -6.55], 0.7),
    ("cardboard_box_01", [0.62, 0.0, -5.9], 2.0),
    ("medical_box", [2.6, 0.75, -4.8], 1.7),
    ("medical_box", [6.6, 0.75, -7.65], 0.1),
    ("medical_box", [0.9, 0.79, -2.4], 2.8),
    ("medical_box", [6.5, 1.39, -2.5], 0.4),
    // Operating theatre.
    ("metal_stool_02", [13.9, 0.0, -6.1], 1.0),
    ("medical_box", [10.7, 0.96, -5.9], 0.2),
    ("trashbag", [8.3, 0.0, -2.3], 0.9),
    ("cardboard_box_01", [17.1, 1.32, -7.7], 0.2),
    // Reception.
    ("SchoolChair_01", [8.3, 0.0, 5.55], 2.7),
    ("medical_box", [8.5, 0.79, 4.6], 0.3),
    ("power_box_01", [13.84, 1.6, 4.4], -FRAC_PI_2),
    ("trashbag", [0.7, 0.0, 7.5], 0.0),
    ("cardboard_box_01", [13.5, 0.0, 7.6], 0.4),
    // Morgue.
    ("metal_stool_02", [19.9, 0.0, 6.9], 0.0),
    ("trashbag", [14.7, 0.0, 4.4], 0.5),
    ("medical_box", [14.65, 0.96, 3.1], 1.4),
    // Outside.
    ("covered_car", [-23.0, -0.02, 4.5], 0.5),
    ("covered_car", [33.0, -0.02, -2.6], 1.9),
    ("dry_branches_medium_01", [-19.0, 0.0, -1.5], 0.3),
    ("dry_branches_medium_01", [-7.5, 0.0, 11.5], 1.3),
    ("dry_branches_medium_01", [14.9, 0.0, -11.0], 2.3),
    ("dry_branches_medium_01", [27.0, 0.0, 1.3], 0.9),
];

/// Curtains hang along z here, from this point on.
const CURTAINS: [[f32; 2]; 5] = [[-3.3, -7.9], [-10.75, -7.9], [-11.0, 6.0], [-8.65, 6.0], [-13.6, 6.0]];
/// Stands for drips.
const DRIPS: [[f32; 2]; 5] = [[-14.15, -7.6], [-8.8, -7.5], [-8.9, 7.6], [14.25, -4.4], [12.2, -1.38]];

pub fn furnish(
    mut commands: Commands,
    assets: Res<AssetServer>,
    art: Res<EffectArt>,
    mut wanted: ResMut<Wanted>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut models: HashMap<&str, Handle<WorldAsset>> = HashMap::new();
    let mut model = |name: &'static str| {
        let load = || assets.load(GltfAssetLabel::Scene(0).from_asset(format!("models/{name}/{name}.gltf")));
        WorldAssetRoot(models.entry(name).or_insert_with(load).clone())
    };
    let linen = materials.add(StandardMaterial {
        base_color: Color::srgb(0.50, 0.47, 0.38),
        double_sided: true,
        cull_mode: None,
        ..textured(&assets, "rough_linen")
    });
    let steel = materials.add(StandardMaterial {
        base_color: Color::srgb(0.42, 0.44, 0.44),
        metallic: 0.7,
        perceptual_roughness: 0.42,
        ..default()
    });
    let dark = materials.add(StandardMaterial {
        base_color: Color::srgb(0.07, 0.085, 0.075),
        perceptual_roughness: 0.55,
        ..default()
    });
    let plastic = materials.add(StandardMaterial {
        base_color: Color::srgba(0.55, 0.50, 0.42, 0.75),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.3,
        ..default()
    });
    let mattress = meshes.add(soft_box(Vec3::new(0.84, 0.16, 1.88)));
    let pillow = meshes.add(soft_box(Vec3::new(0.52, 0.11, 0.34)));
    let pad = meshes.add(soft_box(Vec3::new(0.64, 0.1, 1.94)));
    let cube = |material: &Handle<StandardMaterial>, size: [f32; 3], at: [f32; 3]| {
        (
            Mesh3d(art.cube.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at.into()).with_scale(size.into()),
        )
    };

    for (i, prop) in PROPS.iter().enumerate() {
        // No two beds are left the same way.
        let untidy = ((i * 37 % 11) as f32 - 5.0) * 0.008;
        let at = Transform::from_translation(prop.at)
            .with_rotation(prop.rotation() * Quat::from_rotation_y(untidy));
        let mut root = commands.spawn((at, Visibility::default()));
        root.with_children(|root| match prop.kind {
            PropKind::Bed => {
                root.spawn(model("old_bed_frame"));
                // Some have lost their mattress.
                if i % 5 != 3 {
                    let slip = Transform::from_xyz(untidy, 0.56, 0.0)
                        .with_rotation(Quat::from_rotation_y(untidy * 1.5));
                    root.spawn((Mesh3d(mattress.clone()), MeshMaterial3d(linen.clone()), slip));
                }
                if i % 3 != 1 && i % 5 != 3 {
                    let lies = Transform::from_xyz(untidy * 2.0, 0.69, -0.7)
                        .with_rotation(Quat::from_rotation_y(untidy * 9.0));
                    root.spawn((Mesh3d(pillow.clone()), MeshMaterial3d(linen.clone()), lies));
                }
            }
            PropKind::Desk => drop(root.spawn(model("metal_office_desk"))),
            PropKind::Rack => drop(root.spawn(model("worn_metal_rack"))),
            PropKind::Trolley => drop(root.spawn(model("tool_cart"))),
            PropKind::StorageCart => drop(root.spawn(model("industrial_storage_cart"))),
            PropKind::Cabinet => drop(root.spawn(model("painted_wooden_cabinet"))),
            PropKind::Wheelchair => drop(root.spawn(model("wheelchair_01"))),
            PropKind::Chairs => {
                for seat in -1..=1 {
                    // One has been knocked about.
                    let turn = if (i as i32 + seat) % 4 == 0 { 0.35 } else { 0.0 };
                    let place = Transform::from_xyz(seat as f32 * 0.6, 0.0, 0.0);
                    root.spawn((model("SchoolChair_01"), place.with_rotation(Quat::from_rotation_y(turn))));
                }
            }
            PropKind::OperatingTable => {
                root.spawn(cube(&steel, [0.66, 0.05, 1.96], [0.0, 0.80, 0.0]));
                root.spawn(cube(&steel, [0.24, 0.7, 0.34], [0.0, 0.43, 0.0]));
                root.spawn(cube(&steel, [0.56, 0.08, 1.1], [0.0, 0.05, 0.0]));
                root.spawn((
                    Mesh3d(pad.clone()),
                    MeshMaterial3d(dark.clone()),
                    Transform::from_xyz(0.0, 0.87, 0.0),
                ));
            }
            PropKind::Drawers => {
                root.spawn(cube(&dark, [3.4, 2.2, 0.84], [0.0, 1.1, -0.02]));
                for (column, row) in (0..4).flat_map(|column| (0..3).map(move |row| (column, row))) {
                    let (x, y) = (-1.26 + column as f32 * 0.84, 0.42 + row as f32 * 0.69);
                    // One was left open.
                    let out = if (column, row) == (1, 1) { 0.14 } else { 0.0 };
                    root.spawn(cube(&steel, [0.78, 0.62, 0.05], [x, y, 0.41 + out]));
                    root.spawn(cube(&dark, [0.24, 0.03, 0.04], [x, y + 0.1, 0.455 + out]));
                }
            }
        });
    }

    for &(name, at, turn) in DECORATION {
        let place = Transform::from_translation(at.into()).with_rotation(Quat::from_rotation_y(turn));
        commands.spawn((model(name), place));
    }
    let cloth = meshes.add(curtain());
    for [x, z] in CURTAINS {
        let at = Transform::from_xyz(x, 2.1, z);
        commands.spawn((at, Visibility::default())).with_children(|rail| {
            rail.spawn(cube(&steel, [0.025, 0.025, 1.9], [0.0, 0.0, 0.95]));
            rail.spawn(cube(&steel, [0.02, 1.3, 0.02], [0.0, 0.65, 0.05]));
            rail.spawn(cube(&steel, [0.02, 1.3, 0.02], [0.0, 0.65, 1.85]));
            rail.spawn((Mesh3d(cloth.clone()), MeshMaterial3d(linen.clone()), Transform::default()));
        });
    }
    for [x, z] in DRIPS {
        commands.spawn((Transform::from_xyz(x, 0.0, z), Visibility::default())).with_children(|stand| {
            stand.spawn(cube(&steel, [0.022, 1.85, 0.022], [0.0, 0.93, 0.0]));
            stand.spawn(cube(&steel, [0.42, 0.025, 0.03], [0.0, 0.03, 0.0]));
            stand.spawn(cube(&steel, [0.03, 0.025, 0.42], [0.0, 0.03, 0.0]));
            stand.spawn(cube(&steel, [0.24, 0.015, 0.015], [0.0, 1.85, 0.0]));
            stand.spawn(cube(&plastic, [0.11, 0.2, 0.03], [0.1, 1.72, 0.0]));
        });
    }
    wanted.0.extend(models.values().map(|model| model.id().untyped()));
}

fn grid_mesh(columns: usize, rows: usize, point: impl Fn(f32, f32) -> (Vec3, Vec2)) -> Mesh {
    let (mut positions, mut uvs, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for (row, column) in (0..=rows).flat_map(|row| (0..=columns).map(move |column| (row, column))) {
        let (position, uv) = point(column as f32 / columns as f32, row as f32 / rows as f32);
        positions.push(position.to_array());
        uvs.push(uv.to_array());
        if row < rows && column < columns {
            let (a, b) = ((row * (columns + 1) + column) as u32, columns as u32 + 1);
            indices.extend([a, a + b, a + 1, a + 1, a + b, a + b + 1]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices))
        .with_computed_normals()
        .with_generated_tangents()
        .expect("it has everything that is needed")
}

/// A cushion: a box with round edges and a few dents.
fn soft_box(size: Vec3) -> Mesh {
    // Around the middle from pole to pole, like a globe, but squarer.
    grid_mesh(40, 20, |u, v| {
        let (across, down) = (u * 2.0 * PI, v * PI);
        let round = |value: f32, power: f32| value.signum() * value.abs().powf(power);
        let ring = round(down.sin(), 0.25);
        let at = Vec3::new(
            round(across.cos(), 0.22) * ring,
            round(down.cos(), 0.55),
            -round(across.sin(), 0.22) * ring,
        );
        let point = at * size / 2.0;
        let dent = (point.x * 9.0).sin() * (point.z * 6.0 + 1.0).sin() * 0.012;
        (point + Vec3::Y * dent * (at.y > 0.3) as u8 as f32, Vec2::new(point.x, point.z + point.y) / 0.5)
    })
}

/// Hangs down from the origin and along z, in folds.
fn curtain() -> Mesh {
    const LENGTH: f32 = 1.75;
    const HEIGHT: f32 = 1.6;
    grid_mesh(72, 6, |u, v| {
        // Wider folds further down, and the end is pulled together.
        let along = 0.07 + LENGTH * u.powf(1.25);
        let fold = (u * 62.0).sin() * 0.035 * (0.5 + 0.7 * v) + (u * 23.0).sin() * 0.02 * v;
        let ragged = ((u * 31.0).sin() * 0.03 + (u * 7.0).sin() * 0.05) * v;
        (Vec3::new(fold, -v * HEIGHT + ragged, along), Vec2::new(u * LENGTH * 1.3, v * HEIGHT) / 0.6)
    })
}
