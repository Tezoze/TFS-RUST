use super::*;
use crate::actions::load_data_lib;
use std::path::PathBuf;

/// Lua `EVENT_CALLBACK_ONLOOK` (`event_callbacks.lua`).
const EVENT_CALLBACK_ONLOOK: i32 = 9;
const EVENT_CALLBACK_ONMOVEITEM: i32 = 16;
const EVENT_CALLBACK_ONITEMMOVED: i32 = 17;
const EVENT_CALLBACK_ONREPORTBUG: i32 = 19;
const EVENT_CALLBACK_ONDROPLOOT: i32 = 24;
const EVENT_CALLBACK_ONSPAWN: i32 = 25;

fn workspace_data_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

struct TempDataPack(PathBuf);

impl TempDataPack {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "tfs-scripts-iface-{}-{}",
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

    fn install_event_callbacks(&self) {
        let src = workspace_data_root().join("scripts/lib/event_callbacks.lua");
        let dst = self.0.join("scripts/lib/event_callbacks.lua");
        std::fs::copy(&src, &dst).expect("copy event_callbacks.lua");
    }
}

impl Drop for TempDataPack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn has_event_callback(runtime: &LuaRuntime, ty: i32) -> bool {
    runtime.has_event_callback(ty)
}

fn eval_bool(runtime: &LuaRuntime, chunk: &str) -> bool {
    runtime.lua.load(chunk).eval().expect("eval bool")
}

/// After lib load only: spawn bus is empty, `hasEventCallback` does not error.
#[test]
fn has_event_callback_false_after_lib_load_only() {
    let data_root = workspace_data_root();
    if !data_root.join("scripts/lib/event_callbacks.lua").exists() {
        eprintln!("data pack not present — skipping");
        return;
    }

    let runtime = LuaRuntime::new().expect("runtime init");
    load_data_lib(&runtime, &data_root).expect("data lib");
    assert!(
        !has_event_callback(&runtime, EVENT_CALLBACK_ONSPAWN),
        "no onSpawn registration before scripts-interface scan"
    );
}

/// Missing `scripts/eventcallbacks/` is not an error; bus stays empty after the scan.
#[test]
fn missing_eventcallbacks_dir_is_ok() {
    if !workspace_data_root()
        .join("scripts/lib/event_callbacks.lua")
        .exists()
    {
        eprintln!("data pack not present — skipping");
        return;
    }

    let pack = TempDataPack::new();
    pack.install_event_callbacks();
    assert!(
        !pack.0.join("scripts/eventcallbacks").exists(),
        "fixture must not create scripts/eventcallbacks/"
    );

    let runtime = LuaRuntime::new().expect("runtime init");
    load_data_lib(&runtime, &pack.0).expect("data lib");
    load_scripts_interface(&runtime, &pack.0).expect("scripts interface");
    assert!(
        !has_event_callback(&runtime, EVENT_CALLBACK_ONSPAWN),
        "ONSPAWN must stay unregistered without eventcallbacks/"
    );
    assert!(
        eval_bool(&runtime, "return isScriptsInterface() == false"),
        "isScriptsInterface must be false after the scan"
    );
}

/// A one-liner registers `onSpawn`.
#[test]
fn a_callback_registers() {
    let pack = TempDataPack::new();
    pack.install_event_callbacks();
    pack.write(
        "scripts/eventcallbacks/monster/rarity.lua",
        "local ec = EventCallback\n\
             ec.onSpawn = function() return true end\n\
             ec:register()\n",
    );

    let runtime = LuaRuntime::new().expect("runtime init");
    load_data_lib(&runtime, &pack.0).expect("data lib");
    load_scripts_interface(&runtime, &pack.0).expect("scripts interface");
    assert!(
        has_event_callback(&runtime, EVENT_CALLBACK_ONSPAWN),
        "rarity.lua must register onSpawn"
    );
}

/// A new file needs no entry anywhere: an operator adds scripts without a rebuild.
#[test]
fn a_new_script_loads() {
    let pack = TempDataPack::new();
    pack.install_event_callbacks();
    pack.write(
        "scripts/eventcallbacks/player/mine.lua",
        "local ec = EventCallback\n\
             ec.onLook = function() return true end\n\
             ec:register()\n",
    );
    pack.write(
        "scripts/globalevents/mine.lua",
        "local e = GlobalEvent(\"Mine\")\n\
             function e.onRecord(c, o) return true end\n\
             e:type(\"record\")\n\
             e:register()\n",
    );

    let runtime = LuaRuntime::new().expect("runtime init");
    load_data_lib(&runtime, &pack.0).expect("data lib");
    load_scripts_interface(&runtime, &pack.0).expect("scripts interface");
    assert!(has_event_callback(&runtime, EVENT_CALLBACK_ONLOOK));
    assert!(runtime.has_global_event("Mine"));
}

/// A typo on a reload keeps the old events.
#[test]
fn a_bad_reload_keeps_the_events() {
    let pack = TempDataPack::new();
    pack.install_event_callbacks();
    pack.write(
        "scripts/creaturescripts/mine.lua",
        "local e = CreatureEvent('Mine')\nfunction e.onLogin() return true end\ne:register()",
    );
    pack.write(
        "scripts/eventcallbacks/player/mine.lua",
        "local ec = EventCallback\nec.onLook = function() return true end\nec:register()",
    );
    let runtime = LuaRuntime::new().expect("runtime init");
    load_data_lib(&runtime, &pack.0).expect("data lib");
    load_scripts_interface(&runtime, &pack.0).expect("scripts interface");
    pack.write("scripts/creaturescripts/mine.lua", "this is not Lua");
    assert!(load_scripts_interface(&runtime, &pack.0).is_err());
    assert!(runtime.has_creature_event("Mine"));
    assert!(has_event_callback(&runtime, EVENT_CALLBACK_ONLOOK));
}

/// After the scan, `ec:register()` is a no-op (flag reset), not a nil call.
#[test]
fn register_after_scan_is_noop() {
    let pack = TempDataPack::new();
    pack.install_event_callbacks();

    let runtime = LuaRuntime::new().expect("runtime init");
    load_data_lib(&runtime, &pack.0).expect("data lib");
    load_scripts_interface(&runtime, &pack.0).expect("scripts interface");

    runtime
        .exec_chunk(
            "post_scan_register",
            "local ec = EventCallback\n\
                 ec.onSpawn = function() return true end\n\
                 ec:register()\n",
        )
        .expect("post-scan register must not error");
    assert!(
        !has_event_callback(&runtime, EVENT_CALLBACK_ONSPAWN),
        "register outside the scan must be a no-op"
    );
    assert!(
        eval_bool(&runtime, "return isScriptsInterface() == false"),
        "isScriptsInterface must be false after the scan"
    );
}

/// Shipped pack: report-bug + hunt-pressure spawn; drop-loot does not.
#[test]
fn the_shipped_event_scripts_load() {
    let data_root = workspace_data_root();
    if !data_root
        .join("scripts/eventcallbacks/player/default_onReportBug.lua")
        .exists()
    {
        eprintln!("data pack not present — skipping");
        return;
    }

    let runtime = LuaRuntime::new().expect("runtime init");
    load_data_lib(&runtime, &data_root).expect("data lib");
    load_scripts_interface(&runtime, &data_root).expect("scripts interface");
    assert!(
        has_event_callback(&runtime, EVENT_CALLBACK_ONREPORTBUG),
        "default_onReportBug.lua loads"
    );
    assert!(
        !has_event_callback(&runtime, EVENT_CALLBACK_ONMOVEITEM),
        "moveitem policy is native — moveitem.lua must not register"
    );
    assert!(
        !has_event_callback(&runtime, EVENT_CALLBACK_ONITEMMOVED),
        "onItemMoved policy is native"
    );
    assert!(
        runtime.undispatched_event_callbacks().is_empty(),
        "callbacks must have call sites: {:?}",
        runtime.undispatched_event_callbacks()
    );
    assert!(
        !has_event_callback(&runtime, EVENT_CALLBACK_ONSPAWN),
        "hunt_pressure.lua is a load-test script and must not load by default"
    );
    assert!(
        !has_event_callback(&runtime, EVENT_CALLBACK_ONDROPLOOT),
        "default_onDropLoot.lua must not load"
    );
    assert!(
        runtime.has_creature_event("PlayerLogin"),
        "login.lua must drain CreatureEvent PlayerLogin"
    );
    assert!(
        runtime.has_global_event("PlayerRecord"),
        "record.lua must drain GlobalEvent PlayerRecord"
    );
    assert!(
        !runtime.has_global_event("HuntPressure"),
        "hunt_pressure.lua is a load-test script and must not load by default"
    );
    assert!(
        !runtime.has_creature_event("DropLoot"),
        "DropLoot must not be in the CreatureEvent registry"
    );
}

/// Second `load_data_lib` must not wipe registrations (`load_spell_scripts` path).
#[test]
fn second_load_data_lib_does_not_clear_callbacks() {
    let data_root = workspace_data_root();
    if !data_root
        .join("scripts/eventcallbacks/player/default_onReportBug.lua")
        .exists()
    {
        eprintln!("data pack not present — skipping");
        return;
    }

    let runtime = LuaRuntime::new().expect("runtime init");
    load_data_lib(&runtime, &data_root).expect("data lib");
    load_scripts_interface(&runtime, &data_root).expect("scripts interface");
    assert!(has_event_callback(&runtime, EVENT_CALLBACK_ONREPORTBUG));
    load_data_lib(&runtime, &data_root).expect("second lib load is a no-op");
    assert!(
        has_event_callback(&runtime, EVENT_CALLBACK_ONREPORTBUG),
        "idempotent load_data_lib must not EventCallback:clear()"
    );
}

/// Guard resets the flag even when a file fails to exec.
#[test]
fn guard_resets_on_exec_error() {
    let pack = TempDataPack::new();
    pack.install_event_callbacks();
    pack.write(
        "scripts/eventcallbacks/monster/rarity.lua",
        "this is not valid lua {",
    );

    let runtime = LuaRuntime::new().expect("runtime init");
    load_data_lib(&runtime, &pack.0).expect("data lib");
    let err = load_scripts_interface(&runtime, &pack.0).expect_err("broken file");
    match err {
        LuaError::LibStageFailures(failures) => {
            assert!(!failures.is_empty(), "must name the broken file");
        }
        other => panic!("expected LibStageFailures, got {other}"),
    }
    assert!(
        eval_bool(&runtime, "return isScriptsInterface() == false"),
        "guard must reset after Err"
    );
}

const FORBIDDEN_GENERATORS: &[&str] = &[
    "scripts/creaturescripts/droploot.lua",
    "scripts/creaturescripts/killstatistics.lua",
    "scripts/creaturescripts/playerdeath.lua",
    "scripts/creaturescripts/regeneratestamina.lua",
    "scripts/eventcallbacks/monster/default_onDropLoot.lua",
    "scripts/eventcallbacks/player/default_onMoveItem.lua",
    "scripts/eventcallbacks/player/default_onLook.lua",
    "scripts/eventcallbacks/player/default_onLookInBattleList.lua",
];

/// Phase 6.4: shipped pack must not contain death-generator / look-double files.
#[test]
fn real_pack_has_no_forbidden_generators() {
    let data_root = workspace_data_root();
    for rel in FORBIDDEN_GENERATORS {
        let path = data_root.join(rel);
        assert!(
            !path.exists(),
            "forbidden generator still on disk: {}",
            path.display()
        );
    }
    assert!(
        !data_root
            .join("scripts/creaturescripts/logout.lua")
            .exists(),
        "logout.lua must be deleted after stamina strip"
    );
}

/// Content-data XML prefixes. Script-registry XML is forbidden (Phase 7 removed globalevents.xml).
const CONTENT_XML_PREFIXES: &[&str] = &[
    "items/",
    "XML/",
    "versions/1098/XML/",
    "raids/",
    "world/",
    "monster/monsters/",
    "npc/archive/",
];

fn collect_xml_rels(dir: &Path, rel_prefix: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if rel_prefix.is_empty() {
            name
        } else {
            format!("{rel_prefix}/{name}")
        };
        if path.is_dir() {
            collect_xml_rels(&path, &rel, out);
        } else if path.extension().is_some_and(|ext| ext == "xml") {
            out.push(rel);
        }
    }
}

/// Phase 8.8c: no script-registry XML (Phase 7 removed globalevents.xml).
#[test]
fn no_script_registry_xml_outside_content_allowlist() {
    let data_root = workspace_data_root();
    if !data_root.is_dir() {
        eprintln!("data pack not present — skipping");
        return;
    }
    let mut xmls = Vec::new();
    collect_xml_rels(&data_root, "", &mut xmls);
    xmls.sort();
    let mut unexpected = Vec::new();
    for rel in xmls {
        if !CONTENT_XML_PREFIXES.iter().any(|p| rel.starts_with(p)) {
            unexpected.push(rel);
        }
    }
    assert!(
        unexpected.is_empty(),
        "script-registry XML outside content allowlist: {unexpected:?}"
    );
}

/// `loadTestScripts = true` loads the hunt-pressure load-test scripts.
#[test]
fn load_test_scripts_load_only_when_enabled() {
    let data_root = workspace_data_root();
    if !data_root
        .join("scripts/globalevents/hunt_pressure.lua")
        .exists()
    {
        eprintln!("data pack not present — skipping");
        return;
    }
    let runtime = LuaRuntime::new().expect("runtime init");
    load_data_lib(&runtime, &data_root).expect("data lib");
    runtime.set_load_test_scripts(true);
    load_scripts_interface(&runtime, &data_root).expect("scripts interface");
    assert!(has_event_callback(&runtime, EVENT_CALLBACK_ONSPAWN));
    assert!(runtime.has_global_event("HuntPressure"));
}
