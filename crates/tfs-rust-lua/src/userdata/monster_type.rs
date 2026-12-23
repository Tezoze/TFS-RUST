//! `MonsterType` Lua userdata — illusion spells and monster type reads.
//!
//! C++ reference: `luascript.cpp` `luaMonsterTypeCreate` / `luaMonsterTypeGetOutfit` /
//! `luaMonsterTypeIsIllusionable` — `monsters.h`.
//! Gap 7c: constructor is a class table (`register_class`).

use mlua::{MetaMethod, UserData, UserDataMethods, Value};

/// Name-backed monster type handle for Lua.
#[derive(Clone, Debug)]
pub struct MonsterTypeRef {
    pub name: String,
}

impl UserData for MonsterTypeRef {
    fn register(registry: &mut mlua::UserDataRegistry<Self>) {
        crate::class_registry::register_with_recording(registry, "MonsterType");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // `monsterType:getOutfit()` — returns a table with `lookType` (and extras).
        // C++ `luaMonsterTypeGetOutfit` — used by `condition:setOutfit(monsterType:getOutfit())`.
        methods.add_method("getOutfit", |lua, this, ()| {
            let (look_type, info) = crate::context::current_ctx(|ctx| {
                Ok((
                    ctx.get_monster_type_look_type(&this.name).unwrap_or(0),
                    ctx.get_monster_type_info(&this.name),
                ))
            })
            .ok_or_else(|| mlua::Error::runtime("LuaContext not set"))
            .and_then(|r| r)?;
            let t = lua.create_table()?;
            t.set("lookType", look_type)?;
            // `ConditionBuilder::setOutfit` reads only lookType and lookTypeEx, so the
            // colours do not change an illusion spell.
            if let Some(info) = info {
                t.set("lookHead", info.look_head)?;
                t.set("lookBody", info.look_body)?;
                t.set("lookLegs", info.look_legs)?;
                t.set("lookFeet", info.look_feet)?;
                t.set("lookAddons", info.look_addons)?;
            }
            Ok(Value::Table(t))
        });

        methods.add_method("isIllusionable", |_, this, ()| {
            crate::context::current_ctx(|ctx| Ok(ctx.get_monster_type_is_illusionable(&this.name)))
                .ok_or_else(|| mlua::Error::runtime("LuaContext not set"))
                .and_then(|r| r)
        });

        methods.add_method("isSummonable", |_, this, ()| {
            crate::context::current_ctx(|ctx| Ok(ctx.get_monster_type_is_summonable(&this.name)))
                .ok_or_else(|| mlua::Error::runtime("LuaContext not set"))
                .and_then(|r| r)
        });

        methods.add_method("isConvinceable", |_, this, ()| {
            crate::context::current_ctx(|ctx| Ok(ctx.get_monster_type_is_convinceable(&this.name)))
                .ok_or_else(|| mlua::Error::runtime("LuaContext not set"))
                .and_then(|r| r)
        });

        methods.add_method("getManaCost", |_, this, ()| {
            crate::context::current_ctx(|ctx| Ok(ctx.get_monster_type_mana_cost(&this.name)))
                .ok_or_else(|| mlua::Error::runtime("LuaContext not set"))
                .and_then(|r| r)
        });

        methods.add_method("name", |_, this, ()| Ok(this.name.clone()));

        crate::userdata::type_info::add_monster_type_info_methods(methods);

        methods.add_meta_method(MetaMethod::Index, |lua, _this, key: mlua::LuaString| {
            crate::class_registry::class_index_lookup(
                lua,
                crate::class_registry::MONSTER_TYPE_INDEX_CHAIN,
                key,
            )
        });
    }
}

/// Register `MonsterType(name)` — returns nil when unknown.
pub fn register_monster_type_constructor(lua: &mlua::Lua) -> Result<(), mlua::Error> {
    lua.register_userdata_type::<MonsterTypeRef>(|_registry| {})?;
    let ctor = lua.create_function(|lua, name: String| {
        let exists = crate::context::current_ctx(|ctx| {
            ctx.monster_type_exists(&name)
        })
.unwrap_or(true) // load-time — allow construct
;
        if !exists {
            return Ok(Value::Nil);
        }
        let ud = lua.create_userdata(MonsterTypeRef { name })?;
        Ok(Value::UserData(ud))
    })?;
    // Class table + `__call` so `data/scripts/lib/register_monster_type.lua`
    // can assign `MonsterType.register = function(self, mask)`.
    // C++ `registerClass("MonsterType")` — `luascript.cpp`. Gap 7c.
    crate::class_registry::register_class(lua, "MonsterType", Some(ctor))?;
    Ok(())
}
