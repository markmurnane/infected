use bevy::math::{Vec2, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LampState {
    /// Its light is baked.
    On,
    /// Its light is not, because it changes.
    Flickering,
    Broken,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LampKind {
    /// A caged tube on the ceiling.
    Tube,
    /// The one over the operating table.
    Surgical,
    /// A small red light on a wall.
    Emergency,
}

/// A flat rectangle that gives off light to one side.
#[derive(Clone, Copy, Debug)]
pub struct Lamp {
    pub kind: LampKind,
    pub state: LampState,
    /// The middle of what glows.
    pub at: Vec3,
    /// Which way the light goes.
    pub towards: Vec3,
    /// Width and depth of what glows.
    pub size: Vec2,
    pub color: Vec3,
    pub lumens: f32,
}

const SICKLY: Vec3 = Vec3::new(0.95, 1.0, 0.80);
const WARM: Vec3 = Vec3::new(1.0, 0.80, 0.52);
const COLD: Vec3 = Vec3::new(0.78, 0.92, 1.0);
const RED: Vec3 = Vec3::new(1.0, 0.07, 0.03);

const fn tube(x: f32, z: f32, state: LampState, color: Vec3, lumens: f32) -> Lamp {
    Lamp {
        kind: LampKind::Tube,
        state,
        at: Vec3::new(x, 2.68, z),
        towards: Vec3::NEG_Y,
        size: Vec2::new(1.0, 0.16),
        color,
        lumens,
    }
}

const fn emergency(at: Vec3, towards: Vec3) -> Lamp {
    Lamp {
        kind: LampKind::Emergency,
        state: LampState::On,
        at,
        towards,
        size: Vec2::new(0.3, 0.14),
        color: RED,
        lumens: 420.0,
    }
}

pub const LAMPS: [Lamp; 15] = {
    use LampState::*;
    [
        // Ward.
        tube(-7.6, -0.9, On, SICKLY, 1300.0),
        tube(-13.2, 4.6, On, SICKLY, 500.0),
        tube(-2.4, -5.0, Flickering, SICKLY, 1000.0),
        tube(-13.2, -5.0, Broken, SICKLY, 0.0),
        tube(-2.4, 4.6, Broken, SICKLY, 0.0),
        emergency(Vec3::new(-0.27, 2.75, 0.0), Vec3::NEG_X),
        // Corridor and waiting area.
        tube(3.9, 0.0, Flickering, SICKLY, 1100.0),
        tube(10.4, 0.0, On, SICKLY, 1000.0),
        tube(16.5, 0.0, Broken, SICKLY, 0.0),
        emergency(Vec3::new(23.98, 2.6, -3.0), Vec3::NEG_X),
        // Pharmacy.
        tube(4.9, -5.0, On, WARM, 750.0),
        // Operating theatre.
        Lamp {
            kind: LampKind::Surgical,
            state: On,
            at: Vec3::new(13.0, 2.06, -5.0),
            towards: Vec3::NEG_Y,
            size: Vec2::new(0.4, 0.4),
            color: COLD,
            lumens: 2600.0,
        },
        // Reception.
        tube(9.0, 5.2, On, WARM, 950.0),
        tube(3.2, 5.0, Broken, WARM, 0.0),
        // Morgue.
        tube(19.0, 4.6, On, COLD, 1000.0),
    ]
};
