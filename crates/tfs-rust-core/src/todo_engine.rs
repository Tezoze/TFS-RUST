//! 772 ToDo engine: the global ToDo queue drain (`MoveCreatures`, `crmain.cc:1142`),
//! per-creature `Execute` dispatch, wakeup scheduling and `ToDoClear` (`cract.cc:953-1107`).
//! The walk step itself stays in [`crate::walk`].

use std::time::Instant;

use tfs_rust_common::ConnId;

use crate::creature::todo::{CreatureAction, trace_creature_todo};
use crate::creature::{CreatureKind, NpcActivity};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

/// Whether a clear of the running list sent the client a `SendSnapback`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Snapback {
    Sent,
    NotSent,
}

impl GameWorld {
    /// Drain the global ToDoQueue for entries due at or before [`Self::server_ms`].
    ///
    /// Called from [`Self::move_creatures`] (C++ `MoveCreatures`, `crmain.cc:1142`) and from
    /// [`Self::advance_beat`] after the lag guard. The `+1` re-insertion clamp (`ToDoStart`,
    /// audit Finding 17) guarantees a re-armed creature lands strictly in the future, so this
    /// cannot spin within a beat — no per-beat cap is needed (audit Finding 10).
    pub fn drain_todo_queue(&mut self) {
        // Safety valve only: the `+1` clamp makes same-beat re-entry impossible, so this bound is
        // never reached in correct operation. If it ever trips it indicates a re-arm at
        // `<= server_ms` (a real bug) — log loudly rather than silently deferring work.
        const RUNAWAY_GUARD: usize = 1_000_000;
        let heap_before = self.todo_queue.len();
        let mut drained = 0usize;
        let mut executed = 0u64;
        let mut stale = 0u64;
        while let Some(entry) = self.todo_queue.peek() {
            if entry.execution_time > self.clock.server_ms {
                break;
            }
            if drained >= RUNAWAY_GUARD {
                tracing::error!(
                    server_ms = self.clock.server_ms,
                    "drain_todo_queue runaway guard tripped — a creature is re-arming at <= server_ms (ToDoStart +1 clamp violated)"
                );
                break;
            }
            let entry = self.todo_queue.pop().expect("peek implied non-empty heap");
            drained += 1;
            // C++ `Execute` runs the creature iff its current `NextWakeup <= ServerMilliseconds`
            // (`cract.cc:785`), regardless of whether this popped entry is its *latest* schedule —
            // not an exact-key match (audit Finding 9).
            let next_wakeup_snap = self
                .creatures
                .get(entry.creature_id)
                .and_then(|k| k.base().next_wakeup);
            let due = next_wakeup_snap.is_some_and(|w| w <= self.clock.server_ms);
            let runnable = self
                .creatures
                .get(entry.creature_id)
                .is_some_and(|k| k.base().health > 0 && !k.base().is_dead);
            crate::parity_trace::heap_pop(entry.execution_time, entry.creature_id, due && runnable);
            tracing::debug!(
                ?entry.creature_id,
                entry_time = entry.execution_time,
                server_ms = self.clock.server_ms,
                next_wakeup = ?next_wakeup_snap,
                due,
            );
            if due {
                let lateness = self.clock.server_ms.saturating_sub(entry.execution_time);
                self.obs.record_todo_lateness_ms(lateness);
                self.process_creature_todo(entry.creature_id);
                executed = executed.saturating_add(1);
            } else {
                stale = stale.saturating_add(1);
            }
        }
        self.obs
            .record_todo_drain(heap_before, drained as u64, executed, stale);
        // Phase 3 (audit Finding 8): the per-beat `rescue_stalled_chase_monsters_772` band-aid is
        // removed — with the verbatim heap (Phase 1), the `+1` clamp and `<= server_ms` drain
        // (Phase 2), a creature must always either re-insert or idle, so none can strand.
    }

    /// 772 `TCreature::Execute` walk path — one due heap entry (`cract.cc:728`).
    /// Skips `IsDead` (and HP ≤ 0); living `LoggingOut` still runs (`cract.cc:785`).
    pub fn process_creature_todo(&mut self, cid: CreatureId) {
        let runnable = self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().health > 0 && !k.base().is_dead);
        if !runnable {
            return;
        }
        let had_wakeup = self
            .creatures
            .get_mut(cid)
            .and_then(|k| k.base_mut().next_wakeup.take());
        if had_wakeup.is_none() {
            return;
        }
        let now = Instant::now();
        // F8 S7 / Phase 5 — the `walk_action` deferral branch is removed. After S6, all 772
        // player actions (Use/Move/Turn) route through ToDo builders at packet receipt;
        // `walk_action` is never set for 772 players. Phase 5 deleted the 1098 reactive
        // `process_walk_action_tasks` drain — both eras use the ToDoQueue.
        if self.creature_uses_todo_execute(cid) {
            tracing::debug!(
                ?cid,
                server_ms = self.clock.server_ms,
                todo_queue_len = self
                    .creatures
                    .get(cid)
                    .map_or(0, |k| k.base().todo.queue.len()),
                walk_queue_len = self
                    .creatures
                    .get(cid)
                    .map_or(0, |k| k.base().walk_queue.len()),
            );
            trace_creature_todo(self, cid, "process_creature_todo");
            let mut ran_idle = false;
            if self.creature_todo_queue_empty(cid) {
                // An empty list with a wakeup is the `TDWait` of a `ToDoYield`. Someone who was
                // shoved since then waits for the end of that step first (`CalculateDelay`).
                let earliest = self
                    .creatures
                    .get(cid)
                    .map_or(0, |k| k.base().earliest_walk_server_ms);
                if earliest > self.clock.server_ms && !self.player_todo_stop_requested(cid) {
                    self.schedule_creature_wakeup(cid, earliest);
                    self.cleanup();
                    return;
                }
                // `Execute` runs it and then looks at `Stop`.
                if self.player_todo_stop_requested(cid) {
                    self.apply_player_todo_stop(cid);
                    self.cleanup();
                    return;
                }
                self.creature_todo_release_lock_if_drained(cid);
                self.maybe_idle_stimulus_after_go_complete(cid);
                ran_idle = true;
            }
            if !self.creature_todo_queue_empty(cid) {
                if ran_idle {
                    let front_is_go = self.creatures.get(cid).is_some_and(|k| {
                        matches!(k.base().todo.queue.front(), Some(CreatureAction::Go))
                    });
                    if front_is_go
                        && self
                            .creatures
                            .get(cid)
                            .and_then(|k| k.base().next_wakeup)
                            .is_none()
                    {
                        // C++ `IdleStimulus` queues `ToDoGo` then `TDAttack`; `ToDoStart` arms
                        // `NextWakeup` — no synchronous `Go` on the idle drain tick (`cract.cc:1461`).
                        let _ = self.todo_start_go_delay(cid, true);
                    }
                    // C++ `Execute` breaks after `IdleStimulus` — fresh batch runs at `ToDoStart`
                    // wakeup (`cract.cc:789-793`), not only when front is `Go`.
                    match self.creatures.get(cid).and_then(|k| k.base().next_wakeup) {
                        Some(wakeup) if wakeup > self.clock.server_ms => {
                            self.cleanup();
                            return;
                        }
                        None => {
                            self.cleanup();
                            return;
                        }
                        _ => {}
                    }
                }
                self.run_monster_todo_execute(cid);
            }
            self.cleanup();
            return;
        }
        self.on_walk(cid, true, now, None);
        self.cleanup();
    }

    /// Schedule a creature wakeup in the logical ToDoQueue (`cract.cc:968` `ToDoStart`).
    /// Insert a creature wakeup into the global `ToDoQueue` at logical `execution_time`
    /// (`cract.cc:1021` `ToDoQueue.insert(NextWakeup, ID)`). Equal-key drain order is the
    /// structural heap order — **no** per-scenario tie; see `todo_queue.rs` / audit Finding 6.
    pub(crate) fn schedule_creature_wakeup(&mut self, cid: CreatureId, execution_time: u64) {
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().next_wakeup = Some(execution_time);
        }
        self.todo_queue.insert(execution_time, cid);
        crate::parity_trace::heap_insert(execution_time, cid);
        trace_creature_todo(self, cid, "schedule_wakeup");
    }

    /// Compute walk delay for the next queued Go and arm the global heap (772 monster idle path).
    /// Returns `true` when the step should run immediately (1098 `getEventStepTicks` <= 1).
    ///
    /// 772 beat path mirrors `CalculateDelay` (`TDGo`) + `ToDoStart` (`cract.cc:918–923`, `1010–1023`):
    /// `Delay = EarliestWalkTime - ServerMilliseconds` when the cooldown is still active, else `0`;
    /// `ToDoStart` clamps `Delay < 1` to `1`, so a fresh walk from standstill arms at
    /// `ServerMilliseconds + 1` and lands on the next beat drain — **not** a full step duration.
    /// Subsequent steps wait out `EarliestWalkTime` set by `NotifyGo` (`on_walk`).
    pub(crate) fn todo_start_go_delay(&mut self, cid: CreatureId, first_step: bool) -> bool {
        // Phase 4: 1098 wall-clock `get_event_step_ticks` path deleted — both eras use the
        // 772 `CalculateDelay` + `ToDoStart` beat path.
        let server_ms = self.clock.server_ms;
        let earliest = self
            .creatures
            .get(cid)
            .map_or(0, |k| k.base().earliest_walk_server_ms);
        // C++ `CalculateDelay(TDGo)`: `Delay = EarliestWalkTime - ServerMilliseconds` only when
        // the cooldown is still active; otherwise `Delay` stays `0` and `ToDoStart` clamps it to
        // `1` (`cract.cc:918–923`, `:1016–1018`). Arming a full step duration here added up to
        // one extra step of input latency to every walk started from rest (audit #1).
        let calc_delay = if earliest > server_ms {
            earliest - server_ms
        } else {
            1
        };
        let delay = calc_delay.max(1);
        tracing::debug!(
            ?cid,
            first_step,
            earliest_walk_ms = earliest,
            server_ms,
            calc_delay,
            delay,
        );
        self.todo_start_from_action(cid, delay);
        false
    }

    /// 772 `TCreature::ToDoClear` — clear the entire ToDo queue + walk queue + cancel wakeup.
    ///
    /// Returns `true` when there was a pending `Go` (walk in progress), in which case the caller
    /// must send `SendSnapback` (`0xB5`) — matching `if (ToDoClear()) SendSnapback;`
    /// (`receiving.cc:120-199`, `cract.cc:953-989`).
    ///
    /// Phase 1 walk-engine unification: replaces the old `clear_todo_772` which only stopped the
    /// event-walk timer. The unified path clears the ToDo action queue as well, so stale `Go`
    /// entries from a prior autowalk don't bleed into the new walk.
    ///
    /// C++ applies any pending `TDChangeState` while clearing (`cract.cc:970-976`).
    /// For NPCs this means a queued `ChangeNpcState { to_idle: true }` must land the NPC in
    /// `Idle` (clearing focus) before the queue is drained, otherwise `Leaving` becomes
    /// permanent (`crnonpl.cc:1219-1222`).
    pub(crate) fn creature_todo_clear(&mut self, cid: CreatureId) -> bool {
        let had_pending_go = self.creatures.get(cid).is_some_and(|k| {
            let b = k.base();
            b.todo.has_go() || !b.walk_queue.is_empty()
        });
        let pending_idle = self.creatures.get(cid).is_some_and(|k| {
            matches!(k, CreatureKind::Npc(_))
                && k.base()
                    .todo
                    .queue
                    .iter()
                    .any(|a| matches!(a, CreatureAction::ChangeNpcState { to_idle: true }))
        });
        self.stop_event_walk(cid);
        // C++ `ToDoClear` wipes **all** pending entries, including a queued `TDUse` / `TDMove`
        // from a prior walk-to-use (`cract.cc:953-989`). Rust's `walk_action` is the deferred
        // walk-to-act marker — clear it here so a new `CGoPath` / `CGoStop` / `CCancelAttack`
        // doesn't leave a stale Use/Move firing after an unrelated walk (audit #3).
        self.clear_player_walk_action(cid);
        if let Some(k) = self.creatures.get_mut(cid) {
            let base = k.base_mut();
            base.walk_queue.clear();
            base.walk_destinations.clear();
            base.todo.queue.clear();
            base.todo.locked = false;
            base.todo.todo_stop = false;
            base.next_wakeup = None;
            base.has_follow_path = false;
        }
        if pending_idle && let Some(npc) = self.creatures.npc_mut(cid) {
            npc.runtime.activity = NpcActivity::Idle;
            npc.runtime.focus = None;
        }
        had_pending_go
    }

    /// 772 `ToDoClear` + `SendSnapback` — the `CGoDirection` / `CGoPath` preamble.
    ///
    /// C++ ref: `receiving.cc:120-199` (`if (ToDoClear()) SendSnapback;`),
    /// `cract.cc:953-989` (`ToDoClear` clears the whole queue).
    ///
    /// Says whether it sent the snapback, for [`Self::snapback_on_no_way`].
    pub(crate) fn player_todo_clear_with_snapback(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
    ) -> Snapback {
        self.drop_kept_push(cid);
        // Phase 4: 1098 defer deleted — both eras use ToDoClear + SendSnapback.
        let had_pending = self.creature_todo_clear(cid);
        if !had_pending {
            return Snapback::NotSent;
        }
        let dir_byte = self
            .creatures
            .get(cid)
            .map_or(0, |k| k.base().direction as u8);
        self.enqueue_encoded(conn_id, self.codec.encode_cancel_walk(dir_byte));
        Snapback::Sent
    }
}
