//! 7.72 "pick it up, walk there, try again" for a use or a hang that is out of reach.
//!
//! `TCreature::Use` with a second object that is not next to the player
//! (`cract.cc:728-758`) and `TCreature::Move` of a `HANG` object onto a hook tile that is
//! not next to the player (`cract.cc:627-643`) both rebuild the ToDo list the same way:
//!
//! 1. `ToDoClear()`, with `SendSnapback` when a `TDGo` was still pending;
//! 2. `ToDoMove(Obj, 0xFFFF, 0, 0, 1)` when the object is not carried by the player
//!    (`GetObjectCreatureID(Obj) != ID`): `ToDoWait(100)` then a `TDMove` into the first
//!    free inventory place (`INVENTORY_ANY`);
//! 3. `ToDoGo(target, false, INT_MAX)`: the steps to stand next to the target;
//! 4. the retry: `ToDoUse(2, Obj1, Obj2)` or `ToDoMove(Obj, hook, 1)`, each a
//!    `ToDoWait(100)` and the entry;
//! 5. `ToDoStart()`.
//!
//! The pick-up happens 100 ms later as a move of its own, not at once. The retry keeps the
//! object's id, so it acts on the object wherever it is by then (in the backpack).
//!
//! `ToDoMove` and `ToDoUse` would also walk to the object first if it were not next to the
//! player, but both callers only run after the TDMove/TDUse that reached it, so the object
//! is always within reach here.

use crate::creature::todo::{ActionObjectRef, CreatureAction};
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::return_value::ReturnValue;
use crate::thing::Thing;
use crate::todo_engine::Snapback;
use std::time::Instant;
use tfs_rust_common::Position;

impl GameWorld {
    /// `GetObjectCreatureID(Obj) == CreatureID`: the item sits in the player's inventory or
    /// in a container they carry (`info.cc` `GetObjectCreatureID`).
    pub(crate) fn item_carried_by(&self, cid: CreatureId, item_id: ItemId) -> bool {
        let mut current = item_id;
        // Containers nest a bounded number of levels; the cap guards a broken parent chain.
        for _ in 0..64 {
            match self.items.get(current).and_then(|i| i.parent) {
                Some(Cylinder::Inventory { player_id, .. }) => return player_id == cid,
                Some(Cylinder::Container {
                    item_id: parent, ..
                }) => current = parent,
                Some(Cylinder::Tile { .. }) | None => return false,
            }
        }
        false
    }

    /// Steps 1 to 5 above. `retry` is the `TDUse` or `TDMove` to run once the player stands
    /// next to `target`. On `Err` the list is already cleared (and a snapback sent when
    /// `ToDoGo` found no way); the caller applies the `RESULT` catch.
    pub(crate) fn todo_carry_walk_and_retry(
        &mut self,
        cid: CreatureId,
        item_id: ItemId,
        obj: ActionObjectRef,
        target: Position,
        retry: CreatureAction,
    ) -> Result<(), ReturnValue> {
        // 1. `if(ToDoClear() && Type == PLAYER) SendSnapback(Connection)`.
        if self.creature_todo_clear(cid) {
            self.send_snapback_772(cid);
        }

        // 2. `ToDoMove(Obj, 0xFFFF, 0, 0, 1)` (`cract.cc:1235-1261`): Wait(100) + TDMove.
        if !self.item_carried_by(cid, item_id) {
            self.enqueue_creature_wait(cid, 100);
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().todo.queue.push_back(CreatureAction::Move {
                    obj,
                    dest: Position::new(0xFFFF, 0, 0),
                    count: 1,
                    bound: Some(Thing::Item(item_id)),
                });
            }
        }

        // 3. `ToDoGo(target, false, INT_MAX)` (`cract.cc` `ToDoGo`): UPSTAIRS/DOWNSTAIRS
        // first, nothing to add when already next to it, else the path or NOWAY.
        let floor_ref = ActionObjectRef {
            pos: target,
            stack_pos: 0,
            sprite_id: 0,
            creature_id: None,
        };
        if let Err(rv) = self.validate_action_object_z_floor(cid, floor_ref) {
            self.creature_todo_clear(cid);
            return Err(rv);
        }
        if !self.object_in_range(cid, target, 1) {
            if let Err(rv) = self.setup_player_walk_to_target(cid, target, Instant::now()) {
                // `ToDoGo`: `ToDoClear(); SendSnapback(); throw NOWAY;`.
                self.creature_todo_clear(cid);
                self.send_snapback_772(cid);
                return Err(rv);
            }
            let has_steps = self
                .creatures
                .get(cid)
                .is_some_and(|k| !k.base().walk_queue.is_empty());
            if has_steps && let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().todo.queue.push_back(CreatureAction::Go);
            }
        }

        // 4. The retry: `ToDoWait(100)` and the entry.
        self.enqueue_creature_wait(cid, 100);
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().todo.queue.push_back(retry);
        }

        // 5. `ToDoStart()`.
        self.todo_start(cid);
        Ok(())
    }

    /// `ToDoGo` found no path: `ToDoClear(); SendSnapback(); throw NOWAY;` (`cract.c`
    /// `ToDoGo`), whether or not a step was pending. `earlier` is the snapback of a clear
    /// that the original does not do before `ToDoGo`: both make one.
    pub(crate) fn snapback_on_no_way(
        &mut self,
        cid: CreatureId,
        rv: ReturnValue,
        earlier: Snapback,
    ) {
        if rv != ReturnValue::ThereIsNoWay {
            return;
        }
        self.creature_todo_clear(cid);
        if earlier == Snapback::NotSent {
            self.send_snapback_772(cid);
        }
    }

    /// `SendSnapback` (0xB5 with the player's facing).
    pub(crate) fn send_snapback_772(&mut self, cid: CreatureId) {
        let Some(conn) = self.conn_for_creature(cid) else {
            return;
        };
        let dir = self
            .creatures
            .get(cid)
            .map_or(0, |k| k.base().direction as u8);
        self.enqueue_encoded(conn, self.codec.encode_cancel_walk(dir));
    }
}

#[cfg(test)]
#[path = "carry_and_walk_772_tests.rs"]
mod tests;
