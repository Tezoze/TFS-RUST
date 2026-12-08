//! Skip 772 map-description bodies so later opcodes in the same payload stay reachable.
//!
//! Encoder: [`crate::map_description::write_map_description_body`] / TVP
//! `ProtocolGame::GetMapDescription` (`protocolgame.cpp` ~589). Client skip-counter:
//! OTClient `getMapDescription` / `getFloorDescription` / `getTileDescription`.
//!
//! 772 item extra byte: `Codec772::write_item_template` / TVP `NetworkMessage::addItem` —
//! `u16` client id, then **one** count/liquid byte iff stackable or splash/fluid. No MARK,
//! no animation phase. Creatures: `0x61`/`0x62` (TVP `AddCreature` ~2051) and rust `0x63`.

use tfs_rust_common::protocol_constants::{
    MAP_MAX_LAYERS, client_viewport_height, client_viewport_width,
};

const CREATURE_UNKNOWN: u16 = 0x61;
const CREATURE_OUTDATED: u16 = 0x62;
const CREATURE_UPTODATE: u16 = 0x63;
const TILE_THING_CAP: u8 = 10;

/// Floors visited by `GetMapDescription` for player z (`protocolgame.cpp` ~594–606).
pub fn map_description_floor_count(player_z: u8) -> i32 {
    let z = i32::from(player_z);
    if z > 7 {
        let startz = z - 2;
        let endz = (MAP_MAX_LAYERS - 1).min(z + 2);
        endz - startz + 1
    } else {
        8
    }
}

/// Skip `GetMapDescription` body (after opcode; after position for `0x64`).
pub fn skip_772_map_description_body(
    buf: &[u8],
    i: &mut usize,
    player_z: u8,
    width: i32,
    height: i32,
    item_has_extra: impl Fn(u16) -> bool,
) -> bool {
    skip_skip_stream(
        buf,
        i,
        map_description_floor_count(player_z),
        width,
        height,
        item_has_extra,
    )
}

/// Skip TVP/rust `MoveUpCreature` body after opcode `0xBE` (`protocolgame.cpp` ~2188–2211).
///
/// Floor bytes are omitted when `player_z < 7`. Next opcode (`0x68` / `0x65`) is left unread.
pub fn skip_772_move_up_floor_body(
    buf: &[u8],
    i: &mut usize,
    player_z: u8,
    item_has_extra: impl Fn(u16) -> bool,
) -> bool {
    let floors = if player_z == 7 {
        6
    } else if player_z > 7 {
        1
    } else {
        0
    };
    skip_skip_stream(
        buf,
        i,
        floors,
        client_viewport_width(),
        client_viewport_height(),
        item_has_extra,
    )
}

/// Skip TVP/rust `MoveDownCreature` body after opcode `0xBF` (`protocolgame.cpp` ~2232–2253).
pub fn skip_772_move_down_floor_body(
    buf: &[u8],
    i: &mut usize,
    player_z: u8,
    item_has_extra: impl Fn(u16) -> bool,
) -> bool {
    let floors = if player_z == 8 {
        3
    } else if (9..14).contains(&player_z) {
        1
    } else {
        0
    };
    skip_skip_stream(
        buf,
        i,
        floors,
        client_viewport_width(),
        client_viewport_height(),
        item_has_extra,
    )
}

/// One tile: things until a skip pair (`u16 >= 0xFF00`), or 10 things with no terminator.
///
/// Decompile `SendMapPoint` (`sending.cc:271-282`) writes at most `MAX_OBJECTS_PER_POINT` (10)
/// objects and does **not** emit a skip pair after them; OTClient `getTileDescription` stops at
/// 10 and leaves the next bytes for the following tile (`skip = 0`).
pub fn skip_772_tile_description(
    buf: &[u8],
    i: &mut usize,
    item_has_extra: impl Fn(u16) -> bool,
) -> Option<i32> {
    skip_tile_description(buf, i, &item_has_extra)
}

/// One map object: creature `0x61`/`0x62`/`0x63` or a 772 item template.
pub fn skip_772_thing(buf: &[u8], i: &mut usize, item_has_extra: impl Fn(u16) -> bool) -> bool {
    skip_thing(buf, i, &item_has_extra)
}

fn skip_skip_stream(
    buf: &[u8],
    i: &mut usize,
    floors: i32,
    width: i32,
    height: i32,
    item_has_extra: impl Fn(u16) -> bool,
) -> bool {
    if floors < 0 || width <= 0 || height <= 0 {
        return floors == 0;
    }
    if floors == 0 {
        return true;
    }
    let tiles = i64::from(floors) * i64::from(width) * i64::from(height);
    let mut skip = 0i32;
    for _ in 0..tiles {
        if skip == 0 {
            match skip_tile_description(buf, i, &item_has_extra) {
                Some(n) => skip = n,
                None => return false,
            }
        } else {
            skip -= 1;
        }
    }
    true
}

fn skip_tile_description(
    buf: &[u8],
    i: &mut usize,
    item_has_extra: &impl Fn(u16) -> bool,
) -> Option<i32> {
    let mut nthings = 0u8;
    loop {
        let peek = peek_u16(buf, *i)?;
        if peek >= 0xFF00 {
            *i += 2;
            return Some(i32::from(peek as u8));
        }
        if nthings >= TILE_THING_CAP {
            // Full tile, no `0xFF00` — next u16 is the next tile (`SendMapPoint`).
            return Some(0);
        }
        if !skip_thing(buf, i, item_has_extra) {
            return None;
        }
        nthings += 1;
    }
}

fn skip_thing(buf: &[u8], i: &mut usize, item_has_extra: &impl Fn(u16) -> bool) -> bool {
    let Some(id) = peek_u16(buf, *i) else {
        return false;
    };
    match id {
        CREATURE_UNKNOWN | CREATURE_OUTDATED | CREATURE_UPTODATE => skip_creature(buf, i, id),
        _ => {
            *i += 2;
            if item_has_extra(id) {
                if *i >= buf.len() {
                    return false;
                }
                *i += 1;
            }
            true
        }
    }
}

fn skip_creature(buf: &[u8], i: &mut usize, kind: u16) -> bool {
    *i += 2;
    match kind {
        CREATURE_UPTODATE => take(buf, i, 4 + 1), // id + direction
        CREATURE_OUTDATED => take(buf, i, 4) && skip_creature_tail(buf, i),
        CREATURE_UNKNOWN => {
            take(buf, i, 4 + 4) && skip_string(buf, i) && skip_creature_tail(buf, i)
        }
        _ => false,
    }
}

fn skip_creature_tail(buf: &[u8], i: &mut usize) -> bool {
    // health, direction, outfit, light(2), speed(2), skull, party
    if !take(buf, i, 2) {
        return false;
    }
    if !skip_outfit(buf, i) {
        return false;
    }
    take(buf, i, 1 + 1 + 2 + 1 + 1)
}

fn skip_outfit(buf: &[u8], i: &mut usize) -> bool {
    let Some(look_type) = read_u16(buf, i) else {
        return false;
    };
    if look_type != 0 {
        take(buf, i, 4)
    } else {
        take(buf, i, 2)
    }
}

fn skip_string(buf: &[u8], i: &mut usize) -> bool {
    let Some(len) = read_u16(buf, i) else {
        return false;
    };
    take(buf, i, usize::from(len))
}

fn peek_u16(buf: &[u8], i: usize) -> Option<u16> {
    let b = buf.get(i..i + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_u16(buf: &[u8], i: &mut usize) -> Option<u16> {
    let v = peek_u16(buf, *i)?;
    *i += 2;
    Some(v)
}

fn take(buf: &[u8], i: &mut usize, n: usize) -> bool {
    if buf.len().saturating_sub(*i) < n {
        return false;
    }
    *i += n;
    true
}

#[cfg(test)]
#[path = "map_skip_tests.rs"]
mod tests;
