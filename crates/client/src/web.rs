//! Glue between the page (`index.html`) and the game.

use crate::DevOptions;
use crate::net::{ConnectionStatus, GameMode};
use bevy::prelude::*;
use lightyear::prelude::Predicted;
use serde_json::json;
use shared::join::JoinTicket;
use shared::protocol::{Player, Tally};
use shared::rounds::MatchState;
use shared::survival::{Life, Vitals};
use shared::weapons::Loadout;
use shared::zombie::Zombie;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "infected"], js_name = pointerLocked)]
    pub fn pointer_locked() -> bool;
    #[wasm_bindgen(js_namespace = ["window", "infected"], js_name = connectionFailed)]
    fn connection_failed(message: &str);
    #[wasm_bindgen(js_namespace = ["window", "infected"], js_name = stats)]
    fn stats(json: &str);
    #[wasm_bindgen(js_namespace = ["window", "infected"], js_name = freeCamera)]
    fn free_camera() -> Option<Vec<f32>>;
}

#[wasm_bindgen]
pub fn start_solo(bot: bool, query: &str) {
    let mut dev = DevOptions { bot, ..default() };
    // The page has other options too, so unknown names are fine.
    for (name, value) in query.split('&').filter_map(|pair| pair.split_once('=')) {
        dev.game.set(name, value);
    }
    crate::run(GameMode::Solo, dev);
}

#[wasm_bindgen]
pub fn start_online(server: String, ticket: &str, bot: bool, lag_ms: u32) -> Result<(), JsError> {
    let ticket: JoinTicket = serde_json::from_str(ticket)?;
    crate::run(GameMode::Online { server, ticket }, DevOptions { bot, lag_ms: lag_ms.into(), ..default() });
    Ok(())
}

pub fn report_status(status: Res<ConnectionStatus>) {
    if status.is_changed()
        && let ConnectionStatus::Failed(message) = &*status
    {
        connection_failed(message);
    }
}

/// Lets a script look at any place in the map.
pub fn move_free_camera(mut camera: Single<&mut Transform, With<Camera3d>>) {
    if let Some([x, y, z, yaw, pitch]) = free_camera().as_deref() {
        let turn = Quat::from_euler(EulerRot::YXZ, *yaw, *pitch, 0.0);
        **camera = Transform::from_xyz(*x, *y, *z).with_rotation(turn);
    }
}

/// Machine-readable state for the browser smoke test and measurements.
pub fn publish_stats(
    fps: f64,
    rtt: Option<u128>,
    players: &Query<(&Player, &Transform, &Life, Has<Predicted>)>,
    zombies: &Query<&Transform, With<Zombie>>,
    stance: &crate::view::Stance,
    me: Option<(&Loadout, &Tally, &Vitals, &Life)>,
    state: Option<&MatchState>,
    prompt: &str,
) {
    let players: Vec<_> = players
        .iter()
        .map(|(player, at, life, me)| json!({ "slot": player.slot, "me": me, "life": format!("{life:?}"), "pos": at.translation.to_array() }))
        .collect();
    let zombies: Vec<_> = zombies.iter().map(|at| at.translation.to_array()).collect();
    let rtt = rtt.map(|ms| ms as u64);
    let me = me.map(|(loadout, tally, vitals, life)| {
        json!({
            "weapon": format!("{:?}", loadout.active), "hands": format!("{:?}", loadout.hands),
            "magazine": loadout.ammo().magazine, "reserve": loadout.ammo().reserve,
            "shots": loadout.shots, "swings": loadout.swings, "hits": tally.hits, "kills": tally.kills,
            "points": tally.points, "health": vitals.health, "life": format!("{life:?}"),
        })
    });
    let stats_json = json!({ "fps": fps, "rtt": rtt, "players": players, "zombies": zombies, "me": me,
        "prompt": prompt, "round": state.map(|s| s.round), "left": state.map(|s| s.zombies_left), "door": state.map(|s| s.door_open),
        "over": state.map(|s| s.over), "torn": state.map(|s| s.torn), "aim": stance.aim, "run": stance.run, "zoom": stance.zoom, "fov": stance.fov.to_degrees() });
    stats(&stats_json.to_string());
}
