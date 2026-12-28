//! LUA-2 unit tests: a fake `ScriptContext` backs the new player read
//! methods (`getLevel` / `getAccountType` / `getVocation():getId()` /
//! `hasFlag`), exercised through the real mlua userdata bindings via
//! `with_lua_context`. This validates the read path end-to-end without
//! spinning up a full `GameWorld`.

use crate::context::{CreatureRef, with_lua_context};
use mlua::Lua;
use tfs_rust_common::{
    ScriptContainerData, ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptCylinder,
    ScriptItemData, ScriptItemId, ScriptItemRef,
};

/// Fake context returning a GM player (account type 6, level 42, vocation 1,
/// `PlayerFlag_CanTalkRedChannel` set) for creature id `1`.
struct GmPlayerCtx;

const GM_CID: ScriptCreatureId = 1;
const GM_LEVEL: i32 = 42;
const GM_ACCOUNT_TYPE: u8 = 6; // ACCOUNT_TYPE_GOD
const GM_VOCATION: i32 = 1; // Knight
const GM_FLAG: u64 = 1 << 22; // PlayerFlag_CanTalkRedChannel

impl ScriptContext for GmPlayerCtx {
    fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
        if id == GM_CID {
            Some(ScriptCreatureData {
                name: "GM".into(),
                guid: 100,
            })
        } else {
            None
        }
    }

    fn get_item(&self, _id: ScriptItemId) -> Option<ScriptItemRef> {
        None
    }

    fn get_config_string(&self, _: &str) -> Option<String> {
        None
    }

    fn get_player_level(&self, id: ScriptCreatureId) -> Option<i32> {
        (id == GM_CID).then_some(GM_LEVEL)
    }

    fn get_player_effective_skill(&self, id: ScriptCreatureId, skill: i32) -> Option<i32> {
        (id == GM_CID && (0..=6).contains(&skill)).then_some(10)
    }

    fn player_is_pz_locked(&self, id: ScriptCreatureId) -> Option<bool> {
        (id == GM_CID).then_some(false)
    }

    fn get_player_account_type(&self, id: ScriptCreatureId) -> Option<u8> {
        (id == GM_CID).then_some(GM_ACCOUNT_TYPE)
    }

    fn get_player_vocation_id(&self, id: ScriptCreatureId) -> Option<i32> {
        (id == GM_CID).then_some(GM_VOCATION)
    }

    fn player_has_flag(&self, id: ScriptCreatureId, flag: u64) -> bool {
        id == GM_CID && flag == GM_FLAG
    }

    fn player_has_learned_spell(&self, id: ScriptCreatureId, name: &str) -> bool {
        id == GM_CID && name.eq_ignore_ascii_case("Light Healing")
    }

    // The remaining trait methods keep their default-`None`/`false`/empty
    // implementations; the test only exercises the four overrides above.
    // Suppress unused-import warnings for the types the defaults reference.
    fn get_player_slot_item_id(&self, _: ScriptCreatureId, _: u8) -> Option<ScriptItemId> {
        None
    }
    fn get_item_data(&self, _: ScriptItemId) -> Option<ScriptItemData> {
        None
    }
    fn get_container_data(&self, _: ScriptItemId) -> Option<ScriptContainerData> {
        None
    }
    fn get_item_parent(&self, _: ScriptItemId) -> Option<ScriptCylinder> {
        None
    }
    fn get_item_top_parent(&self, _: ScriptItemId) -> Option<ScriptCylinder> {
        None
    }
}

#[test]
fn player_read_methods_return_gm_values_through_lua() {
    let lua = Lua::new();
    crate::userdata::register_creature_metatable(&lua).expect("creature metatable");
    crate::userdata::register_vocation_metatable(&lua).expect("vocation metatable");

    let ctx = GmPlayerCtx;
    with_lua_context(&ctx, || {
        let globals = lua.globals();
        // Bind a CreatureRef userdata to global `player`.
        let ud = lua.create_userdata(CreatureRef(GM_CID)).expect("userdata");
        globals.set("player", ud).expect("set player");

        // getLevel
        let level: i32 = lua
            .load("return player:getLevel()")
            .eval()
            .expect("getLevel");
        assert_eq!(level, GM_LEVEL);

        let fishing: Option<i32> = lua
            .load("return player:getEffectiveSkillLevel(6)")
            .eval()
            .expect("getEffectiveSkillLevel");
        assert_eq!(fishing, Some(10));

        let pz: Option<bool> = lua
            .load("return player:isPzLocked()")
            .eval()
            .expect("isPzLocked");
        assert_eq!(pz, Some(false));

        // getAccountType
        let atype: i32 = lua
            .load("return player:getAccountType()")
            .eval()
            .expect("getAccountType");
        assert_eq!(atype, i32::from(GM_ACCOUNT_TYPE));

        // getVocation():getId()
        let vid: i32 = lua
            .load("return player:getVocation():getId()")
            .eval()
            .expect("getVocation():getId()");
        assert_eq!(vid, GM_VOCATION);

        // hasFlag — set flag returns true, unset flag returns false.
        // LuaJIT (5.1) has no `<<` operator; pass the literal bit value
        // (1 << 22 == 4194304) directly.
        let has_red: bool = lua
            .load("return player:hasFlag(4194304)")
            .eval()
            .expect("hasFlag(1<<22)");
        assert!(has_red, "GM should have PlayerFlag_CanTalkRedChannel");
        let has_other: bool = lua
            .load("return player:hasFlag(1)")
            .eval()
            .expect("hasFlag(1<<0)");
        assert!(!has_other, "GM should not have flag bit 0");

        let learned: bool = lua
            .load("return player:hasLearnedSpell('Light Healing')")
            .eval()
            .expect("hasLearnedSpell known");
        assert!(learned);
        let unlearned: bool = lua
            .load("return player:hasLearnedSpell('Berserk')")
            .eval()
            .expect("hasLearnedSpell unknown");
        assert!(!unlearned);
    });
}

thread_local! {
    static CAPTURED_SAY: std::cell::RefCell<Option<(u64, String, u8)>> =
        const { std::cell::RefCell::new(None) };
}

fn capture_say_applier(
    _: &mut dyn std::any::Any,
    mutation: crate::lua_mutation::LuaMutation,
) -> crate::ScriptResult<()> {
    if let crate::lua_mutation::LuaMutation::PlayerSay {
        creature_id,
        text,
        speak_type,
        ..
    } = mutation
    {
        CAPTURED_SAY.with(|c| *c.borrow_mut() = Some((creature_id, text, speak_type)));
    }
    Ok(())
}

/// E5: `player:say` broadcasts via mutation; does not go through `player_say`.
#[test]
fn e5_player_say_emits_viewport_say_mutation() {
    CAPTURED_SAY.with(|c| *c.borrow_mut() = None);
    crate::lua_mutation::register_lua_mutation_applier(capture_say_applier);

    let lua = Lua::new();
    crate::userdata::register_creature_metatable(&lua).expect("creature");
    crate::world_scope::with_lua_mutation_scope(&mut (), || {
        with_lua_context(&GmPlayerCtx, || {
            let ud = lua.create_userdata(CreatureRef(GM_CID)).expect("ud");
            lua.globals().set("player", ud).unwrap();
            let ok: bool = lua
                .load("return player:say('Mmmh.')")
                .eval()
                .expect("say default");
            assert!(ok);
        });
    });
    let (cid, text, speak) = CAPTURED_SAY.with(|c| c.borrow().clone()).expect("mutation");
    assert_eq!(cid, GM_CID);
    assert_eq!(text, "Mmmh.");
    assert_eq!(speak, 1, "default TALKTYPE_SAY");

    CAPTURED_SAY.with(|c| *c.borrow_mut() = None);
    crate::world_scope::with_lua_mutation_scope(&mut (), || {
        with_lua_context(&GmPlayerCtx, || {
            let _: bool = lua
                .load("return player:say('Urgh!', 17)")
                .eval()
                .expect("say type");
        });
    });
    assert_eq!(
        CAPTURED_SAY.with(|c| c.borrow().as_ref().map(|t| t.2)),
        Some(17)
    );
}

/// Doors Phase 4: `getStorageValue` reads via ScriptContext; reserved
/// `setStorageValue` rejects without mutation (TFS `IS_IN_KEYRANGE`).
#[test]
fn player_get_storage_value_and_reserved_reject_through_lua() {
    use std::collections::HashMap;

    struct StorageCtx {
        map: HashMap<u32, i32>,
    }
    impl ScriptContext for StorageCtx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == GM_CID).then_some(ScriptCreatureData {
                name: "Quest".into(),
                guid: 1,
            })
        }
        fn get_item(&self, _: ScriptItemId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_player_storage_value(&self, id: ScriptCreatureId, key: u32) -> i32 {
            if id != GM_CID {
                return -1;
            }
            self.map.get(&key).copied().unwrap_or(-1)
        }
        fn get_player_slot_item_id(&self, _: ScriptCreatureId, _: u8) -> Option<ScriptItemId> {
            None
        }
        fn get_item_data(&self, _: ScriptItemId) -> Option<ScriptItemData> {
            None
        }
        fn get_container_data(&self, _: ScriptItemId) -> Option<ScriptContainerData> {
            None
        }
        fn get_item_parent(&self, _: ScriptItemId) -> Option<ScriptCylinder> {
            None
        }
        fn get_item_top_parent(&self, _: ScriptItemId) -> Option<ScriptCylinder> {
            None
        }
    }

    let lua = Lua::new();
    crate::userdata::register_creature_metatable(&lua).expect("creature metatable");

    let mut map = HashMap::new();
    map.insert(320, 5);
    let ctx = StorageCtx { map };
    with_lua_context(&ctx, || {
        let ud = lua.create_userdata(CreatureRef(GM_CID)).expect("userdata");
        lua.globals().set("player", ud).expect("set player");

        let missing: i32 = lua
            .load("return player:getStorageValue(999)")
            .eval()
            .expect("get missing");
        assert_eq!(missing, -1);

        let got: i32 = lua
            .load("return player:getStorageValue(320)")
            .eval()
            .expect("get set key");
        assert_eq!(got, 5);

        // Reserved range rejected before mutation (`const.h` PSTRG_RESERVED_RANGE).
        let reserved: bool = lua
            .load("return player:setStorageValue(10000000, 1)")
            .eval()
            .expect("reserved");
        assert!(!reserved);
    });
}

/// A no-op context (all defaults) confirms the new methods degrade
/// gracefully — `getLevel`/`getAccountType` error (player not found),
/// `getVocation` returns nil, `hasFlag` returns false — rather than panic.
struct NullCtx;

impl ScriptContext for NullCtx {
    fn get_creature(&self, _: ScriptCreatureId) -> Option<ScriptCreatureData> {
        None
    }
    fn get_item(&self, _: ScriptItemId) -> Option<ScriptItemRef> {
        None
    }
    fn get_config_string(&self, _: &str) -> Option<String> {
        None
    }
}

#[test]
fn player_read_methods_default_none_does_not_panic() {
    let lua = Lua::new();
    crate::userdata::register_creature_metatable(&lua).expect("creature metatable");
    crate::userdata::register_vocation_metatable(&lua).expect("vocation metatable");

    let ctx = NullCtx;
    with_lua_context(&ctx, || {
        let globals = lua.globals();
        let ud = lua.create_userdata(CreatureRef(99)).expect("userdata");
        globals.set("player", ud).expect("set player");

        // hasFlag → false (default), no panic. LuaJIT has no `<<`; use the
        // literal bit value (1 << 22 == 4194304).
        let flag: bool = lua
            .load("return player:hasFlag(4194304)")
            .eval()
            .expect("hasFlag");
        assert!(!flag);

        // getVocation → nil (default), no panic.
        let v: mlua::Value = lua
            .load("return player:getVocation()")
            .eval()
            .expect("getVocation");
        assert!(matches!(v, mlua::Value::Nil), "expected nil vocation");
    });
}

// ---- LUA-3 / LUA-4 tests ----

/// `getCondition` returns nil when no condition exists (default
/// `ScriptContext::get_creature_condition` returns `None`).
#[test]
fn get_condition_returns_nil_when_absent() {
    let lua = Lua::new();
    crate::userdata::register_creature_metatable(&lua).expect("creature metatable");
    crate::userdata::register_vocation_metatable(&lua).expect("vocation metatable");

    let ctx = NullCtx;
    with_lua_context(&ctx, || {
        let globals = lua.globals();
        let ud = lua.create_userdata(CreatureRef(1)).expect("userdata");
        globals.set("player", ud).expect("set player");

        // CONDITION_CHANNELMUTEDTICKS = 1<<15 = 32768, CONDITIONID_DEFAULT = -1
        let v: mlua::Value = lua
            .load("return player:getCondition(32768, -1, 7)")
            .eval()
            .expect("getCondition");
        assert!(
            matches!(v, mlua::Value::Nil),
            "expected nil for absent condition"
        );
    });
}

/// `ConditionBuilder` userdata — `setTicks` / `setParameter` accumulate
/// fields correctly. This is the regression guard for `player.lua`'s
/// `soulCondition` build (§4.1).
#[test]
fn condition_builder_set_ticks_and_params() {
    use crate::userdata::condition::ConditionBuilder;

    let mut builder = ConditionBuilder::new(32768, -1); // CHANNELMUTEDTICKS, DEFAULT
    assert_eq!(builder.ctype, 32768);
    assert_eq!(builder.cond_id, -1);
    assert_eq!(builder.sub_id, 0);
    assert_eq!(builder.ticks, 0);

    // Simulate `:setParameter(CONDITION_PARAM_SUBID, 7)` + `:setParameter(CONDITION_PARAM_TICKS, 3600000)`.
    builder.set_parameter(45, 7); // CONDITION_PARAM_SUBID
    builder.set_parameter(2, 3600000); // CONDITION_PARAM_TICKS
    assert_eq!(builder.sub_id, 7);
    assert_eq!(builder.ticks, 3600000);

    // `:setTicks` overrides ticks.
    builder.set_ticks(120000);
    assert_eq!(builder.ticks, 120000);

    // Unknown params are silently ignored (matching C++ `default: break`).
    builder.set_parameter(999, 42);
    assert_eq!(builder.sub_id, 7); // unchanged
}

/// `return_value_message` matches TVP `getReturnMessage` (`tools.cpp:982`).
#[test]
fn return_value_message_maps_known_codes() {
    use super::return_value_message;
    assert_eq!(
        return_value_message(27),
        "A player with this name is not online."
    );
    assert_eq!(return_value_message(1), "Sorry, not possible.");
    assert_eq!(return_value_message(2), "There is not enough room.");
    assert_eq!(return_value_message(36), "You are exhausted.");
    // C++ `default` — `NOERROR` (0) and unknown codes.
    assert_eq!(return_value_message(0), "Sorry, not possible.");
    assert_eq!(return_value_message(999), "Sorry, not possible.");
}

/// `Player(name)` constructor with a fake context that resolves one name.
/// Verifies the `__call` metamethod on the `Player` table produces a
/// `CreatureRef` userdata, and unknown names produce `nil`.
#[test]
fn player_constructor_resolves_by_name() {
    let lua = Lua::new();
    crate::userdata::register_creature_metatable(&lua).expect("creature metatable");
    crate::userdata::register_vocation_metatable(&lua).expect("vocation metatable");
    crate::userdata::register_condition_metatable(&lua).expect("condition metatable");

    // Register the Player table + __call metamethod (mirrors runtime.rs).
    let player_table = lua.create_table().expect("player table");
    let player_meta = lua.create_table().expect("player meta");
    let meta_fn = lua
        .create_function(|lua, (_self, name): (mlua::Value, String)| {
            let id_opt = crate::context::current_ctx(|ctx| ctx.get_player_by_name(&name)).flatten();
            match id_opt {
                Some(id) => {
                    let ud = lua.create_userdata(CreatureRef(id))?;
                    Ok(mlua::Value::UserData(ud))
                }
                None => Ok(mlua::Value::Nil),
            }
        })
        .expect("meta fn");
    player_meta.set("__call", meta_fn).expect("set __call");
    player_table
        .set_metatable(Some(player_meta))
        .expect("set Player metatable");
    lua.globals()
        .set("Player", player_table)
        .expect("set Player");

    struct NameCtx;
    impl ScriptContext for NameCtx {
        fn get_creature(&self, _: ScriptCreatureId) -> Option<ScriptCreatureData> {
            None
        }
        fn get_item(&self, _: ScriptItemId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_player_by_name(&self, name: &str) -> Option<ScriptCreatureId> {
            if name == "OnlinePlayer" {
                Some(42)
            } else {
                None
            }
        }
    }

    let ctx = NameCtx;
    with_lua_context(&ctx, || {
        // Known player → CreatureRef userdata with the right id.
        let id: u64 = lua
            .load("return Player('OnlinePlayer'):getId()")
            .eval()
            .expect("Player('OnlinePlayer')");
        assert_eq!(id, 42);

        // Unknown player → nil.
        let v: mlua::Value = lua
            .load("return Player('Nobody')")
            .eval()
            .expect("Player('Nobody')");
        assert!(
            matches!(v, mlua::Value::Nil),
            "expected nil for unknown player"
        );
    });
}

/// R4: shipped `Player()` ctor accepts userdata and numeric id (`luaPlayerCreate`).
#[test]
fn player_constructor_accepts_userdata_and_id() {
    use crate::context::with_lua_context;
    use tfs_rust_common::{
        ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptItemId, ScriptItemRef,
    };

    struct CtorCtx;
    impl ScriptContext for CtorCtx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == 42).then_some(ScriptCreatureData {
                name: "OnlinePlayer".into(),
                guid: 42,
            })
        }
        fn get_item(&self, _: ScriptItemId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_player_by_name(&self, name: &str) -> Option<ScriptCreatureId> {
            (name == "OnlinePlayer").then_some(42)
        }
        fn get_player_level(&self, id: ScriptCreatureId) -> Option<i32> {
            (id == 42).then_some(8)
        }
    }

    let runtime = crate::runtime::LuaRuntime::new().expect("runtime");
    let lua = &runtime.lua;
    let p = lua.create_userdata(CreatureRef(42)).expect("p");
    lua.globals().set("p", p).unwrap();
    with_lua_context(&CtorCtx, || {
        let via_ud: u64 = lua
            .load("return Player(p):getId()")
            .eval()
            .expect("Player(userdata)");
        assert_eq!(via_ud, 42);
        let via_id: u64 = lua
            .load("return Player(42):getId()")
            .eval()
            .expect("Player(id)");
        assert_eq!(via_id, 42);
        let nobody: mlua::Value = lua.load("return Player(99)").eval().expect("Player(99)");
        assert!(matches!(nobody, mlua::Value::Nil));
    });
}

#[test]
fn creature_constructor_resolves_by_name() {
    use crate::context::with_lua_context;
    use tfs_rust_common::{
        ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptItemId, ScriptItemRef,
    };

    struct CtorCtx;
    impl ScriptContext for CtorCtx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == 7).then_some(ScriptCreatureData {
                name: "Demon".into(),
                guid: 0,
            })
        }
        fn get_item(&self, _: ScriptItemId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_creature_by_name(&self, name: &str) -> Option<ScriptCreatureId> {
            name.eq_ignore_ascii_case("demon").then_some(7)
        }
    }

    let runtime = crate::runtime::LuaRuntime::new().expect("runtime");
    let lua = &runtime.lua;
    with_lua_context(&CtorCtx, || {
        let id: u64 = lua
            .load("return Creature('demon'):getId()")
            .eval()
            .expect("Creature(name)");
        assert_eq!(id, 7);
        let missing: mlua::Value = lua.load("return Creature('nope')").eval().expect("missing");
        assert!(matches!(missing, mlua::Value::Nil));
    });
}

thread_local! {
    static CAPTURED_TOWN: std::cell::RefCell<Option<(u64, u32)>> =
        const { std::cell::RefCell::new(None) };
}

fn capture_set_town_applier(
    _: &mut dyn std::any::Any,
    mutation: crate::lua_mutation::LuaMutation,
) -> crate::ScriptResult<()> {
    if let crate::lua_mutation::LuaMutation::PlayerSetTown {
        creature_id,
        town_id,
    } = mutation
    {
        CAPTURED_TOWN.with(|c| *c.borrow_mut() = Some((creature_id, town_id)));
    }
    Ok(())
}

/// M3: `player:setTown(Town("Thais"))` mutates town id; bad arg is `false`.
#[test]
fn m3_set_town_emits_mutation() {
    CAPTURED_TOWN.with(|c| *c.borrow_mut() = None);
    crate::lua_mutation::register_lua_mutation_applier(capture_set_town_applier);

    let runtime = crate::runtime::LuaRuntime::new().expect("runtime");
    let lua = &runtime.lua;
    let p = lua.create_userdata(CreatureRef(7)).expect("player");
    lua.globals().set("player", p).unwrap();

    struct TownSetCtx;
    impl ScriptContext for TownSetCtx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == 7).then_some(ScriptCreatureData {
                name: "Gm".into(),
                guid: 7,
            })
        }
        fn get_item(&self, _: ScriptItemId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_town_by_id(&self, town_id: u32) -> Option<tfs_rust_common::ScriptTownData> {
            (town_id == 1).then_some(tfs_rust_common::ScriptTownData {
                id: 1,
                name: "Thais".into(),
                temple: tfs_rust_common::Position::new(32369, 32241, 7),
            })
        }
        fn get_town_by_name(&self, name: &str) -> Option<tfs_rust_common::ScriptTownData> {
            name.eq_ignore_ascii_case("Thais")
                .then_some(tfs_rust_common::ScriptTownData {
                    id: 1,
                    name: "Thais".into(),
                    temple: tfs_rust_common::Position::new(32369, 32241, 7),
                })
        }
    }

    crate::world_scope::with_lua_mutation_scope(&mut (), || {
        with_lua_context(&TownSetCtx, || {
            let ok: bool = lua
                .load("return player:setTown(Town('Thais'))")
                .eval()
                .expect("setTown Thais");
            assert!(ok);
            let bad: bool = lua
                .load("return player:setTown(1)")
                .eval()
                .expect("setTown number");
            assert!(!bad);
        });
    });
    assert_eq!(CAPTURED_TOWN.with(|c| *c.borrow()), Some((7, 1)));
}

/// M3: `getMaster()` nil for wild; player userdata for summon.
#[test]
fn m3_get_master_nil_wild_player_for_summon() {
    struct MasterCtx;
    impl ScriptContext for MasterCtx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            match id {
                1 => Some(ScriptCreatureData {
                    name: "Hero".into(),
                    guid: 1,
                }),
                2 => Some(ScriptCreatureData {
                    name: "Bear".into(),
                    guid: 2,
                }),
                3 => Some(ScriptCreatureData {
                    name: "Rat".into(),
                    guid: 3,
                }),
                _ => None,
            }
        }
        fn get_item(&self, _: ScriptItemId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn is_creature_player(&self, id: ScriptCreatureId) -> bool {
            id == 1
        }
        fn get_creature_master(&self, id: ScriptCreatureId) -> Option<ScriptCreatureId> {
            (id == 2).then_some(1)
        }
    }

    let lua = Lua::new();
    crate::userdata::register_creature_metatable(&lua).expect("creature");
    with_lua_context(&MasterCtx, || {
        let summon = lua.create_userdata(CreatureRef(2)).expect("summon");
        let wild = lua.create_userdata(CreatureRef(3)).expect("wild");
        lua.globals().set("summon", summon).unwrap();
        lua.globals().set("wild", wild).unwrap();
        let wild_master: mlua::Value = lua
            .load("return wild:getMaster()")
            .eval()
            .expect("wild master");
        assert!(matches!(wild_master, mlua::Value::Nil));
        let master_id: u64 = lua
            .load("return summon:getMaster():getId()")
            .eval()
            .expect("summon master");
        assert_eq!(master_id, 1);
        let is_player: bool = lua
            .load("return summon:getMaster():isPlayer()")
            .eval()
            .expect("master isPlayer");
        assert!(is_player);
    });
}

/// Phase 3: login/firstlogin primitives through the userdata bindings.
#[test]
fn phase3_login_primitives_through_lua() {
    use tfs_rust_common::ScriptOutfit;

    struct LoginCtx;
    impl ScriptContext for LoginCtx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == GM_CID).then_some(ScriptCreatureData {
                name: "Hero".into(),
                guid: 1,
            })
        }
        fn get_item(&self, _: ScriptItemId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_player_last_login_saved(&self, id: ScriptCreatureId) -> Option<i64> {
            (id == GM_CID).then_some(1_700_000_000)
        }
        fn get_player_last_logout(&self, id: ScriptCreatureId) -> Option<i64> {
            (id == GM_CID).then_some(1_699_000_000)
        }
        fn get_player_ip(&self, id: ScriptCreatureId) -> u32 {
            if id == GM_CID {
                u32::from_le_bytes([192, 168, 1, 10])
            } else {
                0
            }
        }
        fn get_player_sex(&self, id: ScriptCreatureId) -> Option<u8> {
            (id == GM_CID).then_some(1)
        }
        fn get_player_outfit(&self, id: ScriptCreatureId) -> Option<ScriptOutfit> {
            (id == GM_CID).then_some(ScriptOutfit {
                look_type: 128,
                look_head: 78,
                look_body: 106,
                look_legs: 58,
                look_feet: 95,
                look_addons: 0,
            })
        }
        fn get_creature_max_health(&self, id: ScriptCreatureId) -> Option<i32> {
            (id == GM_CID).then_some(150)
        }
        fn get_outfit_info(&self, look_type: i32) -> Option<(String, bool)> {
            (look_type == 128).then_some(("Citizen".into(), false))
        }
    }

    let runtime = crate::runtime::LuaRuntime::new().expect("runtime");
    let lua = &runtime.lua;
    with_lua_context(&LoginCtx, || {
        let ud = lua.create_userdata(CreatureRef(GM_CID)).expect("ud");
        lua.globals().set("player", ud).unwrap();
        let last: i64 = lua
            .load("return player:getLastLoginSaved()")
            .eval()
            .expect("last login");
        assert_eq!(last, 1_700_000_000);
        let logout: i64 = lua
            .load("return player:getLastLogout()")
            .eval()
            .expect("last logout");
        assert_eq!(logout, 1_699_000_000);
        let sex: u8 = lua.load("return player:getSex()").eval().expect("sex");
        assert_eq!(sex, 1);
        let look: i32 = lua
            .load("return player:getOutfit().lookType")
            .eval()
            .expect("outfit");
        assert_eq!(look, 128);
        let uid: u64 = lua.load("return player.uid").eval().expect("uid");
        assert_eq!(uid, GM_CID);
        let hp: i32 = lua
            .load("return player:getMaxHealth()")
            .eval()
            .expect("maxhp");
        assert_eq!(hp, 150);
        let prem: i32 = lua
            .load("return Outfit(128).premium")
            .eval()
            .expect("Outfit");
        assert_eq!(prem, 0);
        let missing: mlua::Value = lua.load("return Outfit(1)").eval().expect("missing outfit");
        assert!(matches!(missing, mlua::Value::Nil));
        let ip: u32 = lua.load("return player:getIp()").eval().expect("getIp");
        assert_eq!(ip, u32::from_le_bytes([192, 168, 1, 10]));
    });
}

/// `experienceshare.lua` — `party:getLeader() == player` must compare creature ids.
#[test]
fn party_get_leader_eq_player_by_creature_id() {
    use crate::userdata::party::PartyRef;

    const LEADER: ScriptCreatureId = 42;
    const PARTY_ID: u32 = 9;

    struct PartyLeaderCtx;
    impl ScriptContext for PartyLeaderCtx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == LEADER).then_some(ScriptCreatureData {
                name: "Leader".into(),
                guid: 1,
            })
        }
        fn get_item(&self, _: ScriptItemId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_player_party_id(&self, creature_id: ScriptCreatureId) -> Option<u32> {
            (creature_id == LEADER).then_some(PARTY_ID)
        }
        fn get_party_leader(&self, party_id: u32) -> Option<ScriptCreatureId> {
            (party_id == PARTY_ID).then_some(LEADER)
        }
    }

    let runtime = crate::runtime::LuaRuntime::new().expect("runtime");
    let lua = &runtime.lua;
    with_lua_context(&PartyLeaderCtx, || {
        let player = lua.create_userdata(CreatureRef(LEADER)).expect("player");
        let party = lua.create_userdata(PartyRef(PARTY_ID)).expect("party");
        lua.globals().set("player", player).unwrap();
        lua.globals().set("party", party).unwrap();
        let is_leader: bool = lua
            .load("return party:getLeader() == player")
            .eval()
            .expect("leader eq");
        assert!(is_leader);
        let not_self: bool = lua
            .load(
                r"
                    local other = Creature(99)
                    return party:getLeader() == other
                ",
            )
            .eval()
            .expect("leader ne");
        assert!(!not_self);
    });
}
