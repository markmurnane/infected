//! Placeholder art: boxes and capsules.

use crate::input::LocalLook;
use avian3d::prelude::*;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use lightyear::prelude::*;
use shared::map::{MapBox, STATIONS, StationKind, Surface, ZOMBIE_SPAWNS};
use shared::movement::{EYE_OFFSET, PLAYER_HEIGHT, PLAYER_RADIUS};
use shared::protocol::{Player, PlayerLook};
use shared::weapons::WeaponKind;
use shared::zombie::{ZOMBIE_HEIGHT, ZOMBIE_RADIUS, Zombie};

pub struct RenderPlugin;

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.05, 0.06, 0.09)));
        app.insert_resource(GlobalAmbientLight { brightness: 250.0, ..default() });
        app.add_systems(Startup, (setup, mark_zombie_spawns, hang_wall_weapons));
        app.init_resource::<ZombieArt>();
        app.add_systems(Update, (add_map_meshes, add_remote_bodies, turn_remote_bodies, add_zombie_bodies));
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

pub fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        // The default tonemapper needs lookup tables that would grow the download.
        Tonemapping::Reinhard,
        Projection::Perspective(PerspectiveProjection { fov: 75f32.to_radians(), near: 0.05, ..default() }),
        Transform::from_xyz(0.0, 18.0, 16.0).looking_at(Vec3::ZERO, Vec3::Y),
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
            Surface::DoorFrame => Color::srgb(0.75, 0.55, 0.15),
            Surface::Door => Color::srgb(0.50, 0.20, 0.12),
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
                    ))
                    .with_child((
                        // The weapon, held where tracers start.
                        Mesh3d(meshes.add(Cuboid::new(0.07, 0.09, 0.5))),
                        MeshMaterial3d(materials.add(Color::srgb(0.13, 0.14, 0.16))),
                        Transform::from_xyz(0.22, -0.12, -0.35),
                    ));
                });
        });
    }
}

/// Shared by every zombie, so a crowd can be drawn in few batches.
#[derive(Resource)]
pub struct ZombieArt {
    body: Handle<Mesh>,
    arm: Handle<Mesh>,
    skin: Handle<StandardMaterial>,
    arm_skin: Handle<StandardMaterial>,
}

impl FromWorld for ZombieArt {
    fn from_world(world: &mut World) -> Self {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        let body = meshes.add(Capsule3d::new(ZOMBIE_RADIUS, ZOMBIE_HEIGHT - 2.0 * ZOMBIE_RADIUS));
        let arm = meshes.add(Cuboid::new(0.12, 0.12, 0.6));
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let mut matte = |r, g, b| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(r, g, b),
                perceptual_roughness: 0.9,
                ..default()
            })
        };
        Self { body, arm, skin: matte(0.33, 0.42, 0.22), arm_skin: matte(0.47, 0.56, 0.33) }
    }
}

/// Outstretched arms show which way a zombie is facing.
fn add_zombie_bodies(
    mut commands: Commands,
    art: Res<ZombieArt>,
    zombies: Query<Entity, (With<Zombie>, With<Position>, With<Rotation>, Without<Children>)>,
) {
    for zombie in &zombies {
        commands.entity(zombie).insert(Visibility::default()).with_children(|root| {
            spawn_zombie_body(root, &art);
        });
    }
}

pub fn spawn_zombie_body(root: &mut ChildSpawnerCommands, art: &ZombieArt) {
    root.spawn((Mesh3d(art.body.clone()), MeshMaterial3d(art.skin.clone())));
    for x in [-0.22, 0.22] {
        root.spawn((
            Mesh3d(art.arm.clone()),
            MeshMaterial3d(art.arm_skin.clone()),
            Transform::from_xyz(x, 0.4, -0.5),
        ));
    }
}

/// A pale board with the outline of the weapon that is sold there.
fn hang_wall_weapons(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let cube = meshes.add(Cuboid::from_length(1.0));
    let board = materials.add(Color::srgb(0.80, 0.78, 0.68));
    let outline = materials.add(Color::srgb(0.10, 0.11, 0.13));
    for station in STATIONS {
        let StationKind::WallWeapon(kind) = station.kind else { continue };
        // Size and centre of each part, to the right and up on the board.
        let parts: &[(Vec2, Vec2)] = match kind {
            WeaponKind::Pistol => {
                &[(Vec2::new(0.45, 0.12), Vec2::ZERO), (Vec2::new(0.12, 0.25), Vec2::new(-0.15, -0.15))]
            }
            WeaponKind::Rifle => &[
                (Vec2::new(1.0, 0.12), Vec2::ZERO),
                (Vec2::new(0.10, 0.28), Vec2::new(0.05, -0.18)),
                (Vec2::new(0.30, 0.20), Vec2::new(-0.40, -0.05)),
            ],
        };
        let hung = Transform::from_translation(station.at).looking_to(-station.front, Vec3::Y);
        commands.spawn((hung, Visibility::default())).with_children(|wall| {
            wall.spawn((
                Mesh3d(cube.clone()),
                MeshMaterial3d(board.clone()),
                Transform::from_scale(Vec3::new(1.5, 0.8, 0.06)),
            ));
            for (size, at) in parts {
                wall.spawn((
                    Mesh3d(cube.clone()),
                    MeshMaterial3d(outline.clone()),
                    Transform::from_translation(at.extend(0.04)).with_scale(size.extend(0.04)),
                ));
            }
        });
    }
}

fn mark_zombie_spawns(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mesh = meshes.add(Cuboid::new(1.4, 0.02, 1.4));
    let material = materials.add(Color::srgb(0.35, 0.08, 0.08));
    for at in ZOMBIE_SPAWNS {
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at),
        ));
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
