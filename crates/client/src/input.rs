use crate::DevOptions;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use lightyear::prelude::client::input::InputSystems;
use lightyear::prelude::input::native::{ActionState, InputMarker};
use lightyear::prelude::*;
use shared::protocol::{Player, PlayerInput, PlayerLook};

const RADIANS_PER_PIXEL: f32 = 0.0022;

/// View direction, updated every frame so looking around never waits for a tick.
#[derive(Resource, Default)]
pub struct LocalLook(pub PlayerLook);

/// Whether the mouse currently controls the view.
#[derive(Resource, Default, PartialEq)]
pub struct MouseCaptured(pub bool);

/// Turns device state into [`PlayerInput`]. Works without a window.
pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LocalLook>().init_resource::<MouseCaptured>();
        app.add_observer(mark_controlled_player);
        app.add_systems(FixedPreUpdate, write_input.in_set(InputSystems::WriteClientInputs));
    }
}

fn mark_controlled_player(
    added: On<Add<(Player, Controlled)>>,
    players: Query<(), (With<Player>, With<Controlled>, Without<InputMarker<PlayerInput>>)>,
    mut commands: Commands,
) {
    if players.contains(added.entity) {
        commands.entity(added.entity).insert(InputMarker::<PlayerInput>::default());
    }
}

fn write_input(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    captured: Res<MouseCaptured>,
    dev: Res<DevOptions>,
    time: Res<Time>,
    mut look: ResMut<LocalLook>,
    mut states: Query<&mut ActionState<PlayerInput>, With<InputMarker<PlayerInput>>>,
) {
    let mut input = PlayerInput::default();
    if dev.bot {
        look.0 = PlayerLook::sanitized(look.0.yaw + time.delta_secs(), 0.0);
        input.forward = 1;
    } else if let Some(keys) = keys.filter(|_| captured.0) {
        let axis = |plus, minus| keys.pressed(plus) as i8 - keys.pressed(minus) as i8;
        input.forward = axis(KeyCode::KeyW, KeyCode::KeyS);
        input.right = axis(KeyCode::KeyD, KeyCode::KeyA);
        input.sprint = keys.pressed(KeyCode::ShiftLeft);
        input.jump = keys.pressed(KeyCode::Space);
    }
    input.yaw = look.0.yaw;
    input.pitch = look.0.pitch;
    for mut state in &mut states {
        state.0 = input.clone();
    }
}

/// Mouse capture and mouse look.
pub struct MousePlugin;

impl Plugin for MousePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, (capture_mouse, mouse_look).chain().after(bevy::input::InputSystems));
    }
}

/// In the browser the page requests pointer lock from its own click handler,
/// which is what browsers require, and Escape releases it.
#[cfg(target_family = "wasm")]
fn capture_mouse(mut captured: ResMut<MouseCaptured>) {
    captured.set_if_neq(MouseCaptured(crate::web::pointer_locked()));
}

#[cfg(not(target_family = "wasm"))]
fn capture_mouse(
    mut captured: ResMut<MouseCaptured>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    window: Single<(&Window, &mut bevy::window::CursorOptions)>,
) {
    use bevy::window::CursorGrabMode;
    let (window, mut cursor) = window.into_inner();
    let release = keys.just_pressed(KeyCode::Escape) || !window.focused;
    if captured.0 && release {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
        captured.0 = false;
    } else if !captured.0 && buttons.just_pressed(MouseButton::Left) {
        cursor.grab_mode = CursorGrabMode::Locked;
        cursor.visible = false;
        captured.0 = true;
    }
}

fn mouse_look(
    motion: Res<AccumulatedMouseMotion>,
    captured: Res<MouseCaptured>,
    mut look: ResMut<LocalLook>,
) {
    if captured.0 && motion.delta != Vec2::ZERO {
        let turn = motion.delta * RADIANS_PER_PIXEL;
        look.0 = PlayerLook::sanitized(look.0.yaw - turn.x, look.0.pitch - turn.y);
    }
}
