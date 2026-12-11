//! Which minimap colour a map field gets, from the names and flags of the items on it.
//!
//! The repo carries no client files, so there is no per-item minimap colour to read.
//! The colours below follow the client's automap by terrain kind: grass green, water
//! blue, sand tan, walls red, trees dark green, stairs yellow.

/// One palette entry. The discriminant is the PNG palette index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Shade {
    /// No ground on this field: transparent.
    Nothing = 0,
    Grass,
    Jungle,
    Water,
    Swamp,
    Sand,
    Dirt,
    Rock,
    Mountain,
    Earth,
    Snow,
    Lava,
    Tar,
    Road,
    StoneFloor,
    WoodFloor,
    Roof,
    Wall,
    Tree,
    Stairs,
}

impl Shade {
    pub const ALL: [Self; 20] = [
        Self::Nothing,
        Self::Grass,
        Self::Jungle,
        Self::Water,
        Self::Swamp,
        Self::Sand,
        Self::Dirt,
        Self::Rock,
        Self::Mountain,
        Self::Earth,
        Self::Snow,
        Self::Lava,
        Self::Tar,
        Self::Road,
        Self::StoneFloor,
        Self::WoodFloor,
        Self::Roof,
        Self::Wall,
        Self::Tree,
        Self::Stairs,
    ];

    /// Red, green, blue.
    pub const fn rgb(self) -> [u8; 3] {
        match self {
            Self::Nothing => [0, 0, 0],
            Self::Grass => [0, 153, 0],
            Self::Jungle => [0, 120, 40],
            Self::Water => [51, 102, 204],
            Self::Swamp => [70, 130, 110],
            Self::Sand => [230, 200, 140],
            Self::Dirt => [153, 102, 51],
            Self::Rock => [120, 110, 100],
            Self::Mountain => [85, 85, 85],
            Self::Earth => [58, 46, 36],
            Self::Snow => [235, 240, 245],
            Self::Lava => [255, 102, 0],
            Self::Tar => [40, 36, 48],
            Self::Road => [170, 170, 170],
            Self::StoneFloor => [140, 140, 150],
            Self::WoodFloor => [176, 128, 80],
            Self::Roof => [150, 70, 60],
            Self::Wall => [204, 40, 30],
            Self::Tree => [0, 90, 0],
            Self::Stairs => [255, 230, 0],
        }
    }
}

/// What the renderer knows about one item lying on a field.
#[derive(Debug, Clone, Copy)]
pub struct Thing<'a> {
    pub name: &'a str,
    pub ground: bool,
    pub blocks: bool,
    pub changes_floor: bool,
}

const FLOOR_CHANGERS: [&str; 9] = [
    "stairs",
    "ladder",
    "ramp",
    "hole",
    "trapdoor",
    "pitfall",
    "rope spot",
    "sewer grate",
    "loose",
];
const PLANTS: [&str; 10] = [
    "tree", "bush", "shrub", "palm", "cactus", "plant", "bamboo", "fern", "willow", "liana",
];
const STONES: [&str; 5] = ["mountain", "rock", "stone", "stalagmite", "boulder"];

fn has_any(name: &str, words: &[&str]) -> bool {
    words.iter().any(|w| name.contains(w))
}

/// Whole words only, so a "rampart" is not a "ramp". A plural "s" is allowed.
fn has_word(name: &str, words: &[&str]) -> bool {
    words.iter().any(|w| {
        if w.contains(' ') {
            return name.contains(w);
        }
        name.split_whitespace()
            .any(|part| part == *w || part.strip_suffix('s') == Some(*w))
    })
}

/// The colour of the ground itself.
pub fn ground_shade(name: &str) -> Shade {
    let n = name.trim();
    if has_word(n, &FLOOR_CHANGERS) {
        Shade::Stairs
    } else if n.contains("jungle") {
        Shade::Jungle
    } else if n.contains("grass roof") || n.contains("roof") || n == "sail" {
        Shade::Roof
    } else if n.contains("grass") || n == "flowers" {
        Shade::Grass
    } else if n.contains("water") {
        Shade::Water
    } else if n == "swamp" {
        Shade::Swamp
    } else if n == "earth" || n == "void" {
        // Solid fill between caves.
        Shade::Earth
    } else if n.contains("wall") || n == "mountain" {
        Shade::Mountain
    } else if n.contains("sand") {
        Shade::Sand
    } else if n == "snow" || n.contains("ice") || n.contains("white") {
        Shade::Snow
    } else if n == "lava" {
        Shade::Lava
    } else if n == "tar" {
        Shade::Tar
    } else if n.contains("pavement") || n == "road" || n == "gravel" {
        Shade::Road
    } else if n.contains("wooden") || n.contains("board") || n.contains("bridge") {
        Shade::WoodFloor
    } else if n.contains("rock") {
        Shade::Rock
    } else if n.contains("dirt") || n.contains("earth") || n.contains("soil") || n.contains("mud") {
        Shade::Dirt
    } else {
        // Stone, marble, tiled and ornamented floors, carvings, grilles.
        Shade::StoneFloor
    }
}

/// The colour of a field: stairs win, then whatever blocks the way, then the ground.
/// `things` is the field's stack in map order.
pub fn field_shade(things: &[Thing<'_>]) -> Shade {
    let Some(ground) = things.iter().find(|t| t.ground) else {
        return Shade::Nothing;
    };
    if things
        .iter()
        .any(|t| t.changes_floor || (!t.ground && has_word(t.name, &FLOOR_CHANGERS[..8])))
    {
        return Shade::Stairs;
    }
    let below = ground_shade(ground.name);
    for t in things.iter().filter(|t| !t.ground && t.blocks) {
        if has_any(t.name, &PLANTS) {
            return Shade::Tree;
        }
        if has_any(t.name, &STONES) && !t.name.contains("wall") {
            return Shade::Mountain;
        }
        if t.name.contains("wall")
            || t.name.contains("fence")
            || t.name.contains("door")
            || t.name.contains("window")
            || t.name.contains("pillar")
            || t.name.contains("archway")
            || t.name.contains("rampart")
        {
            return Shade::Wall;
        }
    }
    below
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ground(name: &str) -> Thing<'_> {
        Thing {
            name,
            ground: true,
            blocks: false,
            changes_floor: false,
        }
    }

    fn blocker(name: &str) -> Thing<'_> {
        Thing {
            name,
            ground: false,
            blocks: true,
            changes_floor: false,
        }
    }

    #[test]
    fn grounds_get_the_colour_of_their_terrain() {
        assert_eq!(ground_shade("grass"), Shade::Grass);
        assert_eq!(ground_shade("jungle grass "), Shade::Jungle);
        assert_eq!(ground_shade("dried grass roof"), Shade::Roof);
        assert_eq!(ground_shade("shallow water"), Shade::Water);
        assert_eq!(ground_shade("sandstone floor"), Shade::Sand);
        assert_eq!(ground_shade("cobbled pavement"), Shade::Road);
        assert_eq!(ground_shade("rock soil"), Shade::Rock);
        assert_eq!(ground_shade("dirt wall"), Shade::Mountain);
        assert_eq!(ground_shade("earth"), Shade::Earth);
        assert_eq!(ground_shade("white marble floor"), Shade::Snow);
        assert_eq!(ground_shade("ornamented floor"), Shade::StoneFloor);
        assert_eq!(ground_shade("stairs"), Shade::Stairs);
    }

    #[test]
    fn stairs_beat_walls_and_walls_beat_the_ground() {
        assert_eq!(field_shade(&[]), Shade::Nothing);
        assert_eq!(field_shade(&[blocker("stone wall")]), Shade::Nothing);
        assert_eq!(field_shade(&[ground("grass")]), Shade::Grass);
        assert_eq!(
            field_shade(&[ground("grass"), blocker("fir tree")]),
            Shade::Tree
        );
        assert_eq!(
            field_shade(&[ground("stone floor"), blocker("stone wall")]),
            Shade::Wall
        );
        assert_eq!(
            field_shade(&[ground("grass"), blocker("big rock")]),
            Shade::Mountain
        );
        let mut ladder = blocker("wooden thing");
        ladder.blocks = false;
        ladder.changes_floor = true;
        assert_eq!(
            field_shade(&[ground("stone floor"), blocker("stone wall"), ladder]),
            Shade::Stairs
        );
        assert_eq!(
            field_shade(&[ground("sandstone floor"), blocker("rampart")]),
            Shade::Wall
        );
        // A table blocks the way but is furniture, not terrain.
        assert_eq!(
            field_shade(&[ground("wooden floor"), blocker("table")]),
            Shade::WoodFloor
        );
    }

    #[test]
    fn palette_indexes_match_the_order_of_all() {
        for (i, s) in Shade::ALL.iter().enumerate() {
            assert_eq!(*s as usize, i);
        }
    }
}
