use std::sync::Arc;
use tfs_rust_common::ItemTypeId;

use crate::login_out::creature_wire_id;
use crate::test_world::support;
use tfs_rust_common::ConnId;
use tfs_rust_common::Position;
use tfs_rust_common::enums::Direction;

/// Regression: when a creature is pushed mid-walk, `on_walk` must step toward the
/// **absolute destination** (from `walk_destinations`), not the queued `Direction`.
/// The decompile's `Go(DestX, DestY, DestZ)` (`cract.cc:383-446`) moves to the exact
/// destination coordinates — it does not use a direction. After a kick, the queued
/// Direction and the absolute destination diverge. Without the recompute, the 0x6D
/// `new_pos` is wrong: the creature slides in the old direction from its kicked
/// position, landing on a different tile.
///
/// Scenario: monster at (101,100) walking East → destination (102,100). Kicked South
/// to (101,101). On the next `on_walk`, the decompile's `Go(102,100,7)` moves NE to
/// (102,100). The old Rust path stepped East from (101,101) → (102,101) — wrong tile,
/// wrong animation direction.
#[test]
fn pushed_mid_walk_steps_toward_absolute_destination_not_queued_dir() {
    let mut world = support::beat_driven_test_world();
    let start = Position::new(101, 100, 7);
    let dest = Position::new(102, 100, 7);
    let kicked = Position::new(101, 101, 7);
    // All three tiles + the wrong-tile (102,101) must be walkable.
    for &p in &[start, dest, kicked, Position::new(102, 101, 7)] {
        support::ensure_walkable_tile(&mut world.map, p, support::TEST_SYNTHETIC_GROUND_WP);
    }
    let monster = support::insert_monster(&mut world, "Rat", start, 200);

    // Queue an East step with absolute destination (102,100).
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.walk_queue.push_back(Direction::East);
        m.base.walk_destinations.push_back(dest);
        m.base.has_follow_path = true;
        m.base.earliest_walk_server_ms = 0;
        m.base.next_wakeup = Some(world.clock.server_ms + 1);
    }

    // Simulate a kick: relocate the monster South to (101,101).
    world.move_creature_on_map(monster, start, kicked);
    world.flush_pending_creature_step_events();

    // Trigger the walk — the adjacency check passes (Chebyshev((101,101),(102,100))=1).
    world.on_walk(monster, false, std::time::Instant::now(), None);

    // The decompile's `Go(102,100,7)` moves to the exact destination (102,100).
    // The old Rust path stepped East from (101,101) → (102,101) — wrong.
    assert_eq!(
        world.creatures.get(monster).map(|k| k.position()),
        Some(dest),
        "pushed creature must step toward absolute destination (102,100), \
             not the queued direction from the kicked position (102,101)"
    );
}

/// Regression counterpart: when the creature is kicked to exactly its intended
/// destination, the step is a no-op (the creature is already there). The decompile's
/// `Go` with Distance==0 calls `::Move` to the same position (a map no-op).
#[test]
fn pushed_to_exact_destination_skips_step() {
    let mut world = support::beat_driven_test_world();
    let start = Position::new(101, 100, 7);
    let dest = Position::new(102, 100, 7);
    support::ensure_walkable_tile(&mut world.map, start, support::TEST_SYNTHETIC_GROUND_WP);
    support::ensure_walkable_tile(&mut world.map, dest, support::TEST_SYNTHETIC_GROUND_WP);
    let monster = support::insert_monster(&mut world, "Rat", start, 200);

    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.walk_queue.push_back(Direction::East);
        m.base.walk_destinations.push_back(dest);
        m.base.has_follow_path = true;
        m.base.earliest_walk_server_ms = 0;
        m.base.next_wakeup = Some(world.clock.server_ms + 1);
    }

    // Kick the creature to exactly its destination.
    world.move_creature_on_map(monster, start, dest);
    world.flush_pending_creature_step_events();

    world.on_walk(monster, false, std::time::Instant::now(), None);

    // Creature stays at dest — no spurious move in the fallback direction.
    assert_eq!(
        world.creatures.get(monster).map(|k| k.position()),
        Some(dest),
        "creature kicked to its exact destination must not move further"
    );
    // walk_queue was popped; no remaining steps.
    let base = world.creatures.get(monster).unwrap().base();
    assert!(
        base.walk_queue.is_empty(),
        "walk_queue must be popped after same-destination skip"
    );
}

#[test]
fn monster_walk_step_broadcasts_spectator_move() {
    let mut world = support::minimal_world();
    let spectator_pos = Position::new(100, 100, 7);
    let monster_start = Position::new(100, 101, 7);
    let monster_end = Position::new(101, 101, 7);

    support::ensure_walkable_tile(&mut world.map, spectator_pos, ItemTypeId(2148));
    support::ensure_walkable_tile(&mut world.map, monster_start, ItemTypeId(2148));
    support::ensure_walkable_tile(&mut world.map, monster_end, ItemTypeId(2148));

    let conn = ConnId(42);
    support::insert_spectator_player(
        &mut world,
        conn,
        support::test_player("Spectator", spectator_pos),
    );
    let monster = support::insert_monster(&mut world, "Rat", monster_start, 200);
    let wire_id = creature_wire_id(monster, world.creatures.get(monster).unwrap());
    world
        .sessions
        .fully_sent
        .entry(conn)
        .or_default()
        .insert(wire_id);
    world.note_creature_on_client(conn, wire_id);

    world.creature_queue_walk_step(monster, Direction::East);

    // Phase 5: both eras schedule steps via the ToDoQueue (`schedule_creature_wakeup`).
    // Advance the logical clock + drain to fire the armed wakeup.
    for _ in 0..32 {
        if world.creatures.get(monster).map(|k| k.position()) == Some(monster_end) {
            break;
        }
        world.clock.server_ms = world.clock.server_ms.saturating_add(200);
        world.drain_todo_queue();
    }

    assert_eq!(
        world.creatures.get(monster).map(|k| k.position()),
        Some(monster_end),
        "monster should have stepped east"
    );

    let packets = world
        .sessions
        .outgoing
        .get(&conn)
        .cloned()
        .unwrap_or_default();
    assert!(
        packets.iter().any(|p| !p.is_empty() && p[0] == 0x6D),
        "spectator should receive 0x6D move packet"
    );
}

/// Same stack index shares one `0x6D` allocation. A hidden body above the mover
/// still gets its own stack byte on that body's client.
#[test]
fn same_stack_spectators_share_one_move_packet() {
    let mut world = support::minimal_world();
    let origin = Position::new(100, 101, 7);
    let dest = Position::new(101, 101, 7);
    let viewer_pos = Position::new(100, 100, 7);
    for pos in [origin, dest, viewer_pos] {
        support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(2148));
    }

    let conn_a = ConnId(1);
    let conn_b = ConnId(2);
    let conn_ghost = ConnId(3);
    support::insert_spectator_player(
        &mut world,
        conn_a,
        support::test_player("ViewerA", viewer_pos),
    );
    support::insert_spectator_player(
        &mut world,
        conn_b,
        support::test_player("ViewerB", viewer_pos),
    );
    // The ghost was there first, so only its own client counts it before the rat.
    let mut ghost = support::test_player("Ghost", origin);
    ghost.ghost_mode = true;
    support::insert_spectator_player(&mut world, conn_ghost, ghost);
    let monster = support::insert_monster(&mut world, "Rat", origin, 200);
    let wire_id = creature_wire_id(monster, world.creatures.get(monster).unwrap());
    for conn in [conn_a, conn_b, conn_ghost] {
        world.note_creature_on_client(conn, wire_id);
    }

    let snap = super::capture_creature_stack_snapshot(&world, origin);
    world.broadcast_spectator_move(monster, origin, dest, &snap);

    let packet = |conn: ConnId| {
        world
            .sessions
            .outgoing
            .get(&conn)
            .and_then(|pkts| pkts.iter().find(|p| p.first() == Some(&0x6D)))
            .cloned()
            .expect("spectator 0x6D")
    };
    let pkt_a = packet(conn_a);
    let pkt_b = packet(conn_b);
    let pkt_ghost = packet(conn_ghost);
    assert!(
        Arc::ptr_eq(&pkt_a, &pkt_b),
        "viewers with the same stack index must share one 0x6D"
    );
    assert!(
        !Arc::ptr_eq(&pkt_a, &pkt_ghost),
        "the hidden body's own client uses a different stack byte"
    );
    assert_ne!(pkt_a.as_ref(), pkt_ghost.as_ref());

    let conn_cap = world.scratch.conn_ids.capacity();
    assert!(
        conn_cap > 0,
        "move broadcast must retain the connection buffer"
    );
    world.sessions.outgoing.clear();
    world.broadcast_spectator_move(monster, origin, dest, &snap);
    assert_eq!(world.scratch.conn_ids.capacity(), conn_cap);
}

/// Both-visible spectator move must always use 0x6D (never 0x6C+0x6A), matching
/// C++ `sendMoveCreature` spectator branch (`protocolgame.cpp:1830-1849`). The
/// previous `!fully_sent` branch sent remove+appear, recreating the creature
/// sprite and making name/HP bars blink on every step.
#[test]
fn spectator_move_both_visible_always_uses_0x6d() {
    let mut world = support::minimal_world();
    let spectator_pos = Position::new(100, 100, 7);
    let monster_start = Position::new(100, 101, 7);
    let monster_end = Position::new(101, 101, 7);

    support::ensure_walkable_tile(&mut world.map, spectator_pos, ItemTypeId(2148));
    support::ensure_walkable_tile(&mut world.map, monster_start, ItemTypeId(2148));
    support::ensure_walkable_tile(&mut world.map, monster_end, ItemTypeId(2148));

    let conn = ConnId(43);
    support::insert_spectator_player(
        &mut world,
        conn,
        support::test_player("Spectator2", spectator_pos),
    );
    let monster = support::insert_monster(&mut world, "Rat", monster_start, 200);
    // The client already has the sprite. A both-visible step is `0x6D`.
    // `fully_sent` is not the gate — that blinked the name bar. The drawn set is.
    let wire_id = creature_wire_id(monster, world.creatures.get(monster).unwrap());
    world.note_creature_on_client(conn, wire_id);

    world.creature_queue_walk_step(monster, Direction::East);
    for _ in 0..32 {
        if world.creatures.get(monster).map(|k| k.position()) == Some(monster_end) {
            break;
        }
        world.clock.server_ms = world.clock.server_ms.saturating_add(200);
        world.drain_todo_queue();
    }

    let packets = world
        .sessions
        .outgoing
        .get(&conn)
        .cloned()
        .unwrap_or_default();
    let opcodes: Vec<u8> = packets.iter().filter_map(|p| p.first().copied()).collect();
    // C++ always sends 0x6D for both-visible non-teleport moves — no 0x6A appear,
    // no 0x6C remove. A 0x6A would recreate the sprite and blink the HP bar/name.
    assert!(
        opcodes.contains(&0x6D),
        "expected 0x6D move for both-visible spectator, got {opcodes:?}"
    );
    assert!(
        !opcodes.contains(&0x6A),
        "0x6A appear must not be sent for both-visible move (causes blink), got {opcodes:?}"
    );
}

/// `sending.cc` `SendMoveCreature`: `OrigIndex >= 10` → not visible at origin, so the
/// real 772 client gets `SendAddField` (`0x6A`) at the destination, never `0xFFFF`.
/// OTClient keeps the `0x6D` `0xFFFF + id` form.
#[test]
fn spectator_move_from_deep_stack_772_is_appear_otclient_keeps_ffff() {
    let mut world = support::minimal_world();
    world.codec =
        tfs_rust_net::Codec::from_version(tfs_rust_common::ProtocolVersion::V772).expect("772");
    let viewer_pos = Position::new(100, 100, 7);
    let origin = Position::new(100, 101, 7);
    let dest = Position::new(101, 101, 7);
    for pos in [viewer_pos, origin, dest] {
        support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(2148));
    }
    let real_conn = ConnId(60);
    let otc_conn = ConnId(61);
    support::insert_spectator_player(
        &mut world,
        real_conn,
        support::test_player("Real", viewer_pos),
    );
    let mut otc = support::test_player("Otc", viewer_pos);
    otc.otclient_v8 = 1;
    support::insert_spectator_player(&mut world, otc_conn, otc);

    let monster = support::insert_monster(&mut world, "Rat", origin, 200);
    let others: Vec<_> = (0..10)
        .map(|_| support::insert_monster(&mut world, "Rat", origin, 200))
        .collect();
    // Put the mover below ten other creatures: stack index >= 10.
    if let Some(tile) = world.map.get_tile_mut(origin) {
        let creatures = tile.body_mut().creatures_mut();
        creatures.retain(|c| *c != monster);
        creatures.insert(0, monster);
    }
    for cid in others.iter().copied().chain([monster]) {
        let wire = creature_wire_id(cid, world.creatures.get(cid).unwrap());
        for conn in [real_conn, otc_conn] {
            world.note_creature_on_client(conn, wire);
        }
    }
    let wire_id = creature_wire_id(monster, world.creatures.get(monster).unwrap());

    let snap = super::capture_creature_stack_snapshot(&world, origin);
    world.move_creature_on_map(monster, origin, dest);
    world.broadcast_spectator_move(monster, origin, dest, &snap);

    let pkts = |conn: ConnId| {
        world
            .sessions
            .outgoing
            .get(&conn)
            .cloned()
            .unwrap_or_default()
    };
    let real = pkts(real_conn);
    assert!(
        real.iter().any(|p| p.first() == Some(&0x6A)),
        "772 client must get 0x6A at destination: {real:?}"
    );
    assert!(
        !real.iter().any(|p| p.first() == Some(&0x6D)),
        "772 client must not get 0x6D (0xFFFF form)"
    );
    let mut ffff = vec![0x6D, 0xFF, 0xFF];
    ffff.extend_from_slice(&wire_id.to_le_bytes());
    assert!(
        pkts(otc_conn).iter().any(|p| p.starts_with(&ffff)),
        "OTClient keeps 0x6D 0xFFFF + id: {:?}",
        pkts(otc_conn)
    );
}

/// Map shift can drop a sprite without `0x6C`. The next step must be `0x6A`,
/// not `0x6D` onto the empty tile (`Communication.cpp` bug0000017).
#[test]
fn spectator_move_without_client_body_is_appear() {
    let mut world = support::minimal_world();
    let spectator_pos = Position::new(100, 100, 7);
    let monster_start = Position::new(100, 101, 7);
    let monster_end = Position::new(101, 101, 7);
    for pos in [spectator_pos, monster_start, monster_end] {
        support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(2148));
    }
    let conn = ConnId(45);
    support::insert_spectator_player(
        &mut world,
        conn,
        support::test_player("Spectator3", spectator_pos),
    );
    let monster = support::insert_monster(&mut world, "Rat", monster_start, 200);
    let snap = super::capture_creature_stack_snapshot(&world, monster_start);
    // Production moves the body before the spectator packet (`move_creature_on_map`).
    world.move_creature_on_map(monster, monster_start, monster_end);
    world.broadcast_spectator_move(monster, monster_start, monster_end, &snap);
    let opcodes: Vec<u8> = world
        .sessions
        .outgoing
        .get(&conn)
        .map_or_default(|pkts| pkts.iter().filter_map(|p| p.first().copied()).collect());
    assert!(
        opcodes.contains(&0x6A),
        "missing body must be placed, got {opcodes:?}"
    );
    assert!(
        !opcodes.contains(&0x6D),
        "0x6D onto an empty tile asserts bug0000017, got {opcodes:?}"
    );
}

/// `level_2_bridge.lua` `doRelocate` during StepIn must not 0x6D spectators
/// from the bridge tile — they still have the walker on the walk origin
/// (stock 772 `bug0000017` / `Communication.cpp:1879`).
#[test]
fn spectator_stepin_relocate_skips_0x6d_from_land_tile() {
    use crate::login_out::creature_wire_id;
    use crate::walk::internal_teleport_player;

    let mut world = support::beat_driven_test_world();
    let walk_from = Position::new(100, 101, 6);
    let bridge = Position::new(100, 100, 6);
    let dest = Position::new(99, 101, 7);
    let spectator_pos = Position::new(99, 102, 6);
    for pos in [walk_from, bridge, dest, spectator_pos] {
        support::ensure_walkable_tile(&mut world.map, pos, support::TEST_SYNTHETIC_GROUND_WP);
    }

    let walker_conn = ConnId(50);
    let spec_conn = ConnId(51);
    let walker = support::insert_spectator_player(
        &mut world,
        walker_conn,
        support::test_player("Walker", walk_from),
    );
    let _spec = support::insert_spectator_player(
        &mut world,
        spec_conn,
        support::test_player("Spec", spectator_pos),
    );
    let wire_id = creature_wire_id(walker, world.creatures.get(walker).unwrap());
    world
        .sessions
        .fully_sent
        .entry(spec_conn)
        .or_default()
        .insert(wire_id);
    world.note_creature_on_client(spec_conn, wire_id);

    let old_snap = super::capture_creature_stack_snapshot(&world, walk_from);
    world.sessions.outgoing.clear();

    world.move_creature_on_map(walker, walk_from, bridge);
    let prev = world.flushing_step_creature.replace(walker);
    let ret = internal_teleport_player(&mut world, walker_conn, walker, dest, true);
    world.flushing_step_creature = prev;
    assert_eq!(ret, Ok(()));
    world.flush_pending_creature_step_events();

    let live = world.creatures.get(walker).map(|k| k.position()).unwrap();
    assert_eq!(live, dest);
    world.broadcast_spectator_move(walker, walk_from, live, &old_snap);

    let packets = world
        .sessions
        .outgoing
        .get(&spec_conn)
        .cloned()
        .unwrap_or_default();
    let mut saw_origin_move = false;
    for p in &packets {
        if p.first() != Some(&0x6D) || p.len() < 12 {
            continue;
        }
        if p[1] == 0xFF && p[2] == 0xFF {
            continue;
        }
        let ox = u16::from_le_bytes([p[1], p[2]]);
        let oy = u16::from_le_bytes([p[3], p[4]]);
        let oz = p[5];
        assert!(
            !(ox == bridge.x && oy == bridge.y && oz == bridge.z),
            "spectator 0x6D must not start on the land tile {bridge:?} (client still has walker at {walk_from:?}): {p:?}"
        );
        if ox == walk_from.x && oy == walk_from.y && oz == walk_from.z {
            saw_origin_move = true;
        }
    }
    assert!(
        saw_origin_move || packets.iter().any(|p| p.first() == Some(&0x6C)),
        "spectator must get origin→live move or remove, got {:?}",
        packets
            .iter()
            .filter_map(|p| p.first().copied())
            .collect::<Vec<_>>()
    );
}

/// Decompile `SendDeleteField` does not FREE the known-creature slot (`sending.cc` ~637).
/// Re-enter is `SendAddField` → `SendMapObject` UPTODATE (`0x63`), not a second `0x61`.
/// A second `0x61` while the 772 client still has the id drops name/HP and targeting.
#[test]
fn spectator_reenter_viewport_772_sends_0x63_not_second_0x61() {
    let mut world = support::beat_driven_test_world();
    let spectator_pos = Position::new(100, 100, 7);
    let monster_pos = Position::new(101, 100, 7);
    support::ensure_walkable_tile(
        &mut world.map,
        spectator_pos,
        support::TEST_SYNTHETIC_GROUND_WP,
    );
    support::ensure_walkable_tile(
        &mut world.map,
        monster_pos,
        support::TEST_SYNTHETIC_GROUND_WP,
    );

    let conn = ConnId(44);
    let viewer = support::insert_spectator_player(
        &mut world,
        conn,
        support::test_player("SpecReenter", spectator_pos),
    );
    let monster = support::insert_monster(&mut world, "Rat", monster_pos, 200);
    let wire_id = creature_wire_id(monster, world.creatures.get(monster).unwrap());

    assert!(world.send_creature_appear_to_conn(conn, viewer, monster, monster_pos));
    let first = world
        .sessions
        .outgoing
        .get(&conn)
        .and_then(|ps| ps.iter().find(|p| p.first() == Some(&0x6A)).cloned())
        .expect("first 0x6A");
    assert_eq!(first[6], 0x61, "first sighting is FREE / 0x61");

    world.sessions.outgoing.clear();
    world.send_creature_remove_to_conn(conn, monster, monster_pos, 1);
    assert!(
        world
            .sessions
            .known_creatures
            .get(&conn)
            .is_some_and(|s| s.contains(wire_id)),
        "0x6C must not FREE the known-creature slot"
    );

    world.sessions.outgoing.clear();
    assert!(world.send_creature_appear_to_conn(conn, viewer, monster, monster_pos));
    let reenter = world
        .sessions
        .outgoing
        .get(&conn)
        .and_then(|ps| ps.iter().find(|p| p.first() == Some(&0x6A)).cloned())
        .expect("re-enter 0x6A");
    assert_eq!(
        reenter[6], 0x63,
        "re-enter UPTODATE is 0x63, not a second 0x61 (got {:#04x})",
        reenter[6]
    );
}

/// Wire ids must be auto-incrementing and never reused (C++ `Monster::setID`,
/// `monster.h:43-46`). When a monster dies and a new monster spawns at the same
/// SlotMap slot, they must have different wire ids — otherwise the client caches
/// the dead creature's outfit under the shared id and shows a stale sprite
/// (the "dragon skeleton" bug: dead dragon → respawned skeleton at same slot →
/// client shows dragon sprite with no name/HP).
#[test]
fn monster_wire_ids_never_reuse_after_slot_recycle() {
    use crate::login_out::creature_wire_id;
    let mut world = support::minimal_world();
    let pos = Position::new(100, 100, 7);
    support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(2148));

    let dragon = support::insert_monster(&mut world, "Dragon", pos, 200);
    let dragon_wire = creature_wire_id(dragon, world.creatures.get(dragon).unwrap());
    assert!(
        dragon_wire >= 0x4000_0000,
        "monster wire id must start at 0x40000000 (C++ monsterAutoID), got {dragon_wire:#x}"
    );

    // Kill the dragon — frees the SlotMap slot for reuse.
    world.remove_creature(dragon);

    // Spawn a skeleton — may reuse the same SlotMap slot.
    let skeleton = support::insert_monster(&mut world, "Skeleton", pos, 200);
    let skeleton_wire = creature_wire_id(skeleton, world.creatures.get(skeleton).unwrap());

    assert_ne!(
        dragon_wire, skeleton_wire,
        "wire ids must not collide when SlotMap slots are recycled"
    );
    assert!(
        skeleton_wire >= 0x4000_0000,
        "skeleton wire id must also be in monster range, got {skeleton_wire:#x}"
    );
}

/// 772 beat loop: walk arms ToDoQueue + `next_wakeup`, not Tokio timers.
#[test]
fn beat_driven_walk_schedules_todo_queue_not_tokio() {
    let mut world = support::beat_driven_world();
    world.clock.server_ms = 0;
    let pos = Position::new(100, 100, 7);
    support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(2148));
    let cid = support::insert_monster(&mut world, "Rat", pos, 200);
    world.creature_queue_walk_step(cid, Direction::North);
    let entry = world.todo_queue.peek().expect("todo entry");
    assert_eq!(
        world.creatures.get(cid).unwrap().base().next_wakeup,
        Some(entry.execution_time)
    );
    assert!(
        world
            .creatures
            .get(cid)
            .unwrap()
            .base()
            .next_wakeup
            .is_some(),
        "Phase 5: walk arms next_wakeup on the ToDoQueue (no Tokio timers)"
    );
}

/// Stale heap entries are skipped when `next_wakeup` was cleared.
#[test]
fn beat_driven_stale_todo_entry_is_skipped() {
    let mut world = support::beat_driven_world();
    let pos = Position::new(100, 100, 7);
    support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(2148));
    let cid = support::insert_monster(&mut world, "Rat", pos, 200);
    world.todo_queue.insert(200, cid);
    world.stop_event_walk(cid);
    world.advance_beat(200);
    assert!(world.todo_queue.is_empty());
    assert_eq!(world.creatures.get(cid).unwrap().position(), pos);
}

/// N2 / F1 regression: a hard-blocked monster (only path step lands on a missing tile) must
/// full-clear the ToDo queue and re-arm `IdleStimulus` on the next beat via `ToDoYield`
/// (`cract.cc:870-889`). Asserts the post-RC1 architecture: no think-sweep safety net, so the
/// `IdleStimulus` re-arm is the sole guardian of chase continuity.
///
/// Drives `on_walk` directly (the function that owns the Err arm) so the assertion observes the
/// Err-arm + `request_idle_stimulus` contract in isolation — the full `process_creature_todo`
/// drain would then consume the yield `Wait(0)` in `finish_creature_todo_execute`'s recursive
/// `run_monster_todo_execute` and run `idle_stimulus`, masking the F1 contract.
#[test]
fn hard_block_reruns_idle_next_beat() {
    use crate::creature::todo::CreatureAction;

    let mut world = support::beat_driven_world();
    world.clock.server_ms = 100;

    let pos = Position::new(100, 100, 7);
    // Destination tile (100, 99, 7) is intentionally NOT created → `internal_move_creature_step`
    // returns `Err(NotPossible)` (`walk/mod.rs` ~1588-1590) → hard-block Err arm.
    support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(2148));
    let cid = support::insert_monster(&mut world, "Rat", pos, 200);

    // Mirror the state `execute_creature_todo_action` leaves for `on_walk`: the chase `Go` is
    // still queued (Err arm clears it), `locked` is set, a North step is queued, and
    // `next_wakeup` was already taken by `process_creature_todo`'s entry.
    {
        let m = world.creatures.get_mut(cid).unwrap();
        let base = m.base_mut();
        base.todo.queue.push_back(CreatureAction::Go);
        base.todo.locked = true;
        base.walk_queue.push_back(Direction::North);
        base.next_wakeup = None; // taken at `process_creature_todo` entry
        base.last_step_server_ms = None; // → `get_walk_delay_logical` returns 0 → step runs now
    }

    world.on_walk(cid, false, std::time::Instant::now(), None);

    let base = world.creatures.get(cid).unwrap().base();
    // Chase Go cleared; a yield `Wait(0)` is the only queued entry.
    assert!(
        !base
            .todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Go)),
        "hard-block Err arm must clear the chase Go (ToDoClear cract.cc:871)"
    );
    assert!(
        base.todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Wait { deadline_ms } if *deadline_ms == 100)),
        "creature_todo_yield must enqueue ToDoWait(0) at absolute deadline=server_ms (cract.cc:1001)"
    );
    // ToDoClear unlocks, then ToDoWait+ToDoStart re-locks the yield batch (`cract.cc:1012`).
    assert!(
        base.todo.locked,
        "ToDoStart after yield must set LockToDo for the Wait batch"
    );
    // IdleStimulus re-armed for the next beat.
    assert_eq!(
        base.next_wakeup,
        Some(world.clock.server_ms + 1),
        "hard-blocked monster must re-run IdleStimulus at server_ms + 1 (ToDoStart clamps Delay<1 to 1)"
    );
    // The blocked North step was consumed (popped before the failed move).
    assert!(
        base.walk_queue.is_empty(),
        "blocked step direction must be popped"
    );
}

/// N2 / F1 regression (player analogue): a blocked player walk with no attack target stops
/// cleanly — ToDo queue cleared, no walk re-arm. Phase 1.3 widened the Err arm to all
/// todo-execute creatures (`crplayer.cc:388-405`); this test pins the player seam.
#[test]
fn hard_block_player_stops_cleanly() {
    use crate::creature::todo::CreatureAction;

    let mut world = support::beat_driven_world();
    world.clock.server_ms = 100;

    let pos = Position::new(100, 100, 7);
    // Destination tile (100, 99, 7) is intentionally missing → Err(NotPossible).
    support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(2148));
    let cid = support::insert_player(&mut world, support::test_player("Hero", pos));

    {
        let p = world.creatures.get_mut(cid).unwrap();
        let base = p.base_mut();
        base.todo.queue.push_back(CreatureAction::Go);
        base.todo.locked = true;
        base.walk_queue.push_back(Direction::North);
        base.next_wakeup = None;
        base.last_step_server_ms = None;
    }

    world.on_walk(cid, false, std::time::Instant::now(), None);

    let p = world.creatures.get(cid).unwrap();
    let base = p.base();
    assert!(
        !base
            .todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Go)),
        "blocked player walk must clear the Go (ToDoClear cract.cc:871)"
    );
    assert!(
        base.todo
            .queue
            .iter()
            .any(|a| matches!(a, CreatureAction::Wait { deadline_ms } if *deadline_ms == 100)),
        "player Err arm must yield ToDoWait(0) at absolute deadline=server_ms (cract.cc:1001)"
    );
    // ToDoClear unlocks, then ToDoWait+ToDoStart re-locks the yield batch (`cract.cc:1012`).
    assert!(
        base.todo.locked,
        "ToDoStart after yield must set LockToDo for the Wait batch"
    );
    // Player stops: no walk direction remains, no walk_action re-arm.
    assert!(
        base.walk_queue.is_empty(),
        "blocked player step must be popped"
    );
    if let crate::creature::CreatureKind::Player(pl) = world.creatures.get(cid).unwrap() {
        assert!(
            pl.walk_action.is_none(),
            "blocked player with no attack target must not re-arm a walk"
        );
    }
    // Yield armed for the next beat (IdleStimulus re-arm seam).
    assert_eq!(
        base.next_wakeup,
        Some(world.clock.server_ms + 1),
        "player Err arm must re-arm IdleStimulus at server_ms + 1"
    );
}

/// Two monsters share a field and the older one leaves. The 8.60 client keeps the older in front
/// (`0x4e2d60`), 7.72 and 8.0 the newer (`0x4ce0f0`): the `0x6D` must name the one that walks, and
/// the field's description must have both in that order.
#[test]
fn a_shared_field_counts_its_creatures_as_the_client_does() {
    use tfs_rust_common::ProtocolVersion;
    for (version, older_stack) in [
        (ProtocolVersion::V772, 2),
        (ProtocolVersion::V800, 2),
        (ProtocolVersion::V860, 1),
    ] {
        let mut world = support::minimal_world();
        world.codec = tfs_rust_net::Codec::from_version(version).expect("version");
        let viewer_pos = Position::new(100, 100, 7);
        let origin = Position::new(100, 101, 7);
        let dest = Position::new(101, 101, 7);
        for pos in [viewer_pos, origin, dest] {
            support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(2148));
        }
        let conn = ConnId(62);
        let viewer = support::insert_spectator_player(
            &mut world,
            conn,
            support::test_player("Viewer", viewer_pos),
        );
        let older = support::insert_monster(&mut world, "Rat", origin, 200);
        let newer = support::insert_monster(&mut world, "Rat", origin, 200);
        let wires =
            [older, newer].map(|cid| creature_wire_id(cid, world.creatures.get(cid).unwrap()));

        let ctx = crate::login_out::MapDescribeCtx::from_world(&world, viewer, viewer_pos)
            .expect("viewer");
        let mut known = tfs_rust_net::creature_known::KnownCreatureTable::default();
        let map = crate::map_point::encode_fullscreen(&world, &ctx, &mut known, false);
        let [older_at, newer_at] = wires.map(|wire| {
            map.windows(4)
                .position(|bytes| bytes == wire.to_le_bytes())
                .expect("both are described")
        });
        assert_eq!(older_at < newer_at, older_stack == 1, "{version:?}: order");

        for wire in wires {
            world.note_creature_on_client(conn, wire);
        }
        let snap = super::capture_creature_stack_snapshot(&world, origin);
        world.move_creature_on_map(older, origin, dest);
        world.sessions.outgoing.clear();
        world.broadcast_spectator_move(older, origin, dest, &snap);
        let packets = world
            .sessions
            .outgoing
            .get(&conn)
            .cloned()
            .unwrap_or_default();
        let step = packets
            .iter()
            .find(|p| p.first() == Some(&0x6D))
            .expect("a step");
        assert_eq!(step[6], older_stack, "{version:?}: the one that walks");

        // One that comes back is the newest now, so 8.60 is told to put it behind the other.
        let back = support::insert_monster(&mut world, "Rat", origin, 200);
        world.sessions.outgoing.clear();
        assert!(world.send_creature_appear_to_conn(conn, viewer, back, origin));
        if version == ProtocolVersion::V860 {
            let packets = world
                .sessions
                .outgoing
                .get(&conn)
                .cloned()
                .unwrap_or_default();
            assert_eq!((packets[0][0], packets[0][6]), (0x6A, 2));
        }
    }
}
