//! Creature methods for health, speed, conditions, targets and damage, and the few that only
//! a monster has. TFS `luascript.cpp` names each one.
//!
//! For a creature that is gone or of the wrong kind they return `nil` or `false`.

use std::time::{SystemTime, UNIX_EPOCH};

use mlua::{Lua, UserDataMethods, Value};

use crate::context::{CreatureId, CreatureRef, LuaContext, current_ctx};
use crate::lua_mutation::{
    call_creature_change_speed, call_creature_set_drop_loot, call_creature_set_health,
    call_creature_set_max_health, call_creature_set_target,
};
use crate::userdata::position::PositionRef;

pub(super) fn read<R>(f: impl FnOnce(&dyn LuaContext) -> Option<R>) -> Option<R> {
    current_ctx(f).flatten()
}

/// A Lua number as an `i32`; one that is too big becomes the biggest.
pub(super) fn saturating_i32(n: i64) -> i32 {
    n.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

fn push_creature(lua: &Lua, id: Option<CreatureId>) -> mlua::Result<Value> {
    match id {
        Some(id) => Ok(Value::UserData(lua.create_userdata(CreatureRef(id))?)),
        None => Ok(Value::Nil),
    }
}

pub(super) fn add_creature_state_methods<M: UserDataMethods<CreatureRef>>(methods: &mut M) {
    methods.add_method("getHealth", |_, this, ()| {
        Ok(read(|ctx| ctx.get_creature_health(this.0)))
    });
    methods.add_method("setHealth", |_, this, health: i64| {
        call_creature_set_health(this.0, saturating_i32(health)).map_err(mlua::Error::runtime)
    });
    methods.add_method("setMaxHealth", |_, this, max_health: i64| {
        call_creature_set_max_health(this.0, saturating_i32(max_health))
            .map_err(mlua::Error::runtime)
    });

    // Not in the world any more. A dead body still is, until the server takes it away:
    // see `isDead`.
    methods.add_method("isRemoved", |_, this, ()| {
        Ok(read(|ctx| ctx.get_creature(this.0)).is_none())
    });
    methods.add_method("isDead", |_, this, ()| {
        Ok(read(|ctx| ctx.creature_is_dead(this.0)))
    });

    methods.add_method("canSee", |_, this, pos: Value| {
        let (x, y, z) = crate::lua_game::parse_lua_position(pos)?;
        let pos = tfs_rust_common::Position { x, y, z };
        Ok(current_ctx(|ctx| ctx.creature_can_see_position(this.0, pos)).unwrap_or(false))
    });

    methods.add_method("getBaseSpeed", |_, this, ()| {
        Ok(read(|ctx| ctx.get_creature_base_speed(this.0)))
    });
    methods.add_method("changeSpeed", |_, this, delta: i64| {
        call_creature_change_speed(this.0, saturating_i32(delta)).map_err(mlua::Error::runtime)
    });

    // `hasCondition(type[, subId])`. Without `subId` any sub id matches; TFS looks for 0.
    methods.add_method(
        "hasCondition",
        |_, this, (ctype, sub_id): (i32, Option<u32>)| {
            Ok(
                current_ctx(|ctx| ctx.creature_has_condition(this.0, ctype, sub_id))
                    .unwrap_or(false),
            )
        },
    );

    methods.add_method("getTarget", |lua, this, ()| {
        push_creature(lua, read(|ctx| ctx.get_creature_target(this.0)))
    });
    methods.add_method("getFollowCreature", |lua, this, ()| {
        push_creature(lua, read(|ctx| ctx.get_creature_follow(this.0)))
    });
    methods.add_method("setTarget", |_, this, target: Value| {
        let wrong = || mlua::Error::runtime("setTarget: expected Creature or nil");
        let target = match target {
            Value::Nil => None,
            Value::UserData(ud) => {
                Some(crate::monster_npc_ctors::creature_handle(&ud).ok_or_else(wrong)?)
            }
            _ => return Err(wrong()),
        };
        call_creature_set_target(this.0, target).map_err(mlua::Error::runtime)
    });

    // `{ [creatureId] = { total = damage, ticks = time of the last hit in unix ms } }`.
    methods.add_method("getDamageMap", |lua, this, ()| {
        let Some(entries) = read(|ctx| ctx.get_creature_damage_map(this.0)) else {
            return Ok(Value::Nil);
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let map = lua.create_table()?;
        for entry in entries {
            let row = lua.create_table()?;
            row.set("total", entry.total)?;
            row.set("ticks", now.saturating_sub(entry.age_ms))?;
            map.set(crate::lua_creature_id::to_lua(entry.attacker), row)?;
        }
        Ok(Value::Table(map))
    });

    methods.add_method("setDropLoot", |_, this, drop_loot: bool| {
        call_creature_set_drop_loot(this.0, drop_loot).map_err(mlua::Error::runtime)
    });

    // Monsters only.
    methods.add_method("getSpawnPosition", |_, this, ()| {
        Ok(
            read(|ctx| ctx.get_monster_spawn_position(this.0)).map(|p| PositionRef {
                x: p.x,
                y: p.y,
                z: p.z,
            }),
        )
    });
    methods.add_method("isIdle", |_, this, ()| {
        Ok(read(|ctx| ctx.monster_is_idle(this.0)))
    });
}
