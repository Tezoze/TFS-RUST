
use super::*;
use crate::class_registry::REQUIRED_CLASS_GLOBALS;

fn snapshot() -> LuaDefsSnapshot {
    let runtime = LuaRuntime::new().expect("runtime");
    snapshot_lua_defs(&runtime).expect("snapshot")
}

#[test]
fn lua_defs_snapshot_covers_engine_surface() {
    let snap = snapshot();
    for name in REQUIRED_CLASS_GLOBALS {
        assert!(
            snap.classes.contains_key(*name),
            "{name} must appear in generated class stubs"
        );
    }

    let tile = snap.classes.get("Tile").expect("Tile");
    assert!(
        tile.methods.contains("getGround"),
        "Tile:getGround is a native method"
    );
    assert!(
        tile.methods.contains("getHouse"),
        "Tile:getHouse is a native method (E7)"
    );
    assert!(
        tile.methods.contains("addItemEx"),
        "Tile:addItemEx is a native method (R3)"
    );

    let house = snap.classes.get("House").expect("House");
    assert!(house.callable, "House(id) is callable");
    assert!(
        house.methods.contains("getId"),
        "House:getId is a native method (E7)"
    );
    assert!(
        house.methods.contains("getName"),
        "House:getName is a native method"
    );
    assert!(
        house.methods.contains("kickPlayer"),
        "House:kickPlayer is a native method"
    );
    assert!(
        house.methods.contains("isGuildHall"),
        "House:isGuildHall is a native method"
    );
    assert!(
        house.methods.contains("startTrade"),
        "House:startTrade is a native method"
    );
    assert!(
        house.methods.contains("getExitPosition"),
        "House:getExitPosition is a native method"
    );
    assert!(
        house.methods.contains("setOwnerGuid"),
        "House:setOwnerGuid is a native method"
    );
    assert!(
        house.methods.contains("getOwnerGuid"),
        "House:getOwnerGuid is a native method"
    );
    assert!(
        house.methods.contains("getTileCount"),
        "House:getTileCount is a native method"
    );
    assert!(
        house.methods.contains("getTown"),
        "House:getTown is a native method"
    );
    assert!(
        house.methods.contains("getRent"),
        "House:getRent is a native method"
    );

    let town = snap.classes.get("Town").expect("Town");
    assert!(town.callable, "Town(id or name) is callable");
    assert!(
        town.methods.contains("getTemplePosition"),
        "Town:getTemplePosition is a native method"
    );
    assert!(
        town.methods.contains("getId"),
        "Town:getId is a native method"
    );

    let creature = snap.classes.get("Creature").expect("Creature");
    assert!(
        creature.methods.contains("getHouse"),
        "Creature:getHouse is a native method"
    );
    assert!(
        creature.methods.contains("addHealth"),
        "Creature:addHealth is a native method (E4)"
    );
    assert!(
        creature.methods.contains("addItemEx"),
        "Creature:addItemEx is a native method (R3)"
    );
    assert!(
        creature.methods.contains("say"),
        "Creature:say is a native method (E5)"
    );
    assert!(
        creature.methods.contains("showTextDialog"),
        "Creature:showTextDialog is a native method (E6)"
    );
    assert!(
        creature.methods.contains("hasLearnedSpell"),
        "Creature:hasLearnedSpell is a native method (E6)"
    );
    assert!(
        creature.methods.contains("getInstantSpells"),
        "Creature:getInstantSpells is a native method (spellbook)"
    );
    assert!(
        creature.methods.contains("getTown"),
        "Creature:getTown is a native method"
    );
    assert!(
        creature.methods.contains("getTile"),
        "Creature:getTile is a native method"
    );
    assert!(
        creature.methods.contains("setEditHouse"),
        "Creature:setEditHouse is a native method"
    );
    assert!(
        creature.methods.contains("sendHouseWindow"),
        "Creature:sendHouseWindow is a native method"
    );
    assert!(
        creature.methods.contains("getIp"),
        "Creature:getIp is a native method"
    );
    assert!(
        creature.methods.contains("setGhostMode"),
        "Creature:setGhostMode is a native method"
    );
    assert!(
        creature.methods.contains("popupFYI"),
        "Creature:popupFYI is a native method"
    );
    assert!(
        creature.methods.contains("remove"),
        "Creature:remove is a native method (luaCreatureRemove)"
    );

    let game = snap.classes.get("Game").expect("Game");
    assert!(
        game.table_functions.contains("createItem"),
        "Game.createItem is a class-table function"
    );
    assert!(
        game.table_functions.contains("createTile"),
        "Game.createTile is a class-table function (R5)"
    );
    assert!(
        game.table_functions.contains("getInstantSpells"),
        "Game.getInstantSpells lists instant defs (E6)"
    );
    assert!(
        game.table_functions.contains("saveServer"),
        "Game.saveServer is a class-table function (luaSaveServer)"
    );
    assert!(
        game.table_functions.contains("getHouses"),
        "Game.getHouses is a class-table function"
    );
    assert!(
        game.table_functions.contains("createNpc"),
        "Game.createNpc is a class-table function"
    );
    assert!(
        game.table_functions.contains("setGameState"),
        "Game.setGameState is a class-table function"
    );
    assert!(
        game.table_functions.contains("reload"),
        "Game.reload is a class-table function"
    );
    assert!(
        snap.functions.contains("getWorldUpTime"),
        "getWorldUpTime is a global"
    );
    assert!(
        snap.functions.contains("getIPNumberFromString"),
        "getIPNumberFromString is a global"
    );
    assert!(
        snap.functions.contains("saveServer"),
        "saveServer is a global (luaSaveServer)"
    );

    let item_type = snap.classes.get("ItemType").expect("ItemType");
    assert!(
        item_type.methods.contains("getDestroyId"),
        "ItemType:getDestroyId is a native method"
    );
    assert!(
        item_type.methods.contains("getFluidSource"),
        "ItemType:getFluidSource is a native method"
    );
    assert!(
        item_type.methods.contains("getArticle"),
        "ItemType:getArticle is a native method (R1)"
    );
    assert!(
        item_type.methods.contains("getPluralName"),
        "ItemType:getPluralName is a native method (R1)"
    );
    assert!(
        item_type.methods.contains("getWeight"),
        "ItemType:getWeight is a native method (R1)"
    );
    assert!(
        item_type.methods.contains("isContainer"),
        "ItemType:isContainer is a native method (R1)"
    );

    let action = snap.classes.get("Action").expect("Action");
    assert!(
        action.methods.contains("allowFarUse"),
        "Action:allowFarUse is a ctor-instance method"
    );

    assert!(
        matches!(
            snap.constants.get("SKILL_FISHING"),
            Some(ConstantValue::Integer(6))
        ),
        "SKILL_FISHING must be generated as a constant"
    );

    // E1 — `other-actions-plan.md`: 772 sequential fluids, talk, sound, coins.
    assert!(
        matches!(
            snap.constants.get("FLUID_WATER"),
            Some(ConstantValue::Integer(1))
        ),
        "FLUID_WATER must be 1 (const.h:95)"
    );
    assert!(
        matches!(
            snap.constants.get("TALKTYPE_SAY"),
            Some(ConstantValue::Integer(1))
        ),
        "TALKTYPE_SAY must be 1 (const.h:62)"
    );
    assert!(
        matches!(
            snap.constants.get("CONST_ME_SOUND_YELLOW"),
            Some(ConstantValue::Integer(22))
        ),
        "CONST_ME_SOUND_YELLOW must be 22 (const.h:32)"
    );
    assert!(
        matches!(
            snap.constants.get("ITEM_GOLD_COIN"),
            Some(ConstantValue::Integer(3031))
        ),
        "ITEM_GOLD_COIN must be 3031"
    );

    assert!(
        snap.functions.contains("doTargetCombatHealth"),
        "doTargetCombatHealth is a free function"
    );

    let player = snap.classes.get("Player").expect("Player");
    assert_eq!(player.base.as_deref(), Some("Creature"));
    let container = snap.classes.get("Container").expect("Container");
    assert_eq!(container.base.as_deref(), Some("Item"));
    assert!(
        container.methods.contains("addItem"),
        "Container:addItem is a native method (R2)"
    );
    assert!(
        container.methods.contains("addItemEx"),
        "Container:addItemEx is a native method (R3)"
    );
    assert!(
        container.methods.contains("remove"),
        "Container:remove is Item::remove on container userdata (R2 / onUseQuest)"
    );

    let tfs = snap.classes.get("tfs").expect("tfs");
    assert!(
        tfs.table_functions.contains("appendLog"),
        "tfs.appendLog is the stdlib-allowlist write capability"
    );

    let db = snap.classes.get("db").expect("db");
    for name in ["storeQuery", "query", "asyncQuery", "escapeString"] {
        assert!(
            db.table_functions.contains(name),
            "db.{name} is a pack SQL table function"
        );
    }
    let result = snap.classes.get("result").expect("result");
    for name in ["getNumber", "getString", "next", "free"] {
        assert!(
            result.table_functions.contains(name),
            "result.{name} is a pack SQL table function"
        );
    }
}

#[test]
fn lua_defs_committed_files_are_current() {
    let snap = snapshot();
    check_lua_defs(&default_lua_defs_dir(), &snap).expect("lua-defs/ must match emit_lua_defs");
}
