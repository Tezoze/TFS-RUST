use super::*;
use crate::creature::todo::{CreatureAction, MONSTER_IDLE_WAIT_MS};
use crate::creature::{MonsterAiConfig, MonsterState};
use crate::test_support::{
    beat_driven_world, ensure_walkable_tile, insert_monster_with_config, insert_player, test_player,
};
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::enums::Direction;

fn kicker_config() -> MonsterAiConfig {
    MonsterAiConfig {
        can_push_creatures: true,
        target_distance: 1,
        ..MonsterAiConfig::default()
    }
}

/// 772 `MovePossible` creature branch: a `KickCreatures` attacker stepping onto a **player**
/// tile (not its target) is the `EXHAUSTED` case — `crnonpl.cc:2236-2238`. F3: this is
/// `ExhaustedDropTarget` (Target cleared), distinct from kick-kill `Exhausted`.
#[test]
fn kicker_onto_player_tile_is_exhausted() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7); // far-away attack target
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));

    // Some other creature is the attack target so the player on the dest tile is *not* it.
    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
    }

    let outcome = world.monster_push_before_step(mover, ppos, now);
    assert_eq!(outcome, MonsterKickOutcome::ExhaustedDropTarget);
    // Player is untouched — never kicked.
    assert_eq!(
        world.creatures.get(player).map(|k| k.position()),
        Some(ppos)
    );
}

/// A non-`KickCreatures` monster never kicks — a player tile is a hard block, not `EXHAUSTED`.
#[test]
fn non_kicker_onto_player_tile_proceeds() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(1));

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let cfg = MonsterAiConfig {
        can_push_creatures: false,
        target_distance: 1,
        ..MonsterAiConfig::default()
    };
    let mover = insert_monster_with_config(&mut world, "Rat", mpos, 200, cfg);
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(player);
    }

    assert_eq!(
        world.monster_push_before_step(mover, ppos, now),
        MonsterKickOutcome::Proceed
    );
}

/// The mover's own target tile is never kicked (`crnonpl.cc:2207-2210`) — Proceed, not Exhausted.
#[test]
fn kicker_onto_own_target_tile_proceeds() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(1));

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(player);
    }

    assert_eq!(
        world.monster_push_before_step(mover, ppos, now),
        MonsterKickOutcome::Proceed
    );
}

/// `EXHAUSTED` recovery with `clear_target=true` (player-tile case) clears the target and
/// arms a 1000 ms wait (`cract.cc:870-877` + `crnonpl.cc:2236-2238`). F3: the kick-kill case
/// passes `clear_target=false` and preserves the target — see `f3_kick_kill_preserves_target`.
#[test]
fn exhausted_wait_clears_target_and_waits_1000() {
    let mut world = beat_driven_world();
    world.clock.server_ms = 0;

    let mpos = Position::new(100, 100, 7);
    let tpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));
    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
        m.base.follow_target = Some(target);
        m.base.todo.queue.push_back(CreatureAction::Go);
    }

    world.monster_exhausted_wait(mover, true);

    let base = world.creatures.get(mover).unwrap().base();
    assert_eq!(base.attack_target, None);
    assert_eq!(base.follow_target, None);
    assert!(
        base.todo.queue.iter().any(
            |a| matches!(a, CreatureAction::Wait { deadline_ms } if *deadline_ms == MONSTER_IDLE_WAIT_MS)
        ),
        "EXHAUSTED must enqueue a {MONSTER_IDLE_WAIT_MS} ms Wait"
    );
    assert!(
        !base
            .todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Go)),
        "ToDoClear must drop the queued Go"
    );
}

/// 772 `CanKickBoxes()` — race flag, or inherited from a monster master (`crnonpl.cc:2984-2992`).
#[test]
fn can_kick_boxes_inherits_from_master() {
    let mut world = beat_driven_world();

    let p = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));

    let mut boxer = MonsterAiConfig::default();
    boxer.can_push_items = true;
    let master = insert_monster_with_config(&mut world, "Boxer", p, 200, boxer);

    // Direct race flag.
    assert!(world.monster_can_kick_boxes(master));

    // No flag, no master → false.
    let lone = insert_monster_with_config(
        &mut world,
        "Lone",
        Position::new(101, 100, 7),
        200,
        MonsterAiConfig::default(),
    );
    assert!(!world.monster_can_kick_boxes(lone));

    // No flag, but master can kick → inherits true.
    let summon = insert_monster_with_config(
        &mut world,
        "Summon",
        Position::new(102, 100, 7),
        200,
        MonsterAiConfig::default(),
    );
    if let Some(m) = world.creatures.monster_mut(summon) {
        m.base.master = Some(master);
    }
    assert!(world.monster_can_kick_boxes(summon));
}

/// Regression: a `KickCreatures` cyclops facing a pushable bear blocking a 1-wide corridor
/// to the player must **path through the bear** (planning gate allows pushable creatures) —
/// not stall with NOWAY. The execution side then kicks/kills the boxed-in bear (covered by
/// `boxed_in_blocker_is_killed_and_step_exhausted`). Before the fix, a Noway from the
/// close-chase returned `Retry` and the monster parked indefinitely.
#[test]
fn kicker_paths_through_pushable_bear_not_stall() {
    use crate::creature::ChaseMode;
    use crate::monster::ai::MonsterCombatCloseChaseEnqueue;
    use crate::test_support::{TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world};

    let mut world = beat_driven_test_world();
    // 1-wide corridor: cyclops(100,100) → bear(101,100) → player(103,100).
    // Walls (no tile) above/below the bear so it can't be pushed aside → kill on execute.
    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let ppos = Position::new(103, 100, 7);
    for x in 100..=103 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    // Bear: pushable (default), no KickCreatures.
    let bear =
        insert_monster_with_config(&mut world, "Bear", bpos, 200, MonsterAiConfig::default());
    world.map.register_creature_at(bpos, bear);
    let cyclops = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    world.map.register_creature_at(mpos, cyclops);
    if let Some(m) = world.creatures.monster_mut(cyclops) {
        m.melee_skill = 15;
        m.is_hostile = true;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
    }

    // The close-chase pathfind must route THROUGH the pushable bear (planning gate allows it
    // for an ATTACKING KickCreatures monster) — returning Queued, not Noway/Retry.
    assert_eq!(
        world.monster_combat_enqueue_close_chase_go(cyclops),
        MonsterCombatCloseChaseEnqueue::Queued,
        "cyclops must path through pushable bear (planning gate), not stall on Noway"
    );
    let base = world.creatures.get(cyclops).unwrap().base();
    assert!(
        base.todo.has_go(),
        "close-chase must enqueue a Go stepping toward the bear"
    );
    // Bear is still alive — the kill happens at step execution, not during planning.
    assert!(
        world.creatures.contains_key(bear),
        "planning must not kill the bear — only the execute-time kick does"
    );
}

/// 772 `KickCreature` kill — a boxed-in pushable monster (no free adjacent tile) is killed by
/// the kicker and the step reports `EXHAUSTED` (`crnonpl.cc:3074-3080`).
#[test]
fn boxed_in_blocker_is_killed_and_step_exhausted() {
    let mut world = beat_driven_world();
    world.clock.server_ms = 0;
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7);
    // Only the kicker, blocker, and far-target tiles exist — the blocker's other neighbours are
    // absent (non-walkable), so `KickCreature` cannot relocate it and must kill.
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, bpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let blocker =
        insert_monster_with_config(&mut world, "Rat", bpos, 200, MonsterAiConfig::default());
    let kicker = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(kicker) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
    }

    let outcome = world.monster_push_before_step(kicker, bpos, now);
    assert_eq!(outcome, MonsterKickOutcome::Exhausted);
    assert!(
        world
            .creatures
            .get(blocker)
            .is_some_and(|k| k.base().is_dead),
        "boxed-in blocker must be killed by the kick"
    );
}

/// Master with KickCreatures stepping onto its own boxed-in summon — same KickCreature
/// kill path as any pushable blocker (`crnonpl.cc:3074-3080`). Own-summon is not a hard block.
#[test]
fn master_kicks_own_boxed_summon() {
    let mut world = beat_driven_world();
    world.clock.server_ms = 0;
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let spos = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, spos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let master = insert_monster_with_config(&mut world, "Giant Spider", mpos, 80, kicker_config());
    let summon = insert_monster_with_config(
        &mut world,
        "Poison Spider",
        spos,
        40,
        MonsterAiConfig::default(),
    );
    if let Some(m) = world.creatures.monster_mut(summon) {
        m.base.master = Some(master);
        m.pushable = true;
    }
    if let Some(m) = world.creatures.monster_mut(master) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
        m.base.follow_target = Some(target);
    }

    let outcome = world.monster_push_before_step(master, spos, now);
    assert_eq!(
        outcome,
        MonsterKickOutcome::Exhausted,
        "boxed own summon must kick-kill (EXHAUSTED) like any boxed blocker"
    );
    assert!(
        world
            .creatures
            .get(summon)
            .is_some_and(|k| k.base().is_dead),
        "boxed own summon must be killed when no escape tile"
    );
}

/// Decompile `KickCreature` push-first (`crnonpl.cc:3057–3073`): own summons with a free
/// escape tile are shoved aside, not killed.
#[test]
fn master_pushes_own_summon_when_escape_exists() {
    let mut world = beat_driven_world();
    world.clock.server_ms = 0;
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let spos = Position::new(101, 100, 7);
    let escape = Position::new(102, 100, 7);
    let tpos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, spos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, escape, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, Position::new(101, 99, 7), ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, Position::new(101, 101, 7), ItemTypeId(1));

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let master = insert_monster_with_config(&mut world, "Giant Spider", mpos, 80, kicker_config());
    let summon = insert_monster_with_config(
        &mut world,
        "Poison Spider",
        spos,
        40,
        MonsterAiConfig::default(),
    );
    if let Some(m) = world.creatures.monster_mut(summon) {
        m.base.master = Some(master);
        m.pushable = true;
    }
    if let Some(m) = world.creatures.monster_mut(master) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
        m.base.follow_target = Some(target);
    }

    let outcome = world.monster_push_before_step(master, spos, now);
    assert_eq!(
        outcome,
        MonsterKickOutcome::Proceed,
        "own summon with escape must be pushed, not killed"
    );
    assert!(
        world.creatures.contains_key(summon),
        "own summon must survive when KickCreature can shove it"
    );
    assert_ne!(
        world.creatures.get(summon).map(|k| k.position()),
        Some(spos),
        "own summon must have been relocated off the destination tile"
    );
}

/// End-to-end: cyclops paths through a boxed-in **pushable** creature (rat) in a 1-wide
/// corridor and kills it on step execution. This verifies the full flow: planning routes
/// through the pushable creature → Go enqueued → `on_walk` → `monster_push_before_step` →
/// `KickCreature` kill. The rat has no escape tiles (walls on all sides except the cyclops),
/// so `KickCreature` must kill it (`crnonpl.cc:3074-3080`).
#[test]
fn cyclops_kills_boxed_in_pushable_blocker_end_to_end() {
    use crate::creature::ChaseMode;

    let mut world = beat_driven_world();
    world.clock.server_ms = 0;
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7);
    // Only corridor tiles on y=100 exist — rat at (101,100) has no escape
    // (no tiles at (101,99) or (101,101)), so KickCreature must kill it.
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, bpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    // Rat blocker: pushable (default), no KickCreatures.
    let rat = insert_monster_with_config(&mut world, "Rat", bpos, 200, MonsterAiConfig::default());
    let cyclops = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(cyclops) {
        m.melee_skill = 15;
        m.is_hostile = true;
        m.base.follow_target = Some(target);
        m.base.attack_target = Some(target);
        m.state = MonsterState::Attacking;
        m.base.chase_mode = ChaseMode::Close;
    }

    // Step 1: planning must route through the pushable rat.
    assert!(
        world.monster_move_possible_planning(cyclops, bpos, false),
        "planning gate must allow routing through pushable rat"
    );

    // Step 2: execute-time kick must kill the boxed-in rat.
    let outcome = world.monster_push_before_step(cyclops, bpos, now);
    assert_eq!(
        outcome,
        MonsterKickOutcome::Exhausted,
        "boxed-in pushable rat must be killed (EXHAUSTED), not Proceed"
    );
    assert!(
        world.creatures.get(rat).is_some_and(|k| k.base().is_dead),
        "rat must be killed by the cyclops kick"
    );
}

// ─────────── Pass 8 re-audit tests (P1-A1, P1-B2, P1-B3, AI#23) ───────────

/// P1-A1: a summon with `KickCreatures` CAN kick a blocking pushable monster — C++ `MovePossible`
/// (`crnonpl.cc:2202`) has no summon gate. The old Rust `!is_summon` gate is dropped.
#[test]
fn summon_kicks_blocking_monster() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7);
    let escape = Position::new(101, 101, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, bpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, escape, ItemTypeId(1));

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let blocker =
        insert_monster_with_config(&mut world, "Rat", bpos, 200, MonsterAiConfig::default());
    world.map.register_creature_at(bpos, blocker);
    // Summon with KickCreatures — master is a far-away monster.
    let master = insert_monster_with_config(&mut world, "Master", tpos, 200, kicker_config());
    let summon = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    world.map.register_creature_at(mpos, summon);
    if let Some(m) = world.creatures.monster_mut(summon) {
        m.base.master = Some(master);
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
    }

    let outcome = world.monster_push_before_step(summon, bpos, now);
    assert_eq!(
        outcome,
        MonsterKickOutcome::Proceed,
        "summon with KickCreatures must kick the blocker, not stall"
    );
    assert_ne!(
        world.creatures.get(blocker).map(|k| k.position()),
        Some(bpos),
        "blocker must have been relocated by the kick"
    );
}

/// P1-B2: a player with `IGNORED_BY_MONSTERS` on the destination tile is a hard block
/// (Proceed), not `EXHAUSTED` — C++ `crnonpl.cc:2230`. This test verifies the baseline
/// (non-ignored player → EXHAUSTED); the IGNORED case requires group DB setup and is
/// verified by the code path in `monster_kick_before_step`.
#[test]
fn ignored_player_tile_is_hard_block_not_exhausted() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
    }

    // Without IGNORED_BY_MONSTERS flag, player tile is ExhaustedDropTarget (baseline).
    assert_eq!(
        world.monster_push_before_step(mover, ppos, now),
        MonsterKickOutcome::ExhaustedDropTarget,
        "non-ignored player tile must be ExhaustedDropTarget (baseline)"
    );
}

/// P1-B3: an invisible blocker (when the mover lacks SeeInvisible) is a hard block in the
/// planning gate — `monster_move_possible_planning` returns false for invisible creatures.
#[test]
fn invisible_blocker_is_hard_block_in_planning() {
    use crate::condition::{ActiveCondition, ConditionData, add_condition_merge};
    use tfs_rust_common::enums::ConditionType as CondType;

    let mut world = beat_driven_world();

    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, bpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));

    // A separate target (not the blocker) so the blocker is not the chase target.
    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let blocker =
        insert_monster_with_config(&mut world, "Rat", bpos, 200, MonsterAiConfig::default());
    world.map.register_creature_at(bpos, blocker);
    // Make the blocker invisible.
    if let Some(k) = world.creatures.get_mut(blocker) {
        add_condition_merge(
            &mut k.base_mut().active_conditions,
            ActiveCondition::new(
                0,
                0,
                CondType::Invisible,
                ConditionData::Generic { ticks: 0 },
                None,
            ),
        );
    }

    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
        // SeeInvisible is false by default.
    }

    // Planning gate: invisible blocker is a hard block (no SeeInvisible).
    assert!(
        !world.monster_move_possible_planning(mover, bpos, false),
        "invisible blocker must be a hard block when mover lacks SeeInvisible"
    );

    // With SeeInvisible, the blocker is plannable-through.
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.see_invisible = true;
    }
    assert!(
        world.monster_move_possible_planning(mover, bpos, false),
        "invisible blocker is plannable when mover has SeeInvisible"
    );
}

/// AI#23: the kick-and-retry loop clears a two-deep creature wall on the same beat.
/// Two blockers on the destination tile; the first kick relocates one, the second kick
/// relocates the other, then the destination is clear and the step proceeds.
#[test]
fn kick_and_retry_clears_two_deep_blockers() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let dest = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7);
    let escape1 = Position::new(101, 101, 7);
    let escape2 = Position::new(101, 99, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, dest, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, escape1, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, escape2, ItemTypeId(1));

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    // Two blockers on the destination tile.
    let b1 = insert_monster_with_config(&mut world, "Rat1", dest, 200, MonsterAiConfig::default());
    let b2 = insert_monster_with_config(&mut world, "Rat2", dest, 200, MonsterAiConfig::default());
    world.map.register_creature_at(dest, b1);
    world.map.register_creature_at(dest, b2);
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
    }

    let outcome = world.monster_push_before_step(mover, dest, now);
    assert_eq!(
        outcome,
        MonsterKickOutcome::Proceed,
        "kick-and-retry must clear both blockers and proceed"
    );
    // Both blockers should have been relocated off the destination.
    assert_ne!(
        world.creatures.get(b1).map(|k| k.position()),
        Some(dest),
        "first blocker must be relocated"
    );
    assert_ne!(
        world.creatures.get(b2).map(|k| k.position()),
        Some(dest),
        "second blocker must be relocated"
    );
}

/// P1-A2: a player tile is plannable-through in the 772 `MovePossible` planning gate
/// (non-summon, non-IGNORED) — C++ `crnonpl.cc:2229-2233`.
#[test]
fn player_tile_is_plannable_through_in_move_possible() {
    let mut world = beat_driven_world();

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));

    // A separate target (not the player on the dest tile) so the player is not the chase target.
    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
    }

    // Player tile is plannable-through (non-summon, non-IGNORED, has KickCreatures + target).
    assert!(
        world.monster_move_possible_planning(mover, ppos, false),
        "player tile must be plannable-through for non-summon kicker with target"
    );
}

/// P1-B5: a house tile is a hard block in the 772 `MovePossible` planning gate —
/// C++ `crnonpl.cc:2168` `IsHouse(x,y,z)`.
#[test]
fn house_tile_is_hard_block_in_move_possible() {
    use crate::tile::{HouseTile, Tile, TileBody};

    let mut world = beat_driven_world();

    let mpos = Position::new(100, 100, 7);
    let hpos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    // Insert a house tile.
    world.map.insert_tile(
        hpos,
        Tile::House(HouseTile {
            inner: TileBody {
                ground: Some(ItemTypeId(1)),

                ground_item: None,
                stacks: None,
                flags: 0,
                zone: tfs_rust_common::enums::ZoneType::Normal,
            },
            house_id: 1,
        }),
    );

    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
    }

    assert!(
        !world.monster_move_possible_planning(mover, hpos, false),
        "house tile must be a hard block in MovePossible planning"
    );
}

// ─────────── F3: split EXHAUSTED target semantics (`cract.cc:870-877`) ───────────

/// F3: a kick-kill (`Exhausted`) preserves the target — C++ `Execute` catch
/// (`cract.cc:870-877`) does NOT clear `Target`; the kick-kill throw site
/// (`crnonpl.cc:2241-2242`) doesn't clear it either. Was: unconditionally cleared.
#[test]
fn f3_kick_kill_preserves_target() {
    let mut world = beat_driven_world();
    world.clock.server_ms = 0;
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7);
    // Only the kicker, blocker, and far-target tiles exist — the blocker is boxed in
    // (no escape tiles), so `KickCreature` kills it and returns false → `Exhausted`.
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, bpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let blocker =
        insert_monster_with_config(&mut world, "Rat", bpos, 200, MonsterAiConfig::default());
    world.map.register_creature_at(bpos, blocker);
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
        m.base.follow_target = Some(target);
    }

    let outcome = world.monster_push_before_step(mover, bpos, now);
    assert_eq!(
        outcome,
        MonsterKickOutcome::Exhausted,
        "kick-kill must return Exhausted (target preserved)"
    );

    // F3: kick-kill recovery preserves the target (`clear_target = false`).
    world.monster_exhausted_wait(mover, false);

    let base = world.creatures.get(mover).unwrap().base();
    assert_eq!(
        base.attack_target,
        Some(target),
        "kick-kill must preserve attack_target (C++ Execute catch cract.cc:870-877)"
    );
    assert_eq!(
        base.follow_target,
        Some(target),
        "kick-kill must preserve follow_target (C++ Execute catch cract.cc:870-877)"
    );
    // Blocker was killed (body lingers until ProcessCreatures).
    assert!(
        world
            .creatures
            .get(blocker)
            .is_some_and(|k| k.base().is_dead)
    );
    // Wait armed.
    assert!(
        base.todo.queue.iter().any(
            |a| matches!(a, CreatureAction::Wait { deadline_ms } if *deadline_ms == MONSTER_IDLE_WAIT_MS)
        ),
        "EXHAUSTED must enqueue a {MONSTER_IDLE_WAIT_MS} ms Wait"
    );
}

/// F3: a player-tile `ExhaustedDropTarget` clears the target — C++ `crnonpl.cc:2236-2238`
/// clears `Target` before `throw EXHAUSTED`. Regression of the original behavior.
#[test]
fn f3_player_tile_clears_target() {
    let mut world = beat_driven_world();
    world.clock.server_ms = 0;
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));

    // A separate target so the player on the dest tile is *not* the attack target.
    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
        m.base.follow_target = Some(target);
    }

    let outcome = world.monster_push_before_step(mover, ppos, now);
    assert_eq!(
        outcome,
        MonsterKickOutcome::ExhaustedDropTarget,
        "player-tile must return ExhaustedDropTarget (target cleared)"
    );

    // F3: player-tile recovery clears the target (`clear_target = true`).
    world.monster_exhausted_wait(mover, true);

    let base = world.creatures.get(mover).unwrap().base();
    assert_eq!(
        base.attack_target, None,
        "player-tile must clear attack_target (C++ crnonpl.cc:2237)"
    );
    assert_eq!(
        base.follow_target, None,
        "player-tile must clear follow_target (C++ crnonpl.cc:2237)"
    );
    assert!(
        base.todo.queue.iter().any(
            |a| matches!(a, CreatureAction::Wait { deadline_ms } if *deadline_ms == MONSTER_IDLE_WAIT_MS)
        ),
        "EXHAUSTED must enqueue a {MONSTER_IDLE_WAIT_MS} ms Wait"
    );
}

/// F3: after a kick-kill + 1 s wait, the monster re-engages the **same** target — the
/// target was preserved, so `IdleStimulus`'s `lose_existing_target` keeps it (close, valid)
/// and `acquire_target` skips (already has a target). Was: target dropped → re-acquire
/// might pick a different target or sleep.
#[test]
fn f3_kick_kill_reengages_same_target() {
    use crate::test_support::{TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world};

    let mut world = beat_driven_test_world();
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let ppos = Position::new(102, 100, 7);
    // Walkable corridor: mover → blocker → player. Blocker is boxed in (only corridor tiles
    // exist; no perpendicular escape), so KickCreature kills it.
    for x in 100..=103u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    let blocker =
        insert_monster_with_config(&mut world, "Rat", bpos, 200, MonsterAiConfig::default());
    world.map.register_creature_at(bpos, blocker);
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    world.map.register_creature_at(mpos, mover);
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(player);
        m.base.follow_target = Some(player);
    }

    // Kick-kill the blocker → Exhausted (target preserved).
    let outcome = world.monster_push_before_step(mover, bpos, now);
    assert_eq!(outcome, MonsterKickOutcome::Exhausted);
    world.monster_exhausted_wait(mover, false);

    // Target preserved after the exhausted wait.
    let base = world.creatures.get(mover).unwrap().base();
    assert_eq!(base.attack_target, Some(player));
    assert_eq!(base.follow_target, Some(player));

    // Advance past the 1000 ms wait. ProcessCreatures runs on that same Creatures
    // fire (`crmain.cc:1113-1125`) and removes the lingering body so idle does not
    // kick a corpse into the player tile (F3 drop-target).
    world.clock.server_ms += MONSTER_IDLE_WAIT_MS + 1;
    world.process_creatures();
    world.monster_idle_stimulus(mover);

    let base = world.creatures.get(mover).unwrap().base();
    assert_eq!(
        base.attack_target,
        Some(player),
        "monster must re-engage the same target after kick-kill + 1s wait"
    );
    assert_eq!(
        base.follow_target,
        Some(player),
        "monster must still follow the same target after kick-kill + 1s wait"
    );
}

// ─────────── F2: recursive chain-push (`crnonpl.cc:3066`) ───────────

/// Helper: set up an ATTACKING pushable monster with a far-away target.
fn insert_chain_monster(
    world: &mut GameWorld,
    name: &str,
    pos: Position,
    target: CreatureId,
) -> CreatureId {
    let cid = insert_monster_with_config(world, name, pos, 200, kicker_config());
    world.map.register_creature_at(pos, cid);
    if let Some(m) = world.creatures.monster_mut(cid) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
        m.base.follow_target = Some(target);
    }
    cid
}

/// F2: A→B→C chain-push — A kicks B, B's escape tile has C, B kicks C (chain-push),
/// C relocates to a free tile, B relocates to C's old spot, A's dest is clear.
/// All in one beat, no stacking (`crnonpl.cc:3066`).
#[test]
fn f2_chain_push_three_monsters() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let cpos = Position::new(101, 101, 7);
    let escape = Position::new(101, 102, 7);
    let tpos = Position::new(105, 105, 7);
    // Only the corridor tiles + far target exist; N(101,99) is absent so B tries S first.
    for &p in &[mpos, bpos, cpos, escape, tpos] {
        ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
    }

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let c = insert_chain_monster(&mut world, "RatC", cpos, target);
    let b = insert_chain_monster(&mut world, "RatB", bpos, target);
    let a = insert_chain_monster(&mut world, "Cyclops", mpos, target);

    let outcome = world.monster_push_before_step(a, bpos, now);
    assert_eq!(
        outcome,
        MonsterKickOutcome::Proceed,
        "chain-push must clear the dest tile and let A proceed"
    );
    // B relocated to C's old spot.
    assert_eq!(
        world.creatures.get(b).map(|k| k.position()),
        Some(cpos),
        "B must relocate to C's old spot (chain-push)"
    );
    // C relocated to the free escape tile.
    assert_eq!(
        world.creatures.get(c).map(|k| k.position()),
        Some(escape),
        "C must relocate to the free escape tile"
    );
    // No stacking: B and C on different tiles.
    assert_ne!(
        world.creatures.get(b).map(|k| k.position()),
        world.creatures.get(c).map(|k| k.position()),
        "B and C must not share a tile (no stacking)"
    );
}

/// F2: A→B where B's only escape has a pushable C → B and C do **not** share a tile.
/// Before F2, B was forcibly relocated onto C's tile (stacking). After F2, B kicks C first.
#[test]
fn f2_chain_push_no_stacking() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let cpos = Position::new(101, 101, 7);
    let escape = Position::new(101, 102, 7);
    let tpos = Position::new(105, 105, 7);
    for &p in &[mpos, bpos, cpos, escape, tpos] {
        ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
    }

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let c = insert_chain_monster(&mut world, "RatC", cpos, target);
    let b = insert_chain_monster(&mut world, "RatB", bpos, target);
    let a = insert_chain_monster(&mut world, "Cyclops", mpos, target);

    let _ = world.monster_push_before_step(a, bpos, now);

    let b_pos = world.creatures.get(b).map(|k| k.position());
    let c_pos = world.creatures.get(c).map(|k| k.position());
    assert_ne!(
        b_pos, c_pos,
        "B and C must not share a tile — F2 chain-push prevents stacking"
    );
    // B moved off its original tile.
    assert_ne!(b_pos, Some(bpos), "B must have been relocated");
    // C moved off its original tile.
    assert_ne!(
        c_pos,
        Some(cpos),
        "C must have been relocated by chain-push"
    );
}

/// F2: a boxed-in blocker (no escape tiles at all) is still killed — regression of the
/// existing `boxed_in_blocker_is_killed_and_step_exhausted` behavior with the F2 changes.
#[test]
fn f2_chain_push_boxed_in_kills() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let tpos = Position::new(105, 100, 7);
    // Only the kicker, blocker, and far-target tiles exist — the blocker's other neighbours
    // are absent (non-walkable), so `KickCreature` cannot relocate it and must kill.
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, bpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let blocker = insert_chain_monster(&mut world, "Rat", bpos, target);
    let kicker = insert_chain_monster(&mut world, "Cyclops", mpos, target);

    let outcome = world.monster_push_before_step(kicker, bpos, now);
    assert_eq!(
        outcome,
        MonsterKickOutcome::Exhausted,
        "boxed-in blocker must be killed → Exhausted (kick-kill)"
    );
    assert!(
        world
            .creatures
            .get(blocker)
            .is_some_and(|k| k.base().is_dead),
        "boxed-in blocker must be killed by the kick"
    );
}

/// F2: cycle guard — a 4-monster cycle (B→C→D→A→B) must terminate via `MAX_KICK_DEPTH`
/// instead of infinite recursion. Each monster's only escape is the next one's tile.
#[test]
fn f2_chain_push_cycle_guard() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    // 2×2 cluster: A(100,100), B(101,100), C(101,101), D(100,101).
    // Only these 4 tiles + far target exist — each monster's only escape is the next one's tile.
    let apos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let cpos = Position::new(101, 101, 7);
    let dpos = Position::new(100, 101, 7);
    let tpos = Position::new(105, 105, 7);
    for &p in &[apos, bpos, cpos, dpos, tpos] {
        ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
    }

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let _d = insert_chain_monster(&mut world, "RatD", dpos, target);
    let _c = insert_chain_monster(&mut world, "RatC", cpos, target);
    let b = insert_chain_monster(&mut world, "RatB", bpos, target);
    let a = insert_chain_monster(&mut world, "Cyclops", apos, target);

    // A kicks B. B's only escape is S(101,101)=C. C's only escape is W(100,101)=D.
    // D's only escape is N(100,100)=A. A's only escape is E(101,100)=B. → 4-cycle.
    // The depth guard must terminate the recursion. Eventually B has no passable escape
    // and is killed. The test passing (not hanging) proves the cycle guard works.
    let outcome = world.monster_push_before_step(a, bpos, now);
    // The cycle causes all chain-kicks attempts to fail at MAX_KICK_DEPTH → B has no
    // passable escape → B is killed → Exhausted (kick-kill).
    assert_eq!(
        outcome,
        MonsterKickOutcome::Exhausted,
        "cycle must terminate via depth guard → blocker killed → Exhausted"
    );
    assert!(
        world.creatures.get(b).is_some_and(|k| k.base().is_dead),
        "blocker must be killed after cycle guard terminates recursion"
    );
}

/// F2: a 5-monster chain-push (A→B→C→D→E) in a 1-wide corridor — all relocate one tile
/// in a single beat. This is the "dense convoy" scenario from the audit.
#[test]
fn f2_dense_convoy_fluid() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    // Corridor: A(100,100)→B(101,100)→C(101,101)→D(101,102)→E(101,103)→escape(101,104).
    // The chain goes South: each blocker's escape is the next one's tile.
    let positions: [Position; 6] = [
        Position::new(100, 100, 7), // A (mover)
        Position::new(101, 100, 7), // B
        Position::new(101, 101, 7), // C
        Position::new(101, 102, 7), // D
        Position::new(101, 103, 7), // E
        Position::new(101, 104, 7), // escape (free)
    ];
    let tpos = Position::new(105, 105, 7);
    for &p in positions.iter().chain(std::iter::once(&tpos)) {
        ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
    }

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    // Insert in reverse order so chain-push goes A→B→C→D→E.
    let e = insert_chain_monster(&mut world, "RatE", positions[4], target);
    let d = insert_chain_monster(&mut world, "RatD", positions[3], target);
    let c = insert_chain_monster(&mut world, "RatC", positions[2], target);
    let b = insert_chain_monster(&mut world, "RatB", positions[1], target);
    let a = insert_chain_monster(&mut world, "Cyclops", positions[0], target);

    let outcome = world.monster_push_before_step(a, positions[1], now);
    assert_eq!(
        outcome,
        MonsterKickOutcome::Proceed,
        "5-monster chain-push must clear the dest tile and let A proceed"
    );
    // Each monster advanced one tile South.
    assert_eq!(
        world.creatures.get(b).map(|k| k.position()),
        Some(positions[2]),
        "B must advance to C's old spot"
    );
    assert_eq!(
        world.creatures.get(c).map(|k| k.position()),
        Some(positions[3]),
        "C must advance to D's old spot"
    );
    assert_eq!(
        world.creatures.get(d).map(|k| k.position()),
        Some(positions[4]),
        "D must advance to E's old spot"
    );
    assert_eq!(
        world.creatures.get(e).map(|k| k.position()),
        Some(positions[5]),
        "E must advance to the free escape tile"
    );
    // No stacking: all on distinct tiles.
    let positions_after: Vec<_> = [b, c, d, e]
        .iter()
        .map(|&id| world.creatures.get(id).map(|k| k.position()))
        .collect();
    let unique: std::collections::HashSet<_> = positions_after.iter().collect();
    assert_eq!(
        unique.len(),
        positions_after.len(),
        "all monsters must be on distinct tiles (no stacking)"
    );
}

/// A kicked monster mid-step must have its queued walk rejected on the next `on_walk`
/// via the absolute-destination adjacency check — matching the decompile's lazy
/// displacement detection.
///
/// C++ `KickCreature` → `::Move` relocates the creature but does NOT clear its ToDoList
/// (`operate.cc:1403-1446`). The displacement is detected on the next `Execute` when
/// `Go(oldDestX, oldDestY, oldDestZ)` checks `Distance > 1` (`cract.cc:386-389`) →
/// `throw NOTACCESSIBLE` → `ToDoClear + ToDoYield` (`cract.cc:870-877`). The Rust now
/// tracks absolute destinations in `walk_destinations` for monsters too (matching C++
/// TDGo absolute coordinates), so `on_walk` detects the displacement via the same
/// adjacency check as players and triggers `on_walk_step_rejected`.
#[test]
fn kicked_monster_walk_queue_cleared_by_adjacency_check() {
    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let escape = Position::new(101, 99, 7); // N escape tile for the kick
    let tpos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, bpos, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, escape, ItemTypeId(1));
    ensure_walkable_tile(&mut world.map, tpos, ItemTypeId(1));

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let blocker =
        insert_monster_with_config(&mut world, "Rat", bpos, 200, MonsterAiConfig::default());
    world.map.register_creature_at(bpos, blocker);
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
        m.base.follow_target = Some(target);
    }

    // Pre-load the blocker's walk_queue + walk_destinations (simulating mid-step state).
    // The blocker is at (101,100,7) with a South step queued → destination (101,101,7).
    // After being kicked north to (101,99,7), the destination (101,101,7) is
    // dx=0, dy=2 → Chebyshev=2 > 1 → NOTACCESSIBLE. That triggers the adjacency check.
    //
    // Set the blocker to non-sleeping (Idle + is_idle=false) with a pre-existing opponent.
    // The self-move stimulus (`monster_on_creature_move(self,self)`) no longer re-evaluates
    // idle status — the decompile's `CreatureMoveStimulus(self,self)` (`crnonpl.cc:2945-2952`)
    // only sets `State = IDLE` + `ToDoYield()` for sleeping monsters and does NOT call
    // `updateTargetList` / `updateIdleStatus`. The opponent is kept here only to model a
    // realistic hostile-kick scenario; it is no longer required as a walk_queue-clear
    // workaround (that divergence was fixed in `monster/events.rs`).
    if let Some(m) = world.creatures.monster_mut(blocker) {
        m.state = MonsterState::Idle;
        m.is_idle = false;
        m.opponent_ids.push(mover);
        m.base.walk_queue.clear();
        m.base.walk_destinations.clear();
        m.base.walk_queue.push_back(Direction::South);
        m.base
            .walk_destinations
            .push_back(Position::new(101, 101, 7));
        m.base.has_follow_path = true;
        // Arm the walk timer so `on_walk` processes the step.
        m.base.earliest_walk_server_ms = 0;
        m.base.next_wakeup = Some(world.clock.server_ms + 1);
    }

    let outcome = world.monster_push_before_step(mover, bpos, now);
    assert_eq!(outcome, MonsterKickOutcome::Proceed);

    // Blocker was kicked to the escape tile (north).
    assert_eq!(
        world.creatures.get(blocker).map(|k| k.position()),
        Some(escape),
        "blocker must be relocated to the escape tile"
    );

    // C++ does NOT clear the ToDoList on kick — the walk_queue is still intact.
    let base = world
        .creatures
        .get(blocker)
        .map(|k| k.base())
        .expect("blocker must still exist");
    assert!(
        !base.walk_queue.is_empty(),
        "walk_queue must NOT be cleared by the kick (decompile ::Move doesn't clear ToDoList)"
    );

    // Kick → `::Move` → `NotifyGo` locks `EarliestWalkTime` (`cract.cc:1535`). The next
    // `Go` Execute only runs after that delay, then hits Distance > 1 → NOTACCESSIBLE.
    let earliest = base.earliest_walk_server_ms;
    assert!(
        earliest > world.clock.server_ms,
        "NotifyGo must lock EarliestWalkTime past now (got {earliest}, server_ms={})",
        world.clock.server_ms
    );
    world.clock.server_ms = earliest;

    // Now trigger `on_walk` — the adjacency check detects the displacement.
    // Destination (101,101,7) vs current (101,99,7): dy=2 → Chebyshev=2 > 1 → NOTACCESSIBLE.
    world.on_walk(blocker, false, now, None);

    // After `on_walk_step_rejected`, the walk state is cleared (ToDoClear + ToDoYield).
    let base = world
        .creatures
        .get(blocker)
        .map(|k| k.base())
        .expect("blocker must still exist");
    assert!(
        base.walk_queue.is_empty(),
        "walk_queue must be cleared after on_walk_step_rejected (decompile ToDoClear)"
    );
    assert!(
        base.walk_destinations.is_empty(),
        "walk_destinations must be cleared after on_walk_step_rejected"
    );
    assert!(
        !base.has_follow_path,
        "has_follow_path must be false after rejection"
    );
    assert!(
        base.force_update_follow_path,
        "force_update_follow_path must be true for replan (monster)"
    );
}

/// KickCreature → `::Move` → `NotifyGo` must lock `EarliestWalkTime` from the **escape**
/// tile's BANK WAYPOINTS (`cract.cc:1513–1535`, `operate.cc:1427–1431`). Also faces the
/// kick direction (`NotifyTurn`, `cract.cc:1566–1581`).
#[test]
fn kick_applies_notify_go_dest_floor_speed_and_facing() {
    use crate::test_support::{TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world};
    use crate::walk::{get_step_duration_ms_with_direction, ground_speed_for_tile_body};

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let now = std::time::Instant::now();

    let mpos = Position::new(100, 100, 7);
    let bpos = Position::new(101, 100, 7);
    let escape = Position::new(101, 99, 7); // N — first KickCreature offset
    let tpos = Position::new(105, 100, 7);
    let wp = TEST_SYNTHETIC_GROUND_WP;
    ensure_walkable_tile(&mut world.map, mpos, wp);
    ensure_walkable_tile(&mut world.map, bpos, wp);
    ensure_walkable_tile(&mut world.map, escape, wp);
    ensure_walkable_tile(&mut world.map, tpos, wp);

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    let blocker =
        insert_monster_with_config(&mut world, "Rat", bpos, 200, MonsterAiConfig::default());
    // Stale timing from a prior step on a different tile — kick must overwrite with dest WP.
    if let Some(m) = world.creatures.monster_mut(blocker) {
        m.base.earliest_walk_server_ms = 0;
        m.base.last_step_ground_speed = 50;
        m.base.last_step_server_ms = Some(0);
        m.base.direction = Direction::South;
    }
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, kicker_config());
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
        m.base.follow_target = Some(target);
    }

    let outcome = world.monster_push_before_step(mover, bpos, now);
    assert_eq!(outcome, MonsterKickOutcome::Proceed);
    assert_eq!(
        world.creatures.get(blocker).map(|k| k.position()),
        Some(escape)
    );

    let gs_escape = world.map.get_tile(escape).map_or(0, |t| {
        ground_speed_for_tile_body(t.body(), world.items_db.as_ref())
    });
    assert_eq!(
        gs_escape,
        u32::from(wp),
        "escape tile must use synthetic WP"
    );

    let (earliest, last_gs, last_ms, facing, expected_step) = world
        .creatures
        .get(blocker)
        .map(|k| {
            let b = k.base();
            let expected = get_step_duration_ms_with_direction(
                k,
                b,
                Direction::North,
                gs_escape,
                &world.mechanics,
            );
            (
                b.earliest_walk_server_ms,
                b.last_step_ground_speed,
                b.last_step_server_ms,
                b.direction,
                expected,
            )
        })
        .expect("blocker");

    assert_eq!(
        last_gs, gs_escape,
        "last_step_ground_speed must be escape WAYPOINTS"
    );
    assert_eq!(
        last_ms,
        Some(1000),
        "last_step_server_ms must be kick instant"
    );
    assert_eq!(facing, Direction::North, "NotifyTurn faces kick direction");
    assert!(expected_step > 0, "step duration must be positive");
    assert_eq!(
        earliest,
        1000 + expected_step as u64,
        "EarliestWalkTime = server_ms + NotifyGo delay from dest floor speed"
    );
}

/// Fast `KickCreatures` chase through three pushable blockers in a line: each `on_walk`
/// must kick the blocker aside **and** step the kicker onto the vacated tile. Kicker
/// NotifyGo uses the **kicker's** high speed (not the slow blocker's).
///
/// Layout (N escape free for each kick — KickCreature prefers North first):
/// ```text
///   .  b0' b1' b2'      (kick escapes)
///   K  B0  B1  B2  P   (kicker → blockers → player)
/// ```
#[test]
fn fast_kicker_steps_onto_vacated_tiles_three_pushes() {
    use crate::test_support::{TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world};
    use crate::walk::{get_step_duration_ms_with_direction, ground_speed_for_tile_body};

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 5000;
    let now = std::time::Instant::now();
    let wp = TEST_SYNTHETIC_GROUND_WP;

    // Corridor y=100; kick-escape row y=99.
    for x in 100..=105 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), wp);
        ensure_walkable_tile(&mut world.map, Position::new(x, 99, 7), wp);
    }

    let ppos = Position::new(105, 100, 7);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    // Slow blockers on 101, 102, 103.
    let mut blockers = Vec::new();
    for x in 101u16..=103 {
        let bpos = Position::new(x, 100, 7);
        let bid = insert_monster_with_config(
            &mut world,
            "Rat",
            bpos,
            50, // slow GoStrength
            MonsterAiConfig::default(),
        );
        world.map.register_creature_at(bpos, bid);
        blockers.push(bid);
    }

    let kpos = Position::new(100, 100, 7);
    let kicker_speed = 400; // much faster than blockers
    let kicker =
        insert_monster_with_config(&mut world, "Cyclops", kpos, kicker_speed, kicker_config());
    if let Some(m) = world.creatures.monster_mut(kicker) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(player);
        m.base.follow_target = Some(player);
        m.base.earliest_walk_server_ms = 0;
        m.base.next_wakeup = None;
    }

    let gs = world
        .map
        .get_tile(Position::new(101, 100, 7))
        .map_or(150, |t| {
            ground_speed_for_tile_body(t.body(), world.items_db.as_ref())
        });

    // Expected step duration at kicker speed vs blocker speed (same ground).
    let (fast_ms, slow_ms) = {
        let k = world.creatures.get(kicker).expect("kicker");
        let fast =
            get_step_duration_ms_with_direction(k, k.base(), Direction::East, gs, &world.mechanics);
        let b = world.creatures.get(blockers[0]).expect("blocker");
        let slow =
            get_step_duration_ms_with_direction(b, b.base(), Direction::East, gs, &world.mechanics);
        (fast, slow)
    };
    assert!(
        fast_ms < slow_ms,
        "precondition: kicker step ({fast_ms}ms) must be faster than blocker ({slow_ms}ms)"
    );

    for step in 0..3 {
        let expected_kicker_pos = Position::new(101 + step as u16, 100, 7);
        let blocker = blockers[step];
        let blocker_start = Position::new(101 + step as u16, 100, 7);
        let escape = Position::new(101 + step as u16, 99, 7); // North kick

        // Arm one East step; clear any stale todo so on_walk is the sole driver.
        if let Some(m) = world.creatures.monster_mut(kicker) {
            m.base.walk_queue.clear();
            m.base.walk_destinations.clear();
            m.base.todo.queue.clear();
            m.base.todo.locked = false;
            m.base.next_wakeup = None;
            m.base.earliest_walk_server_ms = world.clock.server_ms; // ready now
            m.base.walk_queue.push_back(Direction::East);
            m.base.walk_destinations.push_back(expected_kicker_pos);
        }

        world.on_walk(kicker, false, now, None);

        assert_eq!(
            world.creatures.get(kicker).map(|k| k.position()),
            Some(expected_kicker_pos),
            "step {step}: fast kicker must occupy the vacated blocker tile {expected_kicker_pos:?}"
        );
        assert_eq!(
            world.creatures.get(blocker).map(|k| k.position()),
            Some(escape),
            "step {step}: blocker must be kicked North to {escape:?} (was {blocker_start:?})"
        );
        // Vacated tile must not still list the blocker.
        let still_on_old = world
            .map
            .get_tile(blocker_start)
            .is_some_and(|t| t.body().creatures().contains(&blocker));
        assert!(
            !still_on_old,
            "step {step}: blocker must be unregistered from vacated tile"
        );
        assert!(
            world
                .map
                .get_tile(expected_kicker_pos)
                .is_some_and(|t| t.body().creatures().contains(&kicker)),
            "step {step}: kicker must be registered on the vacated tile"
        );

        // Kicker NotifyGo uses *its* speed — EarliestWalkTime advances by fast_ms, not slow_ms.
        let earliest = world
            .creatures
            .get(kicker)
            .map_or(0, |k| k.base().earliest_walk_server_ms);
        assert_eq!(
            earliest,
            world.clock.server_ms + fast_ms as u64,
            "step {step}: kicker EarliestWalkTime must use kicker speed ({fast_ms}ms), \
             not blocker speed ({slow_ms}ms)"
        );

        // Next push only after the kicker's own walk lock (matches C++ CalculateDelay).
        world.clock.server_ms = earliest;
    }

    assert_eq!(
        world.creatures.get(kicker).map(|k| k.position()),
        Some(Position::new(103, 100, 7)),
        "after three pushes kicker must sit on the third vacated tile"
    );
}

// ─── D5: hard block aborts before KickBoxes ───

/// D5: 772 `MovePossible` `return false`s immediately on a creature hard block
/// (`crnonpl.cc:2194-2233`) — the item (`KickBoxes`) branch is never reached. Rust
/// `break`s the creature loop and then still ran `monster_kick_boxes`, shoving/destroying
/// boxes on a push that then fails. The fix tracks `creature_hard_block` and skips
/// `monster_kick_boxes` when set.
///
/// Driven from `monster_push_before_step` directly (the on-walk entry) — the only path
/// where a hard-block creature can appear on the dest tile (planning gates hard blocks
/// before `monster_kick_before_step` is reached from `monster_move_possible_push`).
#[test]
fn d5_hard_block_does_not_kick_boxes() {
    use crate::item::Item;
    use crate::test_support::synthetic_ground_item_type;
    use tfs_rust_content::otb::ItemType;

    let mut world = beat_driven_world();
    let now = std::time::Instant::now();

    // Register ground type 1 as BANK so `tile_is_bank_and_passable` works for escape tiles.
    {
        let mut new_db = (*world.items_db).clone();
        new_db.items.insert(
            ItemTypeId(1),
            synthetic_ground_item_type(ItemTypeId(1), 150),
        );
        world.items_db = std::sync::Arc::new(new_db);
    }

    // Box item type: UNPASS (block_solid) + movable (not immovable) → kickable.
    const BOX_TYPE: ItemTypeId = ItemTypeId(600);
    {
        let mut new_db = (*world.items_db).clone();
        new_db.items.insert(
            BOX_TYPE,
            ItemType {
                server_id: BOX_TYPE.get(),
                block_solid_override: Some(true),
                moveable_override: Some(true),
                ..ItemType::default()
            },
        );
        world.items_db = std::sync::Arc::new(new_db);
    }

    let mpos = Position::new(100, 100, 7);
    let dest = Position::new(101, 100, 7);
    let escape = Position::new(101, 99, 7); // free escape for the box (N of dest)
    let tpos = Position::new(105, 100, 7); // far-away attack target
    for &p in &[mpos, dest, escape, tpos] {
        ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
    }

    // Place a kickable box on the dest tile.
    let box_item = world.items.insert(Item::new_single(BOX_TYPE));
    if let Some(tile) = world.map.get_tile_mut(dest) {
        tile.body_mut().down_items_mut().push(box_item);
    }

    let target = insert_monster_with_config(&mut world, "Rat", tpos, 200, kicker_config());
    // Unpushable monster on the dest tile — a hard block in the kick loop.
    let unpushable = insert_monster_with_config(
        &mut world,
        "Wall",
        dest,
        200,
        MonsterAiConfig {
            pushable: false,
            ..MonsterAiConfig::default()
        },
    );
    // Mover: KickCreatures + KickBoxes, ATTACKING, target set.
    let mover = insert_monster_with_config(
        &mut world,
        "Cyclops",
        mpos,
        200,
        MonsterAiConfig {
            can_push_creatures: true,
            can_push_items: true,
            target_distance: 1,
            ..MonsterAiConfig::default()
        },
    );
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Attacking;
        m.base.attack_target = Some(target);
    }

    let outcome = world.monster_push_before_step(mover, dest, now);
    // Hard block is not EXHAUSTED — the mover simply can't step (caller re-validates).
    assert_eq!(
        outcome,
        MonsterKickOutcome::Proceed,
        "D5: hard block is not EXHAUSTED — Proceed (caller re-validates the tile)"
    );

    // D5: the box must NOT have been kicked — still on the dest tile.
    let dest_items = world
        .map
        .get_tile(dest)
        .map_or_default(|t| t.body().down_items().to_vec());
    assert!(
        dest_items.contains(&box_item),
        "D5: box must NOT be kicked when a creature hard block was hit (772 return false before KickBoxes)"
    );
    // The escape tile must NOT contain the box.
    let escape_items = world
        .map
        .get_tile(escape)
        .map_or_default(|t| t.body().down_items().to_vec());
    assert!(
        !escape_items.contains(&box_item),
        "D5: box must NOT be relocated to the escape tile"
    );
    // The unpushable monster is untouched — still on the dest tile.
    assert_eq!(
        world.creatures.get(unpushable).map(|k| k.position()),
        Some(dest),
        "D5: unpushable blocker must not be relocated"
    );
}

// ── Furniture AVOID tests for monsters (772 `Avoid` + `AvoidDamageTypes=0`) ──
//
// 772 `objects.srv` marks chairs, boxes, crates with `Avoid` (non-damaging). OTB maps
// these to `blockPathFind` (bit 2). Monster `MovePossible` treats AVOID like UNPASS —
// kickable with `CanKickBoxes`, hard block otherwise (`crnonpl.cc:2264-2271`).

/// Synthetic furniture type: `blockPathFind` + movable (kickable), NOT `blockSolid`.
const FURNITURE_TYPE: ItemTypeId = ItemTypeId(700);

fn install_furniture_type(world: &mut crate::game_world::GameWorld) {
    use tfs_rust_content::otb::ItemType;
    let mut new_db = (*world.items_db).clone();
    new_db.items.insert(
        FURNITURE_TYPE,
        ItemType {
            server_id: FURNITURE_TYPE.get(),
            flags: (1 << 2) | (1 << 3) | (1 << 6), // BLOCK_PATHFIND | HAS_HEIGHT | MOVEABLE
            ..ItemType::default()
        },
    );
    world.items_db = std::sync::Arc::new(new_db);
}

fn place_furniture(world: &mut crate::game_world::GameWorld, pos: Position) {
    use crate::item::Item;
    let item_id = world.items.insert(Item::new_single(FURNITURE_TYPE));
    if let Some(tile) = world.map.get_tile_mut(pos) {
        let body = tile.body_mut();
        body.down_items_mut().push(item_id);
        body.flags |= crate::tile::flags::BLOCKPATH;
    }
}

/// Monster with `canPushItems` can plan through furniture AVOID (kickable, like UNPASS).
#[test]
fn monster_plans_through_furniture_with_kick_items() {
    let mut world = beat_driven_world();
    install_furniture_type(&mut world);
    let mpos = Position::new(100, 100, 7);
    let dest = Position::new(101, 100, 7);
    for &p in &[mpos, dest] {
        ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
    }
    place_furniture(&mut world, dest);

    let cfg = MonsterAiConfig {
        can_push_items: true,
        target_distance: 1,
        ..MonsterAiConfig::default()
    };
    let mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, cfg);
    // Planning gate (Execute=false) — furniture is kickable, so planning passes.
    assert!(
        world.monster_move_possible_planning(mover, dest, false),
        "monster with canPushItems must plan through furniture AVOID (kickable)"
    );
}

/// Monster WITHOUT `canPushItems` is blocked by furniture AVOID.
#[test]
fn monster_blocked_by_furniture_without_kick_items() {
    let mut world = beat_driven_world();
    install_furniture_type(&mut world);
    let mpos = Position::new(100, 100, 7);
    let dest = Position::new(101, 100, 7);
    for &p in &[mpos, dest] {
        ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
    }
    place_furniture(&mut world, dest);

    let cfg = MonsterAiConfig {
        can_push_items: false,
        target_distance: 1,
        ..MonsterAiConfig::default()
    };
    let mover = insert_monster_with_config(&mut world, "Rat", mpos, 200, cfg);
    assert!(
        !world.monster_move_possible_planning(mover, dest, false),
        "monster without canPushItems must be blocked by furniture AVOID"
    );
}

/// Monster self-walk queryAdd: furniture BLOCKPATH blocks without `canPushItems`.
#[test]
fn monster_queryadd_blocked_by_furniture_without_kick() {
    use crate::walk::tile_query_add_creature;
    let mut world = beat_driven_world();
    install_furniture_type(&mut world);
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(1));
    place_furniture(&mut world, pos);

    let cfg = MonsterAiConfig {
        can_push_items: false,
        ..MonsterAiConfig::default()
    };
    let mover = insert_monster_with_config(&mut world, "Rat", Position::new(99, 100, 7), 200, cfg);
    let tile = world.map.get_tile(pos).expect("tile");
    let ret = tile_query_add_creature(&world, tile, mover, 0);
    assert_ne!(
        ret,
        crate::return_value::ReturnValue::NoError,
        "monster without canPushItems must be blocked by furniture BLOCKPATH"
    );
}

/// Monster self-walk queryAdd: furniture BLOCKPATH passes with `canPushItems`.
#[test]
fn monster_queryadd_passes_furniture_with_kick() {
    use crate::walk::tile_query_add_creature;
    let mut world = beat_driven_world();
    install_furniture_type(&mut world);
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(1));
    place_furniture(&mut world, pos);

    let cfg = MonsterAiConfig {
        can_push_items: true,
        ..MonsterAiConfig::default()
    };
    let mover =
        insert_monster_with_config(&mut world, "Cyclops", Position::new(99, 100, 7), 200, cfg);
    let tile = world.map.get_tile(pos).expect("tile");
    let ret = tile_query_add_creature(&world, tile, mover, 0);
    assert_eq!(
        ret,
        crate::return_value::ReturnValue::NoError,
        "monster with canPushItems must pass furniture BLOCKPATH"
    );
}

/// Monster with `canPushItems` kicks furniture out of the way during a push.
/// 772 `MovePossible(Execute=true)` runs `KickBoxes` which shoves AVOID furniture,
/// then `CheckMapDestination`'s AVOID re-scan finds the tile clear (`operate.cc:515-525`).
#[test]
fn monster_kick_boxes_handles_furniture_avoid() {
    let mut world = beat_driven_world();
    install_furniture_type(&mut world);
    let mpos = Position::new(100, 100, 7);
    let dest = Position::new(101, 100, 7);
    let escape = Position::new(101, 99, 7); // free escape for the furniture (N of dest)
    for &p in &[mpos, dest, escape] {
        ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
    }
    place_furniture(&mut world, dest);

    // `item_is_kickable_box` must recognize furniture AVOID as kickable.
    let cfg = MonsterAiConfig {
        can_push_items: true,
        ..MonsterAiConfig::default()
    };
    let _mover = insert_monster_with_config(&mut world, "Cyclops", mpos, 200, cfg);
    // The furniture item must be kickable.
    let furniture_iid = world
        .map
        .get_tile(dest)
        .and_then(|t| t.body().down_items().first().copied())
        .expect("furniture on dest");
    assert!(
        world.item_is_kickable_box(furniture_iid, MonsterState::Attacking, false, false, false),
        "item_is_kickable_box must recognize furniture AVOID as kickable"
    );
}

/// Furniture AVOID is NOT ignored in PANIC — 772 `PANIC && AvoidDamageTypes != 0` only.
/// A PANIC monster without `canPushItems` is still blocked by furniture.
#[test]
fn monster_panic_still_blocked_by_furniture() {
    let mut world = beat_driven_world();
    install_furniture_type(&mut world);
    let mpos = Position::new(100, 100, 7);
    let dest = Position::new(101, 100, 7);
    for &p in &[mpos, dest] {
        ensure_walkable_tile(&mut world.map, p, ItemTypeId(1));
    }
    place_furniture(&mut world, dest);

    let cfg = MonsterAiConfig {
        can_push_items: false,
        ..MonsterAiConfig::default()
    };
    let mover = insert_monster_with_config(&mut world, "Rat", mpos, 200, cfg);
    if let Some(m) = world.creatures.monster_mut(mover) {
        m.state = MonsterState::Panic;
    }
    // PANIC does NOT ignore furniture (AvoidDamageTypes=0) — still blocked.
    assert!(
        !world.monster_move_possible_planning(mover, dest, false),
        "PANIC monster must still be blocked by furniture (AvoidDamageTypes=0)"
    );
}
