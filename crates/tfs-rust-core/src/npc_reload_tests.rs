//! `/reload npcs`: swap NPC types and callbacks in place, or change nothing.

use std::rc::Rc;
use std::sync::Arc;

use tfs_rust_common::Position;
use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry};

use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::test_support::{insert_npc, minimal_world};

fn script(version: u8) -> String {
    format!(
        r#"local npc = NpcType("Reloader")
npc:parameter("version", "{version}")
npc:onThink(function(n) n:setSpeechBubble({version}) end)
npc:register()
"#
    )
}

/// Run one `onThink` round and check which script version's callback ran.
fn think_says(world: &mut crate::game_world::GameWorld, npc: crate::ids::CreatureId, version: u8) {
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.speech_bubble = 0;
    }
    world.npc_tick_think();
    assert_eq!(
        world.creatures.npc(npc).expect("npc").speech_bubble,
        version
    );
}

#[test]
fn reload_npcs_swaps_types_and_refuses_bad_scripts() {
    crate::lua::scope::register_lua_mutation_hooks();
    let data = std::env::temp_dir().join(format!("npc-reload-{}", std::process::id()));
    let scripts = data.join("npc/scripts");
    std::fs::create_dir_all(&scripts).unwrap();
    let file = scripts.join("reloader.lua");
    std::fs::write(&file, script(1)).unwrap();

    let mut world = minimal_world();
    let mut runtime = LuaRuntime::new().expect("runtime");
    let db = runtime
        .load_npc_definitions(&data, &world.items_db)
        .expect("first load");
    let def_id = db.get_by_name("Reloader").expect("def").id;
    world.npcs_db = Arc::new(db);
    let npc = insert_npc(&mut world, "Reloader", Position::new(100, 100, 7), 100);
    if let Some(n) = world.creatures.npc_mut(npc) {
        n.definition = def_id;
    }
    let mut dispatcher = LuaEventDispatcher::new(runtime, MoveEventsRegistry::default());
    dispatcher.set_data_dir(data.clone());
    world.events = Rc::new(dispatcher);
    let version = |w: &crate::game_world::GameWorld| {
        let n = w.creatures.npc(npc).expect("npc");
        w.npcs_db
            .get(n.definition)
            .and_then(|d| d.parameters.get("version").cloned())
    };

    // A good edit: new type and new callback, same NPC.
    std::fs::write(&file, script(2)).unwrap();
    world.npc_reload().expect("reload v2");
    assert_eq!(version(&world).as_deref(), Some("2"));
    think_says(&mut world, npc, 2);

    // A broken script: refused, v2 keeps working.
    std::fs::write(&file, "this is not lua").unwrap();
    assert!(world.npc_reload().is_err());
    assert_eq!(version(&world).as_deref(), Some("2"));
    think_says(&mut world, npc, 2);

    // The type a live NPC uses is gone: refused, v2 keeps working.
    std::fs::write(&file, "-- empty\n").unwrap();
    let err = world.npc_reload().unwrap_err();
    assert!(err.contains("Reloader"), "{err}");
    assert_eq!(version(&world).as_deref(), Some("2"));
    think_says(&mut world, npc, 2);
    let _ = std::fs::remove_dir_all(&data);
}
