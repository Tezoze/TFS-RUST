//! 772 drain-triggered idle AI — `IdleStimulus` on ToDo queue drain.
//!
//! - `TCreature::IdleStimulus` — virtual dispatch after `Execute` drains the action list.
//! - `TMonster::IdleStimulus` — `crnonpl.cc:2345`.
//!
//! Every client version runs monsters, NPCs and players on this engine.
//!
//! Submodules: [`damage`] (damage and `DamageStimulus`), [`monster_spell`] (spell casting),
//! [`combat_chase`] (attack, chase and walk arms), [`todo_execute`] (`TCreature::Execute`).

mod combat_chase;
mod damage;
mod monster_spell;
mod todo_execute;

use slotmap::Key;
use tfs_rust_common::enums::ZoneType;

use crate::creature::todo::{MONSTER_IDLE_WAIT_MS, trace_creature_todo};
use crate::creature::{CreatureKind, MonsterState};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::monster::ai::{chebyshev, monsterhome_in_range};
use crate::player::combat::AttackOrigin;
use crate::player_flags::{PLAYER_FLAG_IGNORED_BY_MONSTERS, flags_for_group, has_player_flag};

/// 7.72 `TALK_ANIMAL_LOW` (`enums.hh:667`): monster speech, written raw on the wire.
pub(crate) const TALKTYPE_MONSTER_SAY: u8 = 0x10;
/// 7.72 `TALK_ANIMAL_LOUD` (`enums.hh:668`): monster yell.
pub(crate) const TALKTYPE_MONSTER_YELL: u8 = 0x11;

/// C++ `TMonster::IdleStimulus` walking arms — `crnonpl.cc:2676`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MonsterIdleWalkBranch {
    /// `crnonpl.cc:2678` — `IsFleeing` + `SearchFlightField`.
    Flee,
    /// `crnonpl.cc:2686` — summon following master.
    MasterFollow,
    /// `crnonpl.cc:2732` — melee `ToDoGo` toward target.
    MeleeChase,
    /// `crnonpl.cc:2751` — adjacent cardinal sidestep.
    MeleeDance,
    /// `crnonpl.cc:2762` — too close for keep-distance band.
    DistFlee,
    /// `crnonpl.cc:2769` — approach keep-distance band.
    DistChase,
    /// `crnonpl.cc:2787` — lateral at keep-distance.
    DistDance,
    /// `crnonpl.cc:2850` — random roam when no target.
    Roam,
    /// At band / no movement this idle tick.
    Hold,
}

/// Result of executing one idle walk arm.
enum MonsterIdleWalkOutcome {
    QueuedGo {
        via: &'static str,
        wait_after: bool,
    },
    /// `ToDoWait` then `ToDoGo` — master follow Manhattan 3 (`crnonpl.cc:2769-2773`).
    QueuedWaitThenGo {
        via: &'static str,
    },
    QueuedWait,
    /// No walk arm matched — fall through to roam tail (`crnonpl.cc:2902`).
    FallthroughRoam,
    Noway,
    Hold,
}

/// Which todo action ran — drives post-execute chaining.
#[derive(Debug)]
pub(crate) enum TodoExecuteKind {
    Go,
    Wait,
    Attack,
    DistanceAttack,
    AttackDeferred,
    /// F8 S3 — generic `CalculateDelay` gate deferral (e.g. two-object `Use` waiting on
    /// `EarliestMultiuseTime`). The wakeup was already armed by `todo_start_from_action`
    /// in the gate check, so the post-execute handler is a no-op — mirrors C++ `Execute`'s
    /// "Delay > 0 → schedule + break" (`cract.cc:795-801`).
    Deferred,
}

/// Driver for C++ `TCreature::Execute`'s `while (true)` loop (`cract.cc:783-898`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TodoExecuteLoopControl {
    /// Zero-delay queue tail — continue same wakeup.
    Continue,
    /// Delay armed, idle ran, stop requested, or queue empty — exit loop.
    Break,
}

impl GameWorld {
    /// 772 `TCreature::IdleStimulus` — dispatch on creature kind.
    ///
    /// Phase 1 walk-engine unification: widened to dispatch **players** to
    /// [`player_idle_stimulus`] (`crplayer.cc:388-405`) in addition to monsters
    /// (`crnonpl.cc:2386`). NPC-6: NPCs dispatch to [`GameWorld::npc_idle_stimulus`]
    /// (`crnonpl.cc:1718`).
    /// Phase 3: monsters run on the ToDo/IdleStimulus engine for **both** eras.
    /// Phase 4: players also run on the ToDo/IdleStimulus engine for both eras (1098
    /// player logic deleted). Phase 6 collapsed `beat_driven_loop` — both eras
    /// unconditionally use the beat-driven ToDo engine.
    pub(crate) fn idle_stimulus(&mut self, cid: CreatureId) {
        if !self.creatures.contains_key(cid) {
            return;
        }
        if self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().todo.locked || k.base().logging_out)
        {
            return;
        }
        match self.creatures.get(cid) {
            Some(CreatureKind::Monster(_)) => {
                trace_creature_todo(self, cid, "idle_stimulus_enter");
                self.monster_idle_stimulus(cid);
                trace_creature_todo(self, cid, "idle_stimulus_exit");
            }
            Some(CreatureKind::Player(_)) => {
                trace_creature_todo(self, cid, "idle_stimulus_enter");
                self.player_idle_stimulus(cid);
                trace_creature_todo(self, cid, "idle_stimulus_exit");
            }
            Some(CreatureKind::Npc(_)) => {
                trace_creature_todo(self, cid, "idle_stimulus_enter");
                let mut sink = crate::npc::DialogueTrace::default();
                self.npc_idle_stimulus(cid, &mut sink);
                trace_creature_todo(self, cid, "idle_stimulus_exit");
            }
            _ => {}
        }
    }

    /// 772 `TPlayer::IdleStimulus` — `crplayer.cc:388-405`.
    ///
    /// Player idle handles **only** `Combat.AttackDest`: `ToDoAttack` → `ToDoStart`. The thrown
    /// `RESULT` → `ToDoClear` + `SendResult` (unless `NOERROR`/`NOWAY`) + `ToDoWait(1000)` +
    /// `ToDoStart` path is handled in [`Self::player_execute_attack`] (the `TDAttack` execute
    /// arm + `CanToDoAttack` chase, Phase 1.4). There is **no** separate follow re-path — follow
    /// lives in Combat (`CanToDoAttack`).
    ///
    /// With no attack target the player simply goes idle — the ToDo queue is empty and no
    /// wakeup is armed. This is the key fix for audit P2/P6: players no longer re-arm via the
    /// old `walk_queue` + `add_event_walk` path.
    fn player_idle_stimulus(&mut self, cid: CreatureId) {
        let has_attack_target = self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().attack_target.is_some());
        if !has_attack_target {
            // No attack target → idle drain complete, no re-arm (`crplayer.cc:388-405`).
            return;
        }
        // `Combat.AttackDest` is set → `ToDoAttack(); ToDoStart();` (`crplayer.cc:392-395`).
        // The thrown `RESULT` catch lives in `player_execute_attack` (the `TDAttack` execute arm).
        self.player_to_do_attack_start(cid, AttackOrigin::Idle);
    }

    /// Request idle when the action queue is drained — sync or deferred to next wakeup.
    ///
    /// Phase 1: widened from monster-only to all creatures on the unified ToDo path
    /// (players + monsters) via [`creature_uses_todo_execute`](Self::creature_uses_todo_execute).
    /// Phase 3: monsters use the ToDo path for both eras; `creature_uses_todo_execute`
    /// returns true for monsters unconditionally.
    pub(crate) fn request_idle_stimulus(&mut self, cid: CreatureId) {
        if !self.creature_uses_todo_execute(cid) {
            return;
        }
        // `TMonster::IdleStimulus` returns at once when `IsLoggingOut()`, with nothing queued:
        // a monster on its way out has no more turns.
        if self
            .creatures
            .monster(cid)
            .is_some_and(|m| m.base.logging_out)
        {
            return;
        }
        if !self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().walk_timer_idle())
        {
            return;
        }
        if !self.creature_todo_queue_empty(cid) {
            return;
        }
        // A pass already on the stack must finish its walk section. `setFollowCreature`
        // yields from inside that pass; a same-millisecond drain after the pass returns
        // still runs (`cract.cc` idle on every empty list).
        if self
            .creatures
            .get(cid)
            .is_some_and(|k| matches!(k, CreatureKind::Monster(m) if m.in_idle_stimulus))
        {
            return;
        }
        if self
            .creatures
            .get(cid)
            .is_some_and(|k| k.base().todo.has_wait())
        {
            return;
        }
        // C++ `ToDoYield` — schedule `ToDoWait(0)` + `ToDoStart`; `IdleStimulus` runs when
        // the todo list drains on wakeup, not inline from appear/move stimuli (`cract.cc:1001`).
        trace_creature_todo(self, cid, "request_idle_stimulus");
        self.creature_todo_yield(cid);
    }

    /// 772 `Execute` catch `EXHAUSTED` recovery (`cract.cc:870-877`):
    /// `ToDoClear() + ToDoWait(1000) + ToDoStart()`. The `Execute` catch does NOT clear `Target`
    /// itself — it relies on the throw site:
    /// - player-tile (`crnonpl.cc:2236-2238`): `Target = 0` before `throw EXHAUSTED`
    /// - kick-kill (`crnonpl.cc:2241-2242`): `KickCreature` returned false → `throw EXHAUSTED`
    ///   (Target NOT cleared)
    ///
    /// `clear_target` mirrors this distinction. The previous implementation unconditionally
    /// cleared the target, citing the `IdleStimulus` catch (`crnonpl.cc:2890-2898`) — wrong catch
    /// block (audit F3).
    pub(crate) fn monster_exhausted_wait(&mut self, cid: CreatureId, clear_target: bool) {
        if let Some(k) = self.creatures.get_mut(cid) {
            let base = k.base_mut();
            if clear_target {
                base.follow_target = None; // player-tile only (`crnonpl.cc:2237`)
            }
            base.walk_queue.clear();
            base.walk_destinations.clear();
            base.has_follow_path = false;
            base.force_update_follow_path = true;
            base.todo.queue.clear();
            base.todo.locked = false;
        }
        trace_creature_todo(self, cid, "monster_exhausted_wait");
        self.idle_enqueue_wait_and_start(cid, MONSTER_IDLE_WAIT_MS);
        if let Some(k) = self.creatures.get_mut(cid) {
            k.base_mut().todo.catch_break = true;
        }
    }

    fn monster_state_trace_str(state: MonsterState) -> &'static str {
        match state {
            MonsterState::Sleeping => "sleeping",
            MonsterState::Idle => "idle",
            MonsterState::UnderAttack => "under_attack",
            MonsterState::Attacking => "attacking",
            MonsterState::Panic => "panic",
        }
    }

    /// Gamemaster, community manager, and god (`ignoredbymonsters`).
    ///
    /// Corpus `CreatureMoveStimulus` (`crnonpl.cc:2966-2982`) wakes for every player.
    /// These players are excluded so a staff walk does not pull a sleeper into idle.
    fn player_ignored_by_monsters(&self, id: CreatureId) -> bool {
        match self.creatures.get(id) {
            Some(CreatureKind::Player(p)) => {
                let flags = flags_for_group(&self.groups, p.group_id);
                has_player_flag(flags, PLAYER_FLAG_IGNORED_BY_MONSTERS)
            }
            _ => false,
        }
    }

    /// Whether a player on floor `player_z` keeps a monster on `monster_z` awake: 7.72
    /// `Target->CanSeeFloor(this->posz)` (`crnonpl.cc:2504`), in 7.4 only on the same floor.
    fn floor_keeps_monster_awake(&self, player_z: u8, monster_z: u8) -> bool {
        if self.mechanics.profile.monsters_wake_on_own_floor_only {
            player_z == monster_z
        } else {
            crate::visibility::can_see_floor(player_z, monster_z)
        }
    }

    /// 7.4: a wild monster takes no notice of a creature on another floor
    /// (`MechanicsProfile::monsters_wake_on_own_floor_only`).
    pub(crate) fn monster_ignores_other_floor(
        &self,
        monster_id: CreatureId,
        other_id: CreatureId,
    ) -> bool {
        self.mechanics.profile.monsters_wake_on_own_floor_only
            && self
                .creatures
                .monster(monster_id)
                .zip(self.creatures.get(other_id))
                .is_some_and(|(m, other)| {
                    !m.base.is_summon() && m.base.position.z != other.position().z
                })
    }

    /// C++ `TMonster::CreatureMoveStimulus` sleep wake — `crnonpl.cc:2943-2982`.
    /// Phase 3: runs for both eras (772 monster AI is the single system).
    pub(crate) fn monster_sleep_wake_on_creature_move(
        &mut self,
        monster_id: CreatureId,
        moved_id: CreatureId,
    ) {
        let sleeping = self.creatures.get(monster_id).is_some_and(
            |k| matches!(k, CreatureKind::Monster(m) if m.state == MonsterState::Sleeping),
        );
        if !sleeping {
            return;
        }
        if self.monster_sleeps_until_damage(monster_id) {
            return;
        }
        if moved_id == monster_id {
            if let Some(m) = self.creatures.monster_mut(monster_id) {
                m.state = MonsterState::Idle;
                m.is_idle = false;
            }
            self.creature_todo_yield(monster_id);
            return;
        }
        // C++ wake gate (`crnonpl.cc:2969-2975`): NPC → no; Monster → only if
        // `IsPlayerControlled()` (master is a PLAYER, `crnonpl.cc:3139-3146`);
        // Player → yes. Wild monsters and NPC-owned summons do NOT wake sleepers.
        // `is_summon()` alone is too broad (any master) — require a player master.
        let should_wake = match self.creatures.get(moved_id) {
            None => false,
            Some(CreatureKind::Npc(_)) => false,
            Some(CreatureKind::Player(_)) => true,
            Some(CreatureKind::Monster(m)) => m
                .base
                .master
                .is_some_and(|mid| self.creatures.player(mid).is_some()),
        };
        if !should_wake || self.player_ignored_by_monsters(moved_id) {
            return;
        }
        // 7.4: a step on another floor wakes nothing. 7.72 wakes every spectator, and
        // `IdleStimulus` puts it back to sleep if the floor does not count.
        if self.monster_ignores_other_floor(monster_id, moved_id) {
            return;
        }
        if let Some(m) = self.creatures.monster_mut(monster_id) {
            m.state = MonsterState::Idle;
            m.is_idle = false;
        }
        self.creature_todo_yield(monster_id);
    }

    /// Roll 772 `Strategy[]` bucket — `crnonpl.cc:2424` (last bucket is random).
    fn monster_idle_roll_strategy_from_roll(
        nearest: u8,
        health: u8,
        damage: u8,
        mut roll: i32,
    ) -> u8 {
        let thresholds = [nearest, health, damage];
        for (idx, &threshold) in thresholds.iter().enumerate() {
            if roll < i32::from(threshold) {
                return idx as u8;
            }
            roll -= i32::from(threshold);
        }
        3
    }

    /// 772 `LifeEndRound` expired — `crnonpl.cc:2352-2356`.
    /// `None` ≡ C++ `LifeEndRound == 0` (no timed despawn).
    fn monster_idle_life_end_expired(&self, cid: CreatureId) -> bool {
        let Some(m) = self.creatures.monster(cid) else {
            return false;
        };
        m.life_end_round
            .is_some_and(|end| end != 0 && end <= self.clock.round_nr)
    }

    /// 772 `!MonsterhomeInRange` for wild monsters — `crnonpl.cc:2407-2415`.
    /// Summons skip this (`Master != 0` else-arm). `home_radius <= 0` ≡ `Home == 0` → in range.
    fn monster_idle_outside_monsterhome(&self, cid: CreatureId) -> bool {
        let Some(m) = self.creatures.monster(cid) else {
            return false;
        };
        if m.base.is_summon() {
            return false;
        }
        !monsterhome_in_range(m.base.position, m.spawn_position, m.home_radius)
    }

    /// C++ target validity + `LoseTarget` — `crnonpl.cc:2368-2384`.
    /// 772 summon despawn / re-bind block — `crnonpl.cc:2359–2405`.
    ///
    /// Runs at the top of `IdleStimulus` for summons (`Master != 0`). Despawns when the master is
    /// gone, on a different floor (non-player master), or beyond 30 tiles / `|Δz| > 1`. Otherwise
    /// re-binds the summon's target: `Master->Combat.Following ? Target=0 : Target=Master->AttackDest`,
    /// falling back to `Target=Master` when that clears or points at self.
    ///
    /// Returns `true` when the summon was despawned (caller must early-return — the creature is gone).
    fn monster_idle_summon_lifecycle(&mut self, cid: CreatureId) -> bool {
        let (master_id, persisted_master_is_player, summon_pos) = match self.creatures.get(cid) {
            Some(k) => match k.base().master {
                Some(m) => (m, k.base().master_is_player, k.position()),
                None => return false, // Not a summon — skip the block.
            },
            None => return false,
        };

        let master_present = self.creatures.contains_key(master_id);
        // C++ `IsCreaturePlayer(Master)` is the ID range (`crmain.cc:974`) and still
        // works after `GetCreature` returns NULL. SlotMap cannot recover type, so
        // fall back to the flag captured at bind.
        let master_is_player = match self.creatures.get(master_id) {
            Some(CreatureKind::Player(_)) => true,
            Some(_) => false,
            None => persisted_master_is_player,
        };
        let should_despawn = if !master_present {
            // C++ `Master == NULL` → despawn (`crnonpl.cc:2363`).
            tracing::debug!(
                ?cid,
                ?master_id,
                master_is_player,
                "summon despawn: master gone"
            );
            true
        } else {
            let master_pos = self
                .creatures
                .get(master_id)
                .map_or(summon_pos, |k| k.position());
            // C++ non-player master on a different floor → despawn (`crnonpl.cc:2373`).
            if !master_is_player && master_pos.z != summon_pos.z {
                tracing::debug!(
                    ?cid,
                    ?master_id,
                    "summon despawn: monster master on different floor"
                );
                true
            } else if master_is_player
                && self
                    .creatures
                    .get(master_id)
                    .is_some_and(|k| k.base().summoned_creatures == 0)
            {
                // C++ player master present with `SummonedCreatures == 0` — relog
                // (`crnonpl.cc:2370`). The new creature still resolves; its counter
                // was constructed at 0 (`crmain.cc:188`).
                tracing::debug!(
                    ?cid,
                    ?master_id,
                    "summon despawn: player master summon count is zero"
                );
                true
            } else {
                // C++ `|Δz| > 1 || |Δx| > 30 || |Δy| > 30` → despawn (`crnonpl.cc:2376`).
                let dz = (i32::from(master_pos.z) - i32::from(summon_pos.z)).unsigned_abs();
                let dx = (i32::from(master_pos.x) - i32::from(summon_pos.x)).unsigned_abs();
                let dy = (i32::from(master_pos.y) - i32::from(summon_pos.y)).unsigned_abs();
                if dz > 1 || dx > 30 || dy > 30 {
                    tracing::debug!(
                        ?cid,
                        ?master_id,
                        dz,
                        dx,
                        dy,
                        "summon despawn: too far from master"
                    );
                    true
                } else {
                    false
                }
            }
        };

        if should_despawn {
            // C++ `MasterIsPlayer` → `StartLogout(true, true)` else `Kill()`
            // (`crnonpl.cc:2387-2391`). Player vs monster is the ID range, not
            // whether the master pointer is still live.
            if master_is_player {
                self.start_logout_despawn(cid);
            } else {
                self.kill_for_despawn(cid);
            }
            return true;
        }

        // Re-bind — `crnonpl.cc:2397–2405`.
        //
        // `Combat.Following` is the player follow-mode flag (`SetAttackDest(…, Follow=true)`),
        // NOT "has a chase `follow_target`". Monsters always set `follow_target` while
        // attacking — treating that as Following made summons Target=0 → fall back to Master
        // (giant spider) instead of AttackDest (the player).
        //
        // Player mapping: follow packet sets `follow_target`; attack packet clears it
        // (`player_set_attack_dest`). Monster masters: Following is always false.
        let (master_following, master_attack_dest) = match self.creatures.get(master_id) {
            Some(CreatureKind::Player(p)) => (p.base.follow_target.is_some(), p.base.attack_target),
            Some(k) => (false, k.base().attack_target),
            None => (false, None),
        };

        let new_target = if master_following {
            None // `Target = 0`
        } else {
            master_attack_dest // `Target = Master->Combat.AttackDest`
        };
        // C++ `if (Target == 0 || Target == self) Target = Master` (`crnonpl.cc:2403`).
        let new_target = match new_target {
            Some(t) if t != cid => Some(t),
            _ => Some(master_id),
        };

        // Apply via the existing target helpers so follow/attack stay aligned. The later
        // `monster_think_summon_stub` pass refines the follow target; this block sets the
        // authoritative attack-dest per C++.
        if new_target.is_some_and(|t| !self.creatures.contains_key(t)) {
            // `AttackDest` still names a creature that is gone: `Target` becomes 0 a few lines
            // on (`GetCreature(Target) == NULL`), not the master.
            let _ = self.monster_set_follow_creature(cid, None);
        } else if let Some(target_id) = new_target {
            // 772 assigns `Target` only here (`crnonpl.cc:2397-2404`). `Combat.AttackDest` is
            // set in the walk prelude via `SetAttackDest` (`:2784`) — do not write
            // `attack_target` or fire AttackStimulus here.
            let _ = self.monster_set_follow_creature(cid, Some(target_id));
        } else {
            let _ = self.monster_set_follow_creature(cid, None);
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().attack_target = None;
            }
        }

        false
    }

    fn monster_idle_lose_existing_target(&mut self, cid: CreatureId) {
        let target_id = self.creatures.get(cid).and_then(|k| k.base().follow_target);
        let Some(target_id) = target_id else {
            return;
        };
        if self.monster_idle_should_lose_target(cid, target_id) {
            // 772 only clears `Target` (`crnonpl.cc:2433`) — not `Combat.AttackDest`.
            if let Some(k) = self.creatures.get_mut(cid) {
                k.base_mut().follow_target = None;
            }
        }
    }

    fn monster_idle_should_lose_target(&self, cid: CreatureId, target_id: CreatureId) -> bool {
        let Some(m) = self.creatures.monster(cid) else {
            return true;
        };
        let lost = self.monster_idle_target_out_of_reach(m, target_id);
        // C++ `|| (Master==0 && random(0,99) < LoseTarget)`. The original binary draws the roll
        // whenever `Master == 0`, even when a check above already dropped the target and even
        // at LoseTarget=0 (bin/game `TMonster::IdleStimulus`; fusion32 short-circuits it).
        if m.base.master.is_none() {
            let _trace = crate::sim_glibc_rand::sim_rng_trace_site("idle_lose_target");
            let roll = self.parity_random(0, 99);
            if roll < i32::from(m.lose_target_percent) {
                return true;
            }
        }
        lost
    }

    /// The range, field and invisibility checks of the `IdleStimulus` lose-target test
    /// (`crnonpl.cc:2440-2450`), without the random roll.
    fn monster_idle_target_out_of_reach(
        &self,
        m: &crate::creature::Monster,
        target_id: CreatureId,
    ) -> bool {
        let Some(target) = self.creatures.get(target_id) else {
            return true;
        };
        let pos = m.base.position;
        let tp = target.position();
        if tp.z != pos.z {
            return true;
        }
        if (i32::from(pos.x) - i32::from(tp.x)).unsigned_abs() > 10
            || (i32::from(pos.y) - i32::from(tp.y)).unsigned_abs() > 10
        {
            return true;
        }
        if let Some(tile) = self.map.get_tile(tp) {
            // C++ `crnonpl.cc:2426` `IsProtectionZone(Target->posx, …)`.
            if tile.body().zone == ZoneType::Protection {
                return true;
            }
            // C++ `crnonpl.cc:2427` `IsHouse(Target->posx, Target->posy, Target->posz)`
            // (AI#25). House tiles are a hard lose-target — monsters don't chase into houses.
            if matches!(tile, crate::tile::Tile::House(_)) {
                return true;
            }
        }
        // C++ `crnonpl.cc:2429` `(Target->IsInvisible() && !RaceData[this->Race].SeeInvisible)`
        // (AI#25). Monsters without `SeeInvisible` lose invisible targets.
        target.base().is_invisible() && !m.see_invisible
    }

    /// C++ `TFindCreatures` + `Strategy[]` target pick — `crnonpl.cc:2420-2516`.
    ///
    /// Z floors whose occupants can `CanSeeFloor` the monster (`cr.hh:576`).
    ///
    /// Surface viewers (`z≤7`) see 0..=7; a viewer on 8–9 can still see floor 7
    /// (`abs(Δz)≤2`). Reuse the multifloor spectator span (floor 6 → 0..=8, 7 → 0..=9).
    fn idle_acquire_search_z_range(monster_z: u8) -> std::ops::RangeInclusive<u8> {
        Self::spectator_z_range(monster_z, true)
    }

    /// Returns `true` when idle should stop (monster entered sleep).
    ///
    /// C++ `IdleStimulus` targeting block — `crnonpl.cc:2470-2557`.
    fn monster_idle_acquire_target(&mut self, cid: CreatureId) -> bool {
        let snapshot = self.creatures.get(cid).and_then(|k| {
            let CreatureKind::Monster(m) = k else {
                return None;
            };
            let mastered = m.base.master.is_some();
            Some((
                m.base.position,
                m.base.follow_target,
                m.state,
                m.strategy_nearest,
                m.strategy_health,
                m.strategy_damage,
                m.see_invisible,
                mastered,
            ))
        });
        let Some((
            pos,
            existing_follow,
            _state,
            strat_near,
            strat_hp,
            strat_dmg,
            see_invisible,
            mastered,
        )) = snapshot
        else {
            return false;
        };

        let has_target = existing_follow.is_some();
        if has_target {
            return false;
        }

        // C++ searches only when `Master == 0` (`crnonpl.cc:2473`). Summons keep
        // `ShouldSleep == true` and take `ToDoWait(1000)` when Target is empty (`:2552`).
        if mastered {
            let state = self.creatures.get(cid).and_then(|k| match k {
                CreatureKind::Monster(m) => Some(m.state),
                CreatureKind::Player(_) | CreatureKind::Npc(_) => None,
            });
            if !matches!(state, Some(MonsterState::UnderAttack | MonsterState::Panic)) {
                self.idle_enqueue_wait_and_start(cid, MONSTER_IDLE_WAIT_MS);
                return true;
            }
            // Hurt without a target: this one pass roams, the next one waits (`State = IDLE`).
            if let Some(m) = self.creatures.monster_mut(cid) {
                m.state = MonsterState::Idle;
            }
            return false;
        }

        let strategy =
            Self::monster_idle_roll_strategy_from_roll(strat_near, strat_hp, strat_dmg, {
                let _trace = crate::sim_glibc_rand::sim_rng_trace_site("idle_strategy");
                self.parity_random(0, 99)
            });
        let mut should_sleep = true;
        let mut best_param = i32::MIN;
        let mut best_id = None;
        let mut best_tie = 0i32;

        // C++ `TFindCreatures Search(12, 12, …, FIND_PLAYERS | FIND_MONSTERS)` — XY box;
        // sector lists span floors (`crmain.cc:101–144`). Filter Z below.
        // IDLE-3: 16×16 sector order + generation-marked dedup (no SlotMap-key sort).
        self.scratch.spectators.clear();
        let spectator_gen = self.bump_spectator_gen();
        let z_ok = Self::idle_acquire_search_z_range(pos.z);
        let mut sector_buf = std::mem::take(&mut self.scratch.sector_buf);
        sector_buf.clear();
        self.map
            .grid
            .collect_spectators_sector_order(pos.x, pos.y, pos.z, 12, 12, &mut sector_buf);
        for target_id in sector_buf.drain(..) {
            let Some(tp) = self.creatures.get(target_id).map(|k| k.position()) else {
                continue;
            };
            if !z_ok.contains(&tp.z) {
                continue;
            }
            // `TFindCreatures::getNext` skips creatures outside the exact search box
            // (`crmain.cc:134-136`); sectors only bound the walk. This box decides
            // `ShouldSleep` before the 10-tile targeting check.
            if (i32::from(tp.x) - i32::from(pos.x)).abs() > 12
                || (i32::from(tp.y) - i32::from(pos.y)).abs() > 12
            {
                continue;
            }
            if self.spectator_mark_new(target_id, spectator_gen) {
                self.scratch.spectators.push(target_id);
            }
        }
        self.scratch.sector_buf = sector_buf;
        self.obs
            .record_idle_candidates(self.scratch.spectators.len());

        for target_id in self.scratch.spectators.iter().copied() {
            if target_id == cid {
                continue;
            }
            let Some(target) = self.creatures.get(target_id) else {
                continue;
            };
            // C++ `crnonpl.cc:2500-2502`: skip unless `IsPlayerControlled()`
            // (`Master != 0 && Master->Type == PLAYER`, `crnonpl.cc:3139`). `is_summon()` is
            // any master — monster-owned summons must be skipped like wild monsters.
            if matches!(target, CreatureKind::Monster(m) if !m.base.master.is_some_and(|mid| {
                self.creatures.player(mid).is_some()
            })) {
                continue;
            }
            // FIND_PLAYERS | FIND_MONSTERS — NPCs are not in the search mask.
            if matches!(target, CreatureKind::Npc(_)) {
                continue;
            }
            let tp = target.position();
            // C++ `Target->CanSeeFloor(this->posz)` — `crnonpl.cc:2504`.
            if self.floor_keeps_monster_awake(tp.z, pos.z) {
                should_sleep = false;
            }

            // `ignoredbymonsters` players still keep the monster awake (above) but are never
            // targeted: the `CheckRight` skip follows the `ShouldSleep` clear (`crnonpl.cc:2504-2519`).
            if matches!(target, CreatureKind::Player(p) if {
                let flags = flags_for_group(&self.groups, p.group_id);
                has_player_flag(flags, PLAYER_FLAG_IGNORED_BY_MONSTERS)
            }) {
                continue;
            }

            // Targeting requires same Z + ≤10 axis box (`crnonpl.cc:2512-2518`).
            if tp.z != pos.z {
                continue;
            }
            let dx = (i32::from(tp.x) - i32::from(pos.x)).abs();
            let dy = (i32::from(tp.y) - i32::from(pos.y)).abs();
            if dx > 10 || dy > 10 {
                continue;
            }
            if let Some(tile) = self.map.get_tile(tp) {
                if tile.body().zone == ZoneType::Protection {
                    continue;
                }
                // C++ `IsHouse` — `crnonpl.cc:2516`.
                if matches!(tile, crate::tile::Tile::House(_)) {
                    continue;
                }
            }
            // C++ `crnonpl.cc:2514` `(Target->IsInvisible() && !RaceData[Race].SeeInvisible)`.
            if target.base().is_invisible() && !see_invisible {
                continue;
            }
            let param = match strategy {
                0 => -(dx + dy),
                1 => -target.base().health,
                2 => self
                    .creatures
                    .get(cid)
                    .map_or(0, |k| k.base().damage_map.damage_by(target_id) as i32),
                _ => 0,
            };
            let tie = self.parity_random(0, 99);
            if param > best_param || (param == best_param && tie > best_tie) {
                best_param = param;
                best_tie = tie;
                best_id = Some(target_id);
            }
        }

        if let Some(target_id) = best_id {
            self.monster_add_opponent(cid, target_id, true);
            // 7.72 sets `this->Target = TargetID` with no further check (`crnonpl.cc:2557`):
            // a player who just died is still on the map and is picked again. The TFS
            // `selectTarget` gate (`health > 0`) would refuse it.
            let _ = self.monster_set_follow_creature(cid, Some(target_id));
        }

        let state = self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Monster(m) => Some(m.state),
            CreatureKind::Player(_) | CreatureKind::Npc(_) => None,
        });
        let still_no_target = self
            .creatures
            .get(cid)
            .is_none_or(|k| k.base().follow_target.is_none());

        if should_sleep
            && still_no_target
            && !matches!(state, Some(MonsterState::UnderAttack | MonsterState::Panic))
        {
            // C++ wild: `State = SLEEPING; return;` — no `ToDoStart` (`crnonpl.cc:2550-2556`).
            if let Some(m) = self.creatures.monster_mut(cid) {
                m.state = MonsterState::Sleeping;
                m.is_idle = true;
                // `Target` is already 0. `Combat.AttackDest` stays, stale or not: a summon
                // reads it from its master (`crnonpl.c` `IdleStimulus`).
                m.base.todo.queue.clear();
                m.base.todo.locked = false;
                m.base.walk_queue.clear();
                m.base.walk_destinations.clear();
                m.base.next_wakeup = None;
            }
            return true;
        }

        if state == Some(MonsterState::Panic)
            && still_no_target
            && let Some(m) = self.creatures.monster_mut(cid)
        {
            m.state = MonsterState::Idle;
        }
        if state == Some(MonsterState::UnderAttack)
            && let Some(m) = self.creatures.monster_mut(cid)
        {
            m.state = MonsterState::Idle;
        }
        false
    }

    /// 772 `TMonster::IdleStimulus` — chase/repath/roam decisions (772 only).
    pub(crate) fn monster_idle_stimulus(&mut self, cid: CreatureId) {
        self.monster_idle_stimulus_inner(cid, false);
    }

    /// Close-chase restep after clearing a stale Go — walk/attack arms only.
    ///
    /// C++ `CreatureMoveStimulus` (`crmain.cc:920`) re-arms Wait+Attack; it does **not** re-run
    /// the CASTING block. Passing `skip_casting=true` avoids Destination/Victim `Rotate` mid-chase
    /// (run → face → run), which looked like flee turn-dancing on casters (e.g. giant spider).
    pub(crate) fn monster_idle_stimulus_after_creature_move(&mut self, cid: CreatureId) {
        self.monster_idle_stimulus_inner(cid, true);
    }

    /// C++ `TMonster::IdleStimulus` — `crnonpl.cc:2345`.
    ///
    /// When `skip_casting` is true the CASTING block was already executed on this
    /// todo drain pass (`TDAttack` distance tail — `cract.cc:764-767`).
    fn monster_idle_stimulus_inner(&mut self, cid: CreatureId, skip_casting: bool) {
        if !self.creatures.contains_key(cid) {
            return;
        }
        let reentered = self
            .creatures
            .get(cid)
            .is_some_and(|k| matches!(k, CreatureKind::Monster(m) if m.in_idle_stimulus));
        if reentered {
            return;
        }
        if let Some(m) = self.creatures.monster_mut(cid) {
            m.in_idle_stimulus = true;
        }
        self.monster_idle_stimulus_run(cid, skip_casting);
        if let Some(m) = self.creatures.monster_mut(cid) {
            m.in_idle_stimulus = false;
        }
    }

    fn monster_idle_stimulus_run(&mut self, cid: CreatureId, skip_casting: bool) {
        self.obs.record_idle_pass();
        if let Some(m) = self.creatures.monster(cid) {
            tracing::trace!(
                target: "chase",
                event = "idle_stimulus",
                tick = self.chase_trace_tick(),
                id = cid.data().as_ffi(),
                name = m.base.name.as_str(),
            );
        }
        if let Some(m) = self.creatures.monster_mut(cid) {
            // C++ logs `combat_state` each idle pass; harness compare is per-tick bucketed.
            m.last_combat_trace = None;
        }

        // C++ after LockToDo/LoggingOut + ChasePathLogIdleStimulus (`crnonpl.cc:2345`):
        // LifeEndRound → Master summon block → else MonsterhomeInRange → sleeping.
        if self.monster_idle_life_end_expired(cid) {
            self.start_logout_despawn(cid);
            return;
        }
        if self.monster_idle_summon_lifecycle(cid) {
            return;
        }
        if let Some(range) = self.mechanics.profile.overspawn_range {
            self.overspawn_if_away(cid, range);
        } else if self.monster_idle_outside_monsterhome(cid) {
            self.start_logout_despawn(cid);
            return;
        }

        let (is_idle, has_opponents, follow, fleeing, pos, sleeping) = {
            let Some(m) = self.creatures.monster(cid) else {
                return;
            };
            (
                m.is_idle,
                !m.opponent_ids.is_empty(),
                m.base.follow_target,
                m.is_fleeing(),
                m.base.position,
                m.state == MonsterState::Sleeping,
            )
        };

        if sleeping {
            if is_idle {
                return;
            }
            // Bridge: legacy/test paths may clear `is_idle` before promoting `state` off Sleeping.
            if let Some(m) = self.creatures.monster_mut(cid) {
                m.state = MonsterState::Idle;
            }
        }

        // Phase 3: 772 idle path runs unconditionally for both eras.
        self.monster_idle_lose_existing_target(cid);
        self.monster_idle_reset_combat_state(cid);
        self.monster_idle_try_talk(cid);
        if self.monster_idle_acquire_target(cid) {
            return;
        }
        if !skip_casting {
            self.monster_idle_try_casting(cid);
        }

        // Phase 3: 1098 synchronous target search / on_think_target / look update deleted —
        // both eras use the 772 idle `Strategy[]` acquisition above.
        let _ = (has_opponents, follow, fleeing, pos);

        if !self.creatures.get(cid).is_some_and(|k| {
            k.base().health > 0 && (k.base().walk_timer_idle() || k.base().force_update_follow_path)
        }) {
            return;
        }

        self.monster_idle_prepare_and_enqueue_go(cid);
        if self.monster_idle_caught(cid) {
            // The catch already ran ToDoWait(1000) + ToDoStart (`crnonpl.cc:2909-2917`).
            return;
        }

        // C++ order is `Rotate(Target)` then `ToDoAttack` (`crnonpl.cc:2902-2906`).
        self.monster_idle_rotate_toward_attack_target(cid);
        let attack_enqueued = self.monster_idle_maybe_enqueue_attack(cid);
        if self.creature_todo_queue_empty(cid) {
            self.monster_idle_maybe_enqueue_at_goal_wait(cid, attack_enqueued);
        }

        self.monster_idle_reschedule_target_bound_if_parked(cid);

        // RC2: C++ `IdleStimulus` idle-wandering catch-all — `crnonpl.cc:2920–2939`.
        // Every path through the C++ function either returns early with `ToDoStart()` (combat
        // branches) or falls through to the idle-wandering tail which always ends with
        // `ToDoWait(1000) + ToDoStart()`. The decomposed Rust helpers above cover the combat
        // branches and the chase-target parked case, but when no target exists and roam fails
        // (Hold outcome), no wakeup was scheduled — causing ~750 ms stalls. This tail mirrors
        // the C++ catch-all: if nothing above armed a wakeup, enqueue a 1000 ms re-think.
        let already_armed = self.creatures.get(cid).is_some_and(|k| {
            let base = k.base();
            !base.todo.is_empty() || base.next_wakeup.is_some()
        });
        if !already_armed {
            self.idle_enqueue_wait_and_start(cid, MONSTER_IDLE_WAIT_MS);
        }
    }

    /// C++ trailing `ToDoStart()` — never leave a live target without a heap wakeup (`crnonpl.cc:2809`).
    fn monster_idle_reschedule_target_bound_if_parked(&mut self, cid: CreatureId) {
        let parked = self.creatures.get(cid).and_then(|k| {
            let CreatureKind::Monster(m) = k else {
                return None;
            };
            let base = k.base();
            let chase_target = base.follow_target.or(base.attack_target)?;
            if !base.todo.is_empty() || base.next_wakeup.is_some() {
                return None;
            }
            // A monster that leaves (its time is up, too far from home) only goes to sleep.
            if base.logging_out {
                return None;
            }
            if !self.creatures.contains_key(chase_target) {
                return None;
            }
            Some((
                base.name.clone(),
                base.position,
                base.follow_target,
                base.attack_target,
                m.state,
                m.base.chase_mode,
                chase_target,
            ))
        });
        let Some((name, pos, follow_target, attack_target, state, chase_mode, chase_id)) = parked
        else {
            return;
        };
        if tracing::enabled!(target: "chase", tracing::Level::TRACE) {
            let target_pos = self.creatures.get(chase_id).map_or(pos, |k| k.position());
            let cheb = chebyshev(pos, target_pos);
            let los_clear = self.monster_sight_clear(pos, target_pos);
            let state_str = format!("{state:?}");
            let chase_mode_str = format!("{chase_mode:?}");
            match (
                follow_target.map(|id| id.data().as_ffi()),
                attack_target.map(|id| id.data().as_ffi()),
            ) {
                (Some(follow_target), Some(attack_target)) => {
                    tracing::trace!(
                        target: "chase",
                        event = "parked",
                        tick = self.chase_trace_tick(),
                        id = cid.data().as_ffi(),
                        name = name.as_str(),
                        pos_x = pos.x,
                        pos_y = pos.y,
                        pos_z = pos.z,
                        state = state_str.as_str(),
                        chase_mode = chase_mode_str.as_str(),
                        cheb,
                        los_clear,
                        follow_target,
                        attack_target,
                    );
                }
                (Some(follow_target), None) => {
                    tracing::trace!(
                        target: "chase",
                        event = "parked",
                        tick = self.chase_trace_tick(),
                        id = cid.data().as_ffi(),
                        name = name.as_str(),
                        pos_x = pos.x,
                        pos_y = pos.y,
                        pos_z = pos.z,
                        state = state_str.as_str(),
                        chase_mode = chase_mode_str.as_str(),
                        cheb,
                        los_clear,
                        follow_target,
                    );
                }
                (None, Some(attack_target)) => {
                    tracing::trace!(
                        target: "chase",
                        event = "parked",
                        tick = self.chase_trace_tick(),
                        id = cid.data().as_ffi(),
                        name = name.as_str(),
                        pos_x = pos.x,
                        pos_y = pos.y,
                        pos_z = pos.z,
                        state = state_str.as_str(),
                        chase_mode = chase_mode_str.as_str(),
                        cheb,
                        los_clear,
                        attack_target,
                    );
                }
                (None, None) => {
                    tracing::trace!(
                        target: "chase",
                        event = "parked",
                        tick = self.chase_trace_tick(),
                        id = cid.data().as_ffi(),
                        name = name.as_str(),
                        pos_x = pos.x,
                        pos_y = pos.y,
                        pos_z = pos.z,
                        state = state_str.as_str(),
                        chase_mode = chase_mode_str.as_str(),
                        cheb,
                        los_clear,
                    );
                }
            }
        }
        // `ToDoWait(1000)+ToDoStart` fallback when idle arms produced nothing (`crnonpl.cc:2861`).
        self.idle_enqueue_wait_and_start(cid, MONSTER_IDLE_WAIT_MS);
    }

    /// C++ `TMonster::IdleStimulus` — `crnonpl.cc:2387` (reset unless PANIC/UNDERATTACK).
    fn monster_idle_reset_combat_state(&mut self, cid: CreatureId) {
        let Some(m) = self.creatures.monster_mut(cid) else {
            return;
        };
        if !matches!(m.state, MonsterState::Panic | MonsterState::UnderAttack) {
            m.state = MonsterState::Idle;
        }
    }

    /// C++ talk gate + broadcast — `crnonpl.cc:2442–2458`:
    /// `if (Talks > 0 && (rand() % 50) == 0)` → `TalkNr = random(1, Talks)` → fetch text →
    /// `Talk(this->ID, Mode, NULL, Text, false)`. `Mode = TALK_ANIMAL_LOW`; a `#y `/`#Y ` prefix
    /// (decompile) or `<voice yell="1">` (TVP) switches to `TALK_ANIMAL_LOUD` and strips the prefix.
    ///
    /// Wire speak types (`enums.hh:667-668`): `TALK_ANIMAL_LOW = 16`,
    /// `TALK_ANIMAL_LOUD = 17`. The RNG draw order (gate then pick) is preserved exactly so
    /// the glibc parity stream stays aligned with the sim harness.
    fn monster_idle_try_talk(&mut self, cid: CreatureId) {
        let talks = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => m.talks,
            _ => return,
        };
        if talks == 0 {
            return;
        }
        let _trace_gate = crate::sim_glibc_rand::sim_rng_trace_site("idle_talk_gate");
        if self.parity_rand_mod(50) != 0 {
            return;
        }
        let _trace_pick = crate::sim_glibc_rand::sim_rng_trace_site("idle_talk_pick");
        // C++ `TalkNr = random(1, Talks)` — 1-indexed; Rust `talk_texts` is 0-indexed.
        let talk_nr = self.parity_random(1, i32::from(talks));
        let idx = (talk_nr.max(1) as usize).saturating_sub(1);
        let Some(raw) = self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Monster(m) => m.talk_texts.get(idx).cloned(),
            CreatureKind::Player(_) | CreatureKind::Npc(_) => None,
        }) else {
            return;
        };

        // The original binary yells any line that starts with `#` and skips its first three
        // characters (bin/game `TMonster::IdleStimulus`: `Text[0] == '#'` → `TALK_ANIMAL_LOUD`,
        // `Text + 3`), so minotaur mage's `#W` line is yelled too. fusion32 yells only
        // `#y`/`#Y` (`crnonpl.cc:2468`). The data pack writes `#y `.
        let (speak_type, text) = if raw.starts_with('#') {
            (
                TALKTYPE_MONSTER_YELL,
                raw.get(3..).unwrap_or("").to_string(),
            )
        } else {
            (TALKTYPE_MONSTER_SAY, raw)
        };

        // C++ `if (Text != 0 && Text[0] != 0)` — skip empty text after prefix strip.
        if text.is_empty() {
            return;
        }
        self.broadcast_creature_say_viewport(cid, speak_type, &text);
    }
}

#[cfg(test)]
mod monster_sleep_740_tests;
#[cfg(test)]
mod tests;
