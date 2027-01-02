//! What the hospital looks like: which material goes where, the lamps, stains,
//! and where on the lightmap each surface is. Shared by the client, which draws
//! it, and the tool that bakes the light (`src/main.rs`).

pub mod decals;
pub mod faces;
pub mod lamps;
pub mod rooms;

pub use decals::{DECALS, Decal, Stain};
pub use faces::{ATLAS, Face, faces};
pub use lamps::{LAMPS, Lamp, LampState};
pub use rooms::{Material, ROOMS, Room};

/// The luminance in cd/m² that full white on the lightmap stands for.
pub const LIGHTMAP_WHITE: f32 = 60.0;
