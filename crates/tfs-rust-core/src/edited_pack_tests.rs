//! What an operator changes in the shipped files happens in the game: a script of theirs runs
//! before the rule of the server, and the numbers of a rule are the numbers of the file.

use tfs_rust_common::{ConnId, ItemTypeId, MechanicsVersion, Position, ProtocolVersion};

use crate::creature::todo::ActionObjectRef;
use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::return_value::ReturnValue;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_player,
    test_player,
};

#[path = "../../tfs-rust-lua/tests/support/edited_pack.rs"]
pub mod edited_pack;
use edited_pack::EditedPack;

const HERE: Position = Position {
    x: 100,
    y: 100,
    z: 7,
};
const MEAT: ItemTypeId = ItemTypeId(3577);
const SUDDEN_DEATH: ItemTypeId = ItemTypeId(3155);
/// Storage key the scripts of the tests write to.
const RAN: u32 = 50_000;

/// A 7.72 world with the shipped scripts, `files` (path in `data/`, text) changed, and a player.
fn world(files: &[(&str, &str)]) -> (GameWorld, CreatureId) {
    world_of(&EditedPack::new(files), ProtocolVersion::V772)
}

fn world_of(pack: &EditedPack, version: ProtocolVersion) -> (GameWorld, CreatureId) {
    let mut world = beat_driven_test_world();
    crate::test_pack::load_scripts(&mut world, pack.root(), version.into());
    ensure_walkable_tile(&mut world.map, HERE, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("Caster", HERE);
    player.level = 100;
    player.skills.maglevel = 50;
    player.mana = 1000;
    player.max_mana = 1000;
    player.capacity = 1_000_000;
    player.vocation_id = 1;
    player.premium_ends_at = u32::MAX;
    let cid = insert_player(&mut world, player);
    world.map.register_creature_at(HERE, cid);
    (world, cid)
}

fn marking_spell(words: &str) -> String {
    format!(
        "local s = Spell(SPELL_INSTANT)\n\
         function s.onCastSpell(c) c:setStorageValue({RAN}, 1) return true end\n\
         s:name(\"Mine\")\ns:words(\"{words}\")\ns:mana(7)\ns:register()"
    )
}

fn mana(world: &GameWorld, cid: CreatureId) -> i32 {
    world.creatures.player(cid).expect("player").mana
}

/// Haste and levitate (rules), a healing spell the server compiles, a spell with a mana cost by
/// level, a rune maker, a house spell.
#[test]
fn a_changed_spell_file_is_the_spell() {
    for (file, words, say) in [
        ("support/haste", "ut,ani, hur", "utani hur"),
        ("support/levitate", "ex,ani, hur, up", "exani hur up"),
        ("healing/light_healing", "ex,ura", "exura"),
        ("attack/berserk", "ex,ori", "exori"),
        ("runes/light_magic_missile_rune", "ad,ori", "adori"),
        ("house/edit_door", "al,eta, grav", "aleta grav"),
        ("house/mine", "al,eta, sio", "aleta sio"),
    ] {
        let script = marking_spell(words);
        let file = format!("scripts/spells/{file}.lua");
        let (mut world, cid) = world(&[(file.as_str(), script.as_str())]);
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
fn a_changed_rune_file_or_an_action_is_the_rune() {
    let spell = format!(
        "local r = Spell(SPELL_RUNE)\n\
         function r.onCastSpell(c) c:setStorageValue({RAN}, 1) return true end\n\
         r:name(\"Mine\")\nr:runeId({SUDDEN_DEATH})\nr:register()"
    );
    let action = format!(
        "local a = Action()\nfunction a.onUse(p) p:setStorageValue({RAN}, 1) return true end\n\
         a:id({SUDDEN_DEATH})\na:register()"
    );
    for (file, script) in [
        ("scripts/spells/runes/sudden_death_rune.lua", spell),
        ("scripts/actions/mine.lua", action),
    ] {
        let (mut world, cid) = world(&[(file, script.as_str())]);
        let rune = give(&mut world, cid, SUDDEN_DEATH);
        use_on_floor(&mut world, cid, rune, 99);
        assert_eq!(world.player_get_storage(cid, RAN), 1, "{file}");
    }
}

/// An action on the item id of a chest does not take over the quest chests, which are bound by
/// their action id.
#[test]
fn an_action_on_an_item_id_leaves_quest_chests_alone() {
    let script = format!(
        "local a = Action()\nfunction a.onUse(p) p:setStorageValue({RAN}, 1) return true end\n\
         a:id(2472)\na:register()"
    );
    let (mut world, cid) = world(&[("scripts/actions/mine.lua", script.as_str())]);
    for (action_id, ran) in [(1014, -1), (0, 1)] {
        let mut chest = Item::new_single(ItemTypeId(2472));
        chest.set_action_id(action_id);
        let chest = world.items.insert(chest);
        let chest = world
            .internal_add_item_to_tile(HERE, chest, CylinderFlags::NO_LIMIT)
            .expect("chest");
        let used = world.player_use_item_core(ConnId(1), cid, chest, true, HERE, None);
        assert_eq!(used, Ok(()));
        assert_eq!(world.player_get_storage(cid, RAN), ran, "{action_id}");
    }
    assert_eq!(world.player_get_storage(cid, 14), 1, "the quest is done");
}

/// Uses a piece of meat on the floor.
fn use_meat(world: &mut GameWorld, cid: CreatureId) -> (ItemId, Result<(), ReturnValue>) {
    let meat = world.items.insert(Item::new_single(MEAT));
    let meat = world
        .internal_add_item_to_tile(HERE, meat, CylinderFlags::NO_LIMIT)
        .expect("meat");
    let used = world.player_use_item_core(ConnId(1), cid, meat, true, HERE, None);
    (meat, used)
}

fn eat(world: &mut GameWorld, cid: CreatureId) -> bool {
    let (meat, used) = use_meat(world, cid);
    assert_eq!(used, Ok(()));
    !world.items.contains_key(meat)
}

/// `defs/foods.lua` makes meat food. An action for it goes first, and `false` hands it back.
#[test]
fn an_action_goes_before_the_rule_and_can_hand_the_item_back() {
    let action = |answer: bool| {
        format!(
            "local a = Action()\n\
             function a.onUse(p) p:setStorageValue({RAN}, p:getStorageValue({RAN}) + 2) \
             return {answer} end\na:id({MEAT})\na:register()"
        )
    };
    let (mut shipped, cid) = world(&[]);
    assert!(eat(&mut shipped, cid));

    let (mut taken, cid) = world(&[("scripts/actions/mine.lua", action(true).as_str())]);
    assert!(!eat(&mut taken, cid), "the script kept the meat");
    assert_eq!(taken.player_get_storage(cid, RAN), 1);

    let (mut back, cid) = world(&[("scripts/actions/mine.lua", action(false).as_str())]);
    assert!(eat(&mut back, cid));
    assert_eq!(back.player_get_storage(cid, RAN), 1, "asked once");
}

/// The shipped file with one text replaced.
fn changed(file: &str, from: &str, to: &str) -> String {
    let text = std::fs::read_to_string(crate::test_pack::shipped().join(file)).expect("file");
    assert_eq!(text.matches(from).count(), 1, "{file}: {from}");
    text.replace(from, to)
}

#[test]
fn a_changed_number_changes_the_game() {
    // `base` and what the spell adds to it.
    let speed_after_haste = |files: &[(&str, &str)]| {
        let (mut world, cid) = world(files);
        assert!(world.player_say_spell(cid, 1, "utani hur"));
        let base = world.creatures.get(cid).expect("caster").base();
        (base.base_speed, base.active_conditions.clone())
    };
    let (go, shipped) = speed_after_haste(&[]);
    let haste = "scripts/spells/support/haste.lua";
    let text = changed(
        haste,
        "speed = 30, seconds = 33",
        "speed = 100, seconds = 60",
    );
    let (_, edited) = speed_after_haste(&[(haste, &text)]);
    let speed = |c: &crate::condition::ActiveCondition| match c.data {
        crate::condition::ConditionData::Speed { flat_delta } => flat_delta,
        _ => 0,
    };
    assert_eq!((speed(&shipped[0]), speed(&edited[0])), (go * 30 / 100, go));
    let lasts = |c: &crate::condition::ActiveCondition| c.skill_timer().remaining_process_ticks();
    assert_eq!((lasts(&shipped[0]), lasts(&edited[0])), (34, 61));

    let foods = "defs/foods.lua";
    let text = changed(foods, "[3577] =", "[1] =");
    let (mut world, cid) = world(&[(foods, &text)]);
    let (_, used) = use_meat(&mut world, cid);
    assert_eq!(
        used,
        Err(ReturnValue::CannotUseThisObject),
        "meat is no food"
    );
}

/// A jungle maw bites whoever steps on it, until a script says what it does.
#[test]
fn a_step_script_for_an_item_is_what_the_item_does() {
    let script = format!(
        "local m = MoveEvent()\nfunction m.onStepIn(c) c:setStorageValue({RAN}, 1) return true end\n\
         m:id(3944)\nm:register()"
    );
    let step = |files: &[(&str, &str)]| {
        let (mut world, cid) = world(files);
        let beside = Position::new(HERE.x + 1, HERE.y, HERE.z);
        ensure_walkable_tile(&mut world.map, beside, TEST_SYNTHETIC_GROUND_WP);
        let trap = world.items.insert(Item::new_single(ItemTypeId(3944)));
        let trap = world
            .internal_add_item_to_tile(beside, trap, CylinderFlags::NO_LIMIT)
            .expect("trap");
        let items = world.tile_move_event_items(beside);
        crate::lua::scope::fire_creature_step_events(&mut world, cid, HERE, beside, &[], &items);
        let armed = world.items.get(trap).map(|i| i.item_type.get()) == Some(3944);
        (armed, world.player_get_storage(cid, RAN))
    };
    assert_eq!(step(&[]), (false, -1));
    let file = "scripts/movements/trap.lua";
    assert_eq!(step(&[(file, script.as_str())]), (true, 1));
}

/// Actions go before the rules for food and runes, so a shipped one on the same item would
/// switch the rule off.
#[test]
fn no_shipped_action_covers_a_food_or_a_rune() {
    for version in [
        MechanicsVersion::V740,
        ProtocolVersion::V772.into(),
        ProtocolVersion::V800.into(),
        ProtocolVersion::V860.into(),
    ] {
        let mut world = beat_driven_test_world();
        crate::test_pack::load_scripts(&mut world, &crate::test_pack::shipped(), version);
        let foods = world.tool_ids.foods.keys();
        let runes = world.spells.runes_by_id.keys();
        let covered: Vec<u16> = foods
            .chain(runes)
            .copied()
            .filter(|&id| world.events.has_use_action(ItemTypeId(id), 0, 0))
            .collect();
        assert_eq!(covered, Vec::<u16>::new(), "{version}");
    }
}

/// Hotkeys (from 7.8) drink from a bottle whatever they aim at, but an empty one has nothing.
#[test]
fn an_empty_vial_on_the_ground_cannot_be_used_by_hotkey() {
    let (mut world, cid) = world(&[]);
    let there = Position::new(HERE.x + 1, HERE.y, HERE.z);
    ensure_walkable_tile(&mut world.map, there, TEST_SYNTHETIC_GROUND_WP);
    let vial = give(&mut world, cid, ItemTypeId(2874));
    for version in [ProtocolVersion::V772, ProtocolVersion::V800] {
        crate::test_pack::load_scripts(&mut world, &crate::test_pack::shipped(), version.into());
        world.items.get_mut(vial).expect("vial").set_fluid_type(0);
        for (pos, creature_id, expected) in [
            (there, None, Err(ReturnValue::CannotUseThisObject)),
            (HERE, Some(cid), Ok(())),
        ] {
            let target = ActionObjectRef {
                pos,
                stack_pos: 0,
                sprite_id: 99,
                creature_id,
            };
            let hotkey = Position::new(0xFFFF, 0, 0);
            let used = world.player_use_item_ex_core(ConnId(1), cid, vial, target, hotkey, None);
            assert_eq!(used, expected, "{version:?} {pos:?}");
        }
    }
}

/// Cast `say` with full mana and no waiting time, and return the mana it took.
fn cost(world: &mut GameWorld, cid: CreatureId, say: &str) -> i32 {
    let player = world.creatures.player_mut(cid).expect("player");
    player.mana = 1000;
    player.base.earliest_spell_server_ms = 0;
    player.spell_group_cooldown_end.clear();
    world.player_say_spell(cid, 1, say);
    1000 - mana(world, cid)
}

/// What a script that calls `Game.reload(RELOAD_TYPE_SPELLS)` does.
fn reload_spells(world: &mut GameWorld) {
    reload(world, crate::spell::reload::RELOAD_TYPE_SPELLS);
}

const TALKACTIONS: i32 = 15;

fn reload(world: &mut GameWorld, what: i32) {
    crate::lua::lend::with_script_world(world, |_| {
        tfs_rust_lua::call_game_reload(what).expect("reload");
    });
}

/// A changed rule, a compiled spell that becomes a script, a new spell, a removed one and a rune.
#[test]
fn reload_spells_takes_every_change() {
    let pack = EditedPack::new(&[]);
    let (mut world, cid) = world_of(&pack, ProtocolVersion::V772);
    assert_eq!(cost(&mut world, cid, "utani hur"), 60);
    assert_eq!(cost(&mut world, cid, "exura"), 25);
    assert_eq!(cost(&mut world, cid, "utmine"), 0);
    assert_eq!(cost(&mut world, cid, "exevo vis lux"), 100);
    let rune = |world: &GameWorld| {
        let item = &world.items_db.items[&SUDDEN_DEATH];
        (item.name.clone(), item.rune_mag_level, item.charges)
    };
    let shipped = rune(&world);
    assert!(shipped.1 > 0);

    let haste = "scripts/spells/support/haste.lua";
    pack.write(haste, changed(haste, "spell:mana(60)", "spell:mana(61)"));
    let healing = "scripts/spells/healing/light_healing.lua";
    pack.write(healing, marking_spell("ex,ura"));
    pack.write("scripts/spells/mine.lua", marking_spell("ut,mine"));
    pack.remove("scripts/spells/attack/energy_beam.lua");
    let sudden_death = "scripts/spells/runes/sudden_death_rune.lua";
    let own_rune = format!(
        "local r = Spell(SPELL_RUNE)\nfunction r.onCastSpell() return true end\n\
         r:name(\"Mine\")\nr:runeId({SUDDEN_DEATH})\nr:runeMagicLevel(3)\nr:charges(9)\nr:register()"
    );
    pack.write(sudden_death, &own_rune);
    reload_spells(&mut world);

    assert_eq!(cost(&mut world, cid, "utani hur"), 61);
    assert_eq!(world.player_get_storage(cid, RAN), -1);
    assert_eq!(cost(&mut world, cid, "exura"), 7);
    assert_eq!(world.player_get_storage(cid, RAN), 1);
    assert_eq!(cost(&mut world, cid, "utmine"), 7);
    assert_eq!(cost(&mut world, cid, "exevo vis lux"), 0);
    assert_eq!(rune(&world), ("Mine".to_string(), 3, 9));

    // The rune is gone: the item is what `data/items` says.
    pack.remove(sudden_death);
    reload_spells(&mut world);
    assert!(world.spells.get_rune(SUDDEN_DEATH.get()).is_none());
    let plain = tfs_rust_content::items::ItemDatabase::load_paths(
        &tfs_rust_common::DataPaths::for_version(pack.root(), ProtocolVersion::V772),
    )
    .expect("items");
    let plain = &plain.items[&SUDDEN_DEATH];
    let plain = (plain.name.clone(), plain.rune_mag_level, plain.charges);
    assert_eq!(rune(&world), plain);
}

/// One bad file, also a bad `areas.lua`: every old spell runs as before.
#[test]
fn reload_spells_keeps_the_old_ones_after_a_mistake() {
    let mine = "scripts/spells/a_mine.lua";
    let areas = "scripts/spells/areas.lua";
    let shipped_areas = changed(areas, "AREA_SQUARE1X1 =", "AREA_SQUARE1X1 =");
    let half_areas = format!("{shipped_areas}\nAREA_SQUARE1X1 = {{}}\nlocal x = nil + 1");
    let no_square = shipped_areas.replace("AREA_SQUARE1X1 =", "AREA_RENAMED =");
    // The helper and the area are looked up when the spell is cast.
    let mark = marking_spell("ut,mine").replace(", 1)", ", c:three())")
        + "\nfunction Player.three() return #AREA_SQUARE1X1 end";
    let changed_mark = mark
        .replace("s:mana(7)", "s:mana(8)")
        .replace("c:three())", "c:three() + 1)");
    let pack = EditedPack::new(&[(mine, mark.as_str())]);
    let (mut world, cid) = world_of(&pack, ProtocolVersion::V772);
    let spells = world.spells.len();
    let combats = world.native_spell_combats.len();
    for (file, text, good) in [
        ("scripts/spells/zz_bad.lua", "this is not lua", ""),
        (
            "scripts/spells/zz_bad.lua",
            "AREA_SQUARE1X1 = nil\nfunction Player.three() return 0 end\nlocal s = Spell(SPELL_INSTANT)\ns:rule('haste', { sped = 1 })",
            "",
        ),
        (areas, "AREA_SQUARE1X1 = {", shipped_areas.as_str()),
        (areas, half_areas.as_str(), shipped_areas.as_str()),
        // Shipped spells still name the area that is gone.
        (areas, no_square.as_str(), shipped_areas.as_str()),
    ] {
        pack.write(mine, changed_mark.as_str());
        pack.write(file, text);
        reload_spells(&mut world);
        // Commands use the areas too, and must not run the bad file again.
        reload(&mut world, TALKACTIONS);
        assert!(world.player_set_storage(cid, RAN, 0).is_ok());
        assert_eq!(cost(&mut world, cid, "utmine"), 7, "{text}");
        assert_eq!(world.spells.len(), spells);
        assert_eq!(world.native_spell_combats.len(), combats);
        // The running script still finds the area.
        assert_eq!(world.player_get_storage(cid, RAN), 3, "{text}");

        // The mistake is out: now the new number counts.
        pack.write(file, good);
        reload_spells(&mut world);
        assert_eq!(cost(&mut world, cid, "utmine"), 8, "{text}");
        assert_eq!(world.player_get_storage(cid, RAN), 4, "{text}");
        assert_eq!(world.native_spell_combats.len(), combats);
        pack.write(mine, mark.as_str());
        reload_spells(&mut world);
    }
}

/// A file of the version folder stands before the one with the same path in `data/`.
#[test]
fn reload_spells_reads_the_version_folder() {
    let pack = EditedPack::new(&[]);
    let (mut world, cid) = world_of(&pack, ProtocolVersion::V860);
    pack.write("scripts/spells/mine.lua", marking_spell("ut,mine"));
    reload_spells(&mut world);
    assert_eq!(cost(&mut world, cid, "utmine"), 7);
    let version = marking_spell("ut,mine").replace("s:mana(7)", "s:mana(9)");
    pack.write("versions/860/scripts/spells/mine.lua", version);
    reload_spells(&mut world);
    assert_eq!(cost(&mut world, cid, "utmine"), 9);
}

#[test]
fn spells_are_sorted_by_what_runs_them() {
    let mine = marking_spell("ut,mine");
    let pack = EditedPack::new(&[("scripts/spells/mine.lua", mine.as_str())]);
    let paths = tfs_rust_common::DataPaths::for_version(pack.root(), ProtocolVersion::V772);
    let mut lua = tfs_rust_lua::LuaRuntime::new().expect("lua");
    lua.set_data_paths(paths.clone()).expect("paths");
    let spells = lua.load_spell_scripts(pack.root()).expect("spells");
    let files = lua.script_files();
    let combats = crate::native_spell_combat::NativeSpellCombatRegistry::from_compiled(
        tfs_rust_lua::compile_native_spell_combats_in(&paths, &files),
    );
    let runs = crate::native_spell_combat::SpellRuns::of(&spells, &combats, &files);
    let has = |list: &[String], name: &str| list.iter().any(|n| n == name);
    assert!(has(&runs.rule, "Haste"));
    assert!(has(&runs.combat, "Berserk"));
    assert!(has(&runs.combat, "ultimate_healing_rune [3160]"));
    // `findPerson` only checks; the script does the rest.
    assert!(has(&runs.lua, "Find Person") && has(&runs.lua, "Mine"));
    assert_eq!(
        runs.rule.len() + runs.combat.len() + runs.lua.len(),
        spells.len()
    );
}

/// The shipped `login.lua` signs players up for messages of a modified client.
#[test]
fn an_extended_opcode_reaches_its_script() {
    use tfs_rust_common::script_event::{CreatureHook, EventArg};
    let script = format!(
        "local e = CreatureEvent(\"ExtendedOpCode\")\n\
         function e.onExtendedOpcode(p, opcode, buffer)\n\
         if buffer == \"hi\" then p:setStorageValue({RAN}, opcode) end\nend\ne:register()"
    );
    let pack = EditedPack::new(&[("scripts/creaturescripts/extendedopcode.lua", &script)]);
    let (mut world, cid) = world_of(&pack, ProtocolVersion::V860);
    let runtime = tfs_rust_lua::LuaRuntime::new().expect("lua");
    tfs_rust_lua::load_data_lib(&runtime, pack.root()).expect("lib");
    runtime.register_data_lib_native().expect("native lib");
    tfs_rust_lua::load_scripts_interface(&runtime, pack.root()).expect("event scripts");
    world.events = std::rc::Rc::new(crate::lua::event_dispatcher::LuaEventDispatcher::new(
        runtime,
        tfs_rust_lua::MoveEventsRegistry::default(),
    ));
    assert!(crate::lua::scope::fire_on_login(&mut world, cid));
    let args = [
        crate::script_events::creature_arg(cid),
        EventArg::int(77u8),
        EventArg::Text("hi".into()),
    ];
    world.run_creature_hook(CreatureHook::ExtendedOpcode, cid, &args);
    assert_eq!(world.player_get_storage(cid, RAN), 77);
}

/// A `ModalWindow` goes to the client once, and only an answer it offers comes back.
#[test]
fn a_modal_window_is_answered_once() {
    let script = format!(
        "local e = CreatureEvent(\"Dialog\")\n\
         function e.onModalWindow(p, id, button, choice)\n\
         p:setStorageValue({RAN}, id * 10000 + button * 1000 + choice)\nend\ne:register()\n\
         local l = CreatureEvent(\"DialogLogin\")\n\
         function l.onLogin(p)\n\
         p:registerEvent(\"Dialog\")\n\
         local w = ModalWindow(5, \"Title\", \"Text\")\n\
         w:addButton(1, \"Ok\") w:addChoice(3, \"This\")\n\
         p:setStorageValue({RAN} + 1, w:sendToPlayer(p) and not w:sendToPlayer(p) and 1 or 0)\n\
         return true\nend\nl:register()"
    );
    let pack = EditedPack::new(&[("scripts/creaturescripts/dialog.lua", &script)]);
    let (mut world, cid) = world_of(&pack, ProtocolVersion::V1098);
    world.codec = tfs_rust_net::Codec::from_version(ProtocolVersion::V1098).expect("codec");
    let conn = tfs_rust_common::ConnId(9);
    world.register_conn_mapping(conn, cid);
    let runtime = tfs_rust_lua::LuaRuntime::new().expect("lua");
    tfs_rust_lua::load_data_lib(&runtime, pack.root()).expect("lib");
    runtime.register_data_lib_native().expect("native lib");
    tfs_rust_lua::load_scripts_interface(&runtime, pack.root()).expect("event scripts");
    world.events = std::rc::Rc::new(crate::lua::event_dispatcher::LuaEventDispatcher::new(
        runtime,
        tfs_rust_lua::MoveEventsRegistry::default(),
    ));
    assert!(crate::lua::scope::fire_on_login(&mut world, cid));
    assert_eq!(world.player_get_storage(cid, RAN + 1), 1);
    world.player_answer_modal_window(cid, 6, 1, 3);
    assert_eq!(world.player_get_storage(cid, RAN), -1, "another window");
    world.player_answer_modal_window(cid, 5, 1, 3);
    assert_eq!(world.player_get_storage(cid, RAN), 51_003);
    world.player_set_storage(cid, RAN, 0).expect("storage");
    world.player_answer_modal_window(cid, 5, 1, 3);
    assert_eq!(world.player_get_storage(cid, RAN), 0, "answered already");
}
