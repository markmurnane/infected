//! The boards on the windows.

use crate::effects::EffectArt;
use crate::textures::textured;
use bevy::math::Affine2;
use bevy::prelude::*;
use core::f32::consts::FRAC_PI_2;
use shared::rounds::MatchState;
use shared::windows::{BOARDS, WALL_THICKNESS, WINDOW_SILL, WINDOW_TOP, WINDOW_WIDTH, WINDOWS};

/// Height of a board. They leave gaps to shoot through.
const HEIGHT: f32 = 0.2;
/// Seconds for a board to fall off or to be put back.
const MOVE_TIME: f32 = 0.35;

#[derive(Component)]
pub struct Board {
    window: usize,
    /// It is there while the window has more boards than this.
    index: u8,
    /// From 0, gone, to 1, in place.
    fixed: f32,
}

pub fn spawn_boards(
    mut commands: Commands,
    art: Res<EffectArt>,
    assets: Res<AssetServer>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Boards run sideways, so the picture of upright ones has to be turned.
    let turned = Affine2::from_scale_angle_translation(Vec2::new(0.14, 0.9), FRAC_PI_2, Vec2::ZERO);
    let wood = materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.8, 0.72),
        normal_map_texture: None,
        uv_transform: turned,
        ..textured(&assets, "old_planks_02")
    });
    for window in 0..WINDOWS.len() {
        for index in 0..BOARDS {
            commands.spawn((
                Board { window, index, fixed: 1.0 },
                Mesh3d(art.cube.clone()),
                MeshMaterial3d(wood.clone()),
                board_pose(window, index, 1.0, true),
            ));
        }
    }
}

/// Zombies pull boards out, and they drop to the ground there. New ones come
/// from inside.
fn board_pose(window: usize, index: u8, fixed: f32, torn: bool) -> Transform {
    let window = &WINDOWS[window];
    // From top to bottom, but not in the order in which they come off.
    let row = (index * 2) % BOARDS;
    let spacing = (WINDOW_TOP - WINDOW_SILL) / BOARDS as f32;
    let height = WINDOW_TOP - spacing * (row as f32 + 0.5);
    let tilt = [0.05, -0.07, 0.03, -0.04, 0.08][index as usize % 5];
    let away = 1.0 - fixed;
    let inner_face = WALL_THICKNESS / 2.0 + 0.02;
    let (offset, height, spin) = if torn {
        (inner_face - 1.2 * away, height * (1.0 - away * away), 1.5 * away)
    } else {
        (inner_face + 0.5 * away, height - 0.4 * away, 0.6 * away)
    };
    Transform::from_translation(window.at + window.inward * offset + Vec3::Y * height)
        .looking_to(window.inward, Vec3::Y)
        .mul_transform(Transform::from_rotation(Quat::from_euler(EulerRot::ZXY, tilt + spin, spin, 0.0)))
        .with_scale(Vec3::new(WINDOW_WIDTH + 0.3, HEIGHT, 0.04))
}

pub fn move_boards(
    time: Res<Time>,
    state: Query<&MatchState>,
    mut boards: Query<(&mut Board, &mut Transform, &mut Visibility)>,
) {
    let Ok(state) = state.single() else { return };
    for (mut board, mut transform, mut visibility) in &mut boards {
        let wanted = board.index < state.boards(board.window);
        let goal = if wanted { 1.0 } else { 0.0 };
        if board.fixed == goal {
            continue;
        }
        let step = time.delta_secs() / MOVE_TIME;
        board.fixed = if wanted { (board.fixed + step).min(1.0) } else { (board.fixed - step).max(0.0) };
        *transform = board_pose(board.window, board.index, board.fixed, !wanted);
        visibility.set_if_neq(if board.fixed == 0.0 { Visibility::Hidden } else { Visibility::Inherited });
    }
}
