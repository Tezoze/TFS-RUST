use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;

use crate::creature::CreatureKind;
use crate::creature::todo::{ActionObjectRef, CreatureAction, CreatureTodo, MONSTER_IDLE_WAIT_MS};
use crate::ids::CreatureId;
use crate::test_world::support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, dist_idle_monster_config,
    ensure_walkable_tile, insert_monster, insert_monster_with_config, insert_player, test_player,
};

fn beat_driven_test_world_at(ms: u64) -> crate::game_world::GameWorld {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = ms;
    world
}

#[test]
fn wait_action_queues_go_then_wait() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);

    world.idle_enqueue_paced_go(monster, true, Some("roam"), Some(MONSTER_IDLE_WAIT_MS));

    let todo = &world.creatures.get(monster).unwrap().base().todo;
    assert_eq!(todo.queue.len(), 2);
    assert!(matches!(todo.queue[0], CreatureAction::Go));
    assert!(matches!(
        todo.queue[1],
        CreatureAction::Wait {
            deadline_ms: MONSTER_IDLE_WAIT_MS
        }
    ));
}

#[test]
fn wait_execute_schedules_wakeup_at_delay() {
    let mut world = beat_driven_test_world_at(500);
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);

    world.idle_enqueue_wait_and_start(monster, MONSTER_IDLE_WAIT_MS);
    world.run_monster_todo_execute(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        matches!(
            base.todo.queue.front(),
            Some(CreatureAction::Wait { deadline_ms })
                if *deadline_ms == 500 + MONSTER_IDLE_WAIT_MS
        ),
        "a future Wait stays queued until it is due"
    );
    assert_eq!(base.next_wakeup, Some(500 + MONSTER_IDLE_WAIT_MS));
}

#[test]
fn idle_todo_go_trace_contract_uses_dist_chase_step_budget() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(106, 100, 7);
    for x in 100..=106u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(150));
    }

    let monster =
        insert_monster_with_config(&mut world, "Hunter", mpos, 200, dist_idle_monster_config(4));
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    let (_, dest, must_reach, max_steps) = world
        .idle_todo_go_trace_contract(monster, Some("idle_drain"))
        .expect("trace contract");
    assert_eq!(dest, ppos);
    assert!(!must_reach);
    assert_eq!(max_steps, 2, "dist chase at cheb=6 band=4 must log max=2");
}

#[test]
fn idle_todo_go_trace_contract_uses_single_step_flee_contract() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, Position::new(101, 100, 7), ItemTypeId(150));

    let monster = insert_monster(&mut world, "Hunter", mpos, 200);
    if let Some(k) = world.creatures.get_mut(monster) {
        k.base_mut()
            .walk_queue
            .push_back(tfs_rust_common::enums::Direction::East);
    }

    let (_, dest, must_reach, max_steps) = world
        .idle_todo_go_trace_contract(monster, Some("idle_flee"))
        .expect("trace contract");
    assert_eq!(dest, Position::new(101, 100, 7));
    assert!(must_reach);
    assert_eq!(
        max_steps,
        i32::MAX,
        "flee trace must mirror ToDoGo(must=true,max=INT_MAX)"
    );
}

#[test]
fn has_use_move_turn_helpers_detect_queued_variants() {
    let obj = ActionObjectRef {
        pos: Position::new(100, 100, 7),
        stack_pos: 0,
        sprite_id: 100,
        creature_id: None,
    };
    let mut todo = CreatureTodo::default();
    assert!(!todo.has_use());
    assert!(!todo.has_move());
    assert!(!todo.has_turn());

    todo.queue.push_back(CreatureAction::Use {
        obj1: obj,
        obj2: None,
        open_index: 0,
        bound: None,
    });
    assert!(todo.has_use());
    assert!(!todo.has_move());
    assert!(!todo.has_turn());

    todo.queue.push_back(CreatureAction::Move {
        obj,
        dest: Position::new(101, 100, 7),
        count: 1,
        bound: None,
    });
    assert!(todo.has_use());
    assert!(todo.has_move());
    assert!(!todo.has_turn());

    todo.queue.push_back(CreatureAction::Turn { obj });
    assert!(todo.has_use());
    assert!(todo.has_move());
    assert!(todo.has_turn());
}

// === F8 S2 — builder queue-shape + failure tests ===
// C++ ref: `cract.cc:1258-1296` `ToDoUse`, `:1123-1172` `ToDoMove`,
//          `:1326-1351` `ToDoTurn`; `receiving.cc:384/430/233/549` handlers.
// The `beat_driven_test_world` items_db registers bag (1987, GROUP_CONTAINER)
// and gold (2148, pickupable) with `client_id=0` (default), so `sprite_id=0`
// validates via `validate_item_sprite` (`client_id_for_server == 0`).

/// Place a bag (container) item on a tile and return its `ActionObjectRef`.
/// Used by the Use/Turn success tests — `item_id_for_tile_use` finds
/// containers via `is_container` priority.
fn place_bag_on_tile(world: &mut crate::game_world::GameWorld, pos: Position) -> ActionObjectRef {
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let item_id = world.items.insert(crate::item::Item::new_single(1987));
    world
        .map
        .get_tile_mut(pos)
        .expect("tile just inserted")
        .add_item(item_id);
    ActionObjectRef {
        pos,
        stack_pos: 0,
        sprite_id: 1987,
        creature_id: None,
    }
}

/// Place a gold (pickupable, moveable) item on a tile and return its
/// `ActionObjectRef`. Used by the Move success test —
/// `internal_get_thing_move` finds moveable down-items via `get_top_down_item`.
fn place_gold_on_tile(world: &mut crate::game_world::GameWorld, pos: Position) -> ActionObjectRef {
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let item_id = world.items.insert(crate::item::Item::new_single(2148));
    world
        .map
        .get_tile_mut(pos)
        .expect("tile just inserted")
        .add_item(item_id);
    ActionObjectRef {
        pos,
        stack_pos: 0,
        sprite_id: 2148,
        creature_id: None,
    }
}

fn register_item_type(
    world: &mut crate::game_world::GameWorld,
    item_type_id: ItemTypeId,
    mut it: tfs_rust_content::otb::ItemType,
) {
    it.id = item_type_id.get();
    it.server_id = item_type_id.get();
    let mut items = std::collections::HashMap::clone(&world.items_db.items);
    items.insert(item_type_id, it);
    let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
    world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
        items,
        client_to_server,
    });
}

/// Wall (hook orientation) + hangable on the same tile via `internal_add_item_to_tile`.
fn place_hangable_on_hook_wall(
    world: &mut crate::game_world::GameWorld,
    wall_pos: Position,
    wall_type: u16,
    hang_type: u16,
    wall_flags: u32,
    hang_flags: u32,
) -> ActionObjectRef {
    ensure_walkable_tile(&mut world.map, wall_pos, TEST_SYNTHETIC_GROUND_WP);
    register_item_type(
        world,
        ItemTypeId(wall_type),
        tfs_rust_content::otb::ItemType {
            flags: wall_flags,
            client_id: wall_type,
            ..tfs_rust_content::otb::ItemType::default()
        },
    );
    register_item_type(
        world,
        ItemTypeId(hang_type),
        tfs_rust_content::otb::ItemType {
            flags: hang_flags,
            client_id: hang_type,
            ..tfs_rust_content::otb::ItemType::default()
        },
    );
    let wall_id = world.items.insert(crate::item::Item::new_single(wall_type));
    world
        .internal_add_item_to_tile(wall_pos, wall_id, crate::cylinder::CylinderFlags::NO_LIMIT)
        .expect("place wall");
    let hang_id = world.items.insert(crate::item::Item::new_single(hang_type));
    world
        .internal_add_item_to_tile(wall_pos, hang_id, crate::cylinder::CylinderFlags::NO_LIMIT)
        .expect("place hangable");
    ActionObjectRef {
        pos: wall_pos,
        stack_pos: 0,
        sprite_id: hang_type,
        creature_id: None,
    }
}

fn insert_test_player(world: &mut crate::game_world::GameWorld, pos: Position) -> CreatureId {
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let cid = world
        .creatures
        .insert(CreatureKind::Player(test_player("S2Hero", pos)));
    world.map.register_creature_at(pos, cid);
    cid
}

#[test]
fn enqueue_player_use_single_prepends_wait_then_use() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = place_bag_on_tile(&mut world, item_pos);

    world
        .enqueue_player_use(cid, obj1, None, 0)
        .expect("bag on tile resolves");

    let todo = &world.creatures.get(cid).unwrap().base().todo;
    assert_eq!(
        todo.queue.len(),
        3,
        "Use single → [Wait{{100}}, Wait{{100}}, Use]"
    );
    assert!(matches!(
        todo.queue[1],
        CreatureAction::Wait { deadline_ms: 100 }
    ));
    match todo.queue[2] {
        CreatureAction::Use {
            obj1: ref o1,
            obj2,
            open_index,
            ..
        } => {
            assert_eq!(*o1, obj1);
            assert!(obj2.is_none(), "single-object use has no obj2");
            assert_eq!(open_index, 0);
        }
        ref other => panic!("expected Use, got {other:?}"),
    }
}

#[test]
fn enqueue_player_use_two_object_prepends_wait_then_use_with_obj2() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let item_pos2 = Position::new(102, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = place_bag_on_tile(&mut world, item_pos);
    let obj2 = place_bag_on_tile(&mut world, item_pos2);

    world
        .enqueue_player_use(cid, obj1, Some(obj2), 3)
        .expect("both bags resolve");

    let todo = &world.creatures.get(cid).unwrap().base().todo;
    assert_eq!(
        todo.queue.len(),
        3,
        "Use two-object → [Wait{{100}}, Wait{{100}}, Use]"
    );
    assert!(matches!(
        todo.queue[1],
        CreatureAction::Wait { deadline_ms: 100 }
    ));
    match todo.queue[2] {
        CreatureAction::Use {
            obj1: _,
            obj2: Some(ref o2),
            open_index,
            ..
        } => {
            assert_eq!(*o2, obj2);
            assert_eq!(open_index, 3);
        }
        ref other => panic!("expected Use with obj2, got {other:?}"),
    }
}

#[test]
fn enqueue_player_move_prepends_wait_then_move() {
    // D1 — `ToDoMove` always calls `this->ToDoWait(100)` (`cract.cc:1155,1165`),
    // so the builder queue is `[Wait{100}, Move]`, matching the reference's
    // ~100 ms throw floor (not the next-beat ~1 ms execution the old code had).
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let dest = Position::new(105, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_gold_on_tile(&mut world, item_pos);

    world
        .enqueue_player_move(cid, obj, dest, 1)
        .expect("gold on tile resolves");

    let todo = &world.creatures.get(cid).unwrap().base().todo;
    assert_eq!(todo.queue.len(), 2, "Move → [Wait{{100}}, Move]");
    assert!(
        matches!(todo.queue[0], CreatureAction::Wait { deadline_ms: 100 }),
        "front = Wait{{100}}"
    );
    match todo.queue[1] {
        CreatureAction::Move {
            obj: ref o,
            dest: d,
            count,
            ..
        } => {
            assert_eq!(*o, obj);
            assert_eq!(d, dest);
            assert_eq!(count, 1);
        }
        ref other => panic!("expected Move, got {other:?}"),
    }
}

#[test]
fn enqueue_player_turn_prepends_wait_then_turn() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_bag_on_tile(&mut world, item_pos);

    world
        .enqueue_player_turn(cid, obj)
        .expect("bag on tile resolves");

    let todo = &world.creatures.get(cid).unwrap().base().todo;
    assert_eq!(
        todo.queue.len(),
        3,
        "Turn → [Wait{{100}}, Wait{{100}}, Turn]"
    );
    for i in 0..2 {
        assert!(matches!(
            todo.queue[i],
            CreatureAction::Wait { deadline_ms: 100 }
        ));
    }
    match todo.queue[2] {
        CreatureAction::Turn { obj: ref o } => assert_eq!(*o, obj),
        ref other => panic!("expected Turn, got {other:?}"),
    }
}

#[test]
fn enqueue_player_use_fails_on_absent_object() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let absent = ActionObjectRef {
        pos: Position::new(200, 200, 7), // no tile, no item
        stack_pos: 0,
        sprite_id: 0,
        creature_id: None,
    };

    let result = world.enqueue_player_use(cid, absent, None, 0);

    assert_eq!(result, Err(crate::return_value::ReturnValue::NotPossible));
    assert!(
        world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "failed builder must not enqueue anything"
    );
}

#[test]
fn enqueue_player_turn_fails_on_absent_object() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let absent = ActionObjectRef {
        pos: Position::new(200, 200, 7),
        stack_pos: 0,
        sprite_id: 0,
        creature_id: None,
    };

    let result = world.enqueue_player_turn(cid, absent);

    assert_eq!(result, Err(crate::return_value::ReturnValue::NotPossible));
    assert!(
        world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "failed builder must not enqueue anything"
    );
}

#[test]
fn enqueue_player_move_fails_on_absent_object() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let absent = ActionObjectRef {
        pos: Position::new(200, 200, 7),
        stack_pos: 0,
        sprite_id: 0,
        creature_id: None,
    };

    let result = world.enqueue_player_move(cid, absent, Position::new(105, 100, 7), 1);

    assert_eq!(result, Err(crate::return_value::ReturnValue::NotPossible));
    assert!(
        world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "failed builder must not enqueue anything"
    );
}

// === F8 S4 — Turn executor + RESULT catch tests ===
// C++ ref: `operate.cc:2562-2583` `Turn`, `cract.cc:870-889` RESULT catch,
//          `cract.cc:1026-1031` `ToDoYield`, `enums.hh:390-453` RESULT codes.

/// Helper: register a rotatable item type (server id `id`, rotates to `to`) in the
/// test `items_db` and return the registered `ItemType`. The default
/// `beat_driven_test_world` items_db only has bag (1987) + gold (2148); rotatable
/// items need `rotatable()` + `rotate_to` set.
fn register_rotatable_item(
    world: &mut crate::game_world::GameWorld,
    server_id: ItemTypeId,
    rotate_to: u16,
) {
    use tfs_rust_content::otb::ItemType;
    let mut it = ItemType {
        server_id: server_id.get(),
        ..Default::default()
    };
    // `FLAG_ROTATABLE` = `1 << 15` (`otb.rs:427`) — private, so set the bit directly.
    it.flags |= 1u32 << 15;
    it.rotate_to = rotate_to;
    // Rebuild the items_db Arc with the new entry added. Tests own the only ref.
    let mut items_map = world.items_db.items.clone();
    items_map.insert(server_id, it);
    world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
        items: items_map,
        client_to_server: std::collections::HashMap::new(),
    });
}

/// Place a rotatable item on a tile and return its `ActionObjectRef`.
fn place_rotatable_on_tile(
    world: &mut crate::game_world::GameWorld,
    pos: Position,
    server_id: ItemTypeId,
    rotate_to: u16,
) -> ActionObjectRef {
    register_rotatable_item(world, server_id, rotate_to);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let item_id = world.items.insert(crate::item::Item::new_single(server_id));
    world
        .map
        .get_tile_mut(pos)
        .expect("tile just inserted")
        .add_item(item_id);
    ActionObjectRef {
        pos,
        stack_pos: 0,
        sprite_id: server_id.get(),
        creature_id: None,
    }
}

/// `Turn` executor: rotatable item transforms to `rotate_to` on success.
/// C++ ref: `operate.cc:2577-2583` `Change(Obj, RotateTarget, 0)`.
#[test]
fn player_rotate_item_transforms_rotatable_item() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_rotatable_on_tile(&mut world, item_pos, ItemTypeId(5001), 5002);

    let item_id = world
        .resolve_rotate_item_id(cid, obj)
        .expect("rotatable item resolves");
    assert_eq!(
        world.items.get(item_id).unwrap().item_type,
        ItemTypeId(5001),
        "item starts at original type"
    );

    world
        .player_rotate_item(cid, obj)
        .expect("rotatable item rotates");

    assert_eq!(
        world.items.get(item_id).unwrap().item_type,
        ItemTypeId(5002),
        "item transformed to rotate_to"
    );
}

/// `Turn` executor: non-rotatable item → `Err(CannotTurnThisObject)` (C++ `NOTTURNABLE`).
#[test]
fn player_rotate_item_fails_on_non_rotatable() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    // Bag (1987) is a container, not rotatable.
    let obj = place_bag_on_tile(&mut world, item_pos);

    let result = world.player_rotate_item(cid, obj);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::CannotTurnThisObject),
        "non-rotatable item → NOTTURNABLE → You cannot turn this object."
    );
}

/// `Turn` executor: out-of-range map tile → `Err(NotPossible)` (C++ `NOTACCESSIBLE`).
#[test]
fn player_rotate_item_fails_when_out_of_range() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let far_pos = Position::new(110, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_rotatable_on_tile(&mut world, far_pos, ItemTypeId(5001), 5002);

    let result = world.player_rotate_item(cid, obj);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::NotPossible),
        "out-of-range item → NOTACCESSIBLE → NotPossible"
    );
}

/// `Turn` executor: absent item → `Err(NotPossible)` (C++ `DESTROYED`).
#[test]
fn player_rotate_item_fails_on_absent_object() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let absent = ActionObjectRef {
        pos: Position::new(200, 200, 7),
        stack_pos: 0,
        sprite_id: 0,
        creature_id: None,
    };

    let result = world.player_rotate_item(cid, absent);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::Destroyed),
        "absent item → DESTROYED (no text, `sending.c:363`)"
    );
}

/// `Turn` executor: `rotate_to == 0` → `Err(NotPossible)` (no rotation target).
#[test]
fn player_rotate_item_fails_when_rotate_to_zero() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_rotatable_on_tile(&mut world, item_pos, ItemTypeId(5001), 0);

    let result = world.player_rotate_item(cid, obj);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::NotPossible),
        "rotate_to=0 → no rotation target → NotPossible"
    );
}

/// RESULT catch: `EXHAUSTED` → `ToDoWait(1000)` + `ToDoStart` + queue cleared.
/// C++ ref: `cract.cc:872-874`.
#[test]
fn apply_todo_result_catch_exhausted_clears_queue_and_waits_1000() {
    let mut world = beat_driven_test_world_at(5000);
    let player_pos = Position::new(100, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    // Pre-populate the queue with a Turn so we can verify clear.
    let obj = place_rotatable_on_tile(
        &mut world,
        Position::new(101, 100, 7),
        ItemTypeId(5001),
        5002,
    );
    world
        .enqueue_player_turn(cid, obj)
        .expect("rotatable resolves");
    assert!(
        !world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "queue populated before catch"
    );

    world.apply_todo_result_catch(cid, crate::return_value::ReturnValue::YouAreExhausted);

    let base = world.creatures.get(cid).unwrap().base();
    // `ToDoClear` wipes the queue, then `ToDoWait(1000)` enqueues a single
    // `Wait{1000}`. The original Turn/Wait entries are gone; only the catch's
    // Wait remains (`cract.cc:872-874`).
    assert_eq!(
        base.todo.queue.len(),
        1,
        "EXHAUSTED catch → ToDoClear + ToDoWait(1000) → [Wait{{1000}}]"
    );
    assert!(
        matches!(
            base.todo.queue[0],
            CreatureAction::Wait { deadline_ms: 6000 }
        ),
        "ToDoWait(1000) at server_ms=5000 → deadline 6000"
    );
}

/// RESULT catch: non-exhausted error → `ToDoYield` = `ToDoWait(0)` + `ToDoStart`.
/// C++ ref: `cract.cc:875-877`, `:1026-1031`.
#[test]
fn apply_todo_result_catch_non_exhausted_yields_wait_zero() {
    let mut world = beat_driven_test_world_at(5000);
    let player_pos = Position::new(100, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_rotatable_on_tile(
        &mut world,
        Position::new(101, 100, 7),
        ItemTypeId(5001),
        5002,
    );
    world
        .enqueue_player_turn(cid, obj)
        .expect("rotatable resolves");

    world.apply_todo_result_catch(cid, crate::return_value::ReturnValue::NotPossible);

    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(
        base.todo.queue.len(),
        1,
        "non-exhausted catch → [Wait{{0}}] (ToDoYield)"
    );
    assert!(
        matches!(
            base.todo.queue[0],
            CreatureAction::Wait { deadline_ms: 5000 }
        ),
        "ToDoWait(0) at server_ms=5000 → deadline 5000"
    );
}

/// RESULT catch: `ThereIsNoWay` (C++ `NOWAY`) is NOT in the 3-result snapback set.
/// With `had_pending_go = true` (a Go was queued), the snapback fires via the
/// `SnapbackNecessary` gate. This test verifies the queue is cleared + yielded and
/// does not panic — the actual snapback packet requires a conn and is exercised in
/// integration tests.
#[test]
fn apply_todo_result_catch_noway_with_pending_go_yields() {
    let mut world = beat_driven_test_world_at(5000);
    let player_pos = Position::new(100, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    // Enqueue a Go so `had_pending_go` is true.
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().todo.queue.push_back(CreatureAction::Go);
    }

    // `ThereIsNoWay` (NOWAY) is NOT exempt — snapback fires when `had_pending_go`.
    world.apply_todo_result_catch(cid, crate::return_value::ReturnValue::ThereIsNoWay);

    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(base.todo.queue.len(), 1, "yield enqueued Wait{{0}}");
    assert!(
        matches!(
            base.todo.queue[0],
            CreatureAction::Wait { deadline_ms: 5000 }
        ),
        "ToDoWait(0) at server_ms=5000 → deadline 5000"
    );
}

/// RESULT catch: the 2-result exempt set (`PlayerIsNotInvited` /
/// `PlayerIsPzLocked`) sends an **unconditional** snapback
/// (matching C++ `SendResult`, `sending.cc:353-355`), regardless of
/// `had_pending_go`. Verify the queue state is correct even with no pending Go.
#[test]
fn apply_todo_result_catch_exempt_results_yield_without_pending_go() {
    let mut world = beat_driven_test_world_at(5000);
    let player_pos = Position::new(100, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    // No Go queued — `had_pending_go` is false. The exempt results still send
    // snapback unconditionally (C++ `SendResult`), but the queue state is yield.
    world.apply_todo_result_catch(cid, crate::return_value::ReturnValue::PlayerIsNotInvited);

    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(base.todo.queue.len(), 1, "yield enqueued Wait{{0}}");
    assert!(
        matches!(
            base.todo.queue[0],
            CreatureAction::Wait { deadline_ms: 5000 }
        ),
        "ToDoWait(0) at server_ms=5000 → deadline 5000"
    );
}

/// `Use` execute arm: single-object use on a bag opens the container (success).
/// Verifies the execute dispatch reaches `player_use_item` and returns `Ok(())`.
#[test]
fn execute_player_use_single_object_opens_container() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = place_bag_on_tile(&mut world, item_pos);

    // `execute_player_use` re-validates + dispatches to `player_use_item`.
    // No conn registered → returns `Ok(())` (no-op, no panic).
    let result = world.execute_player_use(cid, obj1, None, 0);
    assert!(result.is_ok(), "single-object use dispatches without conn");
}

/// 772 `ObjectAccessible` (`info.cc:266-295`): HANG on HOOKEAST is usable from the east
/// (inside), not from the west (outside). Covers wall lamps and any other hangable.
#[test]
fn execute_player_use_hangable_on_hookeast_rejects_west_allows_east() {
    const WALL: u16 = 1270;
    const LAMP: u16 = 2037;
    const PAINTING: u16 = 2056;
    const FLAG_HANGABLE: u32 = 1 << 16;
    const FLAG_VERTICAL: u32 = 1 << 17;
    const FLAG_BLOCK_SOLID: u32 = 1 << 0;

    let wall_pos = Position::new(101, 100, 7);
    let west = Position::new(100, 100, 7);
    let east = Position::new(102, 100, 7);

    for hang_type in [LAMP, PAINTING] {
        let mut world = beat_driven_test_world();
        ensure_walkable_tile(&mut world.map, west, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, east, TEST_SYNTHETIC_GROUND_WP);
        let obj = place_hangable_on_hook_wall(
            &mut world,
            wall_pos,
            WALL,
            hang_type,
            FLAG_VERTICAL | FLAG_BLOCK_SOLID,
            FLAG_HANGABLE,
        );
        let flags = world.map.get_tile(wall_pos).unwrap().body().flags;
        assert_ne!(
            flags & crate::tile::flags::HOOKEAST,
            0,
            "vertical wall must stamp HOOKEAST"
        );

        let west_cid = insert_test_player(&mut world, west);
        assert_eq!(
            world.execute_player_use(west_cid, obj, None, 0),
            Err(crate::return_value::ReturnValue::NotPossible),
            "hangable {hang_type} from west of HOOKEAST → NOTACCESSIBLE"
        );

        let east_cid = insert_test_player(&mut world, east);
        assert!(
            world.execute_player_use(east_cid, obj, None, 0).is_ok(),
            "hangable {hang_type} from east of HOOKEAST must use"
        );
    }
}

/// HOOKSOUTH hangable: north (outside) blocked, south (inside) allowed.
#[test]
fn execute_player_use_hangable_on_hooksouth_rejects_north_allows_south() {
    const WALL: u16 = 1271;
    const LAMP: u16 = 2039;
    const FLAG_HANGABLE: u32 = 1 << 16;
    const FLAG_HORIZONTAL: u32 = 1 << 18;
    const FLAG_BLOCK_SOLID: u32 = 1 << 0;

    let mut world = beat_driven_test_world();
    let wall_pos = Position::new(100, 101, 7);
    let north = Position::new(100, 100, 7);
    let south = Position::new(100, 102, 7);
    ensure_walkable_tile(&mut world.map, north, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, south, TEST_SYNTHETIC_GROUND_WP);
    let obj = place_hangable_on_hook_wall(
        &mut world,
        wall_pos,
        WALL,
        LAMP,
        FLAG_HORIZONTAL | FLAG_BLOCK_SOLID,
        FLAG_HANGABLE,
    );

    let north_cid = insert_test_player(&mut world, north);
    assert_eq!(
        world.execute_player_use(north_cid, obj, None, 0),
        Err(crate::return_value::ReturnValue::NotPossible),
        "hangable from north of HOOKSOUTH → NOTACCESSIBLE"
    );
    let south_cid = insert_test_player(&mut world, south);
    assert!(
        world.execute_player_use(south_cid, obj, None, 0).is_ok(),
        "hangable from south of HOOKSOUTH must use"
    );
}

/// Non-hangable on a hook wall is not gated by hook side (`ObjectAccessible` HANG-only).
#[test]
fn execute_player_use_non_hangable_on_hookeast_allows_west() {
    const WALL: u16 = 1270;
    const LEVER: u16 = 1945;
    const FLAG_VERTICAL: u32 = 1 << 17;
    const FLAG_BLOCK_SOLID: u32 = 1 << 0;
    const FLAG_USEABLE: u32 = 1 << 4;

    let mut world = beat_driven_test_world();
    let wall_pos = Position::new(101, 100, 7);
    let west = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, west, TEST_SYNTHETIC_GROUND_WP);
    let obj = place_hangable_on_hook_wall(
        &mut world,
        wall_pos,
        WALL,
        LEVER,
        FLAG_VERTICAL | FLAG_BLOCK_SOLID,
        FLAG_USEABLE,
    );
    let cid = insert_test_player(&mut world, west);
    assert!(
        world.execute_player_use(cid, obj, None, 0).is_ok(),
        "non-hangable on a hook wall remains usable from the west"
    );
}

/// `Move` execute arm: re-validation failure (absent object) → `Err(NotPossible)`.
/// The `RESULT` catch is applied by the caller (`execute_creature_todo_action`);
/// here we verify the executor returns the error.
///
/// **P-B:** `validate_move_object_ref` was removed from `execute_player_move`
/// (it rejected creatures). Re-validation now happens inside `player_move_thing`
/// via `internal_get_thing_move`. The test registers a conn (so the executor
/// doesn't short-circuit on "no conn") and uses a non-zero sprite (so
/// `player_move_thing` doesn't silently reject `sprite_id == 0`).
#[test]
fn execute_player_move_fails_on_absent_object() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    // P-B: register a conn so `execute_player_move` reaches `player_move_thing`.
    world.register_conn_mapping(tfs_rust_common::ConnId(1), cid);
    let absent = ActionObjectRef {
        pos: Position::new(200, 200, 7),
        stack_pos: 0,
        // P-B: non-zero sprite — `player_move_thing` silently rejects sprite 0
        // (772 `Type.isMapContainer()`). Use a non-zero sprite so the absent
        // object is actually re-resolved and rejected.
        sprite_id: 100,
        creature_id: None,
    };

    let result = world.execute_player_move(cid, absent, Position::new(105, 100, 7), 1);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::NotPossible),
        "absent object → re-validation fails → NotPossible"
    );
}

// === F8 S5 — Go-prepend walk-to-reach tests ===
// C++ ref: `cract.cc:600-760` `Use` executor — if the target isn't reachable,
// prepend `ToDoGo(dest)` + re-enqueue `ToDoUse`/`ToDoMove` + `ToDoStart`.

/// Helper: lay a walkable corridor from `start` to `end` (inclusive, X axis).
fn ensure_walkable_corridor_x(
    world: &mut crate::game_world::GameWorld,
    start_x: u16,
    end_x: u16,
    y: u16,
    z: u8,
) {
    for x in start_x..=end_x {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, y, z),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
}

/// S5/D6: `enqueue_player_use` with a not-adjacent map tile → enqueues `Go`
/// walk-to-reach BEFORE `Wait{100}` + `Use`, matching the C++ `ToDoUse` builder
/// (`cract.cc:1281-1283` `ObjectInRange(1)` → `ToDoGo`). The queue becomes
/// `[Go, Wait{100}, Use]` and `walk_queue` is populated.
#[test]
fn s5_use_not_adjacent_prepends_go_and_re_enqueues_use() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(105, 100, 7);
    ensure_walkable_corridor_x(&mut world, 100, 105, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = place_bag_on_tile(&mut world, item_pos);

    world
        .enqueue_player_use(cid, obj1, None, 0)
        .expect("bag on tile resolves");

    // D6: builder enqueues `Go` before `Wait{100}` + `Use` when not adjacent.
    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(
        base.todo.queue.len(),
        4,
        "not-adjacent Use → [Wait{{100}}, Go, Wait{{100}}, Use]"
    );
    assert!(
        matches!(base.todo.queue[1], CreatureAction::Go),
        "front = Go (walk-to-reach)"
    );
    assert!(
        matches!(
            base.todo.queue[2],
            CreatureAction::Wait { deadline_ms: 100 }
        ),
        "second = Wait{{100}}"
    );
    assert!(
        matches!(base.todo.queue[3], CreatureAction::Use { .. }),
        "third = Use"
    );
    assert!(
        !base.walk_queue.is_empty(),
        "walk_queue populated for walk-to-reach"
    );
}

/// D6 regression: using a map-tile item from exactly 2 tiles away must enqueue
/// `Go` walk-to-reach — the player must walk to adjacency before the use fires.
/// This is the "sewer grate from 2 tiles away" bug: the enqueue-time
/// `ObjectInRange(1)` check was missing, allowing the use to execute without
/// walking. C++ ref: `cract.cc:1281-1283` `!ObjectInRange(1)` → `ToDoGo(…)`.
#[test]
fn d6_use_two_tiles_away_enqueues_go_walk_to_reach() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    // Item exactly 2 tiles east — Chebyshev distance 2, outside `ObjectInRange(1)`.
    let item_pos = Position::new(102, 100, 7);
    ensure_walkable_corridor_x(&mut world, 100, 102, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = place_bag_on_tile(&mut world, item_pos);

    world
        .enqueue_player_use(cid, obj1, None, 0)
        .expect("bag on tile resolves");

    let base = world.creatures.get(cid).unwrap().base();
    // Must be [Go, Wait{100}, Use] — Go walks the player 1 step east to (101,100),
    // then Wait{100} fires, then Use executes from adjacency (distance 1).
    assert_eq!(
        base.todo.queue.len(),
        4,
        "2-tile-away Use → [Wait{{100}}, Go, Wait{{100}}, Use]"
    );
    assert!(
        matches!(base.todo.queue[1], CreatureAction::Go),
        "front = Go (walk-to-reach)"
    );
    assert!(
        matches!(
            base.todo.queue[2],
            CreatureAction::Wait { deadline_ms: 100 }
        ),
        "second = Wait{{100}}"
    );
    assert!(
        matches!(base.todo.queue[3], CreatureAction::Use { .. }),
        "third = Use"
    );
    assert!(
        !base.walk_queue.is_empty(),
        "walk_queue populated — player will walk before using"
    );
}

/// S5: `Use` execute arm with an adjacent map tile → no `Go`-prepend.
/// Dispatches to the executor directly (queue empty after execute).
#[test]
fn s5_use_adjacent_does_not_go_prepend() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    ensure_walkable_corridor_x(&mut world, 100, 101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = place_bag_on_tile(&mut world, item_pos);

    world
        .enqueue_player_use(cid, obj1, None, 0)
        .expect("bag on tile resolves");
    // Pop the `Wait{100}`.
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().todo.queue.pop_front();
        k.base_mut().todo.queue.pop_front();
    }

    let kind = world.execute_creature_todo_action(cid);
    // Adjacent → dispatches to executor. No conn → Ok(()). Kind = Wait.
    assert!(
        matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
        "adjacent Use → Wait (no Go-prepend)"
    );
    // The test bag type is not an openable container here, so `Use` ends in the
    // `NOTUSABLE` catch (`ToDoYield` = one `Wait{0}`); no `Go` and no `Use` remain.
    let base = world.creatures.get(cid).unwrap().base();
    assert!(
        base.todo
            .queue
            .iter()
            .all(|a| matches!(a, CreatureAction::Wait { .. })),
        "adjacent Use executed without a Go-prepend"
    );
    assert!(base.walk_queue.is_empty(), "no walk_queue for adjacent Use");
}

/// S5: `Use` execute arm with an inventory source → no `Go`-prepend.
/// Inventory/container sources are always "adjacent" (no walk needed).
#[test]
fn s5_use_inventory_source_does_not_go_prepend() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, player_pos, TEST_SYNTHETIC_GROUND_WP);
    let cid = insert_test_player(&mut world, player_pos);
    // Inventory slot encoding: pos.x = 0xFFFF, pos.y = 0x40 | slot.
    let inv_obj = ActionObjectRef {
        pos: Position::new(0xFFFF, 0x40 | 1, 7),
        stack_pos: 0,
        sprite_id: 0,
        creature_id: None,
    };

    // Enqueue — validate_action_object_ref may fail for an empty inventory slot,
    // so we push the Use directly (bypassing the builder's validation) to test
    // the execute arm's adjacency logic only.
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().todo.queue.push_back(CreatureAction::Use {
            obj1: inv_obj,
            obj2: None,
            open_index: 0,
            bound: None,
        });
    }

    let kind = world.execute_creature_todo_action(cid);
    // Inventory source → no Go-prepend → dispatches to executor.
    // No conn + no item at that slot → executor returns Err(NotPossible) → RESULT catch.
    // The catch enqueues Wait{0} (ToDoYield). Kind = Wait.
    assert!(
        matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
        "inventory Use → Wait (no Go-prepend)"
    );
    let base = world.creatures.get(cid).unwrap().base();
    assert!(
        !base
            .todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Go)),
        "no Go enqueued for inventory source"
    );
    assert!(
        base.walk_queue.is_empty(),
        "no walk_queue for inventory source"
    );
}

/// S5/D6: `enqueue_player_move` with a not-adjacent map tile → enqueues `Go`
/// walk-to-reach BEFORE `Wait{100}` + `Move`, matching the C++ `ToDoMove` builder
/// (`cract.cc:1138-1140` `ObjectInRange(1)` → `ToDoGo`). The queue becomes
/// `[Go, Wait{100}, Move]` and `walk_queue` is populated.
#[test]
fn s5_move_not_adjacent_prepends_go_and_re_enqueues_move() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(105, 100, 7);
    let dest = Position::new(110, 100, 7);
    ensure_walkable_corridor_x(&mut world, 100, 110, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_gold_on_tile(&mut world, item_pos);

    world
        .enqueue_player_move(cid, obj, dest, 1)
        .expect("gold on tile resolves");

    // D6: builder enqueues `Go` before `Wait{100}` + `Move` when not adjacent.
    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(
        base.todo.queue.len(),
        3,
        "not-adjacent Move → [Go, Wait{{100}}, Move]"
    );
    assert!(
        matches!(base.todo.queue[0], CreatureAction::Go),
        "front = Go (walk-to-reach)"
    );
    assert!(
        matches!(
            base.todo.queue[1],
            CreatureAction::Wait { deadline_ms: 100 }
        ),
        "second = Wait{{100}}"
    );
    assert!(
        matches!(base.todo.queue[2], CreatureAction::Move { .. }),
        "third = Move"
    );
    assert!(
        !base.walk_queue.is_empty(),
        "walk_queue populated for walk-to-reach"
    );
}

/// S5/D6: `enqueue_player_use` with no path to target → `Err(ThereIsNoWay)`.
/// The C++ `ToDoUse` builder calls `ToDoGo(…)` which throws `NOWAY` when no path
/// exists (`cract.cc:1096-1104`); the `CUseObject` catch sends `SendResult` +
/// `ToDoClear` (`receiving.cc:423-427`). In Rust, the builder propagates the error
/// and the caller (`game_loop.rs`) sends the cancel message.
#[test]
fn s5_use_no_path_to_target_applies_result_catch() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    // Item on an isolated tile — no walkable path from player.
    let item_pos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, player_pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, item_pos, TEST_SYNTHETIC_GROUND_WP);
    // No corridor between (100,100) and (105,100) — tiles 101-104 are missing.
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = place_bag_on_tile(&mut world, item_pos);

    let result = world.enqueue_player_use(cid, obj1, None, 0);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::ThereIsNoWay),
        "no path → ThereIsNoWay (C++ NOWAY)"
    );
    assert!(
        world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "failed builder must not enqueue anything"
    );
}

/// S5: `setup_player_walk_to_target` sets up the walk queue without clearing ToDo.
/// Verifies the helper populates `walk_queue`/`walk_destinations` and does NOT
/// touch the ToDo action queue (unlike `player_auto_walk_path` which clears).
#[test]
fn s5_setup_player_walk_to_target_populates_walk_queue_without_clearing_todo() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let target = Position::new(103, 100, 7);
    ensure_walkable_corridor_x(&mut world, 100, 103, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);

    // Pre-populate the ToDo queue to verify it's NOT cleared.
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut()
            .todo
            .queue
            .push_back(CreatureAction::Wait { deadline_ms: 500 });
    }

    let now = std::time::Instant::now();
    let result = world.setup_player_walk_to_target(cid, target, now);
    assert!(result.is_ok(), "path to target exists");

    let base = world.creatures.get(cid).unwrap().base();
    assert!(!base.walk_queue.is_empty(), "walk_queue populated");
    assert!(
        !base.walk_destinations.is_empty(),
        "walk_destinations populated"
    );
    assert_eq!(
        base.todo.queue.len(),
        1,
        "ToDo queue unchanged (Wait{{500}} still there)"
    );
    assert!(
        matches!(
            base.todo.queue[0],
            CreatureAction::Wait { deadline_ms: 500 }
        ),
        "ToDo queue not cleared by setup_player_walk_to_target"
    );
}

/// Regression: `get_creature_path_to` returns forward execution order (first step
/// first), but `walk_queue` uses `push_back` + `pop_back` (LIFO). The helper must
/// reverse the path so `pop_back` yields the first step — not the last. Without the
/// fix, the player walks the path backwards and clashes into obstacles.
/// C++ ref: `cract.cc:1050-1107` `ToDoGo` → `TShortway::Calculate` enqueues `TDGo`
/// entries in execution order (origin → destination); `Go` executor processes them
/// one at a time (`cract.cc:379-445`).
#[test]
fn s5_setup_player_walk_to_target_walk_queue_pop_order_matches_execution() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    // Target 3 tiles east — path should be [East, East, East] (forward order).
    let target = Position::new(103, 100, 7);
    ensure_walkable_corridor_x(&mut world, 100, 103, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);

    let now = std::time::Instant::now();
    let result = world.setup_player_walk_to_target(cid, target, now);
    assert!(result.is_ok(), "path to target exists");

    let base = world.creatures.get(cid).unwrap().base();
    // pop_back yields the first step — East toward (101,100,7).
    let first_step = base.walk_queue.iter().next_back().copied();
    assert_eq!(
        first_step,
        Some(tfs_rust_common::enums::Direction::East),
        "pop_back must yield the first step (East), not the last — \
             forward-order path must be reversed before push_back"
    );
    // walk_destinations pop_back must give the first destination (101,100,7).
    let first_dest = base.walk_destinations.iter().next_back().copied();
    assert_eq!(
        first_dest,
        Some(Position::new(101, 100, 7)),
        "walk_destinations pop_back must match the first step's destination"
    );
}

/// S5/D6: `enqueue_player_turn` with a not-adjacent map tile → enqueues `Go`
/// walk-to-reach BEFORE `Wait{100}` + `Turn`, matching the C++ `ToDoTurn` builder
/// (`cract.cc:1340-1341` `ObjectInRange(1)` → `ToDoGo`). The queue becomes
/// `[Go, Wait{100}, Turn]` and `walk_queue` is populated.
#[test]
fn s5_turn_not_adjacent_prepends_go_and_re_enqueues_turn() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(105, 100, 7);
    ensure_walkable_corridor_x(&mut world, 100, 105, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_rotatable_on_tile(&mut world, item_pos, ItemTypeId(5001), 5002);

    world
        .enqueue_player_turn(cid, obj)
        .expect("rotatable on tile resolves");

    // D6: builder enqueues `Go` before `Wait{100}` + `Turn` when not adjacent.
    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(
        base.todo.queue.len(),
        4,
        "not-adjacent Turn → [Wait{{100}}, Go, Wait{{100}}, Turn]"
    );
    assert!(
        matches!(base.todo.queue[1], CreatureAction::Go),
        "front = Go (walk-to-reach)"
    );
    assert!(
        matches!(
            base.todo.queue[2],
            CreatureAction::Wait { deadline_ms: 100 }
        ),
        "second = Wait{{100}}"
    );
    assert!(
        matches!(base.todo.queue[3], CreatureAction::Turn { .. }),
        "third = Turn"
    );
    assert!(
        !base.walk_queue.is_empty(),
        "walk_queue populated for walk-to-reach"
    );
}

/// S5/D3: `Turn` execute arm with an adjacent map tile → no `Go`-prepend.
/// Dispatches to `player_rotate_item` directly; the rotatable item transforms
/// to `rotate_to` (mirrors `s5_use_adjacent_does_not_go_prepend`).
#[test]
fn s5_turn_adjacent_does_not_go_prepend() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    ensure_walkable_corridor_x(&mut world, 100, 101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_rotatable_on_tile(&mut world, item_pos, ItemTypeId(5001), 5002);

    let item_id = world
        .resolve_rotate_item_id(cid, obj)
        .expect("rotatable item resolves");

    world
        .enqueue_player_turn(cid, obj)
        .expect("rotatable on tile resolves");
    // Drain the `Wait{100}`.
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().todo.queue.pop_front();
        k.base_mut().todo.queue.pop_front();
    }

    let kind = world.execute_creature_todo_action(cid);
    // Adjacent → dispatches to `player_rotate_item` → Ok. Kind = Wait.
    assert!(
        matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
        "adjacent Turn → Wait (no Go-prepend)"
    );
    let base = world.creatures.get(cid).unwrap().base();
    assert!(
        base.todo.queue.is_empty(),
        "queue drained after adjacent Turn execute"
    );
    assert!(
        base.walk_queue.is_empty(),
        "no walk_queue for adjacent Turn"
    );
    // Verify the rotate actually fired (item transformed to `rotate_to`).
    assert_eq!(
        world.items.get(item_id).unwrap().item_type,
        ItemTypeId(5002),
        "adjacent Turn rotated the item"
    );
}

/// S5/D6: `enqueue_player_turn` with no path to target → `Err(ThereIsNoWay)`.
/// Same as `s5_use_no_path_to_target_applies_result_catch` — the C++ `ToDoTurn`
/// builder calls `ToDoGo(…)` which throws `NOWAY` (`cract.cc:1096-1104`).
#[test]
fn s5_turn_no_path_to_target_applies_result_catch() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    // Rotatable on an isolated tile — no walkable path from player.
    let item_pos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, player_pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, item_pos, TEST_SYNTHETIC_GROUND_WP);
    // No corridor between (100,100) and (105,100) — tiles 101-104 are missing.
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_rotatable_on_tile(&mut world, item_pos, ItemTypeId(5001), 5002);

    let result = world.enqueue_player_turn(cid, obj);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::ThereIsNoWay),
        "no path → ThereIsNoWay (C++ NOWAY)"
    );
    assert!(
        world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "failed builder must not enqueue anything"
    );
}

// === F8 D2/D6 — z-floor gate tests ===
// C++ ref: `cract.cc:1131-1135/1272-1276/1332-1336` `UPSTAIRS`/`DOWNSTAIRS`;
//          `info.cc:233-257` `ObjectInRange` `posz == ObjZ` precondition.

/// D2/D6 — `enqueue_player_use` rejects a map-tile source below the player
/// (player z=6, item z=7 → player above object → `FirstGoDownStairs`).
/// C++ ref: `cract.cc:1276-1278` `if(this->posz < ObjZ) throw DOWNSTAIRS`.
#[test]
fn enqueue_player_use_rejects_cross_floor_below_with_downstairs() {
    let mut world = beat_driven_test_world();
    // player z=6 < item z=7 → player above object → DOWNSTAIRS.
    let player_pos = Position::new(100, 100, 6);
    let item_pos = Position::new(101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = place_bag_on_tile(&mut world, item_pos);

    let result = world.enqueue_player_use(cid, obj1, None, 0);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::FirstGoDownStairs),
        "player above object (z=6 < z=7) → DOWNSTAIRS"
    );
    assert!(
        world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "z-floor reject must not enqueue anything"
    );
}

/// D2/D6 — `enqueue_player_use` rejects a map-tile source above the player
/// (player z=7, item z=6 → player deeper than object → `FirstGoUpStairs`).
/// C++ ref: `cract.cc:1272-1276` `if(this->posz > ObjZ) throw UPSTAIRS`.
#[test]
fn enqueue_player_use_rejects_cross_floor_above_with_upstairs() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 6);
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = place_bag_on_tile(&mut world, item_pos);

    let result = world.enqueue_player_use(cid, obj1, None, 0);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::FirstGoUpStairs),
        "player deeper than object (z=7 > z=6) → UPSTAIRS"
    );
    assert!(
        world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "z-floor reject must not enqueue anything"
    );
}

/// D2/D6 — `enqueue_player_use` accepts a same-z map-tile source (the
/// existing happy path; this guards against the z-gate over-firing).
#[test]
fn enqueue_player_use_accepts_same_floor_map_tile() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = place_bag_on_tile(&mut world, item_pos);

    world
        .enqueue_player_use(cid, obj1, None, 0)
        .expect("same-z map tile passes the z-floor gate");
    assert_eq!(
        world.creatures.get(cid).unwrap().base().todo.queue.len(),
        3,
        "same-z → [Wait{{100}}, Wait{{100}}, Use]"
    );
}

/// D2/D6 — `enqueue_player_move` rejects a cross-floor map-tile source.
/// C++ ref: `cract.cc:1131-1135`.
#[test]
fn enqueue_player_move_rejects_cross_floor_with_upstairs() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 6);
    let dest = Position::new(105, 100, 6);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_gold_on_tile(&mut world, item_pos);

    // player z=7 > item z=6 → UPSTAIRS.
    let result = world.enqueue_player_move(cid, obj, dest, 1);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::FirstGoUpStairs),
        "Move cross-floor source → UPSTAIRS"
    );
    assert!(
        world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "z-floor reject must not enqueue anything"
    );
}

/// D2/D6 — `enqueue_player_move` rejects a cross-floor source below the player.
#[test]
fn enqueue_player_move_rejects_cross_floor_with_downstairs() {
    let mut world = beat_driven_test_world();
    // player z=6, item z=7 → player above object → DOWNSTAIRS.
    let player_pos = Position::new(100, 100, 6);
    let item_pos = Position::new(101, 100, 7);
    let dest = Position::new(105, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_gold_on_tile(&mut world, item_pos);

    let result = world.enqueue_player_move(cid, obj, dest, 1);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::FirstGoDownStairs),
        "Move cross-floor source → DOWNSTAIRS"
    );
    assert!(
        world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "z-floor reject must not enqueue anything"
    );
}

/// D2/D6 — `enqueue_player_turn` rejects a cross-floor map-tile source.
/// C++ ref: `cract.cc:1334-1338`.
#[test]
fn enqueue_player_turn_rejects_cross_floor_with_upstairs() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 6);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_rotatable_on_tile(&mut world, item_pos, ItemTypeId(5001), 5002);

    let result = world.enqueue_player_turn(cid, obj);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::FirstGoUpStairs),
        "Turn cross-floor source → UPSTAIRS"
    );
    assert!(
        world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "z-floor reject must not enqueue anything"
    );
}

/// D2/D6 — `enqueue_player_turn` rejects a cross-floor source below the player.
#[test]
fn enqueue_player_turn_rejects_cross_floor_with_downstairs() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 6);
    let item_pos = Position::new(101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj = place_rotatable_on_tile(&mut world, item_pos, ItemTypeId(5001), 5002);

    let result = world.enqueue_player_turn(cid, obj);
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::FirstGoDownStairs),
        "Turn cross-floor source → DOWNSTAIRS"
    );
    assert!(
        world.creatures.get(cid).unwrap().base().todo.is_empty(),
        "z-floor reject must not enqueue anything"
    );
}

/// D2/D6 — inventory/container sources (`pos.x == 0xFFFF`) skip the z-gate.
/// The z-floor only applies to map-tile sources (`cract.cc:1131` `if(ObjX != 0xFFFF)`).
#[test]
fn validate_action_object_z_floor_skips_inventory_source() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    // Inventory slot encoding: pos.x = 0xFFFF — z is irrelevant.
    let inv_obj = ActionObjectRef {
        pos: Position::new(0xFFFF, 0x40 | 1, 99),
        stack_pos: 0,
        sprite_id: 0,
        creature_id: None,
    };

    let result = world.validate_action_object_z_floor(cid, inv_obj);
    assert!(
        result.is_ok(),
        "inventory source skips z-floor gate regardless of z"
    );
}

// === Empty-ground UseItemEx targets (rune floor aim) ===
// Ground has no SlotMap ItemId — validate_use_ex_target_ref must accept the
// tile by position so player_cast_rune can miss-poff (SD) or AoE (GFB).

/// Inventory slot `CONST_SLOT_AMMO` (10) + empty map tile as use-with target.
fn inventory_rune_and_empty_ground(
    world: &mut crate::game_world::GameWorld,
    rune_type: u16,
    need_target: bool,
) -> (
    tfs_rust_common::ConnId,
    CreatureId,
    ActionObjectRef,
    ActionObjectRef,
) {
    use tfs_rust_common::ConnId;
    use tfs_rust_content::spells::RuneSpellDef;

    let player_pos = Position::new(100, 100, 7);
    let ground_pos = Position::new(105, 100, 7);
    let cid = insert_test_player(world, player_pos);
    let conn = ConnId(1);
    world.register_conn_mapping(conn, cid);
    ensure_walkable_tile(&mut world.map, ground_pos, TEST_SYNTHETIC_GROUND_WP);

    let rune_id = world.items.insert(crate::item::Item::new_single(rune_type));
    if let Some(p) = world.creatures.player_mut(cid) {
        // CONST_SLOT_AMMO = 10 → array index 9
        p.equipment_slots[9] = Some(rune_id);
    }

    std::sync::Arc::make_mut(&mut world.spells)
        .runes_by_id
        .insert(
            rune_type,
            RuneSpellDef {
                name: if need_target {
                    "Sudden Death".into()
                } else {
                    "Great Fireball".into()
                },
                rune_id: rune_type,
                charges: 1,
                need_target,
                allow_far_use: true,
                check_floor: true,
                is_aggressive: true,
                ..Default::default()
            },
        );

    let obj1 = ActionObjectRef {
        pos: Position::new(0xFFFF, 10, 0), // inventory ammo slot
        stack_pos: 0,
        sprite_id: rune_type,
        creature_id: None,
    };
    // Client empty-ground aim: stackpos 0 + ground sprite — no ItemId on tile.
    let obj2 = ActionObjectRef {
        pos: ground_pos,
        stack_pos: 0,
        // 7.72 `GetObject` matches the client type: the ground's own.
        sprite_id: TEST_SYNTHETIC_GROUND_WP.get(),
        creature_id: None,
    };
    (conn, cid, obj1, obj2)
}

#[test]
fn validate_use_ex_target_ref_accepts_empty_ground_tile() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let ground_pos = Position::new(105, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    ensure_walkable_tile(&mut world.map, ground_pos, TEST_SYNTHETIC_GROUND_WP);

    let obj = ActionObjectRef {
        pos: ground_pos,
        stack_pos: 0,
        sprite_id: TEST_SYNTHETIC_GROUND_WP.get(),
        creature_id: None,
    };
    world
        .validate_use_ex_target_ref(cid, obj)
        .expect("empty ground map tile must be a valid UseItemEx target");
    // No creature there: type 99 is `NOTACCESSIBLE` (`cract.cc:1326`).
    let creature_aim = ActionObjectRef {
        sprite_id: 99,
        ..obj
    };
    assert_eq!(
        world.validate_use_ex_target_ref(cid, creature_aim),
        Err(crate::return_value::ReturnValue::NotPossible)
    );
}

#[test]
fn validate_use_ex_target_ref_rejects_void_map_tile() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let void = ActionObjectRef {
        pos: Position::new(200, 200, 7),
        stack_pos: 0,
        sprite_id: 0,
        creature_id: None,
    };
    assert_eq!(
        world.validate_use_ex_target_ref(cid, void),
        Err(crate::return_value::ReturnValue::NotPossible)
    );
}

/// needTarget rune on empty ground → enqueue OK, cast miss → POFF + cancel.
#[test]
fn need_target_rune_on_empty_ground_poffs_as_miss() {
    let mut world = beat_driven_test_world();
    let (conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2268, true);

    world
        .enqueue_player_use(cid, obj1, Some(obj2), 0)
        .expect("empty-ground UseItemEx must enqueue (not NotPossible at validate)");

    // Skip Wait{100} — execute Use directly.
    let use_action = world
        .creatures
        .get_mut(cid)
        .unwrap()
        .base_mut()
        .todo
        .queue
        .pop_back()
        .expect("Use action");
    let CreatureAction::Use {
        obj1,
        obj2,
        open_index,
        ..
    } = use_action
    else {
        panic!("expected Use, got {use_action:?}");
    };
    world.sessions.outgoing.clear();
    let result = world.execute_player_use(cid, obj1, obj2, open_index);
    // `UseMagicItem` catches `NOCREATURE` itself (`magic.cc:4329-4337`): the use
    // returns normally after the POFF and the result text.
    assert_eq!(result, Ok(()), "SD miss is answered inside the rune use");

    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("caster must receive POFF packet");
    assert!(
        pkts.iter()
            .any(|p| p.len() >= 7 && p[0] == 0x83 && p[p.len() - 1] == 3),
        "needTarget miss must broadcast CONST_ME_POFF (3) on caster"
    );
}

/// Floor AoE rune (GFB) on empty ground reaches cast (not blocked at validate).
/// Without a Lua `onCastSpell`, fire returns false → NotPossible + POFF — still
/// proves we passed the empty-ground gate and skipped the needTarget miss arm.
#[test]
fn floor_aoe_rune_on_empty_ground_reaches_cast() {
    let mut world = beat_driven_test_world();
    let (conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2304, false);

    world
        .enqueue_player_use(cid, obj1, Some(obj2), 0)
        .expect("GFB empty-ground aim must enqueue");

    let use_action = world
        .creatures
        .get_mut(cid)
        .unwrap()
        .base_mut()
        .todo
        .queue
        .pop_back()
        .expect("Use action");
    let CreatureAction::Use {
        obj1,
        obj2,
        open_index,
        ..
    } = use_action
    else {
        panic!("expected Use, got {use_action:?}");
    };
    world.sessions.outgoing.clear();
    let result = world.execute_player_use(cid, obj1, obj2, open_index);
    assert_ne!(
        result,
        Err(crate::return_value::ReturnValue::CanOnlyUseThisRuneOnCreatures),
        "need_target=false must not take the SD miss arm"
    );
    assert_eq!(
        result,
        Err(crate::return_value::ReturnValue::NotPossible),
        "no Lua callback → cast fails after validation (proves cast was reached)"
    );
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("failed cast still emits POFF from player_cast_rune");
    assert!(
        pkts.iter()
            .any(|p| p.len() >= 7 && p[0] == 0x83 && p[p.len() - 1] == 3),
        "cast path must have run (POFF on Lua miss)"
    );
}

fn pop_and_execute_use(
    world: &mut crate::game_world::GameWorld,
    cid: CreatureId,
) -> Result<(), crate::return_value::ReturnValue> {
    let use_action = world
        .creatures
        .get_mut(cid)
        .unwrap()
        .base_mut()
        .todo
        .queue
        .pop_back()
        .expect("Use action");
    let CreatureAction::Use {
        obj1,
        obj2,
        open_index,
        ..
    } = use_action
    else {
        panic!("expected Use, got {use_action:?}");
    };
    world.execute_player_use(cid, obj1, obj2, open_index)
}

fn ammo_rune_count(world: &crate::game_world::GameWorld, cid: CreatureId) -> u16 {
    let Some(p) = world.creatures.player(cid) else {
        panic!("player");
    };
    let item_id = p.equipment_slots[9].expect("ammo rune");
    world.items.get(item_id).expect("rune item").count
}

#[test]
fn rune_cast_blocks_when_magic_level_too_low() {
    let mut world = beat_driven_test_world();
    let (_conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2304, false);
    std::sync::Arc::make_mut(&mut world.spells)
        .runes_by_id
        .get_mut(&2304)
        .unwrap()
        .rune_magic_level = 15;
    world
        .enqueue_player_use(cid, obj1, Some(obj2), 0)
        .expect("enqueue");
    assert_eq!(
        pop_and_execute_use(&mut world, cid),
        Err(crate::return_value::ReturnValue::NotRequiredLevelToUseRune)
    );
    assert_eq!(ammo_rune_count(&world, cid), 1, "ML fail must not consume");
}

#[test]
fn rune_cast_blocks_when_earliest_spell_time_pending() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1_000;
    let (_conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2304, false);
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().earliest_spell_server_ms = 5_000;
    }
    world
        .enqueue_player_use(cid, obj1, Some(obj2), 0)
        .expect("enqueue");
    assert_eq!(
        pop_and_execute_use(&mut world, cid),
        Err(crate::return_value::ReturnValue::YouAreExhausted)
    );
    assert_eq!(ammo_rune_count(&world, cid), 1, "exhaust must not consume");
}

#[test]
fn aggressive_rune_in_pz_does_not_consume() {
    use tfs_rust_common::enums::ZoneType;

    let mut world = beat_driven_test_world();
    let (_conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2304, false);
    let pos = world.creatures.get(cid).unwrap().position();
    if let Some(tile) = world.map.get_tile_mut(pos) {
        tile.body_mut().zone = ZoneType::Protection;
    }
    world
        .enqueue_player_use(cid, obj1, Some(obj2), 0)
        .expect("enqueue");
    assert_eq!(
        pop_and_execute_use(&mut world, cid),
        Err(crate::return_value::ReturnValue::ActionNotPermittedInProtectionZone)
    );
    assert_eq!(ammo_rune_count(&world, cid), 1, "PZ fail must not consume");
}

/// `magic.cc:4099-4101`: an aggressive rune aimed at an inventory object is NOROOM,
/// outside the try — no POFF and no charge used.
#[test]
fn aggressive_rune_on_inventory_target_is_noroom_without_poff_or_charge() {
    let mut world = beat_driven_test_world();
    let (conn, cid, obj1, _ground) = inventory_rune_and_empty_ground(&mut world, 2304, false);
    let helmet = world.items.insert(crate::item::Item::new_single(2457));
    if let Some(p) = world.creatures.player_mut(cid) {
        // CONST_SLOT_HEAD = 1 → array index 0
        p.equipment_slots[0] = Some(helmet);
    }
    let obj2 = ActionObjectRef {
        pos: Position::new(0xFFFF, 1, 0),
        stack_pos: 0,
        sprite_id: 2457,
        creature_id: None,
    };
    world
        .enqueue_player_use(cid, obj1, Some(obj2), 0)
        .expect("enqueue");
    world.sessions.outgoing.clear();
    assert_eq!(
        pop_and_execute_use(&mut world, cid),
        Err(crate::return_value::ReturnValue::NotEnoughRoom)
    );
    assert_eq!(
        crate::return_value::ReturnValue::NotEnoughRoom.description(),
        "There is not enough room."
    );
    assert_eq!(ammo_rune_count(&world, cid), 1, "NOROOM must not consume");
    let poff = world.sessions.outgoing.get(&conn).is_some_and(|pkts| {
        pkts.iter()
            .any(|p| p.len() >= 7 && p[0] == 0x83 && p[p.len() - 1] == 3)
    });
    assert!(!poff, "NOROOM is outside the try: no POFF");
}

/// Exhausted SD on empty ground: EXHAUSTED is thrown before NOCREATURE
/// (`magic.cc:4085-4107`) — no POFF, no damage-variation draw.
#[test]
fn exhausted_need_target_rune_on_empty_ground_is_exhausted_without_poff_or_roll() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1_000;
    let (conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2268, true);
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().earliest_spell_server_ms = 5_000;
    }
    world
        .enqueue_player_use(cid, obj1, Some(obj2), 0)
        .expect("enqueue");
    let rng_before = world.parity_rng.clone();
    world.sessions.outgoing.clear();
    assert_eq!(
        pop_and_execute_use(&mut world, cid),
        Err(crate::return_value::ReturnValue::YouAreExhausted)
    );
    let expected = rng_before;
    assert_eq!(
        world.parity_rng.random(0, 1_000_000),
        expected.random(0, 1_000_000),
        "exhausted rune must not draw RNG"
    );
    let poff = world.sessions.outgoing.get(&conn).is_some_and(|pkts| {
        pkts.iter()
            .any(|p| p.len() >= 7 && p[0] == 0x83 && p[p.len() - 1] == 3)
    });
    assert!(!poff, "exhausted rune must not POFF");
    assert_eq!(ammo_rune_count(&world, cid), 1);
}

/// PZ caster aiming SD at empty ground gets PROTECTIONZONE, not NOCREATURE.
#[test]
fn pz_need_target_rune_on_empty_ground_reports_pz() {
    use tfs_rust_common::enums::ZoneType;

    let mut world = beat_driven_test_world();
    let (_conn, cid, obj1, obj2) = inventory_rune_and_empty_ground(&mut world, 2268, true);
    let pos = world.creatures.get(cid).unwrap().position();
    if let Some(tile) = world.map.get_tile_mut(pos) {
        tile.body_mut().zone = ZoneType::Protection;
    }
    world
        .enqueue_player_use(cid, obj1, Some(obj2), 0)
        .expect("enqueue");
    assert_eq!(
        pop_and_execute_use(&mut world, cid),
        Err(crate::return_value::ReturnValue::ActionNotPermittedInProtectionZone)
    );
}

/// Shipped fire field rune (no explicit `rune:isAggressive`) is corpus-aggressive
/// (magic.cc InitSpells Flags = 1), so a PZ caster is refused (magic.cc:4091-4102).
#[test]
fn shipped_fire_field_rune_in_pz_is_refused() {
    use tfs_rust_common::enums::ZoneType;

    const FIRE_FIELD_RUNE: u16 = 3188;
    let data_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let mut runtime = tfs_rust_lua::LuaRuntime::new().expect("runtime");
    let registry = runtime
        .load_spell_scripts(&data_root)
        .expect("spell scripts load");
    let mut shipped = registry
        .runes_by_id
        .get(&FIRE_FIELD_RUNE)
        .cloned()
        .expect("fire field rune registered");
    assert!(shipped.is_aggressive, "fire field must load as aggressive");
    // Test player has ML 0; the ML gate runs before the PZ gate.
    shipped.rune_magic_level = 0;
    shipped.magic_level = 0;

    let mut world = beat_driven_test_world();
    let (_conn, cid, obj1, obj2) =
        inventory_rune_and_empty_ground(&mut world, FIRE_FIELD_RUNE, false);
    std::sync::Arc::make_mut(&mut world.spells)
        .runes_by_id
        .insert(FIRE_FIELD_RUNE, shipped);
    let pos = world.creatures.get(cid).unwrap().position();
    if let Some(tile) = world.map.get_tile_mut(pos) {
        tile.body_mut().zone = ZoneType::Protection;
    }
    world
        .enqueue_player_use(cid, obj1, Some(obj2), 0)
        .expect("enqueue");
    assert_eq!(
        pop_and_execute_use(&mut world, cid),
        Err(crate::return_value::ReturnValue::ActionNotPermittedInProtectionZone)
    );
    assert_eq!(ammo_rune_count(&world, cid), 1, "PZ fail must not consume");
}

// === Single-object Use on bare ground (no SlotMap ItemId) ===
// 772 `GetObject` matches bank by TypeID (`info.cc:412-419`). Wrong TypeID →
// NOTACCESSIBLE (no walk). Non-usable ground after walk → NOTUSABLE
// ("You cannot use this object."), not "Sorry, not possible."

fn bare_ground_use_ref(pos: Position) -> ActionObjectRef {
    ActionObjectRef {
        pos,
        stack_pos: 0,
        sprite_id: TEST_SYNTHETIC_GROUND_WP.get(), // server id; client_id often 0 in tests
        creature_id: None,
    }
}

#[test]
fn enqueue_player_use_bare_ground_walks_when_not_adjacent() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let ground_pos = Position::new(105, 100, 7);
    ensure_walkable_corridor_x(&mut world, 100, 105, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = bare_ground_use_ref(ground_pos);

    world
        .enqueue_player_use(cid, obj1, None, 0)
        .expect("bare ground must validate for UseItem");

    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(
        base.todo.queue.len(),
        4,
        "not-adjacent bare-ground Use → [Wait{{100}}, Go, Wait{{100}}, Use]"
    );
    assert!(matches!(base.todo.queue[1], CreatureAction::Go));
    assert!(matches!(
        base.todo.queue[2],
        CreatureAction::Wait { deadline_ms: 100 }
    ));
    assert!(matches!(base.todo.queue[3], CreatureAction::Use { .. }));
    assert!(!base.walk_queue.is_empty());
}

#[test]
fn enqueue_player_use_bare_ground_rejects_wrong_typeid() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let ground_pos = Position::new(105, 100, 7);
    ensure_walkable_corridor_x(&mut world, 100, 105, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    let obj1 = ActionObjectRef {
        pos: ground_pos,
        stack_pos: 0,
        sprite_id: 9999, // not ground TypeID — 772 GetObject → NONE,
        creature_id: None,
    };

    assert_eq!(
        world.enqueue_player_use(cid, obj1, None, 0),
        Err(crate::return_value::ReturnValue::NotPossible),
        "wrong TypeID → NotPossible (NOTACCESSIBLE); must not walk"
    );
    let base = world.creatures.get(cid).unwrap().base();
    assert!(base.todo.queue.is_empty(), "no ToDo on failed GetObject");
    assert!(base.walk_queue.is_empty(), "no walk on wrong TypeID");
}

#[test]
fn execute_player_use_plain_ground_cannot_use_this_object() {
    use tfs_rust_common::ConnId;

    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let ground_pos = Position::new(101, 100, 7);
    ensure_walkable_corridor_x(&mut world, 100, 101, 100, 7);
    let cid = insert_test_player(&mut world, player_pos);
    world.register_conn_mapping(ConnId(1), cid);
    let obj1 = bare_ground_use_ref(ground_pos);

    world
        .enqueue_player_use(cid, obj1, None, 0)
        .expect("adjacent bare ground enqueues");
    // Drain Wait{100}; Use is next.
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().todo.queue.pop_front();
        k.base_mut().todo.queue.pop_front();
    }
    let use_action = world
        .creatures
        .get_mut(cid)
        .unwrap()
        .base_mut()
        .todo
        .queue
        .pop_front();
    let Some(CreatureAction::Use {
        obj1,
        obj2,
        open_index,
        ..
    }) = use_action
    else {
        panic!("expected Use, got {use_action:?}");
    };
    assert_eq!(
        world.execute_player_use(cid, obj1, obj2, open_index),
        Err(crate::return_value::ReturnValue::CannotUseThisObject),
        "plain ground → NOTUSABLE / You cannot use this object."
    );
}

/// 772 type 430 is "a stone tile" (a switch, `objects.srv`), not a floor change: using it
/// with no use rule is `NOTUSABLE` and the player stays on its floor.
#[test]
fn execute_player_use_stone_tile_ground_does_not_change_floor() {
    use tfs_rust_common::ConnId;

    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let grate_pos = Position::new(101, 100, 7);
    let dest = Position::new(101, 100, 8);
    ensure_walkable_tile(&mut world.map, player_pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, grate_pos, ItemTypeId(430));
    ensure_walkable_tile(&mut world.map, dest, TEST_SYNTHETIC_GROUND_WP);
    let cid = insert_test_player(&mut world, player_pos);
    world.register_conn_mapping(ConnId(1), cid);

    let obj1 = ActionObjectRef {
        pos: grate_pos,
        stack_pos: 0,
        sprite_id: 430,
        creature_id: None,
    };
    world
        .enqueue_player_use(cid, obj1, None, 0)
        .expect("teleport ground validates");
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().todo.queue.pop_front(); // Wait
        k.base_mut().todo.queue.pop_front();
    }
    let use_action = world
        .creatures
        .get_mut(cid)
        .unwrap()
        .base_mut()
        .todo
        .queue
        .pop_front();
    let Some(CreatureAction::Use {
        obj1,
        obj2,
        open_index,
        ..
    }) = use_action
    else {
        panic!("expected Use, got {use_action:?}");
    };
    assert_eq!(
        world.execute_player_use(cid, obj1, obj2, open_index),
        Err(crate::return_value::ReturnValue::CannotUseThisObject),
    );
    assert_eq!(
        world.creatures.get(cid).unwrap().position(),
        player_pos,
        "a stone tile is no floor change"
    );
}

/// G9 — fist (GetDistance==1) does not prepend Wait(100).
#[test]
fn ranged_attack_builder_skips_wait_for_fist() {
    let mut world = beat_driven_test_world();
    let cid = insert_test_player(&mut world, Position::new(100, 100, 7));
    assert_eq!(world.player_weapon_distance(cid), 1);
    assert!(world.enqueue_creature_attack(cid));
    let todo = &world.creatures.get(cid).unwrap().base().todo;
    assert_eq!(todo.queue.len(), 1);
    assert!(matches!(todo.queue[0], CreatureAction::Attack));
}

/// From protocol 780 a held hotkey's repeat is dropped while its use is still queued;
/// 7.72 (no hotkeys) and non-hotkey uses keep `ToDoAdd`'s clear-and-restart.
#[test]
fn hotkey_use_repeat_dropped_only_from_780_while_queued() {
    let hotkey = Position::new(0xFFFF, 0, 0);
    let held_use = CreatureAction::Use {
        obj1: ActionObjectRef {
            pos: hotkey,
            stack_pos: 0,
            sprite_id: 3198,
            creature_id: None,
        },
        obj2: None,
        open_index: 0,
        bound: None,
    };
    for (version, dropped) in [
        (tfs_rust_common::ProtocolVersion::V772, false),
        (tfs_rust_common::ProtocolVersion::V800, true),
    ] {
        let mut world = beat_driven_test_world();
        world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
        let cid = insert_test_player(&mut world, Position::new(100, 100, 7));
        assert!(
            !world.hotkey_use_already_queued(cid, hotkey),
            "nothing queued yet"
        );
        world
            .creatures
            .get_mut(cid)
            .unwrap()
            .base_mut()
            .todo
            .queue
            .push_back(held_use.clone());
        assert_eq!(world.hotkey_use_already_queued(cid, hotkey), dropped);
        // A use from the backpack or a body slot is never dropped.
        assert!(!world.hotkey_use_already_queued(cid, Position::new(0xFFFF, 5, 0)));
    }
}
