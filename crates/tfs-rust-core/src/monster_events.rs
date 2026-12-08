//! Monster creature appear/move reactions and viewport fan-out.
//!
//! - `Monster::onCreatureMove` — `monster.cpp` (~212).
//! - `Monster::onCreatureAppear` — `monster.cpp` (~159–166).
//! - `TCreature::CreatureMoveStimulus` — `crmain.cc:888` (close-chase restep while `TDAttack` pending).
//! - `Map::getSpectators` move fan-out — `map.cpp` (~264–323, ~386–474).
//! - IDLE-3: 16×16 sector order via `TFindCreatures::getNext` — `crmain.cc:101–144`.

use slotmap::Key;
use tfs_rust_common::Position;

use crate::creature::{ChaseMode, CreatureKind, MonsterState};
use crate::creature_todo::{CreatureAction, MONSTER_CLOSE_CHASE_RETRY_MS};
use crate::game_world::{GameWorld, monster_can_see};
use crate::ids::CreatureId;
use crate::monster_ai::{MAP_MAX_VIEWPORT, MonsterEnqueueAttackResult, chebyshev};

impl GameWorld {
    pub fn monster_on_creature_appear_self(&mut self, cid: CreatureId) {
        self.monster_update_target_list(cid);
        if !self.monster_sleeps_until_damage(cid) {
            self.monster_update_idle_status(cid);
        }
        // 772: `TMonster::IdleStimulus` `Strategy[]` acquires targets (`crnonpl.cc:2468`).
        // TFS `searchTarget` on appear is 1098-only (`monster.cpp` ~159).
        self.request_idle_stimulus(cid);
    }
    /// TFS `Map::getSpectators` multifloor Z span — `map.cpp` ~444–462.
    ///
    /// `pub(crate)` so the player fan-out path (`game_world_spectators::spectator_conns_via_grid`,
    /// audit #4) reuses the same Z-span logic as the monster fan-out path.
    pub(crate) fn spectator_z_range(
        center_z: u8,
        multifloor: bool,
    ) -> std::ops::RangeInclusive<u8> {
        if !multifloor {
            return center_z..=center_z;
        }
        if center_z > 7 {
            let min_z = center_z.saturating_sub(2);
            let max_z = (center_z + 2).min(15);
            return min_z..=max_z;
        }
        if center_z == 6 {
            return 0..=8;
        }
        if center_z == 7 {
            return 0..=9;
        }
        0..=7
    }

    /// C++ `Map::getSpectators` / `TFindCreatures` — viewport in 16×16 sector order (IDLE-3).
    ///
    /// Appends into `scratch_spectators` using generation-marked dedup across floors.
    /// When `reuse_gen` is `Some`, continues the same generation (old+new merge).
    fn fill_spatial_spectators(
        &mut self,
        center: Position,
        multifloor: bool,
        reuse_gen: Option<u32>,
    ) {
        let spectator_gen = reuse_gen.unwrap_or_else(|| {
            self.scratch_spectators.clear();
            self.bump_spectator_gen()
        });
        // Sector collect writes into a drain buffer so we can mark/filter without aliasing.
        let mut sector_buf = std::mem::take(&mut self.scratch_sector_buf);
        sector_buf.clear();
        self.map.grid.collect_spectators_sector_order(
            center.x,
            center.y,
            center.z,
            MAP_MAX_VIEWPORT,
            MAP_MAX_VIEWPORT,
            &mut sector_buf,
        );
        let z_ok = Self::spectator_z_range(center.z, multifloor);
        for id in sector_buf.drain(..) {
            let Some(z) = self.creatures.get(id).map(|k| k.position().z) else {
                continue;
            };
            if !z_ok.contains(&z) {
                continue;
            }
            if self.spectator_mark_new(id, spectator_gen) {
                self.scratch_spectators.push(id);
            }
        }
        self.scratch_sector_buf = sector_buf;
    }

    /// Every creature near a step from `old_pos` to `new_pos`, in one block-row-major pass over
    /// the box that covers both ends. `NotifyAllCreatures` runs a single `TFindCreatures`
    /// centred between the two tiles, widened by half the step (`operate.cc:937-985`), so a
    /// spectator's place in the order does not depend on which end it sees.
    pub(crate) fn fill_move_spectators(&mut self, old_pos: Position, new_pos: Position) {
        self.scratch_spectators.clear();
        let spectator_gen = self.bump_spectator_gen();
        let r = MAP_MAX_VIEWPORT;
        let x0 = old_pos.x.min(new_pos.x).saturating_sub(r);
        let x1 = old_pos.x.max(new_pos.x).saturating_add(r);
        let y0 = old_pos.y.min(new_pos.y).saturating_sub(r);
        let y1 = old_pos.y.max(new_pos.y).saturating_add(r);
        let (cx, rx) = (x0 + (x1 - x0) / 2, (x1 - x0).div_ceil(2));
        let (cy, ry) = (y0 + (y1 - y0) / 2, (y1 - y0).div_ceil(2));
        let mut sector_buf = std::mem::take(&mut self.scratch_sector_buf);
        sector_buf.clear();
        self.map
            .grid
            .collect_spectators_sector_order(cx, cy, new_pos.z, rx, ry, &mut sector_buf);
        let z_ok_old = Self::spectator_z_range(old_pos.z, true);
        let z_ok_new = Self::spectator_z_range(new_pos.z, true);
        for id in sector_buf.drain(..) {
            let Some(z) = self.creatures.get(id).map(|k| k.position().z) else {
                continue;
            };
            if !z_ok_old.contains(&z) && !z_ok_new.contains(&z) {
                continue;
            }
            if self.spectator_mark_new(id, spectator_gen) {
                self.scratch_spectators.push(id);
            }
        }
        self.scratch_sector_buf = sector_buf;
    }

    /// Creatures within `Creature::canSee` of `center` (monster `updateTargetList` / spawn scan).
    pub(crate) fn collect_creature_spectators(
        &mut self,
        center: Position,
        multifloor: bool,
    ) -> Vec<CreatureId> {
        let range = i32::from(MAP_MAX_VIEWPORT);
        self.fill_spatial_spectators(center, multifloor, None);
        self.scratch_spectators.retain(|&other| {
            let Some(other_pos) = self.creatures.get(other).map(|k| k.position()) else {
                return false;
            };
            monster_can_see(center, other_pos, range, range)
        });
        std::mem::take(&mut self.scratch_spectators)
    }

    /// TVP `luaPlayerSetGhostMode`: leaving ghost calls `Monster::onCreatureAppear`
    /// so idle monsters notice the player again.
    pub(crate) fn monsters_notice_revealed_player(&mut self, player: CreatureId, pos: Position) {
        let nearby = self.collect_creature_spectators(pos, true);
        for mid in nearby {
            if !matches!(self.creatures.get(mid), Some(CreatureKind::Monster(_))) {
                continue;
            }
            if self.monster_is_opponent(mid, player) {
                self.monster_ensure_opponent_listed(mid, player);
                self.request_idle_stimulus(mid);
            }
        }
    }

    /// Monsters that should receive `Monster::onCreatureMove` for a move (`map.cpp` ~264–323).
    fn monsters_witnessing_move(
        &mut self,
        old_pos: Position,
        new_pos: Position,
    ) -> Vec<CreatureId> {
        // One generation across old+new so overlaps dedup without SlotMap-key sort (IDLE-3).
        // Order: all old_pos sectors, then new_pos sectors not already seen — matches
        // iterating both `TFindCreatures` searches with first-seen wins.
        self.fill_move_spectators(old_pos, new_pos);
        self.scratch_spectators.retain(|&id| {
            self.creatures
                .get(id)
                .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
        });
        std::mem::take(&mut self.scratch_spectators)
    }

    /// TFS `Monster::onCreatureMove` — `monster.cpp` ~212.
    pub fn monster_on_creature_move(
        &mut self,
        monster_id: CreatureId,
        creature_id: CreatureId,
        old_pos: Position,
        new_pos: Position,
    ) {
        if !self.creatures.contains_key(monster_id) {
            return;
        }

        if creature_id == monster_id {
            // C++ `TMonster::CreatureMoveStimulus(self,self)` (`crnonpl.cc:2945-2952`): a
            // self-move only wakes from sleep + `ToDoYield()` — it does NOT re-evaluate the
            // target list or idle status, and it does NOT forward to
            // `TCreature::CreatureMoveStimulus` (the close-chase combat re-arm path). The
            // previous Rust path called `monster_update_target_list` +
            // `monster_update_idle_status`, which diverged: with no visible opponents,
            // `monster_update_idle_status` → `monster_set_idle(true)` clears `walk_queue` /
            // `walk_destinations` / `opponent_ids` / targets mid-roam, dropping in-flight
            // steps the decompile preserves. `monster_sleep_wake_on_creature_move` already
            // implements the sleep-wake + `ToDoYield` (and no-ops when not sleeping, matching
            // the decompile's `if (State == SLEEPING && Type != OBJECT_DELETED)` gate).
            self.monster_sleep_wake_on_creature_move(monster_id, creature_id);
            return;
        }

        self.monster_sleep_wake_on_creature_move(monster_id, creature_id);

        let monster_pos = match self.creatures.get(monster_id) {
            Some(k) => k.position(),
            None => return,
        };
        let range = i32::from(MAP_MAX_VIEWPORT);
        let can_see_new = monster_can_see(monster_pos, new_pos, range, range);
        let can_see_old = monster_can_see(monster_pos, old_pos, range, range);

        if can_see_new && !can_see_old {
            self.monster_on_creature_found(monster_id, creature_id, true);
        } else if !can_see_new && can_see_old {
            self.monster_remove_creature_from_lists(monster_id, creature_id);
        }

        // In-view moves do not re-run TFS `updateIdleStatus`. Enter/leave already
        // update it (`monster_on_creature_found` / `monster_remove_creature_from_lists`).
        // An unconditional call sleeps a 772 appear target: `SpawnMonsterAppear` sets
        // `Target` without filling `opponent_ids`, so the next player step cleared
        // chase (`crnonpl.cc` CreatureMoveStimulus — no opponent-list idle).

        let (is_summon, follow, has_path) = match self.creatures.get(monster_id) {
            Some(CreatureKind::Monster(m)) => (
                m.base.is_summon(),
                m.base.follow_target,
                m.base.has_follow_path,
            ),
            _ => return,
        };

        if follow == Some(creature_id) {
            if let (Some(CreatureKind::Monster(m)), Some(target_pos)) = (
                self.creatures.get(monster_id),
                self.creatures.get(creature_id).map(|k| k.position()),
            ) {
                let cheb = chebyshev(m.base.position, target_pos);
                tracing::trace!(
                    target: "chase",
                    event = "creature_move_stimulus",
                    tick = self.chase_trace_tick(),
                    id = monster_id.data().as_ffi(),
                    name = m.base.name.as_str(),
                    mover_id = creature_id.data().as_ffi(),
                    kind = "move_stimulus",
                    cheb,
                );
            }
            self.monster_on_follow_creature_moved(monster_id, creature_id, new_pos, has_path);
            self.monster_combat_creature_move_stimulus(monster_id, creature_id);
            self.monster_close_chase_clear_pending_go_on_target_flee(monster_id, creature_id);
            let target_visible = self
                .creatures
                .get(creature_id)
                .map(|k| monster_can_see(monster_pos, k.position(), range, range))
                .unwrap_or(false);
            // AI#24: C++ `CreatureMoveStimulus` (`crmain.cc:920`) does NOT clear targets on
            // Z-change — it only re-arms close-chase combat. The Z-level clear was a 1098
            // `Monster::onCreatureMove` behavior; 772 monsters keep tracking targets across
            // ramp drops and re-acquire via the idle lose-target range check
            // (`crnonpl.cc:2422`). The `!target_visible` clear stays (redundant with the idle
            // range check, not flagged).
            if !target_visible && let Some(k) = self.creatures.get_mut(monster_id) {
                if k.base().follow_target == Some(creature_id) {
                    k.base_mut().clear_follow_for_target(creature_id);
                }
                if k.base().attack_target == Some(creature_id) {
                    k.base_mut().clear_attack_for_target(creature_id);
                }
            }
            return;
        }

        // TFS `Monster::onCreatureMove` — `monster.cpp` ~287–289: `selectTarget(creature)` only
        // when we have no follow (1098). 772 defers to idle `Strategy[]` (`crnonpl.cc:2468`).
        if !is_summon
            && can_see_new
            && self.monster_is_opponent(monster_id, creature_id)
            && follow.is_none()
        {
            self.monster_ensure_opponent_listed(monster_id, creature_id);
            self.monster_schedule_chase_after_opponent_add(monster_id, Some(creature_id));
        }

        if creature_id != monster_id
            && follow.is_some()
            && follow != Some(creature_id)
            && self.monster_chase_stalled_without_wakeup(monster_id)
        {
            self.request_idle_stimulus(monster_id);
        }
    }

    /// TFS `Creature::onCreatureMove` follow-target branch — `creature.cpp` ~619–637.
    ///
    /// 772: dist-chase (`target_distance > 1`) may re-arm idle on follow-target move (`dist_follow_move`).
    /// Close-chase target moves defer to idle segment drain and `CreatureMoveStimulus` (`crmain.cc:919-961`)
    /// — not `monster_chase_queue_stale` / empty-queue idle repath on every kite tile (lesson 37).
    /// Dist follow-target moved — **no mid-batch wipe** (audit scheduler finding #1).
    ///
    /// C++ `TMonster::CreatureMoveStimulus` (`crnonpl.cc:2943`) only wakes from sleep and
    /// forwards to `TCreature::CreatureMoveStimulus` (`crmain.cc:920`), which requires
    /// `ChaseMode == CHASE_MODE_CLOSE` + locked head `TDAttack`. Distance arms do **not**
    /// clear in-flight `ToDoGo` / `walk_queue` on every kite tile — repath happens when the
    /// current batch drains and `IdleStimulus` runs again (`MaxSteps=3`).
    ///
    /// Close-chase combat re-arm stays in [`Self::monster_combat_creature_move_stimulus`].
    fn monster_on_follow_creature_moved(
        &mut self,
        _monster_id: CreatureId,
        _creature_id: CreatureId,
        _new_pos: Position,
        _has_path: bool,
    ) {
        // Intentionally empty — see doc comment. Prior Rust path cleared todo/`walk_queue`/
        // `next_wakeup` and called idle inline for `target_distance > 1`, causing zig-zag
        // repaths and pauses vs CipSoft.
    }

    /// Clear stale close-chase todos when the target left the adjacent band and arm chase inline.
    ///
    /// C++ `CreatureMoveStimulus` handles locked `TDAttack`; pending `ToDoGo` / goal `Wait` while
    /// the target kites away must not block restep (`crmain.cc:888-961`).
    fn monster_close_chase_clear_pending_go_on_target_flee(
        &mut self,
        monster_id: CreatureId,
        target_id: CreatureId,
    ) {
        let snapshot = self.creatures.get(monster_id).and_then(|k| {
            let CreatureKind::Monster(m) = k else {
                return None;
            };
            if m.is_fleeing() {
                return None;
            }
            if m.base.attack_target != Some(target_id) {
                return None;
            }
            if !matches!(m.state, MonsterState::Attacking | MonsterState::Panic) {
                return None;
            }
            let target_pos = self.creatures.get(target_id)?.position();
            let dist = chebyshev(m.base.position, target_pos);
            if dist <= 1 {
                return None;
            }
            let target_distance = self.monster_effective_target_distance(m.target_distance);
            if target_distance > 1 {
                return None;
            }
            Some((
                m.base.chase_mode,
                m.base.todo.has_attack(),
                m.base.todo.has_go(),
                m.base.todo.locked,
                target_pos,
            ))
        });
        let Some((chase_mode, has_attack, has_go, todo_locked, target_pos)) = snapshot else {
            return;
        };
        if chase_mode != ChaseMode::Close {
            return;
        }
        // Locked `TDAttack` path — handled by [`Self::monster_combat_creature_move_stimulus`].
        if has_attack && todo_locked && !has_go {
            return;
        }
        // Mid-batch segment drain — C++ does not idle-repath on every kite tile.
        if self.monster_close_chase_batch_in_flight(monster_id) {
            return;
        }
        // Stale single `Go` with empty walk_queue — replace with fresh chase Go.
        if !has_go {
            return;
        }
        if !self.monster_chase_needs_attacking_close_repath(monster_id, target_pos) {
            return;
        }
        if let Some(k) = self.creatures.get_mut(monster_id) {
            let base = k.base_mut();
            base.todo.queue.clear();
            base.todo.locked = false;
            base.walk_queue.clear();
            base.walk_destinations.clear();
            base.has_follow_path = false;
            base.force_update_follow_path = true;
            base.next_wakeup = None;
        }
        self.monster_idle_stimulus_after_creature_move(monster_id);
        if let (Some(CreatureKind::Monster(m)), Some(target_pos)) = (
            self.creatures.get(monster_id),
            self.creatures.get(target_id).map(|k| k.position()),
        ) {
            let cheb = chebyshev(m.base.position, target_pos);
            tracing::trace!(
                target: "chase",
                event = "creature_move_stimulus",
                tick = self.chase_trace_tick(),
                id = monster_id.data().as_ffi(),
                name = m.base.name.as_str(),
                mover_id = target_id.data().as_ffi(),
                kind = "close_flee_clear",
                cheb,
            );
        }
    }

    /// C++ `TCreature::CreatureMoveStimulus` — `crmain.cc:888-920`.
    ///
    /// While close-chasing with a pending attack todo, target kiting away clears the queue and
    /// re-arms `ToDoAttack` (Wait 200 ms then CanToDoAttack walk + strike). Walk re-steps on
    /// every target move; strike cadence gates only `TDAttack`, not the close `ToDoGo`.
    fn monster_combat_creature_move_stimulus(
        &mut self,
        monster_id: CreatureId,
        target_id: CreatureId,
    ) {
        self.monster_idle_prepare_combat_chase(monster_id);
        let snapshot = self.creatures.get(monster_id).and_then(|k| {
            let CreatureKind::Monster(m) = k else {
                return None;
            };
            // `crmain.cc:921-922`: a dead body still in the creature list does not re-arm.
            if m.base.is_dead {
                return None;
            }
            let attack_id = m.base.attack_target?;
            if attack_id != target_id {
                return None;
            }
            let target_pos = self.creatures.get(target_id)?.position();
            // AI#26: C++ `CreatureMoveStimulus` gates on the HEAD todo entry only
            // (`crmain.cc:931-932`: `ActToDo >= NrToDo || ToDoList.at(ActToDo)->Code != TDAttack`),
            // not the whole queue. The previous `has_attack() || has_go()` scan over-gated:
            // a `[Attack, Go]` queue (head=Attack) was blocked because `has_go()` scanned the
            // tail. Use `front() == Attack` so combat re-arm fires when the head is TDAttack,
            // matching C++ exactly. Empty queue → `None` != `Some(Attack)` → early return
            // (matches `ActToDo >= NrToDo`).
            let head_is_attack = m.base.todo.queue.front() == Some(&CreatureAction::Attack);
            Some((
                m.base.chase_mode,
                m.state,
                m.base.position,
                target_pos,
                head_is_attack,
                m.base.todo.locked,
            ))
        });
        let Some((chase_mode, _state, pos, target_pos, head_is_attack, todo_locked)) = snapshot
        else {
            return;
        };
        if chase_mode != ChaseMode::Close {
            return;
        }
        if !head_is_attack {
            return;
        }
        if !todo_locked {
            return;
        }
        // C++ `CreatureMoveStimulus` — only when strike is >200ms away (`crmain.cc:924`).
        if self
            .creatures
            .get(monster_id)
            .is_some_and(|k| k.base().earliest_attack_ms <= self.server_ms.saturating_add(200))
        {
            return;
        }
        if chebyshev(pos, target_pos) <= 1 {
            return;
        }
        if let Some(k) = self.creatures.get_mut(monster_id) {
            let base = k.base_mut();
            base.todo.queue.clear();
            base.walk_queue.clear();
            base.walk_destinations.clear();
            base.has_follow_path = false;
        }
        if !self.enqueue_creature_wait(monster_id, 200) {
            return;
        }
        tracing::trace!(
            target: "chase",
            event = "creature_move_stimulus",
            tick = self.chase_trace_tick(),
            id = monster_id.data().as_ffi(),
            name = self
                .creatures
                .get(monster_id)
                .map(|k| k.base().name.as_str())
                .unwrap_or("?"),
            mover_id = target_id.data().as_ffi(),
            kind = "combat_move_rearm",
            cheb = chebyshev(pos, target_pos),
        );
        match self.monster_enqueue_todo_attack_actions_unstarted(monster_id) {
            MonsterEnqueueAttackResult::Enqueued => {
                // `ToDoStart` takes `CalculateDelay` for the head entry, here the
                // `ToDoWait(200)` (`crmain.cc:955`, `cract.cc:1061-1075`).
                let delay = self.todo_calculate_delay_ms(monster_id);
                self.todo_start_from_action(monster_id, delay);
            }
            MonsterEnqueueAttackResult::Retry => {
                // Target retained — `ToDoWait(100)` chase re-arm (`cract.cc:1353-1364`).
                self.idle_enqueue_wait_and_start(monster_id, MONSTER_CLOSE_CHASE_RETRY_MS);
            }
            MonsterEnqueueAttackResult::Noway => {
                // `ToDoAttack` threw NOWAY. This is `CreatureMoveStimulus`'s own catch, not
                // `IdleStimulus`'s: the target stays, the list is cleared, and the monster
                // waits for its next swing (`crmain.cc:957-963`: `ToDoClear`,
                // `ToDoWaitUntil(EarliestAttackTime)`, `ToDoStart`).
                self.monster_combat_move_rearm_catch(monster_id);
            }
            MonsterEnqueueAttackResult::Failed => {
                self.monster_combat_handle_close_chase_blocked(monster_id);
            }
        }
    }

    /// `catch(RESULT)` of `TCreature::CreatureMoveStimulus` (`crmain.cc:957-963`).
    fn monster_combat_move_rearm_catch(&mut self, monster_id: CreatureId) {
        let server_ms = self.server_ms;
        let earliest_attack = match self.creatures.get_mut(monster_id) {
            Some(k) => {
                let base = k.base_mut();
                base.todo.queue.clear();
                base.walk_queue.clear();
                base.walk_destinations.clear();
                base.has_follow_path = false;
                base.earliest_attack_ms
            }
            None => return,
        };
        if !self.enqueue_creature_wait(monster_id, earliest_attack.saturating_sub(server_ms)) {
            return;
        }
        let delay = self.todo_calculate_delay_ms(monster_id);
        self.todo_start_from_action(monster_id, delay);
    }

    /// TFS `Monster::onFollowCreatureComplete` — `monster.cpp` ~599.
    pub(crate) fn monster_on_follow_creature_complete(
        &mut self,
        cid: CreatureId,
        target_id: CreatureId,
    ) {
        let (has_path, is_summon) = match self.creatures.get(cid) {
            Some(CreatureKind::Monster(m)) => (m.base.has_follow_path, m.base.is_summon()),
            _ => return,
        };
        let Some(CreatureKind::Monster(m)) = self.creatures.get_mut(cid) else {
            return;
        };
        let idx = m.opponent_ids.iter().position(|&id| id == target_id);
        let Some(idx) = idx else {
            return;
        };
        m.opponent_ids.remove(idx);
        if has_path {
            m.opponent_ids.insert(0, target_id);
        } else if !is_summon {
            m.opponent_ids.push(target_id);
        }
    }
    /// TFS `Monster::onCreatureEnter` via `onCreatureAppear` spectator fan-out — `monster.cpp` ~435.
    pub fn monster_notify_creature_enter_viewport(
        &mut self,
        creature_id: CreatureId,
        pos: Position,
    ) {
        let monsters: Vec<CreatureId> = {
            self.fill_spatial_spectators(pos, true, None);
            self.scratch_spectators.retain(|&id| {
                id != creature_id
                    && self
                        .creatures
                        .get(id)
                        .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
            });
            std::mem::take(&mut self.scratch_spectators)
        };
        self.monster_viewport_notify_depth += 1;
        for monster_id in monsters.iter().copied() {
            // C++ `Monster::onCreatureAppear` → `onCreatureEnter` for each spatial spectator (`monster.cpp` ~167).
            self.monster_on_creature_found(monster_id, creature_id, true);
        }
        self.monster_viewport_notify_depth = self.monster_viewport_notify_depth.saturating_sub(1);
        // The loop needed `&mut self`, so the list was taken. Put the allocation back.
        Self::restore_larger_scratch(&mut self.scratch_spectators, monsters);
    }

    /// Notify monsters near a creature move (`Map::moveCreature` spectator fan-out).
    pub fn monster_dispatch_creature_move(
        &mut self,
        moved: CreatureId,
        old_pos: Position,
        new_pos: Position,
    ) {
        let monsters = self.monsters_witnessing_move(old_pos, new_pos);
        for monster_id in monsters.iter().copied() {
            self.monster_on_creature_move(monster_id, moved, old_pos, new_pos);
        }
        // The loop needed `&mut self`, so the list was taken. Put the allocation back.
        Self::restore_larger_scratch(&mut self.scratch_spectators, monsters);
    }
}

#[cfg(test)]
mod tests {
    use tfs_rust_common::Position;
    use tfs_rust_common::enums::Direction;

    use crate::creature::{ChaseMode, CreatureKind, MonsterState};
    use crate::creature_todo::CreatureAction;
    use crate::test_world::support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
        insert_player, test_player,
    };

    /// Underground monster sees a surface creature in the move fan-out (`cr.hh:576`).
    #[test]
    fn monster_on_z8_sees_surface_on_both_profiles() {
        use tfs_rust_common::ProtocolVersion;

        for version in [ProtocolVersion::V772, ProtocolVersion::V1098] {
            let mut world = beat_driven_test_world();
            world.mechanics = crate::formulas::Mechanics::for_version(version);
            let mpos = Position::new(100, 100, 8);
            let unseen = Position::new(100, 100, 11);
            let surface = Position::new(100, 100, 7);
            ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
            ensure_walkable_tile(&mut world.map, unseen, TEST_SYNTHETIC_GROUND_WP);
            ensure_walkable_tile(&mut world.map, surface, TEST_SYNTHETIC_GROUND_WP);

            let player = insert_player(&mut world, test_player("Hero", unseen));
            world.map.register_creature_at(unseen, player);
            let monster = insert_monster(&mut world, "Rat", mpos, 200);
            if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(player) {
                p.base.position = surface;
            }
            world.map.unregister_creature_at(unseen, player);
            world.map.register_creature_at(surface, player);
            world.monster_on_creature_move(monster, player, unseen, surface);

            let sees = world.creatures.get(monster).is_some_and(
                |k| matches!(k, CreatureKind::Monster(m) if m.opponent_ids.contains(&player)),
            );
            assert!(
                sees,
                "monster on z=8 must see z=7 in the move fan-out ({version:?})"
            );
        }
    }

    #[test]
    fn test_772_close_flee_clear_skips_inflight_go() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 7);
        let ppos = Position::new(104, 100, 7);
        let ppos_new = Position::new(105, 100, 7);
        ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos_new, TEST_SYNTHETIC_GROUND_WP);

        let player = insert_player(&mut world, test_player("Hero", ppos));
        world.map.register_creature_at(ppos, player);
        let monster = insert_monster(&mut world, "Cyclops", mpos, 200);

        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.is_idle = false;
            m.state = MonsterState::Attacking;
            m.base.chase_mode = ChaseMode::Close;
            m.opponent_ids.push(player);
            m.base.follow_target = Some(player);
            m.base.attack_target = Some(player);
            m.base.walk_queue.push_back(Direction::East);
            m.base.walk_queue.push_back(Direction::East);
            m.base.todo.queue.push_back(CreatureAction::Go);
            m.base.todo.queue.push_back(CreatureAction::Attack);
        }

        let queue_len_before = world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .walk_queue
            .len();
        let todo_go_before = world.creatures.get(monster).unwrap().base().todo.has_go();

        if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(player) {
            p.base.position = ppos_new;
        }
        world.map.unregister_creature_at(ppos, player);
        world.map.register_creature_at(ppos_new, player);
        world.monster_dispatch_creature_move(player, ppos, ppos_new);

        let queue_len_after = world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .walk_queue
            .len();
        let todo_go_after = world.creatures.get(monster).unwrap().base().todo.has_go();

        assert_eq!(queue_len_before, 2);
        assert_eq!(
            queue_len_after, 2,
            "in-flight walk_queue must not be cleared"
        );
        assert!(todo_go_before);
        assert!(todo_go_after, "in-flight ToDoGo must not be cleared");
    }

    #[test]
    fn test_772_close_flee_clear_skips_mid_batch_between_go_exec() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 7);
        let ppos = Position::new(104, 100, 7);
        let ppos_new = Position::new(105, 100, 7);
        ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos_new, TEST_SYNTHETIC_GROUND_WP);

        let player = insert_player(&mut world, test_player("Hero", ppos));
        world.map.register_creature_at(ppos, player);
        let monster = insert_monster(&mut world, "Cyclops", mpos, 200);

        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.is_idle = false;
            m.state = MonsterState::Attacking;
            m.base.chase_mode = ChaseMode::Close;
            m.opponent_ids.push(player);
            m.base.follow_target = Some(player);
            m.base.attack_target = Some(player);
            // Post-Go-execute inter-step gap: Go popped, Attack still queued, segment wakeup pending.
            m.base.todo.queue.push_back(CreatureAction::Attack);
            m.base.todo.locked = true;
            m.base.next_wakeup = Some(world.server_ms + 200);
        }

        let attack_queued_before = world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .todo
            .has_attack();

        if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(player) {
            p.base.position = ppos_new;
        }
        world.map.unregister_creature_at(ppos, player);
        world.map.register_creature_at(ppos_new, player);
        world.monster_dispatch_creature_move(player, ppos, ppos_new);

        let base = world.creatures.get(monster).unwrap().base();
        assert!(attack_queued_before);
        assert!(
            base.todo.has_attack(),
            "mid-batch segment drain must not idle-repath on target kite step"
        );
        assert!(
            base.todo.locked,
            "todo lock must survive target move during batch drain"
        );
    }

    #[test]
    fn test_772_opponent_move_defers_select_target() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 7);
        let ppos = Position::new(102, 100, 7);
        let ppos_new = Position::new(103, 100, 7);
        ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos_new, TEST_SYNTHETIC_GROUND_WP);

        let player = insert_player(&mut world, test_player("Hero", ppos));
        world.map.register_creature_at(ppos, player);
        let monster = insert_monster(&mut world, "Rat", mpos, 200);

        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.is_idle = true;
            m.opponent_ids.push(player);
        }

        if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(player) {
            p.base.position = ppos_new;
        }
        world.map.unregister_creature_at(ppos, player);
        world.map.register_creature_at(ppos_new, player);
        world.monster_dispatch_creature_move(player, ppos, ppos_new);

        assert!(
            world
                .creatures
                .get(monster)
                .is_some_and(|k| k.base().follow_target.is_none()),
            "772 must not sync selectTarget on opponent move"
        );
        assert!(
            world
                .creatures
                .get(monster)
                .is_some_and(|k| { k.base().next_wakeup.is_some() || !k.base().todo.is_empty() }),
            "772 must defer target via idle yield, not sync select"
        );
    }

    // AI#24: 772 monsters keep follow/attack targets across Z-change (ramp drops).
    // C++ `CreatureMoveStimulus` (`crmain.cc:920`) does NOT clear targets on Z-change.
    // Uses z=8→z=9 (underground ±2) so `creature_can_see` stays true and only the
    // Z-change gate is exercised. `target_distance=1` + `state=Idle` + `chase_mode=None`
    // isolate the Z-clear from idle-stimulus / combat-rearm / close-chase-repath paths.
    #[test]
    fn test_phase9_772_keeps_target_across_z_change() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 8);
        let ppos = Position::new(101, 100, 8);
        let ppos_new = Position::new(101, 100, 9);
        ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos_new, TEST_SYNTHETIC_GROUND_WP);

        let player = insert_player(&mut world, test_player("Hero", ppos));
        world.map.register_creature_at(ppos, player);
        let monster = insert_monster(&mut world, "Cyclops", mpos, 200);
        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.is_idle = false;
            m.state = MonsterState::Idle;
            m.base.chase_mode = ChaseMode::None;
            m.opponent_ids.push(player);
            m.base.follow_target = Some(player);
            m.base.attack_target = Some(player);
        }

        if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(player) {
            p.base.position = ppos_new;
        }
        world.map.unregister_creature_at(ppos, player);
        world.map.register_creature_at(ppos_new, player);
        world.monster_dispatch_creature_move(player, ppos, ppos_new);

        let base = world.creatures.get(monster).unwrap().base();
        assert_eq!(
            base.follow_target,
            Some(player),
            "AI#24: 772 must keep follow target across Z-change (ramp drop)"
        );
        assert_eq!(
            base.attack_target,
            Some(player),
            "AI#24: 772 must keep attack target across Z-change (ramp drop)"
        );
    }

    // AI#26: `CreatureMoveStimulus` fires when the HEAD todo is `Attack` even if a `Go`
    // is queued behind it — C++ `crmain.cc:931-932` checks `ToDoList.at(ActToDo)->Code
    // == TDAttack` (head-only), not the whole queue. Previously `has_go()` scanned the
    // tail and blocked re-arm for `[Attack, Go]`.
    #[test]
    fn test_phase9_move_stimulus_fires_when_head_is_attack() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 7);
        let ppos = Position::new(104, 100, 7);
        let ppos_new = Position::new(105, 100, 7);
        ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos_new, TEST_SYNTHETIC_GROUND_WP);

        let player = insert_player(&mut world, test_player("Hero", ppos));
        world.map.register_creature_at(ppos, player);
        let monster = insert_monster(&mut world, "Cyclops", mpos, 200);
        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.is_idle = false;
            m.state = MonsterState::Attacking;
            m.base.chase_mode = ChaseMode::Close;
            m.opponent_ids.push(player);
            m.base.follow_target = Some(player);
            m.base.attack_target = Some(player);
            m.base.todo.locked = true;
            // Head is Attack, Go behind it — C++ fires (head == TDAttack).
            m.base.todo.queue.push_back(CreatureAction::Attack);
            m.base.todo.queue.push_back(CreatureAction::Go);
            m.base.earliest_attack_ms = 10_000;
        }

        if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(player) {
            p.base.position = ppos_new;
        }
        world.map.unregister_creature_at(ppos, player);
        world.map.register_creature_at(ppos_new, player);
        world.monster_dispatch_creature_move(player, ppos, ppos_new);

        let base = world.creatures.get(monster).unwrap().base();
        assert!(
            base.todo.has_wait(),
            "AI#26: stimulus must fire (re-arm) when head is Attack, enqueuing Wait"
        );
        assert!(
            !matches!(base.todo.queue.front(), Some(CreatureAction::Attack)),
            "AI#26: original [Attack, Go] must be cleared by the re-arm"
        );
    }

    // AI#26 counterpart: stimulus skips when HEAD is `Go` (not `Attack`).
    #[test]
    fn test_phase9_move_stimulus_skips_when_head_is_go() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 7);
        let ppos = Position::new(104, 100, 7);
        let ppos_new = Position::new(105, 100, 7);
        ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, ppos_new, TEST_SYNTHETIC_GROUND_WP);

        let player = insert_player(&mut world, test_player("Hero", ppos));
        world.map.register_creature_at(ppos, player);
        let monster = insert_monster(&mut world, "Cyclops", mpos, 200);
        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.is_idle = false;
            m.state = MonsterState::Attacking;
            m.base.chase_mode = ChaseMode::Close;
            m.opponent_ids.push(player);
            m.base.follow_target = Some(player);
            m.base.attack_target = Some(player);
            m.base.todo.locked = true;
            // Head is Go — C++ skips (head != TDAttack).
            m.base.todo.queue.push_back(CreatureAction::Go);
            m.base.todo.queue.push_back(CreatureAction::Attack);
            m.base.earliest_attack_ms = 10_000;
        }

        if let Some(CreatureKind::Player(p)) = world.creatures.get_mut(player) {
            p.base.position = ppos_new;
        }
        world.map.unregister_creature_at(ppos, player);
        world.map.register_creature_at(ppos_new, player);
        world.monster_dispatch_creature_move(player, ppos, ppos_new);

        let base = world.creatures.get(monster).unwrap().base();
        assert!(
            !base.todo.has_wait(),
            "AI#26: stimulus must NOT fire when head is Go (no Wait enqueued)"
        );
        assert_eq!(
            base.todo.queue.front(),
            Some(&CreatureAction::Go),
            "AI#26: queue must be unchanged when head is Go"
        );
    }

    // Regression: `monster_on_creature_move(self,self)` must NOT re-evaluate idle status.
    // C++ `TMonster::CreatureMoveStimulus(self,self)` (`crnonpl.cc:2945-2952`) only wakes from
    // sleep + `ToDoYield()` — it does NOT call `updateTargetList` / `updateIdleStatus`. The
    // previous Rust path called both, so a non-sleeping monster with no visible opponents had
    // its `walk_queue` / `walk_destinations` / `opponent_ids` cleared mid-roam by
    // `monster_set_idle(true)`, dropping in-flight steps the decompile preserves.
    #[test]
    fn test_772_self_move_does_not_reevaluate_idle_or_clear_walk_queue() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 7);
        let mpos_new = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, mpos_new, TEST_SYNTHETIC_GROUND_WP);

        let monster = insert_monster(&mut world, "Rat", mpos, 200);
        // Non-sleeping, idle=false, NO opponents — the exact state that triggered the
        // `monster_set_idle(true)` walk_queue wipe under the divergent path.
        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.is_idle = false;
            m.state = MonsterState::Idle;
            m.opponent_ids.clear();
            m.base.walk_queue.push_back(Direction::East);
            m.base.walk_destinations.push_back(mpos_new);
            m.base.has_follow_path = true;
        }

        world.monster_on_creature_move(monster, monster, mpos, mpos_new);

        let base = world.creatures.get(monster).unwrap().base();
        assert!(
            !base.walk_queue.is_empty(),
            "self-move must NOT clear walk_queue (decompile CreatureMoveStimulus(self,self) \
             does not re-evaluate idle status)"
        );
        assert!(
            !base.walk_destinations.is_empty(),
            "self-move must NOT clear walk_destinations"
        );
        assert!(
            base.has_follow_path,
            "self-move must NOT reset has_follow_path"
        );
        // State stays Idle (was not sleeping); is_idle stays false — no idle re-evaluation.
        let m = world.creatures.get(monster).unwrap();
        assert!(
            matches!(m, CreatureKind::Monster(m) if !m.is_idle),
            "self-move must not flip is_idle without idle re-evaluation"
        );
        assert!(
            matches!(m, CreatureKind::Monster(m) if !matches!(m.state, MonsterState::Sleeping)),
            "self-move must not put a non-sleeping monster back to sleep"
        );
    }

    // Regression counterpart: a SLEEPING monster's self-move wakes it (State=IDLE +
    // ToDoYield), matching `crnonpl.cc:2947-2950`. Sleep-wake is the one thing the self-move
    // branch DOES do.
    #[test]
    fn test_772_self_move_wakes_sleeping_monster() {
        let mut world = beat_driven_test_world();
        let mpos = Position::new(100, 100, 7);
        let mpos_new = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, mpos_new, TEST_SYNTHETIC_GROUND_WP);

        let monster = insert_monster(&mut world, "Rat", mpos, 200);
        if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(monster) {
            m.is_idle = true;
            m.state = MonsterState::Sleeping;
        }

        world.monster_on_creature_move(monster, monster, mpos, mpos_new);

        let m = world.creatures.get(monster).unwrap();
        assert!(
            matches!(m, CreatureKind::Monster(m) if matches!(m.state, MonsterState::Idle)),
            "sleeping monster self-move must wake to Idle (crnonpl.cc:2947-2950)"
        );
        assert!(
            matches!(m, CreatureKind::Monster(m) if !m.is_idle),
            "is_idle must be false after wake"
        );
    }

    /// The three fan-outs take `scratch_spectators` so the loop can mutate the world.
    /// The allocation has to come back, or the next step builds the list again.
    #[test]
    fn nearby_monster_list_keeps_capacity_across_fanouts() {
        let mut world = beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        let east = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, east, TEST_SYNTHETIC_GROUND_WP);
        let player = insert_player(&mut world, test_player("Hero", pos));
        world.map.register_creature_at(pos, player);
        let rat = insert_monster(&mut world, "Rat", pos, 200);
        let _other = insert_monster(&mut world, "Rat", east, 200);

        world.monster_update_target_list(rat);
        let cap = world.scratch_spectators.capacity();
        assert!(
            cap > 0,
            "target-list fan-out must retain a spectator buffer"
        );
        world.monster_update_target_list(rat);
        assert_eq!(world.scratch_spectators.capacity(), cap);

        world.monster_dispatch_creature_move(player, pos, east);
        let cap = world.scratch_spectators.capacity();
        assert!(cap > 0, "move fan-out must retain a spectator buffer");
        world.monster_dispatch_creature_move(player, pos, east);
        assert_eq!(world.scratch_spectators.capacity(), cap);

        world.monster_notify_creature_enter_viewport(player, pos);
        let cap = world.scratch_spectators.capacity();
        assert!(
            cap > 0,
            "enter-viewport fan-out must retain a spectator buffer"
        );
        world.monster_notify_creature_enter_viewport(player, pos);
        assert_eq!(world.scratch_spectators.capacity(), cap);
    }
}
