//! Monster attack, chase and walk arms of `TMonster::IdleStimulus` (`crnonpl.cc:2676-2902`).

use crate::creature::todo::{
    MONSTER_CLOSE_CHASE_RETRY_MS, MONSTER_IDLE_WAIT_MS, trace_creature_todo,
};
use crate::creature::{ChaseMode, CreatureKind, MonsterState, monster_weapon_attack_distance};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::monster::ai::{
    MonsterCombatCloseChaseEnqueue, MonsterEnqueueAttackResult, MonsterIdleChaseRepathOutcome,
    chebyshev, compute_look_toward_target, manhattan, monster_idle_chase_step_budget,
    monster_master_follow_wait_before_go, monster_master_follow_wait_only_band,
};
use slotmap::Key;
use tfs_rust_common::Position;

use super::{MonsterIdleWalkBranch, MonsterIdleWalkOutcome};

impl GameWorld {
    /// 772 walking prelude — `crnonpl.cc:2778-2786`.
    ///
    /// `SKILL_FIST > 0 && State != PANIC` → `State = ATTACKING`. Then if
    /// `ATTACKING || PANIC` → `Combat.SetAttackDest(Target, false)` + `SetChaseMode(NONE)`.
    /// No melee-range / ranged-spell gate — that is only for later walk/attack arms.
    pub(crate) fn monster_idle_maybe_enter_attacking(&mut self, cid: CreatureId) -> bool {
        let snapshot = {
            let Some(m) = self.creatures.monster(cid) else {
                return false;
            };
            if m.is_fleeing() {
                return false;
            }
            // 772 `this->Target` — Rust chase target (`follow_target`).
            let Some(target_id) = m.base.follow_target else {
                return false;
            };
            if m.base.master == Some(target_id) {
                return false;
            }
            (target_id, m.melee_skill, m.state, m.base.attack_target)
        };

        let (target_id, melee_skill, state, prev_attack) = snapshot;

        // `if (Skills[SKILL_FIST]->Get() > 0 && State != PANIC) State = ATTACKING`
        if melee_skill > 0
            && state != MonsterState::Panic
            && let Some(m) = self.creatures.monster_mut(cid)
        {
            m.state = MonsterState::Attacking;
        }

        let combat_state = self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Monster(m) => Some(m.state),
            CreatureKind::Player(_) | CreatureKind::Npc(_) => None,
        });
        if !matches!(
            combat_state,
            Some(MonsterState::Attacking | MonsterState::Panic)
        ) {
            return false;
        }

        // `ObjectDistance > 8` → `StopAttack` (`crcombat.cc:424-427`, also `:574` in Attack).
        // Other floor ⇒ `INT_MAX` (`info.cc:313`). Must run even when AttackDest is unchanged
        // so a kite past 8 tiles drops dest mid-fight.
        let too_far = match (
            self.creatures.get(cid).map(|k| k.position()),
            self.creatures.get(target_id).map(|k| k.position()),
        ) {
            (Some(from), Some(to)) => from.z != to.z || chebyshev(from, to) > 8,
            _ => true,
        };
        if too_far {
            // With `AttackDest` unchanged, `SetAttackDest` returns at once (`crcombat.cc:358-360`)
            // and the throw comes from `CanToDoAttack` in the idle tail, after the walk arm's
            // `Rotate(Target)` (`crnonpl.cc:2901-2906`, `crcombat.cc:486-490`).
            // A distance fighter in sight walks first: with no way there, `ToDoGo` throws
            // before the turn.
            if prev_attack == Some(target_id) && self.monster_too_far_walk_possible(cid, target_id)
            {
                self.monster_face_toward(cid, target_id, true);
            }
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().attack_target = None;
            }
            if let Some(m) = self.creatures.monster_mut(cid) {
                m.base.chase_mode = ChaseMode::None;
            }
            // `StopAttack(0); throw TARGETLOST` — from `SetAttackDest` for a new dest
            // (`crcombat.cc:424-427`), or from `CanToDoAttack` in the idle tail when the
            // dest was already set (`crcombat.cc:486-490`). Either way the `IdleStimulus`
            // catch clears `Target` and roams (`crnonpl.cc:2909-2917`).
            return true;
        }

        // `Combat.SetAttackDest(this->Target, false)` — early-out when AttackDest unchanged
        // (`crcombat.cc:358-360`). Side effects only on change (`:432-437`).
        if prev_attack == Some(target_id) {
            // Still reset chase mode like C++ `SetChaseMode(CHASE_MODE_NONE)` before the
            // distance arm re-selects CLOSE/NONE (`monster_idle_set_combat_chase_mode`).
            if let Some(m) = self.creatures.monster_mut(cid) {
                m.base.chase_mode = ChaseMode::None;
            }
            return false;
        }

        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().attack_target = Some(target_id);
        }
        if let Some(m) = self.creatures.monster_mut(cid) {
            m.base.chase_mode = ChaseMode::None;
        }
        self.combat_on_attack_dest_changed(cid, target_id);
        false
    }

    /// The walk arm of a target beyond 8 squares (`crnonpl.c` `IdleStimulus`): only a distance
    /// fighter with a free throw calls `ToDoGo` there, which throws `NOWAY` without a path.
    fn monster_too_far_walk_possible(&mut self, cid: CreatureId, target_id: CreatureId) -> bool {
        let Some((pos, raw_distance)) = self
            .creatures
            .monster(cid)
            .map(|m| (m.base.position, m.target_distance))
        else {
            return false;
        };
        let Some(target_pos) = self.creatures.get(target_id).map(|k| k.position()) else {
            return false;
        };
        let target_distance = self.monster_effective_target_distance(raw_distance);
        if pos.z != target_pos.z
            || !self.monster_idle_uses_dist_branch(cid, pos, target_id, target_distance)
        {
            return true;
        }
        let (max_steps, must_reach) = monster_idle_chase_step_budget(
            false,
            true,
            chebyshev(pos, target_pos),
            target_distance,
        );
        let outcome = self.monster_idle_chase_repath(cid, Some("off_band"), max_steps, must_reach);
        if let Some(k) = self.creatures.get_mut(cid) {
            let base = k.base_mut();
            base.walk_queue.clear();
            base.walk_destinations.clear();
            base.has_follow_path = false;
        }
        !matches!(outcome, MonsterIdleChaseRepathOutcome::Noway)
    }

    /// Set `chase_mode` from posture/target band — no JSONL side effect.
    fn monster_idle_set_combat_chase_mode(&mut self, cid: CreatureId) {
        // 772 `SetAttackDest(this->Target)` copies Target → AttackDest (`crnonpl.cc:2784`).
        // Do not overwrite `follow_target` from `attack_target` (that inverted the decompile).
        let snapshot = self.creatures.get(cid).and_then(|k| {
            let CreatureKind::Monster(m) = k else {
                return None;
            };
            Some((
                m.state,
                m.base.follow_target,
                m.base.position,
                m.target_distance,
            ))
        });
        let Some((state, follow_id, pos, raw_target_distance)) = snapshot else {
            return;
        };
        let new_mode = if !matches!(state, MonsterState::Attacking | MonsterState::Panic) {
            ChaseMode::None
        } else if let Some(follow_id) = follow_id {
            let target_distance = self.monster_effective_target_distance(raw_target_distance);
            let uses_dist_branch =
                self.monster_idle_uses_dist_branch(cid, pos, follow_id, target_distance);
            if uses_dist_branch {
                ChaseMode::None
            } else {
                ChaseMode::Close
            }
        } else {
            ChaseMode::None
        };
        if let Some(m) = self.creatures.monster_mut(cid) {
            m.base.chase_mode = new_mode;
        }
    }

    /// Emit `combat_state` JSONL when posture/chase_mode changed this idle pass.
    fn monster_idle_emit_combat_state(&mut self, cid: CreatureId) {
        let combat_log = self.creatures.get_mut(cid).and_then(|k| {
            let CreatureKind::Monster(m) = k else {
                return None;
            };
            if !matches!(m.state, MonsterState::Attacking | MonsterState::Panic) {
                m.last_combat_trace = None;
                return None;
            }
            let trace_key = (m.state, m.base.chase_mode);
            if m.last_combat_trace == Some(trace_key) {
                return None;
            }
            m.last_combat_trace = Some(trace_key);
            let mode = match m.base.chase_mode {
                ChaseMode::Close => "close",
                ChaseMode::Range => "range",
                ChaseMode::None => "none",
            };
            let state = match m.state {
                MonsterState::Attacking => "attacking",
                MonsterState::Panic => "panic",
                MonsterState::UnderAttack => "under_attack",
                MonsterState::Idle => "idle",
                MonsterState::Sleeping => "sleeping",
            };
            Some((
                m.base.name.clone(),
                state,
                mode,
                m.base.attack_target.map(|id| id.data().as_ffi()),
            ))
        });
        if let Some((name, state, mode, attack_target)) = combat_log {
            match attack_target {
                Some(attack_target) => {
                    tracing::trace!(
                        target: "chase",
                        event = "combat_state",
                        tick = self.chase_trace_tick(),
                        id = cid.data().as_ffi(),
                        name = name.as_str(),
                        monster_state = state,
                        chase_mode = mode,
                        attack_target,
                    );
                }
                None => {
                    tracing::trace!(
                        target: "chase",
                        event = "combat_state",
                        tick = self.chase_trace_tick(),
                        id = cid.data().as_ffi(),
                        name = name.as_str(),
                        monster_state = state,
                        chase_mode = mode,
                    );
                }
            }
        }
    }

    /// C++ `TCreature::ToDoAttack` action list — `cract.cc:1325-1334`.
    pub(crate) fn monster_enqueue_todo_attack_actions(
        &mut self,
        cid: CreatureId,
    ) -> MonsterEnqueueAttackResult {
        let result = self.monster_enqueue_todo_attack_actions_unstarted(cid);
        if result == MonsterEnqueueAttackResult::Enqueued {
            // C++ `ToDoStart` always arms `NextWakeup` for the head todo entry when the list is
            // non-empty (`cract.cc:1010-1023`). The walk branch normally schedules the Go via
            // `idle_enqueue_paced_go`, but when `skip_idle_melee_chase` is true (ATTACKING/PANIC
            // at dist>1) the walk branch is `Hold` and the Go is enqueued here by
            // `monster_combat_enqueue_close_chase_go` — without a wakeup. That left the monster
            // parked with `[Go, Attack]` and no heap entry until the ~1 Hz think tick rescued it
            // via `monster_combat_reschedule_if_stalled`, causing a visible ~1 s stall after every
            // chase-batch drain while the target was kiting (audit: close-chase-wakeup-gap).
            let needs_wakeup = self
                .creatures
                .get(cid)
                .is_some_and(|k| k.base().next_wakeup.is_none());
            if needs_wakeup {
                let has_go = self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| k.base().todo.has_go());
                if has_go {
                    // Go was enqueued by close-chase — schedule its walk delay (head entry).
                    let _ = self.todo_start_go_delay(cid, true);
                } else {
                    let delay_ms = self.todo_attack_delay_ms(cid);
                    self.todo_start_from_action(cid, delay_ms);
                }
            }
        }
        result
    }

    /// C++ `TCreature::ToDoAttack` without the caller's `ToDoStart` (`cract.cc:1412-1427`).
    pub(crate) fn monster_enqueue_todo_attack_actions_unstarted(
        &mut self,
        cid: CreatureId,
    ) -> MonsterEnqueueAttackResult {
        let (weapon_distance, needs_close_step) =
            self.creatures.get(cid).map_or((1, false), |k| match k {
                CreatureKind::Monster(m) => {
                    let weapon_distance = monster_weapon_attack_distance(
                        m.melee_skill,
                        m.spells.iter().any(|s| s.range > 1),
                    );
                    let needs_close_step = m.base.attack_target.is_some_and(|aid| {
                        self.creatures.get(aid).is_some_and(|t| {
                            weapon_distance == 1 && chebyshev(m.base.position, t.position()) > 1
                        })
                    });
                    (weapon_distance, needs_close_step)
                }
                CreatureKind::Player(_) | CreatureKind::Npc(_) => (1, false),
            });
        let skip_idle_melee_chase = self.monster_idle_skip_idle_melee_chase(cid);
        let already_has_close_go = self.monster_close_chase_go_already_armed(cid);
        let close_chase = if already_has_close_go {
            MonsterCombatCloseChaseEnqueue::Skipped
        } else {
            self.monster_combat_enqueue_close_chase_go(cid)
        };
        if close_chase == MonsterCombatCloseChaseEnqueue::Retry {
            return MonsterEnqueueAttackResult::Retry;
        }
        if close_chase == MonsterCombatCloseChaseEnqueue::Noway {
            return MonsterEnqueueAttackResult::Noway;
        }
        if needs_close_step
            && close_chase != MonsterCombatCloseChaseEnqueue::Queued
            && !already_has_close_go
            && !skip_idle_melee_chase
        {
            return MonsterEnqueueAttackResult::Failed;
        }
        if weapon_distance != 1 {
            self.enqueue_creature_wait(cid, 100);
        }
        let close_label = if already_has_close_go || skip_idle_melee_chase {
            "idle_tail"
        } else {
            match close_chase {
                MonsterCombatCloseChaseEnqueue::Queued => "queued",
                MonsterCombatCloseChaseEnqueue::Skipped => "skipped",
                MonsterCombatCloseChaseEnqueue::Retry => "retry",
                MonsterCombatCloseChaseEnqueue::Noway => "noway",
            }
        };
        if self.enqueue_creature_attack(cid) {
            if let Some(m) = self.creatures.monster(cid) {
                let wait_ms = if weapon_distance != 1 { 100 } else { 0 };
                tracing::trace!(
                    target: "chase",
                    event = "attack_enqueue",
                    tick = self.chase_trace_tick(),
                    id = cid.data().as_ffi(),
                    name = m.base.name.as_str(),
                    wait_ms,
                    needs_close_step = needs_close_step && !already_has_close_go && !skip_idle_melee_chase,
                    close_chase = close_label,
                );
            }
            MonsterEnqueueAttackResult::Enqueued
        } else {
            MonsterEnqueueAttackResult::Failed
        }
    }

    /// C++ `Rotate(Target)` at the idle combat tail (`crnonpl.cc:2902`).
    ///
    /// `TCreature::Rotate(TCreature*)` (`cract.cc:452`) sets `Direction` and calls
    /// `AnnounceChangedObject` at once, whether or not a `TDGo` is queued. A step that runs
    /// later sets its own direction (`TCreature::Go`), so the monster ends up facing its
    /// last step, not the target. There is no deferred turn after the step.
    pub(crate) fn monster_idle_rotate_toward_attack_target(&mut self, cid: CreatureId) {
        let target_id = self.creatures.get(cid).and_then(|k| {
            let CreatureKind::Monster(m) = k else {
                return None;
            };
            if !matches!(m.state, MonsterState::Attacking | MonsterState::Panic) {
                return None;
            }
            // Fleeing is the other branch: it only walks.
            if m.is_fleeing() {
                return None;
            }
            // `Rotate(Target)` sits in the `Target != NULL` walking branch (`crnonpl.cc:2904`).
            // A summon that walks to its master has left that branch before, also in `PANIC`.
            let target = m.base.follow_target?;
            if m.base.master == Some(target) {
                return None;
            }
            m.base.attack_target
        });
        let Some(target_id) = target_id else {
            return;
        };
        self.monster_face_toward(cid, target_id, true);
    }

    pub(crate) fn monster_face_toward(
        &mut self,
        cid: CreatureId,
        target_id: CreatureId,
        broadcast: bool,
    ) {
        let (pos, current) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => (m.base.position, m.base.direction),
            _ => return,
        };
        let target_pos = match self.creatures.get(target_id) {
            Some(k) => k.position(),
            None => return,
        };
        let new_dir = compute_look_toward_target(pos, target_pos, current);
        if broadcast {
            // 7.72 `Rotate(Target)` announces even an unchanged direction (`cract.cc:447-473`).
            crate::walk::creature_rotate_announce(self, cid, new_dir);
            if new_dir == current {
                return;
            }
        } else if new_dir == current {
            return;
        } else if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().direction = new_dir;
        }
        if let Some(m) = self.creatures.monster(cid) {
            tracing::trace!(
                target: "chase",
                event = "rotate",
                tick = self.chase_trace_tick(),
                id = cid.data().as_ffi(),
                name = m.base.name.as_str(),
                dir = new_dir as u8,
                target_id = target_id.data().as_ffi(),
            );
        }
    }

    /// 772 NOWAY fall-through — clear chase target and roam (`crnonpl.cc:2890-2898` + `:2900-2939`).
    ///
    /// Mirrors the C++ `catch(RESULT r)` block in `TMonster::IdleStimulus`: when the close-chase
    /// `ToDoGo` (via `CanToDoAttack`) throws NOWAY because `TShortway::Calculate` found no path,
    /// C++ clears `Target`, `ToDoClear()`, and — for NOWAY (non-EXHAUSTED) — falls through to the
    /// idle-wandering roam tail (`crnonpl.cc:2900-2939`). EXHAUSTED (kick-kill / player-tile) is
    /// handled separately by the walk executor (`monster_exhausted_wait`).
    ///
    /// Used by the attack-tail NOWAY arm ([`Self::monster_idle_maybe_enqueue_attack`]) so an
    /// ATTACKING melee monster with no path to the target clears its target and roams instead of
    /// parking indefinitely. The walk-branch NOWAY handler
    /// ([`Self::monster_idle_prepare_and_enqueue_go`]) inlines the same clear+roam via its own
    /// `match outcome` block.
    pub(crate) fn monster_idle_noway_clear_and_roam(&mut self, cid: CreatureId) {
        self.monster_on_chase_noway(cid);
        let outcome = self.monster_idle_execute_walk_branch(cid, MonsterIdleWalkBranch::Roam);
        match outcome {
            MonsterIdleWalkOutcome::QueuedGo { via, wait_after } => {
                self.idle_enqueue_paced_go(
                    cid,
                    true,
                    Some(via),
                    wait_after.then_some(MONSTER_IDLE_WAIT_MS),
                );
            }
            MonsterIdleWalkOutcome::QueuedWait => {
                self.idle_enqueue_wait_and_start(cid, MONSTER_IDLE_WAIT_MS);
            }
            MonsterIdleWalkOutcome::QueuedWaitThenGo { via } => {
                self.idle_enqueue_wait_then_paced_go(cid, MONSTER_IDLE_WAIT_MS, Some(via));
            }
            // Roam found no walkable tile — C++ `ToDoWait(1000) + ToDoStart()`
            // (`crnonpl.cc:2937-2939`). The idle catch-all (`crnonpl.cc:2920-2939` tail) also
            // covers this, but arming the wait here keeps the contract explicit.
            MonsterIdleWalkOutcome::Hold
            | MonsterIdleWalkOutcome::Noway
            | MonsterIdleWalkOutcome::FallthroughRoam => {
                self.idle_enqueue_wait_and_start(cid, MONSTER_IDLE_WAIT_MS);
            }
        }
    }

    /// C++ idle combat tail — `Rotate` + `ToDoAttack` (`crnonpl.cc:2795`).
    pub(crate) fn monster_idle_maybe_enqueue_attack(&mut self, cid: CreatureId) -> bool {
        let attack_id = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => {
                if m.is_fleeing() {
                    return false;
                }
                // Only the state decides. Spell range and sight are checked when the attack
                // runs, and `CanToDoAttack` refuses a target beyond 8 squares.
                if !matches!(m.state, MonsterState::Attacking | MonsterState::Panic) {
                    return false;
                }
                // `ToDoAttack` sits in the `Target != NULL` walking branch (`crnonpl.cc:2902-2906`):
                // a lost `Target` with a stale `AttackDest` roams without one.
                if m.base.follow_target.is_none() {
                    return false;
                }
                // A summon whose `Target` is its master only follows; `ToDoAttack` needs
                // `Master != Target` (`crnonpl.cc:2902-2909`).
                if m.base.master.is_some() && m.base.follow_target == m.base.master {
                    return false;
                }
                let Some(attack_id) = m.base.attack_target else {
                    return false;
                };
                attack_id
            }
            _ => return false,
        };
        if !self.creatures.contains_key(attack_id) {
            return false;
        }
        // C++ `CanToDoAttack` close walk does not require LOS — only strike does (`crcombat.cc:496`).
        // C++ always appends `ToDoAttack` at the idle tail (`crnonpl.cc:2795`); cadence is enforced
        // by `TDAttack` on execute (`cract.cc:909`), not by skipping enqueue here.
        match self.monster_enqueue_todo_attack_actions(cid) {
            MonsterEnqueueAttackResult::Enqueued => {
                trace_creature_todo(self, cid, "idle_enqueue_attack");
                true
            }
            MonsterEnqueueAttackResult::Retry => {
                // Transient close-chase block, target retained — `ToDoWait(100)`
                // on the `ToDoAttack` tail (`cract.cc:1353-1364`), not the 1000 ms
                // roam/idle wait.
                self.idle_enqueue_wait_and_start(cid, MONSTER_CLOSE_CHASE_RETRY_MS);
                false
            }
            MonsterEnqueueAttackResult::Noway => {
                // C++ `catch(RESULT r)` for NOWAY: clear `Target` + fall through to roam
                // (`crnonpl.cc:2890-2898` + `:2900-2939`). Was: recurse into
                // `monster_idle_prepare_and_enqueue_go` which, with the target still set and
                // state ATTACKING, re-entered the same Hold→close-chase→Noway path — an
                // infinite recursion / parking loop.
                self.monster_idle_noway_clear_and_roam(cid);
                false
            }
            MonsterEnqueueAttackResult::Failed => {
                self.monster_combat_handle_close_chase_blocked(cid);
                false
            }
        }
    }

    /// Yield and retry close-chase when still off-band; short wait at strike range (`cract.cc:845-852`).
    ///
    /// Off-band re-arm is `ToDoWait(100)` on the active `ToDoAttack` tail
    /// (`cract.cc:1353-1364`) — the 1000 ms wait belongs to roam/idle tails
    /// (`crnonpl.cc:2933`, `:2942`), not to a retained-target chase retry.
    pub(crate) fn monster_combat_handle_close_chase_blocked(&mut self, cid: CreatureId) {
        let still_off_band = self.creatures.get(cid).and_then(|k| {
            let CreatureKind::Monster(m) = k else {
                return None;
            };
            let attack_id = m.base.attack_target?;
            let target_pos = self.creatures.get(attack_id)?.position();
            Some(chebyshev(m.base.position, target_pos) > 1)
        });
        if still_off_band == Some(true) {
            self.idle_enqueue_wait_and_start(cid, MONSTER_CLOSE_CHASE_RETRY_MS);
        } else {
            self.idle_enqueue_wait_and_start(cid, 200);
        }
    }

    /// `ToDoWait(1000)` when at-goal dance could not arm (`crnonpl.cc:2791` dist band).
    /// Melee `ATTACKING` tail gets `ToDoAttack` only — no trailing wait (`crnonpl.cc:2795–2807`).
    pub(super) fn monster_idle_maybe_enqueue_at_goal_wait(
        &mut self,
        cid: CreatureId,
        attack_enqueued: bool,
    ) {
        let branch = self.monster_idle_classify_walk_branch(cid);
        match branch {
            MonsterIdleWalkBranch::DistDance => {}
            MonsterIdleWalkBranch::MeleeDance => {
                if attack_enqueued {
                    return;
                }
                if self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| k.base().todo.has_attack())
                {
                    return;
                }
                let hostile_melee_at_band = match self.creatures.get(cid) {
                    Some(CreatureKind::Monster(m)) => match m.base.follow_target {
                        None => false,
                        Some(follow_id) => {
                            let target_distance =
                                self.monster_effective_target_distance(m.target_distance);
                            if target_distance > 1 {
                                false
                            } else if let Some(t) = self.creatures.get(follow_id) {
                                chebyshev(m.base.position, t.position()) == 1
                                    && self.monster_idle_is_attacking_posture(cid, target_distance)
                            } else {
                                false
                            }
                        }
                    },
                    _ => false,
                };
                if hostile_melee_at_band {
                    return;
                }
            }
            _ => return,
        }
        self.idle_enqueue_wait_and_start(cid, MONSTER_IDLE_WAIT_MS);
    }

    /// When idle should run [`GameWorld::monster_idle_chase_repath`] for an active chase (772 only).
    pub(crate) fn monster_idle_chase_needs_repath(
        &mut self,
        cid: CreatureId,
    ) -> (bool, Option<&'static str>) {
        let Some(k) = self.creatures.get(cid) else {
            return (false, None);
        };
        let base = k.base();
        if base.force_update_follow_path {
            if let Some(follow_id) = base.follow_target {
                let pos = k.position();
                if let Some(target_pos) = self.creatures.get(follow_id).map(|t| t.position()) {
                    let (fleeing, target_distance) = match self.creatures.get(cid) {
                        Some(CreatureKind::Monster(m)) => (
                            m.is_fleeing(),
                            self.monster_effective_target_distance(m.target_distance),
                        ),
                        _ => return (true, Some("force_update")),
                    };
                    if self.monster_at_follow_goal(
                        cid,
                        follow_id,
                        pos,
                        target_pos,
                        fleeing,
                        target_distance,
                    ) {
                        if let Some(k) = self.creatures.get_mut(cid) {
                            k.base_mut().force_update_follow_path = false;
                        }
                        return (false, None);
                    }
                }
            }
            return (true, Some("force_update"));
        }
        if !base.walk_queue.is_empty() {
            return (false, None);
        }
        if !base.has_follow_path {
            return (true, Some("idle_drain"));
        }
        let Some(follow_id) = base.follow_target else {
            return (false, None);
        };
        let pos = k.position();
        let Some(target_pos) = self.creatures.get(follow_id).map(|t| t.position()) else {
            return (false, None);
        };
        let (fleeing, target_distance) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => (
                m.is_fleeing(),
                self.monster_effective_target_distance(m.target_distance),
            ),
            _ => return (false, None),
        };
        if self.monster_at_follow_goal(cid, follow_id, pos, target_pos, fleeing, target_distance) {
            return (false, None);
        }
        (true, Some("off_band"))
    }

    /// Classify the idle walk arm — `crnonpl.cc:2676` priority order.
    ///
    /// Melee vs ranged split mirrors `!DistanceFighting || !ThrowPossible` (`crnonpl.cc:2795-2797`)
    /// via [`GameWorld::monster_idle_uses_dist_branch`].
    pub(crate) fn monster_idle_classify_walk_branch(
        &self,
        cid: CreatureId,
    ) -> MonsterIdleWalkBranch {
        let Some(m) = self.creatures.monster(cid) else {
            return MonsterIdleWalkBranch::Hold;
        };

        let Some(follow_id) = m.base.follow_target else {
            return MonsterIdleWalkBranch::Roam;
        };

        let pos = m.base.position;
        let target_pos = match self.creatures.get(follow_id) {
            Some(k) => k.position(),
            None => return MonsterIdleWalkBranch::Roam,
        };
        let target_distance = self.monster_effective_target_distance(m.target_distance);
        let dist = chebyshev(pos, target_pos);

        if m.is_fleeing() {
            return MonsterIdleWalkBranch::Flee;
        }

        if m.base.master == Some(follow_id) {
            return MonsterIdleWalkBranch::MasterFollow;
        }

        let uses_dist_branch =
            self.monster_idle_uses_dist_branch(cid, pos, follow_id, target_distance);

        if uses_dist_branch {
            if dist < target_distance {
                MonsterIdleWalkBranch::DistFlee
            } else if dist > target_distance {
                MonsterIdleWalkBranch::DistChase
            } else {
                MonsterIdleWalkBranch::DistDance
            }
        } else if dist > 1 {
            if self.monster_idle_skip_idle_melee_chase(cid) {
                MonsterIdleWalkBranch::Hold
            } else {
                MonsterIdleWalkBranch::MeleeChase
            }
        } else {
            // On the target's own square too (`abs(dx) <= 1 && abs(dy) <= 1`).
            MonsterIdleWalkBranch::MeleeDance
        }
    }

    fn monster_idle_log_walk_branch(
        &self,
        cid: CreatureId,
        branch: &str,
        dest: Position,
        must: bool,
        max_steps: i32,
        reason: Option<&str>,
    ) {
        if !tracing::enabled!(target: "chase", tracing::Level::TRACE) {
            return;
        }
        let Some(m) = self.creatures.monster(cid) else {
            return;
        };
        match reason {
            Some(reason) => {
                tracing::trace!(
                    target: "chase",
                    event = "branch",
                    tick = self.chase_trace_tick(),
                    id = cid.data().as_ffi(),
                    name = m.base.name.as_str(),
                    branch,
                    from_x = m.base.position.x,
                    from_y = m.base.position.y,
                    from_z = m.base.position.z,
                    dest_x = dest.x,
                    dest_y = dest.y,
                    dest_z = dest.z,
                    must,
                    max = max_steps,
                    reason,
                );
            }
            None => {
                tracing::trace!(
                    target: "chase",
                    event = "branch",
                    tick = self.chase_trace_tick(),
                    id = cid.data().as_ffi(),
                    name = m.base.name.as_str(),
                    branch,
                    from_x = m.base.position.x,
                    from_y = m.base.position.y,
                    from_z = m.base.position.z,
                    dest_x = dest.x,
                    dest_y = dest.y,
                    dest_z = dest.z,
                    must,
                    max = max_steps,
                );
            }
        }
    }

    /// Execute one classified walk arm — returns outcome without enqueuing `Go`.
    fn monster_idle_execute_walk_branch(
        &mut self,
        cid: CreatureId,
        branch: MonsterIdleWalkBranch,
    ) -> MonsterIdleWalkOutcome {
        match branch {
            MonsterIdleWalkBranch::Flee => {
                if self.monster_idle_flee_step(cid) {
                    MonsterIdleWalkOutcome::QueuedGo {
                        via: "idle_flee",
                        wait_after: false,
                    }
                } else {
                    MonsterIdleWalkOutcome::Hold
                }
            }
            MonsterIdleWalkBranch::DistFlee => {
                if self.monster_idle_flee_step(cid) {
                    MonsterIdleWalkOutcome::QueuedGo {
                        via: "idle_flee",
                        wait_after: false,
                    }
                } else {
                    MonsterIdleWalkOutcome::QueuedWait
                }
            }
            MonsterIdleWalkBranch::MasterFollow => {
                let (pos, follow_id) = match self.creatures.get(cid) {
                    Some(CreatureKind::Monster(m)) => {
                        let Some(follow_id) = m.base.follow_target else {
                            return MonsterIdleWalkOutcome::FallthroughRoam;
                        };
                        (m.base.position, follow_id)
                    }
                    _ => return MonsterIdleWalkOutcome::Hold,
                };
                let target_pos = match self.creatures.get(follow_id) {
                    Some(k) => k.position(),
                    None => return MonsterIdleWalkOutcome::FallthroughRoam,
                };
                let dist = manhattan(pos, target_pos);
                if dist <= 1 {
                    return MonsterIdleWalkOutcome::FallthroughRoam;
                }
                if !self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| k.base().walk_queue.is_empty())
                {
                    return MonsterIdleWalkOutcome::Hold;
                }
                if monster_master_follow_wait_only_band(dist) {
                    if let Some(m) = self.creatures.monster(cid) {
                        tracing::trace!(
                            target: "chase",
                            event = "branch",
                            tick = self.chase_trace_tick(),
                            id = cid.data().as_ffi(),
                            name = m.base.name.as_str(),
                            branch = "master_follow_wait",
                            from_x = pos.x,
                            from_y = pos.y,
                            from_z = pos.z,
                            dest_x = target_pos.x,
                            dest_y = target_pos.y,
                            dest_z = target_pos.z,
                            must = false,
                            max = 0,
                        );
                    }
                    return MonsterIdleWalkOutcome::QueuedWait;
                }
                let repath_reason = if self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| k.base().force_update_follow_path)
                {
                    Some("force_update")
                } else if self
                    .creatures
                    .get(cid)
                    .is_some_and(|k| !k.base().has_follow_path)
                {
                    Some("idle_drain")
                } else {
                    Some("off_band")
                };
                match self.monster_idle_master_follow(cid, repath_reason) {
                    MonsterIdleChaseRepathOutcome::PathQueued => {
                        let via = repath_reason.unwrap_or("idle_drain");
                        if monster_master_follow_wait_before_go(dist) {
                            MonsterIdleWalkOutcome::QueuedWaitThenGo { via }
                        } else {
                            MonsterIdleWalkOutcome::QueuedGo {
                                via,
                                wait_after: false,
                            }
                        }
                    }
                    MonsterIdleChaseRepathOutcome::AtGoal => MonsterIdleWalkOutcome::Hold,
                    MonsterIdleChaseRepathOutcome::Noway => MonsterIdleWalkOutcome::Noway,
                }
            }
            MonsterIdleWalkBranch::MeleeChase | MonsterIdleWalkBranch::DistChase => {
                let (needs_repath, repath_reason) = self.monster_idle_chase_needs_repath(cid);
                if !needs_repath {
                    return MonsterIdleWalkOutcome::Hold;
                }
                let branch_name = if branch == MonsterIdleWalkBranch::MeleeChase {
                    "melee_chase"
                } else {
                    "dist_chase"
                };
                let cheb = self
                    .creatures
                    .get(cid)
                    .and_then(|k| {
                        let follow_id = k.base().follow_target?;
                        let target_pos = self.creatures.get(follow_id)?.position();
                        Some(chebyshev(k.position(), target_pos))
                    })
                    .unwrap_or(0);
                let is_melee_chase = branch == MonsterIdleWalkBranch::MeleeChase;
                let is_dist_chase = branch == MonsterIdleWalkBranch::DistChase;
                let target_distance = self.creatures.get(cid).map_or(1, |k| match k {
                    CreatureKind::Monster(m) => {
                        self.monster_effective_target_distance(m.target_distance)
                    }
                    CreatureKind::Player(_) | CreatureKind::Npc(_) => 1,
                });
                let (max_steps, must_reach) = monster_idle_chase_step_budget(
                    is_melee_chase,
                    is_dist_chase,
                    cheb,
                    target_distance,
                );
                if let Some(target_pos) = self
                    .creatures
                    .get(cid)
                    .and_then(|k| k.base().follow_target)
                    .and_then(|tid| self.creatures.get(tid).map(|t| t.position()))
                {
                    self.monster_idle_log_walk_branch(
                        cid,
                        branch_name,
                        target_pos,
                        must_reach,
                        max_steps as i32,
                        repath_reason,
                    );
                }
                match self.monster_idle_chase_repath(cid, repath_reason, max_steps, must_reach) {
                    MonsterIdleChaseRepathOutcome::PathQueued => MonsterIdleWalkOutcome::QueuedGo {
                        via: repath_reason.unwrap_or("idle_drain"),
                        wait_after: false,
                    },
                    MonsterIdleChaseRepathOutcome::AtGoal => MonsterIdleWalkOutcome::Hold,
                    MonsterIdleChaseRepathOutcome::Noway => MonsterIdleWalkOutcome::Noway,
                }
            }
            MonsterIdleWalkBranch::MeleeDance => {
                if self.monster_idle_dance_step(cid) && !self.monster_idle_caught(cid) {
                    let queued = self
                        .creatures
                        .get(cid)
                        .is_some_and(|k| !k.base().walk_queue.is_empty());
                    if queued {
                        MonsterIdleWalkOutcome::QueuedGo {
                            via: "idle_dance",
                            wait_after: false,
                        }
                    } else {
                        // C++ `rand()%5` hold — branch may log but no `ToDoGo` (`crnonpl.cc:2814`).
                        MonsterIdleWalkOutcome::Hold
                    }
                } else {
                    MonsterIdleWalkOutcome::Hold
                }
            }
            MonsterIdleWalkBranch::DistDance => {
                let stepped = self.monster_idle_dance_step(cid);
                if self.monster_idle_caught(cid) {
                    return MonsterIdleWalkOutcome::Hold;
                }
                if stepped
                    && self
                        .creatures
                        .get(cid)
                        .is_some_and(|k| !k.base().walk_queue.is_empty())
                {
                    MonsterIdleWalkOutcome::QueuedGo {
                        via: "idle_dance",
                        wait_after: true,
                    }
                } else {
                    // Hold (`rand()%5` case 4) stays on the tile. `ToDoWait(1000)` still
                    // runs (`crnonpl.cc:2872`); no empty `ToDoGo`.
                    MonsterIdleWalkOutcome::QueuedWait
                }
            }
            MonsterIdleWalkBranch::Roam => {
                let pos = self
                    .creatures
                    .get(cid)
                    .map_or_else(|| Position::new(0, 0, 7), |k| k.position());
                self.monster_idle_log_walk_branch(cid, "roam", pos, false, 1, None);
                if self.monster_idle_roam_step(cid) {
                    MonsterIdleWalkOutcome::QueuedGo {
                        via: "roam",
                        wait_after: true,
                    }
                } else {
                    MonsterIdleWalkOutcome::Hold
                }
            }
            MonsterIdleWalkBranch::Hold => MonsterIdleWalkOutcome::Hold,
        }
    }

    /// Fill walk queue from reference-ordered idle arms, then enqueue `Go` + heap arm.
    ///
    /// C++ walking section — `crnonpl.cc:2676`.
    pub(super) fn monster_idle_prepare_and_enqueue_go(&mut self, cid: CreatureId) {
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().todo.catch_break = false;
        }
        if self.monster_idle_maybe_enter_attacking(cid) {
            self.monster_idle_noway_clear_and_roam(cid);
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().todo.catch_break = true;
            }
            return;
        }
        self.monster_idle_set_combat_chase_mode(cid);
        let branch = self.monster_idle_classify_walk_branch(cid);
        let mut outcome = self.monster_idle_execute_walk_branch(cid, branch);
        // NOWAY and flee-fail leave the combat-walk `else` via the catch / roam tail
        // (`crnonpl.cc:2894`). That tail has its own wait; do not add `:2886` on top.
        let mut stayed_on_combat_arm = true;

        if matches!(outcome, MonsterIdleWalkOutcome::Noway) {
            stayed_on_combat_arm = false;
            self.monster_on_chase_noway(cid);
            outcome = self.monster_idle_execute_walk_branch(cid, MonsterIdleWalkBranch::Roam);
        }

        if matches!(
            (branch, &outcome),
            (MonsterIdleWalkBranch::Flee, MonsterIdleWalkOutcome::Hold)
                | (_, MonsterIdleWalkOutcome::FallthroughRoam)
        ) {
            stayed_on_combat_arm = false;
            outcome = self.monster_idle_execute_walk_branch(cid, MonsterIdleWalkBranch::Roam);
        }

        // C++ logs `combat_state` after PANIC melee-dance promotion (`crnonpl.cc:2830`).
        self.monster_idle_emit_combat_state(cid);

        // 7.72 runs one `ToDoStart` at the end of the arm (`crnonpl.cc:1895`); the queue
        // helpers below already start it, so the non-attacking wait must not start it again.
        let started = !matches!(
            outcome,
            MonsterIdleWalkOutcome::Hold
                | MonsterIdleWalkOutcome::FallthroughRoam
                | MonsterIdleWalkOutcome::Noway
        );
        match outcome {
            MonsterIdleWalkOutcome::QueuedGo { via, wait_after } => {
                self.idle_enqueue_paced_go(
                    cid,
                    true,
                    Some(via),
                    wait_after.then_some(MONSTER_IDLE_WAIT_MS),
                );
            }
            MonsterIdleWalkOutcome::QueuedWaitThenGo { via } => {
                self.idle_enqueue_wait_then_paced_go(cid, MONSTER_IDLE_WAIT_MS, Some(via));
            }
            MonsterIdleWalkOutcome::QueuedWait => {
                self.idle_enqueue_wait_and_start(cid, MONSTER_IDLE_WAIT_MS);
            }
            MonsterIdleWalkOutcome::Hold => {
                // 772 idle drain owns dance pacing — no TFS `getNextStep` poll (X5).
                // Phase 3: 1098 `getNextStep` dance poll deleted — both eras use idle drain.
            }
            MonsterIdleWalkOutcome::FallthroughRoam | MonsterIdleWalkOutcome::Noway => {}
        }

        if stayed_on_combat_arm {
            // `crnonpl.cc:2886` — after melee/dist arms, a non-attacking monster waits
            // another second. Distance standoff already waited once inside the arm.
            self.monster_idle_enqueue_non_attacking_wait(cid, branch, started);
        }
    }

    /// True when an `EXHAUSTED` catch re-armed the list during this idle pass.
    pub(super) fn monster_idle_caught(&self, cid: CreatureId) -> bool {
        self.creatures
            .get(cid)
            .is_some_and(|k| k.base().todo.catch_break)
    }

    /// Extra `ToDoWait(1000)` when fist skill did not promote to attacking (`crnonpl.cc:2886`).
    fn monster_idle_enqueue_non_attacking_wait(
        &mut self,
        cid: CreatureId,
        branch: MonsterIdleWalkBranch,
        started: bool,
    ) {
        let combat_walk = matches!(
            branch,
            MonsterIdleWalkBranch::MeleeChase
                | MonsterIdleWalkBranch::MeleeDance
                | MonsterIdleWalkBranch::DistFlee
                | MonsterIdleWalkBranch::DistChase
                | MonsterIdleWalkBranch::DistDance
        );
        if !combat_walk {
            return;
        }
        let attacking = self.creatures.get(cid).is_some_and(|k| {
            matches!(
                k,
                CreatureKind::Monster(m)
                    if matches!(m.state, MonsterState::Attacking | MonsterState::Panic)
            )
        });
        if attacking {
            return;
        }
        if started {
            self.enqueue_creature_wait(cid, MONSTER_IDLE_WAIT_MS);
        } else {
            self.idle_enqueue_wait_and_start(cid, MONSTER_IDLE_WAIT_MS);
        }
    }
}
