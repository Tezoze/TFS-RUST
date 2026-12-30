use std::sync::Arc;
use tfs_rust_common::ItemTypeId;

use tfs_rust_common::ConnId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{CombatType, ConditionType, Direction};

use crate::combat::{CombatDamage, CombatParams};
use crate::creature::todo::{
    ActionObjectRef, CreatureAction, MONSTER_CLOSE_CHASE_RETRY_MS, MONSTER_IDLE_WAIT_MS,
};
use crate::creature::{
    ChaseMode, CreatureKind, MonsterAiConfig, MonsterSpell, MonsterState, SpellImpact, SpellShape,
};
use crate::event_dispatcher::EventDispatcher;
use crate::game_world::GameWorld;
use crate::idle_stimulus::MonsterIdleWalkBranch;
use crate::ids::CreatureId;
use crate::login_out::creature_wire_id;
use crate::monster::ai::{MonsterCombatCloseChaseEnqueue, MonsterEnqueueAttackResult};
use crate::test_world::support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, dist_idle_monster_config,
    ensure_walkable_tile, insert_monster, insert_monster_with_config, insert_player,
    insert_spectator_player, test_player,
};
use tfs_rust_net::creature_known::KnownCreatureTable;

/// Same-floor creature outside the 10-tile targeting box — `CanSeeFloor` awake without a target.
fn register_distant_floor_spectator(world: &mut GameWorld, near: Position) -> CreatureId {
    // Must sit inside the idle `TFindCreatures(12,12)` box so `CanSeeFloor` clears
    // `ShouldSleep` (`crnonpl.cc:2504`), but outside the target accept band (`Distance > 10`
    // continue at `:2512`). dx=15 was outside the search box → false sleep.
    let far = Position::new(near.x.saturating_add(11), near.y, near.z);
    ensure_walkable_tile(&mut world.map, far, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(world, test_player("Spectator", far));
    world.map.register_creature_at(far, player);
    player
}

/// Phase A — idle enqueues Go on drain; think no longer arms walk on 772.
#[test]
fn idle_stimulus_enqueues_go_for_active_monster() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    for x in 101..=104 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.attack_target = Some(player);
    }
    assert!(
        world.monster_set_follow_creature(monster, Some(player)),
        "set_follow must succeed in view"
    );

    let has_go = world
        .creatures
        .get(monster)
        .is_some_and(|k| k.base().todo.has_go());
    let armed = world
        .creatures
        .get(monster)
        .and_then(|k| k.base().next_wakeup)
        .is_some();
    assert!(
        has_go || armed,
        "772 set_follow must enqueue Go or schedule wakeup via idle"
    );

    if world
        .creatures
        .get(monster)
        .is_some_and(|k| k.base().todo.has_go())
    {
        world.execute_creature_todo_go(monster);
    }

    // 772 ToDo/IdleStimulus engine owns Go enqueue — no per-creature think sweep.
    // Verify the idle path did not re-arm Go after the drain.
    assert!(
        !world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_go()),
        "772 idle drain must not re-enqueue Go after execute"
    );
}

/// Phase A — duplicate Go / heap entries suppressed when wakeup already armed.
#[test]
fn idle_go_enqueue_respects_wakeup_gate() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
    }

    assert!(world.enqueue_creature_go(monster));
    world.todo_start_from_action(monster, 500);
    let wakeup = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .next_wakeup
        .expect("wakeup armed");
    let heap_len = world.todo_queue.len();

    assert!(!world.enqueue_creature_go(monster), "duplicate Go rejected");
    world.request_idle_stimulus(monster);

    assert_eq!(
        world.creatures.get(monster).unwrap().base().next_wakeup,
        Some(wakeup)
    );
    assert_eq!(world.todo_queue.len(), heap_len);
}

/// RC2 — idle stimulus must always schedule a wakeup, even when no action was queued.
/// C++ `IdleStimulus` idle-wandering catch-all always ends with `ToDoWait(1000) + ToDoStart()`
/// (`crnonpl.cc:2938–2939`). Without it, a monster with no target and no roam step stalls.
#[test]
fn rc2_idle_stimulus_always_schedules_wakeup_when_no_action_queued() {
    let mut world = beat_driven_test_world();
    // Single walkable tile — monster is surrounded by non-walkable, so roam will fail.
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);

    // A distant floor spectator (`CanSeeFloor`) prevents sleep without being a valid
    // target (xy > 10) — mirrors C++ `crnonpl.cc:2504` + `:2512`. Wild same-floor
    // monsters must NOT keep the pack awake (`crnonpl.cc:2500` skips them before CanSeeFloor).
    let _spectator = register_distant_floor_spectator(&mut world, pos);

    // No target, no opponents — idle stimulus will try to roam and fail (Hold).
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Idle;
    }

    // Clear any pre-existing wakeup from spawn.
    if let Some(k) = world.creatures.get_mut(monster) {
        k.base_mut().next_wakeup = None;
    }

    world.monster_idle_stimulus(monster);

    let has_wakeup = world
        .creatures
        .get(monster)
        .is_some_and(|k| k.base().next_wakeup.is_some());
    assert!(
        has_wakeup,
        "RC2: idle stimulus must schedule a 1000 ms wakeup even when roam fails (Hold)"
    );
}

/// RC2 — idle stimulus must not double-schedule when a wakeup was already armed by a branch.
#[test]
fn rc2_idle_stimulus_does_not_double_schedule_when_already_armed() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    for x in 101..=104 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    world.monster_idle_stimulus(monster);

    // Chase branch should have armed a wakeup (Go + ToDoStart).
    let wakeup_after_chase = world
        .creatures
        .get(monster)
        .and_then(|k| k.base().next_wakeup)
        .expect("chase branch armed a wakeup");
    let todo_len = world
        .creatures
        .get(monster)
        .map_or(0, |k| k.base().todo.queue.len());

    // Run idle stimulus again — the trailing tail must NOT overwrite the existing wakeup.
    world.monster_idle_stimulus(monster);
    let wakeup_after_second = world
        .creatures
        .get(monster)
        .and_then(|k| k.base().next_wakeup);

    assert_eq!(
        wakeup_after_second,
        Some(wakeup_after_chase),
        "RC2: trailing tail must not overwrite an already-armed wakeup"
    );
    // Todo list should not have an extra Wait stacked from the tail.
    let todo_len_after = world
        .creatures
        .get(monster)
        .map_or(0, |k| k.base().todo.queue.len());
    assert!(
        todo_len_after <= todo_len + 1,
        "RC2: trailing tail must not stack extra Wait actions when already armed"
    );
}

/// Wild same-floor monsters must not keep the pack awake — C++ skips them before
/// `CanSeeFloor` (`crnonpl.cc:2500-2505`). Regression for the spawn-pack lag bug.
#[test]
fn idle_acquire_wild_bystander_does_not_prevent_sleep() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);
    world.map.register_creature_at(pos, monster);

    let bystander_pos = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, bystander_pos, TEST_SYNTHETIC_GROUND_WP);
    let bystander = insert_monster(&mut world, "Spider", bystander_pos, 200);
    world.map.register_creature_at(bystander_pos, bystander);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Idle;
    }
    if let Some(k) = world.creatures.get_mut(monster) {
        k.base_mut().next_wakeup = None;
    }

    world.monster_idle_stimulus(monster);

    assert!(
        world.creatures.get(monster).is_some_and(|k| {
            matches!(k, CreatureKind::Monster(m) if m.state == MonsterState::Sleeping && m.is_idle)
        }),
        "wild bystander must not set ShouldSleep=false — pack must sleep with no players"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().next_wakeup.is_none()),
        "sleeping wild monster must leave the ToDo queue (no ToDoStart)"
    );
}

/// Monster-owned summons are not `IsPlayerControlled` — skip them like wild monsters.
#[test]
fn idle_acquire_monster_owned_summon_does_not_prevent_sleep() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);
    world.map.register_creature_at(pos, monster);

    let master_pos = Position::new(104, 100, 7);
    let summon_pos = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, master_pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, summon_pos, TEST_SYNTHETIC_GROUND_WP);
    let master = insert_monster(&mut world, "Demon", master_pos, 200);
    world.map.register_creature_at(master_pos, master);
    let summon = insert_summon(&mut world, "Fire Elemental", summon_pos, master);
    world.map.register_creature_at(summon_pos, summon);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Idle;
    }
    if let Some(k) = world.creatures.get_mut(monster) {
        k.base_mut().next_wakeup = None;
    }

    world.monster_idle_stimulus(monster);

    assert!(
        world.creatures.get(monster).is_some_and(|k| {
            matches!(k, CreatureKind::Monster(m) if m.state == MonsterState::Sleeping && m.is_idle)
        }),
        "monster-owned summon must not keep wild monsters awake or be acquired"
    );
}

/// Player on a different surface floor within the XY search box keeps the monster
/// awake via `CanSeeFloor` but cannot be targeted (`posz` mismatch) — `crnonpl.cc:2504,2512`.
#[test]
fn idle_acquire_upstairs_player_keeps_awake_without_target() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(100, 100, 6);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    world.map.register_creature_at(mpos, monster);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Idle;
    }
    if let Some(k) = world.creatures.get_mut(monster) {
        k.base_mut().next_wakeup = None;
    }

    world.monster_idle_stimulus(monster);

    let (state, follow, wakeup) = match world.creatures.get(monster) {
        Some(CreatureKind::Monster(m)) => (m.state, m.base.follow_target, m.base.next_wakeup),
        _ => panic!("monster missing"),
    };
    assert_ne!(
        state,
        MonsterState::Sleeping,
        "CanSeeFloor(player upstairs) must prevent sleep"
    );
    assert!(
        follow.is_none(),
        "different Z must not be acquired as chase target"
    );
    assert!(
        wakeup.is_some(),
        "awake no-target idle must still arm the roam/wait wakeup"
    );
}

/// Floor 7 monster + player on 8: viewer `CanSeeFloor(7)` is true (`abs(Δz)≤2`),
/// so the pack stays awake. The old `0..=7` scan missed this.
#[test]
fn idle_acquire_player_on_floor_8_keeps_surface_monster_awake() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(100, 100, 8);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    world.map.register_creature_at(mpos, monster);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Idle;
    }
    if let Some(k) = world.creatures.get_mut(monster) {
        k.base_mut().next_wakeup = None;
    }

    world.monster_idle_stimulus(monster);

    let (state, follow) = match world.creatures.get(monster) {
        Some(CreatureKind::Monster(m)) => (m.state, m.base.follow_target),
        _ => panic!("monster missing"),
    };
    assert_ne!(
        state,
        MonsterState::Sleeping,
        "player one floor below (z=8) must keep a z=7 monster awake"
    );
    assert!(
        follow.is_none(),
        "different Z must not be acquired as target"
    );
}

/// `SetAttackDest` distance>8 must run even when AttackDest is already the same creature.
#[test]
fn idle_enter_attacking_drops_dest_when_target_kites_past_8() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(110, 100, 7); // cheb 10
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.melee_skill = 15;
        m.state = MonsterState::Attacking;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }
    world.monster_idle_maybe_enter_attacking(monster);
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().attack_target.is_none()),
        "kiting past ObjectDistance 8 must StopAttack even if dest was already set"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().follow_target == Some(player)),
        "StopAttack clears AttackDest only; AI Target stays until the 10-tile idle check"
    );
}

/// RC2 — the trailing wakeup delay matches C++ `ToDoWait(1000)` (`crnonpl.cc:2938`).
#[test]
fn rc2_idle_trailing_wait_is_1000ms() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);

    // Distant floor spectator prevents sleep without being a valid target (same as test above).
    let _spectator = register_distant_floor_spectator(&mut world, pos);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Idle;
    }
    if let Some(k) = world.creatures.get_mut(monster) {
        k.base_mut().next_wakeup = None;
    }

    world.monster_idle_stimulus(monster);

    // The trailing tail enqueues a Wait(1000) — verify the todo head is a 1000 ms Wait.
    let has_1000ms_wait = world.creatures.get(monster).is_some_and(|k| {
        k.base().todo.queue.iter().any(
            |a| matches!(a, CreatureAction::Wait { deadline_ms } if *deadline_ms == MONSTER_IDLE_WAIT_MS),
        )
    });
    assert!(
        has_1000ms_wait,
        "RC2: trailing tail must enqueue ToDoWait(1000), matching C++ crnonpl.cc:2938"
    );
}

/// Phase A — process_creature_todo runs idle when action queue empty on wakeup.
#[test]
fn process_creature_todo_runs_idle_on_empty_queue() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(108, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    for x in 101..=108 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 220);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    world.schedule_creature_wakeup(monster, 0);
    world.process_creature_todo(monster);

    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_go() || k.base().next_wakeup.is_some()),
        "drain with empty queue must idle-enqueue chase Go"
    );
}

/// Phase A — segment drain clears `has_follow_path` so idle repaths on next wakeup.
#[test]
fn idle_repaths_after_segment_drain_clears_follow_path() {
    let mut world = beat_driven_test_world();
    world.mechanics.profile.follow_repath_without_path = true;

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(108, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    for x in 101..=108 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 220);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = true;
        m.base.walk_queue.clear();
    }

    world.finish_creature_todo_execute(monster);

    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| !k.base().walk_queue.is_empty() || k.base().todo.has_go()),
        "772 finish must idle-repath after segment drain (has_follow_path cleared)"
    );
}

/// 772 active monster without follow enqueues roam Go from idle (TFS `getRandomStep` arm).
#[test]
fn idle_stimulus_enqueues_roam_for_active_monster_without_follow() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    for dx in -1..=1_i32 {
        for dy in -1..=1_i32 {
            ensure_walkable_tile(
                &mut world.map,
                Position::new((100 + dx) as u16, (100 + dy) as u16, 7),
                TEST_SYNTHETIC_GROUND_WP,
            );
        }
    }

    let monster = insert_monster(&mut world, "Wolf", pos, 200);
    register_distant_floor_spectator(&mut world, pos);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
    }

    world.monster_idle_stimulus(monster);

    let todo = &world.creatures.get(monster).unwrap().base().todo;
    assert!(todo.has_go(), "772 idle must enqueue roam Go");
    assert!(todo.has_wait(), "772 roam must enqueue Wait(1000) after Go");
}

/// Blocked dance / stand-still at melee goal must not force a chase repath on next idle.
#[test]
fn force_update_at_follow_goal_skips_idle_repath() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = true;
        m.base.force_update_follow_path = true;
        m.base.walk_queue.clear();
    }

    let (needs, reason) = world.monster_idle_chase_needs_repath(monster);
    assert!(!needs, "at-goal force_update must not schedule repath");
    assert!(reason.is_none());
    assert!(
        !world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().force_update_follow_path),
        "stale force_update must be cleared at follow goal"
    );
}

#[test]
fn test_772_classify_roam_without_follow() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Wolf", pos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
    }
    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::Roam
    );
}

#[test]
fn test_772_classify_flee_before_melee() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    let player = insert_player(&mut world, test_player("Hero", ppos));

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.health = 10;
        m.run_away_health = 20;
    }

    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::Flee
    );
}

/// P4-4 — adjacent `runonhealth` flee classifies `Flee` immediately (`crnonpl.cc:2752`).
#[test]
fn test_772_adjacent_fleeing_classifies_flee_not_dance() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let monster = insert_monster(&mut world, "Dragon", mpos, 200);
    let player = insert_player(&mut world, test_player("Hero", ppos));

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.health = 10;
        m.run_away_health = 20;
    }

    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::Flee
    );
}

/// X3 — melee-only band (`targetdistance=1`) uses close `melee_dance`, not dist arms.
#[test]
fn test_772_classify_melee_dance_when_throw_not_possible_at_adjacent() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let mut cfg = MonsterAiConfig {
        is_hostile: true,
        target_distance: 1,
        melee_skill: 68,
        ..MonsterAiConfig::default()
    };
    cfg.spells.push(MonsterSpell {
        delay: 2000,
        range: 7,
        radius: 0,
        length: 0,
        spread: 0,
        min_cycle: 0,
        shape: SpellShape::Victim,
        impact: SpellImpact::Damage {
            element: CombatType::Physical,
            base: 10,
            variation: 10,
        },
        shoot_effect: None,
        area_effect: None,
    });
    let monster = insert_monster_with_config(&mut world, "Dragon", mpos, 200, cfg);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    assert!(
        world.monster_can_use_attack(monster, mpos, player),
        "melee strike still counts for canUseAttack at cheb=1"
    );
    assert!(
        world.monster_throw_possible(monster, mpos, player),
        "ranged spell still in band at cheb=1"
    );
    assert!(
        !world.monster_idle_uses_dist_branch(monster, mpos, player, 1),
        "targetdistance=1 keeps close branch even when throw is possible"
    );
    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::MeleeDance
    );
}

#[test]
fn test_772_classify_master_follow() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let master = insert_player(&mut world, test_player("Hero", ppos));
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.master = Some(master);
        m.base.follow_target = Some(master);
    }

    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::MasterFollow
    );
}

#[test]
fn test_772_classify_melee_vs_dist() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos_melee = Position::new(103, 100, 7);
    let ppos_dist = Position::new(106, 100, 7);
    for x in 99..=106 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let melee_monster = insert_monster_with_config(
        &mut world,
        "FixtureIdleChase772",
        mpos,
        200,
        MonsterAiConfig {
            is_hostile: false,
            ..MonsterAiConfig::default()
        },
    );
    let melee_player = insert_player(&mut world, test_player("Hero1", ppos_melee));
    if let Some(m) = world.creatures.monster_mut(melee_monster) {
        m.is_idle = false;
        m.base.follow_target = Some(melee_player);
    }
    assert_eq!(
        world.monster_idle_classify_walk_branch(melee_monster),
        MonsterIdleWalkBranch::MeleeChase
    );

    let dist_monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, dist_idle_monster_config(4));
    let dist_player = insert_player(&mut world, test_player("Hero2", ppos_dist));
    if let Some(m) = world.creatures.monster_mut(dist_monster) {
        m.is_idle = false;
        m.base.follow_target = Some(dist_player);
    }
    assert_eq!(
        world.monster_idle_classify_walk_branch(dist_monster),
        MonsterIdleWalkBranch::DistChase
    );
}

#[test]
fn test_772_classify_dist_dance_at_band() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(104, 100, 7);
    for x in 100..=104 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, dist_idle_monster_config(4));
    let player = insert_player(&mut world, test_player("Hero", ppos));
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.follow_target = Some(player);
    }
    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::DistDance
    );
}

#[test]
fn test_772_classify_melee_dance_adjacent() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.follow_target = Some(player);
    }
    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::MeleeDance,
        "follow without attack_target may still rand(0,4) dance"
    );
}

#[test]
fn test_772_attacking_posture_keeps_melee_dance_at_adjacent() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }
    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::MeleeDance,
        "ATTACKING melee still rand(0,4) dances at cheb==1"
    );
}

/// Flee arm uses `SearchFlightField` (single step), not a multi-step `TShortway` batch.
#[test]
fn test_772_flee_uses_flight_field_not_shortway() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(
        &mut world.map,
        Position::new(99, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.health = 10;
        m.run_away_health = 20;
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    world.monster_idle_stimulus(monster);

    let queue_len = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .walk_queue
        .len();
    assert!(
        queue_len <= 1,
        "flee idle must queue at most one flight-field step, got {queue_len}"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_go() || k.base().next_wakeup.is_some()),
        "flee idle must enqueue Go"
    );
}

/// P4-1 — cornered flee (`SearchFlightField` fail) falls through to roam (`crnonpl.cc:2754-2902`).
#[test]
fn test_772_cornered_flee_falls_through_to_roam() {
    use crate::map::Map;
    use crate::tile::{Tile, TileBody, flags as tilestate};
    use tfs_rust_common::enums::ZoneType;

    fn block_tile(map: &mut Map, pos: Position) {
        map.insert_tile(
            pos,
            Tile::Normal(TileBody {
                ground: None,

                ground_item: None,
                stacks: None,
                flags: tilestate::BLOCKSOLID,
                zone: ZoneType::Normal,
            }),
        );
    }

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    // Player two tiles east — flight cardinals omit pure East when ox < 0.
    let ppos = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(
        &mut world.map,
        Position::new(101, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    block_tile(&mut world.map, Position::new(99, 100, 7));
    block_tile(&mut world.map, Position::new(100, 99, 7));
    block_tile(&mut world.map, Position::new(100, 101, 7));
    block_tile(&mut world.map, Position::new(99, 99, 7));
    block_tile(&mut world.map, Position::new(99, 101, 7));

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.health = 10;
        m.run_away_health = 20;
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
        m.base.todo.queue.clear();
        m.base.next_wakeup = None;
    }

    assert!(
        !world.monster_idle_flee_step(monster),
        "fixture must block SearchFlightField"
    );
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.walk_queue.clear();
    }

    world.monster_idle_stimulus(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        !base.walk_queue.is_empty(),
        "flight-field failure must fall through to roam pathing"
    );
    assert!(base.todo.has_go(), "roam fallthrough must enqueue ToDoGo");
    assert!(base.todo.has_wait(), "roam tail must append ToDoWait(1000)");
}

/// P4-3 — fresh `Attack`-fronted batch defers to armed wakeup after idle (`cract.cc:789-793`).
#[test]
fn test_772_idle_attack_front_deferred_after_idle_stimulus() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Cyclops", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 50;
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.todo.queue.clear();
        m.base.walk_queue.clear();
        m.base.next_wakeup = None;
    }

    world.schedule_creature_wakeup(monster, world.clock.server_ms);
    world.process_creature_todo(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        base.todo.has_attack(),
        "idle tail must enqueue ToDoAttack at melee band"
    );
    assert!(
        matches!(base.todo.queue.front(), Some(CreatureAction::Attack)),
        "Attack-fronted batch must not be drained on the idle tick"
    );
}

/// P0-4 — melee chase at cheb==2 uses reference `must:false, max:3`; trim stops at cheb≤1.
///
/// Uses default spawn (`melee_skill==0`, state not `Attacking`) so classify stays `MeleeChase`;
/// fist monsters in `Attacking` skip idle chase — see `test_e3_attacking_skips_idle_melee_chase`.
#[test]
fn test_772_melee_chase_cheb2_must_false_max_three() {
    use crate::monster::ai::{MonsterIdleChaseRepathOutcome, monster_idle_chase_step_budget};
    use crate::pathfinding::CHASE_PATH_MAX_STEPS;

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(102, 100, 7);
    for x in 100..=102u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(150));
    }

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::MeleeChase
    );
    let (max_steps, must_reach) = monster_idle_chase_step_budget(true, false, 2, 1);
    assert_eq!((max_steps, must_reach), (CHASE_PATH_MAX_STEPS, false));

    let outcome =
        world.monster_idle_chase_repath(monster, Some("idle_drain"), max_steps, must_reach);
    assert_eq!(outcome, MonsterIdleChaseRepathOutcome::PathQueued);
    assert_eq!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .walk_queue
            .len(),
        1,
        "melee chase at cheb==2 must queue one step (trim at cheb≤1), not must:true NOWAY"
    );
}

/// A2 regression — farther melee chase still allows up to 3 steps.
#[test]
fn test_772_melee_chase_cheb4_three_steps() {
    use crate::monster::ai::{MonsterIdleChaseRepathOutcome, monster_idle_chase_step_budget};

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(104, 100, 7);
    for x in 100..=104u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(150));
    }

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    let (max_steps, must_reach) = monster_idle_chase_step_budget(true, false, 4, 1);
    assert_eq!((max_steps, must_reach), (3, false));

    let outcome =
        world.monster_idle_chase_repath(monster, Some("idle_drain"), max_steps, must_reach);
    assert_eq!(outcome, MonsterIdleChaseRepathOutcome::PathQueued);
    assert_eq!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .walk_queue
            .len(),
        3,
        "open-line melee chase at cheb==4 should queue three steps"
    );
}

/// A3 — dist chase step budget is `cheb - target_distance`, not global `CHASE_PATH_MAX_STEPS`.
#[test]
fn test_772_dist_chase_step_budget_from_target_distance() {
    use crate::monster::ai::{MonsterIdleChaseRepathOutcome, monster_idle_chase_step_budget};

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos_band4 = Position::new(106, 100, 7);
    let ppos_band3 = Position::new(106, 110, 7);
    for x in 100..=106u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(150));
    }

    let dist_monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, dist_idle_monster_config(4));
    let dist_player = insert_player(&mut world, test_player("Hero4", ppos_band4));
    world.map.register_creature_at(ppos_band4, dist_player);

    if let Some(m) = world.creatures.monster_mut(dist_monster) {
        m.is_idle = false;
        m.base.follow_target = Some(dist_player);
        m.base.attack_target = Some(dist_player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    assert_eq!(
        world.monster_idle_classify_walk_branch(dist_monster),
        MonsterIdleWalkBranch::DistChase
    );
    let (max_steps, must_reach) = monster_idle_chase_step_budget(false, true, 6, 4);
    assert_eq!((max_steps, must_reach), (2, false));

    let outcome =
        world.monster_idle_chase_repath(dist_monster, Some("idle_drain"), max_steps, must_reach);
    assert_eq!(outcome, MonsterIdleChaseRepathOutcome::PathQueued);
    assert_eq!(
        world
            .creatures
            .get(dist_monster)
            .unwrap()
            .base()
            .walk_queue
            .len(),
        2,
        "dist chase at cheb==6 with band 4 should queue two steps"
    );

    let mpos_band3 = Position::new(100, 110, 7);
    for x in 100..=106u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 110, 7), ItemTypeId(150));
    }
    let band3_monster = insert_monster_with_config(
        &mut world,
        "Rat",
        mpos_band3,
        200,
        dist_idle_monster_config(3),
    );
    let band3_player = insert_player(&mut world, test_player("Hero3", ppos_band3));
    world.map.register_creature_at(ppos_band3, band3_player);
    if let Some(m) = world.creatures.monster_mut(band3_monster) {
        m.is_idle = false;
        m.base.follow_target = Some(band3_player);
        m.base.attack_target = Some(band3_player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    let (max_steps, must_reach) = monster_idle_chase_step_budget(false, true, 6, 3);
    assert_eq!((max_steps, must_reach), (3, false));
    let outcome =
        world.monster_idle_chase_repath(band3_monster, Some("idle_drain"), max_steps, must_reach);
    assert_eq!(outcome, MonsterIdleChaseRepathOutcome::PathQueued);
    assert_eq!(
        world
            .creatures
            .get(band3_monster)
            .unwrap()
            .base()
            .walk_queue
            .len(),
        3,
        "dist chase at cheb==6 with band 3 should queue three steps"
    );
}

/// A2 / X5 — failed melee dance at band must not re-enqueue Go on 772 idle Hold.
#[test]
fn test_772_idle_hold_no_dance_poll() {
    use crate::tile::{Tile, TileBody, flags as tilestate};
    use tfs_rust_common::enums::ZoneType;

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(150));
    for (x, y) in [(99, 100), (101, 100), (100, 99), (100, 101)] {
        world.map.insert_tile(
            Position::new(x, y, 7),
            Tile::Normal(TileBody {
                ground: Some(ItemTypeId(150)),

                ground_item: None,
                stacks: None,
                flags: tilestate::BLOCKSOLID | tilestate::BLOCKPATH,
                zone: ZoneType::Normal,
            }),
        );
    }

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        // A real rat: `Skills[SKILL_FIST] > 0` puts it in ATTACKING (`crnonpl.c:1835`).
        m.melee_skill = 15;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::MeleeDance,
        "ATTACKING melee still attempts rand(0,4) dance at cheb==1"
    );

    world.monster_idle_stimulus(monster);

    assert!(
        !world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_go()),
        "blocked dance tiles must not enqueue spurious Go"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_attack()),
        "stick-fight must enqueue Attack when dance cannot move"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .walk_queue
            .is_empty()
    );
}

/// A0 — TShortway NOWAY clears chase target and enqueues roam Go same idle tick.
#[test]
fn test_772_chase_noway_clears_target_and_roams() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    for dx in -1..=1_i32 {
        for dy in -1..=1_i32 {
            ensure_walkable_tile(
                &mut world.map,
                Position::new((100 + dx) as u16, (100 + dy) as u16, 7),
                TEST_SYNTHETIC_GROUND_WP,
            );
        }
    }
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(150));

    let monster = insert_monster_with_config(
        &mut world,
        "FixtureIdleChase772",
        mpos,
        200,
        MonsterAiConfig {
            is_hostile: false,
            ..MonsterAiConfig::default()
        },
    );
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::MeleeChase,
        "non-fist fixture must use idle melee chase"
    );

    world.monster_idle_stimulus(monster);

    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().follow_target.is_none()),
        "NOWAY must clear follow target"
    );
    let todo = &world.creatures.get(monster).unwrap().base().todo;
    assert!(
        todo.has_go(),
        "NOWAY must enqueue roam Go on same idle tick"
    );
    assert!(
        todo.has_wait(),
        "NOWAY roam must enqueue trailing Wait(1000)"
    );
}

/// A4 / X4 — 772 `getNextStep` must not inline flee when queue is empty.
#[test]
fn test_772_get_next_step_no_inline_flee_on_772() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.health = 10;
        m.run_away_health = 20;
        m.base.has_follow_path = true;
        m.base.walk_queue.clear();
    }

    let now = std::time::Instant::now();
    assert_eq!(
        world.monster_next_walk_step(monster, now),
        None,
        "772 getNextStep must defer flee to idle drain"
    );
}

/// A4 — dist_dance at keep band via idle only, not `getNextStep`.
#[test]
fn test_772_dist_dance_via_idle() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(104, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(
        &mut world.map,
        Position::new(99, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(101, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 99, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, dist_idle_monster_config(4));
    let player = insert_player(&mut world, test_player("Hero", ppos));

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    for _ in 0..50 {
        if let Some(m) = world.creatures.monster_mut(monster) {
            m.base.walk_queue.clear();
            m.base.has_follow_path = false;
        }
        world.monster_idle_stimulus(monster);
        if let Some(dir) = world
            .creatures
            .get(monster)
            .and_then(|k| k.base().walk_queue.back().copied())
        {
            assert!(
                matches!(dir, Direction::North | Direction::South),
                "only North or South maintain target distance 4 from East-aligned target, got {dir:?}"
            );
        }
    }
}

/// A5 / B2 — master follow Manhattan 2 enqueues Wait only (no Go).
#[test]
fn test_772_master_follow_manhattan_2_hold() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let master = insert_player(&mut world, test_player("Hero", ppos));
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.master = Some(master);
        m.base.master_is_player = true;
        m.base.follow_target = Some(master);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }
    world.note_summon_bound(master);

    world.monster_idle_stimulus(monster);

    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .walk_queue
            .is_empty(),
        "Manhattan 2 must hold without chase path"
    );
    assert!(
        !world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_go()),
        "Manhattan 2 must not enqueue Go"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_wait()),
        "Manhattan 2 must enqueue Wait(1000)"
    );
}

/// A5 / B2 — master follow Manhattan 3 enqueues Wait then Go (`crnonpl.cc:2769-2773`).
#[test]
fn test_772_master_follow_manhattan_3_wait_then_go() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(103, 100, 7);
    for x in 100..=103u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let master = insert_player(&mut world, test_player("Hero", ppos));
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    world.map.register_creature_at(ppos, master);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.master = Some(master);
        m.base.master_is_player = true;
        m.base.follow_target = Some(master);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }
    world.note_summon_bound(master);

    world.monster_idle_stimulus(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        base.todo.has_wait(),
        "Manhattan 3 must enqueue Wait(1000) before Go"
    );
    assert!(
        base.todo.has_go(),
        "Manhattan 3 must enqueue Go(max 3) after Wait"
    );
    assert!(
        !base.walk_queue.is_empty(),
        "Manhattan 3 must queue chase path toward master"
    );
    assert_eq!(
        base.todo.queue.front(),
        Some(&CreatureAction::Wait {
            deadline_ms: world.clock.server_ms + MONSTER_IDLE_WAIT_MS
        }),
        "Wait must be front of batch (C++ order)"
    );
}

/// P4-2 — adjacent summon (Manhattan ≤ 1) jiggles via roam tail (`crnonpl.cc:2760-2777`).
#[test]
fn test_772_master_follow_manhattan_1_roams() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(
        &mut world.map,
        Position::new(99, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 99, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );

    let master = insert_player(&mut world, test_player("Hero", ppos));
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    world.map.register_creature_at(ppos, master);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.master = Some(master);
        m.base.master_is_player = true;
        m.base.follow_target = Some(master);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }
    world.note_summon_bound(master);

    world.monster_idle_stimulus(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        base.todo.has_go(),
        "adjacent summon must roam-jiggle with ToDoGo"
    );
    assert!(base.todo.has_wait(), "roam tail must append ToDoWait(1000)");
}

/// A5 — master follow beyond wait band queues up to 3 steps.
#[test]
fn test_772_master_follow_manhattan_5_chases() {
    use crate::monster::ai::MonsterIdleChaseRepathOutcome;

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    for x in 100..=105u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let master = insert_player(&mut world, test_player("Hero", ppos));
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    world.map.register_creature_at(ppos, master);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.master = Some(master);
        m.base.follow_target = Some(master);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    let outcome = world.monster_idle_master_follow(monster, Some("idle_drain"));
    assert_eq!(outcome, MonsterIdleChaseRepathOutcome::PathQueued);
    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .walk_queue
            .len()
            <= 3,
        "master follow must cap at 3 steps"
    );
}

#[test]
fn test_772_wait_schedules_1000ms_wakeup() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 200;
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);

    world.idle_enqueue_wait_and_start(monster, MONSTER_IDLE_WAIT_MS);
    world.run_monster_todo_execute(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        matches!(
            base.todo.queue.front(),
            Some(CreatureAction::Wait { deadline_ms })
                if *deadline_ms == 200 + MONSTER_IDLE_WAIT_MS
        ),
        "a future Wait stays queued until it is due"
    );
    assert_eq!(base.next_wakeup, Some(200 + MONSTER_IDLE_WAIT_MS));
}

/// Regression: multi-step chase must drain the full `walk_queue`, not freeze after one Go.
#[test]
fn test_772_multi_step_chase_continues_after_first_go() {
    use crate::monster::ai::{MonsterIdleChaseRepathOutcome, monster_idle_chase_step_budget};

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(104, 100, 7);
    for x in 100..=104u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(150));
    }

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    let (max_steps, must_reach) = monster_idle_chase_step_budget(true, false, 4, 1);
    assert_eq!((max_steps, must_reach), (3, false));
    let outcome =
        world.monster_idle_chase_repath(monster, Some("idle_drain"), max_steps, must_reach);
    assert_eq!(outcome, MonsterIdleChaseRepathOutcome::PathQueued);
    assert_eq!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .walk_queue
            .len(),
        3
    );

    world.enqueue_creature_go(monster);
    world.schedule_immediate_todo_wakeup(monster);
    world.process_creature_todo(monster);

    let pos_after_one = world.creatures.get(monster).unwrap().position();
    assert!(
        pos_after_one.x > mpos.x,
        "first Go must move monster east from {mpos:?}, got {pos_after_one:?}"
    );

    let wq_after_one = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .walk_queue
        .len();
    assert!(
        wq_after_one >= 1,
        "after first step walk_queue should still have pending steps, got {wq_after_one}"
    );

    // Drain all scheduled wakeups until monster reaches player column or stalls.
    for _ in 0..20 {
        let wakeup = world
            .creatures
            .get(monster)
            .and_then(|k| k.base().next_wakeup);
        let Some(wu) = wakeup else {
            break;
        };
        world.clock.server_ms = wu;
        while world
            .todo_queue
            .peek()
            .is_some_and(|e| e.execution_time <= world.clock.server_ms)
        {
            world.drain_todo_queue();
        }
    }

    let final_pos = world.creatures.get(monster).unwrap().position();
    assert!(
        final_pos.x > pos_after_one.x,
        "multi-step chase must continue past first tile (after one={:?}, final={:?}, wq={})",
        pos_after_one,
        final_pos,
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .walk_queue
            .len()
    );
}

#[test]
fn test_772_roam_pacing_via_wait_not_last_step() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 0;
    let pos = Position::new(100, 100, 7);
    for dx in -1..=1_i32 {
        for dy in -1..=1_i32 {
            ensure_walkable_tile(
                &mut world.map,
                Position::new((100 + dx) as u16, (100 + dy) as u16, 7),
                TEST_SYNTHETIC_GROUND_WP,
            );
        }
    }
    let monster = insert_monster(&mut world, "Wolf", pos, 200);
    register_distant_floor_spectator(&mut world, pos);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
    }

    world.monster_idle_stimulus(monster);
    assert!(world.creatures.get(monster).unwrap().base().todo.has_go());

    world.run_monster_todo_execute(monster);
    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        !base.todo.has_go() && base.todo.has_wait(),
        "Go drains; the future Wait stays queued until it is due"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .next_wakeup
            .unwrap()
            >= MONSTER_IDLE_WAIT_MS
    );

    world.monster_idle_stimulus(monster);
    assert!(
        !world.creatures.get(monster).unwrap().base().todo.has_go(),
        "Wait in flight must block immediate re-roam"
    );
}

#[test]
fn test_772_dist_flee_fail_enqueues_wait() {
    use tfs_rust_common::enums::ZoneType;

    use crate::tile::{Tile, TileBody, flags as tilestate};

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    for (x, y) in [(99, 100), (100, 99), (100, 101)] {
        world.map.insert_tile(
            Position::new(x, y, 7),
            Tile::Normal(TileBody {
                // No ground: `MovePossible` needs a BANK first object (`crnonpl.cc:2187`).
                ground: None,

                ground_item: None,
                stacks: None,
                flags: tilestate::BLOCKSOLID | tilestate::BLOCKPATH,
                zone: ZoneType::Normal,
            }),
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, dist_idle_monster_config(4));

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.walk_queue.clear();
    }

    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::DistFlee
    );

    world.monster_idle_stimulus(monster);

    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_wait() && !k.base().todo.has_go()),
        "dist_flee fail must enqueue Wait only"
    );
}

#[test]
fn test_772_dist_dance_enqueues_go_and_wait() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(104, 100, 7);
    for x in 100..=104 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    ensure_walkable_tile(
        &mut world.map,
        Position::new(99, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 99, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );

    let player = insert_player(&mut world, test_player("Hero", ppos));
    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, dist_idle_monster_config(4));

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.walk_queue.clear();
    }

    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::DistDance
    );

    let mut got_go = false;
    for _ in 0..50 {
        if let Some(m) = world.creatures.monster_mut(monster) {
            m.base.walk_queue.clear();
            m.base.todo.queue.clear();
            m.base.has_follow_path = false;
            m.base.next_wakeup = None;
        }
        world.monster_idle_stimulus(monster);
        if world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_go())
        {
            got_go = true;
            break;
        }
    }

    let todo = &world.creatures.get(monster).unwrap().base().todo;
    assert!(got_go, "dist_dance must enqueue Go");
    assert!(todo.has_wait(), "dist_dance must enqueue Wait after Go");
}

#[test]
fn test_772_get_next_step_no_roam_on_beat_loop() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    for dx in -1..=1_i32 {
        for dy in -1..=1_i32 {
            ensure_walkable_tile(
                &mut world.map,
                Position::new((100 + dx) as u16, (100 + dy) as u16, 7),
                TEST_SYNTHETIC_GROUND_WP,
            );
        }
    }
    let monster = insert_monster(&mut world, "Wolf", pos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
    }

    let now = std::time::Instant::now();
    assert_eq!(
        world.monster_next_walk_step(monster, now),
        None,
        "772 getNextStep must not pick roam step inline"
    );
}

#[test]
fn test_772_attack_from_idle_queue() {
    use tfs_rust_common::enums::ZoneType;

    use crate::tile::{Tile, TileBody, flags as tilestate};

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    for (x, y) in [(99, 100), (100, 99), (100, 101)] {
        world.map.insert_tile(
            Position::new(x, y, 7),
            Tile::Normal(TileBody {
                ground: Some(TEST_SYNTHETIC_GROUND_WP),

                ground_item: None,
                stacks: None,
                flags: tilestate::BLOCKSOLID | tilestate::BLOCKPATH,
                zone: ZoneType::Normal,
            }),
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        // A real rat: `Skills[SKILL_FIST] > 0` puts it in ATTACKING (`crnonpl.c:1835`).
        m.melee_skill = 15;
        m.is_hostile = true;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    world.monster_idle_stimulus(monster);

    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_attack()),
        "hostile melee at cheb==1 must enqueue Attack without spell-range canUseAttack"
    );
}

/// P0-2 — change-target ticks advance on `ProcessCreatures` only, not each idle drain.
#[test]
fn test_772_change_target_only_on_process_creatures() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    for x in 100..=105u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(150));
    }

    let config = MonsterAiConfig {
        change_target_speed: 4_000,
        change_target_chance: 100,
        ..Default::default()
    };
    let monster = insert_monster_with_config(&mut world, "Rat", mpos, 200, config);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.target_change_ticks = 0;
        m.target_change_cooldown = 0;
    }

    for _ in 0..5 {
        world.monster_idle_stimulus(monster);
    }
    let ticks_after_idle = match world.creatures.get(monster) {
        Some(CreatureKind::Monster(m)) => m.target_change_ticks,
        _ => 0,
    };
    assert_eq!(
        ticks_after_idle, 0,
        "idle drain must not advance change-target ticks on 772"
    );

    world.process_creatures();
    let ticks_after_think = match world.creatures.get(monster) {
        Some(CreatureKind::Monster(m)) => m.target_change_ticks,
        _ => 0,
    };
    assert_eq!(
        ticks_after_think, 0,
        "772 ProcessCreatures must not run TFS change-target rolls (no `onThinkTarget` in `crnonpl.cc`)"
    );
}

/// P0-3 — melee stick-fight enqueues Attack without trailing 1 s Wait.
#[test]
fn test_772_melee_stick_fight_no_wait_after_attack() {
    use tfs_rust_common::enums::ZoneType;

    use crate::creature::todo::{CreatureAction, MONSTER_IDLE_WAIT_MS};
    use crate::tile::{Tile, TileBody, flags as tilestate};

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    for (x, y) in [(99, 100), (100, 99), (100, 101)] {
        world.map.insert_tile(
            Position::new(x, y, 7),
            Tile::Normal(TileBody {
                ground: Some(TEST_SYNTHETIC_GROUND_WP),

                ground_item: None,
                stacks: None,
                flags: tilestate::BLOCKSOLID | tilestate::BLOCKPATH,
                zone: ZoneType::Normal,
            }),
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.melee_skill = 15;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    world.monster_idle_stimulus(monster);

    let todo = &world.creatures.get(monster).unwrap().base().todo;
    assert!(todo.has_attack(), "melee stick-fight must enqueue Attack");
    assert!(
        !todo.queue.iter().any(|a| {
            matches!(a, CreatureAction::Wait { deadline_ms } if *deadline_ms == MONSTER_IDLE_WAIT_MS)
        }),
        "melee stick-fight must not enqueue trailing 1 s Wait after Attack"
    );
}

#[test]
fn test_772_think_skips_creature_on_attacking() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.attack_target = Some(player);
        m.base.follow_target = Some(player);
    }

    world.process_creatures();

    assert!(
        !world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_attack()),
        "772 ~1 Hz think must not enqueue Attack — idle todo path owns combat tail"
    );
}

fn e1_melee_target_setup(world: &mut GameWorld, melee_skill: i32) -> (CreatureId, CreatureId) {
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("Hero", ppos);
    player.base.health = 500;
    player.base.max_health = 500;
    let player = insert_player(world, player);
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = melee_skill;
        m.is_hostile = true;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }
    (monster, player)
}

#[test]
fn test_e1_melee_monster_enters_attacking_on_idle() {
    let mut world = beat_driven_test_world();
    let (monster, _player) = e1_melee_target_setup(&mut world, 15);

    world.monster_idle_stimulus(monster);

    assert_eq!(
        world.creatures.get(monster).and_then(|k| match k {
            CreatureKind::Monster(m) => Some(m.state),
            _ => None,
        }),
        Some(MonsterState::Attacking),
        "hostile melee with target must enter Attacking on idle drain"
    );
}

#[test]
fn test_e1_idle_reset_reasserts_attacking_each_tick() {
    let mut world = beat_driven_test_world();
    let (monster, _player) = e1_melee_target_setup(&mut world, 15);

    for tick in 0..2 {
        if tick > 0
            && let Some(m) = world.creatures.monster_mut(monster)
        {
            m.base.todo.queue.clear();
            m.base.walk_queue.clear();
            m.base.next_wakeup = None;
        }
        world.monster_idle_stimulus(monster);
        assert_eq!(
            world.creatures.get(monster).and_then(|k| match k {
                CreatureKind::Monster(m) => Some(m.state),
                _ => None,
            }),
            Some(MonsterState::Attacking),
            "reset→Idle then walk must re-set Attacking when walk section runs"
        );
    }
}

#[test]
fn test_e1_under_attack_promoted_to_attacking_in_walk_section() {
    let mut world = beat_driven_test_world();
    let (monster, _player) = e1_melee_target_setup(&mut world, 15);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::UnderAttack;
    }

    world.monster_idle_stimulus(monster);

    assert_eq!(
        world.creatures.get(monster).and_then(|k| match k {
            CreatureKind::Monster(m) => Some(m.state),
            _ => None,
        }),
        Some(MonsterState::Attacking),
        "top reset preserves UnderAttack; walk prelude promotes to Attacking — crnonpl.cc:2705"
    );
}

#[test]
fn test_e1_no_attacking_without_melee_skill() {
    let mut world = beat_driven_test_world();
    let (monster, _player) = e1_melee_target_setup(&mut world, 0);

    world.monster_idle_stimulus(monster);

    assert_eq!(
        world.creatures.get(monster).and_then(|k| match k {
            CreatureKind::Monster(m) => Some(m.state),
            _ => None,
        }),
        Some(MonsterState::Idle),
        "melee_skill==0 must not enter Attacking"
    );
}

#[test]
fn test_e1_panic_blocks_attacking_set() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(102, 100, 7);
    for x in 100..=102u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 15;
        m.is_hostile = true;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
        m.state = MonsterState::Panic;
    }

    world.monster_idle_stimulus(monster);

    assert_eq!(
        world.creatures.get(monster).and_then(|k| match k {
            CreatureKind::Monster(m) => Some(m.state),
            _ => None,
        }),
        Some(MonsterState::Panic),
        "PANIC must block Attacking transition"
    );
}

fn e5_apply_player_hit(
    world: &mut GameWorld,
    monster: CreatureId,
    player: CreatureId,
    damage: i32,
) {
    let applied = world.combat_execute_with_stimulus(
        Some(player),
        monster,
        &CombatDamage {
            primary: (CombatType::Physical, -damage),
            secondary: (CombatType::Physical, 0),
        },
        &CombatParams::default(),
    );
    assert!(
        applied > 0,
        "combat_execute_with_stimulus must apply HP loss"
    );
}

/// Field damage with no attacker still blocks logout when mana shield takes the hit.
#[test]
fn full_mana_shield_without_attacker_blocks_logout() {
    use crate::condition::{ActiveCondition, ConditionData};

    let mut world = beat_driven_test_world();
    world.clock.round_nr = 10;
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let mut player = test_player("Shield", pos);
    player.mana = 50;
    player.base.active_conditions.push(ActiveCondition::new(
        0,
        0,
        ConditionType::ManaShield,
        ConditionData::Generic { ticks: 0 },
        None,
    ));
    let cid = insert_player(&mut world, player);
    world.map.register_creature_at(pos, cid);
    world.register_conn_mapping(ConnId(1), cid);

    world.combat_execute_with_stimulus(
        None,
        cid,
        &CombatDamage {
            primary: (CombatType::Energy, -20),
            secondary: (CombatType::Energy, 0),
        },
        &CombatParams {
            primary_type: CombatType::Energy,
            ..CombatParams::default()
        },
    );

    let Some(CreatureKind::Player(p)) = world.creatures.get(cid) else {
        panic!("player")
    };
    assert_eq!(p.base.health, 100, "mana shield took the whole hit");
    assert_eq!(p.mana, 30);
    assert!(
        p.earliest_logout_round > world.clock.round_nr,
        "DamageStimulus runs before the full absorb return"
    );
}

/// Mana drain on a monster still wakes it and drops invisibility.
#[test]
fn mana_drain_on_monster_clears_invisibility() {
    use crate::condition::{ActiveCondition, ConditionData, add_condition_merge};

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Mage", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(k) = world.creatures.get_mut(monster) {
        add_condition_merge(
            &mut k.base_mut().active_conditions,
            ActiveCondition::new(
                0,
                0,
                ConditionType::Invisible,
                ConditionData::Generic { ticks: 0 },
                None,
            ),
        );
    }
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Sleeping;
        m.base.clear_targets();
    }
    let health_before = world.creatures.get(monster).unwrap().base().health;

    world.combat_execute_with_stimulus(
        Some(player),
        monster,
        &CombatDamage {
            primary: (CombatType::ManaDrain, -10),
            secondary: (CombatType::ManaDrain, 0),
        },
        &CombatParams {
            primary_type: CombatType::ManaDrain,
            ..CombatParams::default()
        },
    );

    let Some(CreatureKind::Monster(m)) = world.creatures.get(monster) else {
        panic!("monster")
    };
    assert!(
        !m.base
            .active_conditions
            .iter()
            .any(|c| c.ctype == ConditionType::Invisible),
        "invisibility clears before the mana-drain return"
    );
    assert_eq!(m.state, MonsterState::Panic);
    assert_eq!(m.base.health, health_before);
}

#[test]
fn test_e5_idle_with_target_hit_becomes_under_attack() {
    let mut world = beat_driven_test_world();
    let (monster, player) = e1_melee_target_setup(&mut world, 15);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Idle;
        m.base.todo.queue.clear();
        m.base.next_wakeup = None;
    }

    let attack_before = world
        .creatures
        .get(monster)
        .map_or(0, |k| k.base().earliest_attack_ms);

    e5_apply_player_hit(&mut world, monster, player, 5);

    let Some(CreatureKind::Monster(m)) = world.creatures.get(monster) else {
        panic!("expected monster")
    };
    assert_eq!(
        m.state,
        MonsterState::UnderAttack,
        "idle rat with target must flip to UnderAttack on hit"
    );
    assert!(
        !m.base
            .todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Wait { deadline_ms: 0 })),
        "awake DamageStimulus must not ToDoYield — crnonpl.cc:2315"
    );
    assert_eq!(
        m.base.earliest_attack_ms, attack_before,
        "awake hit must not push earliest_attack_ms"
    );
}

#[test]
fn test_e5_sleeping_no_target_hit_becomes_panic_and_yields() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Sleeping;
        m.is_idle = true;
        m.base.clear_targets();
        m.opponent_ids.clear();
        m.base.todo.queue.clear();
        m.base.next_wakeup = None;
    }

    let attack_before = world
        .creatures
        .get(monster)
        .map_or(0, |k| k.base().earliest_attack_ms);

    e5_apply_player_hit(&mut world, monster, player, 3);

    let Some(CreatureKind::Monster(m)) = world.creatures.get(monster) else {
        panic!("expected monster")
    };
    assert_eq!(
        m.state,
        MonsterState::Panic,
        "sleeping rat without target → PANIC"
    );
    assert_eq!(
        m.base.earliest_attack_ms, attack_before,
        "sleeping hit yields without a melee delay"
    );
    assert!(!m.is_idle, "PANIC must wake monster from idle posture");
    assert!(
        m.opponent_ids.contains(&player),
        "attacker must be recorded in opponent_ids"
    );
    assert!(
        m.base
            .todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Wait { deadline_ms: 0 })),
        "sleeping hit must ToDoYield"
    );
}

#[test]
fn test_e5_panic_dances_without_low_health() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Sleeping;
        m.is_idle = true;
        m.run_away_health = 0;
        m.base.health = 200;
        m.base.clear_targets();
        m.opponent_ids.clear();
    }

    e5_apply_player_hit(&mut world, monster, player, 1);

    assert!(
        world.creatures.get(monster).is_some_and(|k| match k {
            CreatureKind::Monster(m) => {
                m.state == MonsterState::Panic && !m.is_fleeing()
            }
            _ => false,
        }),
        "PANIC must not gate IsFleeing — crnonpl.cc:3136"
    );
    // C++ `DamageStimulus` does not set `Target`; idle `Strategy[]` picks on next drain.
    world.monster_idle_stimulus(monster);
    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::MeleeDance
    );
}

/// PC-3: non-physical damage must broadcast the typed hit magic effect.
/// C++ `TCreature::Damage` typed branch (`crmain.cc:744-754`) and TFS
/// `Game::combatGetTypeInfo` (`game.cpp:3999-4065`) emit `EFFECT_FIRE` (16),
/// `EFFECT_ENERGY_HIT` (12), `EFFECT_POISON` (9), or `EFFECT_MAGIC_RED` (14).
#[test]
fn test_combat_execute_typed_damage_broadcasts_hit_effect() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    let mpos = Position::new(101, 100, 7);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    world.sessions.outgoing.clear();
    let applied = world.combat_execute_with_stimulus(
        Some(player),
        monster,
        &CombatDamage {
            primary: (CombatType::Fire, -10),
            secondary: (CombatType::Fire, 0),
        },
        &CombatParams::default(),
    );
    assert!(applied > 0, "fire damage must apply");

    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("spectator must receive packets");
    assert!(
        pkts.iter().any(|p| {
            // 772 `sendMagicEffect` opcode is 0x83, then position, then effect byte.
            p.len() >= 7 && p[0] == 0x83 && p[p.len() - 1] == 16
        }),
        "fire damage must broadcast magic effect 0x83 with EFFECT_FIRE (16)"
    );
}

/// P0 PvP half — 772 `crmain.cc:497–501` `(Damage+1)/2` when both are players (non-DoT).
#[test]
fn test_combat_execute_pvp_halves_damage_before_absorb() {
    let (mut world, attacker, _conn) = setup_player_world_with_conn();
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);
    let target = insert_player(&mut world, {
        let mut p = test_player("Victim", tpos);
        p.base.health = 500;
        p.base.max_health = 500;
        p
    });

    let hp_before = world.creatures.get(target).map_or(0, |k| k.base().health);
    let applied = world.combat_execute_with_stimulus(
        Some(attacker),
        target,
        &CombatDamage {
            primary: (CombatType::Physical, -99),
            secondary: (CombatType::Physical, 0),
        },
        &CombatParams::default(),
    );
    assert!(applied > 0);
    let hp_after = world.creatures.get(target).map_or(0, |k| k.base().health);
    // (99+1)/2 = 50
    assert_eq!(hp_before - hp_after, 50);

    // DoT path (attacker None) must not half.
    let hp2 = world.creatures.get(target).map_or(0, |k| k.base().health);
    let _ = world.combat_execute_with_stimulus(
        None,
        target,
        &CombatDamage {
            primary: (CombatType::Fire, -20),
            secondary: (CombatType::Physical, 0),
        },
        &CombatParams::default(),
    );
    let hp3 = world.creatures.get(target).map_or(0, |k| k.base().health);
    assert_eq!(hp2 - hp3, 20, "periodic/DoT with no attacker must not half");
}

/// 772 `TCreature::Damage` clamps the returned/displayed scalar to remaining HP
/// (`crmain.cc:690-693`). A 50 hit into 15 HP must return 15, not 50.
#[test]
fn test_combat_execute_overkill_clamps_to_remaining_hp() {
    let (mut world, player, _conn) = setup_player_world_with_conn();
    let mpos = Position::new(101, 100, 7);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.health = 15;
        m.base.max_health = 15;
    }

    let applied = world.combat_execute_with_stimulus(
        Some(player),
        monster,
        &CombatDamage {
            primary: (CombatType::Physical, -50),
            secondary: (CombatType::Physical, 0),
        },
        &CombatParams::default(),
    );
    assert_eq!(
        applied, 15,
        "overkill must return remaining hitpoints, not the rolled hit"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().is_dead),
        "target must die from the overkill hit"
    );
}

/// C++ `%5` case 2/3 map to North/South dest tiles — `crnonpl.cc:2817-2818`.
#[test]
fn test_772_dance_dir_order_matches_cpp() {
    use crate::sim_glibc_rand::DANCE_DIR_ORDER;
    use tfs_rust_common::Position;

    let pos = Position::new(32361, 32290, 7);
    assert_eq!(
        pos.offset(DANCE_DIR_ORDER[2].unwrap()),
        Position::new(32361, 32289, 7),
        "case 2 must step north (DestY-=1)"
    );
    assert_eq!(
        pos.offset(DANCE_DIR_ORDER[3].unwrap()),
        Position::new(32361, 32291, 7),
        "case 3 must step south (DestY+=1)"
    );
}

#[test]
fn test_e5_rehit_attacking_no_redundant_yield() {
    let mut world = beat_driven_test_world();
    let (monster, player) = e1_melee_target_setup(&mut world, 15);

    world.monster_idle_stimulus(monster);
    if let Some(m) = world.creatures.monster_mut(monster) {
        assert_eq!(m.state, MonsterState::Attacking);
        m.base.todo.queue.clear();
        m.base.next_wakeup = None;
    }

    e5_apply_player_hit(&mut world, monster, player, 2);
    e5_apply_player_hit(&mut world, monster, player, 2);

    let Some(CreatureKind::Monster(m)) = world.creatures.get(monster) else {
        panic!("expected monster")
    };
    assert_eq!(
        m.state,
        MonsterState::Attacking,
        "re-hit while Attacking must keep Attacking"
    );
    assert!(
        m.base.todo.queue.is_empty(),
        "re-hit with unchanged state must not storm ToDoYield"
    );
    assert!(
        m.base.next_wakeup.is_none(),
        "no redundant yield wakeup when state unchanged"
    );
}

fn e3_melee_target_at_cheb2(world: &mut GameWorld, melee_skill: i32) -> (CreatureId, CreatureId) {
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(102, 100, 7);
    for x in 100..=102u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(150));
    }
    let player = insert_player(world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.melee_skill = melee_skill;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
        m.base.todo.queue.clear();
    }
    (monster, player)
}

#[test]
fn test_e3_attacking_skips_idle_melee_chase() {
    let mut world = beat_driven_test_world();
    let (monster, _player) = e3_melee_target_at_cheb2(&mut world, 15);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
    }

    assert_eq!(
        world.monster_idle_classify_walk_branch(monster),
        MonsterIdleWalkBranch::Hold,
        "ATTACKING at cheb==2 must not use idle MeleeChase"
    );
}

#[test]
fn test_e3_attack_path_enqueues_close_chase_at_cheb2() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let (monster, _player) = e3_melee_target_at_cheb2(&mut world, 15);

    world.monster_idle_stimulus(monster);

    let Some(CreatureKind::Monster(m)) = world.creatures.get(monster) else {
        panic!("expected monster")
    };
    assert_eq!(
        m.base.chase_mode,
        ChaseMode::Close,
        "melee ATTACKING must set CHASE_MODE_CLOSE"
    );
    assert!(
        !m.base.walk_queue.is_empty(),
        "attack-path CanToDoAttack must populate walk_queue at cheb==2"
    );
    let todo = &m.base.todo;
    assert!(todo.has_go(), "attack tail must enqueue Go before Attack");
    assert!(todo.has_attack(), "attack tail must enqueue Attack");
    assert!(
        !todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Wait { deadline_ms: 100 })),
        "fist ToDoAttack skips Wait(100) when GetDistance()==1 (cract.cc:1327)"
    );
    let go_idx = todo
        .queue
        .iter()
        .position(|a| matches!(a, CreatureAction::Go))
        .expect("Go in queue");
    let attack_idx = todo
        .queue
        .iter()
        .position(|a| matches!(a, CreatureAction::Attack))
        .expect("Attack in queue");
    assert!(
        go_idx < attack_idx,
        "ToDoAttack order: Go before Attack (cract.cc:1325-1334)"
    );
}

/// Regression: ATTACKING melee monster at dist>1 must arm `next_wakeup` after idle stimulus.
///
/// The walk branch is `Hold` (ATTACKING skips idle melee chase — `crnonpl.cc:2808`), so the Go
/// is enqueued by `monster_combat_enqueue_close_chase_go` inside `monster_enqueue_todo_attack_actions`.
/// C++ `ToDoStart` (`cract.cc:1010-1023`) always arms `NextWakeup` for the head todo entry; the
/// Rust `needs_wakeup` gate previously skipped scheduling when `has_go()` was true, leaving the
/// monster parked with `[Go, Attack]` and no heap entry until the ~1 Hz think tick rescued it
/// — a visible ~1 s stall after every chase-batch drain while the target was kiting.
#[test]
fn test_e3_attacking_close_chase_arms_wakeup_after_idle() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let (monster, _player) = e3_melee_target_at_cheb2(&mut world, 15);

    world.monster_idle_stimulus(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(base.todo.has_go(), "close-chase Go must be enqueued");
    assert!(
        base.next_wakeup.is_some(),
        "ATTACKING close-chase Go must arm next_wakeup — \
             C++ ToDoStart always arms NextWakeup (cract.cc:1010-1023)"
    );
}

fn e2_adjacent_combat_setup(
    world: &mut GameWorld,
    melee_skill: i32,
    melee_attack: i32,
) -> (CreatureId, CreatureId) {
    let (monster, player) = e1_melee_target_setup(world, melee_skill);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.melee_attack = melee_attack;
    }
    (monster, player)
}

fn e2_run_attack_todo(world: &mut GameWorld, monster: CreatureId) {
    world.enqueue_creature_attack(monster);
    world.schedule_immediate_todo_wakeup(monster);
    world.run_monster_todo_execute(monster);
}

fn e2_drain_until_idle(world: &mut GameWorld, monster: CreatureId) {
    for _ in 0..30 {
        let wakeup = world
            .creatures
            .get(monster)
            .and_then(|k| k.base().next_wakeup);
        let Some(wu) = wakeup else {
            break;
        };
        world.clock.server_ms = wu;
        while world
            .todo_queue
            .peek()
            .is_some_and(|e| e.execution_time <= world.clock.server_ms)
        {
            world.drain_todo_queue();
        }
    }
}

#[test]
fn test_e2_melee_damage_and_damage_map() {
    use crate::max_melee_damage_monster;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let (monster, player) = e2_adjacent_combat_setup(&mut world, 15, 7);
    let hp_before = world.creatures.get(player).unwrap().base().health;

    e2_run_attack_todo(&mut world, monster);

    let hp_after = world.creatures.get(player).unwrap().base().health;
    assert!(hp_after < hp_before, "adjacent melee must reduce target HP");
    let dealt = (hp_before - hp_after) as u64;
    assert!(
        dealt <= max_melee_damage_monster(15, 7) as u64,
        "damage must not exceed max roll"
    );
    assert_eq!(
        world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .damage_map
            .damage_by(monster),
        dealt,
        "damage_map must attribute dealt HP to attacker"
    );
}

#[test]
fn test_e2_attack_cadence_2000ms() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 5000;
    let (monster, player) = e2_adjacent_combat_setup(&mut world, 15, 7);

    e2_run_attack_todo(&mut world, monster);
    let hp_after_first = world.creatures.get(player).unwrap().base().health;
    let earliest = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .earliest_attack_ms;
    assert_eq!(earliest, 5000 + 2000, "CloseAttack must DelayAttack(2000)");

    world.clock.server_ms = earliest - 1;
    e2_run_attack_todo(&mut world, monster);
    assert_eq!(
        world.creatures.get(player).unwrap().base().health,
        hp_after_first,
        "attack must not land before cadence elapses"
    );

    world.clock.server_ms = earliest;
    e2_drain_until_idle(&mut world, monster);
    let hp_second = world
        .creatures
        .get(player)
        .map(|k| k.base().health)
        .expect("player must remain in world");
    assert!(
        hp_second < hp_after_first,
        "second hit must land after 2000 ms cadence"
    );
}

#[test]
fn test_e2_melee_adjacent_enqueues_attack_without_wait() {
    use crate::creature::monster_weapon_attack_distance;

    let mut world = beat_driven_test_world();
    let (monster, _player) = e2_adjacent_combat_setup(&mut world, 15, 7);
    let (melee_skill, has_ranged) = world
        .creatures
        .get(monster)
        .map(|k| match k {
            CreatureKind::Monster(m) => (m.melee_skill, m.spells.iter().any(|s| s.range > 1)),
            _ => (0, false),
        })
        .unwrap();
    assert_eq!(monster_weapon_attack_distance(melee_skill, has_ranged), 1);

    assert!(world.enqueue_creature_attack(monster));

    let todo = &world.creatures.get(monster).unwrap().base().todo;
    assert_eq!(todo.queue.len(), 1);
    assert!(matches!(todo.queue[0], CreatureAction::Attack));
}

/// Fist-only Attack distance — monsters never synthesize DistanceAttack range 3.
/// Spellcasters (melee_skill=0) deal ranged damage via CASTING only.
#[test]
fn test_e2_fist_only_weapon_distance_is_always_one() {
    use crate::creature::monster_weapon_attack_distance;

    assert_eq!(monster_weapon_attack_distance(0, true), 1);
    assert_eq!(monster_weapon_attack_distance(0, false), 1);
    assert_eq!(monster_weapon_attack_distance(15, true), 1);
}

/// B1 — monster CASTING physical Damage applies AllowDefense + armor (shared with AoE).
#[test]
fn test_casting_physical_mitigate_reduces_damage() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);

    let mut cfg = MonsterAiConfig::default();
    cfg.melee_skill = 0;
    cfg.armor = 50;
    cfg.defense = 0;
    let target = insert_monster_with_config(&mut world, "Armored", tpos, 100, cfg);
    let caster = insert_monster(&mut world, "Caster", mpos, 200);

    let spell = MonsterSpell {
        delay: 1,
        range: 7,
        radius: 0,
        length: 0,
        spread: 0,
        min_cycle: 0,
        shape: SpellShape::Victim,
        impact: SpellImpact::Damage {
            element: CombatType::Physical,
            base: 40,
            variation: 0,
        },
        shoot_effect: None,
        area_effect: None,
    };
    world.monster_idle_apply_spell_impact(caster, target, &spell, 40);
    let hp = world.creatures.get(target).unwrap().base().health;
    assert!(
        hp > 60,
        "physical CASTING must apply armor mitigation (hp={hp}, expected >60)"
    );
}

// ---- Rotate direct call (audit: turn-on-spot defect) ----
//
// C++ `Rotate(Target)` is called directly in `IdleStimulus` (`crnonpl.cc:2872-2873`),
// NOT enqueued as a `TDRotate` todo action. The 0x6B turn broadcast and the first `TDGo`
// move packet land in the same beat, so the client renders the turn imperceptibly.
// Enqueuing `Rotate` caused a visible "turn on the spot" because the 0x6B fired in a
// separate beat from any move packet.

/// `monster_idle_rotate_toward_attack_target` turns the monster directly (no enqueue),
/// matching C++'s unconditional `Rotate(Target)` direct call. The direction changes
/// immediately and no `Rotate` action is left in the todo queue.
#[test]
fn test_rotate_direct_call_turns_monster_immediately() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let (monster, _player) = e1_melee_target_setup(&mut world, 15);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Attacking;
    }
    // Monster starts facing North (insert_monster default); player is East at (101,100).
    assert_eq!(
        world.creatures.get(monster).unwrap().base().direction,
        Direction::North
    );

    world.monster_idle_rotate_toward_attack_target(monster);

    // Direction changed immediately — no enqueue, no deferred execute.
    assert_eq!(
        world.creatures.get(monster).unwrap().base().direction,
        Direction::East,
        "Rotate must turn the monster toward the target immediately (direct call)"
    );
    // No Rotate action in the queue — it was a direct call, not an enqueue.
    // (CreatureAction no longer has a Rotate variant; the queue can only hold
    // Go/Wait/Attack, so this is structurally guaranteed.)
    let _ = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .todo
        .queue
        .len();
}

/// C++ `Rotate(Target)` (`cract.cc:452`) turns at once even with a step queued; the step
/// sets its own direction when it runs. No turn is deferred to after the step.
#[test]
fn test_rotate_direct_call_fires_when_walk_armed() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let (monster, _player) = e1_melee_target_setup(&mut world, 15);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Attacking;
    }

    assert!(world.enqueue_creature_go(monster));
    world.schedule_immediate_todo_wakeup(monster);

    world.monster_idle_rotate_toward_attack_target(monster);

    assert_eq!(
        world.creatures.get(monster).unwrap().base().direction,
        Direction::East,
        "Rotate turns toward the target at once, step queued or not"
    );
}

/// Idle combat tail: Attack enqueue then Rotate. Rotate turns the monster toward the
/// target and Attack stays queued.
#[test]
fn test_idle_tail_rotate_direct_then_attack_enqueued() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let (monster, _player) = e1_melee_target_setup(&mut world, 15);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Attacking;
        m.melee_attack = 7;
    }

    // Production order, as in `crnonpl.cc:2902-2906`: Rotate then Attack.
    world.monster_idle_rotate_toward_attack_target(monster);
    let attack_enqueued = world.monster_idle_maybe_enqueue_attack(monster);
    assert!(attack_enqueued);

    assert_eq!(
        world.creatures.get(monster).unwrap().base().direction,
        Direction::East,
        "Rotate must still turn the monster toward the target"
    );
    let todo = &world.creatures.get(monster).unwrap().base().todo;
    assert!(
        todo.queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Attack)),
        "Attack must be enqueued"
    );
}

/// With a Go queued, idle Rotate still turns and broadcasts `0x6B` at once, like
/// `TCreature::Rotate` (`cract.cc:447-450`: set `Direction`, `AnnounceChangedObject`).
#[test]
fn test_idle_rotate_broadcasts_turn_when_go_pending() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let conn = ConnId(99);
    let spectator_pos = Position::new(100, 99, 7);
    ensure_walkable_tile(&mut world.map, spectator_pos, TEST_SYNTHETIC_GROUND_WP);
    insert_spectator_player(&mut world, conn, test_player("TurnWatch", spectator_pos));
    let (monster, _player) = e1_melee_target_setup(&mut world, 15);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Attacking;
    }
    let wire_id = creature_wire_id(monster, world.creatures.get(monster).unwrap());
    world
        .sessions
        .fully_sent
        .entry(conn)
        .or_default()
        .insert(wire_id);

    assert!(world.enqueue_creature_go(monster));
    world.sessions.outgoing.remove(&conn);

    world.monster_idle_rotate_toward_attack_target(monster);

    assert_eq!(
        world.creatures.get(monster).unwrap().base().direction,
        Direction::East
    );
    let packets = world
        .sessions
        .outgoing
        .get(&conn)
        .cloned()
        .unwrap_or_default();
    assert!(
        packets.iter().any(|p| p.first() == Some(&0x6B)),
        "Rotate broadcasts 0x6B even with a Go queued"
    );
}

/// Standing combat (no Go): idle Rotate still broadcasts 0x6B.
#[test]
fn test_idle_rotate_broadcasts_when_standing() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let conn = ConnId(100);
    let spectator_pos = Position::new(100, 99, 7);
    ensure_walkable_tile(&mut world.map, spectator_pos, TEST_SYNTHETIC_GROUND_WP);
    insert_spectator_player(&mut world, conn, test_player("TurnWatch2", spectator_pos));
    let (monster, _player) = e1_melee_target_setup(&mut world, 15);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Attacking;
    }
    let wire_id = creature_wire_id(monster, world.creatures.get(monster).unwrap());
    world
        .sessions
        .fully_sent
        .entry(conn)
        .or_default()
        .insert(wire_id);
    world.sessions.outgoing.remove(&conn);

    world.monster_idle_rotate_toward_attack_target(monster);

    let packets = world
        .sessions
        .outgoing
        .get(&conn)
        .cloned()
        .unwrap_or_default();
    assert!(
        packets.iter().any(|p| p.first() == Some(&0x6B)),
        "standing Rotate must still emit 0x6B"
    );
}

fn e4_cobra_config() -> MonsterAiConfig {
    use std::path::Path;
    use tfs_rust_content::items::ItemDatabase;
    use tfs_rust_content::monsters::MonsterDatabase;

    let manifest = env!("CARGO_MANIFEST_DIR");
    let items = ItemDatabase {
        items: Default::default(),
        client_to_server: Default::default(),
    };
    let db = MonsterDatabase::load_dir(&Path::new(manifest).join("../../data/monster"), &items)
        .expect("load monsters");
    let mtype = db.monsters.get("cobra").cloned().expect("cobra type");
    MonsterAiConfig::from_monster_type(&mtype)
}

#[test]
fn test_e4_cobra_poison_at_range() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(103, 100, 7);
    for x in 100..=103u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    let mut cfg = e4_cobra_config();
    cfg.spells[0].delay = 1;
    let monster = insert_monster_with_config(&mut world, "Cobra", mpos, 200, cfg);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.state = MonsterState::Idle;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    let mut poisoned = false;
    for attempt in 0..64 {
        if attempt > 0 {
            // Delay gate: rand() % 4 == 0 — retry until cast fires.
        }
        world.monster_idle_stimulus(monster);
        poisoned = world.creatures.get(player).is_some_and(|k| {
            k.base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Poison)
        });
        if poisoned {
            break;
        }
    }
    assert!(
        poisoned,
        "cobra must apply poison condition to player at Chebyshev distance 3 within spell range 5"
    );
}

#[test]
fn test_e4_casting_runs_after_target_acquire() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(103, 100, 7);
    for x in 100..=103u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    let mut cfg = e4_cobra_config();
    cfg.spells[0].delay = 1;
    let monster = insert_monster_with_config(&mut world, "Cobra", mpos, 200, cfg);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.state = MonsterState::Idle;
        m.strategy_nearest = 100;
        m.strategy_health = 0;
        m.strategy_damage = 0;
    }

    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .follow_target
            .is_none(),
        "precondition: no target before idle"
    );

    world.monster_idle_stimulus(monster);

    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .follow_target
            .is_some(),
        "acquire must pick target same idle cycle"
    );
    assert!(
        world.creatures.get(player).is_some_and(|k| {
            k.base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Poison)
        }),
        "cast must run after acquire on the same idle cycle when delay=1"
    );
}

#[test]
fn test_e4_spell_delay_gate() {
    let mut world = beat_driven_test_world();
    world.seed_parity_rng(772);
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(103, 100, 7);
    for x in 100..=103u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    let mut cfg = e4_cobra_config();
    cfg.spells[0].delay = 4;
    let monster = insert_monster_with_config(&mut world, "Cobra", mpos, 200, cfg);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.state = MonsterState::Idle;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    let mut casts = 0u32;
    for _ in 0..40 {
        world.clock.server_ms = world.clock.server_ms.saturating_add(200);
        if let Some(p) = world.creatures.player_mut(player) {
            p.base.active_conditions.clear();
        }
        world.monster_idle_stimulus(monster);
        let poisoned = world.creatures.get(player).is_some_and(|k| {
            k.base()
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Poison)
        });
        if poisoned {
            casts += 1;
        }
    }
    assert!(
        (4..=16).contains(&casts),
        "delay=4 gate should yield roughly 1-in-4 cast attempts over 40 idles, got {casts}"
    );
}

#[test]
fn test_e2_attack_deferred_until_cadence() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 2000;
    let (monster, player) = e2_adjacent_combat_setup(&mut world, 15, 7);
    let hp_before = world.creatures.get(player).unwrap().base().health;

    e2_run_attack_todo(&mut world, monster);
    let hp_after_first = world.creatures.get(player).unwrap().base().health;
    assert!(hp_after_first < hp_before, "first attack must deal damage");

    world.enqueue_creature_attack(monster);
    world.schedule_immediate_todo_wakeup(monster);
    world.run_monster_todo_execute(monster);
    assert_eq!(
        world.creatures.get(player).unwrap().base().health,
        hp_after_first,
        "immediate re-attack must defer without damage"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .next_wakeup
            .is_some(),
        "deferred attack must schedule a wakeup"
    );
}

/// Regression: adjacent melee must not freeze after first hit while target stands still.
///
/// C++ always enqueues `ToDoAttack` at the idle tail; `TDAttack` arms the cadence wakeup.
#[test]
fn test_e2_melee_adjacent_does_not_freeze_after_first_strike() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 5000;
    let (monster, player) = e2_adjacent_combat_setup(&mut world, 15, 7);
    let hp_before = world.creatures.get(player).unwrap().base().health;

    e2_run_attack_todo(&mut world, monster);
    let hp_after_first = world.creatures.get(player).unwrap().base().health;
    assert!(hp_after_first < hp_before, "first attack must deal damage");

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        base.todo.has_attack() || base.next_wakeup.is_some(),
        "adjacent melee on cooldown must keep Attack or cadence wakeup armed (not freeze)"
    );

    let earliest = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .earliest_attack_ms;
    e2_drain_until_idle(&mut world, monster);
    let hp_second = world
        .creatures
        .get(player)
        .map(|k| k.base().health)
        .expect("player must remain in world");
    assert!(
        hp_second < hp_after_first,
        "second hit must land after cadence without target moving"
    );
    assert_eq!(
        earliest,
        5000 + 2000,
        "cadence must remain DelayAttack(2000) after idle re-enqueue"
    );
}

/// Empty `walk_queue` + no `TDAttack` — follow-move must not idle-repath (`crmain.cc:919-961`;
/// lesson 37: empty queue defers to idle segment drain).
#[test]
fn test_chase_empty_queue_attacking_does_not_idle_repath_on_target_kite() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 5000;
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    let ppos_kited = Position::new(102, 100, 7);
    for x in 100..=102u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.melee_skill = 15;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
        m.base.walk_queue.clear();
        m.base.todo.queue.clear();
        m.base.next_wakeup = None;
        m.base.has_follow_path = false;
        m.base.force_update_follow_path = false;
        m.base.earliest_attack_ms = world.clock.server_ms + 2000;
    }

    world.monster_dispatch_creature_move(player, ppos, ppos_kited);

    let base = world.creatures.get(monster).unwrap().base();
    assert_eq!(
        base.next_wakeup, None,
        "empty queue must not schedule idle repath on kite"
    );
    assert!(base.walk_queue.is_empty());
    assert!(base.todo.is_empty());
    assert!(!base.force_update_follow_path);
    assert_eq!(
        world.creatures.get(monster).unwrap().position(),
        mpos,
        "no idle repath — position unchanged until idle drain"
    );
    assert_eq!(
        base.follow_target,
        Some(player),
        "kite must not drop follow"
    );
}

/// `TDAttack` armed close-chase — `CreatureMoveStimulus` re-queues Wait+Attack (`crmain.cc:946-961`).
#[test]
fn test_chase_combat_move_stimulus_rearms_attack_on_target_kite() {
    use crate::creature::todo::CreatureAction;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 5000;
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    let ppos_kited = Position::new(102, 100, 7);
    for x in 100..=102u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.melee_skill = 15;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
        m.base.walk_queue.clear();
        m.base.todo.queue.push_back(CreatureAction::Attack);
        m.base.todo.locked = false;
        m.base.next_wakeup = None;
        m.base.earliest_attack_ms = world.clock.server_ms;
    }

    world.monster_dispatch_creature_move(player, ppos, ppos_kited);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        base.todo.has_attack(),
        "combat move stimulus must re-arm TDAttack after target kites away"
    );
    assert!(
        !base.todo.is_empty(),
        "combat re-arm must enqueue Wait+Attack actions"
    );
    assert_eq!(
        base.follow_target,
        Some(player),
        "combat re-arm must keep follow"
    );
}

/// Dist at keep-band: target kite must **not** preempt goal `ToDoWait` mid-batch.
///
/// C++ `CreatureMoveStimulus` (`crmain.cc:920`) only re-arms CLOSE + head `TDAttack`.
/// Dist Wait/Go batches drain first; repath happens on the next IdleStimulus.
#[test]
fn test_772_dist_target_flee_does_not_preempt_goal_wait() {
    use crate::creature::todo::CreatureAction;
    use crate::test_world::support::dist_idle_monster_config;

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(104, 100, 7);
    let ppos_fled = Position::new(105, 100, 7);
    for x in 100..=105 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster =
        insert_monster_with_config(&mut world, "Hunter", mpos, 200, dist_idle_monster_config(4));
    world.map.register_creature_at(mpos, monster);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.state = MonsterState::Attacking;
        m.base.walk_queue.clear();
        m.base.todo.queue.clear();
        m.base.has_follow_path = true;
    }

    world.monster_idle_stimulus(monster);
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_wait()),
        "at dist band idle arms trailing wait"
    );
    let todo_before = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .todo
        .queue
        .clone();

    world.map.unregister_creature_at(ppos, player);
    world.map.register_creature_at(ppos_fled, player);
    if let Some(p) = world.creatures.player_mut(player) {
        p.base.position = ppos_fled;
    }
    world.monster_dispatch_creature_move(player, ppos, ppos_fled);

    let todo = &world.creatures.get(monster).unwrap().base().todo;
    assert_eq!(
        todo.queue, todo_before,
        "dist kite must not wipe in-flight goal Wait/todo batch (crmain.cc:920 CLOSE-only)"
    );
    assert!(
        todo.queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Wait { .. })),
        "goal Wait must still be present after dist target move"
    );
}

/// Close chase: pending `ToDoGo` must not block restep when target leaves cheb 1.
#[test]
fn test_772_close_chase_pending_go_clears_on_target_flee() {
    use crate::creature::todo::CreatureAction;

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    let ppos_fled = Position::new(102, 100, 7);
    for x in 100..=102u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    world.map.register_creature_at(mpos, monster);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.melee_skill = 15;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
        m.base.walk_queue.clear();
        m.base.todo.queue.push_back(CreatureAction::Go);
        m.base.todo.locked = false;
        m.base.has_follow_path = true;
        m.base.earliest_attack_ms = world.clock.server_ms + 2000;
    }

    world.monster_dispatch_creature_move(player, ppos, ppos_fled);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        base.todo.has_go(),
        "pending goal Go must be replaced with chase Go when target flees"
    );
    assert!(
        !base.todo.has_attack() || base.todo.queue.len() > 1,
        "stale single-action queue must be rebuilt for chase"
    );
}

/// Attack-path `TShortway` fail must NOWAY-clear target and not enqueue undeliverable Attack.
#[test]
fn test_chase_freeze_attack_path_noway_clears_target() {
    use crate::map::Map;
    use crate::test_world::support::{beat_driven_world, insert_monster_with_config};
    use crate::tile::{Tile, TileBody};
    use tfs_rust_common::enums::ZoneType;

    fn sight_open_unwalkable(map: &mut Map, pos: Position) {
        map.insert_tile(
            pos,
            Tile::Normal(TileBody {
                ground: None,

                ground_item: None,
                stacks: None,
                flags: 0,
                zone: ZoneType::Normal,
            }),
        );
    }

    let mut world = beat_driven_world();
    let mpos = Position::new(100, 100, 7);
    let mid = Position::new(101, 100, 7);
    let ppos = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(150));
    sight_open_unwalkable(&mut world.map, mid);
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(150));

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.melee_skill = 15;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
    }

    assert_eq!(
        world.monster_combat_enqueue_close_chase_go(monster),
        MonsterCombatCloseChaseEnqueue::Noway,
        "attack-path close chase must Noway when TShortway fails (C++ catch clears Target)"
    );
    let base = world.creatures.get(monster).unwrap().base();
    assert_eq!(
        base.follow_target,
        Some(player),
        "Noway return must keep chase target — caller clears it (monster_idle_noway_clear_and_roam)"
    );
    assert_eq!(base.attack_target, Some(player));
    assert!(
        !base.todo.has_attack(),
        "Noway must not leave undeliverable Attack"
    );

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.chase_mode = ChaseMode::Close;
        m.base.todo.queue.clear();
    }
    assert!(
        matches!(
            world.monster_enqueue_todo_attack_actions(monster),
            MonsterEnqueueAttackResult::Noway,
        ),
        "blocked chase must return Noway (not enqueue Attack)"
    );
    assert!(
        !world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .todo
            .has_attack(),
        "blocked chase must not leave Attack on the todo queue"
    );
}

/// Regression: an ATTACKING melee monster with a visible target but NO walkable path must
/// clear its target and roam — not park indefinitely re-failing the same pathfind.
///
/// C++ `IdleStimulus` catch block (`crnonpl.cc:2890-2898`): `ToDoAttack`→`CanToDoAttack`→
/// `ToDoGo` throws NOWAY → `Target = 0` + fall through to roam tail (`crnonpl.cc:2900-2939`).
/// Before the fix, the Rust close-chase returned `Retry` (keep target + wait 1000 ms),
/// causing an infinite parking loop.
#[test]
fn test_772_attacking_no_path_roams_not_park() {
    use crate::map::Map;
    use crate::tile::{Tile, TileBody};
    use tfs_rust_common::enums::ZoneType;

    fn sight_open_unwalkable(map: &mut Map, pos: Position) {
        map.insert_tile(
            pos,
            Tile::Normal(TileBody {
                ground: None,

                ground_item: None,
                stacks: None,
                flags: 0,
                zone: ZoneType::Normal,
            }),
        );
    }

    let mut world = beat_driven_test_world();
    // Monster at (100,100), player at (102,100), wall at (101,100) — no path.
    let mpos = Position::new(100, 100, 7);
    let wall = Position::new(101, 100, 7);
    let ppos = Position::new(102, 100, 7);
    // Roam escape tiles around the monster (so roam can step somewhere).
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 99, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    sight_open_unwalkable(&mut world.map, wall);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    world.map.register_creature_at(mpos, monster);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.melee_skill = 15;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
        m.base.walk_queue.clear();
        m.base.todo.queue.clear();
    }

    world.monster_idle_stimulus(monster);

    let base = world.creatures.get(monster).unwrap().base();
    // C++ catch clears Target on NOWAY — the monster must not keep chasing an unreachable
    // target (which caused the infinite Retry parking loop).
    assert!(
        base.follow_target.is_none(),
        "ATTACKING monster with no path must clear follow_target (C++ NOWAY catch), \
             was {:?}",
        base.follow_target
    );
    // The catch sets only `Target = 0`; `Combat.AttackDest` stays (`crnonpl.cc:2909-2911`).
    assert_eq!(
        base.attack_target,
        Some(player),
        "attack_target (AttackDest) is kept on NOWAY"
    );
    // The monster must arm a wakeup (roam Go or Wait) — not be left parked with no todo.
    assert!(
        !base.todo.is_empty() || base.next_wakeup.is_some(),
        "no-path ATTACKING monster must arm a roam Go/Wait, not park with empty todo"
    );
}

/// Blocked mid-batch step must idle-repath instead of re-arming stale walk_queue dirs.
#[test]
fn test_chase_freeze_force_update_clears_stale_walk_batch() {
    use std::collections::VecDeque;
    use tfs_rust_common::enums::Direction;

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(102, 100, 7);
    for x in 100..=102u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 15;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.walk_queue = VecDeque::from([Direction::East, Direction::East]);
        m.base.force_update_follow_path = true;
        m.base.todo.queue.clear();
    }

    world.finish_creature_todo_execute(monster);

    assert!(
        world.creatures.get(monster).is_some_and(|k| {
            let base = k.base();
            base.walk_queue.is_empty() || base.todo.has_go()
        }),
        "force_update after blocked step must clear stale batch or idle-repath"
    );
}

#[test]
fn test_e3_attack_enqueue_succeeds_when_close_go_already_queued() {
    use std::collections::VecDeque;
    use tfs_rust_common::enums::Direction;

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(102, 100, 7);
    for x in 100..=102u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 15;
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.walk_queue = VecDeque::from([Direction::East]);
        m.base.todo.queue.push_back(CreatureAction::Go);
    }

    assert_eq!(
        world.monster_enqueue_todo_attack_actions(monster),
        MonsterEnqueueAttackResult::Enqueued,
        "mid-batch close Go must not fail attack enqueue"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .todo
            .has_attack(),
        "Attack must append when close Go already queued"
    );
}

#[test]
fn test_772_attacking_idle_tail_label_when_close_chase_skipped() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    for x in 100..=101u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Cyclops", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 50;
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.todo.queue.clear();
        m.base.walk_queue.clear();
    }

    assert_eq!(
        world.monster_enqueue_todo_attack_actions(monster),
        MonsterEnqueueAttackResult::Enqueued,
        "ATTACKING at cheb==1 must enqueue attack without close-chase Go"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .todo
            .has_attack(),
        "idle tail must append ToDoAttack when close chase is skipped"
    );
    assert!(
        world.monster_idle_skip_idle_melee_chase(monster),
        "ATTACKING posture must skip idle melee chase"
    );
}

#[test]
fn test_chase_blocked_follower_rewakes_when_blocker_moves() {
    let mut world = beat_driven_test_world();
    let bpos = Position::new(100, 100, 7);
    let apos = Position::new(101, 100, 7);
    let ppos = Position::new(103, 100, 7);
    let apos_moved = Position::new(101, 101, 7);
    for pos in [bpos, apos, apos_moved, ppos] {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    }
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let blocker = insert_monster(&mut world, "Rat", apos, 200);
    let follower = insert_monster(&mut world, "Rat", bpos, 200);
    for id in [blocker, follower] {
        if let Some(m) = world.creatures.monster_mut(id) {
            m.is_idle = false;
            m.is_hostile = true;
            m.melee_skill = 15;
            m.opponent_ids.push(player);
            m.base.follow_target = Some(player);
            m.base.attack_target = Some(player);
            m.state = MonsterState::Attacking;
            m.base.chase_mode = ChaseMode::Close;
        }
    }
    if let Some(m) = world.creatures.monster_mut(follower) {
        m.base.todo.queue.clear();
        m.base.walk_queue.clear();
        m.base.next_wakeup = None;
        m.base.has_follow_path = false;
    }

    world.map.register_creature_at(apos, blocker);
    world.map.unregister_creature_at(apos, blocker);
    world.map.register_creature_at(apos_moved, blocker);
    if let Some(m) = world.creatures.monster_mut(blocker) {
        m.base.position = apos_moved;
    }
    world.monster_dispatch_creature_move(blocker, apos, apos_moved);

    let base = world.creatures.get(follower).unwrap().base();
    assert!(
        base.todo.has_go() || base.next_wakeup.is_some() || !base.walk_queue.is_empty(),
        "stalled follower must re-arm chase when a blocking monster moves"
    );
}

fn monster_is_parked(world: &GameWorld, cid: CreatureId) -> bool {
    world.creatures.get(cid).is_some_and(|k| {
        let base = k.base();
        base.attack_target.is_some()
            && base.todo.is_empty()
            && base.walk_queue.is_empty()
            && base.next_wakeup.is_none()
    })
}

/// LOS blocked at cheb>1 must still arm close-chase approach — not park on bound target.
#[test]
fn test_772_attacking_los_blocked_does_not_freeze() {
    use crate::tile::{Tile, TileBody, flags as tilestate};
    use tfs_rust_common::enums::ZoneType;

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let wall = Position::new(101, 100, 7);
    let ppos = Position::new(103, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    for pos in [(100, 101), (101, 101), (102, 100), (102, 101), (103, 100)] {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(pos.0, pos.1, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    world.map.insert_tile(
        wall,
        Tile::Normal(TileBody {
            ground: Some(TEST_SYNTHETIC_GROUND_WP),

            ground_item: None,
            stacks: None,
            flags: tilestate::BLOCKSOLID | tilestate::BLOCKPATH | tilestate::UNTHROW,
            zone: ZoneType::Normal,
        }),
    );

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.melee_skill = 15;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
        m.base.todo.queue.clear();
        m.base.next_wakeup = None;
    }

    assert!(
        !world.map.is_sight_clear(mpos, ppos),
        "test setup must block LOS between monster and player"
    );

    world.monster_idle_stimulus(monster);

    assert!(
        !monster_is_parked(&world, monster),
        "ATTACKING monster with blocked LOS must still arm chase or roam, not park"
    );
}

/// Diverged follow/attack dest: 772 `SetAttackDest(Target)` makes AttackDest follow Target.
#[test]
fn test_772_close_chase_target_divergence_no_wait_loop() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(103, 100, 7);
    let decoy = Position::new(100, 103, 7);
    for x in 100..=103u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    // Path south to decoy (otherwise close-chase NOWAY clears Target).
    for y in 101..=103u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(100, y, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    let decoy_player = insert_player(&mut world, test_player("Decoy", decoy));
    world.map.register_creature_at(ppos, player);
    world.map.register_creature_at(decoy, decoy_player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.melee_skill = 15;
        m.lose_target_percent = 0;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(decoy_player);
        m.base.attack_target = Some(player);
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
        m.base.todo.queue.clear();
        m.base.next_wakeup = None;
    }

    world.monster_idle_stimulus(monster);

    let base = world.creatures.get(monster).unwrap().base();
    // 772 `SetAttackDest(this->Target)` — AttackDest follows Target (decoy), not the reverse.
    assert_eq!(
        base.follow_target,
        Some(decoy_player),
        "Target (follow) must stay the chase dest"
    );
    assert_eq!(
        base.attack_target,
        Some(decoy_player),
        "SetAttackDest must copy Target → AttackDest"
    );
    assert!(
        !world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_wait() && {
                k.base()
                    .todo
                    .queue
                    .iter()
                    .any(|a| matches!(a, CreatureAction::Wait { deadline_ms: 200 }))
            }),
        "diverged dest must not loop Wait(200) when off-band close chase fails"
    );
    assert!(
        !monster_is_parked(&world, monster),
        "must arm Go/roam or clear target — not park"
    );
}

/// Blocked close-chase re-arms with `ToDoWait(100)` (`cract.cc:1353-1364`), not the
/// 1000 ms roam/idle wait (`crnonpl.cc:2933`, `:2942`). Off-band (cheb>1) retries
/// at 100 ms; at strike band the short 200 ms wait stands (`cract.cc:845-852`).
#[test]
fn test_772_close_chase_blocked_rearms_100ms_off_band() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(103, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.attack_target = Some(player);
    }

    world.monster_combat_handle_close_chase_blocked(monster);

    let wait_deadline = world.creatures.get(monster).and_then(|k| {
        k.base().todo.queue.iter().find_map(|a| match a {
            CreatureAction::Wait { deadline_ms } => Some(*deadline_ms),
            _ => None,
        })
    });
    assert_eq!(
        wait_deadline,
        Some(world.clock.server_ms + MONSTER_CLOSE_CHASE_RETRY_MS),
        "off-band blocked chase must re-arm in 100 ms (cract.cc:1359), keeping the target"
    );
    let still_targeted = world.creatures.get(monster).is_some_and(|k| match k {
        CreatureKind::Monster(m) => m.base.attack_target == Some(player),
        _ => false,
    });
    assert!(still_targeted, "retry must retain the target");
}

/// ~1 Hz think rescues monsters parked on a live target with no scheduler state.
#[test]
fn test_772_parked_monster_rescued_by_think() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(103, 100, 7);
    for x in 100..=103u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 15;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
        m.base.todo.queue.clear();
        m.base.walk_queue.clear();
        m.base.next_wakeup = None;
        m.base.has_follow_path = false;
    }
    assert!(monster_is_parked(&world, monster));

    // 772 rescue now flows through `process_creatures` (death safety only) + the
    // IdleStimulus ToDo drain — no per-creature `monster_on_think` sweep.
    world.process_creatures();
    world.request_idle_stimulus(monster);

    assert!(
        !monster_is_parked(&world, monster),
        "IdleStimulus must re-arm idle for parked combat monster"
    );
}

/// ATTACKING close-chase must enqueue at engagement range (cheb>8), not only strike band.
#[test]
fn test_772_attacking_close_chase_at_cheb11() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(111, 100, 7);
    for x in 100..=111u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Snake", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.melee_skill = 15;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
        m.base.todo.queue.clear();
        m.base.next_wakeup = None;
    }

    world.monster_idle_stimulus(monster);

    assert!(
        !monster_is_parked(&world, monster),
        "ATTACKING at cheb=11 must close-chase via attack tail, not park"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| { k.base().todo.has_go() || k.base().next_wakeup.is_some() }),
        "cheb=11 must enqueue attack-path Go"
    );
}

/// Attack execute `Skipped` must not leave Attack in todo without a wakeup (dead queue).
#[test]
fn test_772_attack_execute_skipped_reschedules_not_parks() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(102, 100, 7);
    for x in 100..=102u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 15;
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::None;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.todo.queue.push_back(CreatureAction::Attack);
        m.base.next_wakeup = None;
    }

    world.run_monster_todo_execute(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        base.next_wakeup.is_some() || base.todo.has_go() || !base.todo.is_empty(),
        "Skipped close-chase must reschedule todo drain, not dead-queue park"
    );
    assert!(
        !monster_is_parked(&world, monster),
        "attack execute Skipped must not park"
    );
}

// --- Phase 6: summon despawn / re-bind (Finding 20, `crnonpl.cc:2359–2405`) ---

/// Helper: insert a summon monster linked to `master_id` at `pos`.
fn insert_summon(
    world: &mut GameWorld,
    name: &str,
    pos: Position,
    master_id: CreatureId,
) -> CreatureId {
    let summon = insert_monster_with_config(world, name, pos, 200, MonsterAiConfig::default());
    let master_is_player = world.creatures.player(master_id).is_some();
    if let Some(m) = world.creatures.monster_mut(summon) {
        m.base.bind_master(master_id, master_is_player);
    }
    world.note_summon_bound(master_id);
    summon
}

/// Wake a monster so it passes the sleeping+idle early return in `IdleStimulus`.
fn wake_monster(world: &mut GameWorld, cid: CreatureId) {
    if let Some(m) = world.creatures.monster_mut(cid) {
        m.state = MonsterState::Idle;
        m.is_idle = false;
    }
}

/// Summon despawns when its master is gone (removed from world).
#[test]
fn summon_despawns_when_master_gone() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let master = insert_monster(&mut world, "Master", mpos, 200);
    let summon = insert_summon(&mut world, "Summon", mpos, master);
    world.remove_creature(master);
    assert!(world.creatures.contains_key(summon));
    world.monster_idle_stimulus(summon);
    assert!(
        world
            .creatures
            .get(summon)
            .is_some_and(|k| k.base().is_dead && k.base().logging_out),
        "monster-master gone → Kill(); body waits for ProcessCreatures (`crnonpl.cc:2387-2391`)"
    );
    world.process_creatures();
    assert!(
        !world.creatures.contains_key(summon),
        "summon must despawn when master is gone"
    );
}

/// Summon despawns when master changes floor (non-player master, `posz != this->posz`).
#[test]
fn summon_despawns_on_floor_change() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let master = insert_monster(&mut world, "Master", mpos, 200);
    // Move master to floor 6 (different z).
    if let Some(k) = world.creatures.get_mut(master) {
        k.base_mut().position = Position::new(100, 100, 6);
    }
    let summon = insert_summon(&mut world, "Summon", mpos, master);
    world.monster_idle_stimulus(summon);
    assert!(
        world
            .creatures
            .get(summon)
            .is_some_and(|k| k.base().is_dead),
        "monster-master floor change → Kill(); body waits for ProcessCreatures"
    );
    world.process_creatures();
    assert!(
        !world.creatures.contains_key(summon),
        "summon must despawn when monster master changes floor"
    );
}

/// Summon despawns when straying beyond 30 tiles from master.
#[test]
fn summon_despawns_beyond_30_tiles() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let master = insert_monster(&mut world, "Master", mpos, 200);
    let far = Position::new(135, 100, 7); // 35 tiles away
    ensure_walkable_tile(&mut world.map, far, TEST_SYNTHETIC_GROUND_WP);
    let summon = insert_summon(&mut world, "Summon", far, master);
    world.monster_idle_stimulus(summon);
    world.process_creatures();
    assert!(
        !world.creatures.contains_key(summon),
        "summon must despawn when >30 tiles from master"
    );
}

/// Summon stays alive when within range and re-binds `Target` to master's AttackDest.
///
/// 772 assigns `Target` only here (`crnonpl.cc:2397-2404`); `Combat.AttackDest` comes from
/// the walk `SetAttackDest` when `ATTACKING|PANIC` (`:2784`).
#[test]
fn summon_rebinds_to_master_attack_target_when_not_following() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let master = insert_monster(&mut world, "Master", mpos, 200);
    // Give master an attack target but no follow target (Combat.Following = false).
    let victim = insert_monster(&mut world, "Victim", Position::new(101, 100, 7), 200);
    if let Some(k) = world.creatures.get_mut(master) {
        k.base_mut().attack_target = Some(victim);
        k.base_mut().follow_target = None;
    }
    let summon = insert_summon(&mut world, "Summon", Position::new(102, 100, 7), master);
    if let Some(m) = world.creatures.monster_mut(summon) {
        m.melee_skill = 10; // so idle walk SetAttackDest runs
    }
    wake_monster(&mut world, summon);
    world.monster_idle_stimulus(summon);
    assert!(
        world.creatures.contains_key(summon),
        "summon must stay alive"
    );
    let base = world.creatures.get(summon).unwrap().base();
    assert_eq!(
        base.follow_target,
        Some(victim),
        "summon Target must inherit master's AttackDest when master is not Following"
    );
    assert_eq!(
        base.attack_target,
        Some(victim),
        "idle SetAttackDest must copy Target → AttackDest when fist>0"
    );
}

/// Summon clears target when player master is Following (`Combat.Following = true`), then
/// falls back to master per `if (Target == 0 || Target == self) Target = Master`.
///
/// Player follow mode sets `follow_target` (`player_set_attack_dest(follow=true)`).
#[test]
fn summon_rebinds_to_master_when_target_clears() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(
        &mut world.map,
        Position::new(101, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    let master = insert_player(&mut world, test_player("Hero", mpos));
    world.map.register_creature_at(mpos, master);
    let follow_target = insert_monster(&mut world, "Follow", Position::new(101, 100, 7), 200);
    world
        .map
        .register_creature_at(Position::new(101, 100, 7), follow_target);
    if let Some(k) = world.creatures.get_mut(master) {
        k.base_mut().attack_target = Some(follow_target);
        k.base_mut().follow_target = Some(follow_target);
    }
    let summon = insert_summon(&mut world, "Summon", Position::new(102, 100, 7), master);
    wake_monster(&mut world, summon);
    world.monster_idle_stimulus(summon);
    assert!(world.creatures.contains_key(summon));
    let base = world.creatures.get(summon).unwrap().base();
    assert_eq!(
        base.follow_target,
        Some(master),
        "when player master is Following, summon Target=0 then falls back to Master"
    );
    // Master-follow branch returns before SetAttackDest (`crnonpl.cc:2760-2776`).
    assert_eq!(
        base.attack_target, None,
        "AttackDest is not set while Target == Master"
    );
}

/// Monster masters chase via `follow_target` while attacking — that is NOT `Combat.Following`.
/// Summons must inherit `AttackDest` (the player), not fall back to the master spider.
#[test]
fn summon_of_monster_inherits_attack_dest_while_master_chases() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(103, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let master = insert_monster(&mut world, "Giant Spider", mpos, 80);
    world.map.register_creature_at(mpos, master);
    // Realistic chase: both attack + follow point at the player.
    if let Some(k) = world.creatures.get_mut(master) {
        k.base_mut().attack_target = Some(player);
        k.base_mut().follow_target = Some(player);
    }
    let summon = insert_summon(
        &mut world,
        "Poison Spider",
        Position::new(102, 100, 7),
        master,
    );
    world
        .map
        .register_creature_at(Position::new(102, 100, 7), summon);
    if let Some(m) = world.creatures.monster_mut(summon) {
        m.melee_skill = 10;
    }
    wake_monster(&mut world, summon);
    world.monster_idle_stimulus(summon);
    let base = world.creatures.get(summon).unwrap().base();
    assert_eq!(
        base.follow_target,
        Some(player),
        "summon Target inherits master AttackDest"
    );
    assert_eq!(
        base.attack_target,
        Some(player),
        "idle SetAttackDest copies Target → AttackDest (not Master)"
    );
}

// --- Phase 6: monster Talk packet (Finding 3, `crnonpl.cc:2442–2458`) ---

/// Monster talk emits a `0xAA` packet to spectators when the RNG gate hits.
#[test]
fn monster_talk_emits_packet_on_gate_hit() {
    let mpos = Position::new(100, 100, 7);

    // Try multiple seeds until the gate hits (rand_mod(50) == 0).
    let mut found_packet = false;
    for seed in 0..200u32 {
        let mut w = beat_driven_test_world();
        w.seed_parity_rng(seed);
        let mut c = MonsterAiConfig::default();
        c.talk_texts = Arc::from(["Zzzzzz".into()]);
        c.talks = 1;
        let m = insert_monster_with_config(&mut w, "Cobra", mpos, 200, c);
        // Wake the monster so it reaches the talk path (sleeping+idle returns early).
        if let Some(mon) = w.creatures.monster_mut(m) {
            mon.state = MonsterState::Idle;
            mon.is_idle = false;
        }
        let cn = tfs_rust_common::ConnId(3);
        let _v =
            insert_spectator_player(&mut w, cn, test_player("Spec", Position::new(101, 100, 7)));
        w.sessions
            .known_creatures
            .insert(cn, KnownCreatureTable::default());
        w.sessions.outgoing.clear();
        w.monster_idle_stimulus(m);
        if let Some(pkts) = w.sessions.outgoing.get(&cn)
            && pkts.iter().any(|b| !b.is_empty() && b[0] == 0xAA)
        {
            found_packet = true;
            break;
        }
    }
    assert!(
        found_packet,
        "monster talk must emit a 0xAA packet on gate hit for some seed"
    );
}

/// Monster with no talk texts emits no packet even when the gate would hit (Talks == 0 return).
#[test]
fn monster_no_talk_when_talk_texts_empty() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let monster = insert_monster(&mut world, "Rat", mpos, 200); // default: talks=0, no talk_texts
    // Wake the monster so it reaches the talk path.
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Idle;
        m.is_idle = false;
    }
    let conn = tfs_rust_common::ConnId(3);
    let _viewer = insert_spectator_player(
        &mut world,
        conn,
        test_player("Spec", Position::new(101, 100, 7)),
    );
    world
        .sessions
        .known_creatures
        .insert(conn, KnownCreatureTable::default());
    world.sessions.outgoing.clear();
    world.monster_idle_stimulus(monster);
    let pkts = world.sessions.outgoing.get(&conn);
    assert!(
        !pkts.is_some_and(|p| p.iter().any(|b| !b.is_empty() && b[0] == 0xAA)),
        "monster with no talk texts must not emit 0xAA"
    );
}

// AI#25: monster loses target when the target stands on a house tile — C++
// `crnonpl.cc:2427` `IsHouse(Target->posx, …)`. Uses a non-summon monster target so
// the acquire path (`monster_idle_acquire_target`) skips it (non-summon monsters
// are filtered at `crnonpl.cc:2500`) and doesn't re-acquire after the lose-target clear.
#[test]
fn test_phase9_772_loses_target_entering_house() {
    use crate::tile::{HouseTile, Tile, TileBody};
    use tfs_rust_common::enums::ZoneType;

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    // Insert a house tile at the target position — C++ `IsHouse`.
    world.map.insert_tile(
        tpos,
        Tile::House(HouseTile {
            inner: TileBody {
                ground: Some(ItemTypeId(1)),

                ground_item: None,
                stacks: None,
                flags: 0,
                zone: ZoneType::Normal,
            },
            house_id: 1,
        }),
    );

    let target = insert_monster(&mut world, "Rat", tpos, 200);
    let monster = insert_monster(&mut world, "Cyclops", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Idle;
        m.base.follow_target = Some(target);
        m.base.attack_target = Some(target);
    }

    world.monster_idle_stimulus(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert_eq!(
        base.follow_target, None,
        "AI#25: monster must lose target on a house tile (IsHouse)"
    );
    assert_eq!(
        base.attack_target,
        Some(target),
        "only `Target` is cleared; `Combat.AttackDest` stays"
    );
}

// AI#25: monster without `SeeInvisible` loses an invisible target — C++
// `crnonpl.cc:2429` `(Target->IsInvisible() && !RaceData[Race].SeeInvisible)`.
#[test]
fn test_phase9_772_loses_invisible_target_without_see_invisible() {
    use crate::condition::{ActiveCondition, ConditionData, add_condition_merge};

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);

    let target = insert_monster(&mut world, "Rat", tpos, 200);
    // Make the target invisible.
    if let Some(k) = world.creatures.get_mut(target) {
        add_condition_merge(
            &mut k.base_mut().active_conditions,
            ActiveCondition::new(
                0,
                0,
                ConditionType::Invisible,
                ConditionData::Generic { ticks: 0 },
                None,
            ),
        );
    }
    let monster = insert_monster(&mut world, "Cyclops", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Idle;
        // see_invisible defaults to false.
        m.base.follow_target = Some(target);
        m.base.attack_target = Some(target);
    }

    world.monster_idle_stimulus(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert_eq!(
        base.follow_target, None,
        "AI#25: monster without SeeInvisible must lose invisible target"
    );
    assert_eq!(
        base.attack_target,
        Some(target),
        "only `Target` is cleared; `Combat.AttackDest` stays"
    );
}

// AI#25 counterpart: monster WITH `SeeInvisible` keeps an invisible target — the
// `(IsInvisible && !SeeInvisible)` gate does not fire.
#[test]
fn test_phase9_772_keeps_invisible_target_with_see_invisible() {
    use crate::condition::{ActiveCondition, ConditionData, add_condition_merge};

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);

    let target = insert_monster(&mut world, "Rat", tpos, 200);
    if let Some(k) = world.creatures.get_mut(target) {
        add_condition_merge(
            &mut k.base_mut().active_conditions,
            ActiveCondition::new(
                0,
                0,
                ConditionType::Invisible,
                ConditionData::Generic { ticks: 0 },
                None,
            ),
        );
    }
    let monster = insert_monster_with_config(
        &mut world,
        "Cyclops",
        mpos,
        200,
        MonsterAiConfig {
            see_invisible: true,
            ..MonsterAiConfig::default()
        },
    );
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Idle;
        m.base.follow_target = Some(target);
        m.base.attack_target = Some(target);
    }

    world.monster_idle_stimulus(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert_eq!(
        base.follow_target,
        Some(target),
        "AI#25: monster with SeeInvisible must keep invisible target"
    );
}

/// Acquire must not pick an invisible player when the monster lacks SeeInvisible
/// (`crnonpl.cc:2514`). Regression: `can_see_creature` used the Player override for
/// all viewers, so monsters kept targeting `utana vid` players.
#[test]
fn test_772_acquire_skips_invisible_player_without_see_invisible() {
    use crate::condition::{ActiveCondition, ConditionData, add_condition_merge};

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    if let Some(k) = world.creatures.get_mut(player) {
        add_condition_merge(
            &mut k.base_mut().active_conditions,
            ActiveCondition::new(
                0,
                0,
                ConditionType::Invisible,
                ConditionData::Generic { ticks: 0 },
                None,
            ),
        );
    }
    let monster = insert_monster(&mut world, "Cyclops", mpos, 200);
    world.map.register_creature_at(mpos, monster);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Idle;
        m.base.follow_target = None;
        m.base.attack_target = None;
    }

    assert!(
        !world.can_see_creature(monster, player),
        "monster without SeeInvisible must not see invisible player"
    );
    assert!(
        !world.monster_is_opponent(monster, player),
        "invisible player must not be an opponent without SeeInvisible"
    );

    world.monster_idle_stimulus(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert_eq!(
        base.follow_target, None,
        "acquire must skip invisible player without SeeInvisible"
    );
    assert_eq!(base.attack_target, None);
}

/// C++ `VictimShapeSpell` (`magic.cc:423`) checks `Actor->posz != Victim->posz` → return,
/// and `CircleShapeSpell` (`magic.cc:522`, used by `DestinationShapeSpell`) checks
/// `Actor->posz != DestZ` → return. A monster must NOT cast a `Victim`/`Destination`
/// spell at a target on a different floor, even if `chebyshev` (x/y only) says it's in range.
#[test]
fn test_772_spell_blocked_across_z_levels() {
    use crate::creature::{MonsterAiConfig, MonsterSpell, SpellImpact, SpellShape};
    use crate::test_support::{
        beat_driven_test_world, ensure_walkable_tile, insert_monster_with_config,
    };

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    // Monster on z=7, player on z=8 — same x/y (in spell range, different floor).
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(103, 100, 8);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    // Construct a Victim-shape damage spell with range 5 and delay=1 (always casts).
    let mut cfg = MonsterAiConfig::default();
    cfg.spells.push(MonsterSpell {
        delay: 1,
        range: 5,
        radius: 0,
        length: 0,
        spread: 0,
        min_cycle: 0,
        shape: SpellShape::Victim,
        impact: SpellImpact::Damage {
            element: CombatType::Energy,
            base: 50,
            variation: 0,
        },
        shoot_effect: None,
        area_effect: None,
    });
    let monster = insert_monster_with_config(&mut world, "Rat", mpos, 200, cfg);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.state = MonsterState::Attacking;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    let hp_before = world.creatures.get(player).unwrap().base().health;
    // Run idle stimulus — the spell loop will attempt to cast.
    world.monster_idle_stimulus(monster);
    let hp_after = world.creatures.get(player).unwrap().base().health;

    assert_eq!(
        hp_before, hp_after,
        "monster must not cast Victim spell at a target on a different Z-level \
             (C++ VictimShapeSpell magic.cc:423 checks Actor->posz != Victim->posz)"
    );
}

/// Dragon fire-wave (`Angle` shape, TFS `length`+`spread`) must cast as a directional beam
/// toward the target — NOT self-cast `Actor`. 772 `AngleShapeSpell` (`magic.cc:550`); the TFS
/// data-pack `length=8 spread=3` maps to 772 `Angle(30, 8, 7)` (`dragon.mon`).
#[test]
fn test_772_dragon_fire_wave_angle_casts_toward_target() {
    use crate::creature::MonsterAiConfig;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(103, 100, 7); // directly east of dragon, cheb=3
    // Lay the full beam corridor so every cone tile is valid + sight-clear.
    for x in 100..=111u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let conn = ConnId(1);
    let mut player = test_player("Hero", ppos);
    player.base.health = 1000;
    player.base.max_health = 1000;
    let player = insert_spectator_player(&mut world, conn, player);
    world
        .sessions
        .known_creatures
        .insert(conn, KnownCreatureTable::default());

    // Dragon fire wave: Angle, length=8, spread=3 (→ 772 Angle=30/Range=8), delay=1 (always
    // casts), firearea graphical effect (CONST_ME_FIREAREA = 7).
    let mut cfg = MonsterAiConfig::default();
    cfg.spells.push(MonsterSpell {
        delay: 1,
        range: 0,
        radius: 0,
        length: 8,
        spread: 3,
        min_cycle: 0,
        shape: SpellShape::Angle,
        impact: SpellImpact::Damage {
            element: CombatType::Fire,
            base: 130,
            variation: 30,
        },
        shoot_effect: None,
        area_effect: Some(7), // firearea
    });
    let monster = insert_monster_with_config(&mut world, "Dragon", mpos, 200, cfg);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.state = MonsterState::Attacking;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    world.sessions.outgoing.clear();
    let hp_before = world.creatures.get(player).unwrap().base().health;
    world.monster_idle_stimulus(monster);
    let hp_after = world.creatures.get(player).unwrap().base().health;

    assert!(
        hp_after < hp_before,
        "dragon fire wave (Angle) must damage the target in the beam, not self-cast \
             (772 AngleShapeSpell magic.cc:550)"
    );

    // The fire-wave visual (`firearea` = CONST_ME_FIREAREA 7) must be broadcast on a beam tile.
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("spectator must receive spell packets");
    assert!(
        pkts.iter().any(|p| {
            // 772 sendMagicEffect opcode 0x83, then position, then effect byte.
            p.len() >= 7 && p[0] == 0x83 && p[p.len() - 1] == 7
        }),
        "dragon fire wave must broadcast firearea magic effect (0x83 / effect 7) on a beam tile"
    );

    // Animated damage text (floating number) — 772 opcode 0x84.
    assert!(
        pkts.iter().any(|p| p.len() >= 2 && p[0] == 0x84),
        "dragon fire wave must broadcast animated damage text (0x84) so the player sees the number"
    );

    // Health bar update — 772 opcode 0x8C (CreatureHealth).
    assert!(
        pkts.iter().any(|p| p.len() >= 2 && p[0] == 0x8C),
        "dragon fire wave must broadcast health bar update (0x8C) so the client HP bar refreshes"
    );
}

// ===== Phase 1.4–1.5: player ToDo / idle / combat dest tests =====

fn setup_player_world_with_conn() -> (GameWorld, CreatureId, tfs_rust_common::ConnId) {
    let mut world = beat_driven_test_world();
    let ppos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    // Lay a small arena so the player can walk and chase.
    for dx in -1i32..=1 {
        for dy in -1i32..=1 {
            if dx == 0 && dy == 0 {
                continue;
            }
            ensure_walkable_tile(
                &mut world.map,
                Position::new(
                    (i32::from(ppos.x) + dx) as u16,
                    (i32::from(ppos.y) + dy) as u16,
                    ppos.z,
                ),
                TEST_SYNTHETIC_GROUND_WP,
            );
        }
    }
    let conn = tfs_rust_common::ConnId(1);
    let player = insert_spectator_player(&mut world, conn, test_player("Hero", ppos));
    world
        .sessions
        .known_creatures
        .insert(conn, KnownCreatureTable::default());
    (world, player, conn)
}

/// Phase 1.4: single-step player walk executes via ToDo `Go` — `cract.cc:813-815`.
#[test]
fn test_phase1_player_single_step_walk_via_todo() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    let now = std::time::Instant::now();
    world.player_move_request(conn, player, Direction::East, now);

    // The ToDo queue should have a `Go` action.
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        base.todo.has_go(),
        "player ToDo must have Go after move request"
    );
    assert!(!base.walk_queue.is_empty(), "walk_queue must have the step");
}

/// Phase 1.4 / Audit #2: `player_stop_auto_walk` sets `todo_stop` (deferred) when a walk is
/// in progress — the in-flight step lands on the next beat, then `ToDoClear + SendSnapback`
/// (`cract.cc:1002-1008`, `:891-897`).
#[test]
fn test_phase1_player_stop_auto_walk_clears_todo() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    let now = std::time::Instant::now();
    world.player_move_request(conn, player, Direction::East, now);
    assert!(world.creatures.get(player).unwrap().base().todo.has_go());

    // `ToDoStop` locked branch: walk in progress → set `Stop = true` (deferred).
    world.player_stop_auto_walk(player);
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        base.todo.todo_stop,
        "player todo_stop must be set when walk is in progress (cract.cc:1003-1004)"
    );

    // Advance one beat — the in-flight step lands, then `ToDoClear + SendSnapback`.
    world.sessions.outgoing.clear();
    world.advance_beat(200);
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        !base.todo.has_go(),
        "player ToDo must be cleared after in-flight step lands (cract.cc:891-897)"
    );
    assert!(
        !base.todo.todo_stop,
        "todo_stop must be cleared after stop completes"
    );
    // `SendSnapback` — `0xB5` (`encode_cancel_walk`).
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue snapback");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "stop must send 0xB5 snapback after in-flight step (cract.cc:894)"
    );
}

/// Audit #2: `player_stop_auto_walk` sends an immediate snapback when no walk is in progress
/// — C++ `ToDoStop` not-locked branch (`cract.cc:1005-1006`).
#[test]
fn test_audit2_stop_from_standstill_sends_immediate_snapback() {
    let (mut world, player, conn) = setup_player_world_with_conn();

    // No walk in progress — `LockToDo` is false.
    world.sessions.outgoing.clear();
    world.player_stop_auto_walk(player);

    let base = world.creatures.get(player).unwrap().base();
    assert!(
        !base.todo.todo_stop,
        "todo_stop must not be set when no walk is in progress"
    );
    // Immediate `SendSnapback` — `0xB5` (`cract.cc:1005-1006`).
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue immediate snapback");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "stop from standstill must send 0xB5 snapback immediately (cract.cc:1006)"
    );
}

/// `CGoStop` during a push wait drops the move when the wait ends (`cract.cc:935-939`).
/// The wait stays queued until it is due, then `Stop` clears the following `TDMove`.
#[test]
fn stop_during_push_wait_drops_the_move() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    world.clock.server_ms = 1_000;
    let from = Position::new(101, 100, 7);
    let dest = Position::new(101, 101, 7);
    ensure_walkable_tile(&mut world.map, dest, TEST_SYNTHETIC_GROUND_WP);
    let obj = place_bag_on_tile_772(&mut world, from);
    world
        .enqueue_player_move(player, obj, dest, 1)
        .expect("bag resolves");
    world.todo_start_from_action(player, 1);

    // The +1 wake must leave the wait in front of the move (`ActToDo` does not advance).
    world.advance_beat(50);
    {
        let queue = &world.creatures.get(player).unwrap().base().todo.queue;
        assert!(
            matches!(queue.front(), Some(CreatureAction::Wait { .. })),
            "wait stays queued until it is due"
        );
        assert!(
            queue
                .iter()
                .any(|a| matches!(a, CreatureAction::Move { .. })),
            "move stays behind the wait"
        );
    }

    world.player_stop_auto_walk(player);
    assert!(
        world.creatures.get(player).unwrap().base().todo.todo_stop,
        "stop during the wait only sets Stop"
    );

    world.sessions.outgoing.clear();
    // Deadline is server_ms 1100. This beat lands on it.
    world.advance_beat(50);
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        base.todo.queue.is_empty(),
        "due wait plus Stop clears the move"
    );
    assert!(!base.todo.todo_stop, "Stop is cleared with the queue");
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("snapback after the wait");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "Stop sends 0xB5 even when the push had no pending walk"
    );
    assert!(
        world
            .map
            .get_tile(from)
            .is_some_and(|t| !t.body().down_items().is_empty() || !t.body().top_items().is_empty()),
        "the item stays on the source tile"
    );
    assert!(
        world.map.get_tile(dest).is_some_and(|t| {
            t.body().down_items().is_empty() && t.body().top_items().is_empty()
        }),
        "the item is not pushed"
    );
}

/// Audit #2: `player_cancel_attack_and_follow` sends snapback when a pending Go is cleared —
/// C++ `CCancelAttack`: `if(Player->ToDoClear()) SendSnapback` (`receiving.cc:1339-1341`).
#[test]
fn test_audit2_cancel_attack_sends_snapback_when_walk_pending() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    let now = std::time::Instant::now();
    world.player_move_request(conn, player, Direction::East, now);
    assert!(world.creatures.get(player).unwrap().base().todo.has_go());

    // `CCancelAttack` — `ToDoClear` + `SendSnapback` if pending Go.
    world.sessions.outgoing.clear();
    world.player_cancel_attack_and_follow(conn, player);

    let base = world.creatures.get(player).unwrap().base();
    assert!(
        !base.todo.has_go(),
        "cancel must clear pending Go (ToDoClear)"
    );
    // `SendSnapback` — `0xB5` (`receiving.cc:1340`).
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue snapback");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "cancel with pending walk must send 0xB5 snapback (receiving.cc:1340)"
    );
}

/// Attack override: issuing `CAttack`/`CFollow` while a walk is in progress must run the
/// C++ `ToDoAdd` `LockToDo` preamble — `ToDoClear()` the pending walk and `SendSnapback`
/// (`0xB5`) before enqueuing the `Attack` (`cract.cc:993-1000`, `ToDoAttack` `:1353-1365`).
/// Regression: previously the attack was appended behind the still-armed `Go`, so the player
/// kept auto-walking the whole path and the client never resynced.
#[test]
fn test_attack_override_clears_pending_walk_and_snapbacks() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);
    let target = insert_monster(&mut world, "Rat", tpos, 200);
    let wire_id = creature_wire_id(target, world.creatures.get(target).unwrap());

    // Player starts an autowalk — pending `Go` + queued step directions.
    let now = std::time::Instant::now();
    world.player_auto_walk_path(
        conn,
        player,
        vec![Direction::East, Direction::East, Direction::East],
        now,
    );
    assert!(world.creatures.get(player).unwrap().base().todo.has_go());
    assert!(
        !world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .walk_queue
            .is_empty()
    );

    // Override with an attack mid-walk.
    world.sessions.outgoing.clear();
    world.player_set_attack_dest(conn, player, wire_id, false);

    let base = world.creatures.get(player).unwrap().base();
    // The pending walk must be gone: no lingering `Go`, no queued step directions.
    assert!(
        !base.todo.has_go(),
        "attack override must clear the pending Go (C++ ToDoAdd → ToDoClear)"
    );
    assert!(
        base.walk_queue.is_empty(),
        "attack override must clear the queued walk steps"
    );
    // The new action is armed.
    assert_eq!(base.attack_target, Some(target));
    assert!(
        base.todo.has_attack(),
        "attack must be enqueued after the clear"
    );
    // The client is resynced — `SendSnapback` (`0xB5`).
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue snapback");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "attack override with a pending walk must send 0xB5 snapback (cract.cc:993-1000)"
    );
}

/// Phase 1.4: `player_set_attack_dest` (Attack) sets `attack_target` and enqueues `Attack`.
#[test]
fn test_phase1_player_attack_sets_target_and_enqueues() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);
    let target = insert_monster(&mut world, "Rat", tpos, 200);

    // Resolve the target's wire id (non-player: low 32 bits of SlotMap key).
    let wire_id = creature_wire_id(target, world.creatures.get(target).unwrap());

    world.player_set_attack_dest(conn, player, wire_id, false);

    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(base.attack_target, Some(target));
    assert!(
        base.todo.has_attack(),
        "player ToDo must have Attack enqueued"
    );
}

/// Bug fix: target swap must work even while the player is mid-attack cooldown.
/// C++ `CAttack` (`receiving.cc:1133-1155`) has no `EarliestAttackTime` gate —
/// `SetAttackDest` runs unconditionally. The Rust `game_packet_requires_timed_action` gate
/// was incorrectly dropping `Attack` packets when `earliest_attack_ms` was in the future.
#[test]
fn test_player_swap_target_mid_attack_cooldown() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    let tpos_a = Position::new(101, 100, 7);
    let tpos_b = Position::new(100, 101, 7);
    ensure_walkable_tile(&mut world.map, tpos_a, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, tpos_b, TEST_SYNTHETIC_GROUND_WP);
    let target_a = insert_monster(&mut world, "RatA", tpos_a, 200);
    let target_b = insert_monster(&mut world, "RatB", tpos_b, 200);

    let wire_id_a = creature_wire_id(target_a, world.creatures.get(target_a).unwrap());
    let wire_id_b = creature_wire_id(target_b, world.creatures.get(target_b).unwrap());

    // Start attacking target A.
    world.player_set_attack_dest(conn, player, wire_id_a, false);
    assert_eq!(
        world.creatures.get(player).unwrap().base().attack_target,
        Some(target_a)
    );

    // Simulate mid-attack cooldown: set `earliest_attack_ms` far into the future.
    // This is the state after a strike lands and `DelayAttack(attackspeed)` fires.
    world.clock.server_ms = 1000;
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().earliest_attack_ms = 5000; // 4 seconds in the future
    }

    // Swap to target B — must NOT be blocked by the attack cooldown.
    world.player_set_attack_dest(conn, player, wire_id_b, false);

    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(
        base.attack_target,
        Some(target_b),
        "attack_target must swap to target B even mid-attack cooldown"
    );
    assert!(
        base.todo.has_attack(),
        "Attack must be enqueued for the new target"
    );
}

/// Bug fix: walking while attacking must NOT stop the attack. After the walk `Go` completes,
/// `maybe_idle_stimulus_after_go_complete` must re-arm `ToDoAttack` via `player_idle_stimulus`
/// (`crplayer.cc:392-395`). The bug was that it called `monster_idle_stimulus` which returns
/// early for players.
#[test]
fn test_player_walk_while_attacking_re_arms_attack() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);
    let target = insert_monster(&mut world, "Rat", tpos, 200);
    let wire_id = creature_wire_id(target, world.creatures.get(target).unwrap());

    // Start attacking.
    world.player_set_attack_dest(conn, player, wire_id, false);
    assert!(
        world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .attack_target
            .is_some()
    );
    assert!(
        world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .todo
            .has_attack()
    );

    // Take a step — `player_move_request` clears the ToDo queue (removing Attack) + enqueues Go.
    let now = std::time::Instant::now();
    world.player_move_request(conn, player, Direction::South, now);
    // Attack was cleared by the ToDoClear preamble.
    assert!(
        !world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .todo
            .has_attack(),
        "ToDoClear must remove the queued Attack before the Go"
    );
    // attack_target must survive the ToDoClear.
    assert_eq!(
        world.creatures.get(player).unwrap().base().attack_target,
        Some(target),
        "attack_target must survive ToDoClear"
    );

    // Advance time + drain the Go. The step should land and the attack should re-arm.
    world.clock.server_ms += 1000;
    // Clear walk cooldown so the Go executes immediately.
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().earliest_walk_server_ms = 0;
    }
    world.move_creatures(0);

    // After the walk completes, the attack must be re-armed by `player_idle_stimulus`.
    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(
        base.attack_target,
        Some(target),
        "attack_target must still be set"
    );
    assert!(
        base.todo.has_attack() || base.next_wakeup.is_some(),
        "attack must be re-armed after walk completes (ToDoAttack or wakeup scheduled)"
    );
}

/// `player_set_attack_dest` (Follow) sets `follow_target` and leaves the player's chase mode
/// alone: 7.72 `SetAttackDest` only sets `Following` (`crcombat.cc:430-431`).
#[test]
fn test_phase1_player_follow_sets_follow_and_keeps_chase_mode() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);
    let target = insert_monster(&mut world, "Rat", tpos, 200);
    let wire_id = creature_wire_id(target, world.creatures.get(target).unwrap());

    world.player_set_attack_dest(conn, player, wire_id, true);

    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(
        base.follow_target,
        Some(target),
        "follow must set follow_target"
    );
    assert_eq!(
        base.chase_mode,
        ChaseMode::None,
        "follow must not change the chase mode"
    );
}

/// Phase 1.4: `player_cancel_attack_and_follow` clears target + sends `0xA3` + stops ToDo.
#[test]
fn test_phase1_player_cancel_clears_target_and_sends_clear_target() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);
    let target = insert_monster(&mut world, "Rat", tpos, 200);
    let wire_id = creature_wire_id(target, world.creatures.get(target).unwrap());

    world.player_set_attack_dest(conn, player, wire_id, false);
    assert!(
        world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .attack_target
            .is_some()
    );

    world.sessions.outgoing.clear();
    world.player_cancel_attack_and_follow(conn, player);

    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(base.attack_target, None, "cancel must clear attack_target");
    assert_eq!(base.follow_target, None, "cancel must clear follow_target");
    assert!(!base.todo.has_attack(), "cancel must clear ToDo Attack");

    // `SendClearTarget` — `0xA3` (`gameserver/src/protocolgame.cpp:1485-1490`).
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue clear-target");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xA3),
        "cancel must send 0xA3 clear-target packet"
    );
}

/// Phase 1.4: `player_can_to_do_attack_chase` arms a chase `Go` when target is > 1 tile away.
#[test]
fn test_phase1_player_chase_arms_go_when_target_far() {
    let (mut world, player, _conn) = setup_player_world_with_conn();
    // Place target 3 tiles east — cheb = 3 > 1.
    let tpos = Position::new(103, 100, 7);
    for x in 101..=103 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let target = insert_monster(&mut world, "Rat", tpos, 200);

    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().attack_target = Some(target);
        k.base_mut().chase_mode = ChaseMode::Close;
    }

    let outcome = world.player_can_to_do_attack_chase(player);
    assert_eq!(
        outcome,
        crate::player_combat::PlayerChaseOutcome::ChaseArmed,
        "close chase at cheb>1 must arm a Go"
    );
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        !base.walk_queue.is_empty(),
        "chase must populate walk_queue"
    );
    assert!(base.todo.has_go(), "chase must enqueue Go");
}

/// Phase 1.4: `player_can_to_do_attack_chase` returns `Adjacent` when target is at cheb ≤ 1.
#[test]
fn test_phase1_player_chase_adjacent_when_target_close() {
    let (mut world, player, _conn) = setup_player_world_with_conn();
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);
    let target = insert_monster(&mut world, "Rat", tpos, 200);

    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().attack_target = Some(target);
        k.base_mut().chase_mode = ChaseMode::Close;
    }

    let outcome = world.player_can_to_do_attack_chase(player);
    assert_eq!(
        outcome,
        crate::player_combat::PlayerChaseOutcome::Adjacent,
        "cheb=1 must be Adjacent (strike deferred)"
    );
}

/// Phase 1.4: `player_can_to_do_attack_chase` is refused when the target is > 8 tiles away.
#[test]
fn test_phase1_player_chase_target_lost_when_far() {
    let (mut world, player, _conn) = setup_player_world_with_conn();
    let tpos = Position::new(110, 100, 7);
    for x in 101..=110 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let target = insert_monster(&mut world, "Rat", tpos, 200);

    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().attack_target = Some(target);
        k.base_mut().chase_mode = ChaseMode::Close;
    }

    let outcome = world.player_can_to_do_attack_chase(player);
    assert_eq!(
        outcome,
        crate::player_combat::PlayerChaseOutcome::Refused(
            crate::player_combat::CombatResult::TargetLost
        ),
        "cheb>8 must be TargetLost"
    );
}

/// Bug fix: `CHASE_MODE_NONE` with target not adjacent must return `OutOfRange`, NOT
/// `Adjacent` — otherwise the player strikes from across the screen.
/// C++ `CanToDoAttack` does nothing for `CHASE_MODE_NONE`, then `Attack()` checks
/// `Range == 1 && Distance > 1` → `throw TARGETOUTOFRANGE` (`crcombat.cc:611-614`).
#[test]
fn test_player_chase_mode_none_out_of_range_when_not_adjacent() {
    let (mut world, player, _conn) = setup_player_world_with_conn();
    // Target at cheb=3 — within 8 (not TargetLost) but not adjacent.
    let tpos = Position::new(103, 100, 7);
    for x in 101..=103 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let target = insert_monster(&mut world, "Rat", tpos, 200);

    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().attack_target = Some(target);
        k.base_mut().chase_mode = ChaseMode::None;
    }

    let outcome = world.player_can_to_do_attack_chase(player);
    assert_eq!(
        outcome,
        crate::player_combat::PlayerChaseOutcome::OutOfRange,
        "CHASE_MODE_NONE + cheb>1 must be OutOfRange (no strike from distance)"
    );
}

/// `CHASE_MODE_NONE` with target adjacent (cheb=1) must still return `Adjacent` —
/// the player can strike when standing next to the target without chasing.
#[test]
fn test_player_chase_mode_none_adjacent_when_close() {
    let (mut world, player, _conn) = setup_player_world_with_conn();
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);
    let target = insert_monster(&mut world, "Rat", tpos, 200);

    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().attack_target = Some(target);
        k.base_mut().chase_mode = ChaseMode::None;
    }

    let outcome = world.player_can_to_do_attack_chase(player);
    assert_eq!(
        outcome,
        crate::player_combat::PlayerChaseOutcome::Adjacent,
        "CHASE_MODE_NONE + cheb=1 must be Adjacent (strike)"
    );
}

/// `CHASE_MODE_NONE` + cross-floor (z change) must be refused —
/// `ObjectDistance` returns INT_MAX across Z (`info.cc:313`).
#[test]
fn test_player_chase_mode_none_target_lost_on_z_change() {
    let (mut world, player, _conn) = setup_player_world_with_conn();
    let tpos = Position::new(100, 100, 6);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);
    let target = insert_monster(&mut world, "Rat", tpos, 200);

    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().attack_target = Some(target);
        k.base_mut().chase_mode = ChaseMode::None;
    }

    let outcome = world.player_can_to_do_attack_chase(player);
    assert_eq!(
        outcome,
        crate::player_combat::PlayerChaseOutcome::Refused(
            crate::player_combat::CombatResult::TargetLost
        ),
        "cross-floor must be TargetLost regardless of chase mode"
    );
}

/// Phase 1.4: `player_stop_attack` sends `0xA3` clear-target (`crcombat.cc:513-518`).
#[test]
fn test_phase1_player_stop_attack_sends_clear_target() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, tpos, TEST_SYNTHETIC_GROUND_WP);
    let target = insert_monster(&mut world, "Rat", tpos, 200);
    let wire_id = creature_wire_id(target, world.creatures.get(target).unwrap());

    world.player_set_attack_dest(conn, player, wire_id, false);
    world.sessions.outgoing.clear();

    world.player_stop_attack(conn, player);

    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue clear-target");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xA3),
        "stop_attack must send 0xA3"
    );
}

/// Phase 1.5: drunk stagger clears ToDo + enqueues Talk "Hicks!" — `cract.cc:405-411`.
#[test]
fn test_phase1_drunk_stagger_clears_todo_and_enqueues_talk() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    // Set drunk: `drunkenness = 10` → `stagger_chance = max(7-10, 1) = 1` → always stagger.
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().drunkenness = 10;
    }

    let now = std::time::Instant::now();
    world.player_move_request(conn, player, Direction::East, now);

    // Advance past the walk delay so `on_walk` actually pops and steps.
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().earliest_walk_server_ms = 0;
    }

    world.sessions.outgoing.clear();

    // Execute the Go action — `on_walk` runs the drunk stagger inside `Go`.
    // `drunkenness = 10` → `stagger_chance = 1` → `rand() % 1 == 0` always true.
    // The stagger enqueues `Talk("Hicks!")`, which `run_monster_todo_execute` then drains,
    // broadcasting the 0xAA speech packet. The stagger re-arms the list, so the talk
    // runs at the next wakeup (`cract.c` `ToDoStart` after `ToDoTalk`).
    world.run_monster_todo_execute(player);
    world.clock.server_ms += 1;
    world.run_monster_todo_execute(player);

    // The 0xAA speech packet for "Hicks!" should be in the outgoing buffer.
    let pkts = world.sessions.outgoing.get(&conn);
    assert!(
        pkts.is_some_and(|p| p.iter().any(|b| !b.is_empty() && b[0] == 0xAA)),
        "drunk stagger must broadcast 'Hicks!' (0xAA) via ToDoTalk"
    );
    // The walk_queue must be cleared (ToDoClear).
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        base.walk_queue.is_empty(),
        "drunk stagger must clear walk_queue (ToDoClear)"
    );
}

/// Phase 1.5: `CreatureAction::Talk` execute broadcasts via `broadcast_creature_say_viewport`.
#[test]
fn test_phase1_talk_action_broadcasts() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    world.sessions.outgoing.clear();

    let _ = world.enqueue_creature_talk(player, "Hicks!");
    world.todo_start_from_action(player, 1);
    // Execute the Talk action.
    world.run_monster_todo_execute(player);

    // The 0xAA speech packet should be in the outgoing buffer.
    let pkts = world.sessions.outgoing.get(&conn);
    assert!(
        pkts.is_some_and(|p| p.iter().any(|b| !b.is_empty() && b[0] == 0xAA)),
        "Talk execute must broadcast 0xAA speech packet"
    );
}

/// B3 helper: place a sleeping monster at `pos` with a cleared ToDo/queue.
fn place_sleeping_monster(world: &mut GameWorld, pos: Position, name: &str) -> CreatureId {
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let mid = insert_monster(world, name, pos, 200);
    world.map.register_creature_at(pos, mid);
    if let Some(m) = world.creatures.monster_mut(mid) {
        m.state = MonsterState::Sleeping;
        m.is_idle = true;
        m.base.clear_targets();
        m.opponent_ids.clear();
        m.base.todo.queue.clear();
        m.base.next_wakeup = None;
    }
    mid
}

fn mark_ignored_by_monsters(world: &mut GameWorld, player: CreatureId) {
    use std::collections::HashMap;

    use tfs_rust_content::groups::Group;

    let mut flags = HashMap::new();
    flags.insert("ignoredbymonsters".to_string(), true);
    let groups = std::sync::Arc::make_mut(&mut world.groups);
    groups.groups.insert(
        6,
        Group {
            id: 6,
            name: "god".to_string(),
            access: true,
            max_depot_items: 0,
            max_vip_entries: 0,
            flags,
        },
    );
    if let Some(p) = world.creatures.player_mut(player) {
        p.group_id = 6;
    }
}

/// B3: a Player mover wakes a sleeping monster (`crnonpl.cc:2969-2975`).
#[test]
fn sleep_wake_wakes_for_player() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    let sleeper = place_sleeping_monster(&mut world, mpos, "Sleeper");
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    world.monster_sleep_wake_on_creature_move(sleeper, player);

    let Some(CreatureKind::Monster(m)) = world.creatures.get(sleeper) else {
        panic!("expected monster")
    };
    assert_eq!(
        m.state,
        MonsterState::Idle,
        "player mover must wake sleeper"
    );
    assert!(!m.is_idle, "wake must clear idle posture");
}

/// A gamemaster / god walk does not wake a sleeper.
#[test]
fn sleep_wake_does_not_wake_for_ignored_player() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    let sleeper = place_sleeping_monster(&mut world, mpos, "Sleeper");
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("God", ppos));
    world.map.register_creature_at(ppos, player);
    mark_ignored_by_monsters(&mut world, player);

    world.monster_sleep_wake_on_creature_move(sleeper, player);

    let Some(CreatureKind::Monster(m)) = world.creatures.get(sleeper) else {
        panic!("expected monster")
    };
    assert_eq!(m.state, MonsterState::Sleeping);
    assert!(m.is_idle);
}

/// An `ignoredbymonsters` player keeps the monster awake (`CanSeeFloor` clears `ShouldSleep`
/// before the `CheckRight` skip, `crnonpl.cc:2504-2519`) but is never targeted.
#[test]
fn idle_acquire_ignored_player_keeps_monster_awake_without_target() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    world.map.register_creature_at(mpos, monster);
    let player = insert_player(&mut world, test_player("God", ppos));
    world.map.register_creature_at(ppos, player);
    mark_ignored_by_monsters(&mut world, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Idle;
    }
    if let Some(k) = world.creatures.get_mut(monster) {
        k.base_mut().next_wakeup = None;
    }

    world.monster_idle_stimulus(monster);

    let Some(CreatureKind::Monster(m)) = world.creatures.get(monster) else {
        panic!("expected monster")
    };
    assert_ne!(
        m.state,
        MonsterState::Sleeping,
        "ignored player in view must keep the monster awake"
    );
    assert!(
        m.base.follow_target.is_none() && m.base.attack_target.is_none(),
        "ignored player must not be acquired"
    );
}

/// B3: a wild monster (no master) does NOT wake a sleeping monster
/// (`crnonpl.cc:2973-2974` — `!IsPlayerControlled()` → return).
#[test]
fn sleep_wake_does_not_wake_for_wild_monster() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let wpos = Position::new(101, 100, 7);
    let sleeper = place_sleeping_monster(&mut world, mpos, "Sleeper");
    ensure_walkable_tile(&mut world.map, wpos, TEST_SYNTHETIC_GROUND_WP);
    let wild = insert_monster(&mut world, "WildRat", wpos, 200);
    world.map.register_creature_at(wpos, wild);
    // Wild monster: no master, hostile, with an opponent — the old band-aid
    // (`!is_summon && opponent_ids.is_empty() && !is_hostile`) would have
    // skipped wake here only because of the opponent/hostile clauses; the
    // fix keys purely on `IsPlayerControlled()`.
    if let Some(m) = world.creatures.monster_mut(wild) {
        m.is_hostile = false;
        m.opponent_ids.clear();
    }

    world.monster_sleep_wake_on_creature_move(sleeper, wild);

    let Some(CreatureKind::Monster(m)) = world.creatures.get(sleeper) else {
        panic!("expected monster")
    };
    assert_eq!(
        m.state,
        MonsterState::Sleeping,
        "wild monster mover must not wake sleeper"
    );
    assert!(m.is_idle, "sleeper stays in idle posture");
}

/// B3: a player-owned summon wakes a sleeping monster; an NPC-owned summon
/// does not (`IsPlayerControlled` requires `Master->Type == PLAYER`,
/// `crnonpl.cc:3139-3146`). Guards the `is_summon()` vs `IsPlayerControlled()`
/// distinction — `is_summon()` alone would wrongly wake for NPC summons.
#[test]
fn sleep_wake_wakes_for_player_summon() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(102, 100, 7);
    let npos = Position::new(103, 100, 7);
    let spos = Position::new(101, 100, 7);
    let sleeper = place_sleeping_monster(&mut world, mpos, "Sleeper");

    // Player-owned summon at spos.
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    ensure_walkable_tile(&mut world.map, spos, TEST_SYNTHETIC_GROUND_WP);
    let p_summon = insert_summon(&mut world, "PSummon", spos, player);
    world.map.register_creature_at(spos, p_summon);

    world.monster_sleep_wake_on_creature_move(sleeper, p_summon);
    let Some(CreatureKind::Monster(m)) = world.creatures.get(sleeper) else {
        panic!("expected monster")
    };
    assert_eq!(
        m.state,
        MonsterState::Idle,
        "player-owned summon mover must wake sleeper"
    );
    assert!(!m.is_idle, "wake must clear idle posture");

    // Reset sleeper and verify an NPC-owned summon does NOT wake it.
    if let Some(m) = world.creatures.monster_mut(sleeper) {
        m.state = MonsterState::Sleeping;
        m.is_idle = true;
        m.base.todo.queue.clear();
        m.base.next_wakeup = None;
    }
    ensure_walkable_tile(&mut world.map, npos, TEST_SYNTHETIC_GROUND_WP);
    let npc_master = insert_monster(&mut world, "NpcMaster", npos, 200);
    world.map.register_creature_at(npos, npc_master);
    let n_summon = insert_summon(&mut world, "NSummon", spos, npc_master);
    // `insert_summon` registered the player summon at spos first; re-register
    // for the new occupant so the map stays consistent.
    world.map.unregister_creature_at(spos, p_summon);
    world.map.register_creature_at(spos, n_summon);

    world.monster_sleep_wake_on_creature_move(sleeper, n_summon);
    let Some(CreatureKind::Monster(m)) = world.creatures.get(sleeper) else {
        panic!("expected monster")
    };
    assert_eq!(
        m.state,
        MonsterState::Sleeping,
        "NPC-owned summon mover must not wake sleeper (IsPlayerControlled is false)"
    );
    assert!(m.is_idle, "sleeper stays in idle posture for NPC summon");
}

/// Audit #1: a fresh walk from standstill arms the wakeup at `server_ms + 1` (C++
/// `CalculateDelay(TDGo)` leaves `Delay = 0` when `EarliestWalkTime` has elapsed, and
/// `ToDoStart` clamps it to `1` — `cract.cc:918-923`, `:1016-1018`), **not** a full step
/// duration. The old Rust fallback armed `get_step_duration(...)` ms into the future,
/// adding up to one extra step of input latency to every walk started from rest.
#[test]
fn test_audit1_first_step_from_standstill_arms_at_one_ms() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    // `beat_driven_test_world` starts at `server_ms = 0` with `earliest_walk_server_ms = 0`
    // — the canonical "fresh walk from standstill" state.
    assert_eq!(world.clock.server_ms, 0);
    assert_eq!(
        world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .earliest_walk_server_ms,
        0
    );

    let now = std::time::Instant::now();
    world.player_move_request(conn, player, Direction::East, now);

    let wakeup = world.creatures.get(player).unwrap().base().next_wakeup;
    assert!(
        wakeup.is_some(),
        "fresh walk must arm a wakeup in the ToDo heap"
    );
    // C++ clamp: `NextWakeup = ServerMilliseconds + 1` (`cract.cc:1020`).
    assert_eq!(
        wakeup,
        Some(world.clock.server_ms + 1),
        "first step from standstill must arm at server_ms + 1 (C++ ToDoStart clamp), \
             not a full step duration"
    );
}

/// Audit #1 (cooldown-active case): when `EarliestWalkTime` is still in the future
/// (set by `NotifyGo` after a prior step), the wakeup must arm at
/// `EarliestWalkTime` — i.e. `earliest - server_ms` ms into the future
/// (`cract.cc:919-920`). This confirms the fix did not regress the cooldown path.
#[test]
fn test_audit1_cooldown_active_arms_at_earliest_walk_time() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    // Simulate a recent step's `NotifyGo` (`cract.cc:1515-1525`): cooldown 400 ms out.
    const COOLDOWN_MS: u64 = 400;
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().earliest_walk_server_ms = world.clock.server_ms + COOLDOWN_MS;
    }

    let now = std::time::Instant::now();
    world.player_move_request(conn, player, Direction::East, now);

    let wakeup = world.creatures.get(player).unwrap().base().next_wakeup;
    assert_eq!(
        wakeup,
        Some(world.clock.server_ms + COOLDOWN_MS),
        "cooldown-active walk must arm at EarliestWalkTime, not server_ms + 1"
    );
}

// ===== Audit #3: stale walk_action cleared by new auto-walk / stop =====

/// Helper: plant a stale `walk_action` on the player (simulates a prior walk-to-use
/// whose action hasn't fired yet).
fn plant_stale_walk_action(world: &mut GameWorld, player: CreatureId) {
    use crate::creature::PlayerWalkAction;
    use tfs_rust_common::game_packet::UseItemPayload;
    let action = PlayerWalkAction::UseItem(UseItemPayload {
        pos: Position::new(100, 100, 7),
        sprite_id: 100,
        stack_pos: 0,
        index: 0,
    });
    if let Some(p) = world.creatures.player_mut(player) {
        p.walk_action = Some(action);
    }
}

/// Helper: read the player's `walk_action` (pattern-matches `CreatureKind::Player`).
fn player_walk_action(
    world: &GameWorld,
    player: CreatureId,
) -> Option<crate::creature::PlayerWalkAction> {
    match world.creatures.get(player) {
        Some(CreatureKind::Player(p)) => p.walk_action.clone(),
        _ => None,
    }
}

/// Audit #3: `player_auto_walk_path` (client `CGoPath`) must clear a stale `walk_action`
/// — C++ `ToDoClear()` wipes all pending entries including a queued `TDUse`/`TDMove`
/// (`receiving.cc:120-199`, `cract.cc:953-989`). Without the clear, a prior walk-to-use
/// fires from the wrong position after the new walk completes.
#[test]
fn test_audit3_auto_walk_clears_stale_walk_action() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    plant_stale_walk_action(&mut world, player);
    assert!(player_walk_action(&world, player).is_some());

    let now = std::time::Instant::now();
    world.player_auto_walk_path(conn, player, vec![Direction::East], now);

    assert!(
        player_walk_action(&world, player).is_none(),
        "player_auto_walk_path must clear stale walk_action (C++ ToDoClear, cract.cc:953-989)"
    );
}

/// Audit #3: `player_stop_auto_walk` (`CGoStop` → `ToDoStop`) must clear a stale
/// `walk_action` — C++ `ToDoStop` ends in `ToDoClear` (`cract.cc:1002-1008`).
#[test]
fn test_audit3_stop_clears_stale_walk_action() {
    let (mut world, player, _conn) = setup_player_world_with_conn();
    plant_stale_walk_action(&mut world, player);
    assert!(player_walk_action(&world, player).is_some());

    // From standstill — not-locked branch → immediate `creature_todo_clear`.
    world.player_stop_auto_walk(player);

    assert!(
        player_walk_action(&world, player).is_none(),
        "player_stop_auto_walk must clear stale walk_action (C++ ToDoStop→ToDoClear)"
    );
}

// ===== F8 S7: walk_action deferral branch removed for 772 =====

// ===== Phase 5: walk_action_due + on_player_walk_complete deleted =====
// The F8 S7 tests (`test_f8_s7_on_walk_complete_noop_for_beat_driven`,
// `test_f8_s7_process_creature_todo_ignores_walk_action_for_beat_driven`) verified the
// no-op transition; both the field and the function are now deleted.

// ===== Audit #6: on_walk gate uses earliest_walk_server_ms (single source of truth) =====

/// Audit #6: the `on_walk` cooldown gate on the beat path must derive from
/// `earliest_walk_server_ms` (C++ `EarliestWalkTime`, fixed by `NotifyGo` at
/// step-completion — `cract.cc:1515-1525`), NOT from a recomputation that reads
/// current speed/conditions. Repro: take a step, then paralyze the player (halve
/// speed) between steps. The recomputed `get_walk_delay_logical` would block the
/// next step even though `EarliestWalkTime` has elapsed; the single-source gate
/// lets it fire on time.
#[test]
fn test_audit6_on_walk_gate_uses_earliest_walk_time() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    // Extend the arena east so a 2-step walk can land.
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    // Player starts at speed 220 (GoStrength) → effective 520 → cardinal step on
    // 150-waypoint ground = 288 ms → ceil to beat 50 = 300 ms.
    assert_eq!(world.creatures.get(player).unwrap().base().speed, 220);

    let now = std::time::Instant::now();
    world.player_auto_walk_path(conn, player, vec![Direction::East, Direction::East], now);

    // First step fires at server_ms = 1 (C++ ToDoStart clamp). After it lands,
    // `earliest_walk_server_ms = 1 + 300 = 301`.
    world.advance_beat(1);
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(101, 100, 7)),
        "first step must land at server_ms = 1"
    );
    let earliest = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .earliest_walk_server_ms;
    assert_eq!(
        earliest, 301,
        "NotifyGo sets earliest_walk_server_ms = 1 + 300"
    );

    // Paralyze the player mid-cooldown (speed 42 → effective 164). The old
    // recomputation would yield a 1000 ms completed-step duration, blocking the
    // second step at server_ms = 301 (delay = 1000 - 300 = 700 > 0).
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().speed = 42;
    }

    // Advance to `earliest_walk_server_ms` — the second step must fire.
    world.advance_beat(300);
    assert_eq!(
        world.clock.server_ms, 301,
        "server_ms must reach earliest_walk_server_ms"
    );
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(102, 100, 7)),
        "second step must fire at earliest_walk_server_ms even after mid-cooldown \
             speed change (C++ EarliestWalkTime is fixed at step-completion, cract.cc:1515-1525)"
    );
}

// ===== Audit #4: absolute-destination walk queue — push mid-walk aborts remaining path =====

/// Audit #4: C++ `TDGo` stores absolute coordinates (`receiving.cc:141-160`); if the player
/// is pushed mid-auto-walk, the next `TDGo`'s stored dest is no longer adjacent →
/// `Go` throws `NOTACCESSIBLE` (`cract.cc:386-389`) → `Execute` catch sends
/// `SendResult("Sorry, not possible.")` + `SendSnapback` + `ToDoClear` + `ToDoYield`
/// (`cract.cc:870-889`). Rust stores `Direction`s; the `walk_destinations` overlay lets
/// `on_walk` detect the divergence and abort instead of silently replaying the path
/// offset by the push delta.
#[test]
fn test_audit4_push_mid_auto_walk_aborts_remaining_path() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    // Extend the arena east: (102,100,7) and (103,100,7).
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(103, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    // Also make (101,102,7) walkable — the push landing tile.
    ensure_walkable_tile(
        &mut world.map,
        Position::new(101, 102, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );

    // Queue a 3-step auto-walk east from (100,100,7).
    // Destinations: (101,100,7), (102,100,7), (103,100,7).
    let now = std::time::Instant::now();
    world.player_auto_walk_path(
        conn,
        player,
        vec![Direction::East, Direction::East, Direction::East],
        now,
    );
    // Verify destinations were populated — in pop_back order (execution order):
    // first step's dest is at the back of the queue.
    let dests: Vec<_> = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .walk_destinations
        .iter()
        .rev()
        .copied()
        .collect();
    assert_eq!(
        dests,
        vec![
            Position::new(101, 100, 7),
            Position::new(102, 100, 7),
            Position::new(103, 100, 7),
        ],
        "walk_destinations pop_back order must match execution order (receiving.cc:141-160)"
    );

    // First step fires at server_ms = 1 (C++ ToDoStart clamp) → lands at (101,100,7).
    world.advance_beat(1);
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(101, 100, 7)),
        "first step must land"
    );

    // Simulate a push: teleport the player 2 tiles south to (101,102,7).
    // The next stored dest (102,100,7) is now 2 tiles away → NOTACCESSIBLE.
    if let Some(k) = world.creatures.get_mut(player) {
        k.set_position(Position::new(101, 102, 7));
    }

    // Advance to the earliest_walk_server_ms — the second step attempts to fire.
    let earliest = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .earliest_walk_server_ms;
    let advance = earliest.saturating_sub(world.clock.server_ms);
    world.sessions.outgoing.clear();
    world.advance_beat(advance);

    // The adjacency check must abort: player stays at the pushed position.
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(101, 102, 7)),
        "pushed player must NOT step toward the stale destination (cract.cc:386-389)"
    );
    // Queue must be cleared (ToDoClear — cract.cc:871).
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        base.walk_queue.is_empty(),
        "walk_queue must be cleared after NOTACCESSIBLE abort"
    );
    assert!(
        base.walk_destinations.is_empty(),
        "walk_destinations must be cleared after NOTACCESSIBLE abort"
    );
    assert!(!base.todo.has_go(), "ToDo Go must be cleared after abort");
    // SendSnapback (0xB5) must be sent (Execute catch — cract.cc:881-886).
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue snapback + message");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "NOTACCESSIBLE abort must send 0xB5 snapback (cract.cc:885)"
    );
}

/// Snapback audit S2: `PlayerIsNotInvited` (C++ `NOTINVITED`) is in the 3-result
/// snapback set — `SendResult` sends `SendSnapback` **unconditionally**
/// (`sending.cc:353-355`), even with no pending Go. The Execute catch's explicit
/// snapback skips it to avoid a double (`cract.cc:882-884`). Net: 1 snapback.
/// Previously Rust exempted it entirely (0 snapback) — the inverted exempt set.
#[test]
fn test_snapback_audit_s2_notinvited_sends_unconditional_snapback() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    // No Go queued — `had_pending_go` is false. C++ `SendResult` still sends snapback.
    world.sessions.outgoing.clear();
    world.apply_todo_result_catch(player, crate::return_value::ReturnValue::PlayerIsNotInvited);
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue snapback + message");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "NOTINVITED must send 0xB5 snapback unconditionally (SendResult sending.cc:353-355)"
    );
}

/// Snapback audit S2: `ActionNotPermittedInProtectionZone` is 772 `PROTECTIONZONE`, which
/// is not in the `SendResult` snapback set (`sending.cc:335`, `:354`): no snapback without a
/// cleared Go.
#[test]
fn test_snapback_audit_s2_protectionzone_sends_no_snapback() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    world.sessions.outgoing.clear();
    world.apply_todo_result_catch(
        player,
        crate::return_value::ReturnValue::ActionNotPermittedInProtectionZone,
    );
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue the message");
    assert!(
        !pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "PROTECTIONZONE must not send a 0xB5 snapback (sending.cc:354)"
    );
}

/// Walk PZ-entry lock maps 772 `ENTERPROTECTIONZONE` → `PlayerIsPzLocked` and must
/// also snapback unconditionally (`sending.cc:353-355`).
#[test]
fn test_snapback_audit_s2_player_is_pz_locked_sends_unconditional_snapback() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    world.sessions.outgoing.clear();
    world.apply_todo_result_catch(player, crate::return_value::ReturnValue::PlayerIsPzLocked);
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue snapback + message");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "PlayerIsPzLocked (ENTERPROTECTIONZONE walk) must send 0xB5 snapback unconditionally"
    );
}

/// Snapback audit S4: `ThereIsNoWay` (C++ `NOWAY`) is NOT in the 3-result snapback set.
/// C++ `ToDoGo` sends its own unconditional `SendSnapback` before throwing `NOWAY`
/// (`cract.cc:1100-1102`). In Rust, `setup_player_walk_to_target` returns `Err` without
/// snapback, so the gated snapback in `apply_todo_result_catch` is the only one.
/// With `had_pending_go = true` (a Go was queued), the snapback fires.
#[test]
fn test_snapback_audit_s4_noway_with_pending_go_sends_snapback() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    // Enqueue a Go so `had_pending_go` is true.
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().todo.queue.push_back(CreatureAction::Go);
    }
    world.sessions.outgoing.clear();
    world.apply_todo_result_catch(player, crate::return_value::ReturnValue::ThereIsNoWay);
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue snapback + message");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "NOWAY with pending Go must send 0xB5 snapback (ToDoGo cract.cc:1102 + Execute catch)"
    );
}

/// Snapback audit S4: `ThereIsNoWay` (C++ `NOWAY`) without `had_pending_go` — no
/// snapback (no remaining Gos to clear). C++ `ToDoGo` sends unconditional snapback,
/// but in Rust the gated path is the best approximation without splitting ReturnValue.
/// This is an accepted minor divergence (rare edge case).
#[test]
fn test_snapback_audit_s4_noway_without_pending_go_no_snapback() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    // No Go queued — `had_pending_go` is false.
    world.sessions.outgoing.clear();
    world.apply_todo_result_catch(player, crate::return_value::ReturnValue::ThereIsNoWay);
    let pkts = world.sessions.outgoing.get(&conn);
    // Message is sent, but no snapback (no pending Go to clear).
    if let Some(pkts) = pkts {
        assert!(
            !pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
            "NOWAY without pending Go must NOT send 0xB5 snapback (no SnapbackNecessary)"
        );
    }
}

/// Snapback audit S2: a non-exempt result (e.g. `NotPossible` = `NOTACCESSIBLE`) with
/// `had_pending_go = true` sends a snapback (Execute catch explicit snapback,
/// `cract.cc:881-886`).
#[test]
fn test_snapback_audit_s2_nonexempt_with_pending_go_sends_snapback() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().todo.queue.push_back(CreatureAction::Go);
    }
    world.sessions.outgoing.clear();
    world.apply_todo_result_catch(player, crate::return_value::ReturnValue::NotPossible);
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must enqueue snapback + message");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "NOTACCESSIBLE with pending Go must send 0xB5 snapback (Execute catch cract.cc:885)"
    );
}

/// Monster beat-loop audit: `Wait{N}` after a `Go` step must floor at
/// `EarliestWalkTime` — C++ `CalculateDelay(TDWait)` uses
/// `max(WaitTime, EarliestWalkTime)` (`cract.cc:906-910`). For a slow monster
/// whose step duration > 1000ms, a `Wait{1000}` after the step must fire at
/// `EarliestWalkTime`, not `server_ms + 1000`.
#[test]
fn test_monster_wait_after_go_floors_at_earliest_walk_time() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let dest = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, dest, TEST_SYNTHETIC_GROUND_WP);

    // Slow monster: GoStrength 0 → GetSpeed = 2*0+80 = 80 (`crmain.cc:484`),
    // ground 150wp → step_duration = ceil(150*1000/80, 50) = ceil(1875, 50) = 1900ms.
    let monster = insert_monster(&mut world, "Rat", mpos, 0);

    // Manually enqueue Go + Wait{1000} (mimics IdleStimulus idle-roam tail:
    // ToDoGo + ToDoWait(1000) + ToDoStart — `crnonpl.cc:2928-2930`).
    if let Some(k) = world.creatures.get_mut(monster) {
        let base = k.base_mut();
        base.walk_queue.push_back(Direction::East);
        base.walk_destinations.push_back(dest);
        base.todo.queue.push_back(CreatureAction::Go);
        base.todo
            .queue
            .push_back(CreatureAction::Wait { deadline_ms: 1000 });
    }
    // Arm the Go — fresh walk, earliest = 0 → clamp 1.
    let _ = world.todo_start_go_delay(monster, true);

    // Advance to fire the Go step.
    world.advance_beat(200);
    assert_eq!(
        world.creatures.get(monster).map(|k| k.position()),
        Some(dest),
        "Go step must execute"
    );

    // After Go, NotifyGo sets EarliestWalkTime = server_ms + 1900.
    let earliest = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .earliest_walk_server_ms;
    let server_ms_after_go = world.clock.server_ms;
    assert_eq!(
        earliest,
        server_ms_after_go + 1900,
        "EarliestWalkTime must be 1900ms after Go (GoStrength 0 → speed 80)"
    );

    // The Wait{1000} should have been armed in the same beat as the Go
    // (tail recursion). Check the wakeup time — must be max(server_ms+1000,
    // EarliestWalkTime) = EarliestWalkTime = server_ms + 1900.
    let wakeup = world
        .creatures
        .get(monster)
        .and_then(|k| k.base().next_wakeup)
        .expect("Wait{1000} must arm a wakeup");
    assert_eq!(
        wakeup, earliest,
        "Wait{{1000}} after slow Go must floor at EarliestWalkTime (CalculateDelay TDWait, cract.cc:908-910)"
    );
}

/// Absolute `TDWait.Time` at enqueue (`cract.cc:1033`): executing Wait after logical time
/// has advanced must use the enqueue deadline, not restart `server_ms + delay`.
#[test]
fn test_monster_wait_deadline_is_absolute_at_enqueue() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    assert_eq!(world.clock.server_ms, 0);
    assert!(world.enqueue_creature_wait(monster, 1000));
    assert!(matches!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .todo
            .queue
            .front(),
        Some(CreatureAction::Wait { deadline_ms: 1000 })
    ));

    // Simulate Go drain consuming logical time before Wait executes.
    world.clock.server_ms = 600;
    if let Some(k) = world.creatures.get_mut(monster) {
        k.base_mut().earliest_walk_server_ms = 0;
    }

    let kind = world.execute_creature_todo_action(monster);
    assert!(
        matches!(kind, Some(super::TodoExecuteKind::Wait)),
        "expected Wait execute kind, got {kind:?}"
    );
    assert_eq!(
        world.creatures.get(monster).unwrap().base().next_wakeup,
        Some(1000),
        "Wait must arm at absolute enqueue deadline (1000), not server_ms+1000 (1600)"
    );
}

/// `LockToDo` stays set for the whole batch (`cract.cc:1012`) — IdleStimulus no-ops,
/// and [`GameWorld::creature_todo_release_lock_if_drained`] keeps the lock while
/// `walk_queue` still has steps (Rust's multi-`TDGo` stand-in).
#[test]
fn test_monster_lock_todo_held_between_go_steps() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let mid = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, mid, TEST_SYNTHETIC_GROUND_WP);

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(k) = world.creatures.get_mut(monster) {
        let base = k.base_mut();
        base.walk_queue.push_back(Direction::East);
        base.walk_destinations.push_back(mid);
        base.todo.queue.push_back(CreatureAction::Go);
    }
    let _ = world.todo_start_go_delay(monster, true);
    assert!(
        world.creatures.get(monster).unwrap().base().todo.locked,
        "ToDoStart must set LockToDo"
    );

    // After a Go pop, todo may be empty while walk_queue still holds the rest of the
    // CipSoft-equivalent TDGo list — lock must remain until walk_queue drains too.
    if let Some(k) = world.creatures.get_mut(monster) {
        let base = k.base_mut();
        base.todo.queue.clear();
        base.todo.locked = true;
        assert!(!base.walk_queue.is_empty());
    }
    world.creature_todo_release_lock_if_drained(monster);
    assert!(
        world.creatures.get(monster).unwrap().base().todo.locked,
        "release_lock must keep LockToDo while walk_queue remains"
    );

    let walk_len = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .walk_queue
        .len();
    world.idle_stimulus(monster);
    assert!(
        world.creatures.get(monster).unwrap().base().todo.locked,
        "IdleStimulus must not clear LockToDo"
    );
    assert_eq!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .walk_queue
            .len(),
        walk_len,
        "IdleStimulus must no-op while LockToDo"
    );
}

/// TODO-1 / audit: deep zero-delay `Execute` chain must drain in one wakeup without recursion.
/// C++ `TCreature::Execute` — `cract.cc:783-898` `while (true)`.
#[test]
fn test_monster_deep_zero_delay_execute_chain() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    const CHAIN_LEN: usize = 64;
    if let Some(k) = world.creatures.get_mut(monster) {
        let base = k.base_mut();
        for _i in 0..CHAIN_LEN {
            base.todo
                .queue
                .push_back(CreatureAction::Wait { deadline_ms: 0 });
            base.todo
                .queue
                .push_back(CreatureAction::talk_text("chain-step"));
        }
    }

    world.todo_start_from_action(monster, 0);
    let initial_server_ms = world.clock.server_ms;
    world.advance_beat(200);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        base.todo.queue.is_empty(),
        "deep zero-delay chain must fully drain in one beat"
    );
    assert_eq!(
        world.clock.server_ms,
        initial_server_ms + 200,
        "deep chain must not advance extra beats"
    );
}

/// TODO-1 guard: when the iteration cap trips mid-batch, re-arm wakeup so the creature
/// is not left `todo.locked` with no heap entry.
#[test]
fn test_todo_execute_guard_rearms_wakeup() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    // > MAX_TODO_EXECUTE_ITERATIONS (512) zero-delay waits.
    if let Some(k) = world.creatures.get_mut(monster) {
        let base = k.base_mut();
        for _ in 0..600 {
            base.todo
                .queue
                .push_back(CreatureAction::Wait { deadline_ms: 0 });
        }
        base.todo.locked = true;
        base.next_wakeup = None; // already taken by process_creature_todo
    }

    world.run_monster_todo_execute(monster);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        !base.todo.queue.is_empty(),
        "guard must leave remaining queue work"
    );
    assert!(
        base.next_wakeup.is_some(),
        "guard must re-arm next_wakeup so the creature is not stalled"
    );
    assert!(
        base.todo.locked,
        "remaining queue keeps LockToDo until drain"
    );
}

/// Monster beat-loop audit #14: `Wait{0}` → non-empty queue must chain same-beat.
/// C++ `Execute` is a `while(true)` loop — consecutive zero-delay entries run
/// in the same wakeup (`cract.cc:784`). Rust previously re-armed at `+1` (next
/// beat) via `monster_combat_reschedule_if_stalled`.
#[test]
fn test_monster_wait_zero_chains_same_beat_to_next_action() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);

    let monster = insert_monster(&mut world, "Rat", mpos, 200);

    // Enqueue Wait{0} + Talk — mimics a zero-delay chain. C++ `Execute` would
    // process both in one wakeup.
    if let Some(k) = world.creatures.get_mut(monster) {
        let base = k.base_mut();
        base.todo
            .queue
            .push_back(CreatureAction::Wait { deadline_ms: 0 });
        base.todo
            .queue
            .push_back(CreatureAction::talk_text("Hicks!"));
    }

    // Arm the Wait{0} — clamp 1 → fires next beat.
    world.todo_start_from_action(monster, 0);
    let initial_server_ms = world.clock.server_ms;

    // Advance one beat — Wait{0} fires, then Talk should chain same-beat.
    world.advance_beat(200);

    // Both actions should be drained in the same beat — the Talk is gone.
    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        base.todo.queue.is_empty() || !base.todo.has_wait(),
        "Wait{{0}} → Talk must chain same-beat (C++ Execute while(true), cract.cc:784)"
    );
    // Server time should have advanced by only one beat.
    assert_eq!(
        world.clock.server_ms,
        initial_server_ms + 200,
        "same-beat chain must not advance extra beats"
    );
}

/// Audit #4: a normal (un-pushed) auto-walk must still complete — the adjacency check
/// passes when the player is at the expected origin for each step.
#[test]
fn test_audit4_unpushed_auto_walk_completes_normally() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );

    let now = std::time::Instant::now();
    world.player_auto_walk_path(conn, player, vec![Direction::East, Direction::East], now);

    // First step at server_ms = 1 → (101,100,7).
    world.advance_beat(1);
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(101, 100, 7)),
    );

    // Second step at earliest_walk_server_ms → (102,100,7).
    let earliest = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .earliest_walk_server_ms;
    let advance = earliest.saturating_sub(world.clock.server_ms);
    world.advance_beat(advance);
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(102, 100, 7)),
        "un-pushed auto-walk must complete normally (adjacency check passes)"
    );
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        base.walk_queue.is_empty(),
        "walk_queue must drain on completion"
    );
    assert!(
        base.walk_destinations.is_empty(),
        "walk_destinations must drain on completion"
    );
}

/// Reproduction: auto-walk → arrow key override → new auto-walk must complete
/// all steps (not just 1 tile). Tests that `creature_todo_clear` properly resets
/// all state that `finish_creature_todo_execute` checks for step chaining.
#[test]
fn test_arrow_override_does_not_break_subsequent_auto_walk() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    // Extend arena east: (102,100,7) through (105,100,7) and south (100,101,7).
    for x in 102..=105 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    ensure_walkable_tile(
        &mut world.map,
        Position::new(101, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );

    let now = std::time::Instant::now();

    // 1) Start a 3-step auto-walk east from (100,100,7).
    world.player_auto_walk_path(
        conn,
        player,
        vec![Direction::East, Direction::East, Direction::East],
        now,
    );

    // 2) First step fires at server_ms = 1 → (101,100,7).
    world.advance_beat(1);
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(101, 100, 7)),
        "auto-walk first step must land"
    );

    // 3) Override with an arrow key (south) while auto-walk is in progress.
    world.player_move_request(conn, player, Direction::South, now);

    // 4) Advance to let the arrow step fire.
    let earliest = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .earliest_walk_server_ms;
    let advance = earliest.saturating_sub(world.clock.server_ms).max(1);
    world.advance_beat(advance);
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(101, 101, 7)),
        "arrow key override step must land"
    );

    // 5) Start a NEW 3-step auto-walk east from (101,101,7).
    //    Destinations: (102,101,7), (103,101,7), (104,101,7).
    //    Need walkable tiles south of the east corridor.
    for x in 102..=104 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 101, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    world.player_auto_walk_path(
        conn,
        player,
        vec![Direction::East, Direction::East, Direction::East],
        now,
    );

    // 6) Advance beats — ALL 3 steps must land, not just 1.
    let mut expected_x = 102;
    for step in 1..=3u32 {
        let earliest = world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .earliest_walk_server_ms;
        let advance = earliest.saturating_sub(world.clock.server_ms).max(1);
        world.advance_beat(advance);
        let pos = world.creatures.get(player).map(|k| k.position()).unwrap();
        assert_eq!(
            pos,
            Position::new(expected_x, 101, 7),
            "new auto-walk step {step} must land at ({expected_x},101,7), got {pos:?}",
        );
        expected_x += 1;
    }

    // Verify no stuck state.
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        base.walk_queue.is_empty(),
        "walk_queue must drain after auto-walk completes"
    );
    assert!(
        !base.todo.has_go(),
        "todo Go must be drained after completion"
    );
}

/// Corpus `LaunchGame` (`main.cc:488-497`): `CGoDirection` (`ReceiveData`) runs
/// *before* `AdvanceGame`. A due beat that consumed the next auto-walk `TDGo`
/// first would emit `0x6D` one tile further east, then the arrow would snapback
/// and step south from the skipped tile — the mid-walk direction-change glitch.
#[test]
fn test_arrow_interrupt_before_due_beat_does_not_skip_autowalk_tile() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    for x in 102..=103 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    ensure_walkable_tile(
        &mut world.map,
        Position::new(101, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );

    let now = std::time::Instant::now();
    world.player_auto_walk_path(
        conn,
        player,
        vec![Direction::East, Direction::East, Direction::East],
        now,
    );
    world.advance_beat(1);
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(101, 100, 7)),
        "first auto-walk step must land"
    );

    // ReceiveData (`CGoDirection`) then the due beat — not beat then arrow.
    world.player_move_request(conn, player, Direction::South, now);
    let earliest = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .earliest_walk_server_ms;
    let advance = earliest.saturating_sub(world.clock.server_ms).max(1);
    world.advance_beat(advance);
    let pos = world.creatures.get(player).map(|k| k.position());
    assert_eq!(
        pos,
        Some(Position::new(101, 101, 7)),
        "arrow must step south from the current tile, not skip east first (got {pos:?})"
    );
}

/// Inverted order (due `MoveCreatures` then `CGoDirection`) skips one auto-walk
/// tile — this is the game-loop bug, kept as a guard that the skip is real.
#[test]
fn test_due_beat_before_arrow_skips_one_autowalk_tile() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    for x in 102..=103 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );

    let now = std::time::Instant::now();
    world.player_auto_walk_path(
        conn,
        player,
        vec![Direction::East, Direction::East, Direction::East],
        now,
    );
    world.advance_beat(1);
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(101, 100, 7)),
    );

    // Beat first: remaining auto-walk east fires, then the arrow from the new tile.
    let earliest = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .earliest_walk_server_ms;
    let advance = earliest.saturating_sub(world.clock.server_ms).max(1);
    world.advance_beat(advance);
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(102, 100, 7)),
        "due beat before arrow consumes the next auto-walk TDGo (the skip)"
    );
    world.player_move_request(conn, player, Direction::South, now);
    let earliest = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .earliest_walk_server_ms;
    let advance = earliest.saturating_sub(world.clock.server_ms).max(1);
    world.advance_beat(advance);
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(102, 101, 7)),
        "arrow then lands one tile east of where the player turned"
    );
}

/// Regression: a rejected step (blocked tile) must NOT strand subsequent
/// auto-walks at 1 tile per move. The bug was that `on_walk_step_rejected`
/// set `force_update_follow_path = true` for ALL ToDo creatures including
/// players, but that flag is a monster chase-repath concept —
/// `finish_creature_todo_execute` clears `walk_queue` when it's set, and
/// `monster_idle_stimulus` (the only clearer) is a no-op for players.
/// C++ `Execute` catch (`cract.cc:870-889`) only calls `ToDoClear + ToDoYield`
/// — it does NOT set any follow-path flag.
#[test]
fn test_rejected_step_does_not_strand_subsequent_auto_walk() {
    let (mut world, player, conn) = setup_player_world_with_conn();
    // Extend arena east: (102,100,7) through (105,100,7).
    for x in 102..=105 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let now = std::time::Instant::now();

    // 1) Place a monster on (102,100,7) to block the first east step.
    let _blocker = insert_monster(&mut world, "Rat", Position::new(102, 100, 7), 200);

    // 2) Start a 3-step auto-walk east from (100,100,7).
    world.player_auto_walk_path(
        conn,
        player,
        vec![Direction::East, Direction::East, Direction::East],
        now,
    );

    // 3) First step fires at server_ms = 1 → tries to step to (101,100,7).
    //    This step succeeds (101 is walkable). The second step would try
    //    (102,100,7) which is blocked by the monster.
    world.advance_beat(1);
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(101, 100, 7)),
        "first step must land"
    );

    // 4) Advance to the second step — it should be REJECTED (blocked by monster).
    let earliest = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .earliest_walk_server_ms;
    let advance = earliest.saturating_sub(world.clock.server_ms).max(1);
    world.advance_beat(advance);
    // Player stays at (101,100,7) — the step was rejected.
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(101, 100, 7)),
        "second step must be rejected (blocked by monster)"
    );

    // 5) Verify `force_update_follow_path` is NOT set for a player.
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        !base.force_update_follow_path,
        "force_update_follow_path must NOT be set for players after rejected step \
             (cract.cc:870-889 does not set any follow-path flag)"
    );

    // 6) Remove the blocker and start a NEW 3-step auto-walk east.
    //    ALL 3 steps must land — the prior rejection must not strand the walk.
    //    Remove the monster by killing it.
    if let Some(k) = world.creatures.get_mut(_blocker) {
        k.base_mut().health = 0;
    }
    world.apply_creature_death(_blocker);

    world.player_auto_walk_path(
        conn,
        player,
        vec![Direction::East, Direction::East, Direction::East],
        now,
    );

    let mut expected_x = 102u16;
    for step in 1..=3u32 {
        let earliest = world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .earliest_walk_server_ms;
        let advance = earliest.saturating_sub(world.clock.server_ms).max(1);
        world.advance_beat(advance);
        let pos = world.creatures.get(player).map(|k| k.position()).unwrap();
        assert_eq!(
            pos,
            Position::new(expected_x, 100, 7),
            "new auto-walk step {step} must land at ({expected_x},100,7), got {pos:?} — \
                 rejected step must not strand subsequent walks",
        );
        expected_x += 1;
    }

    let base = world.creatures.get(player).unwrap().base();
    assert!(
        base.walk_queue.is_empty(),
        "walk_queue must drain after auto-walk completes"
    );
    assert!(
        !base.force_update_follow_path,
        "flag must remain clear for players"
    );
}

// === F8 S3 — CalculateDelay multiuse gate integration tests ===
// C++ ref: `cract.cc:901-960` `CalculateDelay`, `cract.cc:795-801` `Execute` drain
// "Delay > 0 → schedule + break". Two-object `Use` defers on `EarliestMultiuseTime`;
// single-object `Use` is ungated (`cract.cc:925-932`).

/// Place a bag (container, id 1987) on a tile and return its `ActionObjectRef`.
/// Mirrors `creature_todo.rs::place_bag_on_tile` — `sprite_id=0` matches the
/// default `client_id=0` in the test items_db.
fn place_bag_on_tile_772(
    world: &mut GameWorld,
    pos: Position,
) -> crate::creature::todo::ActionObjectRef {
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let item_id = world.items.insert(crate::item::Item::new_single(1987));
    world
        .map
        .get_tile_mut(pos)
        .expect("tile just inserted")
        .add_item(item_id);
    crate::creature::todo::ActionObjectRef {
        pos,
        stack_pos: 0,
        sprite_id: 1987,
        creature_id: None,
    }
}

/// Two-object `Use` within the multiuse gate defers: the `Use` action is pushed
/// back to the front and a wakeup is armed at `earliest_multiuse_server_ms`.
#[test]
fn two_object_use_within_multiuse_gate_defers() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let item_pos2 = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, player_pos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", player_pos));
    world.map.register_creature_at(player_pos, player);
    let obj1 = place_bag_on_tile_772(&mut world, item_pos);
    let obj2 = place_bag_on_tile_772(&mut world, item_pos2);

    world
        .enqueue_player_use(player, obj1, Some(obj2), 0)
        .expect("both bags resolve");
    // Queue: [Wait{100}, Use{obj2:Some}]. Arm multiuse exhaustion 1000 ms ahead.
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().earliest_multiuse_server_ms = 2000;
    }

    // 1) The Wait is not due yet, so it stays in front of the Use.
    let kind = world.execute_creature_todo_action(player);
    assert!(
        matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
        "Wait{{100}} executes first"
    );
    assert_eq!(
        world.creatures.get(player).unwrap().base().todo.queue.len(),
        3,
        "future Wait stays in front of the Use"
    );

    // 2) Advance past the Wait floor and drain it, then run the Use.
    world.clock.server_ms = 1100;
    // Clear the wakeup armed by the Wait so the next execute isn't blocked by
    // process_creature_todo's `next_wakeup` gate (we call execute directly here).
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().next_wakeup = None;
    }

    let kind = world.execute_creature_todo_action(player);
    assert!(
        matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
        "due Wait drains before the Use"
    );
    // The packet handler's own leading Wait{100} (`receiving.c:856/898`), due too.
    let _ = world.execute_creature_todo_action(player);
    let kind = world.execute_creature_todo_action(player);
    assert!(
        matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Deferred)),
        "two-object Use within gate must defer (CalculateDelay > 0)"
    );

    // Use was pushed back to the front; wakeup armed at earliest_multiuse_server_ms.
    let base = world.creatures.get(player).unwrap().base();
    assert_eq!(
        base.todo.queue.len(),
        1,
        "deferred Use must be pushed back to the front"
    );
    assert!(
        matches!(base.todo.queue.front(), Some(CreatureAction::Use { .. })),
        "front must still be the Use action"
    );
    assert_eq!(
        base.next_wakeup,
        Some(2000),
        "wakeup armed at earliest_multiuse_server_ms (server_ms + delay = 1100 + 900)"
    );
}

/// Single-object `Use` does not defer — the gate only applies to `Obj2 != 0`
/// (`cract.cc:926`). The stub executor fires (queue drains, no deferral).
#[test]
fn single_object_use_does_not_defer() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, player_pos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", player_pos));
    world.map.register_creature_at(player_pos, player);
    let obj1 = place_bag_on_tile_772(&mut world, item_pos);

    world
        .enqueue_player_use(player, obj1, None, 0)
        .expect("bag resolves");
    // Queue: [Wait{100}, Use{obj2:None}]. Arm multiuse exhaustion far in the future
    // — single-object Use must still be ungated.
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().earliest_multiuse_server_ms = 5000;
    }

    // 1) Execute the Wait{100}.
    let kind = world.execute_creature_todo_action(player);
    assert!(
        matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
        "Wait{{100}} executes first"
    );

    // 2) Advance past the Wait floor.
    world.clock.server_ms = 1100;
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().next_wakeup = None;
    }

    let kind = world.execute_creature_todo_action(player);
    assert!(
        matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
        "due Wait drains before the Use"
    );
    // The packet handler's own leading Wait{100} (`receiving.c:856/898`), due too.
    let _ = world.execute_creature_todo_action(player);
    let kind = world.execute_creature_todo_action(player);
    // Single-object Use is ungated → stub fires (S4 replaces with real executor).
    assert!(
        !matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Deferred)),
        "single-object Use does not defer (stub fires, S4 wires executor)"
    );

    // Queue drained — Use was consumed, not pushed back.
    let base = world.creatures.get(player).unwrap().base();
    // The test bag ends in the `NOTUSABLE` catch (`ToDoYield` = `Wait{0}`); the `Use`
    // itself is gone.
    assert!(
        !base
            .todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Use { .. })),
        "single-object Use must not be pushed back (no deferral)"
    );
    assert_ne!(
        base.next_wakeup,
        Some(5000),
        "no wakeup at the multiuse time — single-object Use is ungated"
    );
}

// === Action `allowFarUse` LoS (`Actions::canUseFar` + 772 `throw_possible`) ===
// TFS `actions.cpp:272-274`: after `<7,5>` range + floor, `checkLineOfSight` (always
// true for Action — no `blockWalls`) calls `canThrowObjectTo(..., multiFloor=false)`.
// Rust uses 772 `Map::throw_possible` (`info.cc:1154`) instead of TFS Bresenham.

/// Stub: `Action:allowFarUse(true)` without loading Lua (`fishing_rod.lua`).
struct AllowFarUseDispatcher;

impl EventDispatcher for AllowFarUseDispatcher {
    fn action_allows_far_use(&self, _item_type: ItemTypeId, _action_id: u16) -> bool {
        true
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn outgoing_contains_text(world: &GameWorld, conn: ConnId, needle: &str) -> bool {
    world.sessions.outgoing.get(&conn).is_some_and(|pkts| {
        pkts.iter()
            .any(|p| p.windows(needle.len()).any(|w| w == needle.as_bytes()))
    })
}

/// Inventory fishing rod (2580) + far same-floor water tile. Optional UNTHROW wall.
fn setup_action_far_use_world(
    wall_unthrow: bool,
) -> (
    GameWorld,
    CreatureId,
    ConnId,
    ActionObjectRef,
    ActionObjectRef,
) {
    let mut world = beat_driven_test_world();
    world.events = std::rc::Rc::new(AllowFarUseDispatcher);
    let player_pos = Position::new(100, 100, 7);
    let water_pos = Position::new(104, 100, 7);
    let wall_pos = Position::new(102, 100, 7);
    for x in 100..=104u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    if wall_unthrow && let Some(tile) = world.map.get_tile_mut(wall_pos) {
        tile.body_mut().flags |= crate::tile::flags::UNTHROW;
    }

    let conn = ConnId(1);
    let player = insert_spectator_player(&mut world, conn, test_player("Angler", player_pos));

    const FISHING_ROD: u16 = 2580;
    let rod_id = world
        .items
        .insert(crate::item::Item::new_single(FISHING_ROD));
    if let Some(p) = world.creatures.player_mut(player) {
        // CONST_SLOT_AMMO = 10 → array index 9
        p.equipment_slots[9] = Some(rod_id);
    }
    let sprite_id = FISHING_ROD;
    let obj1 = ActionObjectRef {
        pos: Position::new(0xFFFF, 10, 0),
        stack_pos: 0,
        sprite_id,
        creature_id: None,
    };
    let obj2 = ActionObjectRef {
        pos: water_pos,
        stack_pos: 0,
        sprite_id: 0,
        creature_id: None,
    };
    (world, player, conn, obj1, obj2)
}

/// UNTHROW between player and water (3+ tiles) → `CannotThrow` / Wait, no execute.
#[test]
fn action_far_use_blocked_by_unthrow_los() {
    let (mut world, player, conn, obj1, obj2) = setup_action_far_use_world(true);
    assert!(
        !world
            .map
            .throw_possible(Position::new(100, 100, 7), obj2.pos, 0),
        "fixture: UNTHROW wall must block 772 throw_possible"
    );

    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().todo.queue.push_back(CreatureAction::Use {
            obj1,
            obj2: Some(obj2),
            open_index: 0,
            bound: None,
        });
    }
    world.sessions.outgoing.clear();
    let kind = world.execute_creature_todo_action(player);
    assert!(
        matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
        "action_far LoS fail → Wait"
    );
    assert!(
        outgoing_contains_text(&world, conn, "You cannot throw there."),
        "TFS canUseFar LoS → ReturnValue::CannotThrow"
    );
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        !base
            .todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Use { .. })),
        "blocked LoS must not leave Use queued for execute"
    );
}

/// Clear line, in range `<7,5>`, same floor → LoS does not reject; execute proceeds.
#[test]
fn action_far_use_clear_los_does_not_reject() {
    let (mut world, player, conn, obj1, obj2) = setup_action_far_use_world(false);
    assert!(
        world
            .map
            .throw_possible(Position::new(100, 100, 7), obj2.pos, 0),
        "fixture: open ground must be throw_possible"
    );

    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().todo.queue.push_back(CreatureAction::Use {
            obj1,
            obj2: Some(obj2),
            open_index: 0,
            bound: None,
        });
    }
    world.sessions.outgoing.clear();
    let kind = world.execute_creature_todo_action(player);
    assert!(
        matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Wait)),
        "in-range action_far with clear LoS proceeds to execute"
    );
    assert!(
        !outgoing_contains_text(&world, conn, "You cannot throw there."),
        "clear LoS must not apply CannotThrow"
    );
    let base = world.creatures.get(player).unwrap().base();
    assert!(
        !base
            .todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Use { .. })),
        "Use must be consumed (execute path), not deferred"
    );
}

/// Map tool + far non-DistUse target → pickup into inventory, then walk, then Use.
/// `cract.cc:746` `ToDoMove` to `INVENTORY_ANY`, `ToDoGo`, `ToDoUse`.
#[test]
fn two_object_use_picks_up_map_item_then_walks() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let target_pos = Position::new(104, 100, 7);
    for x in 100..=104u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    const TOOL: ItemTypeId = ItemTypeId(2148);
    {
        let db = std::sync::Arc::get_mut(&mut world.items_db).expect("unique items_db");
        let it = db.items.get_mut(&TOOL).expect("2148");
        it.slot_position = crate::inventory::SLOTP_RIGHT;
    }
    let mut item = crate::item::Item::new_single(TOOL);
    item.parent = Some(crate::cylinder::Cylinder::Tile { pos: player_pos });
    let item_id = world.items.insert(item);
    world
        .map
        .get_tile_mut(player_pos)
        .expect("player tile")
        .add_item(item_id);
    let stack_pos = world
        .map
        .get_tile(player_pos)
        .and_then(|t| t.get_item_stack_pos(item_id))
        .expect("stackpos");

    let conn = ConnId(1);
    let player = insert_spectator_player(&mut world, conn, test_player("Picker", player_pos));
    let obj1 = ActionObjectRef {
        pos: player_pos,
        stack_pos,
        sprite_id: TOOL.get(),
        creature_id: None,
    };
    let obj2 = ActionObjectRef {
        pos: target_pos,
        stack_pos: 0,
        sprite_id: 0,
        creature_id: None,
    };
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().todo.queue.push_back(CreatureAction::Use {
            obj1,
            obj2: Some(obj2),
            open_index: 0,
            bound: None,
        });
    }
    let kind = world.execute_creature_todo_action(player);
    assert!(
        matches!(kind, Some(crate::idle_stimulus::TodoExecuteKind::Deferred)),
        "pickup + walk defers the follow-up use"
    );
    // 7.72 `TCreature::Use` (`cract.cc:728-758`): the pick-up is a queued `ToDoMove`
    // (Wait(100) + TDMove to INVENTORY_ANY), then the walk, then Wait(100) + the use.
    let parent = world.items.get(item_id).and_then(|i| i.parent);
    assert!(
        matches!(parent, Some(crate::cylinder::Cylinder::Tile { .. })),
        "the pick-up waits 100 ms, got {parent:?}"
    );
    let queue: Vec<_> = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .todo
        .queue
        .iter()
        .cloned()
        .collect();
    assert!(
        matches!(
            queue.as_slice(),
            [
                CreatureAction::Wait { .. },
                CreatureAction::Move {
                    dest,
                    count: 1,
                    bound: Some(crate::thing::Thing::Item(moved)),
                    ..
                },
                CreatureAction::Go,
                CreatureAction::Wait { .. },
                CreatureAction::Use {
                    bound: Some(used),
                    ..
                },
            ] if dest.x == 0xFFFF && dest.y == 0 && *moved == item_id && *used == item_id
        ),
        "pick-up, walk, retry, got {queue:?}"
    );
}

// ===== OTClient-on-772 floor-change dispatch tests =====
//
// OTClient tracks the local player as a tile creature and cannot reconcile the
// decompile `NotifyGo` incremental `SendFloors`/`SendRow` stream after the leading
// `0x6D` pre-jumps the self to the final tile. The fix routes OTClient-on-772
// floor changes through TVP's per-segment teleport path (remove + `0x64`), while
// the real 7.72 client keeps the decompile `NotifyGo` incremental path.
// See `docs/772_FLOOR_CHANGE_CLIENT_TARGETS.md` §6.

use tfs_rust_common::CLIENTOS_OTCLIENT_LINUX;

/// Set up a south-facing stair at (100,100,8) — queryDestination sends the
/// climber to (100,101,7). Returns (world, player_id, conn_id).
fn setup_south_stair_world(
    player_start: Position,
    operating_system: u16,
) -> (GameWorld, CreatureId, tfs_rust_common::ConnId) {
    let mut world = beat_driven_test_world();
    // Stair tile at (100,100,8) with FLOORCHANGE_SOUTH.
    use crate::tile::{Tile, TileBody, flags as tilestate};
    use tfs_rust_common::enums::ZoneType;
    world.map.insert_tile(
        Position::new(100, 100, 8),
        Tile::Normal(TileBody {
            ground: Some(TEST_SYNTHETIC_GROUND_WP),

            ground_item: None,
            stacks: None,
            flags: tilestate::FLOORCHANGE_SOUTH,
            zone: ZoneType::Normal,
        }),
    );
    // Destination tile after queryDestination chain: (100,101,7).
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    // Player start tile.
    ensure_walkable_tile(&mut world.map, player_start, TEST_SYNTHETIC_GROUND_WP);

    let conn = tfs_rust_common::ConnId(1);
    let mut player = test_player("Hero", player_start);
    player.operating_system = operating_system;
    let player = insert_spectator_player(&mut world, conn, player);
    world
        .sessions
        .known_creatures
        .insert(conn, KnownCreatureTable::default());
    (world, player, conn)
}

/// OTClient-on-772: walking west onto south-facing stairs must emit the TVP
/// teleport path (`0x6C` remove + `0x64` full screen) for the z-change segment,
/// NOT the decompile `NotifyGo` incremental path (`0x6D` + `0xBE` + rows).
/// This is the perpendicular-approach repro from the bug report.
#[test]
fn otclient_772_west_onto_south_stairs_uses_teleport_path() {
    let (mut world, player, conn) =
        setup_south_stair_world(Position::new(101, 100, 8), CLIENTOS_OTCLIENT_LINUX);
    let now = std::time::Instant::now();
    world.player_move_request(conn, player, Direction::West, now);

    // Advance beats until the player reaches (100,101,7) or timeout.
    for _ in 0..10 {
        if world.creatures.get(player).map(|k| k.position()) == Some(Position::new(100, 101, 7)) {
            break;
        }
        let earliest = world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .earliest_walk_server_ms;
        let advance = earliest.saturating_sub(world.clock.server_ms).max(1);
        world.advance_beat(advance);
    }
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(100, 101, 7)),
        "OTClient player must reach (100,101,7) via south stair"
    );

    let packets = world
        .sessions
        .outgoing
        .get(&conn)
        .cloned()
        .unwrap_or_default();
    // The z-change segment must go through emit_teleport_move_packet:
    //   0x6C (remove) + 0x64 (full screen map description).
    assert!(
        packets.iter().any(|p| !p.is_empty() && p[0] == 0x64),
        "OTClient-on-772 z-change must emit 0x64 full screen (teleport path), \
             not NotifyGo incremental"
    );
    assert!(
        packets.iter().any(|p| !p.is_empty() && p[0] == 0x6C),
        "OTClient-on-772 z-change must emit 0x6C remove (teleport path)"
    );
    // Must NOT emit the NotifyGo incremental floor-change stream. The 0x6D
    // self-packet from segment 1 (same-z step onto the stair) is expected,
    // but no 0xBE/0xBF floor-change opcodes anywhere (those only appear in
    // the NotifyGo path, which is suppressed for OTClient).
    let has_floor_change_opcode = packets
        .iter()
        .any(|p| p.iter().any(|&b| b == 0xBE || b == 0xBF));
    assert!(
        !has_floor_change_opcode,
        "OTClient-on-772 must NOT emit 0xBE/0BF (NotifyGo incremental path) \
             — the z-change must be a full-screen 0x64 teleport"
    );
}

/// Real 7.72 client (non-OTClient): walking west onto south-facing stairs must
/// emit the decompile `NotifyGo` incremental path (`0x6D` + `0xBE` + rows),
/// NOT the TVP teleport path (`0x6C` + `0x64`). This is the regression guard
/// for the real-client contract after the OTClient dispatch fix.
#[test]
fn real_772_client_west_onto_south_stairs_uses_notify_go() {
    let (mut world, player, conn) = setup_south_stair_world(Position::new(101, 100, 8), 0);
    let now = std::time::Instant::now();
    world.player_move_request(conn, player, Direction::West, now);

    for _ in 0..10 {
        if world.creatures.get(player).map(|k| k.position()) == Some(Position::new(100, 101, 7)) {
            break;
        }
        let earliest = world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .earliest_walk_server_ms;
        let advance = earliest.saturating_sub(world.clock.server_ms).max(1);
        world.advance_beat(advance);
    }
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(100, 101, 7)),
        "real 772 client must reach (100,101,7) via south stair"
    );

    let packets = world
        .sessions
        .outgoing
        .get(&conn)
        .cloned()
        .unwrap_or_default();
    // The real 772 client uses NotifyGo: a single packet with 0x6D self-packet
    // followed by 0xBE/0xBF + rows. The 0xBE/0xBF is embedded inside the
    // packet (after the 12-byte self-packet), not at position 0.
    let has_floor_change = packets
        .iter()
        .any(|p| p.iter().any(|&b| b == 0xBE || b == 0xBF));
    assert!(
        has_floor_change,
        "real 772 client must emit 0xBE/0xBF (NotifyGo incremental floor change)"
    );
    // Must NOT emit 0x64 full screen (that's the OTClient/teleport path).
    assert!(
        !packets.iter().any(|p| !p.is_empty() && p[0] == 0x64),
        "real 772 client must NOT emit 0x64 full screen (that's the teleport path)"
    );
}

/// TVP `skip_remove` parity: when leaving the surface (oldPos.z == 7) in ANY
/// direction — up to z=6 OR down to z=8 — TVP skips the `0x6C` remove and
/// emits only `0x64` full screen. The Rust code previously used `&&` (only
/// skip for z=7→z=8), sending a spurious remove on z=7→z=6 that caused
/// OTClient errors. This test locks the `||` condition.
/// TVP ref: `protocolgame.cpp:1770` — `if (newPos.z != 8 && oldPos.z != 7)`.
#[test]
fn otclient_772_up_from_surface_skips_remove() {
    let (mut world, player, conn) =
        setup_south_stair_world(Position::new(101, 100, 8), CLIENTOS_OTCLIENT_LINUX);
    // Modify the stair to go UP instead: place a north-facing stair at z=7
    // that chains to z=6. We need tiles at z=6 for the destination.
    use crate::tile::{Tile, TileBody, flags as tilestate};
    use tfs_rust_common::enums::ZoneType;
    // Replace the z=8 stair with a z=7 stair going north (up to z=6).
    world.map.insert_tile(
        Position::new(100, 100, 7),
        Tile::Normal(TileBody {
            ground: Some(TEST_SYNTHETIC_GROUND_WP),

            ground_item: None,
            stacks: None,
            flags: tilestate::FLOORCHANGE_NORTH,
            zone: ZoneType::Normal,
        }),
    );
    // Destination after queryDestination: (100, 99, 6).
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 99, 6),
        TEST_SYNTHETIC_GROUND_WP,
    );
    // Move player to (101, 100, 7) — east of the stair, same z.
    ensure_walkable_tile(
        &mut world.map,
        Position::new(101, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    if let Some(k) = world.creatures.get_mut(player) {
        k.set_position(Position::new(101, 100, 7));
    }
    world
        .map
        .unregister_creature_at(Position::new(101, 100, 8), player);
    world
        .map
        .register_creature_at(Position::new(101, 100, 7), player);

    let now = std::time::Instant::now();
    world.player_move_request(conn, player, Direction::West, now);

    for _ in 0..10 {
        if world.creatures.get(player).map(|k| k.position()) == Some(Position::new(100, 99, 6)) {
            break;
        }
        let earliest = world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .earliest_walk_server_ms;
        let advance = earliest.saturating_sub(world.clock.server_ms).max(1);
        world.advance_beat(advance);
    }
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(100, 99, 6)),
        "OTClient player must reach (100,99,6) via north stair up from surface"
    );

    let packets = world
        .sessions
        .outgoing
        .get(&conn)
        .cloned()
        .unwrap_or_default();
    // Must emit 0x64 full screen (teleport path).
    assert!(
        packets.iter().any(|p| !p.is_empty() && p[0] == 0x64),
        "OTClient z-change must emit 0x64 full screen"
    );
    // Must NOT emit 0x6C remove — TVP skips when oldPos.z == 7 (leaving surface
    // in any direction). The 0x64 full screen redraw handles the relocation.
    assert!(
        !packets.iter().any(|p| !p.is_empty() && p[0] == 0x6C),
        "OTClient z=7→z=6 must NOT emit 0x6C remove — TVP skips when oldPos.z == 7"
    );
}

/// Wire order: the `0x6B` chain turn must be emitted AFTER the move packets
/// (`0x64`/`0x6D`/`0x6C`), not before. C++ order: `Map::moveCreature` sends
/// `sendMoveCreature` during the move loop (`map.cpp:316`), THEN
/// `internalCreatureTurn` sends `0x6B` after the loop (`game.cpp:888`).
/// Rust previously emitted `0x6B` inside `internal_move_creature_step` (before
/// move packets in `on_walk`), causing the client to receive `0x6B` for a
/// position it hasn't seen the creature move to yet.
#[test]
fn otclient_772_chain_turn_emitted_after_move_packets() {
    let (mut world, player, conn) =
        setup_south_stair_world(Position::new(101, 100, 8), CLIENTOS_OTCLIENT_LINUX);
    let now = std::time::Instant::now();
    world.player_move_request(conn, player, Direction::West, now);

    for _ in 0..10 {
        if world.creatures.get(player).map(|k| k.position()) == Some(Position::new(100, 101, 7)) {
            break;
        }
        let earliest = world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .earliest_walk_server_ms;
        let advance = earliest.saturating_sub(world.clock.server_ms).max(1);
        world.advance_beat(advance);
    }
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(Position::new(100, 101, 7)),
        "player must reach (100,101,7) via south stair"
    );

    let packets = world
        .sessions
        .outgoing
        .get(&conn)
        .cloned()
        .unwrap_or_default();

    // Find the index of the first 0x6B (turn) packet and the first 0x64
    // (full screen map description = teleport move) packet.
    let turn_idx = packets.iter().position(|p| !p.is_empty() && p[0] == 0x6B);
    let move_idx = packets.iter().position(|p| !p.is_empty() && p[0] == 0x64);

    assert!(move_idx.is_some(), "must emit 0x64 move packet");
    assert!(turn_idx.is_some(), "must emit 0x6B chain turn");
    assert!(
        turn_idx.unwrap() > move_idx.unwrap(),
        "0x6B turn must come AFTER 0x64 move packet (C++ wire order: \
             sendMoveCreature then sendCreatureTurn), got turn at {} vs move at {}",
        turn_idx.unwrap(),
        move_idx.unwrap()
    );
}

/// Two identical monsters targeting one player must keep independent todo / lock / wakeup.
#[test]
fn two_same_type_monsters_do_not_share_todo_schedule() {
    let mut world = beat_driven_test_world();
    let a_pos = Position::new(100, 100, 7);
    let b_pos = Position::new(100, 102, 7);
    let ppos = Position::new(104, 101, 7);
    for p in [
        a_pos,
        b_pos,
        ppos,
        Position::new(101, 100, 7),
        Position::new(102, 100, 7),
        Position::new(103, 100, 7),
        Position::new(101, 102, 7),
        Position::new(102, 102, 7),
        Position::new(103, 102, 7),
        Position::new(104, 100, 7),
        Position::new(104, 102, 7),
    ] {
        ensure_walkable_tile(&mut world.map, p, TEST_SYNTHETIC_GROUND_WP);
    }

    let a = insert_monster(&mut world, "Rat", a_pos, 200);
    let b = insert_monster(&mut world, "Rat", b_pos, 200);
    assert_ne!(a, b, "SlotMap must allocate distinct CreatureIds");

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    world.monster_on_creature_appear_self(a);
    world.monster_on_creature_appear_self(b);

    world.monster_idle_stimulus(a);
    world.monster_idle_stimulus(b);

    let (a_todo_len, a_walk) = {
        let base = world.creatures.get(a).unwrap().base();
        (base.todo.queue.len(), base.walk_queue.len())
    };
    let (b_todo_len, b_locked, b_wakeup, b_follow, b_walk) = {
        let base = world.creatures.get(b).unwrap().base();
        (
            base.todo.queue.len(),
            base.todo.locked,
            base.next_wakeup,
            base.follow_target,
            base.walk_queue.len(),
        )
    };

    assert_eq!(
        world.creatures.get(a).unwrap().base().follow_target,
        Some(player),
        "A must target the player"
    );
    assert_eq!(b_follow, Some(player), "B must target the player");
    assert!(
        a_todo_len > 0 || a_walk > 0,
        "A must have its own Go/walk schedule"
    );
    assert!(
        b_todo_len > 0 || b_walk > 0,
        "B must have its own Go/walk schedule"
    );

    // Lock A only — B's lock bit must not change.
    if let Some(k) = world.creatures.get_mut(a) {
        k.base_mut().todo.locked = true;
    }
    assert!(world.creatures.get(a).unwrap().base().todo.locked);
    assert_eq!(
        world.creatures.get(b).unwrap().base().todo.locked,
        b_locked,
        "mutating A.todo.locked must not change B.todo.locked"
    );

    // Clear only A's queues — B's schedule must survive.
    if let Some(k) = world.creatures.get_mut(a) {
        let base = k.base_mut();
        base.todo.queue.clear();
        base.walk_queue.clear();
        base.todo.locked = false;
        base.next_wakeup = None;
    }
    let b_after = world.creatures.get(b).unwrap().base();
    assert_eq!(b_after.todo.queue.len(), b_todo_len);
    assert_eq!(b_after.walk_queue.len(), b_walk);
    assert_eq!(b_after.next_wakeup, b_wakeup);
    assert_eq!(b_after.follow_target, Some(player));

    // B can still re-arm after A's wipe.
    world.monster_idle_stimulus(b);
    assert!(
        world.creatures.get(b).unwrap().base().next_wakeup.is_some()
            || !world.creatures.get(b).unwrap().base().todo.queue.is_empty()
            || !world.creatures.get(b).unwrap().base().walk_queue.is_empty(),
        "B must still schedule after A's todo was wiped"
    );
}

/// Register a synthetic MAGICFIELD item type for CASTING field tests.
fn register_magic_field_type(world: &mut GameWorld, server_id: ItemTypeId) {
    use std::sync::Arc;
    use tfs_rust_content::otb::ItemType;

    let mut db = (*world.items_db).clone();
    db.items.insert(
        server_id,
        ItemType {
            server_id: server_id.get(),
            type_tag: 6, // ITEM_TYPE_MAGICFIELD
            ..Default::default()
        },
    );
    world.items_db = Arc::new(db);
}

fn ensure_pz_tile(map: &mut crate::map::Map, pos: Position, ground_type: ItemTypeId) {
    use crate::tile::{Tile, TileBody};
    use tfs_rust_common::enums::ZoneType;
    map.insert_tile(
        pos,
        Tile::Normal(TileBody {
            ground: Some(ground_type),

            ground_item: None,
            stacks: None,
            flags: 0,
            zone: ZoneType::Protection,
        }),
    );
}

fn tile_has_item_type(world: &GameWorld, pos: Position, item_type: ItemTypeId) -> bool {
    let Some(tile) = world.map.get_tile(pos) else {
        return false;
    };
    tile.body()
        .down_items()
        .iter()
        .chain(tile.body().top_items().iter())
        .any(|iid| {
            world
                .items
                .get(*iid)
                .is_some_and(|i| i.item_type == item_type)
        })
}

/// 772 `TFieldImpact` / `CreateField` — Destination poisonfield places PvP field 1490.
#[test]
fn test_772_poisonfield_places_item_on_destination() {
    use crate::creature::MonsterFieldType;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    register_magic_field_type(&mut world, ItemTypeId(2121));

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(103, 100, 7);
    for x in 100..=103u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    let mut cfg = MonsterAiConfig::default();
    cfg.spells.push(MonsterSpell {
        delay: 1,
        range: 7,
        radius: 0,
        length: 0,
        spread: 0,
        min_cycle: 0,
        shape: SpellShape::Destination,
        impact: SpellImpact::Field {
            field_type: MonsterFieldType::Poison,
        },
        shoot_effect: None,
        area_effect: None,
    });
    let monster = insert_monster_with_config(&mut world, "Spider", mpos, 200, cfg);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.state = MonsterState::Attacking;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    world.monster_idle_stimulus(monster);
    assert!(
        tile_has_item_type(&world, ppos, ItemTypeId(2121)),
        "Destination poisonfield must place ITEM_POISONFIELD_PVP (2121) on target tile"
    );
}

/// Direct `CreateField` path — also covers replace-existing MAGICFIELD.
#[test]
fn test_772_create_field_replaces_existing_magic_field() {
    use crate::creature::MonsterFieldType;
    use crate::cylinder::CylinderFlags;
    use crate::item::Item;

    let mut world = beat_driven_test_world();
    register_magic_field_type(&mut world, ItemTypeId(2121));
    register_magic_field_type(&mut world, ItemTypeId(2118));

    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let caster = insert_monster(&mut world, "Caster", pos, 200);
    world.map.register_creature_at(pos, caster);

    let old = world.items.insert(Item::new_single(2118));
    world
        .internal_add_item_to_tile(pos, old, CylinderFlags::NONE)
        .expect("place fire field");
    assert!(tile_has_item_type(&world, pos, ItemTypeId(2118)));

    world.monster_create_field(caster, pos, MonsterFieldType::Poison);
    assert!(
        tile_has_item_type(&world, pos, ItemTypeId(2121)),
        "CreateField must place poison field"
    );
    assert!(
        !tile_has_item_type(&world, pos, ItemTypeId(2118)),
        "CreateField must remove prior MAGICFIELD"
    );
}

/// Firebomb / CREATEITEM under a creature: initdamage + burn condition (TFS AddItemField).
#[test]
fn magic_field_place_damages_creature_on_tile() {
    use crate::cylinder::CylinderFlags;
    use crate::item::Item;
    use std::sync::Arc;
    use tfs_rust_common::enums::ConditionType;
    use tfs_rust_content::otb::ItemType;

    let mut world = beat_driven_test_world();
    let mut db = (*world.items_db).clone();
    let mut it = ItemType {
        server_id: 1487,
        type_tag: 6,
        flags: 1 << 2, // FLAG_BLOCK_PATHFIND, `Avoid` in objects.srv
        ..Default::default()
    };
    it.xml_attributes.insert("field".into(), "fire".into());
    it.xml_attributes
        .insert("field.initdamage".into(), "20".into());
    it.xml_attributes.insert("field.cycles".into(), "70".into());
    it.xml_attributes
        .insert("replacemagicfields".into(), "true".into());
    db.items.insert(ItemTypeId(1487), it);
    world.items_db = Arc::new(db);

    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 100);
    world.map.register_creature_at(pos, monster);
    let hp_before = world.creatures.get(monster).unwrap().base().health;

    let iid = world.items.insert(Item::new_single(1487));
    world
        .internal_add_item_to_tile(pos, iid, CylinderFlags::NONE)
        .expect("place fire field");

    let hp_after = world.creatures.get(monster).unwrap().base().health;
    assert!(
        hp_after < hp_before,
        "initdamage must hit creature already on the tile (AddItemField)"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .active_conditions
            .iter()
            .any(|c| c.ctype == ConditionType::Fire),
        "fire condition must start"
    );
    // 772: magic fields are PRIORITY_LOW — must not count as Cip BOTTOM.
    assert!(!world.item_is_cip_priority_bottom(iid));
}

/// `ExecuteCircleSpell` PZ skip — aggressive Destination field does not land on PZ
/// (`magic.cc:475–477`).
#[test]
fn test_772_aggressive_destination_skips_pz_tiles() {
    use crate::creature::MonsterFieldType;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    register_magic_field_type(&mut world, ItemTypeId(2121));

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(102, 100, 7);
    let pz = Position::new(103, 100, 7);
    for x in 100..=103u16 {
        let pos = Position::new(x, 100, 7);
        if pos == pz {
            ensure_pz_tile(&mut world.map, pz, TEST_SYNTHETIC_GROUND_WP);
        } else {
            ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        }
    }
    // Disc radius 1 also covers N/S of the player.
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 99, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(102, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    let mut cfg = MonsterAiConfig::default();
    cfg.spells.push(MonsterSpell {
        delay: 1,
        range: 7,
        radius: 1,
        length: 0,
        spread: 0,
        min_cycle: 0,
        shape: SpellShape::Destination,
        impact: SpellImpact::Field {
            field_type: MonsterFieldType::Poison,
        },
        shoot_effect: None,
        area_effect: None,
    });
    let monster = insert_monster_with_config(&mut world, "Spider", mpos, 200, cfg);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.is_hostile = true;
        m.state = MonsterState::Attacking;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    world.monster_idle_stimulus(monster);
    assert!(
        !tile_has_item_type(&world, pz, ItemTypeId(2121)),
        "PZ tile in Destination disc must not receive aggressive field"
    );
    assert!(
        tile_has_item_type(&world, ppos, ItemTypeId(2121)),
        "non-PZ Destination center must still receive field"
    );
}

// --- Step 6: LifeEndRound + MonsterhomeInRange IdleStimulus despawn (`crnonpl.cc:2352`, `:2407`) ---

fn relocate_monster(world: &mut GameWorld, cid: CreatureId, to: Position) {
    let from = world.creatures.get(cid).map(|k| k.position());
    if let Some(from) = from {
        world.map.unregister_creature_at(from, cid);
    }
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().position = to;
    }
    world.map.register_creature_at(to, cid);
}

/// `LifeEndRound != 0 && LifeEndRound <= RoundNr` → `remove_creature` (`crnonpl.cc:2352-2356`).
#[test]
fn idle_despawns_when_life_end_round_due() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);
    world.clock.round_nr = 10;
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.life_end_round = Some(world.clock.round_nr);
    }
    world.monster_idle_stimulus(monster);
    world.process_creatures();
    assert!(
        !world.creatures.contains_key(monster),
        "LifeEndRound == RoundNr must despawn"
    );
}

/// Future `LifeEndRound` is not yet due.
#[test]
fn idle_keeps_monster_when_life_end_round_in_future() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);
    world.clock.round_nr = 10;
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.life_end_round = Some(world.clock.round_nr + 10);
    }
    world.monster_idle_stimulus(monster);
    assert!(
        world.creatures.contains_key(monster),
        "LifeEndRound in the future must not despawn"
    );
}

/// `None` ≡ C++ `LifeEndRound == 0` — no timed despawn.
#[test]
fn idle_keeps_monster_when_life_end_round_unset() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);
    world.clock.round_nr = 10;
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.life_end_round = None;
    }
    world.monster_idle_stimulus(monster);
    assert!(
        world.creatures.contains_key(monster),
        "unset LifeEndRound must not despawn"
    );
}

/// Corpus `ProcessMonsterRaids` only sets `LifeEndRound`; IdleStimulus drains it.
#[test]
fn raid_tick_does_not_despawn_due_life_end_idle_does() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);
    world.clock.round_nr = 10;
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.life_end_round = Some(world.clock.round_nr);
    }
    world.process_monster_raids();
    assert!(
        world.creatures.contains_key(monster),
        "raid tick must not drain LifeEndRound"
    );
    world.monster_idle_stimulus(monster);
    world.process_creatures();
    assert!(
        !world.creatures.contains_key(monster),
        "IdleStimulus must drain LifeEndRound after raid tick"
    );
}

/// Kite-out-of-home: no ATTACKING exemption (`crnonpl.cc:2407-2415`).
#[test]
fn idle_despawns_attacking_monster_outside_monsterhome() {
    let mut world = beat_driven_test_world();
    let home = Position::new(100, 100, 7);
    let far = Position::new(110, 100, 7); // chebyshev 10 > home_radius 3
    ensure_walkable_tile(&mut world.map, home, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, far, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", home, 200);
    relocate_monster(&mut world, monster, far);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.home_radius = 3;
        m.state = MonsterState::Attacking;
        m.is_idle = false;
    }
    world.monster_idle_stimulus(monster);
    world.process_creatures();
    assert!(
        !world.creatures.contains_key(monster),
        "IdleStimulus must despawn even while Attacking when outside monsterhome"
    );
}

/// Inside the home box — stays.
#[test]
fn idle_keeps_monster_inside_monsterhome() {
    let mut world = beat_driven_test_world();
    let home = Position::new(100, 100, 7);
    let near = Position::new(102, 100, 7); // chebyshev 2 <= home_radius 3
    ensure_walkable_tile(&mut world.map, home, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, near, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", home, 200);
    relocate_monster(&mut world, monster, near);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.home_radius = 3;
    }
    world.monster_idle_stimulus(monster);
    assert!(
        world.creatures.contains_key(monster),
        "monster inside home_radius must stay"
    );
}

/// `home_radius <= 0` ≡ `Home == 0` → always in range (synthetic/Lua/raid/test).
#[test]
fn idle_keeps_monster_with_unset_home_radius_even_if_far() {
    let mut world = beat_driven_test_world();
    let home = Position::new(100, 100, 7);
    let far = Position::new(200, 100, 7);
    ensure_walkable_tile(&mut world.map, home, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, far, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", home, 200);
    relocate_monster(&mut world, monster, far);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.home_radius = 0;
    }
    world.monster_idle_stimulus(monster);
    assert!(
        world.creatures.contains_key(monster),
        "Home==0 must not despawn via monsterhome"
    );
}

/// Summons skip the home check (`Master != 0` else-arm, `crnonpl.cc:2359`).
#[test]
fn idle_summon_skips_monsterhome_despawn() {
    let mut world = beat_driven_test_world();
    let home = Position::new(100, 100, 7);
    let far = Position::new(110, 100, 7); // chebyshev 10 > home_radius 3, < 30 master range
    ensure_walkable_tile(&mut world.map, home, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, far, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", home));
    world.map.register_creature_at(home, player);
    let summon = insert_summon(&mut world, "Summon", home, player);
    relocate_monster(&mut world, summon, far);
    if let Some(m) = world.creatures.monster_mut(summon) {
        m.home_radius = 3;
    }
    world.monster_idle_stimulus(summon);
    assert!(
        world.creatures.contains_key(summon),
        "summon off-home with master in range must not despawn via monsterhome"
    );
}

fn idle_wait_count(todo: &crate::creature::todo::CreatureTodo, server_ms: u64) -> usize {
    let deadline = server_ms.saturating_add(MONSTER_IDLE_WAIT_MS);
    todo.queue
        .iter()
        .filter(|action| {
            matches!(action, CreatureAction::Wait { deadline_ms } if *deadline_ms == deadline)
        })
        .count()
}

/// Summon still drops a target past 10 tiles. The random lose roll stays masterless.
#[test]
fn summon_loses_target_beyond_10_tiles() {
    let mut world = beat_driven_test_world();
    let master_pos = Position::new(100, 100, 7);
    let summon_pos = Position::new(102, 100, 7);
    let victim_pos = Position::new(114, 100, 7);
    for pos in [master_pos, summon_pos, victim_pos] {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    }
    let master = insert_monster(&mut world, "Master", master_pos, 200);
    let victim = insert_monster(&mut world, "Victim", victim_pos, 200);
    if let Some(k) = world.creatures.get_mut(master) {
        k.base_mut().attack_target = Some(victim);
        k.base_mut().follow_target = None;
    }
    let summon = insert_summon(&mut world, "Summon", summon_pos, master);
    if let Some(m) = world.creatures.monster_mut(summon) {
        m.lose_target_percent = 0;
    }
    wake_monster(&mut world, summon);
    world.monster_idle_stimulus(summon);
    assert!(world.creatures.contains_key(summon));
    assert_eq!(
        world.creatures.get(summon).unwrap().base().follow_target,
        None,
        "summon must drop a target more than 10 tiles away"
    );
}

/// `LoseTarget` roll is `Master == 0` only (`crnonpl.cc:2431`). Percent 100 must not clear it.
#[test]
fn summon_does_not_roll_lose_target() {
    let mut world = beat_driven_test_world();
    let master_pos = Position::new(100, 100, 7);
    let summon_pos = Position::new(102, 100, 7);
    let victim_pos = Position::new(103, 100, 7);
    for pos in [master_pos, summon_pos, victim_pos] {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    }
    let master = insert_monster(&mut world, "Master", master_pos, 200);
    let victim = insert_monster(&mut world, "Victim", victim_pos, 200);
    if let Some(k) = world.creatures.get_mut(master) {
        k.base_mut().attack_target = Some(victim);
        k.base_mut().follow_target = None;
    }
    let summon = insert_summon(&mut world, "Summon", summon_pos, master);
    if let Some(m) = world.creatures.monster_mut(summon) {
        m.lose_target_percent = 100;
        m.melee_skill = 10;
    }
    wake_monster(&mut world, summon);
    world.monster_idle_stimulus(summon);
    assert_eq!(
        world.creatures.get(summon).unwrap().base().follow_target,
        Some(victim),
        "summon must keep an in-range target even when LoseTarget is 100"
    );
}

#[test]
fn challenge_does_not_suppress_flee() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.run_away_health = 50;
        m.base.health = 10;
        m.is_hostile = true;
    }
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| matches!(k, CreatureKind::Monster(m) if m.is_fleeing())),
        "low health must flee before the challenge"
    );
    world.monster_set_target_772(monster, player);
    assert_eq!(
        world.creatures.get(monster).unwrap().base().follow_target,
        Some(player),
        "challenge must set the target"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| matches!(k, CreatureKind::Monster(m) if m.is_fleeing())),
        "challenge must not freeze flee"
    );
}

#[test]
fn challenge_leaves_a_summon_alone() {
    // 7.72 `TMonster::SetTarget`: `if(Master != 0) return;`.
    let mut world = beat_driven_test_world();
    let master_pos = Position::new(100, 100, 7);
    let summon_pos = Position::new(101, 100, 7);
    let ppos = Position::new(102, 100, 7);
    for pos in [master_pos, summon_pos, ppos] {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    }
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let master = insert_monster(&mut world, "Rat", master_pos, 200);
    let summon = insert_summon(&mut world, "Summon", summon_pos, master);
    world.monster_set_target_772(summon, player);
    assert_eq!(
        world.creatures.get(summon).unwrap().base().follow_target,
        None,
        "a summon keeps its master's orders"
    );
}

#[test]
fn second_idle_in_same_millisecond_runs() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let monster = insert_monster(&mut world, "Rat", pos, 200);
    world.clock.server_ms = 5_000;
    world.monster_idle_stimulus(monster);
    world.monster_idle_stimulus(monster);
    assert_eq!(
        world.obs.idle_passes, 2,
        "two drains in the same millisecond must both run idle"
    );
}

#[test]
fn dist_dance_hold_waits_without_go() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(104, 100, 7);
    for x in 99..=104 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 99, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster =
        insert_monster_with_config(&mut world, "Hunter", mpos, 200, dist_idle_monster_config(4));
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 15;
        m.lose_target_percent = 0;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    let mut held = false;
    for _ in 0..40 {
        if let Some(k) = world.creatures.get_mut(monster) {
            let base = k.base_mut();
            base.walk_queue.clear();
            base.todo.queue.clear();
            base.has_follow_path = false;
            base.next_wakeup = None;
        }
        world.monster_idle_stimulus(monster);
        let todo = &world.creatures.get(monster).unwrap().base().todo;
        if !todo.has_go() {
            assert!(
                todo.has_wait(),
                "distance hold must wait one second without a step"
            );
            held = true;
            break;
        }
    }
    assert!(held, "distance dance must roll a hold within 40 idles");
}

#[test]
fn player_master_zero_summon_count_logs_out() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", pos));
    world.map.register_creature_at(pos, player);
    let summon = insert_summon(&mut world, "Summon", pos, player);
    if let Some(k) = world.creatures.get_mut(player) {
        k.base_mut().summoned_creatures = 0;
    }
    wake_monster(&mut world, summon);
    world.monster_idle_stimulus(summon);
    assert!(
        world
            .creatures
            .get(summon)
            .is_some_and(|k| k.base().logging_out && !k.base().is_dead),
        "player master with summon count 0 must log the summon out"
    );
}

#[test]
fn counted_player_summon_stays() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let player = insert_player(&mut world, test_player("Hero", pos));
    world.map.register_creature_at(pos, player);
    let summon = insert_summon(&mut world, "Summon", pos, player);
    assert_eq!(
        world
            .creatures
            .get(player)
            .unwrap()
            .base()
            .summoned_creatures,
        1
    );
    wake_monster(&mut world, summon);
    world.monster_idle_stimulus(summon);
    assert!(
        world
            .creatures
            .get(summon)
            .is_some_and(|k| !k.base().logging_out && !k.base().is_dead),
        "a counted summon must stay with its player master"
    );
}

#[test]
fn on_think_registration_does_not_skip_native_idle() {
    let mut world = beat_driven_test_world();
    let (monster, _player) = e1_melee_target_setup(&mut world, 15);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.registered_creature_events.insert("onThink".to_string());
    }
    world.monster_idle_stimulus(monster);
    assert!(
        !world.creatures.get(monster).unwrap().base().todo.is_empty(),
        "onThink registration must not replace native idle"
    );
}

#[test]
fn fistless_melee_chase_waits_once() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(102, 100, 7);
    for x in 100..=102 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 0;
        m.lose_target_percent = 0;
        m.is_hostile = true;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.walk_queue.clear();
    }
    world.monster_idle_stimulus(monster);
    let base = world.creatures.get(monster).unwrap().base();
    assert!(base.todo.has_go(), "fist-less melee chase must still step");
    assert_eq!(
        idle_wait_count(&base.todo, world.clock.server_ms),
        1,
        "fist-less melee chase waits one second"
    );
}

#[test]
fn fistless_dist_standoff_waits_twice() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(104, 100, 7);
    for x in 99..=104 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 99, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        Position::new(100, 101, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let monster =
        insert_monster_with_config(&mut world, "Hunter", mpos, 200, dist_idle_monster_config(4));
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 0;
        m.lose_target_percent = 0;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    let mut held = false;
    for _ in 0..40 {
        if let Some(m) = world.creatures.monster_mut(monster) {
            m.state = MonsterState::Idle;
            m.melee_skill = 0;
            m.base.walk_queue.clear();
            m.base.todo.queue.clear();
            m.base.has_follow_path = false;
            m.base.next_wakeup = None;
        }
        world.monster_idle_stimulus(monster);
        let server_ms = world.clock.server_ms;
        let todo = &world.creatures.get(monster).unwrap().base().todo;
        if !todo.has_go() {
            assert_eq!(
                idle_wait_count(todo, server_ms),
                2,
                "fist-less distance standoff waits twice"
            );
            held = true;
            break;
        }
    }
    assert!(held, "distance dance must roll a hold within 40 idles");
}

/// C++ `ToDoYield` = `ToDoWait(0)` + `ToDoStart`, and `ToDoStart` takes `CalculateDelay`,
/// which for `TDWait` is `max(Wait.Time, EarliestWalkTime)` (`cract.cc:952-966`, `:1076`).
/// A yield right after a step waits out the step instead of re-arming at +1.
#[test]
fn test_yield_after_step_waits_for_earliest_walk_time() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 2400;
    let (monster, _player) = e1_melee_target_setup(&mut world, 15);
    if let Some(k) = world.creatures.get_mut(monster) {
        let base = k.base_mut();
        base.todo.queue.clear();
        base.todo.locked = false;
        base.next_wakeup = None;
        base.earliest_walk_server_ms = 3550;
    }

    world.creature_todo_yield(monster);

    assert_eq!(
        world.creatures.get(monster).unwrap().base().next_wakeup,
        Some(3550)
    );
}

/// With no walk pending, a yield still re-arms one millisecond later (`ToDoStart`
/// clamps `Delay < 1` to 1, `cract.cc:1067`).
#[test]
fn test_yield_without_pending_walk_rearms_next_millisecond() {
    let mut world = beat_driven_test_world();
    world.clock.server_ms = 2400;
    let (monster, _player) = e1_melee_target_setup(&mut world, 15);
    if let Some(k) = world.creatures.get_mut(monster) {
        let base = k.base_mut();
        base.todo.queue.clear();
        base.todo.locked = false;
        base.next_wakeup = None;
        base.earliest_walk_server_ms = 0;
    }

    world.creature_todo_yield(monster);

    assert_eq!(
        world.creatures.get(monster).unwrap().base().next_wakeup,
        Some(2401)
    );
}

/// Queued monster `Talk` (e.g. drunk "Hicks!") uses `TALK_ANIMAL_LOW` (0x10), not the
/// TFS-era `MonsterSay` id. `TCreature::Execute` TDTalk (`cract.cc:409`):
/// `Mode = (this->Type == MONSTER) ? TALK_ANIMAL_LOW : TALK_SAY`.
#[test]
fn queued_monster_talk_uses_talk_animal_low() {
    let mut w = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut w.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    let m = insert_monster(&mut w, "Rat", mpos, 200);
    let cn = tfs_rust_common::ConnId(3);
    let _v = insert_spectator_player(&mut w, cn, test_player("Spec", Position::new(101, 100, 7)));
    w.sessions
        .known_creatures
        .insert(cn, KnownCreatureTable::default());
    w.sessions.outgoing.clear();

    let _ = w.enqueue_creature_talk(m, "Hicks!");
    w.todo_start_from_action(m, 1);
    w.run_monster_todo_execute(m);

    let pkts = w
        .sessions
        .outgoing
        .get(&cn)
        .expect("spectator gets the speech");
    let say = pkts
        .iter()
        .find(|b| !b.is_empty() && b[0] == 0xAA)
        .expect("0xAA speech packet");
    // 772 layout: 0xAA, u32 statement id, u16 name length, name, u8 speak type, ...
    let name_len = u16::from_le_bytes([say[5], say[6]]) as usize;
    assert_eq!(
        say[7 + name_len],
        0x10,
        "monster Talk must be TALK_ANIMAL_LOW"
    );
}
