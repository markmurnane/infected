//! Lamps, moonlight, fog, and how the camera sees it all. The light that lamps
//! throw on walls and floors is baked (see `crates/scenery`). The ones here
//! light everything that moves, and make surfaces shine.

use crate::effects::EffectArt;
use crate::textures::Wanted;
use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{CascadeShadowConfigBuilder, DirectionalLightShadowMap, NotShadowCaster};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::post_process::bloom::Bloom;
use bevy::post_process::effect_stack::Vignette;
use bevy::prelude::*;
use bevy::render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection};
use scenery::lamps::LampKind;
use scenery::{LAMPS, LampState};
use shared::map::WALL_HEIGHT;

/// The night outside, which the fog fades into.
const NIGHT: Color = Color::srgb(0.030, 0.040, 0.050);

pub struct LightingPlugin;

impl Plugin for LightingPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(NIGHT));
        // Dim light from everywhere, for what the lamps do not reach. An
        // environment map would be better, but Bevy 0.20.1 cannot combine them
        // with lightmaps on WebGL.
        app.insert_resource(GlobalAmbientLight {
            color: Color::srgb(0.90, 0.95, 1.0),
            brightness: 3.0,
            affects_lightmapped_meshes: true,
        });
        app.insert_resource(DirectionalLightShadowMap { size: 2048 });
        app.add_systems(Startup, (hang_lamps, moonlight));
        app.add_systems(Update, flicker);
    }
}

/// What the camera needs besides being one.
pub fn film() -> impl Bundle {
    (
        Hdr,
        // Shows more contrast than the default, and needs no lookup table.
        Tonemapping::AcesFitted,
        Exposure { ev100: 1.3 },
        Bloom { intensity: 0.15, ..Bloom::NATURAL },
        Vignette { intensity: 0.55, ..default() },
        DistanceFog { color: NIGHT, falloff: FogFalloff::Exponential { density: 0.015 }, ..default() },
        ColorGrading {
            global: ColorGradingGlobal { post_saturation: 0.85, ..default() },
            shadows: ColorGradingSection { lift: 0.0, ..default() },
            ..default()
        },
    )
}

/// A lamp with a loose contact.
#[derive(Component)]
struct Flicker {
    lumens: f32,
    glow: Handle<StandardMaterial>,
    color: LinearRgba,
    /// Differs from lamp to lamp.
    phase: f32,
}

fn hang_lamps(
    mut commands: Commands,
    assets: Res<AssetServer>,
    art: Res<EffectArt>,
    mut wanted: ResMut<Wanted>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let model = |name: &str| -> Handle<WorldAsset> {
        assets.load(GltfAssetLabel::Scene(0).from_asset(format!("models/{name}/{name}.gltf")))
    };
    let (caged, surgical) = (model("caged_hanging_light"), model("hanging_industrial_lamp"));
    wanted.0.extend([caged.id().untyped(), surgical.id().untyped()]);
    for (i, lamp) in LAMPS.iter().enumerate() {
        let color = LinearRgba::rgb(lamp.color.x, lamp.color.y, lamp.color.z);
        let strength = match (lamp.state, lamp.kind) {
            (LampState::Broken, _) => 0.0,
            (_, LampKind::Emergency) => 3.0,
            _ => 9.0,
        };
        let glow = materials.add(StandardMaterial {
            base_color: Color::srgb(0.25, 0.26, 0.24),
            emissive: color * strength,
            ..default()
        });
        let glass = match lamp.kind {
            LampKind::Tube => Vec3::new(lamp.size.x, 0.09, 0.2),
            LampKind::Surgical => Vec3::new(lamp.size.x, 0.02, lamp.size.y),
            LampKind::Emergency => Vec3::new(0.04, lamp.size.y, lamp.size.x),
        };
        // Just behind the bars of its cage.
        let inset = if lamp.kind == LampKind::Tube { 0.03 } else { 0.0 };
        commands.spawn((
            Mesh3d(art.cube.clone()),
            MeshMaterial3d(glow.clone()),
            NotShadowCaster,
            Transform::from_translation(lamp.at - lamp.towards * inset).with_scale(glass),
        ));
        let hook = Transform::from_translation(lamp.at.with_y(WALL_HEIGHT));
        match lamp.kind {
            LampKind::Tube => drop(commands.spawn((WorldAssetRoot(caged.clone()), hook))),
            LampKind::Surgical => drop(commands.spawn((WorldAssetRoot(surgical.clone()), hook))),
            LampKind::Emergency => {}
        }
        if lamp.state == LampState::Broken {
            continue;
        }
        let steady = lamp.state == LampState::On;
        let up = if lamp.towards.y == 0.0 { Vec3::Y } else { Vec3::X };
        let mut light = commands.spawn((
            SpotLight {
                color: color.into(),
                // A bulb shines all around, but this only to one side, and
                // mostly straight ahead.
                intensity: lamp.lumens * 4.0,
                range: 9.0,
                radius: 0.1,
                inner_angle: 0.2,
                outer_angle: 1.45,
                affects_lightmapped_mesh_diffuse: !steady,
                ..default()
            },
            Transform::from_translation(lamp.at).looking_to(lamp.towards, up),
        ));
        if !steady {
            let phase = i as f32 * 7.3;
            light.insert(Flicker { lumens: lamp.lumens * 4.0, glow, color: color * strength, phase });
        }
    }
}

/// On for a while, then stuttering, then off for a moment.
fn brightness(time: f32) -> f32 {
    let noise = |speed: f32| ((time * speed).sin() * 43_758.547).fract().abs();
    let mood = (time * 0.7).sin() + (time * 1.9).sin() * 0.6 + (time * 0.23).sin() * 0.5;
    // Changes a few times a second instead of every frame.
    let step = ((time * 18.0).floor() * 12.9898).sin() * 43_758.547;
    let stutter = (step - step.floor()).powi(2);
    match mood {
        m if m > 0.1 => 0.93 + 0.07 * noise(1.0),
        m if m > -0.7 => stutter,
        _ => 0.03 * stutter,
    }
}

fn flicker(
    time: Res<Time>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut lights: Query<(&Flicker, &mut SpotLight)>,
) {
    for (flicker, mut light) in &mut lights {
        let bright = brightness(time.elapsed_secs() + flicker.phase);
        light.intensity = flicker.lumens * bright;
        if let Some(mut glow) = materials.get_mut(&flicker.glow) {
            glow.emissive = flicker.color * bright;
        }
    }
}

/// Comes in through the windows, past the boards that are left and whoever
/// climbs in.
fn moonlight(mut commands: Commands) {
    commands.spawn((
        DirectionalLight {
            color: Color::srgb(0.62, 0.76, 1.0),
            illuminance: 36.0,
            shadow_maps_enabled: true,
            ..default()
        },
        CascadeShadowConfigBuilder { num_cascades: 1, maximum_distance: 26.0, ..default() }.build(),
        Transform::default().looking_to(Vec3::new(0.75, -0.45, -0.6), Vec3::Y),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loose_contacts_are_sometimes_on_and_sometimes_off() {
        let seen: Vec<f32> = (0..6000).map(|i| brightness(i as f32 / 60.0)).collect();
        assert!(seen.iter().all(|b| (0.0..=1.0).contains(b)));
        let share = |from: f32| seen.iter().filter(|b| **b > from).count() as f32 / seen.len() as f32;
        assert!((0.3..0.9).contains(&share(0.9)) && share(0.05) < 0.95);
    }
}
