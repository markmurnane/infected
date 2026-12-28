//! Glue between the page (`index.html`) and the game.

use crate::DevOptions;
use crate::net::{ConnectionStatus, GameMode};
use bevy::prelude::*;
use lightyear::prelude::Predicted;
use serde_json::json;
use shared::join::JoinTicket;
use shared::protocol::{Player, Tally};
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
}

#[wasm_bindgen]
pub fn start_solo(bot: bool, max_zombies: Option<u32>) {
    let max_zombies = max_zombies.map(|n| n as usize);
    crate::run(GameMode::Solo, DevOptions { bot, max_zombies, ..default() });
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

/// Machine-readable state for the browser smoke test and measurements.
pub fn publish_stats(
    fps: f64,
    rtt: Option<u128>,
    players: &Query<(&Player, &Transform, Has<Predicted>)>,
    zombies: &Query<&Transform, With<Zombie>>,
    me: Option<(&Loadout, &Tally)>,
) {
    let players: Vec<_> = players
        .iter()
        .map(|(player, at, me)| json!({ "slot": player.slot, "me": me, "pos": at.translation.to_array() }))
        .collect();
    let zombies: Vec<_> = zombies.iter().map(|at| at.translation.to_array()).collect();
    let rtt = rtt.map(|ms| ms as u64);
    let me = me.map(|(loadout, tally)| {
        json!({
            "weapon": format!("{:?}", loadout.active), "hands": format!("{:?}", loadout.hands),
            "magazine": loadout.ammo().magazine, "reserve": loadout.ammo().reserve,
            "shots": loadout.shots, "swings": loadout.swings, "hits": tally.hits, "kills": tally.kills,
        })
    });
    let stats_json = json!({ "fps": fps, "rtt": rtt, "players": players, "zombies": zombies, "me": me });
    stats(&stats_json.to_string());
}
