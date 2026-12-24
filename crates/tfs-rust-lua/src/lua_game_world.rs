//! `Game.*` reads about the whole world: creatures near a square, counts, towns, the game state
//! and waypoints.

use mlua::{Lua, Table, Value};
use tfs_rust_common::ScriptSpectatorQuery;

use crate::context::{CreatureRef, current_ctx};
use crate::lua_game::parse_lua_position;
use crate::userdata::{PositionRef, TownRef};

/// TFS `Map::maxViewportX` / `maxViewportY`: the range when a script gives none or 0.
const DEFAULT_SPECTATOR_RANGE: u16 = 11;

type SpectatorArgs = (
    Value,
    Option<bool>,
    Option<bool>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

fn spectator_range(range: Option<i64>) -> u16 {
    match range.unwrap_or(0) {
        0 => DEFAULT_SPECTATOR_RANGE,
        n => n.clamp(0, i64::from(u16::MAX)) as u16,
    }
}

pub(crate) fn register_game_world_reads(lua: &Lua, game: &Table) -> mlua::Result<()> {
    // `Game.getSpectators(pos[, multifloor[, onlyPlayers[, minX, maxX, minY, maxY]]])`.
    // Dead creatures are left out. The list is a snapshot: something the script does to one
    // creature can remove another, so check `isRemoved()` on the way.
    game.set(
        "getSpectators",
        lua.create_function(
            |lua, (pos, multifloor, only_players, min_x, max_x, min_y, max_y): SpectatorArgs| {
                let (x, y, z) = parse_lua_position(pos)?;
                let query = ScriptSpectatorQuery {
                    center: tfs_rust_common::Position { x, y, z },
                    multifloor: multifloor.unwrap_or(false),
                    only_players: only_players.unwrap_or(false),
                    min_x: spectator_range(min_x),
                    max_x: spectator_range(max_x),
                    min_y: spectator_range(min_y),
                    max_y: spectator_range(max_y),
                };
                let ids = current_ctx(|ctx| ctx.find_spectators(query)).unwrap_or_default();
                lua.create_sequence_from(ids.into_iter().map(CreatureRef))
            },
        )?,
    )?;

    game.set(
        "getPlayerCount",
        lua.create_function(|_, ()| {
            Ok(current_ctx(|ctx| ctx.creature_counts())
                .unwrap_or_default()
                .players)
        })?,
    )?;
    game.set(
        "getMonsterCount",
        lua.create_function(|_, ()| {
            Ok(current_ctx(|ctx| ctx.creature_counts())
                .unwrap_or_default()
                .monsters)
        })?,
    )?;
    game.set(
        "getNpcCount",
        lua.create_function(|_, ()| {
            Ok(current_ctx(|ctx| ctx.creature_counts())
                .unwrap_or_default()
                .npcs)
        })?,
    )?;

    game.set(
        "getTowns",
        lua.create_function(|lua, ()| {
            let ids = current_ctx(|ctx| ctx.list_town_ids()).unwrap_or_default();
            lua.create_sequence_from(ids.into_iter().map(TownRef))
        })?,
    )?;

    // One of `GAME_STATE_NORMAL`, `GAME_STATE_CLOSED` and `GAME_STATE_SHUTDOWN`.
    game.set(
        "getGameState",
        lua.create_function(|_, ()| Ok(current_ctx(|ctx| ctx.get_game_state()).flatten()))?,
    )?;

    game.set(
        "getWaypointPositionByName",
        lua.create_function(|_, name: String| {
            Ok(current_ctx(|ctx| ctx.get_waypoint_position(&name))
                .flatten()
                .map(|p| PositionRef {
                    x: p.x,
                    y: p.y,
                    z: p.z,
                }))
        })?,
    )?;
    Ok(())
}
