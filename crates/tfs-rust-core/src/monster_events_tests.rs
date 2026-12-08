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
