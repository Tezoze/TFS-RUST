//! Tile traversal checks for walking — `Tile::queryAdd`, `queryDestination`, elevation climb.
//!
//! - `Tile::queryAdd` monster/player/NPC arms — `tile.cpp` (~484–628).
//! - `Tile::queryDestination` — `tile.cpp` (~735–830).
//! - `GoExec` elevation climb — `cract.cc` (~415–431); TFS pack shape `game.cpp` (~804–834).
//! - `GetHeight` / `JumpPossible` — `info.cc` (~689, ~702).

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::ZoneType;
use tfs_rust_content::items::ItemDatabase;

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::map::Map;
use crate::player_flags::{PLAYER_FLAG_CAN_EDIT_HOUSES, PLAYER_FLAG_IGNORE_PROTECTION_ZONE};
use crate::return_value::ReturnValue;
use crate::tile::flags as tilestate;

use super::{
    FLAG_IGNOREBLOCKCREATURE, FLAG_IGNOREBLOCKITEM, FLAG_IGNOREFIELDDAMAGE, FLAG_NOLIMIT,
    FLAG_PATHFINDING,
};

/// 772 `GetHeight >= 24` climb gate (`cract.cc:421,426`, `info.cc:689`).
const CLIMB_ELEVATION: i32 = 24;

/// A ground without a terrain cost (`Waypoints` 0) that is not solid itself.
///
/// Monsters and NPCs treat it as 772 Unpass. No 7.72 type is like this: there every
/// ground without a cost is solid.
fn ground_is_cleared_zero_waypoint_bank(world: &GameWorld, ground: Option<u16>) -> bool {
    let Some(ground_id) = ground else {
        return false;
    };
    let Some(t) = world.items_db.items.get(&ItemTypeId(ground_id)) else {
        return false;
    };
    t.is_terrain_bank() && t.waypoints_raw() == 0 && !t.block_solid()
}

/// 772 `GetHeight` (`info.cc:689`) — sums the `ELEVATION` attribute of every `HEIGHT`-flagged
/// object on the tile stack. Used by the `CheckMapDestination` floor-change gate (P5/C1)
/// and `GoExec` climb (`cract.cc:421`).
pub(crate) fn tile_elevation_sum(
    body: &crate::tile::TileBody,
    items_db: &ItemDatabase,
    items: &slotmap::SlotMap<crate::ids::ItemId, crate::item::Item>,
) -> i32 {
    let mut sum = 0i32;
    if let Some(gid) = body.ground
        && items_db.items.get(&gid).is_some_and(|t| t.has_height())
    {
        sum += items_db.items.get(&gid).map_or(0, |t| t.elevation());
    }
    for &item_id in body.down_items() {
        if let Some(item) = items.get(item_id)
            && let Some(it) = items_db.items.get(&item.item_type)
            && it.has_height()
        {
            sum += it.elevation();
        }
    }
    for &item_id in body.top_items() {
        if let Some(item) = items.get(item_id)
            && let Some(it) = items_db.items.get(&item.item_type)
            && it.has_height()
        {
            sum += it.elevation();
        }
    }
    sum
}

/// 772 `CoordinateFlag(BANK)` — terrain bank on the tile (`info.cc` / `is_terrain_bank`).
fn tile_has_bank(world: &GameWorld, body: &crate::tile::TileBody) -> bool {
    body.ground
        .and_then(|gid| world.items_db.items.get(&gid))
        .is_some_and(|t| t.is_terrain_bank())
}

/// 772 `CoordinateFlag(UNPASS)` — solid item, `BLOCKSOLID` tile flag, or a creature
/// (`objects.srv` TypeID 99 `{Container,Unpass}`).
pub(crate) fn tile_has_unpass(world: &GameWorld, body: &crate::tile::TileBody) -> bool {
    if (body.flags & tilestate::BLOCKSOLID) != 0 {
        return true;
    }
    if !body.creatures().is_empty() {
        return true;
    }
    if let Some(gid) = body.ground
        && world.items_db.is_unpassable(gid)
    {
        return true;
    }
    body.down_items()
        .iter()
        .chain(body.top_items().iter())
        .any(|&iid| {
            world
                .items
                .get(iid)
                .is_some_and(|it| world.items_db.is_unpassable(it.item_type))
        })
}

/// 772 `!CoordinateFlag(BANK) && !CoordinateFlag(UNPASS)` — air/hole for `GoExec` climb
/// (`cract.cc:422-428`). Missing tiles are air (both flags false). BANK-less UNPASS
/// is not climb-through.
fn tile_is_climb_air(world: &GameWorld, pos: Position) -> bool {
    let Some(tile) = world.map.get_tile(pos) else {
        return true;
    };
    let body = tile.body();
    !tile_has_bank(world, body) && !tile_has_unpass(world, body)
}

pub(crate) fn tile_get_height(world: &GameWorld, pos: Position) -> i32 {
    world.map.get_tile(pos).map_or(0, |t| {
        tile_elevation_sum(t.body(), world.items_db.as_ref(), &world.items)
    })
}

/// 772 `GoExec` elevation climb (`cract.cc` ~415-431).
///
/// Called only after `MovePossible(flat dest, Execute=true, Jump=false)` failed, for a
/// non-diagonal player step. Climb dest uses `Jump=true` → `JumpPossible` (`info.cc:702`)
/// via [`GameWorld::player_move_possible_push`], not TFS `FLAG_IGNOREBLOCKITEM`.
///
/// Floor bounds are corpus `DestZ > 0` / `DestZ < 15` (not TFS surface/underground 7/8).
pub(crate) fn try_player_elevation_climb(
    world: &GameWorld,
    cid: CreatureId,
    origin: Position,
    flat_dest: Position,
) -> Result<Option<Position>, ReturnValue> {
    // Up: DestZ > 0 && GetHeight(Orig) >= 24 && !BANK && !UNPASS on (OrigX,OrigY,OrigZ-1)
    //     && MovePossible(DestX, DestY, DestZ-1, Execute=true, Jump=true)
    if flat_dest.z > 0 && tile_get_height(world, origin) >= CLIMB_ELEVATION {
        let air = Position {
            x: origin.x,
            y: origin.y,
            z: origin.z - 1,
        };
        if tile_is_climb_air(world, air) {
            let climb_dest = Position {
                x: flat_dest.x,
                y: flat_dest.y,
                z: flat_dest.z - 1,
            };
            match world.player_move_possible_push(cid, climb_dest, origin, true) {
                Ok(true) => return Ok(Some(climb_dest)),
                Ok(false) => {}
                Err(e) => return Err(e),
            }
        }
    }

    // Down: DestZ < 15 && GetHeight(DestX, DestY, DestZ+1) >= 24
    //       && !BANK && !UNPASS on the flat dest && MovePossible(..., DestZ+1, true, true)
    if flat_dest.z < 15 {
        let below = Position {
            x: flat_dest.x,
            y: flat_dest.y,
            z: flat_dest.z + 1,
        };
        if tile_get_height(world, below) >= CLIMB_ELEVATION && tile_is_climb_air(world, flat_dest) {
            match world.player_move_possible_push(cid, below, origin, true) {
                Ok(true) => return Ok(Some(below)),
                Ok(false) => {}
                Err(e) => return Err(e),
            }
        }
    }

    Ok(None)
}

/// TFS `Tile::queryDestination` — flag-based floor change after creature has landed on a tile.
/// Called in a while-loop by `internalMoveCreature(Creature&, Tile&, flags)`.
/// C++ ref: src/tile.cpp:735-830
pub(crate) fn query_destination(
    map: &Map,
    tile_pos: Position,
    tile_flags: u32,
) -> Option<(Position, u32)> {
    if tile_flags & tilestate::FLOORCHANGE_DOWN != 0 {
        // C++ ref: src/tile.cpp:740-784
        let mut dx = tile_pos.x;
        let mut dy = tile_pos.y;
        let dz = tile_pos.z.wrapping_add(1);

        // Check south-alt first
        if let Some(south_down) = map.get_tile(Position {
            x: dx,
            y: dy.wrapping_sub(1),
            z: dz,
        }) && south_down.body().flags & tilestate::FLOORCHANGE_SOUTH_ALT != 0
        {
            dy = dy.wrapping_sub(2);
            let dest = map.get_tile(Position {
                x: dx,
                y: dy,
                z: dz,
            });
            return dest.map(|_| {
                (
                    Position {
                        x: dx,
                        y: dy,
                        z: dz,
                    },
                    FLAG_NOLIMIT,
                )
            });
        }

        // Check east-alt
        if let Some(east_down) = map.get_tile(Position {
            x: dx.wrapping_sub(1),
            y: dy,
            z: dz,
        }) && east_down.body().flags & tilestate::FLOORCHANGE_EAST_ALT != 0
        {
            dx = dx.wrapping_sub(2);
            let dest = map.get_tile(Position {
                x: dx,
                y: dy,
                z: dz,
            });
            return dest.map(|_| {
                (
                    Position {
                        x: dx,
                        y: dy,
                        z: dz,
                    },
                    FLAG_NOLIMIT,
                )
            });
        }

        // Normal directional check on the tile below
        if let Some(down_tile) = map.get_tile(Position {
            x: dx,
            y: dy,
            z: dz,
        }) {
            let df = down_tile.body().flags;
            if df & tilestate::FLOORCHANGE_NORTH != 0 {
                dy = dy.wrapping_add(1);
            }
            if df & tilestate::FLOORCHANGE_SOUTH != 0 {
                dy = dy.wrapping_sub(1);
            }
            if df & tilestate::FLOORCHANGE_SOUTH_ALT != 0 {
                dy = dy.wrapping_sub(2);
            }
            if df & tilestate::FLOORCHANGE_EAST != 0 {
                dx = dx.wrapping_sub(1);
            }
            if df & tilestate::FLOORCHANGE_EAST_ALT != 0 {
                dx = dx.wrapping_sub(2);
            }
            if df & tilestate::FLOORCHANGE_WEST != 0 {
                dx = dx.wrapping_add(1);
            }
        }

        let dest = map.get_tile(Position {
            x: dx,
            y: dy,
            z: dz,
        });
        return dest.map(|_| {
            (
                Position {
                    x: dx,
                    y: dy,
                    z: dz,
                },
                FLAG_NOLIMIT,
            )
        });
    }

    // C++ ref: src/tile.cpp:785-814 — upward floor change (any non-DOWN floorchange flag)
    if tile_flags & tilestate::FLOORCHANGE != 0 {
        let mut dx = tile_pos.x;
        let mut dy = tile_pos.y;
        let dz = tile_pos.z.wrapping_sub(1);

        if tile_flags & tilestate::FLOORCHANGE_NORTH != 0 {
            dy = dy.wrapping_sub(1);
        }
        if tile_flags & tilestate::FLOORCHANGE_SOUTH != 0 {
            dy = dy.wrapping_add(1);
        }
        if tile_flags & tilestate::FLOORCHANGE_EAST != 0 {
            dx = dx.wrapping_add(1);
        }
        if tile_flags & tilestate::FLOORCHANGE_WEST != 0 {
            dx = dx.wrapping_sub(1);
        }
        if tile_flags & tilestate::FLOORCHANGE_SOUTH_ALT != 0 {
            dy = dy.wrapping_add(2);
        }
        if tile_flags & tilestate::FLOORCHANGE_EAST_ALT != 0 {
            dx = dx.wrapping_add(2);
        }

        let dest = map.get_tile(Position {
            x: dx,
            y: dy,
            z: dz,
        });
        return dest.map(|_| {
            (
                Position {
                    x: dx,
                    y: dy,
                    z: dz,
                },
                FLAG_NOLIMIT,
            )
        });
    }

    None
}

/// The open trapdoor of 7.72: the only way down without the `Avoid` flag in `objects.srv`.
const OPEN_TRAPDOOR: u16 = 476;

/// Monsters keep off stairs, holes and teleporters, which all have the `Avoid` flag in 7.72.
/// The open trapdoor has not: a monster steps on it and falls. Later versions' ways down
/// without the flag in our item file stay refused.
pub(crate) fn refuses_monster_floor_change(body: &crate::tile::TileBody) -> bool {
    (body.flags & (tilestate::FLOORCHANGE | tilestate::TELEPORT)) != 0
        && body.ground.map(ItemTypeId::get) != Some(OPEN_TRAPDOOR)
}

/// TFS `Tile::queryAdd` monster branch (`tile.cpp` ~499–563).
pub(crate) fn tile_query_add_monster(
    world: &GameWorld,
    tile: &crate::tile::Tile,
    mover: CreatureId,
    flags: u32,
) -> Result<(), ReturnValue> {
    let body = tile.body();

    if (flags & FLAG_NOLIMIT) != 0 {
        return Ok(());
    }

    if body.ground.is_none() {
        return Err(ReturnValue::NotPossible);
    }

    // Bank+wp0 with blockSolid cleared for player cliffs (lesson 171) — monsters still Unpass.
    if ground_is_cleared_zero_waypoint_bank(world, body.ground.map(ItemTypeId::get)) {
        return Err(ReturnValue::NotPossible);
    }

    if (body.flags & tilestate::PROTECTIONZONE) != 0 || refuses_monster_floor_change(body) {
        return Err(ReturnValue::NotPossible);
    }

    // `canpushcreatures` / `canpushitems` from monster type at spawn.
    let (can_push_creatures, can_push_items, is_summon) = match world.creatures.get(mover) {
        Some(CreatureKind::Monster(m)) => (
            m.can_push_creatures,
            world.monster_can_kick_boxes(mover),
            m.base.is_summon(),
        ),
        _ => (false, false, false),
    };

    if (flags & FLAG_IGNOREBLOCKCREATURE) == 0 {
        if can_push_creatures && !is_summon {
            for &tile_c in body.creatures() {
                if tile_c == mover {
                    continue;
                }
                let other_ghost = world
                    .creatures
                    .get(tile_c)
                    .is_some_and(|k| matches!(k, CreatureKind::Player(p) if p.ghost_mode));
                if other_ghost {
                    continue;
                }
                let Some(other) = world.creatures.get(tile_c) else {
                    return Err(ReturnValue::NotPossible);
                };
                let other_monster_pushable = match other {
                    CreatureKind::Monster(m) => m.is_pushable(),
                    CreatureKind::Player(_) | CreatureKind::Npc(_) => false,
                };
                let other_summon_with_player_master = matches!(other, CreatureKind::Monster(_))
                    && other.is_summon()
                    && other
                        .base()
                        .master
                        .and_then(|mid| world.creatures.get(mid))
                        .is_some_and(|m| matches!(m, CreatureKind::Player(_)));
                if !other_monster_pushable || other_summon_with_player_master {
                    return Err(ReturnValue::NotPossible);
                }
            }
        } else if !body.creatures().is_empty() {
            for &tile_c in body.creatures() {
                if tile_c == mover {
                    continue;
                }
                let other_ghost = world
                    .creatures
                    .get(tile_c)
                    .is_some_and(|k| matches!(k, CreatureKind::Player(p) if p.ghost_mode));
                if !other_ghost {
                    return Err(ReturnValue::NotEnoughRoom);
                }
            }
        }
    }

    if (body.flags & tilestate::IMMOVABLEBLOCKSOLID) != 0 {
        return Err(ReturnValue::NotPossible);
    }

    if (flags & FLAG_PATHFINDING) != 0 && (body.flags & tilestate::IMMOVABLENOFIELDBLOCKPATH) != 0 {
        return Err(ReturnValue::NotPossible);
    }

    if ((body.flags & tilestate::BLOCKSOLID) != 0
        || ((flags & FLAG_PATHFINDING) != 0 && (body.flags & tilestate::NOFIELDBLOCKPATH) != 0))
        && !(can_push_items || (flags & FLAG_IGNOREBLOCKITEM) != 0)
    {
        return Err(ReturnValue::NotPossible);
    }

    // 772 `MovePossible` `AVOID` branch (`crnonpl.cc:2262-2280`), per item: a damaging
    // field is ignored while PANIC or when the mover is immune to its damage type; any
    // other `AVOID` item (furniture, stairs, the other fields) blocks unless it is movable
    // and the mover kicks boxes (it was kicked away before the step).
    if (body.flags & (tilestate::BLOCKPATH | tilestate::MAGICFIELD)) != 0
        && (flags & (FLAG_IGNOREBLOCKITEM | FLAG_IGNOREFIELDDAMAGE)) == 0
        && world.monster_blocked_by_avoid(mover, tile, can_push_items)
    {
        return Err(ReturnValue::NotPossible);
    }

    Ok(())
}

/// TFS `Tile::queryAdd` NPC / generic creature branch (`tile.cpp` ~565–628).
///
/// Unlike monsters, NPCs are **not** barred from protection zones (temple/depot
/// spawns). House tiles are rejected here; `HouseTile::queryAdd` is TFS-only for
/// invited players.
pub(crate) fn tile_query_add_npc(
    world: &GameWorld,
    tile: &crate::tile::Tile,
    mover: CreatureId,
    flags: u32,
) -> Result<(), ReturnValue> {
    if matches!(tile, crate::tile::Tile::House(_)) {
        return Err(ReturnValue::NotPossible);
    }

    let body = tile.body();

    if (flags & FLAG_NOLIMIT) != 0 {
        return Ok(());
    }

    if body.ground.is_none() {
        return Err(ReturnValue::NotPossible);
    }

    // Same cleared Bank+wp0 cliff Unpass as monsters — players still walk via cleared blockSolid.
    if ground_is_cleared_zero_waypoint_bank(world, body.ground.map(ItemTypeId::get)) {
        return Err(ReturnValue::NotPossible);
    }

    if (flags & FLAG_PATHFINDING) != 0
        && (body.flags & (tilestate::FLOORCHANGE | tilestate::TELEPORT)) != 0
    {
        return Err(ReturnValue::NotPossible);
    }

    if (flags & FLAG_IGNOREBLOCKCREATURE) == 0 && !body.creatures().is_empty() {
        for &tile_c in body.creatures() {
            if tile_c == mover {
                continue;
            }
            let other_ghost = world
                .creatures
                .get(tile_c)
                .is_some_and(|k| matches!(k, CreatureKind::Player(p) if p.ghost_mode));
            if !other_ghost {
                return Err(ReturnValue::NotEnoughRoom);
            }
        }
    }

    if (flags & FLAG_IGNOREBLOCKITEM) == 0 {
        if (body.flags & tilestate::BLOCKSOLID) != 0 {
            return Err(ReturnValue::NotEnoughRoom);
        }
        // 772 `AVOID` furniture/terrain (OTB `blockPathFind`, `AvoidDamageTypes=0`).
        // NPCs reject all AVOID tiles (`crnonpl.cc:1675` `!CoordinateFlag(AVOID)`).
        if (body.flags & tilestate::BLOCKPATH) != 0 {
            return Err(ReturnValue::NotEnoughRoom);
        }
        if (flags & FLAG_PATHFINDING) != 0 && (body.flags & tilestate::NOFIELDBLOCKPATH) != 0 {
            return Err(ReturnValue::NotPossible);
        }
    } else if let Some(ground_id) = body.ground {
        if let Some(gt) = world.items_db.items.get(&ground_id)
            && gt.block_solid()
            && !gt.moveable()
        {
            return Err(ReturnValue::NotPossible);
        }
        for &item_id in body.top_items().iter().chain(body.down_items().iter()) {
            if let Some(item) = world.items.get(item_id)
                && let Some(it) = world.items_db.items.get(&item.item_type)
                && it.block_solid()
                && !it.moveable()
            {
                return Err(ReturnValue::NotPossible);
            }
        }
    }

    Ok(())
}

/// TFS `Tile::queryAdd` for player creatures.
/// C++ ref: src/tile.cpp:484-628
/// 772 PZ-entry lock: `TPlayer::MovePossible` — `crplayer.cc:366-369` (`ENTERPROTECTIONZONE`).
pub(crate) fn tile_query_add_player(
    world: &GameWorld,
    tile: &crate::tile::Tile,
    mover: CreatureId,
    flags: u32,
) -> Result<(), ReturnValue> {
    let body = tile.body();

    // C++ ref: src/tile.cpp:487-488 — FLAG_NOLIMIT bypasses all checks.
    if (flags & FLAG_NOLIMIT) != 0 {
        return Ok(());
    }

    if body.ground.is_none() {
        return Err(ReturnValue::NotPossible);
    }

    // C++ ref: src/tile.cpp:491-493 — skip floor-change / teleport tiles while pathfinding.
    // 7.72 does it by the `Avoid` flag, which the open trapdoor has not.
    if (flags & FLAG_PATHFINDING) != 0
        && (body.flags & (tilestate::FLOORCHANGE | tilestate::TELEPORT)) != 0
        && body.ground.map(ItemTypeId::get) != Some(OPEN_TRAPDOOR)
    {
        return Err(ReturnValue::NotPossible);
    }

    // C++ ref: src/tile.cpp:531-533 (monster); same flag checked for players on path tiles.
    if (flags & FLAG_PATHFINDING) != 0 && (body.flags & tilestate::IMMOVABLENOFIELDBLOCKPATH) != 0 {
        return Err(ReturnValue::NotPossible);
    }

    // C++ ref: src/tile.cpp:567-573 — creature blocking (players)
    if (flags & FLAG_IGNOREBLOCKCREATURE) == 0 {
        for &tile_c in body.creatures() {
            if tile_c == mover {
                continue;
            }
            let other_ghost = world
                .creatures
                .get(tile_c)
                .is_some_and(|k| matches!(k, CreatureKind::Player(p) if p.ghost_mode));
            if !other_ghost {
                return Err(ReturnValue::NotPossible);
            }
        }
    }

    // C++ ref: src/tile.cpp:606-628 — block solid checks, respecting FLAG_IGNOREBLOCKITEM.
    if (flags & FLAG_IGNOREBLOCKITEM) == 0 {
        if (body.flags & tilestate::BLOCKSOLID) != 0 {
            return Err(ReturnValue::NotEnoughRoom);
        }
        // C++ ref: src/tile.cpp:535 — `TILESTATE_NOFIELDBLOCKPATH` with `FLAG_PATHFINDING`.
        if (flags & FLAG_PATHFINDING) != 0 && (body.flags & tilestate::NOFIELDBLOCKPATH) != 0 {
            return Err(ReturnValue::NotPossible);
        }
    } else {
        // FLAG_IGNOREBLOCKITEM is set — only block on *immovable* blocksolid items.
        // C++ ref: src/tile.cpp:613-627
        if let Some(ground_id) = body.ground
            && let Some(gt) = world.items_db.items.get(&ground_id)
            && gt.block_solid()
            && !gt.moveable()
        {
            return Err(ReturnValue::NotPossible);
        }
        for &item_id in body.top_items().iter().chain(body.down_items().iter()) {
            if let Some(item) = world.items.get(item_id)
                && let Some(it) = world.items_db.items.get(&item.item_type)
                && it.block_solid()
                && !it.moveable()
            {
                return Err(ReturnValue::NotPossible);
            }
        }
    }

    // 772 `MovePossible(Execute=false)` blocks on `AVOID` (`crmain.cc:893`).
    // `AVOID` maps to `MAGICFIELD` tile-state. Gated on `!FLAG_IGNOREFIELDDAMAGE`
    // so actual walk execution (which sets that flag) can still enter fields
    // and take damage, matching `MovePossible(Execute=true)` skipping the AVOID check.
    if (body.flags & tilestate::MAGICFIELD) != 0 && (flags & FLAG_IGNOREFIELDDAMAGE) == 0 {
        return Err(ReturnValue::NotPossible);
    }

    // 7.72 asks `::MovePossible` first: somebody or something on the square is "not
    // possible" before the zone and the house get a say.
    // 772 `EarliestProtectionZoneRound` entry gate — `crplayer.cc:366-369`.
    // TFS domain: `tile.cpp:581-596` `isPzLocked` + enter `TILESTATE_PROTECTIONZONE`.
    // Skip when already standing in PZ (movement within / out of PZ is allowed).
    if (flags & FLAG_PATHFINDING) == 0 && body.zone == ZoneType::Protection {
        let pz_lock_from = match world.creatures.get(mover) {
            Some(CreatureKind::Player(p))
                if p.earliest_protection_zone_round > world.clock.round_nr =>
            {
                Some(p.base.position)
            }
            _ => None,
        };
        if let Some(cur_pos) = pz_lock_from
            && !world.player_has_flag(mover, PLAYER_FLAG_IGNORE_PROTECTION_ZONE)
        {
            let currently_in_pz = world
                .map
                .get_tile(cur_pos)
                .is_some_and(|t| t.body().zone == ZoneType::Protection);
            if !currently_in_pz {
                return Err(ReturnValue::PlayerIsPzLocked);
            }
        }
    }

    // TVP `HouseTile::queryAdd` (`housetile.cpp` ~64–70): uninvited players cannot step
    // onto a house tile. 772 `TPlayer::MovePossible` (`crplayer.cc:372-377`) throws
    // `NOTINVITED` for the same dest. `CanEditHouses` / `ENTER_HOUSES` bypasses.
    // Only the step itself asks (`Execute`): a route may be planned through the house, and
    // the player is told at the door. The protection zone lock above is the same.
    if (flags & FLAG_PATHFINDING) == 0
        && let crate::tile::Tile::House(h) = tile
        && let Some(p) = world.creatures.player(mover)
        && !world.player_has_flag(mover, PLAYER_FLAG_CAN_EDIT_HOUSES)
        && !world
            .houses
            .is_invited(h.house_id, &crate::house::HouseVisitor::of(p))
    {
        return Err(ReturnValue::PlayerIsNotInvited);
    }

    Ok(())
}

#[cfg(test)]
mod pz_entry_lock_tests {
    use super::*;

    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
        test_player,
    };
    use crate::tile::{Tile, TileBody};
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::ZoneType;

    fn ensure_pz_tile(map: &mut crate::map::Map, pos: Position) {
        map.insert_tile(
            pos,
            Tile::Normal(TileBody {
                ground: Some(TEST_SYNTHETIC_GROUND_WP),

                ground_item: None,
                stacks: None,
                flags: tilestate::PROTECTIONZONE,
                zone: ZoneType::Protection,
            }),
        );
    }

    /// 772 `crplayer.cc:366-369` — locked player cannot step Normal → Protection.
    #[test]
    fn pz_locked_blocks_entry_from_normal() {
        let mut world = beat_driven_test_world();
        world.clock.round_nr = 100;
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, from, TEST_SYNTHETIC_GROUND_WP);
        ensure_pz_tile(&mut world.map, to);
        let cid = insert_player(&mut world, test_player("Locked", from));
        if let Some(p) = world.creatures.player_mut(cid) {
            p.earliest_protection_zone_round = 160;
        }
        let dest = world.map.get_tile(to).expect("pz tile");
        assert_eq!(
            tile_query_add_player(&world, dest, cid, 0),
            Err(ReturnValue::PlayerIsPzLocked)
        );
    }

    /// Already standing in PZ may move to another PZ tile while locked.
    #[test]
    fn pz_locked_allows_move_within_pz() {
        let mut world = beat_driven_test_world();
        world.clock.round_nr = 100;
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        ensure_pz_tile(&mut world.map, from);
        ensure_pz_tile(&mut world.map, to);
        let cid = insert_player(&mut world, test_player("InPz", from));
        if let Some(p) = world.creatures.player_mut(cid) {
            p.earliest_protection_zone_round = 160;
        }
        let dest = world.map.get_tile(to).expect("pz tile");
        assert_eq!(tile_query_add_player(&world, dest, cid, 0), Ok(()));
    }

    /// Expired lock (`earliest <= round_nr`) allows PZ entry.
    #[test]
    fn expired_pz_lock_allows_entry() {
        let mut world = beat_driven_test_world();
        world.clock.round_nr = 160;
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, from, TEST_SYNTHETIC_GROUND_WP);
        ensure_pz_tile(&mut world.map, to);
        let cid = insert_player(&mut world, test_player("Free", from));
        if let Some(p) = world.creatures.player_mut(cid) {
            p.earliest_protection_zone_round = 160;
        }
        let dest = world.map.get_tile(to).expect("pz tile");
        assert_eq!(tile_query_add_player(&world, dest, cid, 0), Ok(()));
    }

    fn ensure_house_tile(map: &mut crate::map::Map, pos: Position, house_id: u32) {
        map.insert_tile(
            pos,
            Tile::House(crate::tile::HouseTile {
                inner: TileBody {
                    ground: Some(TEST_SYNTHETIC_GROUND_WP),
                    ground_item: None,
                    stacks: None,
                    flags: 0,
                    zone: ZoneType::Normal,
                },
                house_id,
            }),
        );
    }

    /// TVP `HouseTile::queryAdd` / 772 `crplayer.cc:372-377` — uninvited cannot enter.
    #[test]
    fn uninvited_player_cannot_enter_house() {
        let mut world = beat_driven_test_world();
        let from = Position::new(100, 100, 7);
        let to = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, from, TEST_SYNTHETIC_GROUND_WP);
        ensure_house_tile(&mut world.map, to, 1);
        world.houses.ensure_houses([1]);
        world
            .houses
            .set_owner(1, tfs_rust_common::PlayerGuid::new(99));
        let cid = insert_player(&mut world, test_player("Walker", from));
        let dest = world.map.get_tile(to).expect("house");
        assert_eq!(
            tile_query_add_player(&world, dest, cid, 0),
            Err(ReturnValue::PlayerIsNotInvited)
        );
    }

    #[test]
    fn unowned_house_blocks_non_owner() {
        let mut world = beat_driven_test_world();
        let to = Position::new(101, 100, 7);
        ensure_house_tile(&mut world.map, to, 1);
        world.houses.ensure_houses([1]);
        let cid = insert_player(
            &mut world,
            test_player("Walker", Position::new(100, 100, 7)),
        );
        let dest = world.map.get_tile(to).expect("house");
        assert_eq!(
            tile_query_add_player(&world, dest, cid, 0),
            Err(ReturnValue::PlayerIsNotInvited)
        );
    }

    #[test]
    fn house_owner_can_enter() {
        let mut world = beat_driven_test_world();
        let to = Position::new(101, 100, 7);
        ensure_house_tile(&mut world.map, to, 1);
        world.houses.ensure_houses([1]);
        world
            .houses
            .set_owner(1, tfs_rust_common::PlayerGuid::new(1));
        let cid = insert_player(&mut world, test_player("Owner", Position::new(100, 100, 7)));
        let dest = world.map.get_tile(to).expect("house");
        assert_eq!(tile_query_add_player(&world, dest, cid, 0), Ok(()));
    }

    #[test]
    fn house_guest_can_enter() {
        let mut world = beat_driven_test_world();
        let to = Position::new(101, 100, 7);
        ensure_house_tile(&mut world.map, to, 1);
        world.houses.ensure_houses([1]);
        world
            .houses
            .set_owner(1, tfs_rust_common::PlayerGuid::new(99));
        world
            .houses
            .apply_list_row(1, crate::house::GUEST_LIST, "Guest", |_| None);
        let cid = insert_player(&mut world, test_player("Guest", Position::new(100, 100, 7)));
        let dest = world.map.get_tile(to).expect("house");
        assert_eq!(tile_query_add_player(&world, dest, cid, 0), Ok(()));
    }
}
