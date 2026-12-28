use crate::DevOptions;
use crate::view::Stance;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use lightyear::prelude::client::input::InputSystems;
use lightyear::prelude::input::native::{ActionState, InputMarker};
use lightyear::prelude::*;
use shared::protocol::{Player, PlayerInput, PlayerLook};
use shared::weapons::{Loadout, WeaponKind};

const RADIANS_PER_PIXEL: f32 = 0.0022;

/// View direction, updated every frame so looking around never waits for a tick.
#[derive(Resource, Default)]
pub struct LocalLook(pub PlayerLook);

/// Whether the mouse currently controls the view.
#[derive(Resource, Default, PartialEq)]
pub struct MouseCaptured(pub bool);

/// Button presses since the last tick, so that a tap shorter than a tick, or
/// than a slow frame, still counts.
#[derive(Resource, Default)]
struct Presses {
    /// Held down since a click made while the mouse was already captured. The
    /// click that captures it must not fire.
    trigger: bool,
    aim: bool,
    fire: bool,
    jump: bool,
    reload: bool,
    melee: bool,
    interact: bool,
    select: Option<WeaponKind>,
}

/// Turns device state into [`PlayerInput`]. Works without a window.
pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LocalLook>().init_resource::<MouseCaptured>().init_resource::<Presses>();
        app.add_observer(mark_controlled_player);
        app.add_systems(PreUpdate, collect_presses.after(bevy::input::InputSystems));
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

fn collect_presses(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    buttons: Option<Res<ButtonInput<MouseButton>>>,
    scroll: Option<Res<AccumulatedMouseScroll>>,
    captured: Res<MouseCaptured>,
    loadout: Query<&Loadout, With<InputMarker<PlayerInput>>>,
    mut presses: ResMut<Presses>,
) {
    if !captured.0 {
        *presses = Presses::default();
        return;
    }
    if let Some(buttons) = buttons {
        presses.fire |= buttons.just_pressed(MouseButton::Left);
        presses.trigger |= buttons.just_pressed(MouseButton::Left);
        presses.trigger &= buttons.pressed(MouseButton::Left);
        presses.aim = buttons.pressed(MouseButton::Right);
    }
    if let Some(keys) = keys {
        presses.jump |= keys.just_pressed(KeyCode::Space);
        presses.reload |= keys.just_pressed(KeyCode::KeyR);
        presses.melee |= keys.just_pressed(KeyCode::KeyV);
        presses.interact |= keys.just_pressed(KeyCode::KeyF);
        if keys.just_pressed(KeyCode::Digit1) {
            presses.select = Some(WeaponKind::Pistol);
        }
        if keys.just_pressed(KeyCode::Digit2) {
            presses.select = Some(WeaponKind::Rifle);
        }
    }
    // With two weapons, scrolling either way means the other one, if owned.
    if scroll.is_some_and(|scroll| scroll.delta.y != 0.0)
        && let Ok(loadout) = loadout.single()
    {
        presses.select = Some(loadout.active.other());
    }
}

fn write_input(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    captured: Res<MouseCaptured>,
    dev: Res<DevOptions>,
    time: Res<Time>,
    mut presses: ResMut<Presses>,
    mut look: ResMut<LocalLook>,
    mut states: Query<&mut ActionState<PlayerInput>, With<InputMarker<PlayerInput>>>,
) {
    let mut input = PlayerInput::default();
    if dev.bot {
        look.0 = PlayerLook::sanitized(look.0.yaw + time.delta_secs(), 0.0);
        input.forward = 1;
    } else if let Some(keys) = keys.as_ref().filter(|_| captured.0) {
        let axis = |plus, minus| keys.pressed(plus) as i8 - keys.pressed(minus) as i8;
        input.forward = axis(KeyCode::KeyW, KeyCode::KeyS);
        input.right = axis(KeyCode::KeyD, KeyCode::KeyA);
        input.sprint = keys.pressed(KeyCode::ShiftLeft);
        input.jump = keys.pressed(KeyCode::Space) || presses.jump;
    }
    input.fire = presses.trigger || presses.fire;
    input.aim = presses.aim;
    input.reload = presses.reload;
    input.melee = presses.melee;
    input.interact = presses.interact;
    input.interact_held =
        captured.0 && keys.is_some_and(|keys| keys.pressed(KeyCode::KeyF)) || presses.interact;
    input.select = presses.select;
    *presses = Presses { trigger: presses.trigger, aim: presses.aim, ..default() };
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
        app.add_systems(PreUpdate, (capture_mouse, mouse_look).chain().after(collect_presses));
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

/// Slower when zoomed in, so that things move across the screen as fast as
/// without.
fn mouse_look(
    motion: Res<AccumulatedMouseMotion>,
    captured: Res<MouseCaptured>,
    stance: Res<Stance>,
    mut look: ResMut<LocalLook>,
) {
    if captured.0 && motion.delta != Vec2::ZERO {
        let turn = motion.delta * RADIANS_PER_PIXEL / stance.zoom;
        look.0 = PlayerLook::sanitized(look.0.yaw - turn.x, look.0.pitch - turn.y);
    }
}
