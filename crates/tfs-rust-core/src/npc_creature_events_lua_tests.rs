//! End to end: TFS-style NPC creature callbacks and `onThink` through the real Lua runtime.

use std::rc::Rc;
use std::sync::Arc;
use tfs_rust_common::ItemTypeId;

use tfs_rust_common::Position;
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry};

use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::test_support::{
    ensure_walkable_tile, insert_npc, insert_player, minimal_world, sim_hero_player,
};

const WATCHER: &str = r#"
local npc = NpcType("Watcher")
npc:onCreatureAppear(function(n, c) appeared = (appeared or 0) + 1 end)
npc:onCreatureMove(function(n, c, from, to) moved = (moved or 0) + 1; lastX = to.x end)
npc:onCreatureDisappear(function(n, c) gone = (gone or 0) + 1 end)
npc:onThink(function(n, interval) thinkInterval = interval end)
npc:register()
"#;

/// Load one NPC script into a fresh world with the Lua dispatcher; returns the NPC.
fn world_with_npc(
    script: &str,
    name: &str,
    home: Position,
) -> (
    crate::game_world::GameWorld,
    crate::ids::CreatureId,
    Rc<LuaEventDispatcher>,
) {
    crate::lua::scope::register_lua_mutation_hooks();
    let mut runtime = LuaRuntime::new().expect("runtime");
    let dir = std::env::temp_dir().join(format!("npc-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("npc.lua"), script).unwrap();
    let items = ItemDatabase {
        items: Default::default(),
        client_to_server: Default::default(),
    };
    let db = runtime
        .load_npc_definitions_dir(&dir, None, &items)
        .expect("load npc");
    let _ = std::fs::remove_dir_all(&dir);
    let def_id = db.get_by_name(name).expect("npc def").id;
    let mut world = minimal_world();
    world.npcs_db = Arc::new(db);
    ensure_walkable_tile(&mut world.map, home, ItemTypeId(100));
    let npc = insert_npc(&mut world, name, home, 100);
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.definition = def_id;
    }
    let lua = Rc::new(LuaEventDispatcher::new(
        runtime,
        MoveEventsRegistry::default(),
    ));
    world.events = Rc::clone(&lua) as Rc<dyn crate::event_dispatcher::EventDispatcher>;
    (world, npc, lua)
}

const MOVER: &str = r#"
local npc = NpcType("Mover")
npc:onThink(function(n, interval)
  local ok, err = pcall(function()
  n:setOutfit({ lookType = 130, lookHead = 5 })
  outfitType = n:getOutfit().lookType
  n:setDirection(1)
  dir = n:getDirection()
  hp, maxHp = n:getHealth(), n:getMaxHealth()
  n:setSpeechBubble(2)
  bubble = n:getSpeechBubble()
  stepped = n:move(1)
  afterStep = n:getPosition().x
  n:teleportTo(Position(110, 100, 7))
  afterTeleport = n:getPosition().x
  n:endConversation()
  end)
  thinkErr = err
end)
npc:register()
"#;

#[test]
fn npc_creature_methods_work_on_an_npc() {
    let home = Position::new(100, 100, 7);
    let (mut world, npc, lua) = world_with_npc(MOVER, "Mover", home);
    ensure_walkable_tile(&mut world.map, Position::new(101, 100, 7), ItemTypeId(100));
    ensure_walkable_tile(&mut world.map, Position::new(110, 100, 7), ItemTypeId(100));
    world.npc_tick_think();
    check(
        &lua,
        "assert(thinkErr == nil, tostring(thinkErr)) assert(outfitType == 130, outfitType) assert(dir == 1, dir) \
         assert(hp == 100 and maxHp == 100) assert(bubble == 2, bubble) \
         assert(stepped == true and afterStep == 101, afterStep) \
         assert(afterTeleport == 110, afterTeleport)",
    );
    let n = world.creatures.npc(npc).expect("npc");
    assert_eq!(n.base.outfit.look_type, 130);
    assert_eq!(n.speech_bubble, 2);
    assert_eq!(n.base.position, Position::new(110, 100, 7));
}

#[test]
fn end_conversation_drops_focus_and_queue() {
    let home = Position::new(100, 100, 7);
    let (mut world, npc, lua) = world_with_npc(
        r#"local npc = NpcType("Ender")
npc:onThink(function(n) n:endConversation() end)
npc:register()"#,
        "Ender",
        home,
    );
    let p = insert_player(
        &mut world,
        sim_hero_player("Hero", Position::new(101, 100, 7)),
    );
    let q = insert_player(
        &mut world,
        sim_hero_player("Other", Position::new(102, 100, 7)),
    );
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.runtime.focus = Some(p);
        n.runtime.activity = crate::creature::NpcActivity::Talking;
        n.runtime
            .queue
            .push_back(crate::creature::QueuedNpcAddress {
                player: q,
                text: "hi".into(),
            });
    }
    world.npc_tick_think();
    drop(lua);
    let n = world.creatures.npc(npc).expect("npc");
    assert_eq!(n.runtime.focus, None);
    assert_eq!(n.runtime.activity, crate::creature::NpcActivity::Idle);
    assert_eq!(n.runtime.queue.len(), 1, "only the focused player leaves");
}

fn check(lua: &LuaEventDispatcher, chunk: &str) {
    lua.runtime()
        .exec_chunk("check", chunk)
        .unwrap_or_else(|e| panic!("{chunk}: {e}"));
}

#[test]
fn npc_creature_callbacks_and_think_fire() {
    crate::lua::scope::register_lua_mutation_hooks();
    let mut runtime = LuaRuntime::new().expect("runtime");
    let dir = std::env::temp_dir().join(format!("npc-watch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("watcher.lua"), WATCHER).unwrap();
    let items = ItemDatabase {
        items: Default::default(),
        client_to_server: Default::default(),
    };
    let db = runtime
        .load_npc_definitions_dir(&dir, None, &items)
        .expect("load watcher");
    let _ = std::fs::remove_dir_all(&dir);
    let def_id = db.get_by_name("Watcher").expect("Watcher").id;

    let mut world = minimal_world();
    world.npcs_db = Arc::new(db);
    let home = Position::new(100, 100, 7);
    let npc = insert_npc(&mut world, "Watcher", home, 100);
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.definition = def_id;
    }
    let lua = Rc::new(LuaEventDispatcher::new(
        runtime,
        MoveEventsRegistry::default(),
    ));
    world.events = Rc::clone(&lua) as Rc<dyn crate::event_dispatcher::EventDispatcher>;

    let at = Position::new(103, 100, 7);
    let next = Position::new(104, 100, 7);
    let p = insert_player(&mut world, sim_hero_player("Hero", at));
    world.npc_dispatch_creature_move(p, at, at, false);
    world.npc_dispatch_creature_move(p, at, next, false);
    world.npc_dispatch_creature_move(p, next, next, true);
    // Its own placement is not an "other creature" event.
    world.npc_dispatch_creature_move(npc, home, home, false);
    check(
        &lua,
        "assert(appeared == 1 and moved == 1 and lastX == 104 and gone == 1)",
    );

    world.npc_tick_think();
    check(&lua, "assert(thinkInterval == 1000)");
}
