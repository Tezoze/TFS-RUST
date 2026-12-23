use super::*;
use crate::combat_scripts::collect_lua_files;
use std::path::PathBuf;

fn workspace_data_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

thread_local! {
    static CAPTURED_TEXT_DIALOG: std::cell::RefCell<Option<(u16, String)>> =
        const { std::cell::RefCell::new(None) };
}

fn capture_text_dialog_applier(
    _: &mut dyn std::any::Any,
    mutation: crate::lua_mutation::LuaMutation,
) -> crate::ScriptResult<()> {
    if let crate::lua_mutation::LuaMutation::PlayerShowTextDialog {
        item_type, text, ..
    } = mutation
    {
        CAPTURED_TEXT_DIALOG.with(|c| *c.borrow_mut() = Some((item_type, text)));
    }
    Ok(())
}

/// Scratch data pack for Gap 5a policy tests. Removed on drop so a panic
/// still cleans up.
struct TempDataPack(PathBuf);

impl TempDataPack {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "tfs-gap5a-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        std::fs::create_dir_all(dir.join("lib/core")).expect("temp lib/core");
        std::fs::create_dir_all(dir.join("scripts/lib")).expect("temp scripts/lib");
        std::fs::create_dir_all(dir.join("scripts")).expect("temp scripts");
        Self(dir)
    }

    fn write(&self, rel: &str, contents: &str) {
        let path = self.0.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("temp parent");
        }
        std::fs::write(&path, contents).expect("write temp lua");
    }
}

impl Drop for TempDataPack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Gap 5 regression guard: after the full lib load stage
/// (`inject_door_tables_from_global` + `load_data_lib`), every declared
/// required global must resolve to the right kind. If this fails, the
/// data-pack load order has regressed and a tools script will hit a `nil`
/// at use-time. Fail the test (and thus boot) with the named list instead.
#[test]
fn required_data_globals_present_after_lib_load() {
    let data_root = workspace_data_root();
    if !data_root.join("scripts/functions.lua").exists() {
        eprintln!("data pack not present — skipping");
        return;
    }

    let runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    load_data_lib(&runtime, &data_root).expect("data lib");
    inject_era_formulas(&runtime, &data_root, 772).expect("era formulas");

    assert_required_data_globals(&runtime).expect("required data globals present after lib load");
}

/// Windows checkout of `data/global.lua` is CRLF. The slice must still
/// install a working `table.contains`.
#[test]
fn table_contains_injects_from_crlf_global_lua() {
    let pack = TempDataPack::new();
    pack.write(
            "defs/tools.lua",
            "return { actionIds = {}, Fields = {}, ropeSpots = {}, jungleGrass = {}, pickGrounds = {}, sandIds = {}, holeId = {}, holes = {}, corpseIds = {} }\n",
        );
    pack.write(
        "global.lua",
        "table.contains = function(array, value)\r\n\
             \tfor _, targetColumn in pairs(array) do\r\n\
             \t\tif targetColumn == value then\r\n\
             \t\t\treturn true\r\n\
             \t\tend\r\n\
             \tend\r\n\
             \treturn false\r\n\
             end\r\n\
             \r\n",
    );

    let runtime = LuaRuntime::new().expect("runtime");
    inject_door_tables_from_global(&runtime, &pack.0).expect("crlf global.lua");
    let hit: bool = runtime
        .lua
        .load("return table.contains({10, 20}, 20)")
        .eval()
        .expect("table.contains hit");
    let miss: bool = runtime
        .lua
        .load("return table.contains({10, 20}, 30)")
        .eval()
        .expect("table.contains miss");
    assert!(hit);
    assert!(!miss);
}

/// TILEP: `ice_pick.lua` does `parent:isContainer() or parent:isPlayer()`.
/// Floor parent is Tile; helpers live in `data/lib/core/tile.lua` (Phase 2).
#[test]
fn tilep_is_player_is_monster_is_npc_false_on_live_userdata() {
    use crate::userdata::tile::TileRef;

    let data_root = workspace_data_root();
    if !data_root.join("lib/core/tile.lua").exists() {
        eprintln!("data pack not present — skipping");
        return;
    }

    let runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    load_data_lib(&runtime, &data_root).expect("data lib");

    let lua = &runtime.lua;
    let tile = lua
        .create_userdata(TileRef { x: 1, y: 2, z: 7 })
        .expect("tile");
    lua.globals().set("t", tile).unwrap();
    let flags: (bool, bool, bool, bool) = lua
        .load("return t:isContainer(), t:isPlayer(), t:isMonster(), t:isNpc()")
        .eval()
        .expect("Tile class helpers");
    assert_eq!(flags, (false, false, false, false));
    let ice_pick: bool = lua
        .load("return t:isContainer() or t:isPlayer()")
        .eval()
        .expect("ice_pick parent guard");
    assert!(!ice_pick);
}

/// Gap 4: `SKILL_*` engine constants survive lib load; TVP + TFS `actionIds`
/// keys live in `data/defs/tools.lua` (injected before `load_data_lib`).
#[test]
fn gap4_skill_and_destroyable_stone_present_after_lib_load() {
    let data_root = workspace_data_root();
    if !data_root.join("scripts/functions.lua").exists() {
        eprintln!("data pack not present — skipping");
        return;
    }

    let runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    load_data_lib(&runtime, &data_root).expect("data lib");
    inject_era_formulas(&runtime, &data_root, 772).expect("era formulas");

    let globals = runtime.lua.globals();
    let fishing: i32 = globals.get("SKILL_FISHING").expect("SKILL_FISHING");
    assert_eq!(fishing, 6, "enums.h skills_t SKILL_FISHING");

    let action_ids: mlua::Table = globals.get("actionIds").expect("actionIds table");
    let stone: i32 = action_ids
        .get("destroyableStone")
        .expect("actionIds.destroyableStone");
    assert_eq!(stone, 4004, "TVP destroyableStone");
    assert_eq!(action_ids.get::<i32>("sandHole").expect("sandHole"), 4002);
    assert_eq!(action_ids.get::<i32>("pickHole").expect("pickHole"), 4003);
    assert!(action_ids.get::<i32>("levelDoor").is_err());
    assert!(action_ids.get::<i32>("citizenship").is_err());
}

/// `860.lua` builds on `800.lua` (`formulas.base`): scripts see the two files merged.
#[test]
fn era_formulas_860_are_laid_over_800() {
    let data_root = workspace_data_root();
    if !data_root.join("formulas/860.lua").exists() {
        eprintln!("formulas not present — skipping");
        return;
    }
    let runtime = LuaRuntime::new().expect("runtime init");
    inject_era_formulas(&runtime, &data_root, 860).expect("860 formulas");
    let merged: bool = runtime
        .lua
        .load(
            r"local f, r = formulas, rules
               return f.base == nil
                 and f.combat.roll.randomMax == 99
                 and f.magic.berserk.mana == 115 and f.magic.berserk.levelDiv == 5
                 and f.experience.stamina.hours == 42 and f.experience.stamina.halfExpMinutes == 840
                 and r.bank.juniorLimit == 1000
                 and r.pvp.lootProtectionMs == 10000 and r.pvp.blackSkullDays == 45",
        )
        .eval()
        .expect("eval");
    assert!(merged);
}

#[test]
fn era_formulas_base_chain_merges_and_stops_on_a_loop() {
    let dir = std::env::temp_dir().join(format!("tfs_era_base_{}", std::process::id()));
    let formulas = dir.join("formulas");
    std::fs::create_dir_all(&formulas).expect("mkdir");
    std::fs::write(
        formulas.join("1.lua"),
        "formulas = { a = { x = 1, y = 2 }, list = { 1, 2, 3 }, off = { z = 1 } }\n\
         function getDefense() return 1 end\nfunction getAttackSpeed() return 1 end\n",
    )
    .expect("write");
    std::fs::write(
        formulas.join("2.lua"),
        "formulas = { base = 1, a = { y = 5 }, list = { 9 }, off = false }\n\
         rules = { bank = { juniorLimit = 7 } }\nfunction getDefense() return 2 end\n",
    )
    .expect("write");
    std::fs::write(formulas.join("3.lua"), "formulas = { base = 3 }\n").expect("write");

    let lua = mlua::Lua::new();
    crate::exec_era_formulas(&lua, &dir, 2).expect("layered");
    let merged: bool = lua
        .load(
            r"local f = formulas
              return f.base == nil and f.a.x == 1 and f.a.y == 5 and #f.list == 1
                and f.list[1] == 9 and f.off == false and rules.bank.juniorLimit == 7
                and getDefense() == 2 and getAttackSpeed() == 1",
        )
        .eval()
        .expect("eval");
    assert!(merged);

    // A file without `rules` does not keep the previous file's.
    crate::exec_era_formulas(&lua, &dir, 1).expect("flat");
    assert!(
        lua.globals()
            .get::<mlua::Value>("rules")
            .expect("rules")
            .is_nil()
    );

    assert!(crate::exec_era_formulas(&lua, &dir, 3).is_err());
    assert!(crate::exec_era_formulas(&lua, &dir, 4).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The pick and fishing numbers are 7.72 constants and live in the tool scripts; the 10.98
/// extras are gated on the client version.
#[test]
fn tool_scripts_hold_the_pick_and_fishing_numbers() {
    let scripts = workspace_data_root().join("scripts/actions");
    if !scripts.join("tools/fishing_rod.lua").exists() {
        eprintln!("data pack not present — skipping");
        return;
    }
    let read = |rel: &str| std::fs::read_to_string(scripts.join(rel)).expect(rel);

    let rod = read("tools/fishing_rod.lua");
    assert!(
        rod.contains("FISHING_DIFF = 80") && rod.contains("FISHING_PROB = 50"),
        "TestSkill (User,Fishing,80,50)"
    );
    let pick = read("tools/pick.lua");
    assert!(
        pick.contains("STONE_BREAK_CHANCE = 40") && pick.contains("STONE_MISS_DAMAGE = -50"),
        "TVP pick.lua destroyable stone"
    );
    for rel in [
        "other/change_gold.lua",
        "other/music.lua",
        "other/waterpipe.lua",
    ] {
        assert!(read(rel).contains("CLIENT_VERSION or 0"), "{rel}");
    }
}

/// Gap 7a regression guard: every `data/lib/core/*.lua` file must load
/// without error once engine class globals are registered via
/// `register_class`. Before Gap 7a, nine core lib files failed (e.g.
/// `function Tile.relocateTo(...` raised "attempt to index global 'Tile'
/// (a function value)"; `Party`/`Teleport`/`Vocation` were `nil`).
/// Gap 5a makes `load_data_lib` fatal for the whole lib stage (including
/// `scripts/lib` and top-level `scripts/*.lua`); this test remains the
/// per-file 7a guard for `data/lib/core` itself, including `core.lua`
/// under a workspace-root CWD.
#[test]
fn lib_core_files_load_with_zero_errors() {
    let data_root = workspace_data_root();
    let core_dir = data_root.join("lib/core");
    if !core_dir.exists() {
        eprintln!("data/lib/core not present — skipping");
        return;
    }

    // `core.lua` calls `dofile("data/lib/core/storages.lua")` with a
    // path relative to the process CWD — needs CWD = workspace root.
    let workspace_root = data_root.parent().expect("data/ has a parent");
    let prev_cwd = std::env::current_dir().ok();
    std::env::set_current_dir(workspace_root).expect("chdir to workspace root");

    let runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");

    let mut files: Vec<PathBuf> = Vec::new();
    collect_lua_files(&core_dir, &mut files);
    files.sort();

    let mut errors = Vec::new();
    for path in &files {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("lib_core");
        let src = std::fs::read_to_string(path).expect("read lib file");
        if let Err(e) = runtime.exec_chunk(name, &src) {
            errors.push((path.display().to_string(), e.to_string()));
        }
    }

    if let Some(prev) = prev_cwd {
        let _ = std::env::set_current_dir(prev);
    }

    assert!(
        errors.is_empty(),
        "data/lib/core load failures (Gap 7a regression): {errors:?}"
    );
}

/// Gap 7c regression guard: every `data/scripts/lib/**/*.lua` file must
/// load without error once revscript ctor globals go through
/// `register_class` and `createFunctions` is defined in `data/lib/core`.
/// Before Gap 7c, 3 of 5 failed (`create_functions.lua`,
/// `helper_constructors.lua`, `register_monster_type.lua`).
#[test]
fn scripts_lib_files_load_with_zero_failures() {
    let data_root = workspace_data_root();
    let scripts_lib_dir = data_root.join("scripts/lib");
    if !scripts_lib_dir.exists() {
        eprintln!("data/scripts/lib not present — skipping");
        return;
    }

    let workspace_root = data_root.parent().expect("data/ has a parent");
    let prev_cwd = std::env::current_dir().ok();
    std::env::set_current_dir(workspace_root).expect("chdir to workspace root");

    let runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");

    // `createFunctions` lives in `data/lib/core` (Gap 7c port; not compat.lua).
    let core_dir = data_root.join("lib/core");
    if core_dir.exists() {
        let mut core_files: Vec<PathBuf> = Vec::new();
        collect_lua_files(&core_dir, &mut core_files);
        core_files.sort();
        for path in &core_files {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("lib_core");
            let src = std::fs::read_to_string(path).expect("read core lib file");
            let _ = runtime.exec_chunk(name, &src);
        }
    }

    let mut files: Vec<PathBuf> = Vec::new();
    collect_lua_files(&scripts_lib_dir, &mut files);
    files.sort();

    let mut errors = Vec::new();
    for path in &files {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("scripts_lib");
        let src = std::fs::read_to_string(path).expect("read scripts/lib file");
        if let Err(e) = runtime.exec_chunk(name, &src) {
            errors.push((path.display().to_string(), e.to_string()));
        }
    }

    if let Some(prev) = prev_cwd {
        let _ = std::env::set_current_dir(prev);
    }

    assert!(
        errors.is_empty(),
        "data/scripts/lib load failures (Gap 7c regression): {errors:?}"
    );
}

/// Gap 5a primary guard: Phase 2 (`load_data_lib`) must return `Ok` against
/// the shipped data pack. Replaces the 10-name allowlist as the load-stage
/// check; `required_data_globals_present_after_lib_load` stays as a cheap
/// extra assertion on the tools contract.
#[test]
fn lib_stage_loads_with_zero_failures() {
    let data_root = workspace_data_root();
    if !data_root.join("lib/core").exists() {
        eprintln!("data/lib/core not present — skipping");
        return;
    }

    let runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    load_data_lib(&runtime, &data_root).expect("Phase 2 lib stage must return Ok (Gap 5a)");
}

/// Gap 5a policy: lib-stage exec errors are collected into one
/// `LibStageFailures` (not warn-and-continue, not first-error abort), and
/// `core.lua` / `lib.lua` dispatchers are skipped so a CWD-relative dofile
/// cannot brick boot under the recursive scan.
#[test]
fn lib_stage_failures_are_fatal_and_aggregated() {
    let pack = TempDataPack::new();
    pack.write("lib/core/core.lua", "error('dispatcher should not run')");
    pack.write(
        "lib/core/lib.lua",
        "error('lib.lua dispatcher should not run')",
    );
    pack.write("lib/core/ok.lua", "-- fine");
    pack.write("lib/core/broken_a.lua", "error('boom-a')");
    pack.write("lib/core/broken_b.lua", "error('boom-b')");
    pack.write("scripts/lib/ok.lua", "-- fine");
    pack.write("scripts/scarab_ok.lua", "-- fine");

    let runtime = LuaRuntime::new().expect("runtime init");
    let err =
        load_data_lib(&runtime, &pack.0).expect_err("broken lib files must fail the lib stage");
    let display = format!("{err}");
    let LuaError::LibStageFailures(failures) = err else {
        panic!("expected LibStageFailures, got {err:?}");
    };

    let names: Vec<&str> = failures
        .iter()
        .filter_map(|(p, _)| Path::new(p).file_name()?.to_str())
        .collect();
    assert!(
        names.contains(&"broken_a.lua") && names.contains(&"broken_b.lua"),
        "aggregated failures must list both broken files, got {failures:?}"
    );
    assert_eq!(
        failures.len(),
        2,
        "dispatchers and ok files must not be reported, got {failures:?}"
    );
    assert!(
        !names.iter().any(|n| *n == "core.lua" || *n == "lib.lua"),
        "dofile dispatchers must be skipped, got {failures:?}"
    );

    assert!(
        display.contains("boom-a") && display.contains("boom-b"),
        "Display must list every error, got {display}"
    );
}

#[test]
fn food_action_loads_and_registers_meat() {
    let data_root = workspace_data_root();
    let food = data_root.join("scripts/actions/other/food.lua");
    if !food.exists() {
        eprintln!("food.lua not found — skipping");
        return;
    }

    let mut runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    let defs = load_action_scripts(&mut runtime, &data_root).expect("actions load");

    let food_def = defs.iter().find(|d| d.item_ids.contains(&3577));
    assert!(
        food_def.is_some(),
        "expected food.lua to register meat id 2666; got {} defs",
        defs.len()
    );
    assert!(
        food_def.unwrap().on_use.is_some(),
        "food action must have onUse"
    );
}

#[test]
fn map_quests_action_is_utf8_and_loads() {
    let data_root = workspace_data_root();
    let path = data_root.join("scripts/actions/map/quests.lua");
    if !path.exists() {
        eprintln!("map/quests.lua not found — skipping");
        return;
    }
    let bytes = std::fs::read(&path).expect("read quests.lua");
    assert!(
        std::str::from_utf8(&bytes).is_ok(),
        "quests.lua must be UTF-8"
    );

    let mut runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    let _ = load_data_lib(&runtime, &data_root);
    runtime
        .load_action_script(path.to_str().expect("utf8 path"))
        .expect("quests.lua should load");
}

/// All 9 `data/scripts/actions/tools/*.lua` must load and register their
/// item ids, including `fishing_rod.lua` (`Action:allowFarUse`).
#[test]
fn tools_scripts_load_and_register() {
    let data_root = workspace_data_root();
    let tools_dir = data_root.join("scripts/actions/tools");
    if !tools_dir.exists() {
        eprintln!("tools dir not found — skipping");
        return;
    }

    let mut runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    load_data_lib(&runtime, &data_root).expect("data lib");

    let mut lua_files: Vec<PathBuf> = Vec::new();
    collect_lua_files(&tools_dir, &mut lua_files);
    lua_files.sort();

    let mut errors = Vec::new();
    for path in &lua_files {
        let path_string = path.display().to_string();
        if let Err(e) = runtime.load_action_script(&path_string) {
            errors.push((path_string, e.to_string()));
        }
    }

    let pending = runtime.drain_pending_actions();
    assert!(errors.is_empty(), "tool script load errors: {errors:?}");

    assert_eq!(
        pending.len(),
        9,
        "expected 9 tool actions, got {}: {:?}",
        pending.len(),
        pending.iter().map(|p| &p.item_ids).collect::<Vec<_>>()
    );

    // Verify key item ids are registered (machete registers two: 2420, 2442).
    let all_ids: Vec<u16> = pending
        .iter()
        .flat_map(|p| p.item_ids.iter().copied())
        .collect();
    for expected in [
        3304u16, 3483, 3229, 3469, 3308, 3330, 3456, 3003, 3453, 3457,
    ] {
        assert!(
            all_ids.contains(&expected),
            "expected item id {expected} in tool action registrations, got {all_ids:?}"
        );
    }

    let fishing = pending.iter().find(|p| p.item_ids.contains(&3483));
    assert!(
        fishing.is_some_and(|p| p.allow_far_use),
        "fishing rod (2580) must register with allowFarUse"
    );
}

/// E1: `FLUID_*` / `TALKTYPE_SAY` / `CONST_ME_SOUND_*` / `ITEM_*_COIN` /
/// `CONDITION_PARAM_DRUNKENNESS` so `fluids.lua` and `change_gold.lua`
/// load (they previously failed on nil globals at table-build time).
#[test]
fn e1_other_action_constants_unblock_fluids_and_change_gold_load() {
    let data_root = workspace_data_root();
    let other_dir = data_root.join("scripts/actions/other");
    if !other_dir.exists() {
        eprintln!("other actions dir not found — skipping");
        return;
    }

    let mut runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    load_data_lib(&runtime, &data_root).expect("data lib");
    inject_era_formulas(&runtime, &data_root, 772).expect("era formulas");

    let globals = runtime.lua.globals();
    let get = |name: &str| {
        globals
            .get::<i32>(name)
            .unwrap_or_else(|_| panic!("{name}"))
    };
    assert_eq!(get("FLUID_WATER"), 1);
    assert_eq!(get("TALKTYPE_SAY"), 1);
    assert_eq!(get("CONST_ME_SOUND_YELLOW"), 22);
    assert_eq!(get("ITEM_GOLD_COIN"), 3031);
    assert_eq!(get("CONDITION_PARAM_DRUNKENNESS"), 55);
    assert_eq!(get("TALKTYPE_MONSTER_SAY"), 0x10);

    let mut errors = Vec::new();
    for name in [
        "fluids.lua",
        "change_gold.lua",
        "music.lua",
        "birdcage.lua",
        "used_lamp.lua",
        "create_bread.lua",
    ] {
        let path = other_dir.join(name);
        let path_string = path.display().to_string();
        if let Err(e) = runtime.load_action_script(&path_string) {
            errors.push((path_string, e.to_string()));
        }
    }
    assert!(
        errors.is_empty(),
        "E1 must unblock other-action script load: {errors:?}"
    );
}

/// 772 has no coin-exchange on use. 1098 TFS `change_gold.lua` registers coins.
#[test]
fn change_gold_registers_only_on_1098() {
    let data_root = workspace_data_root();
    let path = data_root.join("scripts/actions/other/change_gold.lua");
    if !path.exists() {
        eprintln!("change_gold.lua not found — skipping");
        return;
    }
    let path_string = path.display().to_string();

    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .lua
        .globals()
        .set("CLIENT_VERSION", 772)
        .expect("CLIENT_VERSION");
    runtime
        .load_action_script(&path_string)
        .expect("772 load change_gold");
    let pending = runtime.drain_pending_actions();
    assert!(
        !pending.iter().any(|p| p.item_ids.contains(&3031)
            || p.item_ids.contains(&3035)
            || p.item_ids.contains(&3043)),
        "772 must not register gold/platinum/crystal: {:?}",
        pending.iter().map(|p| &p.item_ids).collect::<Vec<_>>()
    );

    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .lua
        .globals()
        .set("CLIENT_VERSION", 1098)
        .expect("CLIENT_VERSION");
    runtime
        .load_action_script(&path_string)
        .expect("1098 load change_gold");
    let pending = runtime.drain_pending_actions();
    let ids: Vec<u16> = pending
        .iter()
        .flat_map(|p| p.item_ids.iter().copied())
        .collect();
    for expected in [3031u16, 3035, 3043] {
        assert!(
            ids.contains(&expected),
            "1098 change_gold must register {expected}, got {ids:?}"
        );
    }
}

/// Audit Step 7 / Tier 3: script numerics match `moveuse.cc` / `moveuse.dat`.
#[test]
fn step7_script_numerics_match_corpus() {
    let data_root = workspace_data_root();
    let other = data_root.join("scripts/actions/other");
    if !other.exists() {
        eprintln!("other actions dir not found — skipping");
        return;
    }

    let food = std::fs::read_to_string(other.join("food.lua")).expect("food.lua");
    assert!(
        food.contains(") > 1200"),
        "UseFood Cur+Add > Max (moveuse.cc:1842), got food.lua gate"
    );
    assert!(!food.contains(">= 1200"), "exact cap 1200 must be allowed");

    let birdcage = std::fs::read_to_string(other.join("birdcage.lua")).expect("birdcage.lua");
    assert!(
        birdcage.contains("<= 1") && birdcage.contains("<= 10"),
        "Fun 2976 nested Random(1) and Random(10)"
    );
    assert!(
        !birdcage.contains("math.random(100) == 1"),
        "TFS 1% empty must not remain"
    );

    let waterpipe = std::fs::read_to_string(other.join("waterpipe.lua")).expect("waterpipe.lua");
    assert!(
        waterpipe.contains("<= 90"),
        "Fun 2974 Random(90) puff on item"
    );
    assert!(
        !waterpipe.contains("math.random(3)"),
        "TFS 33/67 must not remain"
    );

    let music = std::fs::read_to_string(other.join("music.lua")).expect("music.lua");
    assert!(
        music.contains("chance = 10"),
        "didgeridoo Fun 2965 Random(10)"
    );
    assert!(
        !music.contains("chance = 20"),
        "TFS didgeridoo 20% must not remain"
    );
    assert!(
        music.contains("chance = 95"),
        "cornucopia Fun 3103 Random(95)"
    );
    assert!(
        music.contains("failItemCount = 9") && music.contains("transformOnFail = 3592"),
        "cornucopia fail: 9 grapes + Change→3592"
    );
    assert!(
        !music.contains("itemCount = 10, chance = 80"),
        "TFS 80% cornucopia keep must not remain"
    );

    let decayto = std::fs::read_to_string(other.join("decayto.lua")).expect("decayto.lua");
    assert!(
        !decayto.contains("[1873]") && !decayto.contains("[1875]"),
        "cuckoo use is time (watch.lua), not onUse toggle"
    );

    let teleport = std::fs::read_to_string(other.join("teleport.lua")).expect("teleport.lua");
    assert!(
        !teleport.contains("isPzLocked"),
        "MoveRel has no PZ-lock cancel"
    );

    let load_ids = |version: u16, file: &str| -> Vec<u16> {
        let mut runtime = LuaRuntime::new().expect("runtime");
        runtime
            .lua
            .globals()
            .set("CLIENT_VERSION", version)
            .expect("CLIENT_VERSION");
        runtime
            .load_action_script(&other.join(file).display().to_string())
            .unwrap_or_else(|e| panic!("{file} {version} load: {e}"));
        runtime
            .drain_pending_actions()
            .into_iter()
            .flat_map(|p| p.item_ids)
            .collect()
    };

    let pipe_772 = load_ids(772, "waterpipe.lua");
    assert!(pipe_772.contains(&2974), "772 waterpipe 2974: {pipe_772:?}");
    assert!(
        !pipe_772.contains(&2980),
        "772 must not register TFS pipe 2980: {pipe_772:?}"
    );
    let pipe_1098 = load_ids(1098, "waterpipe.lua");
    assert!(
        pipe_1098.contains(&2974) && pipe_1098.contains(&2980),
        "1098 registers the TFS pipe 2980: {pipe_1098:?}"
    );

    let music_772 = load_ids(772, "music.lua");
    assert!(music_772.contains(&2965), "didgeridoo 2965: {music_772:?}");
    assert!(music_772.contains(&3103), "cornucopia 3103: {music_772:?}");
    assert!(
        music_772.contains(&3257),
        "immovable horn 3257 (not grapes): {music_772:?}"
    );
    assert!(
        !music_772.contains(&2951) && !music_772.contains(&2966),
        "772 must not register bongo/war drum: {music_772:?}"
    );
    let music_1098 = load_ids(1098, "music.lua");
    assert!(
        music_1098.contains(&2951) && music_1098.contains(&2966),
        "1098 extraInstruments registers bongo/war drum: {music_1098:?}"
    );

    let decay_ids = load_ids(772, "decayto.lua");
    assert!(
        !decay_ids.contains(&1873) && !decay_ids.contains(&1876),
        "decayto must not register cuckoo: {decay_ids:?}"
    );
}

/// E3: 772 `UseWeapon` (`moveuse.cc`) is `random(1,3)==1` then `Change` in place,
/// not TFS `math.random(7)` + `Game.createItem` + `remove`.
#[test]
fn e3_destroy_item_uses_one_in_three_transform() {
    let src = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tfs-rust-core/src/tool_use.rs"),
    )
    .expect("tool_use.rs");
    assert!(
        src.contains("parity_random(1, 3)"),
        "772 UseWeapon random(1,3): native dice_1_to_3"
    );
    assert!(
        src.contains("lua_script_item_transform"),
        "772 Change via transform"
    );
    assert!(!src.contains("math.random(7)"), "TFS 1/7 must not remain");
    assert!(
        !src.contains("Game.createItem(destroyId"),
        "TFS create+remove must not remain"
    );
}

/// E2: no-target is TFS `pushThing(nullptr)` (`uid/itemid/actionid/type = 0`),
/// not nil; `isHotkey` is the 6th boolean (`Action::executeUse` `callFunction(6)`).
#[test]
fn e2_no_target_is_zero_thing_table_and_is_hotkey_boolean() {
    let runtime = LuaRuntime::new().expect("runtime init");
    let probe: mlua::Function = runtime
        .lua
        .load(
            r#"
                function(player, item, fromPosition, target, toPosition, isHotkey)
                    return type(target) == "table"
                        and target.uid == 0
                        and target.itemid == 0
                        and target.actionid == 0
                        and target.type == 0
                        and type(isHotkey) == "boolean"
                        and isHotkey == true
                end
                "#,
        )
        .eval()
        .expect("probe");
    let key = runtime.lua.create_registry_value(probe).expect("registry");
    let ok = runtime
        .call_action_on_use(&key, 1, 1, (100, 100, 7), None, None, (100, 100, 7), true)
        .expect("call");
    assert!(ok, "zero-thing table + isHotkey true");

    let probe_false: mlua::Function = runtime
        .lua
        .load(
            r"
                function(player, item, fromPosition, target, toPosition, isHotkey)
                    return target.itemid == 0 and isHotkey == false
                end
                ",
        )
        .eval()
        .expect("probe false");
    let key_false = runtime
        .lua
        .create_registry_value(probe_false)
        .expect("registry");
    let ok = runtime
        .call_action_on_use(
            &key_false,
            1,
            1,
            (100, 100, 7),
            None,
            None,
            (100, 100, 7),
            false,
        )
        .expect("call false");
    assert!(
        ok,
        "isHotkey false + target.itemid field access must not error"
    );

    let probe_item: mlua::Function = runtime
        .lua
        .load(
            r#"
                function(player, item, fromPosition, target, toPosition, isHotkey)
                    return type(target) == "userdata" and type(isHotkey) == "boolean"
                end
                "#,
        )
        .eval()
        .expect("probe item");
    let key_item = runtime
        .lua
        .create_registry_value(probe_item)
        .expect("registry");
    let ok = runtime
        .call_action_on_use(
            &key_item,
            1,
            1,
            (100, 100, 7),
            Some(1),
            None,
            (100, 100, 7),
            false,
        )
        .expect("call item");
    assert!(ok, "item target stays userdata");
}

/// Gap 3: engine verbs used by tools scripts are registered on the shipped VM.
#[test]
fn gap3_tool_lua_verbs_are_registered() {
    use crate::context::CreatureRef;

    let runtime = LuaRuntime::new().expect("runtime init");
    let lua = &runtime.lua;
    let create: String = lua
        .load("return type(Game.createItem)")
        .eval()
        .expect("Game.createItem");
    assert_eq!(create, "function");
    let health: String = lua
        .load("return type(doTargetCombatHealth)")
        .eval()
        .expect("doTargetCombatHealth");
    assert_eq!(health, "function");
    let combat: String = lua
        .load("return type(doTargetCombat)")
        .eval()
        .expect("doTargetCombat");
    assert_eq!(combat, "function");

    let p = lua.create_userdata(CreatureRef(1)).expect("player");
    lua.globals().set("p", p).unwrap();
    let tries: String = lua
        .load("return type(p.addSkillTries)")
        .eval()
        .expect("addSkillTries");
    assert_eq!(tries, "function");
    let tile = lua
        .create_userdata(crate::userdata::tile::TileRef { x: 1, y: 1, z: 7 })
        .expect("tile");
    lua.globals().set("t", tile).unwrap();
    let add: String = lua.load("return type(t.addItem)").eval().expect("addItem");
    assert_eq!(add, "function");
    let add_ex: String = lua
        .load("return type(t.addItemEx)")
        .eval()
        .expect("addItemEx");
    assert_eq!(add_ex, "function");
    let create_tile: String = lua
        .load("return type(Game.createTile)")
        .eval()
        .expect("Game.createTile");
    assert_eq!(create_tile, "function");
    let bottom: String = lua
        .load("return type(t.getBottomCreature)")
        .eval()
        .expect("getBottomCreature");
    assert_eq!(bottom, "function");
}

/// Gap 1: `Action:allowFarUse(bool)` stores `_allow_far_use` and drains onto
/// `PendingAction` / `ActionDef`. Default is `false` (C++ `Action` ctor).
#[test]
fn action_allow_far_use_drains_onto_pending() {
    let dir = std::env::temp_dir().join(format!(
        "tfs-gap1-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let path = dir.join("allow_far_use.lua");
    std::fs::write(
        &path,
        r"
            local far = Action()
            function far.onUse() return true end
            far:id(2580)
            far:allowFarUse(true)
            far:register()

            local near = Action()
            function near.onUse() return true end
            near:id(2553)
            near:register()
            ",
    )
    .expect("write probe");

    let mut runtime = LuaRuntime::new().expect("runtime init");
    runtime
        .load_action_script(&path.display().to_string())
        .expect("probe load");

    let pending = runtime.drain_pending_actions();
    assert_eq!(pending.len(), 2, "both actions must register");

    let far = pending.iter().find(|p| p.item_ids.contains(&2580)).unwrap();
    let near = pending.iter().find(|p| p.item_ids.contains(&2553)).unwrap();
    assert!(far.allow_far_use, "allowFarUse(true) must drain");
    assert!(!near.allow_far_use, "default allowFarUse is false");

    let defs: Vec<ActionDef> = pending.into_iter().map(Into::into).collect();
    assert!(
        defs.iter()
            .find(|d| d.item_ids.contains(&2580))
            .is_some_and(|d| d.allow_far_use)
    );
    assert!(
        defs.iter()
            .find(|d| d.item_ids.contains(&2553))
            .is_some_and(|d| !d.allow_far_use)
    );
}

#[test]
fn defs_doors_lua_lists_pack_ids() {
    let data_root = workspace_data_root();
    let src = std::fs::read_to_string(data_root.join("defs/doors.lua")).expect("defs/doors.lua");
    assert!(src.contains("1629"), "closed door 1629");
    assert!(src.contains("1630"), "open door 1630");
    assert!(src.contains("1628"), "locked door 1628");
    assert!(src.contains("2969"), "key 2969");
    assert!(src.contains("1642"), "closed quest 1642");
    assert!(src.contains("1646"), "closed level 1646");
}

#[test]
fn remere_key_attr_constants_are_string_aliases() {
    let runtime = LuaRuntime::new().expect("runtime init");
    let globals = runtime.lua.globals();
    let key: String = globals.get("ITEM_ATTRIBUTE_KEYNUMBER").expect("KEYNUMBER");
    let hole: String = globals
        .get("ITEM_ATTRIBUTE_KEYHOLENUMBER")
        .expect("KEYHOLE");
    assert_eq!(key, "keynumber");
    assert_eq!(hole, "keyholenumber");
    let quest_n: String = globals
        .get("ITEM_ATTRIBUTE_DOORQUESTNUMBER")
        .expect("DOORQUESTNUMBER");
    let quest_v: String = globals
        .get("ITEM_ATTRIBUTE_DOORQUESTVALUE")
        .expect("DOORQUESTVALUE");
    let level: String = globals.get("ITEM_ATTRIBUTE_DOORLEVEL").expect("DOORLEVEL");
    assert_eq!(quest_n, "doorquestnumber");
    assert_eq!(quest_v, "doorquestvalue");
    assert_eq!(level, "doorlevel");
}

/// Gap 7b — for each userdata whose class table is extended by the data
/// pack, a Lua-defined method on that class table must be **callable
/// through a live userdata instance**. This is the check that would have
/// caught the 7a-only plan (class table alone fixes *load* but not *call*).
///
/// Each row: (class global name, a live userdata value to set as `_probe`,
/// the expected return of `_probe:__gap7b_probe()`). The Lua method is
/// defined as `function <Class>.__gap7b_probe(self) return "<Class>" end`.
#[test]
fn gap7b_lua_class_method_callable_via_userdata() {
    use crate::context::{CreatureRef, ItemRef};
    use crate::userdata::combat::{CombatDef, CombatRef};
    use crate::userdata::container::ContainerRef;
    use crate::userdata::item_type::ItemTypeRef;
    use crate::userdata::position::PositionRef;
    use crate::userdata::tile::TileRef;
    use crate::userdata::vocation::VocationRef;
    use std::cell::RefCell;
    use std::rc::Rc;

    let runtime = LuaRuntime::new().expect("runtime init");
    let lua = &runtime.lua;
    let globals = lua.globals();

    // Build a live userdata of each type and expose it as `_probe`.
    // (`Tile`/`Position` constructors would also work from Lua, but going
    // through `create_userdata` avoids any ScriptContext dependency and
    // uniformly covers table-only classes like `Vocation` that have no
    // Lua constructor.)
    let tile = lua.create_userdata(TileRef { x: 1, y: 2, z: 3 }).unwrap();
    globals.set("_probe", tile).unwrap();
    let _: String = lua
        .load("function Tile.__gap7b_probe(self) return 'Tile' end return _probe:__gap7b_probe()")
        .eval()
        .expect("Tile __index fallback");

    let pos = lua
        .create_userdata(PositionRef { x: 1, y: 2, z: 3 })
        .unwrap();
    globals.set("_probe", pos).unwrap();
    let _: String = lua
            .load("function Position.__gap7b_probe(self) return 'Position' end return _probe:__gap7b_probe()")
            .eval()
            .expect("Position __index fallback");

    let item = lua.create_userdata(ItemRef(1)).unwrap();
    globals.set("_probe", item).unwrap();
    let _: String = lua
        .load("function Item.__gap7b_probe(self) return 'Item' end return _probe:__gap7b_probe()")
        .eval()
        .expect("Item __index fallback");

    let cont = lua.create_userdata(ContainerRef(1)).unwrap();
    globals.set("_probe", cont).unwrap();
    let _: String = lua
            .load("function Container.__gap7b_probe(self) return 'Container' end return _probe:__gap7b_probe()")
            .eval()
            .expect("Container __index fallback");

    let it = lua.create_userdata(ItemTypeRef(42)).unwrap();
    globals.set("_probe", it).unwrap();
    let _: String = lua
            .load("function ItemType.__gap7b_probe(self) return 'ItemType' end return _probe:__gap7b_probe()")
            .eval()
            .expect("ItemType __index fallback");

    let combat = lua
        .create_userdata(CombatRef(Rc::new(RefCell::new(CombatDef::new()))))
        .unwrap();
    globals.set("_probe", combat).unwrap();
    let _: String = lua
        .load(
            "function Combat.__gap7b_probe(self) return 'Combat' end return _probe:__gap7b_probe()",
        )
        .eval()
        .expect("Combat __index fallback");

    let voc = lua.create_userdata(VocationRef(5)).unwrap();
    globals.set("_probe", voc).unwrap();
    let _: String = lua
            .load("function Vocation.__gap7b_probe(self) return 'Vocation' end return _probe:__gap7b_probe()")
            .eval()
            .expect("Vocation __index fallback");

    let creature = lua.create_userdata(CreatureRef(1)).unwrap();
    globals.set("_probe", creature).unwrap();
    let _: String = lua
        .load(
            "function Player.__gap7b_probe(self) return 'Player' end return _probe:__gap7b_probe()",
        )
        .eval()
        .expect("CreatureRef → Player __index fallback");
}

/// Gap 7b — `CreatureRef` must reach **both** `Player` and `Creature`
/// class tables (chain `Player` → `Creature`). The previous hardcoded
/// `"Player"` fallback silently missed all 15 methods in
/// `data/lib/core/creature.lua` — this is the latent-bug regression guard.
#[test]
fn gap7b_creature_ref_reaches_creature_table() {
    use crate::context::CreatureRef;

    let runtime = LuaRuntime::new().expect("runtime init");
    let lua = &runtime.lua;
    let globals = lua.globals();

    let creature = lua.create_userdata(CreatureRef(1)).unwrap();
    globals.set("_probe", creature).unwrap();
    // Define a method ONLY on `Creature` (not `Player`); the chain must
    // fall through `Player` (nil) and find it on `Creature`.
    let got: String = lua
        .load(
            "function Creature.__gap7b_creature_only(self) return 'creature' end \
                 return _probe:__gap7b_creature_only()",
        )
        .eval()
        .expect("CreatureRef → Creature fallback");
    assert_eq!(got, "creature");
}

/// Gap 7b — a native Rust method must still win over a same-named Lua
/// method on the class table. mlua's generated `__index` checks
/// registered methods before the user `__index` fallback, so a Lua
/// override cannot silently shadow an engine method.
#[test]
fn gap7b_native_method_wins_over_lua_override() {
    use crate::userdata::item_type::ItemTypeRef;
    use crate::userdata::vocation::VocationRef;

    let runtime = LuaRuntime::new().expect("runtime init");
    let lua = &runtime.lua;
    let globals = lua.globals();

    // `ItemType:getId()` is a native method returning `this.0` (42).
    // A Lua override on the `ItemType` class table must NOT take effect.
    let it = lua.create_userdata(ItemTypeRef(42)).unwrap();
    globals.set("_probe", it).unwrap();
    lua.load("function ItemType.getId(self) return 999 end")
        .exec()
        .expect("define override");
    let got: i64 = lua
        .load("return _probe:getId()")
        .eval()
        .expect("getId call");
    assert_eq!(got, 42, "native ItemType:getId must win over Lua override");

    // Same check with `Vocation:getId()` (native returns `this.0` = 5).
    let voc = lua.create_userdata(VocationRef(5)).unwrap();
    globals.set("_probe", voc).unwrap();
    let got: i64 = lua
        .load("function Vocation.getId(self) return 999 end return _probe:getId()")
        .eval()
        .expect("Vocation getId call");
    assert_eq!(got, 5, "native Vocation:getId must win over Lua override");
}

/// E7: construction kits drop floor/house messages; house → transform + poff.
#[test]
fn e7_construction_kits_house_poff_else_blockhit_no_text() {
    let src = std::fs::read_to_string(
        workspace_data_root().join("scripts/actions/other/construction_kits.lua"),
    )
    .expect("construction_kits.lua");
    assert!(src.contains("tile:getHouse()"), "E7 getHouse");
    assert!(src.contains("CONST_ME_POFF"), "house effect 3");
    assert!(src.contains("CONST_ME_BLOCKHIT"), "else effect 4");
    assert!(
        !src.contains("You may construct"),
        "772 has no house message"
    );
    assert!(
        !src.contains("Put the construction kit"),
        "772 has no floor message"
    );
}

/// E9: native `getFormattedWorldTime`; watch ids include cuckoo, drop sundial.
#[test]
fn e9_get_formatted_world_time_and_watch_ids() {
    let data_root = workspace_data_root();
    let runtime = LuaRuntime::new().expect("runtime init");

    let lua = &runtime.lua;
    lua.globals()
        .set(
            "getWorldTime",
            lua.create_function(|_, ()| Ok(65i32)).expect("stub"),
        )
        .expect("override getWorldTime");
    let formatted: String = lua
        .load("return getFormattedWorldTime()")
        .eval()
        .expect("getFormattedWorldTime");
    assert_eq!(formatted, "1:05");

    lua.globals()
        .set(
            "getWorldTime",
            lua.create_function(|_, ()| Ok(9i32)).expect("stub"),
        )
        .expect("override getWorldTime");
    let padded: String = lua
        .load("return getFormattedWorldTime()")
        .eval()
        .expect("padded minutes");
    assert_eq!(padded, "0:09");

    let src = std::fs::read_to_string(data_root.join("scripts/actions/other/watch.lua"))
        .expect("watch.lua");
    assert!(src.contains("getFormattedWorldTime()"), "E9 time helper");
    assert!(src.contains("1877"), "cuckoo 1877");
    assert!(src.contains("1881"), "cuckoo 1881");
    assert!(!src.contains("3900"), "no sundial 3900");
}

/// R4: inject `getPlayerFlagValue` without loading `compat.lua`.
#[test]
fn r4_get_player_flag_value_uses_has_flag() {
    use crate::context::{CreatureRef, with_lua_context};
    use tfs_rust_common::{
        ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptItemId, ScriptItemRef,
    };

    const INFINITE_CAP: u64 = 1 << 20;

    struct FlagCtx;
    impl ScriptContext for FlagCtx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == 1).then_some(ScriptCreatureData {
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
        fn get_player_level(&self, id: ScriptCreatureId) -> Option<i32> {
            (id == 1).then_some(8)
        }
        fn player_has_flag(&self, id: ScriptCreatureId, flag: u64) -> bool {
            id == 1 && flag == INFINITE_CAP
        }
    }

    let data_root = workspace_data_root();
    let runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    let lua = &runtime.lua;
    let p = lua.create_userdata(CreatureRef(1)).expect("player");
    lua.globals().set("p", p).unwrap();
    with_lua_context(&FlagCtx, || {
        let via_ud: bool = lua
            .load("return getPlayerFlagValue(p, PlayerFlag_HasInfiniteCapacity)")
            .eval()
            .expect("flag via userdata");
        assert!(
            via_ud,
            "Player(userdata) must resolve for the compat wrapper"
        );
        let missing: bool = lua
            .load("return getPlayerFlagValue(p, 1)")
            .eval()
            .expect("unset flag");
        assert!(!missing);
        let via_id: bool = lua
            .load("return getPlayerFlagValue(1, PlayerFlag_HasInfiniteCapacity)")
            .eval()
            .expect("flag via id");
        assert!(via_id);
    });
}

/// E8: fluids.lua drink numbers/messages; engine stack is `addCondition` only.
#[test]
fn e8_fluids_drink_numbers_and_messages() {
    let src =
        std::fs::read_to_string(workspace_data_root().join("scripts/actions/other/fluids.lua"))
            .expect("fluids.lua");
    assert!(src.contains("drinkManaFluid"), "mana roll is native");
    assert!(src.contains("drinkLifeFluid"), "life roll is native");
    assert!(
        !src.contains("math.random(50, 150)"),
        "mana roll is not Lua math.random"
    );
    assert!(
        !src.contains("math.random(25, 75)"),
        "life roll is not Lua math.random"
    );
    assert!(src.contains("\"Mmmh.\""), "lemonade");
    assert!(src.contains("\"Gulp.\""), "milk/default");
    assert!(src.contains("\"Aah...\""), "beer/wine");
    assert!(
        src.contains("player:addCondition(drunk)"),
        "E8 stack via addCondition"
    );
    assert!(!src.contains("setEarliestSpellTime"), "no potion exhaust");
    assert!(!src.contains("CONST_ME_MAGIC_BLUE"), "no magic-blue");
    assert!(
        !src.contains("CONDITION_PARAM_DRUNKENNESS"),
        "E8 ignores drunkenness param"
    );
    assert!(!src.contains("queryAdd"), "no TFS queryAdd");
    assert!(src.contains("Game.createItem(2886"), "spill 2886");
}

/// E6: `GetSpellbook` format — vocation/learned Light Healing, Berserk `4*Level`, no ML groups.
#[test]
fn e6_spellbook_learned_filter_and_getspellbook_format() {
    use tfs_rust_common::{
        ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptInstantSpell, ScriptItemData,
        ScriptItemId, ScriptItemRef,
    };

    struct SpellbookCtx;
    impl ScriptContext for SpellbookCtx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == 1).then_some(ScriptCreatureData {
                name: "Mage".into(),
                guid: 1,
            })
        }
        fn get_item(&self, id: ScriptItemId) -> Option<ScriptItemRef> {
            Some(ScriptItemRef(id))
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_item_data(&self, id: ScriptItemId) -> Option<ScriptItemData> {
            (id == 1).then_some(ScriptItemData {
                item_type: 2175,
                count: 1,
                weight: 0,
                name: "spellbook".into(),
                action_id: 0,
                unique_id: 0,
                is_store_item: false,
                fluid_type: 0,
                sub_type: 1,
            })
        }
        fn player_has_learned_spell(&self, id: ScriptCreatureId, name: &str) -> bool {
            id == 1
                && (name.eq_ignore_ascii_case("Light Healing")
                    || name.eq_ignore_ascii_case("Berserk"))
        }
        fn list_instant_spells(&self) -> Vec<ScriptInstantSpell> {
            vec![
                ScriptInstantSpell {
                    name: "Light Healing".into(),
                    words: "ex,ura".into(),
                    level: 9,
                    magic_level: 0,
                    mana: 25,
                    mana_percent: 0,
                },
                ScriptInstantSpell {
                    name: "Berserk".into(),
                    words: "ex,ori".into(),
                    level: 35,
                    magic_level: 5,
                    mana: 0,
                    mana_percent: 80,
                },
                ScriptInstantSpell {
                    name: "Intense Healing".into(),
                    words: "ex,ura, gran".into(),
                    level: 11,
                    magic_level: 0,
                    mana: 40,
                    mana_percent: 0,
                },
                ScriptInstantSpell {
                    name: "Invite Guests".into(),
                    words: "aleta sio".into(),
                    level: 0,
                    magic_level: 0,
                    mana: 0,
                    mana_percent: 0,
                },
            ]
        }
        fn list_player_instant_spells(&self, id: ScriptCreatureId) -> Vec<ScriptInstantSpell> {
            if id != 1 {
                return Vec::new();
            }
            self.list_instant_spells()
                .into_iter()
                .filter(|s| {
                    s.name.eq_ignore_ascii_case("Light Healing")
                        || s.name.eq_ignore_ascii_case("Berserk")
                        || s.name.eq_ignore_ascii_case("Invite Guests")
                })
                .collect()
        }
    }

    CAPTURED_TEXT_DIALOG.with(|c| *c.borrow_mut() = None);
    crate::lua_mutation::register_lua_mutation_applier(capture_text_dialog_applier);

    let path = workspace_data_root().join("scripts/actions/other/spellbook.lua");
    if !path.exists() {
        eprintln!("spellbook.lua not found — skipping");
        return;
    }

    let book = |mechanics: i64| -> String {
        let mut runtime = LuaRuntime::new().expect("runtime");
        runtime
            .lua
            .globals()
            .set("MECHANICS_VERSION", mechanics)
            .expect("MECHANICS_VERSION");
        runtime
            .load_action_script(&path.display().to_string())
            .expect("load spellbook");
        let pending = runtime.drain_pending_actions();
        let action = pending
            .iter()
            .find(|p| p.item_ids.contains(&3059))
            .expect("3059 registered");
        assert!(
            !pending.iter().any(|p| p.item_ids.contains(&3101)),
            "3101 is not GetSpellbook"
        );
        let on_use = action.on_use.as_ref().expect("onUse");

        crate::world_scope::with_lua_mutation_scope(&mut (), || {
            crate::context::with_lua_context(&SpellbookCtx, || {
                runtime
                    .call_action_on_use(
                        on_use,
                        1,
                        1,
                        (100, 100, 7),
                        None,
                        None,
                        (100, 100, 7),
                        false,
                    )
                    .expect("onUse");
            });
        });

        let (item_type, text) = CAPTURED_TEXT_DIALOG
            .with(|c| c.borrow().clone())
            .expect("showTextDialog");
        assert_eq!(item_type, 2175);
        text
    };

    let text = book(772);
    assert!(
        text.contains("Spells for Level 9\n  exura - Light Healing: 25\n"),
        "Light Healing line: {text:?}"
    );
    assert!(
        text.contains("Spells for Level 35\n  exori - Berserk: 4*Level\n"),
        "Berserk 4*Level: {text:?}"
    );
    assert!(
        !text.contains("Intense Healing"),
        "unlearned absent: {text:?}"
    );
    assert!(!text.contains("Invite Guests"), "level-0 skipped: {text:?}");
    assert!(
        !text.contains("Spells for Magic Level"),
        "no ML groups: {text:?}"
    );
    assert!(
        !text.contains("80%"),
        "Berserk is not manapercent: {text:?}"
    );

    // 7.4 groups by magic level, 0 included, and still leaves the house spells out.
    assert_eq!(
        book(740),
        "Spells for Magic Level 0\n  exura - Light Healing: 25\n\n\
         Spells for Magic Level 5\n  exori - Berserk: 4*Level\n\n"
    );
}
