//! Object packets (move, use, use-with, rotate): each queues a ToDo entry and starts it
//! (`receiving.cc` `CMoveObject`, `CUseObject`, `CUseTwoObjects`, `CUseOnCreature`,
//! `CTurnObject`; `cract.cc` `ToDo*` builders).

use tfs_rust_common::game_packet::{ThrowPayload, UseItemExPayload, UseItemPayload};
use tfs_rust_common::{ConnId, Position};

use crate::creature::todo::ActionObjectRef;
use crate::game_world::GameWorld;
use crate::return_value::ReturnValue;
use crate::todo_engine::Snapback;

/// The window a container opens in when it is used on a creature: `ToDoUse(2, Obj1, Obj2)`
/// stores its object count as `Dummy`, which `Use` takes for the window (`cract.c`).
const USE_ON_CREATURE_CONTAINER_WINDOW: u8 = 2;

/// 772 `CMoveObject` (`receiving.cc:233`).
pub(super) fn throw(world: &mut GameWorld, conn_id: ConnId, payload: ThrowPayload) {
    if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
        // F8 S6 — 772 `CMoveObject` (`receiving.cc:233`): `ToDoMove(…)` + `ToDoStart`
        // (the *handler* adds no `ToDoWait`; the `ToDoMove` builder itself always
        // prepends `Wait{100}` — `cract.cc:1155,1165`, D1). Route through the
        // unified ToDo engine instead of the reactive executor. `TDMove` delay = 0
        // (`cract.cc:946-948` default), clamped to 1 for forward progress
        // (`cract.cc:1016`). `ToDoAdd` preamble clears any pending armed action +
        // snapback (`cract.cc:993-1000`). Phase 4: 1098 reactive `player_move_thing`
        // path deleted — both eras use the ToDo `TDMove` builder.
        let obj = ActionObjectRef {
            pos: payload.from_pos,
            stack_pos: payload.from_stack_pos,
            sprite_id: payload.sprite_id,
            creature_id: None,
        };
        if !world.packet_positions_visible(cid, &[payload.from_pos, payload.to_pos]) {
            return;
        }
        // `CMoveObject` drops an unknown type and a cumulative type with count 0
        // (`receiving.c:729-730`).
        if world.move_object_packet_refused(payload.sprite_id, payload.count) {
            return;
        }
        // A throw before the first `ToDoAdd` leaves the running list alone: only the
        // error is sent, and `ToDoYield` starts a list only when none is running
        // (`cract.c:1007-1021`, `:908-912`).
        if let Some(rv) = world.move_refused_before_queue(cid, obj, payload.to_pos) {
            world.send_cancel_message(conn_id, rv);
            if !world.player_todo_list_running(cid) {
                world.creature_todo_yield(cid);
            }
            return;
        }
        if world.walk_already_ends_at(cid, payload.from_pos) {
            return;
        }
        let snapback = world.player_todo_clear_with_snapback(conn_id, cid);
        if let Err(rv) = world.enqueue_player_move(cid, obj, payload.to_pos, payload.count) {
            // `CMoveObject` queues nothing before `ToDoGo`, so there is one snapback in all.
            world.snapback_on_no_way(cid, rv, snapback);
            // `CMoveObject` catch: `SendResult` + `ToDoYield` (`receiving.cc:280-285`).
            world.send_cancel_message(conn_id, rv);
            world.creature_todo_yield(cid);
        } else {
            // `ToDoStart` with `CalculateDelay` (`cract.cc:1061-1075`).
            world.todo_start(cid);
        }
    }
}

/// 772 `CUseObject` (`receiving.cc:384`).
pub(super) fn use_item(world: &mut GameWorld, conn_id: ConnId, payload: UseItemPayload) {
    if crate::lua::scope::is_hotkey_use_position(payload.pos) && !world.hotkey_use_enabled() {
        crate::analytics::security::note_hotkey_use_without_hotkeys(world, conn_id);
        return;
    }
    // `CUseObject` drops a multi-use type before queueing (`receiving.cc:402-405`).
    if world.use_object_type_refused(payload.sprite_id) {
        return;
    }
    if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
        // F8 S6 — 772 `CUseObject` (`receiving.cc:384`): `ToDoWait(100)` + `ToDoUse(1,…)`
        // + `ToDoStart`. Route through the unified ToDo engine; the `Wait{100}` entry
        // drives the 100ms floor and the execute arm applies the multiuse gate (S3,
        // single-object use is ungated). `ToDoAdd` preamble clears any pending armed
        // action + snapback (`cract.cc:993-1000`). Phase 4: 1098 reactive
        // `player_use_item` path deleted — both eras use the ToDo `TDUse` builder.
        if world.hotkey_use_already_queued(cid, payload.pos) {
            return;
        }
        let obj = ActionObjectRef {
            pos: payload.pos,
            stack_pos: payload.stack_pos,
            sprite_id: payload.sprite_id,
            creature_id: None,
        };
        if !world.packet_positions_visible(cid, &[payload.pos]) {
            return;
        }
        world.player_todo_clear_with_snapback(conn_id, cid);
        if let Err(rv) = world.enqueue_player_use(cid, obj, None, payload.index) {
            world.snapback_on_no_way(cid, rv, Snapback::NotSent);
            // `CUseObject` / `CUseTwoObjects` / `CUseOnCreature` catch: `SendResult`,
            // `ToDoClear`, `ToDoYield` (`receiving.cc:420-424`).
            world.send_cancel_message(conn_id, rv);
            world.creature_todo_yield(cid);
        } else {
            // `ToDoStart` with `CalculateDelay` (`cract.cc:1061-1075`).
            world.todo_start(cid);
        }
    }
}

/// 772 `CUseTwoObjects` (`receiving.cc:430`).
pub(super) fn use_item_ex(world: &mut GameWorld, conn_id: ConnId, payload: UseItemExPayload) {
    if crate::lua::scope::is_hotkey_use_position(payload.from_pos) && !world.hotkey_use_enabled() {
        crate::analytics::security::note_hotkey_use_without_hotkeys(world, conn_id);
        return;
    }
    if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
        // F8 S6 — 772 `CUseTwoObjects` (`receiving.cc:430`): `ToDoWait(100)` +
        // `ToDoUse(2,…)` + `ToDoStart`. Same ToDo routing as `UseItem`; the execute
        // arm gates two-object use on `EarliestMultiuseTime` (S3). `open_index` = 0
        // (`UseItemEx` has no index byte). Phase 4: 1098 reactive path deleted.
        if world.hotkey_use_already_queued(cid, payload.from_pos) {
            return;
        }
        // `CUseTwoObjects` drops a first type that is not multi-use (`receiving.c:890`).
        if world.use_two_objects_type_refused(payload.from_sprite_id) {
            return;
        }
        let obj1 = ActionObjectRef {
            pos: payload.from_pos,
            stack_pos: payload.from_stack_pos,
            sprite_id: payload.from_sprite_id,
            creature_id: None,
        };
        let obj2 = ActionObjectRef {
            pos: payload.to_pos,
            stack_pos: payload.to_stack_pos,
            sprite_id: payload.to_sprite_id,
            creature_id: None,
        };
        if !world.packet_positions_visible(cid, &[payload.from_pos, payload.to_pos]) {
            return;
        }
        world.player_todo_clear_with_snapback(conn_id, cid);
        if let Err(rv) = world.enqueue_player_use(cid, obj1, Some(obj2), 0) {
            world.snapback_on_no_way(cid, rv, Snapback::NotSent);
            // `CUseObject` / `CUseTwoObjects` / `CUseOnCreature` catch: `SendResult`,
            // `ToDoClear`, `ToDoYield` (`receiving.cc:420-424`).
            world.send_cancel_message(conn_id, rv);
            world.creature_todo_yield(cid);
        } else {
            // `ToDoStart` with `CalculateDelay` (`cract.cc:1061-1075`).
            world.todo_start(cid);
        }
    }
}

/// TFS `ProtocolGame::parseUseWithCreature` → `Game::playerUseWithCreature`
/// (`protocolgame.cpp:930`, `game.cpp:2260`). needTarget runes (SD, HMM, …) send
/// this opcode with a wire creature id; was previously dropped in the catch-all.
pub(super) fn use_with_creature(
    world: &mut GameWorld,
    conn_id: ConnId,
    from_pos: Position,
    sprite_id: u16,
    from_stack_pos: u8,
    target_wire: u32,
) {
    if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
        // An unknown creature or one out of view: no answer (`receiving.c` `CUseOnCreature`).
        let Some(target_cid) = world.creature_by_wire_id(target_wire) else {
            return;
        };
        let Some(target_pos) = world.creatures.get(target_cid).map(|k| k.position()) else {
            return;
        };
        if !world.packet_positions_visible(cid, &[from_pos, target_pos]) {
            return;
        }
        if world.drop_use_on_creature(from_pos, target_cid) {
            return;
        }
        if world.hotkey_use_already_queued(cid, from_pos) {
            return;
        }
        // TFS `Game::playerUseWithCreature` — silent drop outside `areInRange<7,5,0>`
        // (`game.cpp:2272-2274`). Far-use runes fire from standing tile within this box.
        let Some(player_pos) = world.creatures.get(cid).map(|k| k.position()) else {
            return;
        };
        if player_pos.z != target_pos.z
            || (i32::from(player_pos.x) - i32::from(target_pos.x)).unsigned_abs() > 7
            || (i32::from(player_pos.y) - i32::from(target_pos.y)).unsigned_abs() > 5
        {
            // 772 `CUseOnCreature` `OUTOFRANGE` (`receiving.cc:524-529`).
            world.send_cancel_message(conn_id, ReturnValue::DestinationOutOfReach);
            return;
        }
        let obj1 = ActionObjectRef {
            pos: from_pos,
            stack_pos: from_stack_pos,
            sprite_id,
            creature_id: None,
        };
        // Synthetic obj2 at the creature's tile — seed dest for `UseMagicItem` walk.
        let obj2 = ActionObjectRef {
            pos: target_pos,
            stack_pos: 0,
            sprite_id: 0,
            creature_id: Some(target_cid),
        };
        // `GetObject` fails before anything is queued: only the message, the running list
        // goes on (`receiving.c` `CUseOnCreature`).
        if let Err(rv) = world.validate_use_object_ref(cid, obj1) {
            world.send_cancel_message(conn_id, rv);
            return;
        }
        world.player_todo_clear_with_snapback(conn_id, cid);
        if let Err(rv) =
            world.enqueue_player_use(cid, obj1, Some(obj2), USE_ON_CREATURE_CONTAINER_WINDOW)
        {
            world.snapback_on_no_way(cid, rv, Snapback::NotSent);
            // `CUseObject` / `CUseTwoObjects` / `CUseOnCreature` catch: `SendResult`,
            // `ToDoClear`, `ToDoYield` (`receiving.cc:420-424`).
            world.send_cancel_message(conn_id, rv);
            world.creature_todo_yield(cid);
        } else {
            // `ToDoStart` with `CalculateDelay` (`cract.cc:1061-1075`).
            world.todo_start(cid);
        }
    }
}

/// F8 S6 — 772 `CTurnObject` (`receiving.cc:549`): `ToDoWait(100)` + `ToDoTurn(…)` +
/// `ToDoStart`. Rotates a rotatable *item* (wall torch/rope) — **not** `CRotate` (player
/// facing, `receiving.cc:213`, already immediate via `GamePacket::Turn`). This arm is
/// new in S6: `RotateItem` previously fell through to the catch-all `_ => trace!`
/// (§0.1 F2). The executor (`player_rotate_item`) was built in S4. Phase 4: 1098
/// reactive path deleted — both eras use the ToDo `TDTurn` builder.
pub(super) fn rotate_item(
    world: &mut GameWorld,
    conn_id: ConnId,
    pos: Position,
    sprite_id: u16,
    stack_pos: u8,
) {
    if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
        let obj = ActionObjectRef {
            pos,
            stack_pos,
            sprite_id,
            creature_id: None,
        };
        // `CheckVisibility` (`receiving.c:974`).
        if !world.packet_positions_visible(cid, &[pos]) {
            return;
        }
        world.player_todo_clear_with_snapback(conn_id, cid);
        if let Err(rv) = world.enqueue_player_turn(cid, obj) {
            world.snapback_on_no_way(cid, rv, Snapback::NotSent);
            // `CTurnObject` catch: `ToDoClear`, `SendResult`, `ToDoYield`
            // (`receiving.c:984-988`). Without the yield nothing wakes the player
            // again, and an attack in progress stops.
            world.send_cancel_message(conn_id, rv);
            world.creature_todo_yield(cid);
        } else {
            // `ToDoStart` with `CalculateDelay` (`cract.cc:1061-1075`): the head
            // `Wait{100}` waits out a step in progress too.
            world.todo_start(cid);
        }
    }
}
