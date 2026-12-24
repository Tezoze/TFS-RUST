//! Edited and added scripts in the shipped pack: the script an operator writes is the one that
//! runs, whatever native version the shipped one had.

#[path = "support/edited_pack.rs"]
mod edited_pack;

use std::path::{Path, PathBuf};

use edited_pack::EditedPack;
use tfs_rust_common::{DataPaths, ProtocolVersion};
use tfs_rust_lua::{
    LuaRuntime, ScriptFiles, compile_aid_move_handlers_in, compile_native_spell_combats_in,
    inject_door_tables_from_global, load_action_scripts, load_all_talkaction_scripts,
    load_data_lib, load_move_event_scripts, load_scripts_interface,
};

const VERSION: ProtocolVersion = ProtocolVersion::V772;

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn paths(pack: &EditedPack) -> DataPaths {
    DataPaths::for_version(pack.root(), VERSION)
}

/// The runtime as `run_server` prepares it for the content scripts.
fn runtime(pack: &EditedPack) -> LuaRuntime {
    let lua = LuaRuntime::new().expect("lua");
    lua.set_data_paths(paths(pack)).expect("paths");
    inject_door_tables_from_global(&lua, pack.root()).expect("tables");
    load_data_lib(&lua, pack.root()).expect("lib");
    lua.register_data_lib_native().expect("native lib");
    lua
}

#[test]
fn new_commands_and_libraries_load() {
    let pack = EditedPack::new(&[
        (
            "scripts/lib/mine.lua",
            "function greeting() return 'hello' end",
        ),
        (
            "scripts/talkactions/mine/hello.lua",
            "local t = TalkAction('!hello')\nfunction t.onSay() return greeting() end\nt:register()",
        ),
    ]);
    pack.remove("scripts/talkactions/players/online.lua");
    let mut lua = runtime(&pack);
    lua.exec_chunk("check", "assert(greeting() == 'hello')")
        .expect("new library");
    // Loading again is what `/reload talkactions` does.
    for _ in 0..2 {
        let defs = load_all_talkaction_scripts(&mut lua, pack.root()).expect("commands");
        let words: Vec<&str> = defs.iter().map(|d| d.words.as_str()).collect();
        assert!(words.contains(&"!hello") && words.contains(&"/reload"));
        assert!(!words.contains(&"!online"));
    }
}

/// Simple spells and teleports have a native version in front of Lua. It belongs to the file
/// that has the words or the action id: an added script that takes them over runs instead.
#[test]
fn an_added_script_takes_the_place_of_the_native_version() {
    let shipped = DataPaths::for_version(data(), VERSION);
    let none = ScriptFiles::default();
    let (spells, moves) = (
        compile_native_spell_combats_in(&shipped, &none),
        compile_aid_move_handlers_in(&shipped, &none),
    );
    let step = moves.first().expect("a native teleport");
    let step_type = if step.kind == tfs_rust_lua::MoveEventKind::StepIn {
        "stepin"
    } else {
        "additem"
    };
    let step_script = format!(
        "local m = MoveEvent()\nfunction m.onStepIn() return true end\nfunction m.onAddItem() return true end\nm:type('{step_type}')\nm:aid({})\nm:register()",
        step.aid
    );
    // The last file of a spell has it, the first file of an action id.
    let pack = EditedPack::new(&[
        (
            "scripts/spells/zz_my_beam.lua",
            "local s = Spell(SPELL_INSTANT)\nfunction s.onCastSpell() return true end\ns:name('My Beam')\ns:words('exevo vis lux')\ns:mana(1)\ns:register()",
        ),
        ("scripts/movements/a_step.lua", &step_script),
    ]);
    let mut lua = runtime(&pack);
    // As on `/reload`, a second time too.
    for _ in 0..2 {
        let registry = lua.load_spell_scripts(pack.root()).expect("spells");
        let (beam, _) = registry.get_instant_spell("exevo vis lux").expect("beam");
        assert_eq!((beam.name.as_str(), beam.mana), ("My Beam", 1));
        load_move_event_scripts(&mut lua, pack.root()).expect("moves");

        let scripts = lua.script_files();
        let left = compile_native_spell_combats_in(&paths(&pack), &scripts);
        assert_eq!(left.len(), spells.len() - 1);
        assert!(left.iter().all(|s| s.key != "ex,evo, vis, lux"));
        let left = compile_aid_move_handlers_in(&paths(&pack), &scripts);
        assert_eq!(left.len(), moves.len() - 1);
        let gone = (step.kind, step.aid);
        assert!(left.iter().all(|m| (m.kind, m.aid) != gone));
    }
}

/// One file in another encoding used to cost every spell.
#[test]
fn an_unreadable_spell_file_costs_only_itself() {
    let pack = EditedPack::new(&[]);
    pack.write("scripts/spells/bad.lua", b"-- n\xe3o");
    let registry = runtime(&pack)
        .load_spell_scripts(pack.root())
        .expect("spells");
    assert!(registry.instant_by_words.len() > 30);
}

#[test]
fn an_npc_can_be_added() {
    let quentin = std::fs::read_to_string(data().join("npc/scripts/quentin.lua")).unwrap();
    let bob = quentin.replace("\"Quentin\"", "\"Bob\"");
    let pack = EditedPack::new(&[("npc/scripts/bob.lua", bob.as_str())]);
    let items = tfs_rust_content::items::ItemDatabase::load_paths(&paths(&pack)).expect("items");
    let npcs = runtime(&pack)
        .load_npc_definitions(pack.root(), &items)
        .expect("npcs");
    assert!(npcs.get_by_name("Bob").is_some() && npcs.get_by_name("Quentin").is_some());
}

/// 50000-59999 is promised to operators (`docs/OWN_CONTENT.md`).
#[test]
fn shipped_content_leaves_the_operators_ids_alone() {
    let own = tfs_rust_common::data_paths::OWN_IDS;
    let mut versions: Vec<DataPaths> = [
        ProtocolVersion::V772,
        ProtocolVersion::V800,
        ProtocolVersion::V860,
        ProtocolVersion::V1098,
    ]
    .map(|v| DataPaths::for_version(data(), v))
    .to_vec();
    versions.push(DataPaths::for_version(
        data(),
        tfs_rust_common::MechanicsVersion::V740,
    ));
    for paths in versions {
        let version = paths.version();
        let items = tfs_rust_content::items::ItemDatabase::load_paths(&paths).expect("items");
        let item = items.items.keys().find(|id| own.contains(&id.get()));
        assert_eq!(item, None, "{version}");

        let mut lua = LuaRuntime::new().expect("lua");
        lua.set_data_paths(paths).expect("paths");
        inject_door_tables_from_global(&lua, &data()).expect("tables");
        load_data_lib(&lua, &data()).expect("lib");
        lua.register_data_lib_native().expect("native lib");
        let actions = load_action_scripts(&mut lua, &data()).expect("actions");
        let moves = load_move_event_scripts(&mut lua, &data()).expect("moves");
        let ids = actions
            .iter()
            .flat_map(|a| [&a.item_ids, &a.action_ids, &a.unique_ids])
            .chain(
                moves
                    .iter()
                    .flat_map(|m| [&m.item_ids, &m.action_ids, &m.unique_ids]),
            );
        let taken = ids.flatten().find(|id| own.contains(id));
        assert_eq!(taken, None, "{version}");
    }
    // Storage keys have no registry. No script holds a number of the range next to the word.
    let mut folders = vec![data()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("folder").flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "lua") {
                let text = std::fs::read_to_string(&path).expect("script");
                for line in text
                    .lines()
                    .filter(|l| l.to_lowercase().contains("storage"))
                {
                    let mut numbers = line.split(|c: char| !c.is_ascii_digit());
                    let taken = numbers.any(|n| n.parse().is_ok_and(|n: u16| own.contains(&n)));
                    assert!(!taken, "{}: {line}", path.display());
                }
            }
        }
    }
}

/// Every folder with scripts, those that stop the start on an error included.
#[test]
fn a_switched_off_script_does_not_run() {
    let pack = EditedPack::new(&[]);
    for folder in [
        "scripts",
        "scripts/lib",
        "scripts/actions",
        "scripts/movements",
        "scripts/spells",
        "scripts/weapons",
        "scripts/talkactions",
        "scripts/chatchannels",
        "scripts/creaturescripts",
        "scripts/eventcallbacks",
        "scripts/globalevents",
        "lib/core",
    ] {
        pack.write(&format!("{folder}/#off.lua"), "switched_off_ran = true");
    }
    let mut lua = runtime(&pack);
    let data = pack.root();
    load_action_scripts(&mut lua, data).expect("actions");
    load_move_event_scripts(&mut lua, data).expect("moves");
    load_all_talkaction_scripts(&mut lua, data).expect("talkactions");
    tfs_rust_lua::load_chat_channel_scripts(&mut lua, data).expect("channels");
    load_scripts_interface(&lua, data).expect("events");
    lua.load_spell_scripts(data).expect("spells");
    lua.load_weapon_scripts(data).expect("weapons");
    lua.exec_chunk("check", "assert(switched_off_ran == nil)")
        .expect("nothing ran");
}

/// The shipped poison arrow has an `onUseWeapon`; a plain one that replaces it must not keep it.
/// The same words with and without a space are one spell.
#[test]
fn a_later_weapon_or_spell_replaces_the_shipped_one_completely() {
    let pack = EditedPack::new(&[
        (
            "scripts/weapons/zz_my_arrow.lua",
            "local w = Weapon(WEAPON_AMMO)\nw:id(3448)\nw:register()",
        ),
        (
            "scripts/spells/zz_mine.lua",
            "local s = Spell(SPELL_INSTANT)\ns:name('Mine')\ns:words('ex,ura,gran')\ns:register()",
        ),
    ]);
    let mut lua = runtime(&pack);
    lua.load_weapon_scripts(pack.root()).expect("weapons");
    assert!(!lua.has_weapon_callback(3448));
    assert!(
        lua.has_weapon_callback(3449),
        "the burst arrow keeps its own"
    );
    let spells = lua.load_spell_scripts(pack.root()).expect("spells");
    let (spell, _) = spells.get_instant_spell("exura gran").expect("spell");
    assert_eq!(spell.name, "Mine");
    assert!(!spells.instant_by_name.contains_key("Intense Healing"));
}

/// The native version of a teleport goes when its script no longer registers it, and that of a
/// spell when it cannot work out a value as Lua does.
#[test]
fn a_native_version_goes_when_its_script_changes() {
    let bridge = "scripts/movements/map/rookgaard/level_2_bridge.lua";
    let light = "scripts/spells/support/light.lua";
    let read = |rel: &str| std::fs::read_to_string(data().join(rel)).unwrap();
    let pack = EditedPack::new(&[
        (
            bridge,
            &read(bridge).replace(":register()", ":type('stepin')"),
        ),
        (
            light,
            &read(light).replace("500 * 1000", "5 / 2 * 60 * 1000"),
        ),
    ]);
    let mut lua = runtime(&pack);
    lua.load_spell_scripts(pack.root()).expect("spells");
    load_move_event_scripts(&mut lua, pack.root()).expect("moves");
    let scripts = lua.script_files();
    let moves = compile_aid_move_handlers_in(&paths(&pack), &scripts);
    assert!(moves.len() > 30 && moves.iter().all(|m| m.aid != 3051));
    let spells = compile_native_spell_combats_in(&paths(&pack), &scripts);
    assert!(spells.len() > 10 && spells.iter().all(|s| s.key != "ut,evo, lux"));
}
