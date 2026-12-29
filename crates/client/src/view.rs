//! What the local player sees of themselves: arms, weapon and sights.

use crate::effects::EffectArt;
use bevy::prelude::*;
use core::f32::consts::{PI, TAU};
use lightyear::prelude::*;
use shared::config::{PlayerConfig, WeaponsConfig};
use shared::survival::Life;
use shared::weapons::{Hands, Loadout, WeaponKind};

/// Vertical field of view when neither aiming nor sprinting.
pub const FOV: f32 = 75.0 * PI / 180.0;

pub struct ViewPlugin;

impl Plugin for ViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stance>();
        app.add_systems(Startup, spawn_view.after(crate::render::setup));
        app.add_systems(Update, (update_stance, pose_view).chain().after(crate::effects::show_attacks));
    }
}

/// How the local player holds the weapon, smoothed for display. All but `zoom`
/// go from 0 to 1.
#[derive(Resource)]
pub struct Stance {
    pub aim: f32,
    /// Arms swinging because of sprinting.
    pub run: f32,
    /// Out of view, to reload or to change weapons.
    down: f32,
    /// Jumps to 1 with each shot or swing, and then goes back down.
    pub recoil: f32,
    pub swing: f32,
    /// Where in a stride a running player is, in radians.
    stride: f32,
    /// Magnification from aiming.
    pub zoom: f32,
    /// How far the view has widened because of sprinting.
    wide: f32,
    /// The resulting vertical field of view, in radians.
    pub fov: f32,
}

impl Default for Stance {
    fn default() -> Self {
        Self {
            aim: 0.0,
            run: 0.0,
            down: 0.0,
            recoil: 0.0,
            swing: 0.0,
            stride: 0.0,
            zoom: 1.0,
            wide: 0.0,
            fov: FOV,
        }
    }
}

impl Stance {
    /// Where bullets appear to come from, relative to the eyes.
    pub fn muzzle(&self) -> Vec3 {
        Vec3::new(0.18, -0.14, -0.75).lerp(Vec3::new(0.0, -0.045, -0.95), self.aim)
    }
}

fn update_stance(
    time: Res<Time>,
    config: Res<WeaponsConfig>,
    player: Res<PlayerConfig>,
    me: Query<(&Loadout, &Life), With<Predicted>>,
    mut stance: ResMut<Stance>,
    mut lens: Single<&mut Projection, With<Camera3d>>,
) {
    let Ok((loadout, life)) = me.single() else { return };
    let dt = time.delta_secs();
    // The weapon only changes with each tick, which is less often than frames.
    let approach = |value: &mut f32, target: f32, rate: f32| {
        *value += (target - *value) * (1.0 - (-rate * dt).exp());
        if (*value - target).abs() < 1e-3 {
            *value = target;
        }
    };
    approach(&mut stance.aim, loadout.aim(&config), 30.0);
    approach(&mut stance.run, loadout.lowered(&config), 16.0);
    // Slower than the arms, or it would feel like a jolt.
    approach(&mut stance.wide, loadout.lowered(&config), 8.0);
    let down = matches!(loadout.hands, Hands::Reloading | Hands::Drawing) as u8 as f32;
    approach(&mut stance.down, down, 14.0);
    stance.recoil = (stance.recoil - dt * 9.0).max(0.0);
    stance.swing = (stance.swing - dt * 3.0).max(0.0);
    stance.stride = (stance.stride + dt * 10.5).rem_euclid(TAU);

    let zoom = if *life == Life::Dead { 1.0 } else { config.gun(loadout.active).zoom };
    stance.zoom = 1.0 + (zoom - 1.0) * stance.aim;
    let widened = FOV + player.sprint_fov.to_radians() * stance.wide;
    stance.fov = 2.0 * ((widened / 2.0).tan() / stance.zoom).atan();
    if let Projection::Perspective(current) = &**lens
        && current.fov != stance.fov
        && let Projection::Perspective(lens) = &mut **lens
    {
        lens.fov = stance.fov;
    }
}

#[derive(Component)]
struct ViewWeapon(WeaponKind);

#[derive(Component, Clone, Copy, PartialEq)]
enum ViewArm {
    Left,
    Right,
}

/// How a weapon is held. Positions are relative to the weapon.
struct Grip {
    /// Where the weapon goes when aiming, so that the sights are in line with
    /// the eyes.
    aimed: Vec3,
    right: Vec3,
    left: Vec3,
}

/// Height of the top of the sights.
const PISTOL_SIGHTS: f32 = 0.042;
const RIFLE_SIGHTS: f32 = 0.066;

fn grip(kind: WeaponKind) -> Grip {
    match kind {
        WeaponKind::Pistol => Grip {
            aimed: Vec3::new(0.0, -PISTOL_SIGHTS, -0.42),
            right: Vec3::new(0.01, -0.09, 0.02),
            left: Vec3::new(-0.045, -0.11, 0.0),
        },
        WeaponKind::Rifle => Grip {
            aimed: Vec3::new(0.0, -RIFLE_SIGHTS, -0.34),
            right: Vec3::new(0.01, -0.07, 0.12),
            left: Vec3::new(-0.01, -0.06, -0.28),
        },
    }
}

fn spawn_view(
    mut commands: Commands,
    art: Res<EffectArt>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    camera: Single<Entity, With<Camera3d>>,
) {
    let skin = materials.add(Color::srgb(0.70, 0.52, 0.42));
    let sleeve = materials.add(Color::srgb(0.24, 0.29, 0.36));
    let part = |material: &Handle<StandardMaterial>, size: [f32; 3], at: [f32; 3]| {
        (
            Mesh3d(art.cube.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at.into()).with_scale(size.into()),
        )
    };
    // Two posts at the back with the front one between them.
    let sights = |weapon: &mut ChildSpawnerCommands, top: f32, base: [f32; 2], z: [f32; 2], gap: f32| {
        let [rear, front] = base.map(|base| (top - base, (top + base) / 2.0));
        for x in [-gap, gap] {
            weapon.spawn(part(&art.metal, [0.007, rear.0, 0.01], [x, rear.1, z[0]]));
        }
        weapon.spawn(part(&art.tracer, [0.005, front.0, 0.005], [0.0, front.1, z[1]]));
    };
    commands.entity(*camera).with_children(|camera| {
        camera
            .spawn((ViewWeapon(WeaponKind::Pistol), Transform::default(), Visibility::Hidden))
            .with_children(|pistol| {
                pistol.spawn(part(&art.metal, [0.045, 0.06, 0.26], [0.0, 0.0, -0.1]));
                pistol.spawn(part(&art.grip, [0.04, 0.14, 0.06], [0.0, -0.08, 0.0]));
                sights(pistol, PISTOL_SIGHTS, [0.03, 0.03], [0.02, -0.22], 0.014);
            });
        camera
            .spawn((ViewWeapon(WeaponKind::Rifle), Transform::default(), Visibility::Hidden))
            .with_children(|rifle| {
                rifle.spawn(part(&art.metal, [0.05, 0.08, 0.45], [0.0, 0.0, -0.1]));
                rifle.spawn(part(&art.metal, [0.025, 0.025, 0.3], [0.0, 0.01, -0.45]));
                rifle.spawn(part(&art.grip, [0.045, 0.1, 0.2], [0.0, -0.04, 0.2]));
                rifle.spawn(part(&art.grip, [0.035, 0.18, 0.07], [0.0, -0.12, -0.14]));
                sights(rifle, RIFLE_SIGHTS, [0.04, 0.02], [0.02, -0.58], 0.016);
            });
        for side in [ViewArm::Left, ViewArm::Right] {
            // The origin is the hand, and the arm extends backwards from it.
            camera.spawn((side, Transform::default(), Visibility::Hidden)).with_children(|arm| {
                arm.spawn(part(&skin, [0.065, 0.065, 0.09], [0.0, 0.0, 0.0]));
                arm.spawn(part(&sleeve, [0.085, 0.085, 0.5], [0.0, 0.0, 0.29]));
            });
        }
    });
}

fn pose_view(
    stance: Res<Stance>,
    me: Query<(&Loadout, &Life), With<Predicted>>,
    mut weapons: Query<(&ViewWeapon, &mut Transform, &mut Visibility)>,
    mut arms: Query<(&ViewArm, &mut Transform, &mut Visibility), Without<ViewWeapon>>,
) {
    let Ok((loadout, life)) = me.single() else { return };
    let alive = *life != Life::Dead;
    let grip = grip(loadout.active);
    let Stance { aim, run, down, recoil, swing, stride, .. } = *stance;
    // Out and back again over the course of a melee swing.
    let thrust = (swing * PI).sin();
    // Arms pump back and forth in opposite directions, highest at both ends.
    let pump = |side: f32| Vec3::new(0.0, 0.06 * stride.cos().powi(2), side * 0.13 * stride.cos());

    let hip = Vec3::new(0.2, -0.19, -0.45).lerp(Vec3::new(0.24, -0.25, -0.42) + pump(1.0), run);
    let weapon = Transform {
        translation: hip.lerp(grip.aimed, aim)
            + Vec3::new(-0.14 * thrust, -0.16 * down, 0.05 * recoil * (1.0 - 0.5 * aim) - 0.3 * thrust),
        rotation: Quat::from_euler(
            EulerRot::YXZ,
            0.7 * thrust + 0.35 * run,
            // Little recoil when aiming, or the sights would hide the target.
            0.12 * recoil * (1.0 - 0.9 * aim) - 0.7 * down + run * (0.45 + 0.25 * stride.cos()),
            0.5 * thrust,
        ),
        ..default()
    };
    for (kind, mut transform, mut visibility) in &mut weapons {
        let shown = alive && kind.0 == loadout.active;
        visibility.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
        *transform = weapon;
    }
    for (side, mut transform, mut visibility) in &mut arms {
        visibility.set_if_neq(if alive { Visibility::Inherited } else { Visibility::Hidden });
        let (hand, elbow) = match side {
            ViewArm::Right => (weapon * grip.right, Vec3::new(0.34, -0.50, 0.0)),
            ViewArm::Left => {
                // Lets go of the weapon to run.
                let running = Vec3::new(-0.24, -0.25, -0.45) + pump(-1.0);
                ((weapon * grip.left).lerp(running, run), Vec3::new(-0.34, -0.50, 0.0))
            }
        };
        *transform = Transform::from_translation(hand).looking_to(hand - elbow, Vec3::Y);
    }
}
