//! 7.4: walking does not cancel a push that was sent before it (`docs/740.md`).
//!
//! In 7.72 a push is `[Wait, TDMove]` on the player's one action list, and `CGoDirection` and
//! `CGoPath` clear that list (`receiving.c:121`, `:149`). In 7.4 the push stays: a walk takes it
//! off the list and it runs here at the same time as before, next to the walk. Everything else
//! that clears the list on a packet, such as another drag, drops it as in 7.72.

use tfs_rust_common::Position;

use crate::creature::todo::{ActionObjectRef, CreatureAction};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::return_value::ReturnValue;
use crate::thing::Thing;

/// A push whose sender has walked since.
#[derive(Debug, Clone, Copy)]
pub(crate) struct KeptPush {
    pusher: CreatureId,
    due_ms: u64,
    pushed: CreatureId,
    obj: ActionObjectRef,
    dest: Position,
    count: u8,
}

impl GameWorld {
    /// The push `cid` is waiting for, taken from the list or from an earlier walk. `None` for
    /// versions where a walk cancels it, and while `cid` still walks up to the target.
    pub(crate) fn take_push_kept_by_walk(&mut self, cid: CreatureId) -> Option<KeptPush> {
        if !self.mechanics.profile.walk_keeps_push {
            return None;
        }
        let queue = &self.creatures.get(cid)?.base().todo.queue;
        if let (
            2,
            Some(&CreatureAction::Wait { deadline_ms }),
            Some(&CreatureAction::Move {
                obj,
                dest,
                count,
                bound: Some(Thing::Creature(pushed)),
            }),
        ) = (queue.len(), queue.front(), queue.back())
        {
            return Some(KeptPush {
                pusher: cid,
                due_ms: deadline_ms,
                pushed,
                obj,
                dest,
                count,
            });
        }
        let at = self.kept_pushes.iter().position(|p| p.pusher == cid)?;
        Some(self.kept_pushes.swap_remove(at))
    }

    pub(crate) fn keep_push(&mut self, push: Option<KeptPush>) {
        self.kept_pushes.extend(push);
    }

    pub(crate) fn drop_kept_push(&mut self, cid: CreatureId) {
        self.kept_pushes.retain(|p| p.pusher != cid);
    }

    /// Runs the kept pushes that are due, oldest first. The walk of the pusher goes on.
    pub(crate) fn run_kept_pushes(&mut self) {
        if self.kept_pushes.is_empty() {
            return;
        }
        let now = self.clock.server_ms;
        let mut due: Vec<KeptPush> = self
            .kept_pushes
            .extract_if(.., |p| p.due_ms <= now)
            .collect();
        due.sort_by_key(|p| p.due_ms);
        for push in due {
            let alive = self
                .creatures
                .get(push.pusher)
                .is_some_and(|k| k.base().health > 0 && !k.base().is_dead);
            if !alive {
                continue;
            }
            if let Err(rv) = self.run_kept_push(push)
                && let Some(conn) = self.conn_for_creature(push.pusher)
            {
                self.send_cancel_message(conn, rv);
            }
        }
    }

    /// Dragging yourself is a step (`cract.cc:482-485`). It cuts off the one being taken, as on
    /// <https://i.imgur.com/5yfjXoa.gif>, and ends the walk: the rest of the path started elsewhere.
    fn run_kept_self_drag(
        &mut self,
        push: KeptPush,
        obj: ActionObjectRef,
    ) -> Result<(), ReturnValue> {
        let cid = push.pusher;
        if let Some(conn) = self.conn_for_creature(cid) {
            self.player_todo_clear_with_snapback(conn, cid);
        }
        let now = self.clock.server_ms;
        if let Some(k) = self.creatures.get_mut(cid) {
            let earliest = &mut k.base_mut().earliest_walk_server_ms;
            *earliest = (*earliest).min(now);
        }
        let result = self.execute_player_move(cid, obj, push.dest, push.count);
        self.creature_todo_yield(cid);
        result
    }

    /// The same checks as `TDMove` on the list: the target is pushed from where it is now.
    fn run_kept_push(&mut self, push: KeptPush) -> Result<(), ReturnValue> {
        let bound = Thing::Creature(push.pushed);
        let obj = self
            .rebind_bound_move_object(push.pusher, bound, push.obj)
            .ok_or(ReturnValue::NotPossible)?;
        if obj.pos == push.dest && push.pushed != push.pusher {
            return Err(ReturnValue::NotEnoughRoom);
        }
        if push.pushed == push.pusher {
            return self.run_kept_self_drag(push, obj);
        }
        self.execute_player_move(push.pusher, obj, push.dest, push.count)
    }
}
