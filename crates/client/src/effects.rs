//! What fighting looks like: tracers, impacts and corpses.
//! Purely cosmetic. Hits shown here are this client's guess; the server decides.

use crate::input::LocalLook;
use crate::render::{ZombieArt, spawn_zombie_body};
use crate::view::Stance;
use avian3d::prelude::*;
use bevy::prelude::*;
use core::f32::consts::FRAC_PI_2;
use lightyear::prelude::*;
use shared::config::WeaponsConfig;
use shared::protocol::PlayerLook;
use shared::survival::Life;
use shared::weapons::{Loadout, trace_shot};
use shared::zombie::{ZOMBIE_HEIGHT, Zombie};

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EffectArt>();
        app.add_systems(Update, (show_attacks, fade, fall_over).chain());
        app.add_observer(leave_corpse);
    }
}

#[derive(Resource)]
pub struct EffectArt {
    pub cube: Handle<Mesh>,
    pub tracer: Handle<StandardMaterial>,
    blood: Handle<StandardMaterial>,
    dust: Handle<StandardMaterial>,
    pub metal: Handle<StandardMaterial>,
    pub grip: Handle<StandardMaterial>,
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
pub struct Shown {
    shots: u32,
    swings: u32,
}

/// Seconds left until an effect disappears.
#[derive(Component)]
struct Fade(f32);

pub fn show_attacks(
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
    mut stance: ResMut<Stance>,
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
                stance.recoil = 1.0;
            }
            if swung {
                stance.swing = 1.0;
            }
        }
        if !shot {
            continue;
        }

        let look = if is_me { look.0 } else { *remote_look };
        let aim = look.rotation();
        let eye = at.translation + Vec3::Y * life.eye_offset();
        let direction = loadout.bullet_direction(look);
        let range = config.gun(loadout.active).range;
        let targets = zombies.iter().map(|(zombie, at)| (zombie, at.translation));
        let impact = trace_shot(&space, eye, direction, range, targets);
        let end = eye + direction * impact.distance;
        // Anyone else is close enough to the hip.
        let muzzle = if is_me { stance.muzzle() } else { Stance::default().muzzle() };
        let muzzle = eye + aim * muzzle;
        // A big flash in front of the sights would hide the target.
        let flash = if is_me { 0.07 - 0.045 * stance.aim } else { 0.07 };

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
            Transform::from_translation(muzzle).with_scale(Vec3::splat(flash)),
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

#[derive(Component)]
struct Corpse {
    /// Seconds since the zombie died.
    age: f32,
    /// How far it has to turn to lie on its back. More if it leaned forward.
    turn: f32,
}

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
    let up = at.rotation * Vec3::Y;
    let feet = at.translation - up * ZOMBIE_HEIGHT / 2.0;
    commands
        .spawn((
            Corpse { age: 0.0, turn: FRAC_PI_2 + up.angle_between(Vec3::Y) },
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
        let turn = corpse.turn;
        let fallen = |age: f32| (age / 0.45).min(1.0).powi(2) * turn;
        let before = corpse.age;
        corpse.age += time.delta_secs();
        transform.rotate_local_x(fallen(corpse.age) - fallen(before));
        if corpse.age > CORPSE_SECONDS - 1.0 {
            transform.translation.y -= time.delta_secs();
        } else if transform.translation.y > 0.0 {
            // It was climbing through a window.
            transform.translation.y = (transform.translation.y - 3.0 * time.delta_secs()).max(0.0);
        }
        if corpse.age > CORPSE_SECONDS {
            commands.entity(entity).despawn();
        }
    }
}
