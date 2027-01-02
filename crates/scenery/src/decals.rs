//! Stains on floors, walls and ceilings.

use bevy::math::{Vec2, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stain {
    BloodPool,
    BloodSplash,
    /// Something bleeding was dragged along here.
    BloodTrail,
    Hand,
    /// Running down a wall.
    Leak(u8),
    Damp,
    Puddle,
}

impl Stain {
    pub const ALL: [Self; 9] = [
        Self::BloodPool,
        Self::BloodSplash,
        Self::BloodTrail,
        Self::Hand,
        Self::Leak(0),
        Self::Leak(1),
        Self::Leak(2),
        Self::Damp,
        Self::Puddle,
    ];

    pub fn file(self) -> &'static str {
        match self {
            Self::BloodPool => "blood_pool",
            Self::BloodSplash => "blood_splash",
            Self::BloodTrail => "blood_trail",
            Self::Hand => "hand",
            Self::Leak(0) => "leak_0",
            Self::Leak(1) => "leak_1",
            Self::Leak(_) => "leak_2",
            Self::Damp => "damp",
            Self::Puddle => "puddle",
        }
    }
}

/// A picture just in front of a surface.
#[derive(Clone, Copy, Debug)]
pub struct Decal {
    pub stain: Stain,
    pub at: Vec3,
    /// Out of the surface.
    pub normal: Vec3,
    pub size: Vec2,
    /// Turned to the left by this many radians.
    pub turn: f32,
}

const fn floor(stain: Stain, x: f32, z: f32, w: f32, h: f32, turn: f32) -> Decal {
    Decal { stain, at: Vec3::new(x, 0.0, z), normal: Vec3::Y, size: Vec2::new(w, h), turn }
}

const fn ceiling(x: f32, z: f32, size: f32, turn: f32) -> Decal {
    let at = Vec3::new(x, shared::map::WALL_HEIGHT, z);
    Decal { stain: Stain::Damp, at, normal: Vec3::NEG_Y, size: Vec2::splat(size), turn }
}

const fn wall(stain: Stain, at: [f32; 3], normal: Vec3, w: f32, h: f32) -> Decal {
    Decal { stain, at: Vec3::new(at[0], at[1], at[2]), normal, size: Vec2::new(w, h), turn: 0.0 }
}

pub const DECALS: [Decal; 49] = {
    use Stain::*;
    const N: Vec3 = Vec3::Z;
    const S: Vec3 = Vec3::NEG_Z;
    const W: Vec3 = Vec3::X;
    const E: Vec3 = Vec3::NEG_X;
    [
        // Ward.
        floor(BloodPool, -10.6, -5.4, 1.5, 1.5, 0.4),
        floor(BloodTrail, -8.2, -4.0, 4.2, 1.0, 0.45),
        floor(BloodSplash, -5.6, -2.2, 1.6, 1.6, 2.0),
        floor(BloodPool, -3.4, 5.6, 1.2, 1.2, 1.3),
        floor(BloodSplash, -12.4, 0.4, 1.4, 1.4, 0.0),
        floor(BloodTrail, -2.2, 0.1, 3.6, 0.9, 0.05),
        floor(Puddle, -13.6, -4.9, 2.6, 2.2, 0.3),
        floor(Puddle, -6.0, 2.0, 2.4, 1.8, 1.1),
        wall(BloodSplash, [-9.5, 1.5, -8.0], N, 1.7, 1.7),
        wall(Hand, [-0.25, 1.35, -1.75], E, 0.26, 0.3),
        wall(Hand, [-0.25, 1.2, 1.7], E, 0.26, 0.3),
        wall(Leak(0), [-14.9, 2.3, -8.0], N, 2.0, 2.2),
        wall(Leak(1), [-3.2, 2.3, -8.0], N, 2.2, 2.2),
        wall(Leak(2), [-16.0, 2.3, -3.4], W, 2.2, 2.2),
        wall(Leak(0), [-16.0, 2.3, 5.6], W, 2.4, 2.2),
        wall(Leak(1), [-11.2, 2.3, 8.0], S, 2.4, 2.2),
        wall(Leak(2), [-2.0, 2.3, 8.0], S, 2.2, 2.2),
        wall(Leak(0), [-0.25, 2.3, 5.0], E, 2.4, 2.2),
        ceiling(-13.6, -4.9, 3.4, 0.2),
        ceiling(-6.0, 2.0, 3.0, 1.4),
        ceiling(-3.0, -6.3, 2.6, 2.2),
        // Corridor and waiting area.
        floor(BloodTrail, 6.4, 0.3, 5.5, 1.1, 0.03),
        floor(BloodPool, 9.4, 0.5, 1.3, 1.3, 0.8),
        floor(Puddle, 16.4, 0.2, 2.8, 1.8, 0.0),
        floor(BloodSplash, 20.6, -0.3, 1.8, 1.8, 1.0),
        wall(Hand, [9.1, 1.4, -1.6], N, 0.26, 0.3),
        wall(BloodSplash, [13.4, 1.3, 1.6], S, 1.7, 1.7),
        wall(Leak(1), [14.2, 2.3, -1.6], N, 2.2, 2.2),
        wall(Leak(2), [7.4, 2.3, 1.6], S, 2.4, 2.2),
        wall(Leak(0), [24.0, 2.3, -5.0], E, 2.4, 2.2),
        wall(Leak(1), [18.5, 2.3, -6.0], W, 2.2, 2.2),
        ceiling(16.4, 0.0, 2.8, 0.5),
        floor(BloodPool, 22.5, -5.2, 1.5, 1.5, 2.4),
        // Pharmacy.
        floor(BloodSplash, 4.2, -3.2, 1.5, 1.5, 0.3),
        wall(Leak(2), [0.25, 2.3, -4.6], W, 2.4, 2.2),
        // Operating theatre.
        floor(BloodPool, 13.3, -3.9, 2.0, 2.0, 0.2),
        floor(BloodTrail, 11.6, -3.2, 3.4, 1.0, 0.7),
        floor(BloodSplash, 14.6, -5.9, 1.7, 1.7, 1.9),
        wall(BloodSplash, [15.6, 1.5, -8.0], N, 1.8, 1.8),
        wall(Hand, [11.6, 1.2, -8.0], N, 0.26, 0.3),
        wall(Leak(0), [18.2, 2.3, -5.0], E, 2.4, 2.2),
        ceiling(10.4, -6.2, 2.8, 0.9),
        // Reception.
        floor(BloodTrail, 10.9, 3.0, 3.0, 0.9, 1.5),
        floor(Puddle, 3.0, 4.6, 2.6, 2.2, 0.7),
        wall(Leak(1), [6.6, 2.3, 8.0], S, 2.4, 2.2),
        ceiling(3.0, 4.6, 3.2, 0.1),
        // Morgue.
        floor(BloodPool, 17.9, 6.3, 1.5, 1.5, 0.0),
        floor(BloodTrail, 19.4, 3.1, 4.0, 1.0, 0.1),
        wall(Leak(2), [16.3, 2.3, 8.0], S, 2.4, 2.2),
    ]
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faces;

    #[test]
    fn every_stain_is_on_a_surface() {
        let faces = faces();
        for decal in DECALS {
            let on = faces.iter().any(|face| {
                let at = face.locate(decal.at);
                face.normal().dot(decal.normal) > 0.99
                    && (decal.at - face.corner).dot(decal.normal).abs() < 1e-3
                    && at.cmpge(Vec2::ZERO).all()
                    && at.cmple(Vec2::ONE).all()
            });
            assert!(on, "{decal:?} floats in the air");
        }
    }
}
