//! Prepares what is in `assets/`. Run with `cargo run -p scenery --features tools -- COMMAND`.

mod bake;
mod paint;
mod pictures;

use std::path::{Path, PathBuf};
use std::time::Instant;

const USAGE: &str = "commands:
  import   shrink the files from tools/fetch_assets.py into assets/
  paint    draw the stains
  bake     calculate the light; needed after every change to the map or lamps
  draft    the same, quickly and with more noise
  all      everything above";

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let (originals, assets): (PathBuf, PathBuf) = (root.join("target/originals"), root.join("assets"));
    let command = std::env::args().nth(1).unwrap_or_default();
    let start = Instant::now();
    match command.as_str() {
        "import" => pictures::import(&originals, &assets),
        "paint" => paint::stains(&originals, &assets),
        "bake" => bake::bake(&assets, false),
        "draft" => bake::bake(&assets, true),
        "all" => {
            pictures::import(&originals, &assets);
            paint::stains(&originals, &assets);
            bake::bake(&assets, false);
        }
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
    println!("{command} took {:.1} s", start.elapsed().as_secs_f32());
}
