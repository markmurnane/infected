//! Health, ammo, points, rounds, what the action key does here, and a status
//! line.

use crate::input::{LocalLook, MouseCaptured};
use crate::net::{ClientLink, ConnectionStatus};
use crate::view::Stance;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::time::common_conditions::on_timer;
use core::time::Duration;
use lightyear::prelude::*;
use shared::config::WeaponsConfig;
use shared::protocol::{Player, Tally};
use shared::rounds::MatchState;
use shared::shop::{EconomyConfig, Goods, offer};
use shared::survival::{Life, SurvivalConfig, Vitals, revive_target};
use shared::weapons::{Hands, Loadout, WeaponKind};
use shared::windows::repair_target;
use shared::zombie::Zombie;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud);
        app.add_systems(
            Update,
            (
                update_ammo,
                update_health,
                update_crosshair,
                update_score,
                update_banner,
                update_details,
                update_prompt,
            ),
        );
        app.add_systems(Update, update_status.run_if(on_timer(Duration::from_millis(250))));
        #[cfg(target_family = "wasm")]
        app.add_systems(Update, crate::web::report_status);
    }
}

#[derive(Component)]
struct StatusText;

#[derive(Component)]
struct AmmoText;

/// One line of the crosshair, on this side of the middle.
#[derive(Component)]
struct Crosshair(IVec2);

#[derive(Component)]
struct RoundText;

#[derive(Component)]
struct PointsText;

/// The part of the health bar that shrinks.
#[derive(Component)]
struct HealthBar;

#[derive(Component)]
struct HealthText;

/// Covers the screen, redder the worse things are.
#[derive(Component)]
struct Wounds;

/// Smaller text under the banner.
#[derive(Component)]
struct Details;

/// Large text that announces rounds.
#[derive(Component)]
struct Banner;

/// What the action key does here.
#[derive(Component)]
struct Prompt;

fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        Wounds,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            ..default()
        },
        BackgroundColor(Color::NONE),
        // Behind all text.
        GlobalZIndex(-1),
    ));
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
            let row = Node { align_items: AlignItems::Center, column_gap: px(10), ..default() };
            corner.spawn(row).with_children(|row| {
                row.spawn((
                    Node { width: px(200), height: px(12), ..default() },
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
                ))
                .with_child((
                    HealthBar,
                    Node { width: percent(100), height: percent(100), ..default() },
                    BackgroundColor(Color::WHITE),
                ));
                row.spawn((HealthText, Text::default(), TextFont::from_font_size(22.0)));
            });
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
    commands.spawn(centered(33)).with_child((
        Details,
        Text::default(),
        TextFont::from_font_size(22.0),
        TextLayout::justify(Justify::Center),
    ));
    commands.spawn(centered(58)).with_child((
        Prompt,
        Text::default(),
        TextFont::from_font_size(22.0),
        TextColor(Color::WHITE),
    ));
    // Four lines around the middle, which `update_crosshair` puts in place.
    for direction in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
        commands.spawn((
            Crosshair(direction),
            Node { position_type: PositionType::Absolute, left: percent(50), top: percent(50), ..default() },
            BackgroundColor(Color::NONE),
        ));
    }
}

fn update_score(
    state: Query<&MatchState>,
    players: Query<(&Player, &Tally, &Vitals, &Life, Has<Predicted>)>,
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
        .map(|(player, tally, vitals, life, _)| {
            let condition = match life {
                Life::Up => format!("{:.0} hp", vitals.health.ceil()),
                Life::Downed => format!("DOWN {:.0} s", vitals.bleed_out.ceil()),
                Life::Dead => "dead".into(),
            };
            format!("Player {}   {}   {condition}", player.slot + 1, tally.points)
        })
        .collect();
    if let Some((_, tally, ..)) = players.iter().find(|(.., is_me)| *is_me) {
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
    if state.over {
        *last = None;
        banner.set_if_neq(Text("GAME OVER".into()));
        return;
    }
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

/// Explains being downed, being dead and the end of the match.
fn update_details(
    state: Query<&MatchState>,
    players: Query<(&Player, &Tally, &Vitals, &Life, Has<Predicted>)>,
    mut details: Single<&mut Text, With<Details>>,
) {
    let (Ok(state), Some((_, _, vitals, life, _))) =
        (state.single(), players.iter().find(|(.., is_me)| *is_me))
    else {
        return;
    };
    let text = if state.over {
        let mut results: Vec<_> = players.iter().collect();
        results.sort_by_key(|(player, ..)| player.slot);
        let mut lines = vec![format!("You reached round {}", state.round), String::new()];
        lines.extend(results.iter().map(|(player, tally, .., is_me)| {
            let name = if *is_me { "You".into() } else { format!("Player {}", player.slot + 1) };
            format!("{name}   {} kills   {} hits", tally.kills, tally.hits)
        }));
        lines.join("\n")
    } else {
        match life {
            Life::Up => String::new(),
            Life::Downed if vitals.revive > 0.0 => "You are being helped up".into(),
            Life::Downed => {
                format!("You are down. A teammate has {:.0} s to reach you", vitals.bleed_out.ceil())
            }
            Life::Dead => "You are dead. You return when the round is over".into(),
        }
    };
    details.set_if_neq(Text(text));
}

fn update_health(
    time: Res<Time>,
    config: Res<SurvivalConfig>,
    me: Query<(&Vitals, &Life), With<Predicted>>,
    bar: Single<(&mut Node, &mut BackgroundColor), (With<HealthBar>, Without<Wounds>)>,
    mut text: Single<&mut Text, With<HealthText>>,
    mut wounds: Single<&mut BackgroundColor, With<Wounds>>,
    mut last: Local<f32>,
    mut flash: Local<f32>,
) {
    let Ok((vitals, life)) = me.single() else { return };
    let (mut bar, mut color) = bar.into_inner();
    let left = (vitals.health / config.health).clamp(0.0, 1.0);
    bar.set_if_neq(Node { width: percent(left * 100.0), ..bar.clone() });
    color.set_if_neq(BackgroundColor(Color::srgb(0.85, 0.2 + 0.6 * left, 0.2 + 0.4 * left)));
    text.set_if_neq(Text(format!("{:.0}", vitals.health.ceil())));

    *flash = if vitals.health < *last { 1.0 } else { (*flash - time.delta_secs() * 3.0).max(0.0) };
    *last = vitals.health;
    let red = match life {
        Life::Dead => 0.0,
        _ => 0.25 * (1.0 - left) + 0.25 * *flash,
    };
    wounds.set_if_neq(BackgroundColor(Color::srgba(0.7, 0.0, 0.0, red)));
}

fn update_prompt(
    survival: Res<SurvivalConfig>,
    time: Res<Time>,
    mut over_for: Local<f32>,
    economy: Res<EconomyConfig>,
    weapons: Res<WeaponsConfig>,
    look: Res<LocalLook>,
    state: Query<&MatchState>,
    me: Query<(&Transform, &Loadout, &Tally, &Life), With<Predicted>>,
    others: Query<(&Transform, &Player, &Vitals, &Life), Without<Predicted>>,
    zombies: Query<&Transform, With<Zombie>>,
    prompt: Single<(&mut Text, &mut TextColor), With<Prompt>>,
) {
    let (Ok(state), Ok((at, loadout, tally, life))) = (state.single(), me.single()) else { return };
    let (mut text, mut color) = prompt.into_inner();
    *over_for = if state.over { *over_for + time.delta_secs() } else { 0.0 };
    let downed = others.iter().filter(|(.., life)| **life == Life::Downed);
    let help = revive_target(at.translation, downed.map(|other| (other, other.0.translation)), &survival);
    let message = if state.over {
        // The server ignores the key for as long, against accidents.
        let ready = *over_for >= survival.restart_delay;
        Some(if ready { "[F]  Play again".into() } else { String::new() })
    } else if *life != Life::Up {
        Some(String::new())
    } else {
        help.map(|(_, player, vitals, _)| match vitals.revive {
            0.0 => format!("Hold [F]  Help player {} up", player.slot + 1),
            done => {
                format!("Helping player {} up   {:.0}%", player.slot + 1, done / survival.revive_time * 100.0)
            }
        })
        .or_else(|| {
            let zombies = zombies.iter().map(|zombie| zombie.translation);
            repair_target(at.translation, look.0, state, zombies)?;
            Some("Hold [F]  Board up the window".into())
        })
    };
    if let Some(message) = message {
        text.set_if_neq(Text(message));
        color.set_if_neq(TextColor(Color::WHITE));
        return;
    }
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

/// The lines are as far apart as bullets stray, and gone when they would be in
/// the way of the sights or nothing can be shot. They flash when the server
/// confirms a hit: yellow, or red for a kill.
fn update_crosshair(
    time: Res<Time>,
    config: Res<WeaponsConfig>,
    stance: Res<Stance>,
    window: Single<&Window>,
    me: Query<(&Tally, &Life, &Loadout), With<Predicted>>,
    mut last: Local<Option<Tally>>,
    mut flash: Local<(f32, bool)>,
    mut lines: Query<(&Crosshair, &mut Node, &mut BackgroundColor)>,
) {
    let Ok((tally, life, loadout)) = me.single() else { return };
    let (left, kill) = &mut *flash;
    *left -= time.delta_secs();
    if last.is_some_and(|last| tally.hits > last.hits) {
        *kill = last.is_some_and(|last| tally.kills > last.kills);
        *left = if *kill { 0.25 } else { 0.12 };
    }
    *last = Some(*tally);

    let color = match (*life, *left > 0.0, *kill) {
        (Life::Dead, ..) => Color::NONE,
        (_, true, true) => Color::srgb(1.0, 0.15, 0.1),
        (_, true, false) => Color::srgb(1.0, 0.85, 0.1),
        _ => Color::srgba(1.0, 1.0, 1.0, (1.0 - 2.0 * stance.aim.max(stance.run)).max(0.0)),
    };
    let half_height = window.height() / 2.0;
    let per_radian = half_height / (stance.fov / 2.0).tan();
    const LENGTH: f32 = 9.0;
    const WIDTH: f32 = 2.0;
    let gap = (loadout.spread(&config).tan() * per_radian).round().max(6.0);
    for (Crosshair(direction), mut node, mut background) in &mut lines {
        let size = if direction.x != 0 { Vec2::new(LENGTH, WIDTH) } else { Vec2::new(WIDTH, LENGTH) };
        let corner = direction.as_vec2() * (gap + LENGTH / 2.0) - size / 2.0;
        node.set_if_neq(Node {
            width: px(size.x),
            height: px(size.y),
            margin: UiRect { left: px(corner.x), top: px(corner.y), ..default() },
            ..node.clone()
        });
        background.set_if_neq(BackgroundColor(color));
    }
}

fn update_status(
    diagnostics: Res<DiagnosticsStore>,
    status: Res<ConnectionStatus>,
    captured: Res<MouseCaptured>,
    link: Option<Res<ClientLink>>,
    pings: Query<&PingManager>,
    players: Query<(&Player, &Transform, &Life, Has<Predicted>)>,
    zombies: Query<&Transform, With<Zombie>>,
    me: Query<(&Loadout, &Tally, &Vitals, &Life), With<Predicted>>,
    #[cfg(target_family = "wasm")] stance: Res<Stance>,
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
    if let Ok((_, tally, ..)) = me.single() {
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
    crate::web::publish_stats(
        fps,
        rtt,
        &players,
        &zombies,
        &stance,
        me.single().ok(),
        state.single().ok(),
        &prompt.0,
    );
}
