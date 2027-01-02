use bevy::math::{Rect, Vec2, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Material {
    CheckeredTiles,
    WornTiles,
    Concrete,
    /// Peeling green paint.
    Paint,
    Plaster,
    /// With bricks showing through.
    BrokenPlaster,
    WhiteTiles,
    CeilingPlaster,
    Ground,
    /// The side of the walls nobody gets to see.
    Outside,
}

impl Material {
    pub const ALL: [Self; 10] = [
        Self::CheckeredTiles,
        Self::WornTiles,
        Self::Concrete,
        Self::Paint,
        Self::Plaster,
        Self::BrokenPlaster,
        Self::WhiteTiles,
        Self::CeilingPlaster,
        Self::Ground,
        Self::Outside,
    ];

    /// Name of the texture, and how many metres it covers.
    pub fn texture(self) -> (&'static str, f32) {
        match self {
            Self::CheckeredTiles => ("floor_tiles_06", 2.4),
            Self::WornTiles => ("worn_tile_floor", 2.0),
            Self::Concrete | Self::Outside => ("concrete_floor_damaged_01", 3.0),
            Self::Paint => ("blue_plaster_weathered", 2.0),
            Self::Plaster => ("worn_plaster_wall", 3.0),
            Self::BrokenPlaster => ("damaged_plaster", 2.5),
            Self::WhiteTiles => ("long_white_tiles", 1.6),
            Self::CeilingPlaster => ("ceiling_interior", 2.5),
            Self::Ground => ("mud_forest", 3.0),
        }
    }

    /// Roughly the average colour, for light that bounces off it.
    pub fn albedo(self) -> Vec3 {
        let [r, g, b] = match self {
            Self::CheckeredTiles => [0.22, 0.20, 0.18],
            Self::WornTiles => [0.12, 0.12, 0.10],
            Self::Concrete => [0.20, 0.17, 0.14],
            Self::Paint => [0.28, 0.42, 0.37],
            Self::Plaster => [0.40, 0.37, 0.29],
            Self::BrokenPlaster => [0.42, 0.36, 0.30],
            Self::WhiteTiles => [0.60, 0.57, 0.50],
            Self::CeilingPlaster => [0.40, 0.36, 0.33],
            Self::Ground | Self::Outside => [0.05, 0.04, 0.03],
        };
        Vec3::new(r, g, b)
    }
}

/// An area with its own look. Its rectangle on the ground plane, (x, z),
/// reaches exactly to the walls around it.
pub struct Room {
    pub area: Rect,
    pub floor: Material,
    /// The walls up to `split`, and above it.
    pub low: Material,
    pub high: Material,
    pub split: f32,
}

const fn room(
    [x0, x1]: [f32; 2],
    [z0, z1]: [f32; 2],
    floor: Material,
    (low, split, high): (Material, f32, Material),
) -> Room {
    Room { area: Rect { min: Vec2::new(x0, z0), max: Vec2::new(x1, z1) }, floor, low, high, split }
}

const PAINTED: (Material, f32, Material) = (Material::Paint, 1.5, Material::Plaster);
const TILED: (Material, f32, Material) = (Material::WhiteTiles, 2.3, Material::Plaster);

pub const ROOMS: [Room; 7] = [
    // Ward.
    room([-16.0, -0.25], [-8.0, 8.0], Material::CheckeredTiles, PAINTED),
    // Corridor, and the waiting area beside it.
    room([0.25, 24.0], [-1.6, 1.6], Material::CheckeredTiles, PAINTED),
    room([18.5, 24.0], [-8.0, -1.6], Material::CheckeredTiles, PAINTED),
    // Pharmacy.
    room([0.25, 7.6], [-8.0, -1.9], Material::Concrete, (Material::Paint, 1.0, Material::BrokenPlaster)),
    // Operating theatre.
    room([7.9, 18.2], [-8.0, -1.9], Material::WornTiles, TILED),
    // Reception.
    room([0.25, 13.9], [1.9, 8.0], Material::CheckeredTiles, (Material::Paint, 1.5, Material::BrokenPlaster)),
    // Morgue.
    room([14.2, 24.0], [1.9, 8.0], Material::WornTiles, TILED),
];

/// The room a point is in, or else the nearest one.
pub fn nearest_room(at: Vec2) -> &'static Room {
    let gap = |room: &Room| at.distance_squared(at.clamp(room.area.min, room.area.max));
    ROOMS.iter().min_by(|a, b| gap(a).total_cmp(&gap(b))).unwrap()
}
