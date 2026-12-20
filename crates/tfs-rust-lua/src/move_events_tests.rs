use super::*;
use crate::actions::inject_door_tables_from_global;
use crate::combat_scripts::collect_lua_files;
use std::path::PathBuf;

fn workspace_data_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

#[test]
fn closing_doors_registers_open_quest_and_level() {
    let data_root = workspace_data_root();
    let closing = data_root.join("scripts/movements/other/closing_doors.lua");
    if !closing.exists() {
        eprintln!("closing_doors.lua not found — skipping");
        return;
    }

    let mut runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    runtime
        .load_move_event_script(closing.to_str().expect("utf8"))
        .expect("closing_doors.lua should load");
    let pending = runtime.drain_pending_move_events();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].kind, MoveEventKind::StepOut);
    // Open quest door 1224 (= closed 1223 + 1); open level 1228 (= 1227 + 1).
    assert!(
        pending[0].item_ids.contains(&1224),
        "expected open quest door 1224; got {:?}",
        pending[0].item_ids
    );
    assert!(
        pending[0].item_ids.contains(&1228),
        "expected open level door 1228; got {:?}",
        pending[0].item_ids
    );
    assert!(pending[0].callback.is_some());
}

#[test]
fn level_doors_registers_step_in() {
    let data_root = workspace_data_root();
    let level = data_root.join("scripts/movements/other/level_doors.lua");
    if !level.exists() {
        eprintln!("level_doors.lua not found — skipping");
        return;
    }

    let mut runtime = LuaRuntime::new().expect("runtime init");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    runtime
        .load_move_event_script(level.to_str().expect("utf8"))
        .expect("level_doors.lua should load");
    let pending = runtime.drain_pending_move_events();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].kind, MoveEventKind::StepIn);
    assert!(pending[0].item_ids.contains(&1228));
    assert!(pending[0].callback.is_some());
}

fn dummy_step_callback(runtime: &mut LuaRuntime, name: &str) -> CallbackRef {
    runtime
            .exec_chunk(
                name,
                &format!(
                    "function {name}(creature, item, position, fromPosition) _G.fired = '{name}' return true end"
                ),
            )
            .expect("chunk");
    runtime
        .register_callback(name.to_string(), name)
        .expect("callback")
}

fn fired_marker(runtime: &LuaRuntime) -> String {
    runtime
        .lua
        .globals()
        .get::<String>("fired")
        .unwrap_or_default()
}

fn fire_step(runtime: &LuaRuntime, callback: &CallbackRef) {
    let pos = tfs_rust_common::Position::new(100, 100, 7);
    runtime
        .call_move_step(callback, 1, 1, pos, pos)
        .expect("call_move_step");
}

/// M1: tile item with actionid 3052 fires the aid callback, not a same-type `:id()` trap.
#[test]
fn get_event_aid_wins_over_itemid_and_fires() {
    let mut runtime = LuaRuntime::new().expect("runtime");
    let mut registry = MoveEventsRegistry::default();
    let trap = dummy_step_callback(&mut runtime, "trap_id");
    let aid = dummy_step_callback(&mut runtime, "aid_3052");
    registry.register(MoveEventEntry {
        kind: MoveEventKind::StepIn,
        item_id: 1510,
        slot_mask: 0,
        req_level: 0,
        callback: trap,
    });
    registry.register_aid(MoveEventAidEntry {
        kind: MoveEventKind::StepIn,
        action_id: 3052,
        slot_mask: 0,
        req_level: 0,
        callback: aid,
    });

    let resolved = registry
        .get_event(MoveEventKind::StepIn, 1510, 3052, 0)
        .expect("aid event");
    fire_step(&runtime, resolved);
    assert_eq!(fired_marker(&runtime), "aid_3052");

    let id_only = registry
        .get_event(MoveEventKind::StepIn, 1510, 0, 0)
        .expect("itemid event");
    fire_step(&runtime, id_only);
    assert_eq!(fired_marker(&runtime), "trap_id");
}

/// C++ `getEvent`: aid attribute set but no StepIn for that aid → fall through to itemid.
#[test]
fn get_event_aid_miss_falls_through_to_itemid() {
    let mut runtime = LuaRuntime::new().expect("runtime");
    let mut registry = MoveEventsRegistry::default();
    let trap = dummy_step_callback(&mut runtime, "trap_fallthrough");
    registry.register(MoveEventEntry {
        kind: MoveEventKind::StepIn,
        item_id: 1510,
        slot_mask: 0,
        req_level: 0,
        callback: trap,
    });
    registry.register_aid(MoveEventAidEntry {
        kind: MoveEventKind::AddItem,
        action_id: 3052,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_step_callback(&mut runtime, "aid_additem_only"),
    });

    let resolved = registry
        .get_event(MoveEventKind::StepIn, 1510, 3052, 0)
        .expect("itemid fallthrough");
    fire_step(&runtime, resolved);
    assert_eq!(fired_marker(&runtime), "trap_fallthrough");
}

#[test]
fn register_keeps_first_aid_and_item_event() {
    let mut runtime = LuaRuntime::new().expect("runtime");
    let mut registry = MoveEventsRegistry::default();
    registry.register_aid(MoveEventAidEntry {
        kind: MoveEventKind::StepIn,
        action_id: 3052,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_step_callback(&mut runtime, "first_aid"),
    });
    registry.register_aid(MoveEventAidEntry {
        kind: MoveEventKind::StepIn,
        action_id: 3052,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_step_callback(&mut runtime, "second_aid"),
    });
    registry.register(MoveEventEntry {
        kind: MoveEventKind::StepIn,
        item_id: 1510,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_step_callback(&mut runtime, "first_id"),
    });
    registry.register(MoveEventEntry {
        kind: MoveEventKind::StepIn,
        item_id: 1510,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_step_callback(&mut runtime, "second_id"),
    });

    fire_step(
        &runtime,
        registry
            .get_event(MoveEventKind::StepIn, 1510, 3052, 0)
            .expect("aid"),
    );
    assert_eq!(fired_marker(&runtime), "first_aid");
    fire_step(
        &runtime,
        registry
            .get_event(MoveEventKind::StepIn, 1510, 0, 0)
            .expect("id"),
    );
    assert_eq!(fired_marker(&runtime), "first_id");
}

/// Load the pack: 130 files, non-zero `by_aid`, rookgaard bridge aids, live aid-over-id lookup.
#[test]
fn load_movements_registers_aid_and_prefers_bridge_over_trap() {
    let data_root = workspace_data_root();
    let dir = data_root.join("scripts/movements");
    if !dir.exists() {
        eprintln!("scripts/movements not found — skipping");
        return;
    }

    let mut files = Vec::new();
    collect_lua_files(&dir, &mut files);
    assert_eq!(
        files.len(),
        130,
        "expected 130 movement scripts; got {}",
        files.len()
    );

    let mut runtime = LuaRuntime::new().expect("runtime");
    inject_door_tables_from_global(&runtime, &data_root).expect("door tables");
    let defs = load_move_event_scripts(&mut runtime, &data_root).expect("load");
    let mut registry = MoveEventsRegistry::default();
    merge_move_event_defs(&mut registry, &runtime, defs);

    assert!(
        registry.aid_len() > 0,
        "aid map must be populated after load"
    );
    assert!(
        registry.get_by_aid(MoveEventKind::StepIn, 3052).is_some(),
        "rookgaard premium_bridge.lua aid 3052"
    );
    assert!(
        registry.get_by_aid(MoveEventKind::StepIn, 3051).is_some(),
        "rookgaard level_2_bridge.lua aid 3051"
    );
    assert!(
        registry
            .get_by_aid(MoveEventKind::AddItemItemTile, 3052)
            .is_some(),
        "premium_bridge.lua :tileItem(true) remaps to ITEMTILE"
    );
    assert!(
        registry.get_by_aid(MoveEventKind::AddItem, 3052).is_none(),
        "aid 3052 AddItem must not stay in the non-ITEMTILE bucket"
    );

    let wall = registry
        .get(MoveEventKind::StepIn, 478)
        .expect("walkable_sandstone_wall.lua :id(478)");
    let aid = registry
        .get_by_aid(MoveEventKind::StepIn, 3052)
        .expect("aid 3052");
    let resolved = registry
        .get_event(MoveEventKind::StepIn, 478, 3052, 0)
        .expect("get_event aid");
    assert!(
        std::ptr::eq(resolved, &aid.callback),
        "aid 3052 must win over wall itemid 478"
    );
    let id_only = registry
        .get_event(MoveEventKind::StepIn, 478, 0, 0)
        .expect("get_event itemid");
    assert!(
        std::ptr::eq(id_only, &wall.callback),
        "aid 0 must hit :id() wall"
    );
    for engine_owned in [293, 475, 1066, 2128, 2145, 2146, 2148, 3482, 3944] {
        assert!(
            registry.get(MoveEventKind::StepIn, engine_owned).is_none(),
            "no script may register StepIn {engine_owned}; creature_collision_772.rs owns it"
        );
    }
    assert!(
        registry.get(MoveEventKind::StepIn, 416).is_none(),
        "tiles.lua must not register MoveEvents; engine owns switch floors"
    );
    assert!(
        registry.get(MoveEventKind::StepIn, 1506).is_none(),
        "fields.lua must not register StepIn 1506"
    );
}

fn dummy_add_item_callback(runtime: &mut LuaRuntime, name: &str) -> CallbackRef {
    runtime
            .exec_chunk(
                name,
                &format!(
                    "function {name}(item, tileitem, position) _G.move_id = item.itemid; _G.tile_id = tileitem.itemid; _G.pos_x = position.x; _G.fired = '{name}' return true end"
                ),
            )
            .expect("chunk");
    runtime
        .register_callback(name.to_string(), name)
        .expect("callback")
}

struct AddItemCtx {
    moved_type: u16,
    tile_type: u16,
}

impl tfs_rust_common::ScriptContext for AddItemCtx {
    fn get_creature(
        &self,
        _: tfs_rust_common::ScriptCreatureId,
    ) -> Option<tfs_rust_common::ScriptCreatureData> {
        None
    }
    fn get_item(
        &self,
        id: tfs_rust_common::ScriptItemId,
    ) -> Option<tfs_rust_common::ScriptItemRef> {
        Some(tfs_rust_common::ScriptItemRef(id))
    }
    fn get_config_string(&self, _: &str) -> Option<String> {
        None
    }
    fn get_item_data(
        &self,
        id: tfs_rust_common::ScriptItemId,
    ) -> Option<tfs_rust_common::ScriptItemData> {
        let item_type = if id == 1 {
            self.moved_type
        } else {
            self.tile_type
        };
        Some(tfs_rust_common::ScriptItemData {
            item_type,
            count: 1,
            weight: 0,
            name: "test".into(),
            action_id: if id == 1 { 0 } else { 3052 },
            unique_id: 0,
            is_store_item: false,
            fluid_type: 0,
            sub_type: 0,
        })
    }
}

/// `:tileItem(true)` remaps AddItem → ITEMTILE; StepIn on the same file stays StepIn.
#[test]
fn tile_item_true_remaps_additem_to_itemtile() {
    let data_root = workspace_data_root();
    let bridge = data_root.join("scripts/movements/map/rookgaard/premium_bridge.lua");
    if !bridge.exists() {
        eprintln!("premium_bridge.lua not found — skipping");
        return;
    }

    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .load_move_event_script(bridge.to_str().expect("utf8"))
        .expect("premium_bridge.lua should load");
    let pending = runtime.drain_pending_move_events();
    assert_eq!(pending.len(), 2);
    assert!(
        pending
            .iter()
            .any(|e| e.kind == MoveEventKind::StepIn && e.action_ids.contains(&3052)),
        "StepIn aid 3052; got {pending:?}"
    );
    assert!(
        pending
            .iter()
            .any(|e| { e.kind == MoveEventKind::AddItemItemTile && e.action_ids.contains(&3052) }),
        "AddItem+tileItem → ITEMTILE; got {pending:?}"
    );
    assert!(
        pending.iter().all(|e| e.kind != MoveEventKind::AddItem),
        "non-ITEMTILE AddItem must not remain after remap"
    );
}

/// M2: `onAddItem` Lua sees `tileitem.itemid` of the tile sibling, not the dropped item.
/// No actor is passed (TFS `executeAddRemItem`).
#[test]
fn call_move_item_sees_tileitem_id_not_moved_item() {
    let mut runtime = LuaRuntime::new().expect("runtime");
    let callback = dummy_add_item_callback(&mut runtime, "on_add");
    let pos = tfs_rust_common::Position::new(100, 100, 7);
    let ctx = AddItemCtx {
        moved_type: 2148,
        tile_type: 1510,
    };
    crate::context::with_lua_context(&ctx, || {
        runtime
            .call_move_item(&callback, 1, Some(2), pos)
            .expect("call_move_item");
    });
    assert_eq!(fired_marker(&runtime), "on_add");
    let move_id: u16 = runtime.lua.globals().get("move_id").unwrap_or(0);
    let tile_id: u16 = runtime.lua.globals().get("tile_id").unwrap_or(0);
    let pos_x: u16 = runtime.lua.globals().get("pos_x").unwrap_or(0);
    assert_eq!(move_id, 2148, "moveitem is the dropped item");
    assert_eq!(tile_id, 1510, "tileitem is the sibling, not the drop");
    assert_eq!(pos_x, 100);

    crate::context::with_lua_context(&ctx, || {
        runtime
            .call_move_item(&callback, 1, None, pos)
            .expect("call_move_item nullptr tileitem");
    });
    let tile_id: u16 = runtime.lua.globals().get("tile_id").unwrap_or(99);
    assert_eq!(tile_id, 0, "nullptr tileitem is pushThing zero table");
}

/// ITEMTILE aid is a distinct kind from ADD_ITEM — M1 get_event must not mix them.
#[test]
fn get_event_itemtile_kind_is_separate_from_additem() {
    let mut runtime = LuaRuntime::new().expect("runtime");
    let mut registry = MoveEventsRegistry::default();
    registry.register_aid(MoveEventAidEntry {
        kind: MoveEventKind::AddItemItemTile,
        action_id: 3052,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_add_item_callback(&mut runtime, "itemtile_3052"),
    });
    registry.register(MoveEventEntry {
        kind: MoveEventKind::AddItem,
        item_id: 2148,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_add_item_callback(&mut runtime, "additem_2148"),
    });

    assert!(
        registry
            .get_event(MoveEventKind::AddItem, 2148, 3052, 0)
            .is_some()
    );
    let additem = registry
        .get_event(MoveEventKind::AddItem, 2148, 3052, 0)
        .expect("ADD_ITEM fallthrough");
    let tile = registry
        .get_event(MoveEventKind::AddItemItemTile, 100, 3052, 0)
        .expect("ITEMTILE aid");
    let pos = tfs_rust_common::Position::new(1, 1, 7);
    let ctx = AddItemCtx {
        moved_type: 2148,
        tile_type: 1510,
    };
    crate::context::with_lua_context(&ctx, || {
        runtime
            .call_move_item(additem, 1, None, pos)
            .expect("additem");
    });
    assert_eq!(fired_marker(&runtime), "additem_2148");
    crate::context::with_lua_context(&ctx, || {
        runtime
            .call_move_item(tile, 1, Some(2), pos)
            .expect("itemtile");
    });
    assert_eq!(fired_marker(&runtime), "itemtile_3052");
}

#[test]
fn has_event_is_kind_specific_hashmap_membership() {
    let mut runtime = LuaRuntime::new().expect("runtime");
    let mut registry = MoveEventsRegistry::default();
    registry.register_aid(MoveEventAidEntry {
        kind: MoveEventKind::StepIn,
        action_id: 3052,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_step_callback(&mut runtime, "stepin_only"),
    });
    registry.register(MoveEventEntry {
        kind: MoveEventKind::StepIn,
        item_id: 1510,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_step_callback(&mut runtime, "trap"),
    });
    registry.register_uid(MoveEventUidEntry {
        kind: MoveEventKind::StepOut,
        unique_id: 2001,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_step_callback(&mut runtime, "uid_stepout"),
    });

    assert!(registry.has_aid(MoveEventKind::StepIn, 3052));
    assert!(!registry.has_aid(MoveEventKind::StepOut, 3052));
    assert!(registry.has_item_id(MoveEventKind::StepIn, 1510));
    assert!(!registry.has_item_id(MoveEventKind::StepOut, 1510));
    assert!(registry.has_uid(MoveEventKind::StepOut, 2001));
    assert!(!registry.has_uid(MoveEventKind::StepIn, 2001));

    assert!(registry.has_event(MoveEventKind::StepIn, 100, 3052, 0));
    assert!(!registry.has_event(MoveEventKind::StepOut, 100, 3052, 0));
    assert!(registry.has_event(MoveEventKind::StepOut, 100, 0, 2001));
    assert!(!registry.has_event(MoveEventKind::StepIn, 100, 0, 2001));
    assert!(!registry.has_event(MoveEventKind::StepIn, 1, 0, 0));
}

#[test]
fn get_event_uid_wins_over_aid_and_itemid() {
    let mut runtime = LuaRuntime::new().expect("runtime");
    let mut registry = MoveEventsRegistry::default();
    registry.register(MoveEventEntry {
        kind: MoveEventKind::StepIn,
        item_id: 1510,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_step_callback(&mut runtime, "id"),
    });
    registry.register_aid(MoveEventAidEntry {
        kind: MoveEventKind::StepIn,
        action_id: 3052,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_step_callback(&mut runtime, "aid"),
    });
    registry.register_uid(MoveEventUidEntry {
        kind: MoveEventKind::StepIn,
        unique_id: 2001,
        slot_mask: 0,
        req_level: 0,
        callback: dummy_step_callback(&mut runtime, "uid"),
    });

    fire_step(
        &runtime,
        registry
            .get_event(MoveEventKind::StepIn, 1510, 3052, 2001)
            .expect("uid"),
    );
    assert_eq!(fired_marker(&runtime), "uid");
    fire_step(
        &runtime,
        registry
            .get_event(MoveEventKind::StepIn, 1510, 3052, 0)
            .expect("aid"),
    );
    assert_eq!(fired_marker(&runtime), "aid");
}
