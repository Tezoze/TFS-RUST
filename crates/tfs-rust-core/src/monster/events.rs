//! Monster creature appear/move reactions and viewport fan-out.
//!
//! - `Monster::onCreatureMove` — `monster.cpp` (~212).
//! - `Monster::onCreatureAppear` — `monster.cpp` (~159–166).
//! - `TCreature::CreatureMoveStimulus` — `crmain.cc:888` (close-chase restep while `TDAttack` pending).
//! - `Map::getSpectators` move fan-out — `map.cpp` (~264–323, ~386–474).
//! - IDLE-3: 16×16 sector order via `TFindCreatures::getNext` — `crmain.cc:101–144`.

use slotmap::Key;
use tfs_rust_common::Position;

use crate::creature::todo::{CreatureAction, MONSTER_CLOSE_CHASE_RETRY_MS};
use crate::creature::{ChaseMode, CreatureKind, MonsterState};
use crate::game_world::{GameWorld, monster_can_see};
use crate::ids::CreatureId;
use crate::monster::ai::{MAP_MAX_VIEWPORT, MonsterEnqueueAttackResult, chebyshev};

impl GameWorld {
    /// A new monster wakes itself and chooses its first action.
    ///
    /// The summon of a player also wakes the sleeping monsters around it, each at its place
    /// in map order (`NotifyAllCreatures(OBJECT_CREATED)`, `TMonster::CreatureMoveStimulus`).
    pub fn monster_on_creature_appear_self(&mut self, cid: CreatureId) {
        let summoned_at = self.creatures.monster(cid).and_then(|m| {
            let by_player = m
                .base
                .master
                .is_some_and(|master| self.creatures.player(master).is_some());
            by_player.then_some(m.base.position)
        });
        let Some(pos) = summoned_at else {
            self.monster_wake_on_own_creation(cid);
            return;
        };
        self.fill_move_spectators(pos, pos);
        let around = std::mem::take(&mut self.scratch.spectators);
        for id in around.iter().copied() {
            if id == cid {
                self.monster_wake_on_own_creation(cid);
            } else {
                self.monster_sleep_wake_on_creature_move(id, cid);
            }
        }
        // The loop needed `&mut self`, so the list was taken. Put the allocation back.
        Self::restore_larger_scratch(&mut self.scratch.spectators, around);
    }

    fn monster_wake_on_own_creation(&mut self, cid: CreatureId) {
        self.monster_update_target_list(cid);
        // `Create` ends with `NotifyAllCreatures(OBJECT_CREATED)`; the new monster's own
        // `CreatureMoveStimulus` wakes it (`crnonpl.cc:2976-2980`). Whether it sleeps again is
        // up to its first `IdleStimulus` (`CanSeeFloor` from any floor, `crnonpl.cc:2504`).
        if !self.monster_sleeps_until_damage(cid)
            && let Some(m) = self.creatures.monster_mut(cid)
        {
            m.state = MonsterState::Idle;
            m.is_idle = false;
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
    /// Appends into `scratch.spectators` using generation-marked dedup across floors.
    /// When `reuse_gen` is `Some`, continues the same generation (old+new merge).
    fn fill_spatial_spectators(
        &mut self,
        center: Position,
        multifloor: bool,
        reuse_gen: Option<u32>,
    ) {
        let spectator_gen = reuse_gen.unwrap_or_else(|| {
            self.scratch.spectators.clear();
            self.bump_spectator_gen()
        });
        // Sector collect writes into a drain buffer so we can mark/filter without aliasing.
        let mut sector_buf = std::mem::take(&mut self.scratch.sector_buf);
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
                self.scratch.spectators.push(id);
            }
        }
        self.scratch.sector_buf = sector_buf;
    }

    /// Every creature that gets `CreatureMoveStimulus` for a step from `old_pos` to `new_pos`,
    /// in the order 7.72 visits them.
    ///
    /// `NotifyAllCreatures` (operate.c, Type 3) runs one `TFindCreatures` centred between the
    /// two tiles with radius `(|d| + 1) / 2 + 10` on each axis, or one radius-10 search around
    /// each end when the ends are more than 20 apart. `TFindCreatures::getNext` (crmain.c)
    /// keeps a creature only when its own x and y are inside that box, and never looks at its
    /// floor, so a monster on any floor inside the box is told and one outside it is not.
    pub(crate) fn fill_move_spectators(&mut self, old_pos: Position, new_pos: Position) {
        self.scratch.spectators.clear();
        let spectator_gen = self.bump_spectator_gen();
        let (ox, oy) = (i32::from(old_pos.x), i32::from(old_pos.y));
        let (nx, ny) = (i32::from(new_pos.x), i32::from(new_pos.y));
        let (dx, dy) = ((nx - ox).abs(), (ny - oy).abs());
        let searches: [Option<(i32, i32, i32, i32)>; 2] = if dx > 20 || dy > 20 {
            [Some((ox, oy, 10, 10)), Some((nx, ny, 10, 10))]
        } else {
            [
                Some((
                    (nx + ox) / 2,
                    (ny + oy) / 2,
                    (dx + 1) / 2 + 10,
                    (dy + 1) / 2 + 10,
                )),
                None,
            ]
        };
        let mut sector_buf = std::mem::take(&mut self.scratch.sector_buf);
        for (cx, cy, rx, ry) in searches.into_iter().flatten() {
            sector_buf.clear();
            let to_u16 = |v: i32| u16::try_from(v.max(0)).unwrap_or(u16::MAX);
            self.map.grid.collect_spectators_sector_order(
                to_u16(cx),
                to_u16(cy),
                new_pos.z,
                to_u16(rx),
                to_u16(ry),
                &mut sector_buf,
            );
            for id in sector_buf.drain(..) {
                let Some(pos) = self.creatures.get(id).map(|k| k.position()) else {
                    continue;
                };
                let (x, y) = (i32::from(pos.x), i32::from(pos.y));
                if (x - cx).abs() > rx || (y - cy).abs() > ry {
                    continue;
                }
                if self.spectator_mark_new(id, spectator_gen) {
                    self.scratch.spectators.push(id);
                }
            }
        }
        self.scratch.sector_buf = sector_buf;
    }

    /// Creatures within `Creature::canSee` of `center` (monster `updateTargetList` / spawn scan).
    pub(crate) fn collect_creature_spectators(
        &mut self,
        center: Position,
        multifloor: bool,
    ) -> Vec<CreatureId> {
        let range = i32::from(MAP_MAX_VIEWPORT);
        self.fill_spatial_spectators(center, multifloor, None);
        self.scratch.spectators.retain(|&other| {
            let Some(other_pos) = self.creatures.get(other).map(|k| k.position()) else {
                return false;
            };
            monster_can_see(center, other_pos, range, range)
        });
        std::mem::take(&mut self.scratch.spectators)
    }

    /// TVP `luaPlayerSetGhostMode`: leaving ghost calls `Monster::onCreatureAppear`
    /// so idle monsters notice the player again.
    pub(crate) fn monsters_notice_revealed_player(&mut self, player: CreatureId, pos: Position) {
        let nearby = self.collect_creature_spectators(pos, true);
        for mid in nearby {
            if !self.creatures.monster(mid).is_some() {
                continue;
            }
            if self.monster_is_opponent(mid, player)
                && !self.monster_ignores_other_floor(mid, player)
            {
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
        self.scratch.spectators.retain(|&id| {
            self.creatures
                .get(id)
                .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
        });
        std::mem::take(&mut self.scratch.spectators)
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
            // 7.72 `CreatureMoveStimulus` (`crmain.cc:919-960`, `crnonpl.cc:2994-3009`) never
            // clears `Target` when the target moves out of sight (another floor, too far):
            // only the next `IdleStimulus` drops it (`crnonpl.cc:2422`).
            return;
        }

        // `CreatureMoveStimulus` asks for `Combat.AttackDest`, which can be another creature
        // than `Target`: a challenged monster still has its blow at the old one waiting.
        if self
            .creatures
            .monster(monster_id)
            .is_some_and(|m| m.base.attack_target == Some(creature_id))
        {
            self.monster_combat_creature_move_stimulus(monster_id, creature_id);
        }

        // TFS `Monster::onCreatureMove` — `monster.cpp` ~287–289: `selectTarget(creature)` only
        // when we have no follow (1098). 772 defers to idle `Strategy[]` (`crnonpl.cc:2468`).
        if !is_summon
            && can_see_new
            && self.monster_is_opponent(monster_id, creature_id)
            && follow.is_none()
            && !self.monster_ignores_other_floor(monster_id, creature_id)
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
        // `ChaseMode` is read as the last `IdleStimulus` left it: a distance fighter whose
        // target steps behind a wall stays one until its next turn.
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
        if self.creatures.get(monster_id).is_some_and(|k| {
            k.base().earliest_attack_ms <= self.clock.server_ms.saturating_add(200)
        }) {
            return;
        }
        // `ObjectDistance` is `INT_MAX` across floors (info.c), so a target that left by
        // stairs is never "still adjacent".
        if pos.z == target_pos.z && chebyshev(pos, target_pos) <= 1 {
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
                .map_or("?", |k| k.base().name.as_str()),
            mover_id = target_id.data().as_ffi(),
            kind = "combat_move_rearm",
            cheb = chebyshev(pos, target_pos),
        );
        // `ToDoAttack` starts with `Combat.CanToDoAttack()` (cract.c, crcombat.c): a target
        // more than 8 away, or on another floor (`ObjectDistance` is `INT_MAX` there),
        // is dropped with `StopAttack(0)` and `TARGETLOST` is thrown into this function's
        // catch.
        if pos.z != target_pos.z || chebyshev(pos, target_pos) > 8 {
            if let Some(k) = self.creatures.get_mut(monster_id) {
                k.base_mut().attack_target = None;
            }
            if let Some(m) = self.creatures.monster_mut(monster_id) {
                m.base.chase_mode = ChaseMode::None;
            }
            self.monster_combat_move_rearm_catch(monster_id);
            return;
        }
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
        let server_ms = self.clock.server_ms;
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
        let Some(m) = self.creatures.monster_mut(cid) else {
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
            self.scratch.spectators.retain(|&id| {
                id != creature_id
                    && self
                        .creatures
                        .get(id)
                        .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
            });
            std::mem::take(&mut self.scratch.spectators)
        };
        self.monster_viewport_notify_depth += 1;
        for monster_id in monsters.iter().copied() {
            // C++ `Monster::onCreatureAppear` → `onCreatureEnter` for each spatial spectator (`monster.cpp` ~167).
            self.monster_on_creature_found(monster_id, creature_id, true);
        }
        self.monster_viewport_notify_depth = self.monster_viewport_notify_depth.saturating_sub(1);
        // The loop needed `&mut self`, so the list was taken. Put the allocation back.
        Self::restore_larger_scratch(&mut self.scratch.spectators, monsters);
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
        Self::restore_larger_scratch(&mut self.scratch.spectators, monsters);
    }
}

#[cfg(test)]
#[path = "monster_events_tests.rs"]
mod tests;
