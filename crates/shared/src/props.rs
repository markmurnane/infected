//! Furniture that is in the way. Purely decorative things are up to the client.

use crate::map::{MapBox, Surface};
use bevy::prelude::*;
use core::f32::consts::FRAC_PI_2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PropKind {
    Bed,
    Desk,
    Rack,
    Trolley,
    StorageCart,
    Cabinet,
    OperatingTable,
    /// The wall of drawers in the morgue.
    Drawers,
    /// Three chairs side by side.
    Chairs,
    Wheelchair,
}

impl PropKind {
    /// Width, height and depth of what players and zombies bump into.
    pub fn size(self) -> Vec3 {
        let [x, y, z] = match self {
            Self::Bed => [0.92, 0.62, 2.0],
            Self::Desk => [2.0, 0.79, 0.92],
            Self::Rack => [0.92, 1.9, 0.6],
            Self::Trolley => [1.27, 0.96, 0.75],
            Self::StorageCart => [1.6, 1.38, 1.1],
            Self::Cabinet => [1.19, 1.18, 0.56],
            Self::OperatingTable => [0.7, 0.92, 2.0],
            Self::Drawers => [3.4, 2.2, 0.9],
            Self::Chairs => [1.8, 0.85, 0.66],
            Self::Wheelchair => [0.82, 0.9, 0.95],
        };
        Vec3::new(x, y, z)
    }
}

/// Stands on the ground. Facing 0 is towards +Z, and each step is a quarter
/// turn to the left as seen from above.
#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub kind: PropKind,
    pub at: Vec3,
    facing: u8,
}

impl Prop {
    pub fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.facing as f32 * FRAC_PI_2)
    }

    pub fn solid(&self) -> MapBox {
        let mut size = self.kind.size();
        if self.facing % 2 == 1 {
            size = Vec3::new(size.z, size.y, size.x);
        }
        MapBox { center: self.at + Vec3::Y * (size.y / 2.0), size, surface: Surface::Prop }
    }
}

const fn prop(kind: PropKind, x: f32, z: f32, facing: u8) -> Prop {
    Prop { kind, at: Vec3::new(x, 0.0, z), facing }
}

pub const PROPS: [Prop; 43] = {
    use PropKind::*;
    [
        // Ward: beds along both walls, and a nurse's desk to run around.
        prop(Bed, -14.9, -6.95, 0),
        prop(Bed, -9.5, -6.95, 0),
        prop(Bed, -4.6, -6.95, 0),
        prop(Bed, -2.0, -6.95, 0),
        prop(Bed, -14.9, 6.95, 2),
        prop(Bed, -12.3, 6.95, 2),
        prop(Bed, -9.7, 6.95, 2),
        prop(Bed, -7.6, 6.95, 2),
        prop(Bed, -2.0, 6.95, 2),
        prop(Desk, -7.6, -0.9, 2),
        prop(Rack, -15.68, -3.6, 1),
        prop(Cabinet, -15.7, 3.4, 1),
        prop(Trolley, -13.2, 1.9, 0),
        prop(Wheelchair, -2.6, 2.9, 3),
        // Corridor.
        prop(Bed, 13.2, -1.08, 1),
        // Pharmacy.
        prop(Rack, 1.2, -7.68, 0),
        prop(Rack, 6.7, -7.68, 0),
        prop(Rack, 2.6, -4.9, 1),
        prop(Rack, 2.6, -5.83, 1),
        prop(Desk, 1.35, -2.4, 0),
        prop(StorageCart, 6.7, -2.5, 0),
        // Operating theatre.
        prop(OperatingTable, 13.0, -5.0, 1),
        prop(Trolley, 10.8, -5.9, 0),
        prop(Trolley, 15.4, -3.7, 1),
        prop(Cabinet, 8.2, -6.9, 1),
        prop(Rack, 10.3, -7.68, 0),
        prop(Rack, 17.0, -7.68, 0),
        // Waiting area.
        prop(Chairs, 20.4, -7.6, 0),
        prop(Chairs, 22.6, -7.6, 0),
        prop(Chairs, 23.6, -4.6, 3),
        prop(Cabinet, 18.8, -4.6, 1),
        prop(Wheelchair, 21.0, -3.4, 1),
        // Reception.
        prop(Desk, 8.0, 4.6, 2),
        prop(Desk, 6.52, 5.6, 3),
        prop(Chairs, 0.63, 5.0, 1),
        prop(Chairs, 2.2, 7.6, 2),
        prop(Chairs, 4.5, 7.6, 2),
        prop(Cabinet, 13.6, 3.2, 3),
        // Morgue.
        prop(OperatingTable, 17.2, 5.6, 0),
        prop(OperatingTable, 20.9, 5.4, 0),
        prop(Drawers, 23.5, 6.2, 3),
        prop(Trolley, 14.65, 3.0, 1),
        prop(Rack, 15.2, 7.68, 2),
    ]
};
