use std::time::{Duration, Instant};
use tfs_rust_common::ItemTypeId;

use tfs_rust_common::ConnId;

use tfs_rust_common::Position;
use tfs_rust_common::enums::Direction;

use crate::creature::todo::CreatureAction;
use crate::creature::{ChaseMode, CreatureKind, MonsterAiConfig, MonsterState};
use crate::formulas::MechanicsProfile;
use crate::idle_stimulus::TodoExecuteKind;
use crate::login_out::creature_wire_id;
use crate::monster::ai::{MonsterCombatCloseChaseEnqueue, MonsterIdleChaseRepathOutcome};
use crate::pathfinding::{
    CHASE_PATH_MAX_STEPS, truncate_tshortway_go_queue, uses_reverse_terrain_path,
};
use crate::test_world::support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, dist_idle_monster_config,
    ensure_walkable_tile, insert_monster_with_config, insert_player, insert_spectator_player,
    minimal_world, test_player,
};
use crate::{CreatureId, GameWorld};

/// Fist monsters skip idle `MeleeChase` while ATTACKING; seed a queue for hysteresis tests.
fn seed_idle_chase_queue_for_test(world: &mut GameWorld, monster: CreatureId) {
    if world
        .creatures
        .get(monster)
        .is_some_and(|k| k.base().follow_target.is_none())
    {
        // 772 appear defers target pick to idle `Strategy[]` — run one drain for fixtures.
        world.monster_idle_stimulus(monster);
    }
    if world
        .creatures
        .get(monster)
        .is_some_and(|k| !k.base().walk_queue.is_empty())
    {
        return;
    }
    let outcome =
        world.monster_idle_chase_repath(monster, Some("test_seed"), CHASE_PATH_MAX_STEPS, false);
    assert_eq!(
        outcome,
        MonsterIdleChaseRepathOutcome::PathQueued,
        "hysteresis fixture needs a non-empty chase queue"
    );
}

/// Failed `ThrowPossible` sets `CHASE_MODE_CLOSE` and `ToDoGo`s to the creature
/// (`crcombat.cc:496-498`). Keep-distance 4 must not count as that goal.
#[test]
fn close_chase_walks_in_from_keep_distance_band() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(104, 100, 7);
    for x in 100..=104u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(150));
    }
    let monster =
        insert_monster_with_config(&mut world, "Hunter", mpos, 200, dist_idle_monster_config(4));
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Attacking;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.chase_mode = ChaseMode::Close;
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
        m.target_distance = 4;
    }

    assert_eq!(
        world.monster_combat_enqueue_close_chase_go(monster),
        MonsterCombatCloseChaseEnqueue::Queued
    );
    let queued = world.creatures.get(monster).map_or((0, false), |k| {
        (k.base().walk_queue.len(), k.base().todo.has_go())
    });
    assert!(
        queued.0 >= 1 && queued.1,
        "close chase at cheb 4 must step toward the target, got {queued:?}"
    );
}

/// `ToDoAttack` follows the walk whatever the range of the monster's spells
/// (`crnonpl.c` `TMonster::IdleStimulus`); `CanToDoAttack` refuses only beyond 8 squares.
/// The spell of the test monster does not reach the target here.
#[test]
fn attacking_distance_fighter_queues_its_attack_from_eight_squares() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(108, 100, 7);
    for x in 100..=108u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(150));
    }
    let monster =
        insert_monster_with_config(&mut world, "Hunter", mpos, 200, dist_idle_monster_config(4));
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Attacking;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.target_distance = 4;
    }
    assert!(
        !world.monster_can_use_attack(monster, mpos, player),
        "no spell reaches 8 squares"
    );

    assert!(world.monster_idle_maybe_enqueue_attack(monster));
    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .todo
            .has_attack()
    );
}

/// Fist `TDAttack` past distance 1 yields. The close-chase `ToDoGo` already ran
/// at enqueue (`crcombat.cc:496-498`, `cract.cc:870-877`).
#[test]
fn attack_execute_out_of_range_yields_without_another_step() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(102, 100, 7);
    for x in 100..=102u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(150));
    }
    let monster =
        insert_monster_with_config(&mut world, "Hunter", mpos, 200, dist_idle_monster_config(4));
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.state = MonsterState::Attacking;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.chase_mode = ChaseMode::Close;
        m.base.walk_queue.clear();
        m.base.todo.queue.clear();
        m.base.todo.queue.push_back(CreatureAction::Attack);
    }

    assert!(matches!(
        world.execute_creature_todo_action(monster),
        Some(TodoExecuteKind::AttackDeferred)
    ));
    let after = world.creatures.get(monster).expect("monster");
    assert_eq!(after.position(), mpos);
    assert!(after.base().walk_queue.is_empty());
    assert!(!after.base().todo.has_go());
    assert!(matches!(
        after.base().todo.queue.front(),
        Some(CreatureAction::Wait { .. })
    ));
    assert_eq!(after.base().earliest_attack_ms, 200);
}

#[test]
fn fillmap_reads_otb_bank_waypoints_from_data_pack() {
    use std::path::Path;

    use crate::test_support::beat_driven_world_with_synthetic_ground_data;

    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    if !data.is_dir() {
        return;
    }
    let mut world = beat_driven_world_with_synthetic_ground_data(&data, None)
        .expect("data-pack world with real items.otb");
    let pos = Position::new(100, 100, 7);

    // Canonical BANK ids from items.xml / objects.srv Waypoints.
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(102)); // grass
    assert_eq!(
        world.fillmap_terrain_waypoints_at(pos),
        150,
        "grass (102) OTB ITEM_ATTR_SPEED / WAYPOINTS"
    );
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(103)); // dirt
    assert_eq!(
        world.fillmap_terrain_waypoints_at(pos),
        110,
        "dirt (103) OTB WAYPOINTS"
    );
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(104)); // sand
    assert_eq!(
        world.fillmap_terrain_waypoints_at(pos),
        160,
        "sand (104) OTB WAYPOINTS"
    );
}

/// Mountains and dirt walls block players and monsters (`objects.srv` `Unpass`); the rock
/// soil next to them (4394-4410) is walkable.
#[test]
fn mountains_block_and_rock_soil_is_walkable() {
    use std::path::Path;

    use crate::pathfinding::DEFAULT_TERRAIN_WAYPOINTS;
    use crate::test_support::beat_driven_world_with_synthetic_ground_data;

    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    if !data.is_dir() {
        return;
    }
    let mut world = beat_driven_world_with_synthetic_ground_data(&data, None)
        .expect("data-pack world with real items.otb");
    let pos = Position::new(100, 100, 7);

    const MOUNTAIN_BANK: ItemTypeId = ItemTypeId(4411);
    for id in [1099, 1127, 1128, MOUNTAIN_BANK.get(), 4444] {
        assert!(
            world.items_db.is_unpassable(ItemTypeId(id)),
            "mountain {id} must block players"
        );
    }
    assert!(
        world.items_db.is_unpassable_for_field(MOUNTAIN_BANK),
        "monsters cannot enter a mountain"
    );
    ensure_walkable_tile(&mut world.map, pos, MOUNTAIN_BANK);
    assert!(
        world.fillmap_terrain_waypoints_at(pos) < 0,
        "mountain bank must stay FillMap-blocked via wp0"
    );

    assert!(
        world.items_db.is_unpassable(ItemTypeId(356)),
        "dirt wall must keep blockSolid so players cannot walk through"
    );

    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(4397));
    assert_eq!(
        world.fillmap_terrain_waypoints_at(pos),
        120,
        "walkable rock soil 4397"
    );

    assert!(
        !world.items_db.is_unpassable(ItemTypeId(4522)),
        "Clip grass border must remain passable"
    );
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(4522));
    assert_eq!(
        world.fillmap_terrain_waypoints_at(pos),
        DEFAULT_TERRAIN_WAYPOINTS as i32,
        "OTBM Clip-as-ground patched to default waypoints"
    );
}

#[test]
fn monster_acquires_target_and_steps_toward_player() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    for x in 100..=106 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    world.monster_on_creature_appear_self(monster);

    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| matches!(k, CreatureKind::Monster(m) if !m.opponent_ids.is_empty())),
        "player should be registered as opponent"
    );

    // 772: target acquisition is deferred to the idle drain (`Strategy[]`).
    world.monster_idle_stimulus(monster);
    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .follow_target
            .is_some(),
        "idle drain should select target via Strategy[]"
    );

    // Idle arms `ToDoGo` at `server_ms + 1` (`cract.cc:1016`). The first beat runs
    // that yield and re-arms the step; the next beat is what actually moves.
    world.advance_beat(200);
    world.advance_beat(1);

    let new_pos = world.creatures.get(monster).unwrap().position();
    assert!(
        new_pos.x > mpos.x,
        "monster should step toward player (was {mpos:?}, now {new_pos:?})"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .follow_target
            .is_some(),
        "monster should retain follow target after stepping"
    );
}

#[test]
fn dist_monster_keeps_walk_queue_when_follow_target_moves() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(106, 100, 7);
    let ppos_moved = Position::new(105, 100, 7);
    for x in 100..=106 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    // C++ `TCreature::CreatureMoveStimulus` is CLOSE-chase + head `TDAttack` only
    // (`crmain.cc:920`). Dist idle arms must not wipe mid-batch Go/`walk_queue`.
    let config = dist_idle_monster_config(4);
    let monster = insert_monster_with_config(&mut world, "Rat", mpos, 200, config);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    world.monster_on_creature_appear_self(monster);
    if let Some(k) = world.creatures.get_mut(monster) {
        k.base_mut().next_wakeup = None;
    }
    world.monster_idle_stimulus(monster);
    assert_eq!(
        world.creatures.get(monster).unwrap().base().follow_target,
        Some(player),
        "monster should be chasing player before target moves"
    );
    let queue_before = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .walk_queue
        .clone();
    assert!(
        !queue_before.is_empty(),
        "chasing monster should have a follow path queued"
    );
    let todo_len_before = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .todo
        .queue
        .len();
    let wakeup_before = world.creatures.get(monster).unwrap().base().next_wakeup;

    if let Some(p) = world.creatures.player_mut(player) {
        p.base.position = ppos_moved;
    }
    world.map.unregister_creature_at(ppos, player);
    world.map.register_creature_at(ppos_moved, player);
    world.monster_dispatch_creature_move(player, ppos, ppos_moved);

    let base = world.creatures.get(monster).unwrap().base();
    assert_eq!(
        base.follow_target,
        Some(player),
        "follow target should remain after target moves one tile"
    );
    assert_eq!(
        base.walk_queue, queue_before,
        "dist kite must not clear/repath mid-batch walk_queue (crmain.cc:920 CLOSE-only)"
    );
    assert_eq!(
        base.todo.queue.len(),
        todo_len_before,
        "dist kite must not clear the in-flight todo batch"
    );
    assert_eq!(
        base.next_wakeup, wakeup_before,
        "dist kite must not clear next_wakeup mid-batch"
    );
}

#[test]
fn monster_acquires_target_when_player_walks_into_viewport() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let far = Position::new(112, 100, 7);
    let near = Position::new(110, 100, 7);
    for x in 100..=112 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let monster =
        insert_monster_with_config(&mut world, "Wolf", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", far));
    world.map.register_creature_at(far, player);

    if let Some(p) = world.creatures.player_mut(player) {
        p.base.position = near;
    }
    world.map.unregister_creature_at(far, player);
    world.map.register_creature_at(near, player);
    world.monster_dispatch_creature_move(player, far, near);

    // 772: target acquisition is deferred to the idle drain — `CreatureMoveStimulus`
    // calls `request_idle_stimulus`, not synchronous `searchTarget`. Drain the todo
    // queue to let the idle stimulus pick the target via `Strategy[]`.
    world.advance_beat(200);
    assert!(
        world.creatures.get(monster).unwrap().base().follow_target == Some(player),
        "monster should target player as soon as they enter viewport"
    );
}

#[test]
fn fleeing_monster_steps_away_from_player() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    for x in 99..=102 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let config = MonsterAiConfig {
        run_away_health: 50,
        ..Default::default()
    };
    let monster = insert_monster_with_config(&mut world, "Rat", mpos, 200, config);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.health = 30;
        m.opponent_ids.push(player);
        m.is_idle = false;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    // 772: flee is classified and enqueued by the idle drain.
    world.monster_idle_stimulus(monster);
    // Advance one beat to fire the queued Go — monster steps away from player.
    world.advance_beat(200);

    let new_pos = world.creatures.get(monster).unwrap().position();
    assert!(
        new_pos.x < mpos.x,
        "fleeing monster should step away from player on the east"
    );
}

#[test]
fn update_look_direction_broadcasts_turn() {
    let mut world = minimal_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let conn = ConnId(7);
    let player = insert_spectator_player(&mut world, conn, test_player("Hero", ppos));

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.attack_target = Some(player);
        m.base.direction = Direction::North;
    }
    let wire_id = creature_wire_id(monster, world.creatures.get(monster).unwrap());
    world
        .sessions
        .fully_sent
        .entry(conn)
        .or_default()
        .insert(wire_id);

    world.monster_update_look_direction(monster);

    let pending = world
        .sessions
        .outgoing
        .get(&conn)
        .cloned()
        .unwrap_or_default();
    assert!(
        pending.iter().any(|p| p.first() == Some(&0x6B)),
        "look-at-target should emit 0x6B turn packet"
    );
    assert_eq!(
        world.creatures.get(monster).unwrap().base().direction,
        Direction::East
    );
}

#[test]
fn monster_does_not_acquire_distant_player() {
    let mut world = minimal_world();
    let mpos = Position::new(100, 100, 8);
    let ppos = Position::new(130, 100, 8);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    world.monster_update_target_list(monster);

    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| matches!(k, CreatureKind::Monster(m) if m.opponent_ids.is_empty())),
        "player 30 tiles away must not enter opponent list"
    );
}

#[test]
fn monster_prunes_opponent_when_player_leaves_can_see_range() {
    let mut world = minimal_world();
    let mpos = Position::new(100, 100, 8);
    let near = Position::new(105, 100, 8);
    let far = Position::new(130, 100, 8);
    for p in [mpos, near, far] {
        ensure_walkable_tile(&mut world.map, p, TEST_SYNTHETIC_GROUND_WP);
    }

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", near));
    world.map.register_creature_at(near, player);
    world.monster_on_creature_appear_self(monster);
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| matches!(k, CreatureKind::Monster(m) if !m.opponent_ids.is_empty()))
    );

    // Player teleports out of monster viewport — C++ updateTargetList prunes via canSee.
    if let Some(p) = world.creatures.player_mut(player) {
        p.base.position = far;
    }
    world.map.unregister_creature_at(near, player);
    world.map.register_creature_at(far, player);

    world.monster_update_target_list(monster);

    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| matches!(k, CreatureKind::Monster(m) if m.opponent_ids.is_empty())),
        "opponent must be pruned when outside Creature::canSee range"
    );
}

#[test]
fn test_772_skips_walk_to_spawn_on_opponent_leave() {
    let mut world = beat_driven_test_world();
    let spawn = Position::new(100, 100, 7);
    let far = Position::new(120, 100, 7);
    for x in 100..=120 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let monster =
        insert_monster_with_config(&mut world, "Rat", far, 200, MonsterAiConfig::default());
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.spawn_position = spawn;
        m.is_idle = false;
    }
    let player = insert_player(&mut world, test_player("Hero", Position::new(121, 100, 7)));
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.opponent_ids.push(player);
    }

    world.monster_remove_creature_from_lists(monster, player);

    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| { matches!(k, CreatureKind::Monster(m) if !m.walking_to_spawn) }),
        "772 must not TFS walk-to-spawn when last opponent leaves"
    );
}

#[test]
fn idle_monster_does_not_random_walk() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);

    let monster =
        insert_monster_with_config(&mut world, "Rat", pos, 200, MonsterAiConfig::default());
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| matches!(k, CreatureKind::Monster(m) if m.is_idle))
    );

    let now = Instant::now();
    if let Some(k) = world.creatures.get_mut(monster) {
        k.base_mut().last_step = Some(now - Duration::from_secs(2));
    }
    // Phase 5: both eras schedule steps via the ToDoQueue — arm a wakeup and drain.
    world.schedule_creature_wakeup(monster, world.clock.server_ms);
    world.drain_todo_queue();

    assert_eq!(world.creatures.get(monster).unwrap().position(), pos);
}

#[test]
fn active_monster_random_roams_after_one_second() {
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

    let monster =
        insert_monster_with_config(&mut world, "Rat", pos, 200, MonsterAiConfig::default());
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
    }
    // A same-floor spectator within the 12-tile idle search radius (but outside the
    // 10-tile targeting box) prevents sleep so the monster falls through to roam.
    let _spectator = insert_spectator_player(
        &mut world,
        ConnId(3),
        test_player("Spectator", Position::new(111, 100, 7)),
    );

    // 772: roaming is handled by the idle drain, not `monster_next_walk_step`.
    world.monster_idle_stimulus(monster);
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().todo.has_go()),
        "active monster should enqueue a roam Go via idle stimulus"
    );
}

#[test]
fn ranged_monster_steps_away_when_adjacent() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    for x in 99..=102 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    // `dist_idle_monster_config` provides `is_hostile` + a ranged spell so the 772 idle
    // drain classifies the dist chase branch (plain config lacks a usable ranged attack).
    let config = dist_idle_monster_config(4);
    let monster = insert_monster_with_config(&mut world, "Rat", mpos, 200, config);
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    // 772: dist chase keeps distance via the idle drain, not `go_to_follow_creature`.
    world.monster_idle_stimulus(monster);

    let stepped_away = world
        .creatures
        .get(monster)
        .is_some_and(|k| k.base().walk_queue.iter().any(|&d| d == Direction::West));
    if stepped_away {
        return;
    }

    // Advance one beat to fire the queued Go.
    world.advance_beat(200);

    let final_pos = world.creatures.get(monster).unwrap().position();
    assert!(
        final_pos.x < mpos.x,
        "ranged monster should step west away from adjacent player (was {mpos:?}, now {final_pos:?})"
    );
}

// ---- B3 mechanics-profile knobs ----

/// B3.2 — `DistanceKeep::PerType` keeps the monster's XML `targetDistance`; `Fixed(n)` overrides.
#[test]
fn effective_target_distance_follows_profile() {
    use tfs_rust_common::ProtocolVersion;
    let mut world = minimal_world();

    // 1098 default: per-type passes through unchanged.
    assert_eq!(world.monster_effective_target_distance(1), 1);
    assert_eq!(world.monster_effective_target_distance(7), 7);

    // 772 default: per-type from monster file (no era-wide override).
    world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V772);
    assert_eq!(world.monster_effective_target_distance(1), 1);
    assert_eq!(world.monster_effective_target_distance(7), 7);
}

/// Weakest-target metric is current HP on both profiles (`pin_corpus_path_spawn_target`).
#[test]
fn weakest_opponent_metric_follows_profile() {
    use tfs_rust_common::ProtocolVersion;
    let mut world = minimal_world();

    // Player A: big max pool, badly wounded (low current).
    let a = insert_player(&mut world, test_player("Tank", Position::new(100, 100, 7)));
    if let Some(p) = world.creatures.player_mut(a) {
        p.base.max_health = 1000;
        p.base.health = 20;
    }
    // Player B: small max pool, full health (low max, higher current than A).
    let b = insert_player(
        &mut world,
        test_player("Squire", Position::new(101, 100, 7)),
    );
    if let Some(p) = world.creatures.player_mut(b) {
        p.base.max_health = 100;
        p.base.health = 100;
    }
    let candidates = [a, b];

    // Both profiles pin current HP (`pin_corpus_path_spawn_target`). A is weakest (20 < 100).
    assert_eq!(world.monster_weakest_opponent(&candidates), Some(a));

    world.mechanics = crate::formulas::Mechanics::for_version(ProtocolVersion::V772);
    assert_eq!(world.monster_weakest_opponent(&candidates), Some(a));
}

#[test]
fn test_772_melee_dance_only_cardinal() {
    let mut world = beat_driven_test_world();

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(2148));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(2148));

    // Make surrounding tiles walkable
    for dx in -1i32..=1i32 {
        for dy in -1i32..=1i32 {
            ensure_walkable_tile(
                &mut world.map,
                Position::new((100 + dx) as u16, (100 + dy) as u16, 7),
                ItemTypeId(2148),
            );
        }
    }

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    // Sample several times to verify all chosen step directions are cardinal (or None)
    let now = std::time::Instant::now();
    for _ in 0..100 {
        if let Some(dir) = world.monster_next_walk_step(monster, now) {
            assert!(
                matches!(
                    dir,
                    Direction::North | Direction::East | Direction::South | Direction::West
                ),
                "772 melee dance step must be cardinal, got {dir:?}"
            );
        }
    }
}

fn seed_dance_face(face: u32) -> u32 {
    use crate::sim_glibc_rand::GlibcRngState;
    for seed in 1..20_000u32 {
        let rng = GlibcRngState::seed(seed);
        if rng.rand_mod(5) == face {
            return seed;
        }
    }
    panic!("no glibc seed draws dance face {face}");
}

/// `crnonpl.cc:2834` — PANIC becomes ATTACKING after the melee roll, including a blocked
/// sidestep and the hold face. Dist dance does not promote.
#[test]
fn panic_promotes_at_melee_when_dance_step_fails() {
    let north_seed = seed_dance_face(2);
    let hold_seed = seed_dance_face(4);

    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, ppos, TEST_SYNTHETIC_GROUND_WP);
    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Panic;
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
        m.target_distance = 1;
    }
    world.seed_parity_rng(north_seed);
    assert!(
        !world.monster_idle_dance_step(monster),
        "blocked north sidestep must not queue a step"
    );
    let Some(CreatureKind::Monster(m)) = world.creatures.get(monster) else {
        panic!("expected monster")
    };
    assert_eq!(m.state, MonsterState::Attacking);
    assert!(m.base.walk_queue.is_empty());

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Panic;
        m.base.walk_queue.clear();
    }
    world.seed_parity_rng(hold_seed);
    world.monster_idle_dance_step(monster);
    let Some(CreatureKind::Monster(m)) = world.creatures.get(monster) else {
        panic!("expected monster")
    };
    assert_eq!(
        m.state,
        MonsterState::Attacking,
        "hold roll still promotes PANIC"
    );
    assert!(m.base.walk_queue.is_empty(), "hold queues no step");

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Panic;
        m.base.attack_target = None;
        m.base.walk_queue.clear();
    }
    world.seed_parity_rng(hold_seed);
    world.monster_idle_dance_step(monster);
    assert!(
        world.creatures.get(monster).is_some_and(|k| {
            matches!(
                k,
                CreatureKind::Monster(m) if m.state == MonsterState::Attacking
            )
        }),
        "melee promotion does not require attack_target == follow_target"
    );

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.state = MonsterState::Panic;
        m.base.attack_target = Some(player);
        m.base.follow_target = Some(player);
        m.target_distance = 4;
    }
    if let Some(p) = world.creatures.player_mut(player) {
        p.base.position = Position::new(104, 100, 7);
    }
    ensure_walkable_tile(
        &mut world.map,
        Position::new(104, 100, 7),
        TEST_SYNTHETIC_GROUND_WP,
    );
    world.seed_parity_rng(hold_seed);
    world.monster_idle_dance_step(monster);
    assert!(
        world.creatures.get(monster).is_some_and(|k| {
            matches!(k, CreatureKind::Monster(m) if m.state == MonsterState::Panic)
        }),
        "dist dance must not promote PANIC"
    );
}

#[test]
fn test_772_walk_queue_hysteresis() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    let ppos_moved = Position::new(104, 100, 7);
    for x in 100..=106 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    world.monster_on_creature_appear_self(monster);
    seed_idle_chase_queue_for_test(&mut world, monster);

    let queue_before = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .walk_queue
        .clone();
    assert!(!queue_before.is_empty());

    // Target moves 1 tile closer (105 -> 104)
    if let Some(p) = world.creatures.player_mut(player) {
        p.base.position = ppos_moved;
    }
    world.map.unregister_creature_at(ppos, player);
    world.map.register_creature_at(ppos_moved, player);
    world.monster_dispatch_creature_move(player, ppos, ppos_moved);

    let queue_after = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .walk_queue
        .clone();

    // Hysteresis: Walk queue should NOT clear/recompute because target is still within goal range
    assert_eq!(
        queue_before, queue_after,
        "772 walk queue should be retained due to hysteresis when target moves slightly"
    );
}

#[test]
fn test_772_target_move_empty_queue_defers_to_idle() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    let ppos_moved = Position::new(104, 100, 7);
    for x in 100..=106 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.follow_target = Some(player);
        m.base.has_follow_path = false;
        m.base.walk_queue.clear();
    }

    if let Some(p) = world.creatures.player_mut(player) {
        p.base.position = ppos_moved;
    }
    world.map.unregister_creature_at(ppos, player);
    world.map.register_creature_at(ppos_moved, player);
    world.monster_dispatch_creature_move(player, ppos, ppos_moved);

    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        !base.force_update_follow_path,
        "772 empty queue must not force_update on every target tile"
    );
    assert!(base.walk_queue.is_empty());

    let (needs, reason) = world.monster_idle_chase_needs_repath(monster);
    assert!(needs, "idle should still repath via idle_drain or off_band");
    assert!(matches!(reason, Some("idle_drain" | "off_band")));
}

#[test]
fn test_772_path_prefers_cardinal_on_open_terrain() {
    let mut world = beat_driven_test_world();

    let mpos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(150));
    for x in 90..=110 {
        for y in 90..=110 {
            ensure_walkable_tile(&mut world.map, Position::new(x, y, 7), ItemTypeId(150));
        }
    }

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", mpos));
    world.map.register_creature_at(mpos, player);

    for dx in -5..=5 {
        for dy in -5..=5 {
            let target_pos = Position::new((100 + dx) as u16, (100 + dy) as u16, 7);
            if target_pos == mpos {
                continue;
            }

            if let Some(p) = world.creatures.player_mut(player) {
                p.base.position = target_pos;
            }

            let fpp = world.monster_path_search_params(monster, player, false, 1, false, false);

            if let Some(steps) = world.get_creature_path_to_with_fpp(monster, target_pos, &fpp) {
                for step in steps {
                    assert!(
                        matches!(
                            step,
                            Direction::North | Direction::East | Direction::South | Direction::West
                        ),
                        "3× diagonal cost should prefer cardinals on open uniform terrain; \
                             path to ({}, {}) used {:?}",
                        100 + dx,
                        100 + dy,
                        step,
                    );
                }
            }
        }
    }
}

#[test]
fn test_772_allow_diagonal_true_stays_reverse_path_stack() {
    use tfs_rust_common::ProtocolVersion;

    let profile = MechanicsProfile::for_version(ProtocolVersion::V772);
    assert!(uses_reverse_terrain_path(
        profile.path_cost,
        profile.path_search
    ));

    let mut world = beat_driven_test_world();

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 105, 7);
    for x in 95..=110u16 {
        for y in 95..=110u16 {
            ensure_walkable_tile(
                &mut world.map,
                Position::new(x, y, 7),
                TEST_SYNTHETIC_GROUND_WP,
            );
        }
    }

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    let fpp = world.monster_path_search_params(monster, player, false, 1, false, false);
    assert!(
        fpp.allow_diagonal,
        "772 allows diagonal neighbors in 772 expansion"
    );

    let path = world
        .get_creature_path_to_with_fpp(monster, ppos, &fpp)
        .expect("reverse TShortway path");
    assert!(!path.is_empty());
    let steps = truncate_tshortway_go_queue(mpos, ppos, path, CHASE_PATH_MAX_STEPS, false);
    assert!(!steps.is_empty());
    for step in &steps {
        assert!(
            matches!(
                step,
                Direction::North | Direction::East | Direction::South | Direction::West
            ),
            "allow_diagonal=true on 772 must still use terrain×3 (cardinals on open grass), not TFS 10/25 bias: {step:?} in {steps:?}"
        );
    }
}

#[test]
fn test_772_diagonal_detour_when_cardinals_blocked() {
    use crate::tile::{Tile, TileBody, flags as tilestate};
    use tfs_rust_common::enums::ZoneType;

    let mut world = beat_driven_test_world();

    let mpos = Position::new(10, 10, 7);
    let ppos = Position::new(12, 12, 7);
    for x in 8..=14u16 {
        for y in 8..=14u16 {
            ensure_walkable_tile(&mut world.map, Position::new(x, y, 7), ItemTypeId(150));
        }
    }
    // Block all four cardinals around the monster — only diagonal exits remain.
    for (x, y) in [(10, 9), (10, 11), (9, 10), (11, 10)] {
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

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));
    world.map.register_creature_at(ppos, player);

    let fpp = world.monster_path_search_params(monster, player, false, 1, false, false);
    let path = world
        .get_creature_path_to_with_fpp(monster, ppos, &fpp)
        .expect("reverse TShortway must diagonal out when cardinals are blocked");
    assert!(
        path.iter().any(|d| {
            matches!(
                d,
                Direction::NorthEast
                    | Direction::NorthWest
                    | Direction::SouthEast
                    | Direction::SouthWest
            )
        }),
        "path must use a diagonal to leave the cardinal trap: {path:?}"
    );
}

/// P0-1 — empty `walk_queue` during chase must idle-repath, not arm step-duration poll.
#[test]
fn test_772_empty_queue_triggers_idle_repath() {
    let mut world = beat_driven_test_world();

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    for x in 100..=105u16 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(150));
    }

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
        m.base.walk_queue.clear();
        m.base.force_update_follow_path = true;
        m.base.last_step_server_ms = None;
    }

    let now = std::time::Instant::now();
    world.on_walk(monster, false, now, None);

    let base = world.creatures.get(monster).unwrap().base();
    let repathed = !base.walk_queue.is_empty();
    let immediate_wakeup = base
        .next_wakeup
        .is_some_and(|w| w <= world.clock.server_ms.saturating_add(1));
    assert!(
        repathed || immediate_wakeup,
        "empty chase queue must idle-repath immediately, not poll step delay; \
             walk_queue_len={} next_wakeup={:?}",
        base.walk_queue.len(),
        base.next_wakeup
    );
    if let Some(w) = base.next_wakeup {
        let delay = w.saturating_sub(world.clock.server_ms);
        assert!(
            delay <= 1 || repathed,
            "expected immediate wakeup (<=1 beat), got delay={delay}ms"
        );
    }
}

#[test]
fn test_772_flee_steps_away() {
    let mut world = beat_driven_test_world();

    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, Position::new(99, 100, 7), ItemTypeId(150));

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
    }

    let now = std::time::Instant::now();
    assert_eq!(
        world.monster_next_walk_step(monster, now),
        None,
        "772 getNextStep must not inline flee — idle drain owns it (X4)"
    );

    world.monster_idle_stimulus(monster);

    let stepped_west = world
        .creatures
        .get(monster)
        .is_some_and(|k| k.base().walk_queue.iter().any(|&d| d == Direction::West));
    assert!(
        stepped_west,
        "idle flee arm must queue West away from player East"
    );
}

#[test]
fn test_772_blocked_flee_stops() {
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
    let ppos = Position::new(102, 100, 7); // player east — flight omits pure East when ox < 0
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(150));
    block_tile(&mut world.map, Position::new(99, 100, 7));
    block_tile(&mut world.map, Position::new(100, 99, 7));
    block_tile(&mut world.map, Position::new(100, 101, 7));
    block_tile(&mut world.map, Position::new(101, 100, 7));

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
        m.run_away_health = 20; // fleeing
    }

    assert!(
        !world.monster_idle_flee_step(monster),
        "fixture must block SearchFlightField"
    );
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.walk_queue.clear();
    }

    // P4-1: flee failure falls through to roam; when roam also fails, queue stays empty.
    world.monster_idle_stimulus(monster);

    let walk_queue_empty = world
        .creatures
        .get(monster)
        .unwrap()
        .base()
        .walk_queue
        .is_empty();
    assert!(
        walk_queue_empty,
        "fully blocked flee+roam must not populate walk queue"
    );
}

#[test]
fn test_772_at_follow_goal_keep_distance_without_spell_range() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(104, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(150));

    let config = MonsterAiConfig {
        target_distance: 4,
        is_hostile: true,
        ..Default::default()
    };
    let monster = insert_monster_with_config(&mut world, "Rat", mpos, 200, config);
    let player = insert_player(&mut world, test_player("Hero", ppos));

    assert!(
        !world.monster_can_use_attack(monster, mpos, player),
        "test assumes no in-range attack spells for Rat at dist 4"
    );
    assert!(
        world.monster_at_follow_goal(monster, player, mpos, ppos, false, 4),
        "772 keep-distance at cheb==target_distance is at goal without canUseAttack"
    );
}

#[test]
fn test_772_full_path_search_off_band() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let at_band = Position::new(104, 100, 7);
    let off_band = Position::new(106, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, at_band, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, off_band, ItemTypeId(150));

    let config = MonsterAiConfig {
        target_distance: 4,
        ..Default::default()
    };
    let monster = insert_monster_with_config(&mut world, "Rat", mpos, 200, config);
    let player_at = insert_player(&mut world, test_player("HeroAt", at_band));
    let player_off = insert_player(&mut world, test_player("HeroOff", off_band));

    let fpp_at = world.monster_path_search_params(monster, player_at, false, 4, false, false);
    assert!(
        !fpp_at.full_path_search,
        "at keep band cheb==4 must use directional search box"
    );

    let fpp_off = world.monster_path_search_params(monster, player_off, false, 4, false, false);
    assert!(
        fpp_off.full_path_search,
        "off keep band cheb>4 must use full search box"
    );
}

#[test]
fn test_772_melee_adjacent_chase_step_budget() {
    use super::monster_idle_chase_step_budget;

    assert_eq!(
        monster_idle_chase_step_budget(true, false, 2, 1),
        (CHASE_PATH_MAX_STEPS, false)
    );
    assert_eq!(
        monster_idle_chase_step_budget(true, false, 3, 1),
        (CHASE_PATH_MAX_STEPS, false)
    );
    assert_eq!(
        monster_idle_chase_step_budget(false, true, 7, 4),
        (3, false)
    );
    assert_eq!(
        monster_idle_chase_step_budget(false, true, 6, 3),
        (3, false)
    );
    assert_eq!(
        monster_idle_chase_step_budget(false, true, 4, 4),
        (0, false),
        "exact dist band → MaxSteps 0 (C++ Distance−4)"
    );
    assert_eq!(
        monster_idle_chase_step_budget(false, false, 2, 4),
        (CHASE_PATH_MAX_STEPS, false)
    );
}

#[test]
fn test_772_idle_no_greedy_step_on_path_fail() {
    let mut world = beat_driven_test_world();
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(105, 100, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(150));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(150));

    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 200, MonsterAiConfig::default());
    let player = insert_player(&mut world, test_player("Hero", ppos));

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.opponent_ids.push(player);
        m.base.follow_target = Some(player);
        m.base.attack_target = Some(player);
    }

    let outcome =
        world.monster_idle_chase_repath(monster, Some("idle_drain"), CHASE_PATH_MAX_STEPS, false);
    assert_eq!(outcome, MonsterIdleChaseRepathOutcome::Noway);
    assert!(
        world
            .creatures
            .get(monster)
            .unwrap()
            .base()
            .walk_queue
            .is_empty(),
        "772 path fail must not fall back to greedy closer step"
    );
}

/// C++ `ObjectDistance` returns `INT_MAX` when Z-levels differ (`info.cc:313`),
/// so `TCombat::Attack` gets `Distance > 8` → `StopAttack` + `TARGETLOST`
/// (`crcombat.cc:574-578`). A monster must NOT deal damage to a player on a
/// different floor, even if `chebyshev` (x/y only) says they're adjacent.
#[test]
fn test_772_attack_blocked_across_z_levels() {
    use crate::creature::MonsterState;
    use crate::test_support::{
        beat_driven_test_world, ensure_walkable_tile, insert_monster, insert_player, test_player,
    };

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    // Monster on z=7, player on z=8 — same x/y (adjacent in chebyshev, different floor).
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 8);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(2148));
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(2148));

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    let mut player = test_player("Hero", ppos);
    player.base.health = 500;
    player.base.max_health = 500;
    let player = insert_player(&mut world, player);
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 15;
        m.melee_attack = 7;
        m.is_hostile = true;
        m.base.attack_target = Some(player);
        m.base.follow_target = Some(player);
        m.state = MonsterState::Attacking;
    }

    let hp_before = world.creatures.get(player).unwrap().base().health;
    world.monster_do_attacking(monster, 200);
    let hp_after = world.creatures.get(player).unwrap().base().health;

    assert_eq!(
        hp_before, hp_after,
        "monster must not deal damage to a player on a different Z-level \
             (C++ ObjectDistance returns INT_MAX for diff Z → Distance>8 → TARGETLOST)"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().attack_target.is_none()),
        "StopAttack(0) must clear AttackDest rather than DelayAttack(200)"
    );
}

/// PZ on either combatant → `StopAttack(0)` + `PROTECTIONZONE` (`crcombat.cc:595-598`).
#[test]
fn test_772_attack_clears_dest_in_protection_zone() {
    use crate::creature::MonsterState;
    use crate::test_support::{
        beat_driven_test_world, ensure_walkable_tile, insert_monster, insert_player, test_player,
    };
    use crate::tile::{Tile, TileBody};
    use tfs_rust_common::enums::ZoneType;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1000;
    let mpos = Position::new(100, 100, 7);
    let ppos = Position::new(101, 100, 7);
    world.map.insert_tile(
        mpos,
        Tile::Normal(TileBody {
            ground: Some(ItemTypeId(2148)),
            ground_item: None,
            stacks: None,
            flags: 0,
            zone: ZoneType::Protection,
        }),
    );
    ensure_walkable_tile(&mut world.map, ppos, ItemTypeId(2148));

    let monster = insert_monster(&mut world, "Rat", mpos, 200);
    let mut player = test_player("Hero", ppos);
    player.base.health = 500;
    player.base.max_health = 500;
    let player = insert_player(&mut world, player);
    world.map.register_creature_at(ppos, player);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.is_idle = false;
        m.melee_skill = 15;
        m.melee_attack = 7;
        m.is_hostile = true;
        m.base.attack_target = Some(player);
        m.base.follow_target = Some(player);
        m.state = MonsterState::Attacking;
    }

    let hp_before = world.creatures.get(player).unwrap().base().health;
    world.monster_do_attacking(monster, 200);
    assert_eq!(
        world.creatures.get(player).unwrap().base().health,
        hp_before,
        "PZ must block the swing"
    );
    assert!(
        world
            .creatures
            .get(monster)
            .is_some_and(|k| k.base().attack_target.is_none()),
        "PZ StopAttack(0) must drop AttackDest"
    );
}
