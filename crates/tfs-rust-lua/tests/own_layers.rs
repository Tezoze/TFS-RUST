//! An operator's own folder (`config.lua` `dataLayers`) on top of the shipped pack: its scripts
//! win over shipped ones with the same id, whatever the files are called.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use tfs_rust_common::{DataPaths, ItemTypeId, ProtocolVersion};
use tfs_rust_lua::{
    LuaRuntime, MoveEventsRegistry, OwnScripts, compile_aid_move_handlers_in,
    compile_native_spell_combats_in, inject_door_tables_from_global, load_action_scripts,
    load_all_talkaction_scripts, load_data_lib, load_move_event_scripts, load_scripts_interface,
    merge_move_event_defs,
};

const VERSION: ProtocolVersion = ProtocolVersion::V772;

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

struct Own(PathBuf);

impl Own {
    fn new(files: &[(&str, &str)]) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let own = Self(std::env::temp_dir().join(format!("tfs-own-{}-{n}", std::process::id())));
        std::fs::create_dir_all(&own.0).unwrap();
        for (rel, text) in files {
            own.write(rel, text);
        }
        own
    }

    fn write(&self, rel: &str, text: &str) {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn paths(&self) -> DataPaths {
        DataPaths::for_version(data(), VERSION).with_own_layers(vec![self.0.clone()])
    }

    /// The runtime as `run_server` prepares it for the content scripts.
    fn runtime(&self) -> LuaRuntime {
        let lua = LuaRuntime::new().expect("lua");
        lua.set_data_paths(self.paths()).expect("paths");
        inject_door_tables_from_global(&lua, &data()).expect("tables");
        load_data_lib(&lua, &data()).expect("lib");
        lua.register_data_lib_native().expect("native lib");
        lua
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `scripts/actions/custom/rope.lua` sorts before the shipped `tools/rope.lua`, and the last
/// action of an id wins. Own files come last all the same.
#[test]
fn an_own_action_with_another_file_name_wins() {
    let own = Own::new(&[(
        "scripts/actions/custom/rope.lua",
        "local a = Action()\nfunction a.onUse() own_rope = true return true end\na:id(3003)\na:register()",
    )]);
    let mut lua = own.runtime();
    let defs = load_action_scripts(&mut lua, &data()).expect("actions");
    let ropes: Vec<usize> = (0..defs.len())
        .filter(|&i| defs[i].item_ids.contains(&3003))
        .collect();
    assert_eq!(ropes.len(), 2, "the shipped one is still there");
    assert_eq!(ropes[1], defs.len() - 1, "and the own one comes last");
}

#[test]
fn own_commands_and_libraries_load() {
    let own = Own::new(&[
        (
            "scripts/lib/mine.lua",
            "function greeting() return 'hello' end",
        ),
        (
            "scripts/talkactions/mine/hello.lua",
            "local t = TalkAction('!hello')\nfunction t.onSay() return greeting() end\nt:register()",
        ),
        ("removed.txt", "scripts/talkactions/players/online.lua\n"),
    ]);
    let mut lua = own.runtime();
    lua.exec_chunk("check", "assert(greeting() == 'hello')")
        .expect("own library");
    // Loading again is what `/reload talkactions` does.
    for _ in 0..2 {
        let defs = load_all_talkaction_scripts(&mut lua, &data()).expect("commands");
        let words: Vec<&str> = defs.iter().map(|d| d.words.as_str()).collect();
        assert!(words.contains(&"!hello") && words.contains(&"/reload"));
        assert!(!words.contains(&"!online"), "removed by the own folder");
    }
}

/// No entry in the Rust allowlist is needed, and a typo on a reload keeps the old events.
#[test]
fn own_event_scripts_load_and_survive_a_bad_reload() {
    let event = |name: &str| {
        format!(
            "local e = CreatureEvent('{name}')\nfunction e.onLogin() return true end\ne:register()"
        )
    };
    let own = Own::new(&[
        ("scripts/creaturescripts/mine.lua", &event("Mine")),
        ("scripts/globalevents/startup.lua", "startup_ran = true"),
    ]);
    let lua = own.runtime();
    load_scripts_interface(&lua, &data()).expect("events");
    let both =
        |lua: &LuaRuntime| lua.has_creature_event("Mine") && lua.has_creature_event("PlayerLogin");
    assert!(both(&lua));
    lua.exec_chunk("check", "assert(startup_ran == nil)")
        .expect("the server does this work itself");
    let before = lua.has_event_callback(tfs_rust_lua::EVENT_CALLBACK_ONREPORTBUG);

    own.write("scripts/creaturescripts/mine.lua", "this is not Lua");
    assert!(load_scripts_interface(&lua, &data()).is_err());
    assert!(both(&lua));
    lua.exec_chunk(
        "check",
        "assert(#EventCallbackData[EVENT_CALLBACK_ONREPORTBUG] > 0)",
    )
    .expect("callbacks are back");
    assert!(before && lua.has_event_callback(tfs_rust_lua::EVENT_CALLBACK_ONREPORTBUG));
}

/// Simple spells and teleports have a native version in front of Lua. An own script for the
/// same words or action id takes it away; nothing else changes.
#[test]
fn an_own_script_takes_the_place_of_the_native_version() {
    let shipped = DataPaths::for_version(data(), VERSION);
    let none = OwnScripts::default();
    let (spells, moves) = (
        compile_native_spell_combats_in(&shipped, &none),
        compile_aid_move_handlers_in(&shipped, &none),
    );
    let spell = spells
        .iter()
        .find(|s| s.key == "ex,evo, vis, lux")
        .expect("energy beam");
    let step = moves.first().expect("a native teleport");

    let own = Own::new(&[
        (
            "scripts/spells/custom/my_beam.lua",
            "local s = Spell(SPELL_INSTANT)\nfunction s.onCastSpell() return true end\ns:name('My Beam')\ns:words('ex,evo, vis, lux')\ns:mana(1)\ns:register()",
        ),
        (
            "scripts/movements/custom/step.lua",
            &format!(
                "local m = MoveEvent()\nfunction m.onStepIn() return true end\nfunction m.onAddItem() return true end\nm:type('{}')\nm:aid({})\nm:register()",
                if step.kind == tfs_rust_lua::MoveEventKind::StepIn {
                    "stepin"
                } else {
                    "additem"
                },
                step.aid
            ),
        ),
    ]);
    let mut lua = own.runtime();
    let registry = lua.load_spell_scripts(&data()).expect("spells");
    let beam = registry
        .get_instant_by_words("ex,evo, vis, lux")
        .expect("beam");
    assert_eq!((beam.name.as_str(), beam.mana), ("My Beam", 1));
    let defs = load_move_event_scripts(&mut lua, &data()).expect("moves");
    assert!(defs[0].action_ids.contains(&step.aid), "own ones go first");
    merge_move_event_defs(&mut MoveEventsRegistry::default(), &lua, defs);

    let scripts = lua.own_scripts();
    let left = compile_native_spell_combats_in(&own.paths(), &scripts);
    assert_eq!(left.len(), spells.len() - 1);
    assert!(left.iter().all(|s| s.key != spell.key));
    let left = compile_aid_move_handlers_in(&own.paths(), &scripts);
    assert!(
        left.iter()
            .all(|m| (m.kind, m.aid) != (step.kind, step.aid))
    );
    assert_eq!(left.len(), moves.len() - 1);
}

/// A custom map drops the Tibia map scripts; their native versions go with them.
#[test]
fn a_custom_map_drops_the_tibia_scripts() {
    let own = Own::new(&[(
        "removed.txt",
        "scripts/actions/map/\nscripts/movements/map/\nraids/\n",
    )]);
    let mut lua = own.runtime();
    let defs = load_move_event_scripts(&mut lua, &data()).expect("moves");
    // 4001 and 4005 are tool ids that work on any map (`defs/tools.lua`).
    let mut ids = defs.iter().flat_map(|d| &d.action_ids);
    assert!(ids.all(|id| (4000..5000).contains(id)));
    assert!(compile_aid_move_handlers_in(&own.paths(), &lua.own_scripts()).is_empty());
    let actions = load_action_scripts(&mut lua, &data()).expect("actions");
    assert!(actions.iter().any(|a| a.item_ids.contains(&3003)));
    assert!(!actions.iter().any(|a| a.action_ids.contains(&1014)));
}

/// One file in another encoding used to cost every spell.
#[test]
fn an_unreadable_spell_file_costs_only_itself() {
    let own = Own::new(&[]);
    own.write("scripts/spells/bad.lua", "");
    std::fs::write(own.0.join("scripts/spells/bad.lua"), b"-- n\xe3o").unwrap();
    let registry = own.runtime().load_spell_scripts(&data()).expect("spells");
    assert!(registry.instant_by_words.len() > 30);
}

#[test]
fn an_own_item_and_npc_can_be_added() {
    let own = Own::new(&[
        (
            "item_changes.ron",
            "ItemChanges(changed: [], added: [Item(id: 50000, name: \"test sword\", weight: 100)])",
        ),
        ("npc/scripts/bob.lua", ""),
    ]);
    let quentin = std::fs::read_to_string(data().join("npc/scripts/quentin.lua")).unwrap();
    own.write(
        "npc/scripts/bob.lua",
        &quentin.replace("\"Quentin\"", "\"Bob\""),
    );
    let items = tfs_rust_content::items::ItemDatabase::load_paths(&own.paths()).expect("items");
    assert!(items.items.contains_key(&ItemTypeId(50000)));
    let npcs = own
        .runtime()
        .load_npc_definitions(&data(), &items)
        .expect("npcs");
    assert!(npcs.get_by_name("Bob").is_some() && npcs.get_by_name("Quentin").is_some());
}

/// An own formula file lists only what it changes, and the last folder has the last word.
#[test]
fn own_formulas_are_laid_over_the_shipped_ones() {
    let low = Own::new(&[(
        "formulas/772.lua",
        "formulas = { combat = { defenseGateMs = 1234, roll = { skillMult = 6 } } }",
    )]);
    let high = Own::new(&[(
        "formulas/772.lua",
        "formulas = { combat = { roll = { skillMult = 7 } } }",
    )]);
    let paths = DataPaths::for_version(data(), VERSION)
        .with_own_layers(vec![low.0.clone(), high.0.clone()]);
    let lua = LuaRuntime::new().expect("lua");
    lua.set_data_paths(paths.clone()).expect("paths");
    tfs_rust_lua::inject_era_formulas(&lua, &data(), 772).expect("formulas");
    let check = "assert(formulas.combat.defenseGateMs == 1234)\n\
                 assert(formulas.combat.roll.skillMult == 7)\n\
                 assert(formulas.combat.roll.skillBase == 50, 'shipped value stays')";
    lua.exec_chunk("check", check).expect("game scripts");
    let rules = mlua::Lua::new();
    tfs_rust_lua::exec_era_formulas_in(&rules, &paths).expect("formulas");
    rules.load(check).exec().expect("server rules");
    assert_eq!(paths.problems(), Vec::<String>::new());
}

/// 50000-59999 is promised to operators (`docs/860/DATA_OVERLAYS.md`).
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
    let own = Own::new(&[]);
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
        own.write(&format!("{folder}/#off.lua"), "switched_off_ran = true");
    }
    let mut lua = own.runtime();
    load_action_scripts(&mut lua, &data()).expect("actions");
    load_move_event_scripts(&mut lua, &data()).expect("moves");
    load_all_talkaction_scripts(&mut lua, &data()).expect("talkactions");
    tfs_rust_lua::load_chat_channel_scripts(&mut lua, &data()).expect("channels");
    load_scripts_interface(&lua, &data()).expect("events");
    lua.load_spell_scripts(&data()).expect("spells");
    lua.load_weapon_scripts(&data()).expect("weapons");
    lua.exec_chunk("check", "assert(switched_off_ran == nil)")
        .expect("nothing ran");
}

/// The shipped poison arrow has an `onUseWeapon`; an own plain one must not keep it. The same
/// words with and without a space are one spell.
#[test]
fn an_own_weapon_or_spell_replaces_the_shipped_one_completely() {
    let own = Own::new(&[
        (
            "scripts/weapons/my_arrow.lua",
            "local w = Weapon(WEAPON_AMMO)\nw:id(3448)\nw:register()",
        ),
        (
            "scripts/spells/mine.lua",
            "local s = Spell(SPELL_INSTANT)\nfunction s.onCastSpell() return true end\n\
             s:name('Mine')\ns:words('ex,ura,gran')\ns:register()",
        ),
    ]);
    let mut lua = own.runtime();
    lua.load_weapon_scripts(&data()).expect("weapons");
    assert!(!lua.has_weapon_callback(3448));
    assert!(
        lua.has_weapon_callback(3449),
        "the burst arrow keeps its own"
    );
    let spells = lua.load_spell_scripts(&data()).expect("spells");
    let (spell, _) = spells.get_instant_spell("exura gran").expect("spell");
    assert_eq!(spell.name, "Mine");
}
