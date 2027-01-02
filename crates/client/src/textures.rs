//! Loading pictures, and the black screen until they are there.

use bevy::asset::{AssetEventSystems, RenderAssetUsages, UntypedAssetId};
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
};
use bevy::mesh::MeshVertexAttribute;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

pub struct TexturesPlugin {
    /// Alone, the match can wait until everything is loaded.
    pub solo: bool,
}

impl Plugin for TexturesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Wanted>();
        app.add_systems(Startup, draw_curtain);
        if self.solo {
            app.add_systems(Startup, |mut time: ResMut<Time<Virtual>>| time.pause());
        }
        app.add_systems(Update, lift_curtain);
        // Before the pictures are sent to the graphics card.
        app.add_systems(PostUpdate, (add_mipmaps, unify_meshes, unify_materials).after(AssetEventSystems));
    }
}

fn sampler(address: ImageAddressMode) -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: address,
        address_mode_v: address,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        // Keeps floors sharp towards the horizon.
        anisotropy_clamp: 8,
        ..default()
    })
}

/// Loads a picture that repeats, or else ends at its edges. `colors` is false
/// for normals, roughness and the like.
pub fn picture(assets: &AssetServer, path: String, colors: bool, repeats: bool) -> Handle<Image> {
    let address = if repeats { ImageAddressMode::Repeat } else { ImageAddressMode::ClampToEdge };
    assets
        .load_builder()
        .with_settings(move |settings: &mut ImageLoaderSettings| {
            settings.is_srgb = colors;
            settings.sampler = sampler(address);
        })
        .load(path)
}

/// A material out of the pictures in `assets/textures`.
pub fn textured(assets: &AssetServer, name: &str) -> StandardMaterial {
    let load = |kind: &str| picture(assets, format!("textures/{name}_{kind}.jpg"), kind == "diff", true);
    let surface = load("arm");
    StandardMaterial {
        base_color_texture: Some(load("diff")),
        normal_map_texture: Some(load("nor")),
        occlusion_texture: Some(surface.clone()),
        metallic_roughness_texture: Some(surface),
        perceptual_roughness: 1.0,
        metallic: 1.0,
        ..default()
    }
}

/// Without smaller versions for the distance, textures flicker. Neither the
/// files nor Bevy have them.
fn add_mipmaps(
    mut events: MessageReader<AssetEvent<Image>>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    for event in events.read() {
        let AssetEvent::Added { id } = event else { continue };
        let is_ours = assets.get_path(*id).is_some_and(|path| !path.path().ends_with("lightmap.png"));
        if !is_ours || images.get(*id).is_none_or(|image| !can_shrink(image)) {
            continue;
        }
        // Untracked, or it would be sent to the graphics card twice.
        let Some(image) = images.get_mut_untracked(*id) else { continue };
        if let ImageSampler::Default = image.sampler {
            image.sampler = sampler(ImageAddressMode::Repeat);
        } else if let ImageSampler::Descriptor(sampler) = &mut image.sampler {
            sampler.mipmap_filter = ImageFilterMode::Linear;
        }
        let size = image.size();
        if let Some(data) = &mut image.data {
            let levels = shrink(data, size.x as usize, size.y as usize);
            image.texture_descriptor.mip_level_count = levels;
        }
        // From then on it is only kept there.
        image.asset_usage = RenderAssetUsages::RENDER_WORLD;
    }
}

/// Every combination of what meshes and materials consist of needs its own
/// shader, and browsers take seconds to compile each. So all get the same.
fn unify_meshes(mut events: MessageReader<AssetEvent<Mesh>>, mut meshes: ResMut<Assets<Mesh>>) {
    for event in events.read() {
        let AssetEvent::Added { id } = event else { continue };
        let Some(mesh) = meshes.get_mut_untracked(*id) else { continue };
        let has = |attribute: MeshVertexAttribute| mesh.contains_attribute(attribute.id);
        if !has(Mesh::ATTRIBUTE_NORMAL) || !has(Mesh::ATTRIBUTE_UV_0) {
            continue;
        }
        if has(Mesh::ATTRIBUTE_COLOR) {
            mesh.remove_attribute(Mesh::ATTRIBUTE_COLOR);
        }
        if !mesh.contains_attribute(Mesh::ATTRIBUTE_TANGENT)
            && let Err(error) = mesh.generate_tangents()
        {
            warn_once!("a mesh has no tangents: {error}");
        }
    }
}

fn unify_materials(
    mut events: MessageReader<AssetEvent<StandardMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut flat: Local<Option<Handle<Image>>>,
) {
    for event in events.read() {
        let AssetEvent::Added { id } = event else { continue };
        let Some(material) = materials.get_mut_untracked(*id) else { continue };
        if material.normal_map_texture.is_none() {
            let flat = flat.get_or_insert_with(|| {
                images.add(Image::new_fill(
                    Extent3d::default(),
                    TextureDimension::D2,
                    &[128, 128, 255, 255],
                    TextureFormat::Rgba8Unorm,
                    RenderAssetUsages::RENDER_WORLD,
                ))
            });
            material.normal_map_texture = Some(flat.clone());
        }
    }
}

fn can_shrink(image: &Image) -> bool {
    let format = image.texture_descriptor.format;
    matches!(format, TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb)
        && image.texture_descriptor.mip_level_count == 1
        && image.texture_descriptor.size.depth_or_array_layers == 1
        && image.data.is_some()
}

/// Appends versions of half the size each, and returns how many there are in
/// total.
fn shrink(data: &mut Vec<u8>, mut w: usize, mut h: usize) -> u32 {
    let (mut start, mut levels) = (0, 1);
    data.reserve(data.len() / 3 + 16);
    while w > 1 || h > 1 {
        let (next_w, next_h) = ((w / 2).max(1), (h / 2).max(1));
        let end = data.len();
        for y in 0..next_h {
            let rows = [y * 2, (y * 2 + 1).min(h - 1)].map(|row| start + row * w * 4);
            for x in 0..next_w {
                let columns = [x * 2, (x * 2 + 1).min(w - 1)].map(|column| column * 4);
                for channel in 0..4 {
                    let at = |row: usize, column: usize| data[rows[row] + columns[column] + channel] as u16;
                    data.push(((at(0, 0) + at(0, 1) + at(1, 0) + at(1, 1) + 2) / 4) as u8);
                }
            }
        }
        (start, w, h, levels) = (end, next_w, next_h, levels + 1);
    }
    levels
}

/// What has to be there before the game is shown.
#[derive(Resource, Default)]
pub struct Wanted(pub Vec<UntypedAssetId>);

#[derive(Component)]
struct Curtain;

#[derive(Component)]
struct Progress;

/// Nobody waits longer than this for a file that does not come.
const PATIENCE: f32 = 120.0;

fn draw_curtain(mut commands: Commands) {
    commands
        .spawn((
            Curtain,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(10),
        ))
        .with_child((Progress, Text::new("Loading"), TextFont::from_font_size(22.0)));
}

fn lift_curtain(
    time: Res<Time<Real>>,
    mut game_time: ResMut<Time<Virtual>>,
    assets: Res<AssetServer>,
    wanted: Res<Wanted>,
    curtain: Query<Entity, With<Curtain>>,
    mut progress: Query<&mut Text, With<Progress>>,
    mut commands: Commands,
) {
    let (Ok(curtain), Ok(mut progress)) = (curtain.single(), progress.single_mut()) else { return };
    let ready = wanted.0.iter().filter(|id| assets.is_loaded_with_dependencies(**id)).count();
    progress.set_if_neq(Text(format!("Loading   {} %", 100 * ready / wanted.0.len().max(1))));
    if ready == wanted.0.len() || time.elapsed_secs() > PATIENCE {
        commands.entity(curtain).despawn();
        game_time.unpause();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smaller_versions_are_averages() {
        let mut data: Vec<u8> = (0..4 * 2).flat_map(|i| [i * 10, 0, 100, 255]).collect();
        // 4 x 2, then 2 x 1, then 1 x 1.
        assert_eq!(shrink(&mut data, 4, 2), 3);
        assert_eq!(data.len(), (8 + 2 + 1) * 4);
        assert_eq!(data[32..40], [25, 0, 100, 255, 45, 0, 100, 255]);
        assert_eq!(data[40..44], [35, 0, 100, 255]);
    }
}
