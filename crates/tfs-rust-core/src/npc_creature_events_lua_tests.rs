//! End to end: TFS-style NPC creature callbacks and `onThink` through the real Lua runtime.

use std::rc::Rc;
use std::sync::Arc;

use tfs_rust_common::Position;
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry};

use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::test_support::{insert_npc, insert_player, minimal_world, sim_hero_player};

const WATCHER: &str = r#"
local npc = NpcType("Watcher")
npc:onCreatureAppear(function(n, c) appeared = (appeared or 0) + 1 end)
npc:onCreatureMove(function(n, c, from, to) moved = (moved or 0) + 1; lastX = to.x end)
npc:onCreatureDisappear(function(n, c) gone = (gone or 0) + 1 end)
npc:onThink(function(n, interval) thinkInterval = interval end)
npc:register()
"#;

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
