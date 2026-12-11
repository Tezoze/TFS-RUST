//! Script re-entry through the safe world lending (`lua/lend.rs`).
//!
//! These drive the same Rust entry points a Lua callback uses (`tfs_rust_lua::call_*` for
//! mutations, `current_ctx` for reads) from a recording dispatcher, so they exercise the real
//! `GameWorld` applier and nested `fire_*` scopes without a script pack.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use tfs_rust_common::ItemTypeId;

use crate::cylinder::CylinderFlags;
use crate::event_dispatcher::{EventDispatcher, TileMoveEventItem};
use crate::game_world::GameWorld;
use crate::ids::ItemId;
use crate::item::Item;
use crate::test_support::minimal_world;
use crate::tile::Tile;
use tfs_rust_common::Position;
use tfs_rust_content::otb::ItemType;

const TILE_AID_TYPE: ItemTypeId = ItemTypeId(9202);
const DROP_TYPE: u16 = 2148;
/// `premium_bridge.lua` action id: AddItem on a tile holding it fires `onItemMove`.
const BRIDGE_AID: u16 = 3052;
const DEST: Position = Position { x: 60, y: 60, z: 7 };

#[derive(Default)]
struct Log {
    lines: Vec<String>,
    reloads: Vec<i32>,
}

struct Recorder(Rc<RefCell<Log>>);

impl Recorder {
    fn note(&self, line: impl Into<String>) {
        self.0.borrow_mut().lines.push(line.into());
    }
}

impl EventDispatcher for Recorder {
    /// Outer script: reads the world, creates an item on the aid tile (which fires the nested
    /// `onItemMove` script), then reads and mutates again once the nested script returned.
    fn on_startup(&self) {
        self.note(format!(
            "outer read before: {}",
            tfs_rust_lua::current_ctx(|_| ()).is_some()
        ));
        let created =
            tfs_rust_lua::call_lua_game_create_item(DROP_TYPE, 1, Some((DEST.x, DEST.y, DEST.z)));
        self.note(format!("outer create: {}", matches!(created, Ok(Some(_)))));
        self.note(format!(
            "outer read after: {}",
            tfs_rust_lua::current_ctx(|_| ()).is_some()
        ));
        let effect = tfs_rust_lua::call_lua_send_magic_effect(DEST.x, DEST.y, DEST.z, 1);
        self.note(format!("outer mutate after: {}", effect.is_ok()));
    }

    /// Outer script asks for a reload; it must not happen until the script has returned.
    fn on_shutdown(&self) {
        let _ = tfs_rust_lua::call_game_reload(13);
        self.note(format!(
            "reloads while running: {}",
            self.0.borrow().reloads.len()
        ));
    }

    /// Nested script, fired by native code inside the outer script's mutation.
    fn on_item_move(
        &self,
        _item: ItemId,
        _item_type: ItemTypeId,
        _action_id: u16,
        _unique_id: u16,
        pos: Position,
        is_add: bool,
        _tile_items: &[TileMoveEventItem],
    ) {
        if !is_add {
            return;
        }
        self.note(format!(
            "nested read: {}",
            tfs_rust_lua::current_ctx(|_| ()).is_some()
        ));
        let effect = tfs_rust_lua::call_lua_send_magic_effect(pos.x, pos.y, pos.z, 2);
        self.note(format!("nested mutate: {}", effect.is_ok()));
    }

    fn reload_scripts(&mut self, reload_type: i32) {
        self.0.borrow_mut().reloads.push(reload_type);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn world_with_recorder() -> (GameWorld, Rc<RefCell<Log>>) {
    crate::lua::scope::register_lua_mutation_hooks();
    let mut world = minimal_world();
    let mut items = std::collections::HashMap::clone(&world.items_db.items);
    items.insert(
        TILE_AID_TYPE,
        ItemType {
            id: TILE_AID_TYPE.get(),
            server_id: TILE_AID_TYPE.get(),
            moveable_override: Some(true),
            ..Default::default()
        },
    );
    let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
    world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
        items,
        client_to_server,
    });
    world.map.insert_tile(DEST, Tile::empty_normal());
    if let Some(tile) = world.map.get_tile_mut(DEST) {
        tile.body_mut().ground = Some(ItemTypeId(100));
    }
    let mut sibling = Item::new_single(TILE_AID_TYPE);
    sibling.set_action_id(BRIDGE_AID);
    let sibling = world.items.insert(sibling);
    world
        .internal_add_item_to_tile(DEST, sibling, CylinderFlags::NO_LIMIT)
        .expect("place aid tile item");

    let log = Rc::new(RefCell::new(Log::default()));
    world.events = Rc::new(Recorder(Rc::clone(&log)));
    (world, log)
}

/// A script mutation that fires another script: the nested script can read and mutate the
/// world, and the outer script can still do both after it returns.
#[test]
fn nested_script_reads_and_mutates_then_outer_continues() {
    let (mut world, log) = world_with_recorder();
    crate::lua::scope::fire_on_startup(&mut world);
    assert_eq!(
        log.borrow().lines,
        [
            "outer read before: true",
            "nested read: true",
            "nested mutate: true",
            "outer create: true",
            "outer read after: true",
            "outer mutate after: true",
        ]
    );
    assert!(!tfs_rust_lua::lua_context_active());
    assert!(!tfs_rust_lua::lua_mutation_scope_active());
}

/// `Game.reload` from inside a script runs after the script returns, never under it.
#[test]
fn reload_from_a_script_waits_for_the_script_to_return() {
    let (mut world, log) = world_with_recorder();
    crate::lua::scope::fire_on_shutdown(&mut world);
    assert_eq!(log.borrow().lines, ["reloads while running: 0"]);
    assert_eq!(log.borrow().reloads, [13]);
}

/// A read-only lend at top level (`onLogout`) keeps mutations off, as the old read-context-only
/// scope did; inside a script it inherits write access.
#[test]
fn script_context_writes_only_inside_an_enclosing_script() {
    let (mut world, _log) = world_with_recorder();
    crate::lua::lend::with_script_context(&mut world, |_| {
        assert!(tfs_rust_lua::current_ctx(|_| ()).is_some());
        assert_eq!(
            tfs_rust_lua::call_lua_send_magic_effect(DEST.x, DEST.y, DEST.z, 1),
            Err(tfs_rust_lua::ScriptError::Other(
                "Lua mutation scope not active".to_string()
            ))
        );
    });
}
