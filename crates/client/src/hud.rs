//! Crosshair, ammo and a status line. The full HUD comes with health and points.

use crate::input::MouseCaptured;
use crate::net::{ClientLink, ConnectionStatus};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use core::time::Duration;
use lightyear::prelude::*;
use shared::protocol::{Player, Tally};
use shared::weapons::{Hands, Loadout, WeaponKind};
use shared::zombie::Zombie;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud);
        app.add_systems(Update, (update_ammo, mark_hits));
        app.add_systems(Update, update_status.run_if(on_timer(Duration::from_millis(250))));
        #[cfg(target_family = "wasm")]
        app.add_systems(Update, crate::web::report_status);
    }
}

#[derive(Component)]
struct StatusText;

#[derive(Component)]
struct AmmoText;

#[derive(Component)]
struct Crosshair;

fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        StatusText,
        Text::default(),
        TextFont::from_font_size(16.0),
        Node { position_type: PositionType::Absolute, left: px(12), top: px(10), ..default() },
    ));
    commands.spawn((
        AmmoText,
        Text::default(),
        TextFont::from_font_size(28.0),
        TextLayout::justify(Justify::Right),
        Node { position_type: PositionType::Absolute, right: px(20), bottom: px(16), ..default() },
    ));
    commands.spawn((
        Crosshair,
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            top: percent(50),
            width: px(4),
            height: px(4),
            margin: UiRect { left: px(-2), top: px(-2), ..default() },
            ..default()
        },
        BackgroundColor(Color::WHITE),
    ));
}

fn update_ammo(me: Query<&Loadout, With<Predicted>>, mut text: Single<&mut Text, With<AmmoText>>) {
    let Ok(loadout) = me.single() else { return };
    let name = match loadout.active {
        WeaponKind::Pistol => "Pistol",
        WeaponKind::Rifle => "Rifle",
    };
    let ammo = loadout.ammo();
    let count = match loadout.hands {
        Hands::Reloading => format!("reloading / {}", ammo.reserve),
        _ => format!("{} / {}", ammo.magazine, ammo.reserve),
    };
    text.set_if_neq(Text(format!("{name}\n{count}")));
}

/// Flashes the crosshair when the server confirms a hit: yellow, or red for a
/// kill.
fn mark_hits(
    time: Res<Time>,
    me: Query<&Tally, With<Predicted>>,
    mut last: Local<Option<Tally>>,
    mut left: Local<f32>,
    mut crosshair: Single<(&mut Node, &mut BackgroundColor), With<Crosshair>>,
) {
    let (node, color) = &mut *crosshair;
    *left -= time.delta_secs();
    if let Ok(tally) = me.single() {
        if let Some(last) = *last
            && tally.hits > last.hits
        {
            let kill = tally.kills > last.kills;
            *left = if kill { 0.25 } else { 0.12 };
            color.0 = if kill { Color::srgb(1.0, 0.15, 0.1) } else { Color::srgb(1.0, 0.85, 0.1) };
        }
        *last = Some(*tally);
    }
    let size = if *left > 0.0 { 10 } else { 4 };
    if *left <= 0.0 {
        color.set_if_neq(BackgroundColor(Color::WHITE));
    }
    if node.width != px(size) {
        (node.width, node.height) = (px(size), px(size));
        node.margin = UiRect { left: px(-size / 2), top: px(-size / 2), ..default() };
    }
}

fn update_status(
    diagnostics: Res<DiagnosticsStore>,
    status: Res<ConnectionStatus>,
    captured: Res<MouseCaptured>,
    link: Option<Res<ClientLink>>,
    pings: Query<&PingManager>,
    players: Query<(&Player, &Transform, Has<Predicted>)>,
    zombies: Query<&Transform, With<Zombie>>,
    me: Query<(&Loadout, &Tally), With<Predicted>>,
    mut text: Single<&mut Text, With<StatusText>>,
) {
    let fps =
        diagnostics.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|fps| fps.smoothed()).unwrap_or_default();
    // Solo play has no link to measure.
    let rtt = link.and_then(|link| pings.get(link.0).ok()).map(|ping| ping.rtt().as_millis());

    let mut line = format!("{fps:.0} fps");
    if let Some(rtt) = rtt {
        line += &format!("   {rtt} ms");
    }
    line += &format!("   {} player(s)   {} zombie(s)", players.iter().len(), zombies.iter().len());
    if let Some((me, ..)) = players.iter().find(|(.., predicted)| *predicted) {
        line += &format!("   you are player {}", me.slot + 1);
    }
    if let Ok((_, tally)) = me.single() {
        line += &format!("   {} kill(s)", tally.kills);
    }
    match &*status {
        ConnectionStatus::Connecting => line += "\nConnecting...",
        ConnectionStatus::Failed(message) => line += &format!("\n{message}"),
        ConnectionStatus::Connected if !captured.0 => {
            line += "\nClick to look around, Esc to release the mouse"
        }
        ConnectionStatus::Connected => {}
    }
    text.0 = line;

    #[cfg(target_family = "wasm")]
    crate::web::publish_stats(fps, rtt, &players, &zombies, me.single().ok());
}
