//! Scripts that re-trigger themselves stop at the TFS nesting limit instead of overflowing the
//! game thread's stack.
//!
//! C++ reference: `LuaScriptInterface::reserveScriptEnv` (`luascript.h`), 16 `scriptEnv` slots.

use std::rc::Rc;
use tfs_rust_common::ItemTypeId;

use tfs_rust_common::Position;
use tfs_rust_lua::{LuaRuntime, MoveEventEntry, MoveEventKind, MoveEventsRegistry};

use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::item::Item;
use crate::lua::event_dispatcher::LuaEventDispatcher;

const BACKPACK: u16 = 1987;
const GOLD_COIN: ItemTypeId = ItemTypeId(3031);
/// Global storage key the script counts its calls in (`CALLS_KEY` in the script).
const CALLS_KEY: u32 = 4242;

/// `onAddItem` (tile item) that creates another item on its own tile: re-fires itself forever.
const SELF_TRIGGERING: &str = r"
CALLS_KEY = 4242
calls = 0
function selfTriggeringAddItem(item, tileItem, position)
  calls = calls + 1
  Game.setStorageValue(CALLS_KEY, calls)
  Game.createItem(3031, 1, position)
  return true
end
";

fn world_with_self_triggering_tile(pos: Position) -> Option<(GameWorld, Rc<LuaEventDispatcher>)> {
    crate::lua::scope::register_lua_mutation_hooks();
    let mut runtime = LuaRuntime::new().ok()?;
    runtime.register_data_lib_native().expect("Game table");
    runtime
        .exec_chunk("self_triggering", SELF_TRIGGERING)
        .expect("load script");
    let callback = runtime
        .register_callback("selfTriggeringAddItem".into(), "selfTriggeringAddItem")
        .expect("callback");
    let mut move_events = MoveEventsRegistry::default();
    move_events.register(MoveEventEntry {
        kind: MoveEventKind::AddItemItemTile,
        item_id: BACKPACK,
        slot_mask: 0,
        req_level: 0,
        callback,
    });
    let (mut world, _player, _npc) = crate::shop::tests::shop_fixture();
    let lua = Rc::new(LuaEventDispatcher::new(runtime, move_events));
    world.events = Rc::clone(&lua) as Rc<dyn crate::event_dispatcher::EventDispatcher>;
    let tile_item = world.items.insert(Item::new_single(BACKPACK));
    world
        .internal_add_item_to_tile(pos, tile_item, CylinderFlags::NO_LIMIT)
        .expect("place tile item");
    Some((world, lua))
}

#[test]
fn self_triggering_move_script_stops_at_the_nesting_limit() {
    // Same stack size as the game thread (`run_server.rs`, default `std::thread::Builder`).
    let calls = std::thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            let pos = Position::new(100, 100, 7);
            let (mut world, lua) = world_with_self_triggering_tile(pos)?;
            world
                .lua_script_game_create_item(GOLD_COIN, 1, Some((pos.x, pos.y, pos.z)))
                .expect("first create");
            assert!(!tfs_rust_lua::lua_context_active());
            assert!(!tfs_rust_lua::lua_mutation_scope_active());
            drop(lua);
            Some(world.get_global_storage(CALLS_KEY).unwrap_or(0))
        })
        .expect("spawn")
        .join()
        .expect("the game thread must not overflow its stack");
    let Some(calls) = calls else {
        return;
    };
    // Every level is one script call (the native create in between opens no script of its own).
    assert_eq!(
        u32::try_from(calls).expect("count"),
        tfs_rust_lua::MAX_SCRIPT_DEPTH
    );
}
