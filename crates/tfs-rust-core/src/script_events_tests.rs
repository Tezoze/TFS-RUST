//! Each event with a real script: what it sees, what its answer changes, and what happens
//! when the script takes something away.

use super::*;
use crate::combat::CombatParams;
use crate::creature::script_event_names::ScriptEventNames;
use crate::cylinder::CylinderFlags;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::lua::scope::register_lua_mutation_hooks;
use crate::test_support::{
    ensure_walkable_tile, insert_monster, insert_player, minimal_world, test_player,
};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use tfs_rust_common::{ConnId, ItemTypeId};
use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry, load_data_lib, load_scripts_interface};

const HERE: Position = Position {
    x: 100,
    y: 100,
    z: 7,
};
const THERE: Position = Position {
    x: 101,
    y: 100,
    z: 7,
};

thread_local! {
    /// The scripts of the test's world, to read `LOG` from.
    static SCRIPTS: RefCell<Option<Rc<LuaEventDispatcher>>> = const { RefCell::new(None) };
}

/// A world that runs `script`, with `LOG` and `log(..)` for it to write to.
fn world_with(script: &str) -> GameWorld {
    register_lua_mutation_hooks();
    let runtime = LuaRuntime::new().expect("runtime");
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    load_data_lib(&runtime, &data).expect("data lib");
    runtime
        .exec_chunk(
            "log",
            "LOG = {} function log(...) local t = {...} \
             for i = 1, select('#', ...) do t[i] = tostring(t[i]) end \
             LOG[#LOG + 1] = table.concat(t, ' ') end",
        )
        .expect("log");
    let dir = std::env::temp_dir().join(format!(
        "tfs-script-events-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let scripts = dir.join("scripts/creaturescripts");
    std::fs::create_dir_all(&scripts).expect("script folder");
    std::fs::write(scripts.join("test.lua"), script).expect("script file");
    let loaded = load_scripts_interface(&runtime, &dir);
    std::fs::remove_dir_all(&dir).expect("remove the script folder");
    loaded.expect("script");
    runtime.sync_event_callbacks_from_lua().expect("sync");
    runtime.install_pending_creature_events().expect("install");
    runtime
        .install_pending_global_events()
        .expect("install timers");

    let mut world = minimal_world();
    let events = Rc::new(LuaEventDispatcher::new(
        runtime,
        MoveEventsRegistry::default(),
    ));
    SCRIPTS.set(Some(events.clone()));
    world.events = events;
    for pos in [HERE, THERE] {
        ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    }
    world
}

/// The script wrote exactly these lines.
#[track_caller]
fn assert_log(lines: &[&str]) {
    let events = SCRIPTS.with_borrow(Clone::clone).expect("world_with");
    let expected = lines.join("|");
    events
        .runtime()
        .exec_chunk(
            "assert_log",
            &format!("local got = table.concat(LOG, '|') assert(got == {expected:?}, got)"),
        )
        .expect("log");
}

fn hero(world: &mut GameWorld, events: &[&str]) -> CreatureId {
    let mut p = test_player("Hero", HERE);
    p.base.health = 100;
    p.base.max_health = 100;
    let names: Vec<String> = events.iter().map(|e| (*e).to_owned()).collect();
    p.registered_creature_events = ScriptEventNames::from_names(&names);
    let cid = insert_player(world, p);
    world.register_conn_mapping(ConnId(1), cid);
    cid
}

fn rat(world: &mut GameWorld, events: &[&str]) -> CreatureId {
    let cid = insert_monster(world, "Rat", THERE, 100);
    let m = world.creatures.monster_mut(cid).expect("rat");
    m.base.health = 100;
    m.base.max_health = 100;
    let names: Vec<String> = events.iter().map(|e| (*e).to_owned()).collect();
    m.registered_creature_events = ScriptEventNames::from_names(&names);
    cid
}

fn health(world: &GameWorld, cid: CreatureId) -> i32 {
    world.creatures.get(cid).expect("creature").base().health
}

fn hit(world: &mut GameWorld, by: CreatureId, target: CreatureId, amount: i32) -> i32 {
    world.combat_execute_with_stimulus(
        Some(by),
        target,
        &CombatDamage {
            primary: (CombatType::Fire, -amount),
            secondary: (CombatType::Undefined, 0),
        },
        &CombatParams {
            origin: HitOrigin::Melee,
            ..CombatParams::default()
        },
    )
}

const HEALTH_LOG: &str = r"
local e = CreatureEvent('Guard')
function e.onHealthChange(creature, attacker, primary, primaryType, secondary, secondaryType, origin)
    log(creature:getName(), attacker:getName(), primary, primaryType == COMBAT_FIREDAMAGE, origin)
    return ANSWER, TYPE or primaryType, secondary, secondaryType
end
e:register()
";

#[test]
fn a_script_changes_a_hit() {
    let mut world = world_with(&format!("ANSWER = -7 {HEALTH_LOG}"));
    let hero = hero(&mut world, &[]);
    let rat = rat(&mut world, &["Guard"]);
    hit(&mut world, hero, rat, 30);
    assert_eq!(health(&world, rat), 93);
    assert_log(&["Rat Hero -30 true 3"]);
}

#[test]
fn a_creature_that_is_not_registered_is_not_asked() {
    let mut world = world_with(&format!("ANSWER = 0 {HEALTH_LOG}"));
    let hero = hero(&mut world, &[]);
    let rat = rat(&mut world, &[]);
    hit(&mut world, hero, rat, 30);
    assert_eq!(health(&world, rat), 70);
    assert_log(&[]);
}

#[test]
fn a_hit_can_be_made_nothing_or_a_heal() {
    let mut world = world_with(&format!("ANSWER = 0 {HEALTH_LOG}"));
    let hero = hero(&mut world, &[]);
    let rat = rat(&mut world, &["Guard"]);
    hit(&mut world, hero, rat, 500);
    assert_eq!(health(&world, rat), 100);

    let mut world = world_with(&format!("ANSWER, TYPE = 20, COMBAT_HEALING {HEALTH_LOG}"));
    let hero = self::hero(&mut world, &[]);
    let rat = self::rat(&mut world, &["Guard"]);
    world.creatures.monster_mut(rat).unwrap().base.health = 50;
    hit(&mut world, hero, rat, 500);
    assert_eq!(health(&world, rat), 70);
}

#[test]
fn a_script_that_removes_the_target_ends_the_hit() {
    let mut world = world_with(
        r"
        local e = CreatureEvent('Gone')
        function e.onHealthChange(creature) creature:remove() end
        e:register()
        ",
    );
    let hero = hero(&mut world, &[]);
    let rat = rat(&mut world, &["Gone"]);
    hit(&mut world, hero, rat, 30);
    assert!(!world.creature_lives(rat));
}

#[test]
fn a_failing_script_leaves_the_hit_as_it_was() {
    let mut world = world_with(
        r"
        local e = CreatureEvent('Bad')
        function e.onHealthChange() error('oops') end
        e:register()
        ",
    );
    let hero = hero(&mut world, &[]);
    let rat = rat(&mut world, &["Bad"]);
    hit(&mut world, hero, rat, 30);
    assert_eq!(health(&world, rat), 70);
}

const NO_DEATH: &str = r"
local e = CreatureEvent('Totem')
function e.onPrepareDeath(creature, killer)
    log(creature:getName(), killer and killer:getName())
    return ALLOW
end
e:register()
";

#[test]
fn prepare_death_refuses_the_killing_hit_only() {
    let mut world = world_with(&format!("ALLOW = false {NO_DEATH}"));
    let hero = hero(&mut world, &["Totem"]);
    let rat = rat(&mut world, &["Totem"]);
    hit(&mut world, rat, hero, 40);
    assert_log(&[]);
    hit(&mut world, rat, hero, 60);
    assert_eq!(health(&world, hero), 60);
    assert_log(&["Hero Rat"]);

    world.add_health(rat, -100).expect("add_health");
    assert_eq!(health(&world, rat), 100);
    assert_log(&["Hero Rat", "Rat nil"]);
}

#[test]
fn prepare_death_lets_the_creature_die() {
    for answer in ["true", "nil"] {
        let mut world = world_with(&format!("ALLOW = {answer} {NO_DEATH}"));
        let hero = hero(&mut world, &[]);
        let rat = rat(&mut world, &["Totem"]);
        hit(&mut world, hero, rat, 100);
        assert!(!world.creature_lives(rat), "{answer}");
    }
}

#[test]
fn a_script_registers_a_monster() {
    let mut world = world_with(&format!(
        "ANSWER = -1 {HEALTH_LOG}
        local e = CreatureEvent('Join')
        function e.onHealthChange(creature, attacker)
            log(attacker:registerEvent('Guard'), attacker:registerEvent('Guard'))
        end
        e:register()"
    ));
    let hero = hero(&mut world, &["Join"]);
    let rat = rat(&mut world, &[]);
    hit(&mut world, rat, hero, 10);
    hit(&mut world, hero, rat, 10);
    assert_eq!(health(&world, rat), 99);
}

fn gold(world: &mut GameWorld, pos: Position) -> ItemId {
    let item = world.items.insert(crate::item::Item::new(2148, 1));
    world
        .internal_add_item_to_tile(pos, item, CylinderFlags::NONE)
        .expect("gold");
    item
}

fn move_gold(world: &mut GameWorld, by: CreatureId, item: ItemId) -> Result<ItemId, ReturnValue> {
    world.internal_move_item(
        Some(by),
        Cylinder::Tile { pos: HERE },
        Cylinder::Tile { pos: THERE },
        item,
        1,
        CylinderFlags::NONE,
        None,
    )
}

#[test]
fn moving_an_item_asks_and_tells() {
    let mut world = world_with(
        r"
        local ec = EventCallback
        ec.onMoveItem = function(self, item, count, from, to)
            log('move', self:getName(), item:getId(), count, from.x, to.x)
            return ANSWER
        end
        ec:register()
        ec.onItemMoved = function(self, item, count, from, to) log('moved', to.x) end
        ec:register()
        ANSWER = RETURNVALUE_NOERROR
        ",
    );
    let hero = hero(&mut world, &[]);
    let item = gold(&mut world, HERE);
    move_gold(&mut world, hero, item).expect("moved");
    assert_log(&["move Hero 2148 1 100 101", "moved 101"]);
}

#[test]
fn a_refused_move_leaves_the_item() {
    for answer in ["RETURNVALUE_NOTPOSSIBLE", "false"] {
        let mut world = world_with(&format!(
            "local ec = EventCallback
            ec.onMoveItem = function() return {answer} end
            ec:register()"
        ));
        let hero = hero(&mut world, &[]);
        let item = gold(&mut world, HERE);
        assert_eq!(
            move_gold(&mut world, hero, item),
            Err(ReturnValue::NotPossible)
        );
        assert!(
            world
                .map
                .get_tile(HERE)
                .unwrap()
                .body()
                .down_items()
                .contains(&item)
        );
    }
}

#[test]
fn a_move_script_may_remove_the_item() {
    let mut world = world_with(
        r"
        local ec = EventCallback
        ec.onMoveItem = function(self, item) item:remove() end
        ec:register()
        ",
    );
    let hero = hero(&mut world, &[]);
    let item = gold(&mut world, HERE);
    assert!(move_gold(&mut world, hero, item).is_err());
    assert!(!world.items.contains_key(item));
}

#[test]
fn an_outfit_can_be_refused() {
    let mut world = world_with(
        r"
        local ec = EventCallback
        ec.onChangeOutfit = function(self, outfit) log(outfit.lookType) return outfit.lookType ~= 75 end
        ec:register()
        ",
    );
    let hero = hero(&mut world, &[]);
    let mut outfit = Outfit {
        look_type: 75,
        ..Outfit::default()
    };
    assert!(!world.script_allows_outfit(hero, &outfit));
    outfit.look_type = 130;
    assert!(world.script_allows_outfit(hero, &outfit));
    assert_log(&["75", "130"]);
}

#[test]
fn look_text_is_changed_by_each_script_in_turn() {
    let mut world = world_with(
        r"
        local ec = EventCallback
        ec.onLook = function(self, thing, position, distance, description) return description .. ' A' end
        ec:register()
        ec.onLook = function(self, thing, position, distance, description) return description .. 'B' end
        ec:register()
        ",
    );
    let hero = hero(&mut world, &[]);
    let args = [
        creature_arg(hero),
        creature_arg(hero),
        EventArg::Position(HERE),
        EventArg::int(1),
        EventArg::Text("You see.".into()),
    ];
    let text = world.script_look_text(CallbackKind::Look, &args, "You see.".into());
    assert_eq!(text.as_deref(), Some("You see. AB"));
}

#[test]
fn think_runs_for_the_registered_and_survives_a_removal() {
    let mut world = world_with(
        r"
        local e = CreatureEvent('Tick')
        function e.onThink(creature, interval)
            log(creature:getName(), interval)
            if creature:isPlayer() then
                Tile(Position(101, 100, 7)):getTopCreature():remove()
            end
        end
        e:register()
        ",
    );
    hero(&mut world, &["Tick"]);
    let rat = rat(&mut world, &["Tick"]);
    world.script_tick_think(1000);
    assert!(!world.creature_lives(rat));
    assert_log(&["Hero 1000"]);
}

#[test]
fn a_timer_runs_at_its_interval() {
    let mut world = world_with(
        r"
        local g = GlobalEvent('Clock')
        function g.onThink(interval) log(interval) return true end
        g:interval(3000)
        g:register()
        ",
    );
    assert!(world.events.has_timed_events());
    for _ in 0..7 {
        world.clock.round_nr += 1;
        world.script_tick_timed_events();
    }
    assert_log(&["3000", "3000"]);
}

#[test]
fn level_and_skill_advances_are_told_to_every_player() {
    let mut world = world_with(
        r"
        local e = CreatureEvent('Up')
        function e.onAdvance(player, skill, old, new) log(skill, old, new) return true end
        e:register()
        ",
    );
    let hero = hero(&mut world, &["Up"]);
    world.script_on_advance(hero, 8, 1, 3);
    world.script_skill_advances(hero, 2, 2, 12);
    world.script_on_advance(hero, 8, 3, 2);
    assert_log(&["8 1 3", "2 10 11", "2 11 12"]);
}

#[test]
fn the_killer_hears_of_the_kill() {
    let mut world = world_with(
        r"
        local e = CreatureEvent('Hunter')
        function e.onKill(creature, target) log(creature:getName(), target:getName()) return true end
        e:register()
        ",
    );
    let hero = hero(&mut world, &["Hunter"]);
    let rat = rat(&mut world, &[]);
    hit(&mut world, hero, rat, 100);
    world.finalize_pending();
    assert_log(&["Hero Rat"]);
}

/// Alice leads and Bob is in; the script decides.
fn party(script: &str) -> (GameWorld, CreatureId, CreatureId) {
    let mut world = world_with(script);
    let mut players = Vec::new();
    for (i, (name, pos)) in [("Alice", HERE), ("Bob", THERE)].into_iter().enumerate() {
        let mut p = test_player(name, pos);
        p.guid = tfs_rust_common::PlayerGuid::new(10 + i as u32);
        let cid = insert_player(&mut world, p);
        world.register_conn_mapping(ConnId(1 + i as u32), cid);
        players.push(cid);
    }
    world.player_party_invite(ConnId(1), players[0], 11);
    world.player_party_join(ConnId(2), players[1], 10);
    (world, players[0], players[1])
}

#[test]
fn joining_a_party_can_be_refused() {
    let (world, a, b) = party(
        "local ec = EventCallback ec.onJoin = function(self, player) log(player:getName()) \
         return false end ec:register()",
    );
    assert!(!world.player_in_party_with(a, b, false));
    assert_log(&["Bob"]);
}

#[test]
fn a_player_who_logs_out_leaves_whatever_the_script_says() {
    let script = "local ec = EventCallback \
        ec.onLeave = function(self, player) log('leave') return false end ec:register() \
        ec.onDisband = function(self) log('disband') return false end ec:register()";
    let (mut world, a, b) = party(script);
    world.player_party_leave(b, false);
    assert!(world.player_has_party(b, false));
    world.player_forced_leave_party(b);
    assert!(!world.player_has_party(b, false));
    assert!(!world.player_has_party(a, false));
    assert_log(&["leave", "leave", "disband"]);
}

#[test]
fn a_leave_script_may_remove_the_player() {
    let (mut world, _, b) = party(
        "local ec = EventCallback \
         ec.onLeave = function(self, player) player:remove() end ec:register()",
    );
    world.player_forced_leave_party(b);
    assert!(!world.player_has_party(b, false));
}

#[test]
fn an_extended_opcode_goes_to_otclient_only() {
    let mut world = world_with("");
    let hero = hero(&mut world, &[]);
    let id = GameWorld::creature_to_script_id(hero);
    let sent = |world: &GameWorld| world.sessions.outgoing.get(&ConnId(1)).map_or(0, Vec::len);
    let before = sent(&world);
    assert_eq!(
        world.lua_script_send_extended_opcode(id, 5, "hi"),
        Ok(false)
    );
    assert_eq!(sent(&world), before);
    world.creatures.player_mut(hero).unwrap().otclient_v8 = 1;
    assert_eq!(world.lua_script_send_extended_opcode(id, 5, "hi"), Ok(true));
    assert_eq!(sent(&world), before + 1);
}

#[test]
fn a_spawn_script_registers_the_monster() {
    let mut world = world_with(&format!(
        "ANSWER = -1 {HEALTH_LOG}
        local ec = EventCallback
        ec.onSpawn = function(monster) monster:registerEvent('Guard') return true end
        ec:register()"
    ));
    let hero = hero(&mut world, &[]);
    let rat = rat(&mut world, &[]);
    world.finish_monster_spawn(rat, &[], false, false);
    hit(&mut world, hero, rat, 10);
    assert_eq!(health(&world, rat), 99);
}

/// Dragging an object onto a taken hand puts the held one in its place, unless a script
/// refuses: then both stay.
#[test]
fn a_refused_swap_leaves_the_held_object_in_the_hand() {
    use crate::inventory::InventorySlot;
    for (answer, moved) in [("RETURNVALUE_NOTMOVEABLE", false), ("nil", true)] {
        let mut world = world_with(&format!(
            "local ec = EventCallback
            ec.onMoveItem = function(self, item)
                if item:getId() == 5000 then log('drum') return {answer} end
            end
            ec:register()"
        ));
        let hero = hero(&mut world, &[]);
        std::sync::Arc::make_mut(&mut world.items_db).items.insert(
            ItemTypeId(5000),
            crate::test_support::pickup_item_type(ItemTypeId(5000)),
        );
        world.mechanics.profile.classic_equipment_slots = true;
        let left = InventorySlot::Left as u8;
        let held = world.items.insert(crate::item::Item::new(2148, 1));
        world
            .internal_add_item_to_inventory_slot(hero, left, held)
            .expect("held");
        let drum = world.items.insert(crate::item::Item::new(5000, 1));
        world
            .internal_add_item_to_tile(HERE, drum, CylinderFlags::NONE)
            .expect("drum");
        let to = Position {
            x: 0xFFFF,
            y: u16::from(left),
            z: 0,
        };
        let result = world.player_move_item(
            ConnId(1),
            hero,
            HERE,
            5000,
            0,
            to,
            1,
            drum,
            std::time::Instant::now(),
        );
        let expected = if moved {
            Ok(())
        } else {
            Err(ReturnValue::NotMoveable)
        };
        assert_eq!(result, expected);
        let in_hand = world.get_player_inventory_item(hero, left);
        assert_eq!(in_hand, Some(if moved { drum } else { held }));
        assert_log(&["drum"]);
    }
}
