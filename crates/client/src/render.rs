//! Placeholder art: boxes and capsules.

use crate::boards::{move_boards, spawn_boards};
use crate::effects::EffectArt;
use crate::hospital;
use crate::input::LocalLook;
use crate::props::furnish;
use crate::textures::textured;
use avian3d::prelude::*;
use bevy::prelude::*;
use core::f32::consts::FRAC_PI_2;
use lightyear::prelude::*;
use shared::GameLayer;
use shared::config::{WeaponsConfig, ZombieConfig};
use shared::map::{MapBox, STATIONS, StationKind, Surface};
use shared::movement::{EYE_OFFSET, PLAYER_HEIGHT, PLAYER_RADIUS};
use shared::protocol::{Player, PlayerLook};
use shared::survival::Life;
use shared::weapons::{Loadout, WeaponKind};
use shared::zombie::{Swings, ZOMBIE_HEIGHT, ZOMBIE_RADIUS, Zombie};

pub struct RenderPlugin;

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(target_family = "wasm")]
        app.add_systems(
            PostUpdate,
            crate::web::move_free_camera.after(follow_local_player).before(TransformSystems::Propagate),
        );
        app.add_systems(Startup, (setup, hang_wall_weapons, spawn_boards, hospital::build, furnish));
        app.init_resource::<ZombieArt>();
        app.add_systems(
            Update,
            (
                add_door_mesh,
                add_remote_bodies,
                pose_remote_bodies,
                pose_remote_weapons,
                show_who_needs_help,
                add_zombie_bodies,
                swing_zombie_arms,
                move_boards,
            ),
        );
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

/// The weapon of another player.
#[derive(Component)]
struct HeldWeapon {
    player: Entity,
}

/// Stands above a downed player, visible from afar.
#[derive(Component)]
struct Beacon {
    player: Entity,
}

pub fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        crate::lighting::film(),
        Projection::Perspective(PerspectiveProjection { fov: crate::view::FOV, near: 0.05, ..default() }),
        Transform::from_xyz(-15.0, 2.2, 3.0).looking_at(Vec3::new(-6.0, 1.0, -2.0), Vec3::Y),
    ));
}

/// Everything else in the map is drawn by `hospital` and `props`.
fn add_door_mesh(
    mut commands: Commands,
    assets: Res<AssetServer>,
    art: Res<EffectArt>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    boxes: Query<(Entity, &MapBox), Added<MapBox>>,
) {
    for (entity, b) in boxes.iter().filter(|(_, b)| b.surface == Surface::Door) {
        let metal = materials.add(StandardMaterial {
            base_color: Color::srgb(0.8, 0.85, 0.8),
            // Full metal has nothing to reflect here and would be black.
            metallic: 0.2,
            normal_map_texture: None,
            ..textured(&assets, "rusty_metal_sheet")
        });
        let part = |material: &Handle<StandardMaterial>, size: Vec3, at: Vec3| {
            let place = Transform::from_translation(at).with_scale(size);
            (Mesh3d(art.cube.clone()), MeshMaterial3d(material.clone()), place)
        };
        commands.entity(entity).insert(Visibility::default()).with_children(|door| {
            for side in [-1.0, 1.0] {
                let wing = Vec3::new(b.size.x * 0.6, b.size.y, b.size.z / 2.0 - 0.012);
                door.spawn(part(&metal, wing, Vec3::Z * side * b.size.z / 4.0));
                // A bar to push, and a plate against kicks, on both faces.
                let bar = Vec3::new(b.size.x, 0.05, 0.8);
                door.spawn(part(&art.metal, bar, Vec3::new(0.0, -0.1, side * 0.62)));
                let plate = Vec3::new(b.size.x * 0.7, 0.28, 1.1);
                door.spawn(part(&art.metal, plate, Vec3::new(0.0, -0.95, side * 0.62)));
            }
        });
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
            player_root.spawn((
                Beacon { player: entity },
                Mesh3d(meshes.add(Cuboid::new(0.08, 1.6, 0.08))),
                MeshMaterial3d(
                    materials.add(StandardMaterial { unlit: true, ..Color::srgb(1.0, 0.25, 0.15).into() }),
                ),
                Transform::from_xyz(0.0, 1.0, 0.0),
                Visibility::Hidden,
            ));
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
                        // Posed by `pose_remote_weapons`.
                        HeldWeapon { player: entity },
                        Mesh3d(meshes.add(Cuboid::new(0.07, 0.09, 0.5))),
                        MeshMaterial3d(materials.add(Color::srgb(0.13, 0.14, 0.16))),
                        Transform::default(),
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

#[derive(Component)]
struct Arm;

/// Where an arm is attached, relative to the middle of the body.
const SHOULDER: Vec3 = Vec3::new(0.22, 0.4, -0.2);

/// `angle` is how far the arm is raised above level.
fn arm_pose(side: f32, angle: f32) -> Transform {
    let rotation = Quat::from_rotation_x(angle);
    let shoulder = SHOULDER * Vec3::new(side, 1.0, 1.0);
    Transform::from_translation(shoulder + rotation * Vec3::NEG_Z * 0.3).with_rotation(rotation)
}

/// A zombie's swing that is being shown.
#[derive(Component)]
struct Swinging {
    count: u8,
    age: f32,
}

/// Arms go up during the windup, and down hard when the swing lands.
fn swing_zombie_arms(
    time: Res<Time>,
    mut commands: Commands,
    mut windup: Local<Option<f32>>,
    mut zombies: Query<(Entity, &Swings, &Children, Option<&mut Swinging>)>,
    mut arms: Query<&mut Transform, With<Arm>>,
) {
    let windup = *windup.get_or_insert_with(|| ZombieConfig::embedded().attack.windup);
    const DOWN: f32 = 0.1;
    const BACK: f32 = 0.25;
    for (zombie, swings, children, swinging) in &mut zombies {
        let Some(mut swinging) = swinging else {
            commands.entity(zombie).insert(Swinging { count: swings.0, age: f32::INFINITY });
            continue;
        };
        if swinging.count != swings.0 {
            *swinging = Swinging { count: swings.0, age: 0.0 };
        }
        if swinging.age > windup + DOWN + BACK {
            continue;
        }
        swinging.age += time.delta_secs();
        let pose = EasingCurve::new(0.0, 1.0, EaseFunction::SmoothStep);
        let part = |start: f32, length: f32| pose.sample_clamped((swinging.age - start) / length);
        let (up, low) = (1.2, -0.5);
        let angle =
            up * part(0.0, windup) + (low - up) * part(windup, DOWN) - low * part(windup + DOWN, BACK);
        let mut side = -1.0;
        for child in children.iter() {
            if let Ok(mut arm) = arms.get_mut(child) {
                *arm = arm_pose(side, angle);
                side = 1.0;
            }
        }
    }
}

pub fn spawn_zombie_body(root: &mut ChildSpawnerCommands, art: &ZombieArt) {
    root.spawn((Mesh3d(art.body.clone()), MeshMaterial3d(art.skin.clone())));
    for side in [-1.0, 1.0] {
        root.spawn((Arm, Mesh3d(art.arm.clone()), MeshMaterial3d(art.arm_skin.clone()), arm_pose(side, 0.0)));
    }
}

/// A pale board with the outline of the weapon that is sold there.
fn hang_wall_weapons(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let cube = meshes.add(Cuboid::from_length(1.0));
    let board = materials.add(StandardMaterial {
        normal_map_texture: None,
        base_color: Color::srgb(0.6, 0.6, 0.55),
        ..textured(&assets, "old_planks_02")
    });
    // Chalk, easy to find in the dark.
    let outline = materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.85, 0.80),
        emissive: LinearRgba::rgb(0.20, 0.20, 0.17),
        ..default()
    });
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

/// Bodies turn with the view, and lie down when downed.
fn pose_remote_bodies(
    looks: Query<(&PlayerLook, &Life)>,
    mut bodies: Query<(&Body, &mut Transform, &mut Visibility, &Children), Without<Head>>,
    mut heads: Query<&mut Transform, With<Head>>,
) {
    for (body, mut transform, mut visibility, children) in &mut bodies {
        let Ok((look, life)) = looks.get(body.player) else { continue };
        let shown = if *life == Life::Dead { Visibility::Hidden } else { Visibility::Inherited };
        visibility.set_if_neq(shown);
        // Face down, crawling forwards.
        let lean = if *life == Life::Up { 0.0 } else { FRAC_PI_2 };
        transform.rotation = Quat::from_rotation_y(look.yaw) * Quat::from_rotation_x(-lean);
        transform.translation.y = if *life == Life::Up { 0.0 } else { PLAYER_RADIUS - PLAYER_HEIGHT / 2.0 };
        for child in children.iter() {
            if let Ok(mut head) = heads.get_mut(child) {
                let pitch = Quat::from_rotation_x(look.pitch + lean);
                head.rotation = pitch;
                // Push the visor out in front of the capsule.
                head.translation = Vec3::Y * (EYE_OFFSET - 0.1) + pitch * Vec3::NEG_Z * 0.18;
            }
        }
    }
}

/// Shows whether others are aiming or sprinting.
fn pose_remote_weapons(
    config: Res<WeaponsConfig>,
    loadouts: Query<&Loadout>,
    mut weapons: Query<(&HeldWeapon, &mut Transform)>,
) {
    for (weapon, mut transform) in &mut weapons {
        let Ok(loadout) = loadouts.get(weapon.player) else { continue };
        let (aim, run) = (loadout.aim(&config), loadout.lowered(&config));
        // At rest it is where tracers start.
        transform.translation = Vec3::new(0.22, -0.12, -0.35).lerp(Vec3::new(0.0, -0.05, -0.45), aim)
            + Vec3::new(0.0, -0.2, 0.05) * run;
        transform.rotation = Quat::from_euler(EulerRot::YXZ, 0.7 * run, -0.6 * run, 0.0);
    }
}

fn show_who_needs_help(lives: Query<&Life>, mut beacons: Query<(&Beacon, &mut Visibility)>) {
    for (beacon, mut visibility) in &mut beacons {
        let downed = lives.get(beacon.player).is_ok_and(|life| *life == Life::Downed);
        visibility.set_if_neq(if downed { Visibility::Inherited } else { Visibility::Hidden });
    }
}

/// Looks through the local player's eyes, or over the shoulder of a teammate
/// once they are dead.
fn follow_local_player(
    time: Res<Time>,
    look: Res<LocalLook>,
    space: SpatialQuery,
    me: Query<(&Transform, &Life), (With<Player>, With<Predicted>, Without<Camera3d>)>,
    others: Query<(&Transform, &Life, &Player), (With<Interpolated>, Without<Camera3d>)>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut eye_offset: Local<f32>,
) {
    let Ok((at, life)) = me.single() else { return };
    camera.rotation = look.0.rotation();
    let teammate = others
        .iter()
        .filter(|(_, other, _)| **other != Life::Dead)
        .min_by_key(|(_, other, player)| (**other != Life::Up, player.slot));
    if *life == Life::Dead
        && let Some((teammate, ..)) = teammate
    {
        let head = teammate.translation + Vec3::Y * (EYE_OFFSET + 0.3);
        let back = camera.rotation * Dir3::Z;
        let walls = SpatialQueryFilter::from_mask(GameLayer::World);
        let hit = space.cast_ray(head, back, 3.0, true, &walls);
        camera.translation = head + back * hit.map_or(3.0, |hit| (hit.distance - 0.15).max(0.0));
        return;
    }
    // Falling and getting up take a moment.
    *eye_offset += (life.eye_offset() - *eye_offset) * (time.delta_secs() * 10.0).min(1.0);
    camera.translation = at.translation + Vec3::Y * *eye_offset;
}
