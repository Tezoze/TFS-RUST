
use super::*;

#[test]
fn area_combat_parses_square1x1() {
    // AREA_SQUARE1X1 = { {1,1,1}, {1,3,1}, {1,1,1} }
    let matrix = vec![vec![1, 1, 1], vec![1, 3, 1], vec![1, 1, 1]];
    let area = AreaCombat::from_matrix(matrix);
    assert_eq!(area.center_row, 1);
    assert_eq!(area.center_col, 1);
    let offsets = area.affected_offsets();
    assert_eq!(offsets.len(), 9); // 3x3 = 9 affected tiles (including center)
    assert!(offsets.contains(&(0, 0))); // center
    assert!(offsets.contains(&(-1, -1))); // top-left
    assert!(offsets.contains(&(1, 1))); // bottom-right
}

#[test]
fn combat_def_set_parameter_dispatches_correctly() {
    let mut def = CombatDef::new();
    def.set_parameter(COMBAT_PARAM_TYPE, 1); // COMBAT_PHYSICALDAMAGE
    assert_eq!(def.combat_type, 1);
    assert_eq!(def.resolved_combat_type(), CombatType::Physical);

    def.set_parameter(COMBAT_PARAM_AGGRESSIVE, 1);
    assert!(def.aggressive);

    def.set_parameter(COMBAT_PARAM_BLOCKARMOR, 0);
    assert!(!def.block_armor);

    def.set_parameter(COMBAT_PARAM_TARGETCASTERORTOPMOST, 1);
    assert!(def.target_caster_or_topmost);

    def.set_parameter(COMBAT_PARAM_DISPEL, 1); // CONDITION_POISON
    assert_eq!(def.dispel_type, 1);

    def.set_parameter(COMBAT_PARAM_CREATEITEM, 1487);
    assert_eq!(def.create_item, 1487);
    def.set_parameter(COMBAT_PARAM_NODAMAGE, 1);
    assert!(def.no_damage);
    def.set_parameter(COMBAT_PARAM_DISTANCEEFFECT, 4);
    assert_eq!(def.distance_effect, 4);
}

#[test]
fn diagonal_ext_area_orientation_differs_from_cardinal() {
    // Wall field: horizontal line through center (simplified).
    let primary = vec![vec![1, 3, 1]];
    // Diagonal: vertical-ish line for NW raw.
    let ext = vec![vec![1, 0, 0], vec![0, 3, 0], vec![0, 0, 1]];
    let area = AreaCombat::from_matrix(primary).with_ext_area(ext);
    assert!(area.has_ext_area());

    let north = resolve_oriented_offsets(&area, 0, -1);
    let ne = resolve_oriented_offsets(&area, 1, -1);
    let nw = resolve_oriented_offsets(&area, -1, -1);
    // Cardinal uses primary; diagonal uses ext transforms — NE ≠ NW.
    assert_ne!(ne, nw);
    // North (cardinal) uses primary rotate — not the same as NW raw ext.
    assert_ne!(north, nw);
}

#[test]
fn create_combat_area_stores_ext_area() {
    let lua = Lua::new();
    register_combat_metatable(&lua).expect("registration must succeed");
    let result: mlua::AnyUserData = lua
        .load(
            r#"
                return createCombatArea(
                    {{1, 3, 1}},
                    {{1, 0}, {0, 3}}
                )
            "#,
        )
        .eval()
        .expect("createCombatArea with ext");
    let area_ref = result.borrow::<AreaRef>().expect("AreaRef");
    let area = area_ref.0.borrow();
    assert!(area.has_ext_area());
    assert_eq!(area.ext_matrix.as_ref().unwrap().len(), 2);
}

#[test]
fn combat_def_set_callback_stores_function() {
    let mut def = CombatDef::new();
    def.set_callback(
        CALLBACK_PARAM_SKILLVALUE,
        "onGetFormulaValues".to_string(),
        None,
    );
    assert_eq!(
        def.callbacks
            .get(&CALLBACK_PARAM_SKILLVALUE)
            .unwrap()
            .function_name,
        "onGetFormulaValues"
    );
}

/// Regression: shared global name `onGetFormulaValues` must not clobber earlier
/// combats — TFS `getEvent` snapshots + clears the global (`luascript.cpp:334-360`).
#[test]
fn set_callback_snapshots_function_so_later_global_overwrite_is_ignored() {
    let lua = Lua::new();
    crate::combat_enums::register_combat_enums(&lua).expect("enums");
    register_combat_metatable(&lua).expect("register");
    // Minimal Player table so computeDamage path isn't needed — callbacks return literals.
    lua.load(
        r#"
            function onGetFormulaValues(player, level, magicLevel)
                return -100, -200
            end
            combat_a = Combat()
            combat_a:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

            function onGetFormulaValues(player, level, magicLevel)
                return -900, -1000
            end
            combat_b = Combat()
            combat_b:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")
            "#,
    )
    .exec()
    .expect("load two combats");

    let combat_a = lua
        .globals()
        .get::<mlua::AnyUserData>("combat_a")
        .expect("combat_a");
    let combat_b = lua
        .globals()
        .get::<mlua::AnyUserData>("combat_b")
        .expect("combat_b");
    let a = combat_a.borrow::<CombatRef>().expect("CombatRef a");
    let b = combat_b.borrow::<CombatRef>().expect("CombatRef b");

    let cb_a =
        a.0.borrow()
            .callbacks
            .get(&CALLBACK_PARAM_LEVELMAGICVALUE)
            .cloned()
            .expect("callback a");
    let cb_b =
        b.0.borrow()
            .callbacks
            .get(&CALLBACK_PARAM_LEVELMAGICVALUE)
            .cloned()
            .expect("callback b");

    assert!(cb_a.function.is_some());
    assert!(cb_b.function.is_some());
    // Global must be cleared after setCallback (TFS getEvent).
    let global: mlua::Value = lua.globals().get("onGetFormulaValues").expect("get");
    assert!(matches!(global, mlua::Value::Nil));

    // Invoke snapshotted functions with dummy args — returns must differ.
    let player = lua.create_userdata(CreatureRef(1)).expect("player ud");
    let (min_a, max_a): (f64, f64) = cb_a
        .function
        .as_ref()
        .unwrap()
        .call((player.clone(), 120i32, 52i32))
        .expect("call a");
    let (min_b, max_b): (f64, f64) = cb_b
        .function
        .as_ref()
        .unwrap()
        .call((player, 120i32, 52i32))
        .expect("call b");
    assert_eq!((min_a, max_a), (-100.0, -200.0));
    assert_eq!((min_b, max_b), (-900.0, -1000.0));
}

#[test]
fn create_combat_area_from_lua() {
    let lua = Lua::new();
    register_combat_metatable(&lua).expect("registration must succeed");
    crate::combat_enums::register_combat_enums(&lua).expect("enum registration must succeed");

    // Test createCombatArea with AREA_SQUARE1X1 equivalent.
    let result: mlua::AnyUserData = lua
        .load(
            r#"
                local area = createCombatArea({
                    {1, 1, 1},
                    {1, 3, 1},
                    {1, 1, 1}
                })
                return area
            "#,
        )
        .eval()
        .expect("createCombatArea must succeed");
    let area_ref = result.borrow::<AreaRef>().expect("must be AreaRef");
    let area = area_ref.0.borrow();
    assert_eq!(area.center_row, 1);
    assert_eq!(area.center_col, 1);
    assert_eq!(area.matrix.len(), 3);
    assert_eq!(area.matrix[0].len(), 3);
}

#[test]
fn combat_userdata_set_parameter_and_set_area() {
    let lua = Lua::new();
    register_combat_metatable(&lua).expect("registration must succeed");
    crate::combat_enums::register_combat_enums(&lua).expect("enum registration must succeed");

    let result: mlua::AnyUserData = lua
        .load(
            r#"
                local combat = Combat()
                combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_PHYSICALDAMAGE)
                combat:setParameter(COMBAT_PARAM_EFFECT, CONST_ME_HITAREA)
                combat:setParameter(COMBAT_PARAM_BLOCKARMOR, true)
                combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)
                local area = createCombatArea({
                    {1, 1, 1},
                    {1, 3, 1},
                    {1, 1, 1}
                })
                combat:setArea(area)
                return combat
            "#,
        )
        .eval()
        .expect("combat setup must succeed");
    let combat_ref = result.borrow::<CombatRef>().expect("must be CombatRef");
    let def = combat_ref.0.borrow();
    assert_eq!(def.combat_type, 1); // COMBAT_PHYSICALDAMAGE
    assert_eq!(def.effect, 10); // CONST_ME_HITAREA
    assert!(def.block_armor);
    assert!(def.aggressive);
    assert!(def.area.is_some());
}

/// PC-3a Phase 1: value callback invocation end-to-end.
///
/// Sets up a `Combat` with `CALLBACK_PARAM_LEVELMAGICVALUE` pointing to a
/// Lua global that calls native `player:computeDamage(...)`,
/// then invokes `combat:execute()` and verifies the callback was called with
/// the correct `(level, magic_level)` args and produced non-zero damage.
///
/// C++ reference: `ValueCallback::getMinMaxValues` — `combat.cpp:1111-1170`.
#[test]
fn value_callback_levelmagic_invokes_lua_global() {
    use crate::context::with_lua_context;
    use tfs_rust_common::{
        ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptItemRef, WeaponCombatParams,
    };

    const CID: ScriptCreatureId = 42;
    const LEVEL: i32 = 20;
    const MAGIC: i32 = 10;

    struct Ctx;
    impl ScriptContext for Ctx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == CID).then_some(ScriptCreatureData {
                name: "Test".into(),
                guid: 1,
            })
        }
        fn get_item(&self, _: ScriptCreatureId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_player_level(&self, id: ScriptCreatureId) -> Option<i32> {
            (id == CID).then_some(LEVEL)
        }
        fn get_player_magic_level(&self, id: ScriptCreatureId) -> Option<i32> {
            (id == CID).then_some(MAGIC)
        }
        fn get_player_position(&self, id: ScriptCreatureId) -> Option<tfs_rust_common::Position> {
            (id == CID).then_some(tfs_rust_common::Position {
                x: 100,
                y: 100,
                z: 7,
            })
        }
        fn get_player_weapon_combat_params(&self, _: ScriptCreatureId) -> WeaponCombatParams {
            WeaponCombatParams {
                skill: 30,
                attack: 50,
                attack_factor: 1.0,
            }
        }
    }

    let lua = Lua::new();
    register_combat_metatable(&lua).expect("combat metatable");
    crate::userdata::register_creature_metatable(&lua).expect("creature metatable");
    crate::combat_enums::register_combat_enums(&lua).expect("combat enums");
    crate::constants::register_constants(&lua).expect("constants");
    crate::runtime::register_event_script_bootstrap_with(
        &lua,
        std::rc::Rc::new(std::cell::Cell::new(false)),
    )
    .expect("bootstrap");

    crate::lua_mutation::register_lua_mutation_applier(|_, _| Ok(()));

    let ctx = Ctx;
    with_lua_context(&ctx, || {
        // Re-register applier that asserts non-zero damage from the callback.
        crate::lua_mutation::register_lua_mutation_applier(|_, mutation| {
            if let crate::lua_mutation::LuaMutation::CombatExecute { request } = mutation {
                assert!(
                    request.damage_min != 0 || request.damage_max != 0,
                    "value callback must produce non-zero damage: min={}, max={}",
                    request.damage_min,
                    request.damage_max
                );
            }
            Ok(())
        });

        let caster_ud = lua
            .create_userdata(crate::context::CreatureRef(CID))
            .expect("create caster userdata");
        lua.globals().set("caster", caster_ud).expect("set caster");

        let _: () = lua
            .load(
                r#"
                    combat = Combat()
                    combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ENERGYDAMAGE)
                    combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

                    function onGetFormulaValues(player, level, magicLevel)
                        return player:computeDamage(45, 10)
                    end

                    combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")
                "#,
            )
            .set_name("setup_combat")
            .exec()
            .expect("combat setup must succeed");

        // Execute inside a mutation scope so `call_combat_execute` can dispatch.
        // The dummy non-null pointer is fine — the test applier ignores it.
        crate::world_scope::with_lua_mutation_scope(&mut (), || {
            let _: () = lua
                .load("combat:execute(caster, nil)")
                .set_name("execute")
                .exec()
                .expect("execute with LEVELMAGIC callback must succeed");
        });
    });
}

/// PC-3a Phase 1: SKILL value callback invocation.
///
/// Verifies the SKILL callback path (`CALLBACK_PARAM_SKILLVALUE`) passes
/// `(skill, attack, factor)` from Rust to the Lua callback, mirroring
/// `berserk.lua`'s pattern.
#[test]
fn value_callback_skill_passes_weapon_params() {
    use crate::context::with_lua_context;
    use tfs_rust_common::{
        ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptItemRef, WeaponCombatParams,
    };

    const CID: ScriptCreatureId = 99;
    struct Ctx;
    impl ScriptContext for Ctx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == CID).then_some(ScriptCreatureData {
                name: "Knight".into(),
                guid: 2,
            })
        }
        fn get_item(&self, _: ScriptCreatureId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_player_level(&self, id: ScriptCreatureId) -> Option<i32> {
            (id == CID).then_some(35)
        }
        fn get_player_magic_level(&self, id: ScriptCreatureId) -> Option<i32> {
            (id == CID).then_some(0)
        }
        fn get_player_position(&self, id: ScriptCreatureId) -> Option<tfs_rust_common::Position> {
            (id == CID).then_some(tfs_rust_common::Position {
                x: 200,
                y: 200,
                z: 7,
            })
        }
        fn get_player_weapon_combat_params(&self, _: ScriptCreatureId) -> WeaponCombatParams {
            WeaponCombatParams {
                skill: 60,
                attack: 40,
                attack_factor: 1.0,
            }
        }
    }

    let lua = Lua::new();
    register_combat_metatable(&lua).expect("combat metatable");
    crate::userdata::register_creature_metatable(&lua).expect("creature metatable");
    crate::combat_enums::register_combat_enums(&lua).expect("combat enums");
    crate::constants::register_constants(&lua).expect("constants");
    crate::runtime::register_event_script_bootstrap_with(
        &lua,
        std::rc::Rc::new(std::cell::Cell::new(false)),
    )
    .expect("bootstrap");

    crate::lua_mutation::register_lua_mutation_applier(|_, mutation| {
        if let crate::lua_mutation::LuaMutation::CombatExecute { request } = mutation {
            assert!(
                request.damage_min != 0 || request.damage_max != 0,
                "SKILL callback must produce non-zero damage: min={}, max={}",
                request.damage_min,
                request.damage_max
            );
        }
        Ok(())
    });

    let ctx = Ctx;
    with_lua_context(&ctx, || {
        let caster_ud = lua
            .create_userdata(crate::context::CreatureRef(CID))
            .expect("create caster userdata");
        lua.globals().set("caster", caster_ud).expect("set caster");

        let _: () = lua
            .load(
                r#"
                    combat = Combat()
                    combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_PHYSICALDAMAGE)
                    combat:setParameter(COMBAT_PARAM_AGGRESSIVE, true)

                    function onGetSkillValues(player, skill, attack, factor)
                        return player:computeSkillDamage(80, 20, skill, false, true)
                    end

                    combat:setCallback(CALLBACK_PARAM_SKILLVALUE, "onGetSkillValues")
                "#,
            )
            .set_name("skill_callback_setup")
            .exec()
            .expect("SKILL combat setup must succeed");

        // Execute inside a mutation scope so `call_combat_execute` can dispatch.
        crate::world_scope::with_lua_mutation_scope(&mut (), || {
            let _: () = lua
                .load("combat:execute(caster, nil)")
                .set_name("skill_execute")
                .exec()
                .expect("SKILL callback execute must succeed");
        });
    });
}

/// Default (no GameWorld) still exposes ClassicProbe *ceiling* for deterministic
/// unit tests; live `GameWorld` rolls one ProbeValue (see `game_world_script`).
/// `COMBAT_FORMULA_SKILL` resolves via ClassicProbe (772 primary),
/// not TFS `getMaxWeaponDamage` 0.085. Shape still `setFormula(SKILL, …)`.
#[test]
fn formula_skill_resolves_weapon_damage_range() {
    use crate::context::with_lua_context;
    use tfs_rust_common::{
        ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptItemRef, WeaponCombatParams,
    };

    const CID: ScriptCreatureId = 77;
    struct Ctx;
    impl ScriptContext for Ctx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == CID).then_some(ScriptCreatureData {
                name: "Paladin".into(),
                guid: 3,
            })
        }
        fn get_item(&self, _: ScriptCreatureId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_player_level(&self, id: ScriptCreatureId) -> Option<i32> {
            (id == CID).then_some(50)
        }
        fn get_player_magic_level(&self, id: ScriptCreatureId) -> Option<i32> {
            (id == CID).then_some(0)
        }
        fn get_player_position(&self, id: ScriptCreatureId) -> Option<tfs_rust_common::Position> {
            (id == CID).then_some(tfs_rust_common::Position {
                x: 100,
                y: 100,
                z: 7,
            })
        }
        fn get_player_weapon_combat_params(&self, _: ScriptCreatureId) -> WeaponCombatParams {
            WeaponCombatParams {
                skill: 80,
                attack: 40,
                attack_factor: 1.0,
            }
        }
    }

    let lua = Lua::new();
    register_combat_metatable(&lua).expect("combat metatable");
    crate::userdata::register_creature_metatable(&lua).expect("creature metatable");
    crate::combat_enums::register_combat_enums(&lua).expect("combat enums");
    crate::constants::register_constants(&lua).expect("constants");
    crate::runtime::register_event_script_bootstrap_with(
        &lua,
        std::rc::Rc::new(std::cell::Cell::new(false)),
    )
    .expect("bootstrap");
    crate::lua_mutation::register_lua_mutation_applier(|_, _| Ok(()));

    let ctx = Ctx;
    with_lua_context(&ctx, || {
        // Default ScriptContext: probe ceiling (99*40*(80*5+50))/10000 = 178
        // Live GameWorld rolls one ProbeValue instead (lo==hi).
        crate::lua_mutation::register_lua_mutation_applier(|_, mutation| {
            if let crate::lua_mutation::LuaMutation::CombatExecute { request } = mutation {
                assert_eq!(request.damage_min, 0);
                assert_eq!(
                    request.damage_max, 178,
                    "default FORMULA_SKILL ceiling, got {}",
                    request.damage_max
                );
            }
            Ok(())
        });

        let caster_ud = lua
            .create_userdata(crate::context::CreatureRef(CID))
            .expect("create caster userdata");
        lua.globals().set("caster", caster_ud).expect("set caster");

        let _: () = lua
            .load(
                r#"
                    combat = Combat()
                    combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_PHYSICALDAMAGE)
                    combat:setFormula(COMBAT_FORMULA_SKILL, 0, 0, 1, 0)
                "#,
            )
            .set_name("skill_formula_setup")
            .exec()
            .expect("FORMULA_SKILL setup must succeed");
        crate::world_scope::with_lua_mutation_scope(&mut (), || {
            let _: () = lua
                .load("combat:execute(caster, nil)")
                .set_name("skill_formula_execute")
                .exec()
                .expect("FORMULA_SKILL execute must succeed");
        });
    });
}

/// PC-3a Phase 1: `Player:` method bridge via `__index` fallback.
///
/// Verifies that `CreatureRef` userdata can call native `computeDamage`.
#[test]
fn creature_ref_index_fallback_resolves_player_methods() {
    use crate::context::with_lua_context;
    use tfs_rust_common::{ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptItemRef};

    const CID: ScriptCreatureId = 7;
    struct Ctx;
    impl ScriptContext for Ctx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == CID).then_some(ScriptCreatureData {
                name: "Test".into(),
                guid: 1,
            })
        }
        fn get_item(&self, _: ScriptCreatureId) -> Option<ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_player_level(&self, id: ScriptCreatureId) -> Option<i32> {
            (id == CID).then_some(20)
        }
        fn get_player_magic_level(&self, id: ScriptCreatureId) -> Option<i32> {
            (id == CID).then_some(10)
        }
    }

    let lua = Lua::new();
    crate::userdata::register_creature_metatable(&lua).expect("creature metatable");
    crate::runtime::register_event_script_bootstrap_with(
        &lua,
        std::rc::Rc::new(std::cell::Cell::new(false)),
    )
    .expect("bootstrap");

    let ctx = Ctx;
    with_lua_context(&ctx, || {
        let ud = lua
            .create_userdata(crate::context::CreatureRef(CID))
            .expect("create userdata");
        lua.globals().set("player", ud).expect("set player");

        // Native `computeDamage` (profile coeffs). level=20, magic=10 → formula=70
        // min = (45-10)*70/100 = 24 → -24; max = (45+10)*70/100 = 38 → -38
        let (min, max): (i32, i32) = lua
            .load("return player:computeDamage(45, 10)")
            .eval()
            .expect("computeDamage should resolve as native userdata method");

        assert_eq!(min, -24, "computeDamage min");
        assert_eq!(max, -38, "computeDamage max");
    });
}
