//! Read-only numbers, flags and texts of `ItemType`, `MonsterType` and `Vocation`, each from
//! one context read. TFS `luascript.cpp` `luaItemType*`, `luaMonsterType*`, `luaVocation*`.

use mlua::{IntoLua, Lua, Table, UserDataMethods};
use tfs_rust_common::{
    ScriptItemTypeInfo, ScriptLootInfo, ScriptMonsterTypeInfo, ScriptVocationInfo,
};

use crate::context::{LuaContext, current_ctx};
use crate::userdata::item_type::ItemTypeRef;
use crate::userdata::monster_type::MonsterTypeRef;
use crate::userdata::vocation::VocationRef;

fn with_ctx<R>(f: impl FnOnce(&dyn LuaContext) -> R) -> mlua::Result<R> {
    current_ctx(f).ok_or_else(|| mlua::Error::runtime("LuaContext not set"))
}

/// Unknown item ids answer 0 and false, like the older `ItemType` methods.
pub(super) fn add_item_type_info_methods<M: UserDataMethods<ItemTypeRef>>(methods: &mut M) {
    fn add<M, R>(methods: &mut M, name: &str, get: fn(&ScriptItemTypeInfo) -> R)
    where
        M: UserDataMethods<ItemTypeRef>,
        R: IntoLua + 'static,
    {
        methods.add_method(name, move |_, this, ()| {
            let info = with_ctx(|ctx| ctx.get_item_type_info(this.0))?;
            Ok(get(&info.unwrap_or_default()))
        });
    }

    add(methods, "getType", |i| i.type_tag);
    add(methods, "getGroup", |i| i.group);
    add(methods, "getAttack", |i| i.attack);
    add(methods, "getDefense", |i| i.defense);
    add(methods, "getExtraDefense", |i| i.extra_defense);
    add(methods, "getArmor", |i| i.armor);
    add(methods, "getWeaponType", |i| i.weapon_type);
    add(methods, "getShootRange", |i| i.shoot_range);
    add(methods, "getHitChance", |i| i.hit_chance);
    add(methods, "getAmmoType", |i| i.ammo_type);
    add(methods, "getSlotPosition", |i| i.slot_position);
    // -1 = does not decay into anything, 0 = vanishes.
    add(methods, "getDecayId", |i| i.decay_to);
    add(methods, "getCapacity", |i| i.capacity);
    add(methods, "getMinReqLevel", |i| i.min_req_level);
    add(methods, "getMinReqMagicLevel", |i| i.min_req_magic_level);
    add(methods, "isRune", |i| i.is_rune);
    add(methods, "isDoor", |i| i.is_door);
    add(methods, "isMagicField", |i| i.is_magic_field);
    add(methods, "isPickupable", |i| i.is_pickupable);
    add(methods, "isBlocking", |i| i.is_blocking);
    add(methods, "isWritable", |i| i.is_writable);
    add(methods, "isReadable", |i| i.is_readable);
}

/// Unknown names answer nil.
pub(super) fn add_monster_type_info_methods<M: UserDataMethods<MonsterTypeRef>>(methods: &mut M) {
    fn add<M, R>(methods: &mut M, name: &str, get: fn(ScriptMonsterTypeInfo) -> R)
    where
        M: UserDataMethods<MonsterTypeRef>,
        R: IntoLua + 'static,
    {
        methods.add_method(name, move |_, this, ()| {
            Ok(with_ctx(|ctx| ctx.get_monster_type_info(&this.name))?.map(get))
        });
    }

    add(methods, "getNameDescription", |i| i.name_description);
    add(methods, "getMaxHealth", |i| i.max_health);
    add(methods, "getExperience", |i| i.experience);
    // The word of the monster file ("blood", "venom", ...), not a TFS `RACE_*` number.
    add(methods, "getRace", |i| i.race);
    add(methods, "getCorpseId", |i| i.corpse_id);
    // The 7.72 `GoStrength` of the monster file; -1 = never moves.
    add(methods, "getBaseSpeed", |i| i.base_speed);
    add(methods, "getArmor", |i| i.armor);
    add(methods, "getDefense", |i| i.defense);
    add(methods, "getMaxSummons", |i| i.max_summons);
    add(methods, "isHostile", |i| i.is_hostile);
    add(methods, "isPushable", |i| i.is_pushable);

    // `{ { itemId, chance, maxCount, subType, actionId, text, childLoot }, ... }`.
    methods.add_method("getLoot", |lua, this, ()| {
        with_ctx(|ctx| ctx.get_monster_type_info(&this.name))?
            .map(|i| loot_table(lua, &i.loot))
            .transpose()
    });
}

fn loot_table(lua: &Lua, loot: &[ScriptLootInfo]) -> mlua::Result<Table> {
    let list = lua.create_table_with_capacity(loot.len(), 0)?;
    for entry in loot {
        let t = lua.create_table()?;
        t.set("itemId", entry.item_id)?;
        t.set("chance", entry.chance)?;
        t.set("maxCount", entry.max_count)?;
        t.set("subType", entry.sub_type)?;
        t.set("actionId", entry.action_id)?;
        t.set("text", entry.text.as_str())?;
        t.set("childLoot", loot_table(lua, &entry.child_loot)?)?;
        list.push(t)?;
    }
    Ok(list)
}

/// Unknown vocations answer nil.
pub(super) fn add_vocation_info_methods<M: UserDataMethods<VocationRef>>(methods: &mut M) {
    fn add<M, R>(methods: &mut M, name: &str, get: fn(ScriptVocationInfo) -> R)
    where
        M: UserDataMethods<VocationRef>,
        R: IntoLua + 'static,
    {
        methods.add_method(name, move |_, this, ()| {
            Ok(with_ctx(|ctx| ctx.get_vocation_info(this.0))?.map(get))
        });
    }

    add(methods, "getName", |i| i.name);
    add(methods, "getDescription", |i| i.description);
    add(methods, "getMaxSoul", |i| i.max_soul);
    add(methods, "getHealthGain", |i| i.health_gain);
    add(methods, "getManaGain", |i| i.mana_gain);
    add(methods, "getCapacityGain", |i| i.capacity_gain);
    add(methods, "getAttackSpeed", |i| i.attack_speed);
    add(methods, "getBaseSpeed", |i| i.base_speed);

    // Mana to spend from `level - 1` to `level`.
    methods.add_method("getRequiredManaSpent", |_, this, level: i32| {
        const SKILL_MAGLEVEL: i32 = 7;
        with_ctx(|ctx| ctx.get_vocation_required_tries(this.0, SKILL_MAGLEVEL, level))
    });
    // Tries from `level - 1` to `level` of a `SKILL_*`; nil for another skill number.
    methods.add_method(
        "getRequiredSkillTries",
        |_, this, (skill, level): (i32, i32)| {
            with_ctx(|ctx| ctx.get_vocation_required_tries(this.0, skill, level))
        },
    );
}
