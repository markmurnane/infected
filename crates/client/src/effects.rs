//! What fighting looks like: the weapon in view, tracers, impacts and corpses.
//! Purely cosmetic. Hits shown here are this client's guess; the server decides.

use crate::input::LocalLook;
use crate::render::{ZombieArt, spawn_zombie_body};
use avian3d::prelude::*;
use bevy::prelude::*;
use core::f32::consts::FRAC_PI_2;
use lightyear::prelude::*;
use shared::config::WeaponsConfig;
use shared::protocol::PlayerLook;
use shared::survival::Life;
use shared::weapons::{Hands, Loadout, WeaponKind, trace_shot};
use shared::zombie::{ZOMBIE_HEIGHT, Zombie};

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EffectArt>().init_resource::<ViewKick>();
        app.add_systems(Startup, spawn_view_weapons.after(crate::render::setup));
        app.add_systems(Update, (show_attacks, animate_view_weapon, fade, fall_over).chain());
        app.add_observer(leave_corpse);
    }
}

#[derive(Resource)]
struct EffectArt {
    cube: Handle<Mesh>,
    tracer: Handle<StandardMaterial>,
    blood: Handle<StandardMaterial>,
    dust: Handle<StandardMaterial>,
    metal: Handle<StandardMaterial>,
    grip: Handle<StandardMaterial>,
}

impl FromWorld for EffectArt {
    fn from_world(world: &mut World) -> Self {
        let cube = world.resource_mut::<Assets<Mesh>>().add(Cuboid::from_length(1.0));
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let mut glowing =
            |r, g, b| materials.add(StandardMaterial { unlit: true, ..Color::srgb(r, g, b).into() });
        let (tracer, blood, dust) =
            (glowing(1.0, 0.85, 0.45), glowing(0.55, 0.05, 0.05), glowing(0.75, 0.72, 0.65));
        let (metal, grip) =
            (materials.add(Color::srgb(0.13, 0.14, 0.16)), materials.add(Color::srgb(0.32, 0.22, 0.14)));
        Self { cube, tracer, blood, dust, metal, grip }
    }
}

/// Attack counters whose effects were already shown.
#[derive(Component)]
struct Shown {
    shots: u32,
    swings: u32,
}

/// Seconds left until an effect disappears.
#[derive(Component)]
struct Fade(f32);

fn show_attacks(
    mut commands: Commands,
    art: Res<EffectArt>,
    config: Res<WeaponsConfig>,
    look: Res<LocalLook>,
    space: SpatialQuery,
    mut players: Query<(
        Entity,
        &Loadout,
        &PlayerLook,
        &Transform,
        &Life,
        Has<Predicted>,
        Option<&mut Shown>,
    )>,
    zombies: Query<(Entity, &Transform), With<Zombie>>,
    mut view: ResMut<ViewKick>,
) {
    for (player, loadout, remote_look, at, life, is_me, shown) in &mut players {
        let now = Shown { shots: loadout.shots, swings: loadout.swings };
        let Some(mut shown) = shown else {
            // Someone who joined earlier may have fired already.
            commands.entity(player).insert(now);
            continue;
        };
        // Counters step back briefly when a prediction was wrong.
        let went_up = |now: u32, before: u32| (1..100).contains(&now.wrapping_sub(before));
        let shot = went_up(now.shots, shown.shots);
        let swung = went_up(now.swings, shown.swings);
        if (now.shots, now.swings) != (shown.shots, shown.swings) {
            *shown = now;
        }
        if is_me {
            if shot {
                view.recoil = 1.0;
            }
            if swung {
                view.swing = 1.0;
            }
        }
        if !shot {
            continue;
        }

        let aim = if is_me { look.0 } else { *remote_look }.rotation();
        let eye = at.translation + Vec3::Y * life.eye_offset();
        let Ok(direction) = Dir3::new(aim * Vec3::NEG_Z) else { continue };
        let range = config.gun(loadout.active).range;
        let targets = zombies.iter().map(|(zombie, at)| (zombie, at.translation));
        let impact = trace_shot(&space, eye, direction, range, targets);
        let end = eye + direction * impact.distance;
        let muzzle = eye + aim * Vec3::new(0.18, -0.14, -0.75);

        let along = end - muzzle;
        if along.length() > 0.5 {
            commands.spawn((
                Fade(0.045),
                Mesh3d(art.cube.clone()),
                MeshMaterial3d(art.tracer.clone()),
                Transform::from_translation(muzzle + along / 2.0)
                    .looking_to(along, Vec3::Y)
                    .with_scale(Vec3::new(0.015, 0.015, along.length())),
            ));
        }
        commands.spawn((
            Fade(0.04),
            Mesh3d(art.cube.clone()),
            MeshMaterial3d(art.tracer.clone()),
            Transform::from_translation(muzzle).with_scale(Vec3::splat(0.07)),
        ));
        if impact.hit {
            let (material, size) = match impact.zombie {
                Some(_) => (&art.blood, 0.16),
                None => (&art.dust, 0.07),
            };
            commands.spawn((
                Fade(0.15),
                Mesh3d(art.cube.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(end).with_rotation(aim).with_scale(Vec3::splat(size)),
            ));
        }
    }
}

fn fade(time: Res<Time>, mut commands: Commands, mut effects: Query<(Entity, &mut Fade)>) {
    for (entity, mut fade) in &mut effects {
        fade.0 -= time.delta_secs();
        if fade.0 <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

/// How far the view weapon is from rest; both go from 1 down to 0.
#[derive(Resource, Default)]
struct ViewKick {
    recoil: f32,
    swing: f32,
}

#[derive(Component)]
struct ViewWeapon(WeaponKind);

fn spawn_view_weapons(mut commands: Commands, art: Res<EffectArt>, camera: Single<Entity, With<Camera3d>>) {
    let part = |material: &Handle<StandardMaterial>, size: Vec3, at: Vec3| {
        (
            Mesh3d(art.cube.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(at).with_scale(size),
        )
    };
    commands.entity(*camera).with_children(|camera| {
        camera
            .spawn((ViewWeapon(WeaponKind::Pistol), Transform::default(), Visibility::Hidden))
            .with_children(|pistol| {
                pistol.spawn(part(&art.metal, Vec3::new(0.045, 0.06, 0.26), Vec3::new(0.0, 0.0, -0.1)));
                pistol.spawn(part(&art.grip, Vec3::new(0.04, 0.14, 0.06), Vec3::new(0.0, -0.08, 0.0)));
            });
        camera
            .spawn((ViewWeapon(WeaponKind::Rifle), Transform::default(), Visibility::Hidden))
            .with_children(|rifle| {
                rifle.spawn(part(&art.metal, Vec3::new(0.05, 0.08, 0.45), Vec3::new(0.0, 0.0, -0.1)));
                rifle.spawn(part(&art.metal, Vec3::new(0.025, 0.025, 0.3), Vec3::new(0.0, 0.01, -0.45)));
                rifle.spawn(part(&art.grip, Vec3::new(0.045, 0.1, 0.2), Vec3::new(0.0, -0.04, 0.2)));
                rifle.spawn(part(&art.grip, Vec3::new(0.035, 0.18, 0.07), Vec3::new(0.0, -0.12, -0.14)));
            });
    });
}

fn animate_view_weapon(
    time: Res<Time>,
    mut kick: ResMut<ViewKick>,
    me: Query<(&Loadout, &Life), With<Predicted>>,
    mut weapons: Query<(&ViewWeapon, &mut Transform, &mut Visibility)>,
    mut lowered: Local<f32>,
) {
    let Ok((loadout, life)) = me.single() else { return };
    let dt = time.delta_secs();
    kick.recoil = (kick.recoil - dt * 9.0).max(0.0);
    kick.swing = (kick.swing - dt * 3.0).max(0.0);
    let down = matches!(loadout.hands, Hands::Reloading | Hands::Drawing) as u8 as f32;
    *lowered += (down - *lowered) * (dt * 14.0).min(1.0);
    // Out and back again over the course of a swing.
    let thrust = (kick.swing * core::f32::consts::PI).sin();

    for (weapon, mut transform, mut visibility) in &mut weapons {
        let in_hand = weapon.0 == loadout.active && *life != Life::Dead;
        let shown = if in_hand { Visibility::Inherited } else { Visibility::Hidden };
        visibility.set_if_neq(shown);
        transform.translation = Vec3::new(0.2 - 0.14 * thrust, -0.19, -0.45)
            + Vec3::new(0.0, -0.16 * *lowered, 0.05 * kick.recoil - 0.3 * thrust);
        transform.rotation =
            Quat::from_euler(EulerRot::YXZ, 0.7 * thrust, 0.12 * kick.recoil - 0.7 * *lowered, 0.5 * thrust);
    }
}

/// Seconds since a zombie died.
#[derive(Component)]
struct Corpse(f32);

const CORPSE_SECONDS: f32 = 2.5;

fn leave_corpse(
    removed: On<Remove<Zombie>>,
    zombies: Query<&Transform>,
    art: Option<Res<ZombieArt>>,
    mut commands: Commands,
) {
    let (Ok(at), Some(art)) = (zombies.get(removed.entity), art) else {
        return;
    };
    // The pivot is at the feet, so that it can fall over.
    let feet = at.translation - Vec3::Y * ZOMBIE_HEIGHT / 2.0;
    commands
        .spawn((
            Corpse(0.0),
            Transform::from_translation(feet).with_rotation(at.rotation),
            Visibility::default(),
        ))
        .with_children(|pivot| {
            let middle = Transform::from_xyz(0.0, ZOMBIE_HEIGHT / 2.0, 0.0);
            pivot.spawn((middle, Visibility::default())).with_children(|body| spawn_zombie_body(body, &art));
        });
}

fn fall_over(
    time: Res<Time>,
    mut commands: Commands,
    mut corpses: Query<(Entity, &mut Corpse, &mut Transform)>,
) {
    for (entity, mut corpse, mut transform) in &mut corpses {
        let fallen = |age: f32| (age / 0.45).min(1.0).powi(2) * FRAC_PI_2;
        let before = corpse.0;
        corpse.0 += time.delta_secs();
        transform.rotate_local_x(fallen(corpse.0) - fallen(before));
        if corpse.0 > CORPSE_SECONDS - 1.0 {
            transform.translation.y -= time.delta_secs();
        }
        if corpse.0 > CORPSE_SECONDS {
            commands.entity(entity).despawn();
        }
    }
}
