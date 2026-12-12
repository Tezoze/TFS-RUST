//! The fields a house holds: its own tiles and the hooked walls next to them.
//!
//! Corpus: `houses.c` `CleanHouse` (752-765) cleans every field of the house plus each
//! `HOOKSOUTH` wall with a house field south of it (south-west, south or south-east) and
//! each `HOOKEAST` wall with one east of it (north-east, east or south-east).
//! `CleanHouseField` (`houses.c:1203-1216`) gives such a wall to one house, and
//! `map.c` `PatchSector` (1763-1767, 1805-1809) loads it only from the house save.

use tfs_rust_common::Position;

use crate::game_world::GameWorld;
use crate::tile::Tile;
use crate::tile::flags::{HOOKEAST, HOOKSOUTH};

/// `GetHouseID`: the house of the field at `(x, y, z)`, 0 for none or off the map.
fn house_id_at(world: &GameWorld, x: i32, y: i32, z: u8) -> u32 {
    let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
        return 0;
    };
    match world.map.get_tile(Position { x, y, z }) {
        Some(Tile::House(h)) => h.house_id,
        _ => 0,
    }
}

fn hook_flags(world: &GameWorld, pos: Position) -> u32 {
    world
        .map
        .get_tile(pos)
        .map_or(0, |t| t.body().flags & (HOOKSOUTH | HOOKEAST))
}

/// The house fields a hook on `pos` hangs into, in `CleanHouseField` order: south, then
/// south-west and south-east for `HOOKSOUTH`; east, then north-east and south-east for
/// `HOOKEAST`.
fn hooked_house_ids(world: &GameWorld, pos: Position) -> impl Iterator<Item = u32> + '_ {
    let flags = hook_flags(world, pos);
    let (x, y, z) = (i32::from(pos.x), i32::from(pos.y), pos.z);
    let south = (flags & HOOKSOUTH != 0).then_some([(x, y + 1), (x - 1, y + 1), (x + 1, y + 1)]);
    let east = (flags & HOOKEAST != 0).then_some([(x + 1, y), (x + 1, y - 1), (x + 1, y + 1)]);
    south
        .into_iter()
        .flatten()
        .chain(east.into_iter().flatten())
        .map(move |(nx, ny)| house_id_at(world, nx, ny, z))
}

/// `CleanHouseField` (`houses.c:1203-1216`): the house whose save holds `pos`. A house
/// field belongs to its house; a hooked wall to the first house its hook hangs into.
pub(crate) fn house_field_owner(world: &GameWorld, pos: Position) -> Option<u32> {
    let own = house_id_at(world, i32::from(pos.x), i32::from(pos.y), pos.z);
    if own != 0 {
        return Some(own);
    }
    hooked_house_ids(world, pos).find(|&id| id != 0)
}

/// Walls next to the house's tiles that a hook could hang into it from: north of a
/// tile (x-1..x+1) for `HOOKSOUTH`, west of it (y-1..y+1) for `HOOKEAST`.
fn hook_candidates(tiles: &[Position]) -> impl Iterator<Item = Position> + '_ {
    tiles.iter().flat_map(|p| {
        let (x, y) = (i32::from(p.x), i32::from(p.y));
        let north = [(x - 1, y - 1), (x, y - 1), (x + 1, y - 1)];
        let west = [(x - 1, y), (x - 1, y + 1)];
        north.into_iter().chain(west).filter_map(move |(nx, ny)| {
            Some(Position {
                x: u16::try_from(nx).ok()?,
                y: u16::try_from(ny).ok()?,
                z: p.z,
            })
        })
    })
}

/// `CleanHouse` (`houses.c:758-765`): the house's fields and every hooked wall that hangs
/// into one of them, field by field in the corpus order (floor, then x, then y).
pub(crate) fn house_clean_fields(world: &GameWorld, house_id: u32) -> Vec<Position> {
    let Some(rec) = world.houses.records.get(&house_id) else {
        return Vec::new();
    };
    let mut fields: Vec<Position> = rec
        .tiles
        .iter()
        .copied()
        .chain(
            hook_candidates(&rec.tiles)
                .filter(|&pos| hooked_house_ids(world, pos).any(|id| id == house_id)),
        )
        .collect();
    fields.sort_unstable_by_key(|p| (p.z, p.x, p.y));
    fields.dedup();
    fields
}

/// The fields a house save holds: its tiles in stored order, then the hooked walls
/// outside any house that [`house_field_owner`] gives to it.
pub(crate) fn house_saved_fields(world: &GameWorld, house_id: u32) -> Vec<Position> {
    let Some(rec) = world.houses.records.get(&house_id) else {
        return Vec::new();
    };
    let mut hooks: Vec<Position> = hook_candidates(&rec.tiles)
        .filter(|&pos| {
            house_id_at(world, i32::from(pos.x), i32::from(pos.y), pos.z) == 0
                && house_field_owner(world, pos) == Some(house_id)
        })
        .collect();
    hooks.sort_unstable_by_key(|p| (p.z, p.x, p.y));
    hooks.dedup();
    rec.tiles.iter().copied().chain(hooks).collect()
}

#[cfg(test)]
#[path = "fields_tests.rs"]
mod tests;
