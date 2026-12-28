//! Crosshair, ammo, points, rounds, purchases and a status line. Health comes
//! with zombie attacks.

use crate::input::{LocalLook, MouseCaptured};
use crate::net::{ClientLink, ConnectionStatus};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use core::time::Duration;
use lightyear::prelude::*;
use shared::config::WeaponsConfig;
use shared::protocol::{Player, Tally};
use shared::rounds::MatchState;
use shared::shop::{EconomyConfig, Goods, offer};
use shared::weapons::{Hands, Loadout, WeaponKind};
use shared::zombie::Zombie;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud);
        app.add_systems(Update, (update_ammo, mark_hits, update_score, update_banner, update_prompt));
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

#[derive(Component)]
struct RoundText;

#[derive(Component)]
struct PointsText;

/// Large text that announces rounds.
#[derive(Component)]
struct Banner;

/// What can be bought here.
#[derive(Component)]
struct Prompt;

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
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: px(20),
            bottom: px(16),
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .with_children(|corner| {
            corner.spawn((PointsText, Text::default(), TextFont::from_font_size(22.0)));
            corner.spawn((
                RoundText,
                Text::default(),
                TextFont::from_font_size(34.0),
                TextColor(Color::srgb(0.85, 0.20, 0.15)),
            ));
        });
    let centered = |top| Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: percent(top),
        justify_content: JustifyContent::Center,
        ..default()
    };
    commands.spawn(centered(22)).with_child((
        Banner,
        Text::default(),
        TextFont::from_font_size(48.0),
        TextColor(Color::srgb(0.85, 0.20, 0.15)),
    ));
    commands.spawn(centered(58)).with_child((
        Prompt,
        Text::default(),
        TextFont::from_font_size(22.0),
        TextColor(Color::WHITE),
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

fn update_score(
    state: Query<&MatchState>,
    players: Query<(&Player, &Tally, Has<Predicted>)>,
    mut round: Single<&mut Text, (With<RoundText>, Without<PointsText>)>,
    mut points: Single<&mut Text, (With<PointsText>, Without<RoundText>)>,
) {
    let Ok(state) = state.single() else { return };
    round.set_if_neq(Text(match (state.round, state.zombies_left) {
        (0, _) => String::new(),
        (round, 0) => format!("Round {round}"),
        (round, left) => format!("Round {round}   {left} left"),
    }));
    let mut others: Vec<_> = players.iter().filter(|(.., is_me)| !is_me).collect();
    others.sort_by_key(|(player, ..)| player.slot);
    let mut lines: Vec<String> = others
        .iter()
        .map(|(player, tally, _)| format!("Player {}   {}", player.slot + 1, tally.points))
        .collect();
    if let Some((_, tally, _)) = players.iter().find(|(.., is_me)| *is_me) {
        lines.push(format!("{} points", tally.points));
    }
    points.set_if_neq(Text(lines.join("\n")));
}

fn update_banner(
    time: Res<Time>,
    state: Query<&MatchState>,
    mut last: Local<Option<MatchState>>,
    mut left: Local<f32>,
    mut banner: Single<&mut Text, With<Banner>>,
) {
    let Ok(state) = state.single() else { return };
    let before = last.replace(*state);
    let started = before.is_none_or(|before| before.round != state.round);
    let ended = before.is_some_and(|before| before.zombies_left > 0) && state.zombies_left == 0;
    if started || ended {
        *left = 3.0;
        banner.0 = match (state.round, state.zombies_left) {
            (0, _) => "Get ready".into(),
            (round, 0) => format!("Round {round} survived"),
            (round, _) => format!("Round {round}"),
        };
    } else if *left > 0.0 {
        *left -= time.delta_secs();
        if *left <= 0.0 {
            banner.0.clear();
        }
    }
}

fn update_prompt(
    economy: Res<EconomyConfig>,
    weapons: Res<WeaponsConfig>,
    look: Res<LocalLook>,
    state: Query<&MatchState>,
    me: Query<(&Transform, &Loadout, &Tally), With<Predicted>>,
    prompt: Single<(&mut Text, &mut TextColor), With<Prompt>>,
) {
    let (Ok(state), Ok((at, loadout, tally))) = (state.single(), me.single()) else { return };
    let (mut text, mut color) = prompt.into_inner();
    let Some(offer) = offer(at.translation, look.0, loadout, state.door_open, &economy, &weapons) else {
        text.set_if_neq(Text::default());
        return;
    };
    let what = match offer.goods {
        Goods::Weapon(kind) => format!("Buy {}", weapon_name(kind)),
        Goods::Ammo(kind) => format!("Buy {} ammo", weapon_name(kind)),
        Goods::Door => "Open the door".into(),
    };
    let affordable = tally.points >= offer.price;
    let key = if affordable { "[F]  " } else { "" };
    text.set_if_neq(Text(format!("{key}{what}   {} points", offer.price)));
    let shade = if affordable { Color::WHITE } else { Color::srgb(0.95, 0.45, 0.40) };
    color.set_if_neq(TextColor(shade));
}

fn weapon_name(kind: WeaponKind) -> &'static str {
    match kind {
        WeaponKind::Pistol => "pistol",
        WeaponKind::Rifle => "rifle",
    }
}

fn update_ammo(me: Query<&Loadout, With<Predicted>>, mut text: Single<&mut Text, With<AmmoText>>) {
    let Ok(loadout) = me.single() else { return };
    let name = weapon_name(loadout.active);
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
    #[cfg(target_family = "wasm")] state: Query<&MatchState>,
    #[cfg(target_family = "wasm")] prompt: Single<&Text, (With<Prompt>, Without<StatusText>)>,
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
    crate::web::publish_stats(fps, rtt, &players, &zombies, me.single().ok(), state.single().ok(), &prompt.0);
}
