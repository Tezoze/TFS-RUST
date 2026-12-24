//! `Monster(id | name | creature)` and `Npc(id | name | creature)`: the creature when it is of
//! that kind, else `nil`. A name finds the first match.
//!
//! `Monster` gives the common creature handle, which has every creature method.

use mlua::{AnyUserData, Lua, Value};

use crate::class_registry::register_class;
use crate::context::{CreatureId, CreatureRef, LuaContext, current_ctx};
use crate::userdata::{MonsterRef, NpcRef};

/// The creature behind any of the handles scripts get for one.
pub(crate) fn creature_handle(ud: &AnyUserData) -> Option<CreatureId> {
    ud.borrow::<CreatureRef>()
        .map(|c| c.0)
        .or_else(|_| ud.borrow::<MonsterRef>().map(|m| m.creature))
        .or_else(|_| ud.borrow::<NpcRef>().map(|n| n.0))
        .ok()
}

fn find_creature(
    arg: &Value,
    by_name: fn(&dyn LuaContext, &str) -> Option<CreatureId>,
    is_kind: fn(&dyn LuaContext, CreatureId) -> bool,
) -> mlua::Result<Option<CreatureId>> {
    let id = match arg {
        Value::String(name) => {
            let name = name.to_string_lossy();
            current_ctx(|ctx| by_name(ctx, &name)).flatten()
        }
        Value::UserData(ud) => creature_handle(ud),
        other => crate::lua_creature_id::from_lua_value(other),
    };
    Ok(id.filter(|&id| current_ctx(|ctx| is_kind(ctx, id)).unwrap_or(false)))
}

pub(crate) fn register_monster_npc_constructors(lua: &Lua) -> mlua::Result<()> {
    let monster = lua.create_function(|_, arg: Value| {
        let id = find_creature(
            &arg,
            |ctx, name| ctx.get_monster_by_name(name),
            |ctx, id| ctx.is_creature_monster(id),
        )?;
        Ok(id.map(CreatureRef))
    })?;
    register_class(lua, "Monster", Some(monster))?;
    let npc = lua.create_function(|_, arg: Value| {
        let id = find_creature(
            &arg,
            |ctx, name| ctx.get_npc_by_name(name),
            |ctx, id| ctx.is_creature_npc(id),
        )?;
        Ok(id.map(NpcRef))
    })?;
    register_class(lua, "Npc", Some(npc))?;
    Ok(())
}
