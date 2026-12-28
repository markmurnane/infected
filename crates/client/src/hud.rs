//! Crosshair and a small status line. The real HUD comes with health and ammo.

use crate::input::MouseCaptured;
use crate::net::{ClientLink, ConnectionStatus};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use core::time::Duration;
use lightyear::prelude::*;
use shared::protocol::Player;
use shared::zombie::Zombie;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud);
        app.add_systems(Update, update_status.run_if(on_timer(Duration::from_millis(250))));
        #[cfg(target_family = "wasm")]
        app.add_systems(Update, crate::web::report_status);
    }
}

#[derive(Component)]
struct StatusText;

fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        StatusText,
        Text::default(),
        TextFont::from_font_size(16.0),
        Node { position_type: PositionType::Absolute, left: px(12), top: px(10), ..default() },
    ));
    commands.spawn((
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

fn update_status(
    diagnostics: Res<DiagnosticsStore>,
    status: Res<ConnectionStatus>,
    captured: Res<MouseCaptured>,
    link: Option<Res<ClientLink>>,
    pings: Query<&PingManager>,
    players: Query<(&Player, &Transform, Has<Predicted>)>,
    zombies: Query<&Transform, With<Zombie>>,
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
    crate::web::publish_stats(fps, rtt, &players, &zombies);
}
