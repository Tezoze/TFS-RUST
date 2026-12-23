//! Scripts of the operator's own folder (`config.lua` `dataLayers`) against the server's native
//! rules: what an own script takes over runs as it is written.

use std::path::PathBuf;
use std::sync::Arc;

use tfs_rust_common::{ConnId, DataPaths, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry, load_action_scripts, load_data_lib};

use crate::creature::todo::ActionObjectRef;
use crate::cylinder::CylinderFlags;
use crate::formulas::MechanicsProfile;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::lua::scope::register_lua_mutation_hooks;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
    test_player,
};

const HERE: Position = Position {
    x: 100,
    y: 100,
    z: 7,
};
const MEAT: ItemTypeId = ItemTypeId(3577);
const SUDDEN_DEATH: ItemTypeId = ItemTypeId(3155);
const MACHETE: ItemTypeId = ItemTypeId(3308);
const JUNGLE_GRASS: ItemTypeId = ItemTypeId(3696);
/// Storage key the own scripts write to.
const RAN: u32 = 50_000;

/// A 7.72 world with the shipped scripts and `own` (file, text) on top, and a player in it.
fn world(own: &[(&str, &str)]) -> (GameWorld, CreatureId) {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("tfs-own-core-{}-{n}", std::process::id()));
    for (rel, text) in own {
        let path = folder.join(rel);
        std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
        std::fs::write(path, text).expect("script");
    }
    register_lua_mutation_hooks();
    let version = ProtocolVersion::V772;
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let layers = if own.is_empty() {
        Vec::new()
    } else {
        vec![folder.clone()]
    };
    let paths = DataPaths::for_version(&data, version).with_own_layers(layers);

    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime.set_data_paths(paths.clone()).expect("data paths");
    load_data_lib(&runtime, &data).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    let actions = load_action_scripts(&mut runtime, &data).expect("actions");
    let spells = runtime.load_spell_scripts(&data).expect("spells");
    let own_scripts = runtime.own_scripts();

    let mut world = beat_driven_test_world();
    world.mechanics.profile = MechanicsProfile::for_version(version);
    world.items_db = Arc::new(ItemDatabase::load_paths(&paths).expect("items"));
    world.spells = Arc::new(spells);
    world.native_spell_combats =
        crate::native_spell_combat::NativeSpellCombatRegistry::from_compiled(
            tfs_rust_lua::compile_native_spell_combats_in(&paths, &own_scripts),
        );
    world.own_scripts = own_scripts;
    world.tool_ids = crate::tool_use::load_in(&paths);
    let mut dispatcher = LuaEventDispatcher::new(runtime, MoveEventsRegistry::default());
    dispatcher.set_actions(crate::actions::ActionRegistry::from_defs(actions));
    world.events = std::rc::Rc::new(dispatcher);
    let globals = world.config.lua().globals();
    globals.set("learnSpells", false).expect("learnSpells");

    ensure_walkable_tile(&mut world.map, HERE, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("Caster", HERE);
    player.level = 100;
    player.skills.maglevel = 50;
    player.mana = 1000;
    player.max_mana = 1000;
    player.capacity = 1_000_000;
    let cid = insert_player(&mut world, player);
    world.map.register_creature_at(HERE, cid);
    let _ = std::fs::remove_dir_all(folder);
    (world, cid)
}

fn own_spell(words: &str) -> String {
    format!(
        "local s = Spell(SPELL_INSTANT)\n\
         function s.onCastSpell(c) c:setStorageValue({RAN}, 1) return true end\n\
         s:name(\"Own\")\ns:words(\"{words}\")\ns:mana(7)\ns:register()"
    )
}

fn mana(world: &GameWorld, cid: CreatureId) -> i32 {
    world.creatures.player(cid).expect("player").mana
}

/// Haste, a support spell, a healing spell the server compiles, a spell with a mana rule of its
/// own (`exori`: level times four), a rune maker's check for a blank rune, a house spell.
#[test]
fn an_own_spell_takes_over_whatever_the_server_does_for_its_words() {
    for (words, say) in [
        ("utani hur", "utani hur"),
        ("ex,ani, hur, up", "exani hur up"),
        ("exura", "exura"),
        ("ex,ori", "exori"),
        ("ad,ori, gran", "adori gran"),
        ("al,eta, sio", "aleta sio"),
    ] {
        let script = own_spell(words);
        let (mut world, cid) = world(&[("scripts/spells/own.lua", script.as_str())]);
        assert!(world.player_say_spell(cid, 1, say), "{words}");
        assert_eq!(world.player_get_storage(cid, RAN), 1, "{words}");
        assert_eq!(mana(&world, cid), 993, "{words}");
    }
}

fn give(world: &mut GameWorld, cid: CreatureId, item: ItemTypeId) -> ItemId {
    let id = world.items.insert(Item::new_single(item));
    if let Some(p) = world.creatures.player_mut(cid) {
        p.equipment_slots[9] = Some(id);
    }
    id
}

/// Uses `item` on whatever lies on top of `HERE`.
fn use_on_floor(world: &mut GameWorld, cid: CreatureId, item: ItemId, sprite_id: u16) {
    let target = ActionObjectRef {
        pos: HERE,
        stack_pos: 1,
        sprite_id,
        creature_id: None,
    };
    let from = Position::new(0xFFFF, 10, 0);
    let used = world.player_use_item_ex_core(ConnId(1), cid, item, target, from, None);
    assert_eq!(used, Ok(()));
}

/// As a spell script, and as an action on the rune's item id.
#[test]
fn an_own_rune_takes_over_the_native_one() {
    let spell = format!(
        "local r = Spell(SPELL_RUNE)\n\
         function r.onCastSpell(c) c:setStorageValue({RAN}, 1) return true end\n\
         r:name(\"Own\")\nr:runeId({SUDDEN_DEATH})\nr:register()"
    );
    let action = format!(
        "local a = Action()\nfunction a.onUse(p) p:setStorageValue({RAN}, 1) return true end\n\
         a:id({SUDDEN_DEATH})\na:register()"
    );
    for (file, script) in [
        ("scripts/spells/own.lua", spell),
        ("scripts/actions/own.lua", action),
    ] {
        let (mut world, cid) = world(&[(file, script.as_str())]);
        let rune = give(&mut world, cid, SUDDEN_DEATH);
        use_on_floor(&mut world, cid, rune, 99);
        assert_eq!(world.player_get_storage(cid, RAN), 1, "{file}");
    }
}

/// The machete's rule sits behind the shipped script. An own machete script that says `false`
/// must leave both in place.
#[test]
fn an_own_tool_script_can_leave_the_use_to_the_shipped_one() {
    let script = format!(
        "local a = Action()\nfunction a.onUse(p) p:setStorageValue({RAN}, 1) return false end\n\
         a:id({MACHETE})\na:register()"
    );
    let (mut world, cid) = world(&[("scripts/actions/own.lua", script.as_str())]);
    let grass = world.items.insert(Item::new_single(JUNGLE_GRASS));
    let grass = world
        .internal_add_item_to_tile(HERE, grass, CylinderFlags::NO_LIMIT)
        .expect("grass");
    let machete = give(&mut world, cid, MACHETE);
    use_on_floor(&mut world, cid, machete, JUNGLE_GRASS.get());
    assert_eq!(world.player_get_storage(cid, RAN), 1);
    let now = world.items.get(grass).map(|i| i.item_type);
    assert_ne!(now, Some(JUNGLE_GRASS), "cut");
}

/// An action on the item id of a chest must not take over the quest chests, which are bound by
/// their action id.
#[test]
fn an_own_action_on_an_item_id_leaves_quest_chests_alone() {
    let script = format!(
        "local a = Action()\nfunction a.onUse(p) p:setStorageValue({RAN}, 1) return true end\n\
         a:id(2472)\na:register()"
    );
    let (mut world, cid) = world(&[("scripts/actions/own.lua", script.as_str())]);
    for (action_id, own_ran) in [(1014, -1), (0, 1)] {
        let mut chest = Item::new_single(ItemTypeId(2472));
        chest.set_action_id(action_id);
        let chest = world.items.insert(chest);
        let chest = world
            .internal_add_item_to_tile(HERE, chest, CylinderFlags::NO_LIMIT)
            .expect("chest");
        let used = world.player_use_item_core(ConnId(1), cid, chest, true, HERE, None);
        assert_eq!(used, Ok(()));
        assert_eq!(world.player_get_storage(cid, RAN), own_ran, "{action_id}");
    }
    assert_eq!(world.player_get_storage(cid, 14), 1, "the quest is done");
}

fn eat(world: &mut GameWorld, cid: CreatureId) -> bool {
    let meat = world.items.insert(Item::new_single(MEAT));
    let meat = world
        .internal_add_item_to_tile(HERE, meat, CylinderFlags::NO_LIMIT)
        .expect("meat");
    let used = world.player_use_item_core(ConnId(1), cid, meat, true, HERE, None);
    assert_eq!(used, Ok(()));
    !world.items.contains_key(meat)
}

/// The server eats food itself, before any script. An own action is asked first, and `false`
/// hands the item back to the server.
#[test]
fn an_own_action_goes_before_the_native_rule_and_can_hand_it_back() {
    let action = |answer: bool| {
        format!(
            "local a = Action()\n\
             function a.onUse(p) p:setStorageValue({RAN}, p:getStorageValue({RAN}) + 2) \
             return {answer} end\na:id({MEAT})\na:register()"
        )
    };
    let (mut shipped, cid) = world(&[]);
    assert!(eat(&mut shipped, cid));

    let (mut taken, cid) = world(&[("scripts/actions/own.lua", action(true).as_str())]);
    assert!(!eat(&mut taken, cid), "the script kept the meat");
    assert_eq!(taken.player_get_storage(cid, RAN), 1);

    let (mut back, cid) = world(&[("scripts/actions/own.lua", action(false).as_str())]);
    assert!(eat(&mut back, cid));
    assert_eq!(back.player_get_storage(cid, RAN), 1, "asked once");
}
