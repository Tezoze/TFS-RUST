//! ToDo execution: `TCreature::Execute` loop (`cract.cc:783-898`) and the player
//! use/move executors.

use crate::creature::think::EVENT_CREATURE_THINK_INTERVAL_MS;
use crate::creature::todo::{ActionObjectRef, CreatureAction, trace_creature_todo};
use crate::creature::{CreatureKind, monster_weapon_attack_distance};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::monster::ai::chebyshev;
use crate::return_value::ReturnValue;
use std::time::Instant;
use tfs_rust_common::Position;
use tfs_rust_common::enums::SpeakType;
use tfs_rust_common::game_packet::ThrowPayload;

use super::{TALKTYPE_MONSTER_SAY, TodoExecuteKind, TodoExecuteLoopControl};

impl GameWorld {
    /// Execute the front todo action for 772 monsters.
    pub(crate) fn execute_creature_todo_action(
        &mut self,
        cid: CreatureId,
    ) -> Option<TodoExecuteKind> {
        // Batch `LockToDo` stays true for the whole ToDo list (`cract.cc:1012`); do not
        // refuse Execute when locked — that gate is for IdleStimulus / ToDoYield only.
        let action = {
            let k = self.creatures.get_mut(cid)?;
            k.base_mut().todo.queue.pop_front()
        };
        let action = action?;

        // Ensure batch lock is held while draining (ToDoStart may have armed it already).
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().todo.locked = true;
        }

        let kind = match action {
            CreatureAction::Go => {
                trace_creature_todo(self, cid, "execute_go");
                let now = Instant::now();
                self.on_walk(cid, false, now, None);
                trace_creature_todo(self, cid, "execute_go_done");
                TodoExecuteKind::Go
            }
            CreatureAction::Wait { deadline_ms } => {
                trace_creature_todo(self, cid, "execute_wait");
                // C++ chase trace logs `ToDoWait` enqueue only — not execute drain.
                // C++ `CalculateDelay(TDWait)` — `cract.cc:905-915`:
                // `WaitTime = max(TD->Wait.Time, EarliestWalkTime)`;
                // `Delay = WaitTime - ServerMilliseconds` when still in the future.
                // `TD->Wait.Time` is absolute at enqueue (`cract.cc:1033`).
                // `Delay > 0` does not advance `ActToDo` (`cract.cc:804-826`), so the wait
                // stays in front of the following `TDMove` until it is due.
                let earliest = self
                    .creatures
                    .get(cid)
                    .map_or(0, |k| k.base().earliest_walk_server_ms);
                let wait_time = deadline_ms.max(earliest);
                if wait_time > self.clock.server_ms {
                    if let Some(k) = self.creatures.get_mut(cid) {
                        k.base_mut()
                            .todo
                            .queue
                            .push_front(CreatureAction::Wait { deadline_ms });
                    }
                    self.schedule_creature_wakeup(
                        cid,
                        wait_time.max(self.clock.server_ms.saturating_add(1)),
                    );
                }
                trace_creature_todo(self, cid, "execute_wait_done");
                TodoExecuteKind::Wait
            }
            CreatureAction::Talk {
                text,
                speak_class,
                channel_id,
                addressee,
                check_spamming,
                npc_partner,
            } => {
                // C++ `TDTalk` — `cract.cc:848-856`. Player `CTalk` stores CheckSpamming=true
                // and runs `Talk()` (spells, mute, RecordTalk, SendTalk). NPC / Hicks use
                // `Talk(..., false)` viewport broadcast only.
                trace_creature_todo(self, cid, "execute_talk");
                let is_player = self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| matches!(k, CreatureKind::Player(_)));
                if is_player && check_spamming {
                    // A result `Talk` throws goes through the `Execute` catch.
                    if let Some(conn) = self.conn_for_creature(cid)
                        && let Some(rv) =
                            self.player_talk(conn, cid, speak_class, channel_id, &addressee, &text)
                    {
                        self.apply_todo_result_catch(cid, rv);
                    }
                } else if let Some(player) = npc_partner
                    && self.codec.version().caps().npc_channel
                {
                    // 8.2 NPC channel: the answer goes to its player only.
                    self.npc_say_to_player(cid, player, &text);
                } else {
                    let is_monster = self
                        .creatures
                        .get(cid)
                        .is_some_and(|k| matches!(k, CreatureKind::Monster(_)));
                    // `TCreature::Execute` TDTalk (`cract.cc:409`):
                    // `Mode = (this->Type == MONSTER) ? TALK_ANIMAL_LOW : TALK_SAY`.
                    let speak_type = if is_monster {
                        TALKTYPE_MONSTER_SAY
                    } else {
                        SpeakType::Say as u8
                    };
                    self.broadcast_creature_say_viewport(cid, speak_type, &text);
                }
                trace_creature_todo(self, cid, "execute_talk_done");
                TodoExecuteKind::Wait
            }
            CreatureAction::ChangeNpcState { to_idle } => {
                // C++ `TDChangeState` → `ChangeNPCState(..., Stimulus=true)` (`cract.cc:859-861`).
                // While `LockToDo` is set, `ToDoYield` is a no-op (`cract.cc:1026-1031`); the
                // drain path calls `IdleStimulus` when the queue empties.
                trace_creature_todo(self, cid, "execute_change_npc_state");
                if to_idle && let Some(npc) = self.creatures.npc_mut(cid) {
                    npc.runtime.activity = crate::creature::NpcActivity::Idle;
                    npc.runtime.focus = None;
                }
                trace_creature_todo(self, cid, "execute_change_npc_state_done");
                TodoExecuteKind::Wait
            }
            CreatureAction::Attack => {
                // Phase 1.4: player Attack execute routes through `CanToDoAttack` chase
                // (`crcombat.cc:442-511`). The melee **strike** is deferred until a player
                // weapon-combat system exists; the chase (`ToDoGo` toward target) and the
                // thrown-`RESULT` `ToDoClear` + `SendResult` + `ToDoWait(1000)` path land here
                // (`crplayer.cc:388-405`, `cract.cc:870-889`).
                let is_player = self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| matches!(k, CreatureKind::Player(_)));
                if is_player {
                    self.player_execute_attack(cid)
                } else {
                    let delay = self.todo_attack_delay_ms(cid);
                    if delay > 0 {
                        if let Some(k) = self.creatures.get_mut(cid) {
                            k.base_mut().todo.queue.push_front(CreatureAction::Attack);
                        }
                        trace_creature_todo(self, cid, "execute_attack_deferred");
                        self.todo_start_from_action(cid, delay);
                        trace_creature_todo(self, cid, "execute_attack_deferred_done");
                        TodoExecuteKind::AttackDeferred
                    } else if self.creatures.get(cid).is_some_and(|k| {
                        k.base()
                            .attack_target
                            .is_some_and(|t| !self.creatures.contains_key(t))
                    }) {
                        // `Attack()`: `AttackDest` names a creature that is gone →
                        // `StopAttack(0)` + throw `TARGETLOST` (`crcombat.cc:543-547`); the
                        // `Execute` catch clears the list and yields (`cract.cc:870-877`).
                        if let Some(k) = self.creatures.get_mut(cid) {
                            k.base_mut().attack_target = None;
                        }
                        trace_creature_todo(self, cid, "execute_attack_target_lost");
                        self.creature_todo_clear(cid);
                        self.creature_todo_yield(cid);
                        TodoExecuteKind::AttackDeferred
                    } else {
                        // Fist `TDAttack` at chebyshev > 1 throws `TARGETOUTOFRANGE`
                        // after `DelayAttack(200)` (`crcombat.cc:608-614`). Close chase
                        // already ran in `CanToDoAttack` when this Attack was enqueued
                        // (`crcombat.cc:496-498`). Execute must not path again: `ToDoClear`
                        // + `ToDoYield` (`cract.cc:870-877`) so the next idle reclassifies
                        // (`ThrowPossible` → DistFlee / DistDance, else another close Go).
                        let fist_out_of_range = self
                            .creatures
                            .get(cid)
                            .and_then(|k| {
                                let CreatureKind::Monster(m) = k else {
                                    return None;
                                };
                                let aid = m.base.attack_target?;
                                let cheb =
                                    chebyshev(m.base.position, self.creatures.get(aid)?.position());
                                let weapon_dist = monster_weapon_attack_distance(
                                    m.melee_skill,
                                    m.spells.iter().any(|s| s.range > 1),
                                );
                                Some(weapon_dist == 1 && cheb > 1)
                            })
                            .unwrap_or(false);
                        if self.monster_attack_dest_out_of_reach(cid) {
                            // `Attack()` drops a target beyond 8 squares or on another floor
                            // before it looks at the weapon: `StopAttack(0)`, `TARGETLOST`
                            // (`crcombat.c` `Attack`).
                            if let Some(k) = self.creatures.get_mut(cid) {
                                k.base_mut().attack_target = None;
                            }
                            trace_creature_todo(self, cid, "execute_attack_target_lost");
                            self.creature_todo_clear(cid);
                            self.creature_todo_yield(cid);
                            TodoExecuteKind::AttackDeferred
                        } else if fist_out_of_range {
                            let server_ms = self.clock.server_ms;
                            if let Some(k) = self.creatures.get_mut(cid) {
                                k.base_mut().delay_attack_ms(server_ms, 200);
                            }
                            trace_creature_todo(self, cid, "execute_attack_out_of_range");
                            self.creature_todo_clear(cid);
                            self.creature_todo_yield(cid);
                            TodoExecuteKind::AttackDeferred
                        } else {
                            let distance_fighter = self.creatures.get(cid).is_some_and(|k| {
                            matches!(
                                k,
                                CreatureKind::Monster(m)
                                    if self.monster_effective_target_distance(m.target_distance) > 1
                            )
                        });
                            trace_creature_todo(self, cid, "execute_attack");
                            // `TDAttack` runs `Attack()` and the Execute loop goes on; nothing is
                            // put on the heap here (`cract.cc:874-879`).
                            self.monster_do_attacking(cid, EVENT_CREATURE_THINK_INTERVAL_MS);
                            trace_creature_todo(self, cid, "execute_attack_done");
                            if distance_fighter {
                                TodoExecuteKind::DistanceAttack
                            } else {
                                TodoExecuteKind::Attack
                            }
                        }
                    }
                }
            }
            // F8 S4 — `Use`/`Move`/`Turn` execute arms. S3 multiuse gate still runs first
            // (two-object `Use` deferral); the executor dispatch + `RESULT` catch land here.
            // F8 S5 — not-adjacent Use/Move prepend `Go` + re-enqueue instead of the bespoke
            // `walk_action_due` path (C++ `Use` executor `cract.cc:600-760`).
            CreatureAction::Use {
                obj1,
                obj2,
                open_index,
                bound,
            } => {
                // F8 S3 — C++ `CalculateDelay(TDUse)` gate (`cract.cc:925-932`): two-object
                // use defers when `EarliestMultiuseTime > ServerMilliseconds`; single-object
                // use is ungated (delay 0). The action was already popped at the top of
                // `execute_creature_todo_action`, so we pass `obj2.is_some()` directly to
                // `multiuse_gate_delay_ms`. On deferral we push it back to the front and
                // arm a wakeup at `earliest_multiuse_server_ms` — same pattern as the
                // `Attack` defer above (`cract.cc:870-889`, `:795-801`).
                let delay = self.multiuse_gate_delay_ms(cid, obj2.is_some());
                if delay > 0 {
                    if let Some(k) = self.creatures.get_mut(cid) {
                        k.base_mut().todo.queue.push_front(CreatureAction::Use {
                            obj1,
                            obj2,
                            open_index,
                            bound,
                        });
                    }
                    trace_creature_todo(self, cid, "execute_use_deferred");
                    self.todo_start_from_action(cid, delay);
                    trace_creature_todo(self, cid, "execute_use_deferred_done");
                    TodoExecuteKind::Deferred
                } else if let Err(rv) = self.rebind_use_object(cid, bound, obj1).and_then(|_| {
                    obj2.map(|o2| self.rebind_use_target_creature(o2))
                        .transpose()
                }) {
                    // A bound object is gone (`use_bound_772`).
                    self.apply_todo_result_catch(cid, rv);
                    TodoExecuteKind::Wait
                } else {
                    // `use_bound_772`: bound objects are used where and as they are now.
                    let obj1 = self.rebind_use_object(cid, bound, obj1).unwrap_or(obj1);
                    let obj2 = obj2.map(|o2| self.rebind_use_target_creature(o2).unwrap_or(o2));
                    // F8 S5 — walk-to-reach via `Go`-prepend (C++ `Use` executor
                    // `cract.cc:600-760`): if obj1 is a map tile and the player isn't
                    // adjacent, prepend `Go` + re-enqueue `Use` + `ToDoStart`. This
                    // replaces the bespoke `walk_action_due` path for the ToDo flow.
                    //
                    // F8 D6 — reach predicate uses the same-z Chebyshev `dx>1 || dy>1`
                    // form (matches `ObjectInRange(1)` for same-z, `info.cc:233-257`),
                    // NOT `look_distance_tfs` (which adds +15 for Δz and would misroute
                    // a cross-floor source into a walk). Cross-floor sources are now
                    // rejected at enqueue by `validate_action_object_z_floor` (D2).
                    let needs_walk = obj1.pos.x != 0xFFFF
                        && self.creatures.get(cid).is_some_and(|k| {
                            let pp = k.position();
                            let dx = (i32::from(pp.x) - i32::from(obj1.pos.x)).unsigned_abs();
                            let dy = (i32::from(pp.y) - i32::from(obj1.pos.y)).unsigned_abs();
                            dx > 1 || dy > 1
                        });
                    if needs_walk {
                        let now = Instant::now();
                        match self.setup_player_walk_to_target(cid, obj1.pos, now) {
                            Ok(()) => {
                                // `push_front(Use)` then `push_front(Go)` → `[Go, Use, ...]`
                                // (C++ `ToDoGo(dest)` + re-enqueue `ToDoUse`, `cract.cc:600-760`).
                                if let Some(k) = self.creatures.get_mut(cid) {
                                    k.base_mut().todo.queue.push_front(CreatureAction::Use {
                                        obj1,
                                        obj2,
                                        open_index,
                                        bound,
                                    });
                                    k.base_mut().todo.queue.push_front(CreatureAction::Go);
                                }
                                if self.todo_start_go_delay(cid, true) {
                                    self.schedule_immediate_todo_wakeup(cid);
                                }
                                trace_creature_todo(self, cid, "execute_use_walk_to_reach");
                                TodoExecuteKind::Deferred
                            }
                            Err(rv) => {
                                self.apply_todo_result_catch(cid, rv);
                                TodoExecuteKind::Wait
                            }
                        }
                    } else {
                        // F8 S4/D7 — `TDUse` execute (`cract.cc:833-836` + `Use` executor
                        // `cract.cc:727-768`). After Obj1 adjacency is confirmed, check Obj2
                        // range for two-object use — mirrors C++ `Use()` executor:
                        //   `DistUse = Obj1.getFlag(DISTUSE)` (`cract.cc:737`)
                        //   `!DistUse && !ObjectInRange(Obj2, 1)` → walk to Obj2 + re-enqueue
                        //   `DistUse && !ObjectInRange(Obj2, 7)` → throw OUTOFRANGE
                        // For non-DistUse with Obj1 on map + Obj2 far: pick Obj1 up
                        // (`ToDoMove` to `INVENTORY_ANY`) then walk to Obj2 and re-enqueue.
                        if let Some(o2) = obj2 {
                            let obj2_far = o2.pos.x != 0xFFFF
                                && self.creatures.get(cid).is_some_and(|k| {
                                    let pp = k.position();
                                    let dx = (i32::from(pp.x) - i32::from(o2.pos.x)).unsigned_abs();
                                    let dy = (i32::from(pp.y) - i32::from(o2.pos.y)).unsigned_abs();
                                    dx > 1 || dy > 1
                                });
                            if obj2_far {
                                // Resolve Obj1 item_id for DISTUSE / Lua allowFarUse.
                                // Runes set `allowFarUse` via Spell Lua (`RuneSpell`);
                                // actions via `Action:allowFarUse` (`fishing_rod.lua`).
                                // Neither is the OTB DistUse flag — without this, inventory
                                // SD/GFB / fishing walked to Obj2 (`canExecuteAction` → `canUseFar`).
                                let item_id = self.resolve_use_object(
                                    cid,
                                    obj1.pos,
                                    obj1.stack_pos,
                                    obj1.sprite_id,
                                );
                                let item_type =
                                    item_id.and_then(|id| self.items.get(id).map(|i| i.item_type));
                                let action_id = item_id
                                    .and_then(|id| self.items.get(id).map(|i| i.action_id()))
                                    .unwrap_or(0);
                                let distuse =
                                    item_type.is_some_and(|t| self.items_db.is_distuse(t));
                                let rune_far = item_type
                                    .and_then(|t| self.spells.runes_by_id.get(&t.get()))
                                    .is_some_and(|r| r.allow_far_use);
                                let action_far = item_type.is_some_and(|t| {
                                    self.events.action_allows_far_use(t, action_id)
                                });
                                if distuse || rune_far || action_far {
                                    // DistUse: Chebyshev ≤ 7 (`cract.cc:761`).
                                    // The same reach for a rune or an action with `allowFarUse`:
                                    // it fires from the standing tile.
                                    let (too_far, floor_rv) =
                                        self.creatures.get(cid).map_or((true, None), |k| {
                                            let pp = k.position();
                                            if rune_far || action_far {
                                                let rune = item_type.and_then(|t| {
                                                    self.spells.runes_by_id.get(&t.get())
                                                });
                                                let check_floor =
                                                    rune.is_none_or(|r| r.check_floor);
                                                if check_floor && pp.z != o2.pos.z {
                                                    let rv = if pp.z > o2.pos.z {
                                                        ReturnValue::FirstGoUpStairs
                                                    } else {
                                                        ReturnValue::FirstGoDownStairs
                                                    };
                                                    return (false, Some(rv));
                                                }
                                                let dx = (i32::from(pp.x) - i32::from(o2.pos.x))
                                                    .unsigned_abs();
                                                let dy = (i32::from(pp.y) - i32::from(o2.pos.y))
                                                    .unsigned_abs();
                                                (dx > 7 || dy > 7, None)
                                            } else {
                                                let dx = (i32::from(pp.x) - i32::from(o2.pos.x))
                                                    .unsigned_abs();
                                                let dy = (i32::from(pp.y) - i32::from(o2.pos.y))
                                                    .unsigned_abs();
                                                (dx > 7 || dy > 7, None)
                                            }
                                        });
                                    if let Some(rv) = floor_rv {
                                        self.apply_todo_result_catch(cid, rv);
                                        trace_creature_todo(self, cid, "execute_use_far_use_floor");
                                        return Some(TodoExecuteKind::Wait);
                                    }
                                    if too_far {
                                        self.apply_todo_result_catch(
                                            cid,
                                            ReturnValue::DestinationOutOfReach,
                                        );
                                        trace_creature_todo(
                                            self,
                                            cid,
                                            "execute_use_distuse_out_of_range",
                                        );
                                        return Some(TodoExecuteKind::Wait);
                                    }
                                    // TFS `Actions::canUseFar` LoS (`actions.cpp:272-274`):
                                    // `checkLineOfSight && !canThrowObjectTo(..., multiFloor=false)`.
                                    // Action has no `blockWalls` — always check for `action_far`.
                                    // 772 outcome: `Map::throw_possible` (`info.cc:1154`), not TFS Bresenham.
                                    if action_far
                                        && let Some(pp) =
                                            self.creatures.get(cid).map(|k| k.position())
                                        && !self.map.throw_possible(pp, o2.pos, 0)
                                    {
                                        self.player_apply_multiuse_exhaust(cid);
                                        self.apply_todo_result_catch(cid, ReturnValue::CannotThrow);
                                        trace_creature_todo(self, cid, "execute_use_far_use_los");
                                        return Some(TodoExecuteKind::Wait);
                                    }
                                    // Far-use within range → proceed (no walk to Obj2).
                                } else {
                                    // Non-DistUse + Obj2 not next to the player: pick Obj1
                                    // up (unless carried), walk next to Obj2 and use again
                                    // (`TCreature::Use`, `cract.cc:728-758`).
                                    let Some(held) = item_id else {
                                        self.apply_todo_result_catch(cid, ReturnValue::NotPossible);
                                        return Some(TodoExecuteKind::Wait);
                                    };
                                    let retry = CreatureAction::Use {
                                        obj1,
                                        obj2,
                                        open_index,
                                        bound: Some(held),
                                    };
                                    if let Err(rv) = self
                                        .todo_carry_walk_and_retry(cid, held, obj1, o2.pos, retry)
                                    {
                                        self.apply_todo_result_catch(cid, rv);
                                        return Some(TodoExecuteKind::Wait);
                                    }
                                    trace_creature_todo(self, cid, "execute_use_walk_to_obj2");
                                    return Some(TodoExecuteKind::Deferred);
                                }
                            }
                        }
                        // F8 S4 — `TDUse` execute (`cract.cc:833-836`). Re-validate the
                        // object (mirrors C++ `Obj.exists()` in the executor), then dispatch
                        // to `player_use_item_core` / `player_use_item_ex_core` (S5: core
                        // helpers skip the ready check + walk-to-reach — the ToDo arm handles
                        // adjacency via `Go`-prepend and timing via `Wait{100}` +
                        // `CalculateDelay`). On `Err(rv)` apply the C++ `RESULT` catch
                        // (`cract.cc:870-889`).
                        trace_creature_todo(self, cid, "execute_use");
                        // `EarliestMultiuseTime` is set before `::Use`, so a use that throws
                        // still exhausts (`cract.c` `TCreature::Use`).
                        if obj2.is_some() {
                            self.player_apply_multiuse_exhaust(cid);
                        }
                        let result = self.execute_player_use(cid, obj1, obj2, open_index);
                        if let Err(rv) = result {
                            self.apply_todo_result_catch(cid, rv);
                        }
                        trace_creature_todo(self, cid, "execute_use_done");
                        TodoExecuteKind::Wait
                    }
                }
            }
            CreatureAction::Move {
                obj,
                dest,
                count,
                bound,
            } => {
                // `TDMove` acts on the object bound at packet time (`cract.cc:823-826`):
                // follow it to where it is now, or fail as `Move` does when it is gone or
                // out of reach (`Obj.exists()`, `CheckMoveObject` `ObjectAccessible(1)`,
                // `operate.cc:418-425`).
                let rebound = match bound {
                    Some(thing) => self.rebind_bound_move_object(cid, thing, obj),
                    None => Some(obj),
                };
                if let (Some(crate::thing::Thing::Creature(pushed)), Some(now)) = (bound, rebound)
                    && pushed != cid
                    && now.pos == dest
                {
                    // The pushed creature already stands on the destination: `CheckMapDestination`
                    // finds the tile taken by itself (`MovePossible` false) and throws `NOROOM`
                    // (`operate.cc:513-519`); there is no same-tile shortcut in `Move`.
                    self.apply_todo_result_catch(cid, ReturnValue::NotEnoughRoom);
                    TodoExecuteKind::Wait
                } else if let Some(obj) = rebound {
                    // F8 S5 — walk-to-reach via `Go`-prepend. For map-tile sources, if the
                    // player isn't within 1 tile of the source, prepend `Go` + re-enqueue
                    // `Move` + `ToDoStart`. C++ `Move` executor re-validates the object at
                    // execute time (`Obj.exists()` → `NOTACCESSIBLE`); the throw-destination
                    // range check runs inside `player_move_item` after the walk (matches C++
                    // behavior — walk there, then fail if dest unreachable). The reactive
                    // path's `throw_dest_reachable_after_walk_to_item` pre-check stays in
                    // `player_move_item` for the reactive caller; on the ToDo path it's a
                    // no-op (player is adjacent after the walk, so `dx <= 1 && dy <= 1`).
                    let needs_walk = obj.pos.x != 0xFFFF
                        && self.creatures.get(cid).is_some_and(|k| {
                            let pp = k.position();
                            let dx = (i32::from(pp.x) - i32::from(obj.pos.x)).unsigned_abs();
                            let dy = (i32::from(pp.y) - i32::from(obj.pos.y)).unsigned_abs();
                            dx > 1 || dy > 1
                        });
                    if needs_walk {
                        let now = Instant::now();
                        match self.setup_player_walk_to_target(cid, obj.pos, now) {
                            Ok(()) => {
                                if let Some(k) = self.creatures.get_mut(cid) {
                                    k.base_mut().todo.queue.push_front(CreatureAction::Move {
                                        obj,
                                        dest,
                                        count,
                                        bound,
                                    });
                                    k.base_mut().todo.queue.push_front(CreatureAction::Go);
                                }
                                if self.todo_start_go_delay(cid, true) {
                                    self.schedule_immediate_todo_wakeup(cid);
                                }
                                trace_creature_todo(self, cid, "execute_move_walk_to_reach");
                                TodoExecuteKind::Deferred
                            }
                            Err(rv) => {
                                self.apply_todo_result_catch(cid, rv);
                                TodoExecuteKind::Wait
                            }
                        }
                    } else {
                        // F8 S4 — `TDMove` execute (`cract.cc:823-826`). C++ `CalculateDelay`
                        // `default` case: delay 0 (`cract.cc:946-948`); no gate. Re-validate the
                        // object, then dispatch to `player_move_thing` (reroute only — already
                        // exists, F8 §0.1 F5). On `Err(rv)` apply the `RESULT` catch.
                        trace_creature_todo(self, cid, "execute_move");
                        let result = match bound {
                            Some(crate::thing::Thing::Item(item)) => {
                                self.execute_player_item_move(cid, obj, dest, count, Some(item))
                            }
                            _ => self.execute_player_move(cid, obj, dest, count),
                        };
                        if let Err(rv) = result {
                            self.apply_todo_result_catch(cid, rv);
                        }
                        trace_creature_todo(self, cid, "execute_move_done");
                        TodoExecuteKind::Wait
                    }
                } else {
                    self.apply_todo_result_catch(cid, ReturnValue::NotPossible);
                    TodoExecuteKind::Wait
                }
            }
            CreatureAction::Turn { obj } => {
                // F8 S4 — `TDTurn` execute (`cract.cc:838-841`). C++ `CalculateDelay`
                // `default` case: delay 0 (`cract.cc:946-948`); no gate.
                //
                // F8 D3 — walk-to-reach via `Go`-prepend (C++ `ToDoTurn` `cract.cc:1340-1341`:
                // `if(!ObjectInRange(this->ID, Obj, 1)) this->ToDoGo(ObjX, ObjY, ObjZ, false,
                // INT_MAX)`). For map-tile sources, if the player isn't within 1 tile,
                // prepend `Go` + re-enqueue `Turn` + `ToDoStart` — same shape as the `Use`/
                // `Move` S5 arms. The reach predicate uses the same-z Chebyshev `dx>1 ||
                // dy>1` form as the `Move` arm (matches `ObjectInRange(1)` for same-z; the
                // Δz case is D2/D6, handled separately). On `Err(rv)` from
                // `setup_player_walk_to_target` apply the C++ `RESULT` catch
                // (`cract.cc:870-889`).
                let needs_walk = obj.pos.x != 0xFFFF
                    && self.creatures.get(cid).is_some_and(|k| {
                        let pp = k.position();
                        let dx = (i32::from(pp.x) - i32::from(obj.pos.x)).unsigned_abs();
                        let dy = (i32::from(pp.y) - i32::from(obj.pos.y)).unsigned_abs();
                        dx > 1 || dy > 1
                    });
                if needs_walk {
                    let now = Instant::now();
                    match self.setup_player_walk_to_target(cid, obj.pos, now) {
                        Ok(()) => {
                            // `push_front(Turn)` then `push_front(Go)` → `[Go, Turn, ...]`
                            // (C++ `ToDoGo(dest)` + re-enqueue `ToDoTurn`, `cract.cc:1341`).
                            if let Some(k) = self.creatures.get_mut(cid) {
                                k.base_mut()
                                    .todo
                                    .queue
                                    .push_front(CreatureAction::Turn { obj });
                                k.base_mut().todo.queue.push_front(CreatureAction::Go);
                            }
                            if self.todo_start_go_delay(cid, true) {
                                self.schedule_immediate_todo_wakeup(cid);
                            }
                            trace_creature_todo(self, cid, "execute_turn_walk_to_reach");
                            TodoExecuteKind::Deferred
                        }
                        Err(rv) => {
                            self.apply_todo_result_catch(cid, rv);
                            TodoExecuteKind::Wait
                        }
                    }
                } else {
                    // Adjacent (or inventory/container source) — dispatch to the
                    // `player_rotate_item` executor (F8 §0.1 F2 — nothing existed to
                    // reuse). On `Err(rv)` apply the `RESULT` catch.
                    trace_creature_todo(self, cid, "execute_turn");
                    let result = self.player_rotate_item(cid, obj);
                    if let Err(rv) = result {
                        self.apply_todo_result_catch(cid, rv);
                    }
                    trace_creature_todo(self, cid, "execute_turn_done");
                    TodoExecuteKind::Wait
                }
            }
            CreatureAction::Rotate { dir } => {
                // `TDRotate` execute (`cract.cc:838-841`): `Rotate(Direction)` sets the
                // direction and announces it (`cract.cc:447-450`).
                trace_creature_todo(self, cid, "execute_rotate");
                crate::walk::creature_rotate_announce(self, cid, dir);
                TodoExecuteKind::Wait
            }
            CreatureAction::Trade { obj, partner_wire } => {
                trace_creature_todo(self, cid, "execute_trade");
                let result = self.player_execute_trade(cid, obj, partner_wire);
                if let Err(rv) = result {
                    self.apply_todo_result_catch(cid, rv);
                }
                trace_creature_todo(self, cid, "execute_trade_done");
                TodoExecuteKind::Wait
            }
        };

        // Batch LockToDo stays set while todos/walk_queue remain; release before idle follow-up
        // so IdleStimulus can run (`cract.cc` ToDoClear then IdleStimulus when list drained).
        self.creature_todo_release_lock_if_drained(cid);

        Some(kind)
    }

    /// `DISTUSE`: the item works on a target out of reach.
    pub(crate) fn item_uses_from_afar(&self, item_id: ItemId) -> bool {
        self.items.get(item_id).is_some_and(|item| {
            let t = item.item_type;
            self.items_db.is_distuse(t)
                || self
                    .spells
                    .runes_by_id
                    .get(&t.get())
                    .is_some_and(|r| r.allow_far_use)
                || self.events.action_allows_far_use(t, item.action_id())
        })
    }

    /// F8 S4/S5 — `TDUse` execute dispatch. Re-validates the object(s) at execute time
    /// (mirrors C++ `Obj.exists()` in the `Use` executor, `cract.cc:727-760`), applies
    /// `ObjectAccessible(..., 1)` (`operate.cc:2495`, hook-side for `HANG` items), then
    /// calls the core use helpers. The ToDo arm still handles walk-to-reach adjacency
    /// via `Go`-prepend and timing via `Wait{100}` + `CalculateDelay`. Returns `Err(rv)`
    /// on re-validation or executor failure so the caller can apply the `RESULT` catch.
    pub(crate) fn execute_player_use(
        &mut self,
        cid: CreatureId,
        obj1: ActionObjectRef,
        obj2: Option<ActionObjectRef>,
        open_index: u8,
    ) -> Result<(), ReturnValue> {
        // Re-validate obj1 (and obj2 if present).
        // obj1 may be bare ground (rope hole / floor teleport) — `validate_use_object_ref`.
        // obj2 may be a creature target (needTarget runes) — `validate_use_ex_target_ref`.
        self.validate_use_object_ref(cid, obj1)?;
        if let Some(o2) = obj2 {
            self.validate_use_ex_target_ref(cid, o2)?;
        }

        // Prefer a real ItemId; else bare ground type (TFS getUseItem → ground).
        let item_id = self.resolve_use_object(cid, obj1.pos, obj1.stack_pos, obj1.sprite_id);
        if let Some(item_id) = item_id {
            if crate::lua::scope::is_hotkey_use_position(obj1.pos) {
                self.notify_hotkey_use(cid, item_id);
            }
            // 772 `Use` → `ObjectAccessible(CreatureID, Obj1, 1)` (`operate.cc:2495`).
            // Hangables on HOOKSOUTH/HOOKEAST tiles are interior-side only (`info.cc:266-295`).
            if obj1.pos.x != 0xFFFF && !self.object_accessible(cid, obj1.pos, item_id, 1) {
                return Err(ReturnValue::NotPossible);
            }
            let preferred_cid = if matches!(
                self.mechanics.profile.container_window_alloc,
                crate::formulas::ContainerWindowAlloc::ClientChooses
            ) {
                Some(open_index.min(crate::container::MAX_CONTAINER_WINDOWS - 1))
            } else {
                (open_index < crate::container::MAX_CONTAINER_WINDOWS).then_some(open_index)
            };
            if let Some(o2) = obj2 {
                // `DISTUSE` (runes via `allowFarUse`, actions via `Action:allowFarUse`)
                // skips both `CheckTopMultiuseObject` and the Obj2 reach gate, which falls
                // through to `ThrowPossible` in the ToDo arm (`operate.cc:2500-2527`).
                let far_obj2 = self.item_uses_from_afar(item_id);
                // 772 `CheckTopMultiuseObject` (`operate.cc:380`) — `NOTACCESSIBLE`.
                if !far_obj2 && o2.pos.x != 0xFFFF && !self.multiuse_target_is_best(o2) {
                    return Err(ReturnValue::NotPossible);
                }
                if !far_obj2
                    && o2.pos.x != 0xFFFF
                    && let Some(o2_id) =
                        self.resolve_use_object(cid, o2.pos, o2.stack_pos, o2.sprite_id)
                    && !self.object_accessible(cid, o2.pos, o2_id, 1)
                {
                    return Err(ReturnValue::NotPossible);
                }
                let Some(conn_id) = self.conn_for_creature(cid) else {
                    tracing::debug!(?cid, "execute_player_use: no conn — skipping");
                    return Ok(());
                };
                return self.player_use_item_ex_core(
                    conn_id,
                    cid,
                    item_id,
                    o2,
                    obj1.pos,
                    preferred_cid,
                );
            }
            let Some(conn_id) = self.conn_for_creature(cid) else {
                tracing::debug!(?cid, "execute_player_use: no conn — skipping");
                return Ok(());
            };
            let is_map_tile = obj1.pos.x != 0xFFFF;
            return self.player_use_item_core(
                conn_id,
                cid,
                item_id,
                is_map_tile,
                obj1.pos,
                preferred_cid,
            );
        }

        if obj2.is_some() {
            // Two-object use always needs a real obj1 item (rune / key / …).
            return Err(ReturnValue::NotPossible);
        }
        if self
            .resolve_ground_use_type(obj1.pos, obj1.stack_pos, obj1.sprite_id)
            .is_none()
        {
            return Err(ReturnValue::NotPossible);
        }
        // Bare ground has no item for a use rule to take (`moveuse.cc` `UseObject`), so
        // `Use` throws `NOTUSABLE` -> "You cannot use this object." (`operate.cc:2520-2570`).
        Err(ReturnValue::CannotUseThisObject)
    }

    /// F8 S4 — `TDMove` execute dispatch. Re-validates the source object, reconstructs
    /// the `ThrowPayload` from the `ActionObjectRef` + destination, and calls the
    /// existing `player_move_thing` executor (reroute only — F8 §0.1 F5). Returns
    /// `Err(rv)` on re-validation or executor failure for the `RESULT` catch.
    ///
    /// **P-B:** `validate_move_object_ref` rejected creatures (only accepted
    /// `Thing::Item`), so creature pushes never reached `player_push_creature`
    /// through the ToDo engine. Removed — `player_move_thing` re-resolves via
    /// `internal_get_thing_move` and handles both items and creatures (the sprite
    /// match is already done inside `internal_get_thing_move`).
    /// Inventory or open-container wire position for an item just picked up.
    pub(crate) fn wire_action_ref_for_item(
        &self,
        cid: CreatureId,
        item_id: ItemId,
        sprite_id: u16,
    ) -> Option<ActionObjectRef> {
        let parent = self.items.get(item_id)?.parent?;
        let pos = match parent {
            crate::cylinder::Cylinder::Inventory { player_id, slot } if player_id == cid => {
                Position::new(0xFFFF, u16::from(slot), 0)
            }
            crate::cylinder::Cylinder::Container {
                item_id: container_id,
                ..
            } => {
                let (client_cid, _) = self
                    .container_registry
                    .open_container_entries(cid)
                    .into_iter()
                    .find(|(_, id)| *id == container_id)?;
                // The parent's stored index can be stale or `INDEX_WHEREEVER` (255), as a
                // 7.72 container inserts at the front; the slot is where it sits now.
                let index = self.get_thing_index_in_container(container_id, item_id)?;
                let index = u8::try_from(index).ok()?;
                Position::new(0xFFFF, 0x40 | u16::from(client_cid), index)
            }
            crate::cylinder::Cylinder::Tile { .. }
            | crate::cylinder::Cylinder::Inventory { .. } => return None,
        };
        // A container slot travels in the stack byte too (`GetContainerObject(Con, RNum)`,
        // `info.c:389`).
        let stack_pos = if pos.y & 0x40 != 0 { pos.z } else { 0 };
        Some(ActionObjectRef {
            pos,
            stack_pos,
            sprite_id,
            creature_id: None,
        })
    }

    pub(crate) fn execute_player_move(
        &mut self,
        cid: CreatureId,
        obj: ActionObjectRef,
        dest: Position,
        count: u8,
    ) -> Result<(), ReturnValue> {
        self.execute_player_item_move(cid, obj, dest, count, None)
    }

    /// [`Self::execute_player_move`] for the item bound at packet time.
    fn execute_player_item_move(
        &mut self,
        cid: CreatureId,
        obj: ActionObjectRef,
        dest: Position,
        count: u8,
        bound: Option<ItemId>,
    ) -> Result<(), ReturnValue> {
        let Some(conn_id) = self.conn_for_creature(cid) else {
            tracing::debug!(?cid, "execute_player_move: no conn — skipping");
            return Ok(());
        };
        let now = Instant::now();
        let payload = ThrowPayload {
            from_pos: obj.pos,
            sprite_id: obj.sprite_id,
            from_stack_pos: obj.stack_pos,
            to_pos: dest,
            count,
        };
        self.player_move_thing(
            conn_id,
            cid,
            payload.from_pos,
            payload.sprite_id,
            payload.from_stack_pos,
            payload.to_pos,
            payload.count,
            now,
            bound,
        )
    }

    /// Execute one `CreatureAction::Go` for 772 monsters — returns true if an action ran.
    #[cfg(test)]
    pub(crate) fn execute_creature_todo_go(&mut self, cid: CreatureId) -> bool {
        matches!(
            self.execute_creature_todo_action(cid),
            Some(TodoExecuteKind::Go)
        )
    }

    /// `ObjectDistance(Master, AttackDest) > 8`; another floor is `INT_MAX` away (`info.c`).
    fn monster_attack_dest_out_of_reach(&self, cid: CreatureId) -> bool {
        let Some(CreatureKind::Monster(m)) = self.creatures.get(cid) else {
            return false;
        };
        let Some(target) = m.base.attack_target.and_then(|id| self.creatures.get(id)) else {
            return false;
        };
        let (from, to) = (m.base.position, target.position());
        from.z != to.z || chebyshev(from, to) > 8
    }

    pub(crate) fn player_todo_stop_requested(&self, cid: CreatureId) -> bool {
        self.creatures
            .get(cid)
            .is_some_and(|k| matches!(k, CreatureKind::Player(_)) && k.base().todo.todo_stop)
    }

    /// `Execute` on `Stop`: `ToDoClear` and `SendSnapback` for a player (`cract.cc:813-817`,
    /// `:935-939`). The snapback is unconditional — a standing push has no pending `TDGo`.
    pub(crate) fn apply_player_todo_stop(&mut self, cid: CreatureId) {
        if let Some(conn) = self.conn_for_creature(cid) {
            let dir_byte = self
                .creatures
                .get(cid)
                .map_or(0, |k| k.base().direction as u8);
            self.enqueue_encoded(conn, self.codec.encode_cancel_walk(dir_byte));
        }
        self.creature_todo_clear(cid);
    }

    /// After Go/Attack execute: schedule next step or chain queued actions.
    #[allow(dead_code)] // test-exercised drain entry point
    pub(crate) fn finish_creature_todo_execute(&mut self, cid: CreatureId) {
        if self.finish_creature_todo_execute_step(cid) == TodoExecuteLoopControl::Continue {
            self.run_monster_todo_execute(cid);
        }
    }

    /// Post-Go/Attack tail — returns [`TodoExecuteLoopControl::Continue`] when the queue still
    /// has zero-delay work for the same wakeup (`cract.cc:783-898`).
    fn finish_creature_todo_execute_step(&mut self, cid: CreatureId) -> TodoExecuteLoopControl {
        if !self.creature_uses_todo_execute(cid) {
            return TodoExecuteLoopControl::Break;
        }

        // C++ `Execute` checks `Stop` after a successful action (`cract.cc:891-897`) and when the
        // next step's `Delay > 0` (`cract.cc:797-801`): `ToDoClear + SendSnapback` (player only).
        // `todo_stop` is set by `player_stop_auto_walk` (772 `ToDoStop` locked branch,
        // `cract.cc:1003-1004`). The in-flight step has just landed; now clear + snapback.
        if self.player_todo_stop_requested(cid) {
            // The step that just ran is the in-flight one. `Stop` drops whatever follows
            // (`cract.cc:935-939`), including a push `TDMove` behind a finished `TDWait`.
            self.apply_player_todo_stop(cid);
            return TodoExecuteLoopControl::Break;
        }

        let walk_queue_has_more = self
            .creatures
            .get(cid)
            .is_some_and(|k| !k.base().walk_queue.is_empty());

        if walk_queue_has_more {
            // `force_update_follow_path` is a monster chase-repath flag — only
            // monsters have a follow target and `IdleStimulus` to clear it.
            // For players, it must never gate step chaining (C++ `Execute` catch
            // does not set any follow-path flag — `cract.cc:870-889`).
            let force_repath = self.creatures.get(cid).is_some_and(|k| {
                matches!(k, CreatureKind::Monster(_)) && k.base().force_update_follow_path
            });
            if force_repath {
                if let Some(k) = self.creatures.get_mut(cid) {
                    let base = k.base_mut();
                    base.walk_queue.clear();
                    base.walk_destinations.clear();
                    base.has_follow_path = false;
                }
                self.creature_todo_release_lock_if_drained(cid);
                self.request_idle_stimulus(cid);
                return TodoExecuteLoopControl::Break;
            }
            // Re-arm `Go` before pending `Attack` — one step per execute (`cract.cc:728`).
            let _ = self.enqueue_creature_go_at(cid, true);
            let immediate = self.todo_start_go_delay(cid, false);
            if immediate {
                self.schedule_immediate_todo_wakeup(cid);
            }
            return TodoExecuteLoopControl::Break;
        }

        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().has_follow_path = false;
        }

        if !self.creature_todo_queue_empty(cid) {
            // C++ `Execute` loops straight on to the next entry (`cract.cc:787-830`); a
            // `TDAttack` whose target moved out of reach runs and throws (`crcombat.cc:608-614`).
            return TodoExecuteLoopControl::Continue;
        }

        self.creature_todo_release_lock_if_drained(cid);
        self.maybe_idle_stimulus_after_go_complete(cid);
        TodoExecuteLoopControl::Break
    }

    /// Gate harness idle re-entry after todo drain — shared by [`finish_creature_todo_execute`]
    /// and [`GameWorld::process_creature_todo`].
    ///
    /// Dispatches to `idle_stimulus` (not `monster_idle_stimulus` directly) so players also get
    /// their `IdleStimulus` — `player_idle_stimulus` re-arms `ToDoAttack` when `attack_target`
    /// is set (`crplayer.cc:392-395`). Without this, a player who walks while attacking loses
    /// the attack re-arm: `player_move_request` clears the ToDo queue (removing the queued
    /// `Attack`), and after the `Go` completes the monster-only `monster_idle_stimulus` returns
    /// early for players, leaving the attack dead.
    pub(crate) fn maybe_idle_stimulus_after_go_complete(&mut self, cid: CreatureId) {
        self.idle_stimulus(cid);
    }

    /// Run one queued action (772 monsters).
    ///
    /// C++ `TCreature::Execute` — explicit `while (true)` loop (`cract.cc:783-898`), not recursion.
    pub(crate) fn run_monster_todo_execute(&mut self, cid: CreatureId) {
        const MAX_TODO_EXECUTE_ITERATIONS: u32 = 512;
        let mut iterations = 0u32;
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().todo.catch_break = false;
        }
        loop {
            iterations = iterations.saturating_add(1);
            if iterations > MAX_TODO_EXECUTE_ITERATIONS {
                let queue_len = self
                    .creatures
                    .get(cid)
                    .map_or(0, |k| k.base().todo.queue.len());
                tracing::warn!(
                    creature = ?cid,
                    queue_len,
                    iterations,
                    "todo execute iteration guard tripped — breaking zero-delay chain"
                );
                // `process_creature_todo` already took `next_wakeup`. Leaving `todo.locked`
                // with a non-empty queue and no heap entry stalls the creature forever
                // (`idle_stimulus` no-ops while locked). Re-arm for the next beat.
                if !self.creature_todo_queue_empty(cid) {
                    self.todo_start_from_action(cid, 1);
                } else {
                    self.creature_todo_release_lock_if_drained(cid);
                }
                break;
            }

            let Some(kind) = self.execute_creature_todo_action(cid) else {
                break;
            };

            let caught = self
                .creatures
                .get_mut(cid)
                .is_some_and(|k| std::mem::take(&mut k.base_mut().todo.catch_break));
            if caught {
                // The catch re-armed the list; `Execute` breaks (`cract.cc:904-932`).
                break;
            }

            let control = match kind {
                TodoExecuteKind::Go | TodoExecuteKind::Attack => {
                    self.finish_creature_todo_execute_step(cid)
                }
                TodoExecuteKind::DistanceAttack => {
                    // Casting belongs to the IdleStimulus that runs once the list is
                    // drained, after the lose-target and talk rolls (`crnonpl.cc:2433-2600`).
                    if self.creature_todo_queue_empty(cid) {
                        // Future attack cadence lives in `earliest_attack_ms`; do not block the
                        // post-`TDAttack` idle walk arm (`cract.cc:764-767`, `crnonpl.cc:2741`).
                        if let Some(k) = self.creatures.get_mut(cid) {
                            let base = k.base_mut();
                            if base.next_wakeup.is_some_and(|w| w > self.clock.server_ms) {
                                base.next_wakeup = None;
                            }
                        }
                        self.creature_todo_release_lock_if_drained(cid);
                        self.monster_idle_stimulus_inner(cid, false);
                        self.monster_idle_reschedule_target_bound_if_parked(cid);
                        TodoExecuteLoopControl::Break
                    } else {
                        self.finish_creature_todo_execute_step(cid)
                    }
                }
                TodoExecuteKind::Wait => {
                    // C++ `CalculateDelay(TDWait)` with `Delay > 0` breaks the Execute loop
                    // and leaves the entry pending (`cract.cc:795-801`, `:905-915`). The wait
                    // is pushed back onto the queue in that case. A future wakeup must not
                    // IdleStimulus — otherwise Go+Wait(2000) roam re-idles and loses the pause.
                    // Once the wait is due, `Stop` clears the rest (`cract.cc:935-939`) before
                    // a following push `TDMove` runs.
                    let has_future_wakeup = self.creatures.get(cid).is_some_and(|k| {
                        k.base()
                            .next_wakeup
                            .is_some_and(|w| w > self.clock.server_ms)
                    });
                    if has_future_wakeup {
                        self.monster_combat_reschedule_if_stalled(cid);
                        TodoExecuteLoopControl::Break
                    } else if self.player_todo_stop_requested(cid) {
                        self.apply_player_todo_stop(cid);
                        TodoExecuteLoopControl::Break
                    } else if self.creature_todo_queue_empty(cid) {
                        // Expired Wait(0) / past deadline — drained list runs IdleStimulus
                        // (`cract.cc:764-767`), including after `ToDoYield`'s `ToDoWait(0)`.
                        self.creature_todo_release_lock_if_drained(cid);
                        self.idle_stimulus(cid);
                        if self.creature_todo_queue_empty(cid) {
                            TodoExecuteLoopControl::Break
                        } else {
                            // `ToDoStart` clamps Delay < 1 to 1 (`cract.cc:1016`). The Go
                            // armed by this idle runs on the next beat, not in this Execute.
                            let deferred = self.creatures.get(cid).is_some_and(|k| {
                                k.base()
                                    .next_wakeup
                                    .is_some_and(|w| w > self.clock.server_ms)
                            });
                            if deferred {
                                TodoExecuteLoopControl::Break
                            } else {
                                TodoExecuteLoopControl::Continue
                            }
                        }
                    } else {
                        // Consecutive zero-delay entries in the same wakeup (`cract.cc:784`).
                        let has_armed_wakeup = self
                            .creatures
                            .get(cid)
                            .is_some_and(|k| k.base().next_wakeup.is_some());
                        if has_armed_wakeup {
                            self.monster_combat_reschedule_if_stalled(cid);
                            TodoExecuteLoopControl::Break
                        } else {
                            TodoExecuteLoopControl::Continue
                        }
                    }
                }
                TodoExecuteKind::AttackDeferred => {
                    self.monster_combat_reschedule_if_stalled(cid);
                    TodoExecuteLoopControl::Break
                }
                // F8 S3 — gate-deferred action (two-object Use waiting on multiuse exhaustion).
                // The wakeup was already armed by `todo_start_from_action` in the gate check;
                // no reschedule needed (`cract.cc:795-801` "Delay > 0 → schedule + break").
                TodoExecuteKind::Deferred => TodoExecuteLoopControl::Break,
            };

            if control == TodoExecuteLoopControl::Break {
                break;
            }
        }
    }
}
