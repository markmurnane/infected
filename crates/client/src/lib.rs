//! Client: rendering, input, prediction, and an embedded server for solo play.

pub mod input;
pub mod join;
pub mod net;
#[cfg(target_family = "wasm")]
pub mod web;

mod boards;
mod effects;
mod hospital;
mod hud;
mod lighting;
mod props;
mod render;
mod textures;
mod view;

use bevy::diagnostic::FrameTimeDiagnosticsPlugin;
use bevy::prelude::*;
use net::{GameMode, NetPlugin};

/// Options that only matter for development and automated tests.
#[derive(Resource, Clone, Copy, Default, Debug)]
pub struct DevOptions {
    /// Walk in circles without any keyboard input.
    pub bot: bool,
    /// Extra one-way delay added to everything received, in milliseconds.
    pub lag_ms: u64,
    /// Only used in solo play. Online, these are options of the server.
    pub game: server::MatchOptions,
}

pub fn run(mode: GameMode, dev: DevOptions) {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Infected".into(),
                    canvas: Some("#game".into()),
                    fit_canvas_to_parent: true,
                    ..default()
                }),
                ..default()
            })
            .set(AssetPlugin {
                // In the browser they are next to the page.
                #[cfg(not(target_family = "wasm"))]
                file_path: concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets").into(),
                // There are none, and the browser would ask the server for each.
                meta_check: bevy::asset::AssetMetaCheck::Never,
                ..default()
            }),
        FrameTimeDiagnosticsPlugin::default(),
    ));
    let solo = matches!(mode, GameMode::Solo);
    app.add_plugins((
        NetPlugin { mode, dev },
        input::MousePlugin,
        textures::TexturesPlugin { solo },
        lighting::LightingPlugin,
        render::RenderPlugin,
        effects::EffectsPlugin,
        view::ViewPlugin,
        hud::HudPlugin,
    ));
    app.run();
}
