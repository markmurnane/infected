//! Placeholder art: boxes and capsules.

use crate::input::LocalLook;
use avian3d::prelude::*;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use lightyear::prelude::*;
use shared::map::{MapBox, Surface};
use shared::movement::{EYE_OFFSET, PLAYER_HEIGHT, PLAYER_RADIUS};
use shared::protocol::{Player, PlayerLook};

pub struct RenderPlugin;

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.05, 0.06, 0.09)));
        app.insert_resource(GlobalAmbientLight { brightness: 250.0, ..default() });
        app.add_systems(Startup, setup);
        app.add_systems(Update, (add_map_meshes, add_remote_bodies, turn_remote_bodies));
        app.add_systems(
            PostUpdate,
            // After lightyear wrote the smoothed position to Transform.
            follow_local_player.after(PhysicsSystems::Writeback).before(TransformSystems::Propagate),
        );
    }
}

pub fn player_color(slot: u8) -> Color {
    [
        Color::srgb(0.20, 0.55, 0.95),
        Color::srgb(0.95, 0.60, 0.15),
        Color::srgb(0.35, 0.80, 0.35),
        Color::srgb(0.85, 0.35, 0.75),
    ][slot as usize % 4]
}

#[derive(Component)]
struct Head;

#[derive(Component)]
struct Body {
    player: Entity,
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        // The default tonemapper needs lookup tables that would grow the download.
        Tonemapping::Reinhard,
        Projection::Perspective(PerspectiveProjection { fov: 75f32.to_radians(), near: 0.05, ..default() }),
        Transform::from_xyz(0.0, 8.0, 14.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight { illuminance: 6_000.0, ..default() },
        Transform::from_xyz(4.0, 10.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn add_map_meshes(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    boxes: Query<(Entity, &MapBox), Added<MapBox>>,
) {
    for (entity, b) in &boxes {
        let color = match b.surface {
            Surface::Floor => Color::srgb(0.30, 0.32, 0.35),
            Surface::Wall => Color::srgb(0.45, 0.47, 0.52),
            Surface::Crate => Color::srgb(0.55, 0.42, 0.28),
        };
        commands.entity(entity).insert((
            Mesh3d(meshes.add(Cuboid::from_size(b.size))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 0.9,
                ..default()
            })),
        ));
    }
}

/// Remote players appear once interpolation has produced a first position.
fn add_remote_bodies(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    players: Query<
        (Entity, &Player),
        (With<Interpolated>, With<Position>, With<Rotation>, Without<Children>),
    >,
) {
    for (entity, player) in &players {
        let color = player_color(player.slot);
        let capsule = Capsule3d::new(PLAYER_RADIUS, PLAYER_HEIGHT - 2.0 * PLAYER_RADIUS);
        let visor = Cuboid::new(0.5, 0.16, 0.5);
        commands.entity(entity).insert(Visibility::default()).with_children(|player_root| {
            player_root
                .spawn((
                    Body { player: entity },
                    Mesh3d(meshes.add(capsule)),
                    MeshMaterial3d(materials.add(color)),
                    Transform::default(),
                ))
                .with_children(|body| {
                    // Shows which way the player is facing.
                    body.spawn((
                        Head,
                        Mesh3d(meshes.add(visor)),
                        MeshMaterial3d(materials.add(Color::srgb(0.08, 0.08, 0.1))),
                        Transform::from_xyz(0.0, EYE_OFFSET - 0.1, 0.0),
                    ));
                });
        });
    }
}

fn turn_remote_bodies(
    looks: Query<&PlayerLook>,
    mut bodies: Query<(&Body, &mut Transform, &Children), Without<Head>>,
    mut heads: Query<&mut Transform, With<Head>>,
) {
    for (body, mut transform, children) in &mut bodies {
        let Ok(look) = looks.get(body.player) else { continue };
        transform.rotation = Quat::from_rotation_y(look.yaw);
        for child in children.iter() {
            if let Ok(mut head) = heads.get_mut(child) {
                let pitch = Quat::from_rotation_x(look.pitch);
                head.rotation = pitch;
                // Push the visor out in front of the capsule.
                head.translation = Vec3::Y * (EYE_OFFSET - 0.1) + pitch * Vec3::NEG_Z * 0.18;
            }
        }
    }
}

fn follow_local_player(
    look: Res<LocalLook>,
    player: Query<&Transform, (With<Player>, With<Predicted>, Without<Camera3d>)>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
) {
    if let Ok(player) = player.single() {
        camera.translation = player.translation + Vec3::Y * EYE_OFFSET;
        camera.rotation = look.0.rotation();
    }
}
