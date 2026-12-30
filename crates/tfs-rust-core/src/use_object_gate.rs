//! 772 packet gates that drop an object packet before anything is queued.
//!
//! `CUseObject` (`receiving.c:851`): a plain "use" packet naming a multi-use type (vials,
//! runes, rope, shovel...) is dropped: those types are only used with a target, through
//! `CUseTwoObjects`. `CUseTwoObjects` (`receiving.c:890`) drops the reverse, a "use
//! with" packet whose first type is not multi-use. `CMoveObject` (`receiving.c:729-730`)
//! drops an unknown type and a cumulative type with count 0. The OTB `Useable` flag is
//! the 7.72 `MULTIUSE` flag.
//!
//! `ToDoMove` (`cract.c:1005-1041`) throws before its first `ToDoAdd` when the object is
//! not there, is on another floor, or is an adjacent creature pushed onto a field
//! without ground. Nothing was added, so the list the player already had keeps running
//! (`ToDoAdd` is what clears it, `cract.c:883-889`) and `ToDoYield` returns on the
//! locked list.

use crate::game_world::GameWorld;

impl GameWorld {
    /// `true` when `CUseObject` returns at once for this client type id.
    pub(crate) fn use_object_type_refused(&self, client_type: u16) -> bool {
        self.items_db
            .client_to_server
            .get(&client_type)
            .and_then(|server| {
                self.items_db
                    .items
                    .get(&tfs_rust_common::ItemTypeId(*server))
            })
            .is_some_and(|t| t.useable())
    }

    /// `true` when `CUseTwoObjects` returns at once: the first type is unknown or not
    /// multi-use (`receiving.c:889-890`).
    pub(crate) fn use_two_objects_type_refused(&self, client_type: u16) -> bool {
        !self
            .items_db
            .client_to_server
            .get(&client_type)
            .and_then(|server| {
                self.items_db
                    .items
                    .get(&tfs_rust_common::ItemTypeId(*server))
            })
            .is_some_and(|t| t.useable())
    }

    /// `true` when `CMoveObject` returns at once: an unknown type, or a cumulative type
    /// with count 0 (`receiving.c:729-730`). Type 99 is a creature.
    pub(crate) fn move_object_packet_refused(&self, client_type: u16, count: u8) -> bool {
        if client_type == 99 {
            return false;
        }
        let Some(t) = self
            .items_db
            .client_to_server
            .get(&client_type)
            .and_then(|server| {
                self.items_db
                    .items
                    .get(&tfs_rust_common::ItemTypeId(*server))
            })
        else {
            return true;
        };
        t.stackable() && count == 0
    }

    /// The error `ToDoMove` throws before it adds anything to the list, if any
    /// (`cract.c:1007-1021`): `NOTACCESSIBLE` for an absent object, the stairs errors
    /// for another floor, and `NOTACCESSIBLE` for an adjacent creature whose destination
    /// has no ground.
    pub(crate) fn move_refused_before_queue(
        &mut self,
        cid: crate::ids::CreatureId,
        obj: crate::creature::todo::ActionObjectRef,
        dest: tfs_rust_common::Position,
    ) -> Option<crate::return_value::ReturnValue> {
        use crate::return_value::ReturnValue;
        let thing = self.internal_get_thing_move(cid, obj.pos, obj.stack_pos, obj.sprite_id);
        let Some(thing) = thing else {
            return Some(ReturnValue::NotPossible);
        };
        if let Err(rv) = self.validate_action_object_z_floor(cid, obj) {
            return Some(rv);
        }
        if matches!(thing, crate::Thing::Creature(_)) && self.object_in_range(cid, obj.pos, 1) {
            let has_ground = dest.x != 0xFFFF
                && self
                    .map
                    .get_tile(dest)
                    .is_some_and(|t| t.body().ground.is_some());
            if !has_ground {
                return Some(ReturnValue::NotPossible);
            }
        }
        None
    }

    /// `ToDoGo` throws `NOERROR` when the running list already ends with a step to `pos`:
    /// a click on something out of reach while the player walks to its very square is
    /// dropped without an answer, and the walk goes on (`cract.c` `ToDoGo`).
    pub(crate) fn walk_already_ends_at(
        &self,
        cid: crate::ids::CreatureId,
        pos: tfs_rust_common::Position,
    ) -> bool {
        pos.x != 0xFFFF
            && !self.object_in_range(cid, pos, 1)
            && self.creatures.get(cid).is_some_and(|k| {
                let b = k.base();
                b.todo.locked
                    && b.todo.queue.back() == Some(&crate::creature::todo::CreatureAction::Go)
                    && b.walk_destinations.front() == Some(&pos)
            })
    }

    /// 7.72 `LockToDo`: a started list is still running (a step, a wait or an attack
    /// waiting for its turn). `ToDoYield` does nothing then (`cract.c:908-912`).
    pub(crate) fn player_todo_list_running(&self, cid: crate::ids::CreatureId) -> bool {
        self.creatures.get(cid).is_some_and(|k| {
            let b = k.base();
            b.todo.locked || b.next_wakeup.is_some() || b.todo.has_go() || !b.walk_queue.is_empty()
        })
    }
}
