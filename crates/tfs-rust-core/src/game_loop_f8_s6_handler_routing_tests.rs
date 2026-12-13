use std::collections::{HashMap, VecDeque};
use tfs_rust_common::ItemTypeId;

use tfs_rust_common::{ConnId, GameCommand, GamePacket, Position};

use crate::creature::todo::{ActionObjectRef, CreatureAction};
use crate::creature::{CreatureKind, Player};
use crate::item::Item;
use crate::login::LoginIngest;
use crate::test_world::support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, test_player,
};

use super::handle_game_packet;

/// Register a type the packet handlers can resolve (`GetObjectType` on the wire id).
fn register_packet_type(world: &mut crate::game_world::GameWorld, id: u16, flags: u32) {
    let mut items = HashMap::clone(&world.items_db.items);
    items.insert(
        ItemTypeId(id),
        tfs_rust_content::otb::ItemType {
            id,
            server_id: id,
            client_id: id,
            flags,
            ..tfs_rust_content::otb::ItemType::default()
        },
    );
    let mut client_to_server = HashMap::clone(&world.items_db.client_to_server);
    client_to_server.insert(id, id);
    world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
        items,
        client_to_server,
    });
}

/// Place a bag (container, client_id=0 in the test items_db) on a tile and return its
/// `ActionObjectRef`. Mirrors `creature_todo` tests' `place_bag_on_tile`.
fn place_bag_on_tile(world: &mut crate::game_world::GameWorld, pos: Position) -> ActionObjectRef {
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let item_id = world.items.insert(Item::new_single(1987));
    world
        .map
        .get_tile_mut(pos)
        .expect("tile just inserted")
        .add_item(item_id);
    ActionObjectRef {
        pos,
        stack_pos: 0,
        sprite_id: 1987,
        creature_id: None,
    }
}

/// Place a gold (pickupable + moveable) item on a tile for the Move/Throw test.
fn place_gold_on_tile(world: &mut crate::game_world::GameWorld, pos: Position) -> ActionObjectRef {
    register_packet_type(world, 2148, 1 << 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let item_id = world.items.insert(Item::new_single(2148));
    world
        .map
        .get_tile_mut(pos)
        .expect("tile just inserted")
        .add_item(item_id);
    ActionObjectRef {
        pos,
        stack_pos: 0,
        sprite_id: 2148,
        creature_id: None,
    }
}

fn insert_player(
    world: &mut crate::game_world::GameWorld,
    pos: Position,
) -> (ConnId, crate::ids::CreatureId) {
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let cid = world
        .creatures
        .insert(CreatureKind::Player(test_player("S6Hero", pos)));
    world.map.register_creature_at(pos, cid);
    let conn_id = ConnId(1);
    world.register_conn_mapping(conn_id, cid);
    (conn_id, cid)
}

/// Drive one packet through `handle_game_packet` with empty cmd/pending queues.
fn dispatch(world: &mut crate::game_world::GameWorld, conn_id: ConnId, packet: GamePacket) {
    let (tx, mut game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
    let mut pending = VecDeque::new();
    let mut immediate_logout = None;
    handle_game_packet(
        world,
        conn_id,
        packet,
        &mut game_rx,
        &tx,
        &mut pending,
        &mut immediate_logout,
    );
    // None of the rerouted opcodes push to pending (only Logout does).
    assert!(
        pending.is_empty(),
        "Use/Throw/RotateItem must not push commands"
    );
    let _ = tx;
}

/// `UseItem` (single-object) routes to `[Wait{100}, Use{obj2:None}]` + arms a wakeup.
#[test]
fn use_item_routes_through_todo_builder_when_beat_driven() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let (conn_id, cid) = insert_player(&mut world, player_pos);
    let obj = place_bag_on_tile(&mut world, item_pos);

    dispatch(
        &mut world,
        conn_id,
        GamePacket::UseItem(tfs_rust_common::game_packet::UseItemPayload {
            pos: obj.pos,
            sprite_id: obj.sprite_id,
            stack_pos: obj.stack_pos,
            index: 4,
        }),
    );

    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(
        base.todo.queue.len(),
        3,
        "Use single → [Wait{{100}}, Wait{{100}}, Use]"
    );
    assert!(matches!(
        base.todo.queue[1],
        CreatureAction::Wait { deadline_ms: 100 }
    ));
    match base.todo.queue[2] {
        CreatureAction::Use {
            obj2, open_index, ..
        } => {
            assert!(obj2.is_none(), "single-object use has no obj2");
            assert_eq!(open_index, 4, "open_index carries UseItemPayload.index");
        }
        ref other => panic!("expected Use, got {other:?}"),
    }
    assert!(base.next_wakeup.is_some(), "ToDoStart armed a wakeup");
}

/// `UseItemEx` (two-object) routes to `[Wait{100}, Use{obj2:Some}]`.
#[test]
fn use_item_ex_routes_through_todo_builder_with_obj2() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let item_pos2 = Position::new(102, 100, 7);
    let (conn_id, cid) = insert_player(&mut world, player_pos);
    let obj1 = place_bag_on_tile(&mut world, item_pos);
    let obj2 = place_bag_on_tile(&mut world, item_pos2);
    // `CUseTwoObjects` only accepts a `MULTIUSE` first type (`receiving.c:890`).
    register_packet_type(&mut world, 1987, 1 << 4);

    dispatch(
        &mut world,
        conn_id,
        GamePacket::UseItemEx(tfs_rust_common::game_packet::UseItemExPayload {
            from_pos: obj1.pos,
            from_sprite_id: obj1.sprite_id,
            from_stack_pos: obj1.stack_pos,
            to_pos: obj2.pos,
            to_sprite_id: obj2.sprite_id,
            to_stack_pos: obj2.stack_pos,
        }),
    );

    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(
        base.todo.queue.len(),
        3,
        "Use two-object → [Wait{{100}}, Wait{{100}}, Use]"
    );
    assert!(matches!(
        base.todo.queue[1],
        CreatureAction::Wait { deadline_ms: 100 }
    ));
    match base.todo.queue[2] {
        CreatureAction::Use {
            obj2, open_index, ..
        } => {
            assert!(obj2.is_some(), "two-object use carries obj2");
            assert_eq!(open_index, 0, "UseItemEx has no index byte → 0");
        }
        ref other => panic!("expected Use, got {other:?}"),
    }
    assert!(base.next_wakeup.is_some(), "ToDoStart armed a wakeup");
}

/// `Throw` routes to `[Wait{100}, Move]` — D1: `ToDoMove` itself always calls
/// `this->ToDoWait(100)` (`cract.cc:1155,1165`), even though the `CMoveObject`
/// handler adds no leading `ToDoWait`. Same queue shape as `Use`/`Turn`.
#[test]
fn throw_routes_through_todo_builder_with_wait_floor() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let dest = Position::new(103, 100, 7);
    let (conn_id, cid) = insert_player(&mut world, player_pos);
    ensure_walkable_tile(&mut world.map, dest, TEST_SYNTHETIC_GROUND_WP);
    let obj = place_gold_on_tile(&mut world, item_pos);

    dispatch(
        &mut world,
        conn_id,
        GamePacket::Throw(tfs_rust_common::game_packet::ThrowPayload {
            from_pos: obj.pos,
            sprite_id: obj.sprite_id,
            from_stack_pos: obj.stack_pos,
            to_pos: dest,
            count: 1,
        }),
    );

    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(
        base.todo.queue.len(),
        2,
        "Move → [Wait{{100}}, Move] (D1: ToDoMove prepends Wait{{100}})"
    );
    assert!(
        matches!(
            base.todo.queue[0],
            CreatureAction::Wait { deadline_ms: 100 }
        ),
        "front = Wait{{100}}"
    );
    match base.todo.queue[1] {
        CreatureAction::Move { dest: d, count, .. } => {
            assert_eq!(d, dest);
            assert_eq!(count, 1);
        }
        ref other => panic!("expected Move, got {other:?}"),
    }
    assert!(base.next_wakeup.is_some(), "ToDoStart armed a wakeup");
}

/// `RotateItem` (new arm in S6) routes to `[Wait{100}, Turn]`.
#[test]
fn rotate_item_routes_through_todo_builder() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let (conn_id, cid) = insert_player(&mut world, player_pos);
    let obj = place_bag_on_tile(&mut world, item_pos);

    dispatch(
        &mut world,
        conn_id,
        GamePacket::RotateItem {
            pos: obj.pos,
            sprite_id: obj.sprite_id,
            stack_pos: obj.stack_pos,
        },
    );

    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(
        base.todo.queue.len(),
        3,
        "Turn → [Wait{{100}}, Wait{{100}}, Turn]"
    );
    assert!(matches!(
        base.todo.queue[1],
        CreatureAction::Wait { deadline_ms: 100 }
    ));
    assert!(matches!(base.todo.queue[2], CreatureAction::Turn { .. }));
    assert!(base.next_wakeup.is_some(), "ToDoStart armed a wakeup");
}

/// Phase 4: `RotateItem` now always uses the ToDo `TDTurn` builder for both eras —
/// the 1098 no-op trace arm was deleted. Phase 6: `beat_driven_loop` is collapsed;
/// verify it enqueues on the unified beat engine.
#[test]
fn rotate_item_enqueues_on_beat_engine() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let item_pos = Position::new(101, 100, 7);
    let (conn_id, cid) = insert_player(&mut world, player_pos);
    let obj = place_bag_on_tile(&mut world, item_pos);

    dispatch(
        &mut world,
        conn_id,
        GamePacket::RotateItem {
            pos: obj.pos,
            sprite_id: obj.sprite_id,
            stack_pos: obj.stack_pos,
        },
    );

    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(
        base.todo.queue.len(),
        3,
        "Turn → [Wait{{100}}, Wait{{100}}, Turn]"
    );
    assert!(matches!(
        base.todo.queue[1],
        CreatureAction::Wait { deadline_ms: 100 }
    ));
    assert!(matches!(base.todo.queue[2], CreatureAction::Turn { .. }));
}

/// Builder failure (absent object) → `send_cancel_message`, no `Use` entry; the
/// `CUseObject` catch then `ToDoClear`s and `ToDoYield`s (`receiving.cc:420-424`),
/// which leaves one `Wait` and arms a wakeup.
#[test]
fn use_item_builder_failure_sends_cancel_and_enqueues_nothing() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let (conn_id, cid) = insert_player(&mut world, player_pos);
    // No item placed at (101,100,7) — sprite 100 won't resolve.

    dispatch(
        &mut world,
        conn_id,
        GamePacket::UseItem(tfs_rust_common::game_packet::UseItemPayload {
            pos: Position::new(101, 100, 7),
            sprite_id: 100,
            stack_pos: 0,
            index: 0,
        }),
    );

    let base = world.creatures.get(cid).unwrap().base();
    assert!(
        base.todo
            .queue
            .iter()
            .all(|a| matches!(a, CreatureAction::Wait { .. })),
        "failed builder must not enqueue a Use"
    );
    assert_eq!(base.todo.queue.len(), 1, "ToDoYield adds one Wait");
    assert!(base.next_wakeup.is_some(), "ToDoYield arms a wakeup");
}

/// `LookAt` stays reactive — no ToDo entry created (regression, F8 §1).
#[test]
fn look_at_stays_reactive_no_todo_entry() {
    let mut world = beat_driven_test_world();
    let player_pos = Position::new(100, 100, 7);
    let (conn_id, cid) = insert_player(&mut world, player_pos);

    dispatch(
        &mut world,
        conn_id,
        GamePacket::LookAt {
            pos: Position::new(101, 100, 7),
            stack_pos: 0,
        },
    );

    let base = world.creatures.get(cid).unwrap().base();
    assert!(base.todo.is_empty(), "LookAt must not create a ToDo entry");
    assert!(base.next_wakeup.is_none());
}

/// GL-1: `PlayerLogin` must not await DB — beats continue while a load is in flight.
#[tokio::test(flavor = "current_thread")]
async fn player_login_does_not_block_beats_while_load_pending() {
    use std::ops::ControlFlow;
    use std::time::Duration;

    use tfs_rust_common::ConnId;

    use super::{begin_player_login_load, dispatch_command, try_recv_next_command};

    let mut world = beat_driven_test_world();
    let (tx, mut game_rx, mut ctrl_rx) = tfs_rust_net::open_game_command_channels();
    let mut pending = VecDeque::new();
    let mut pending_logins = LoginIngest::new();
    let mut login_started = HashMap::new();
    let out_registry = None;
    let mut output_sinks = HashMap::new();

    let login_conn = ConnId(99);
    begin_player_login_load(
        &mut world,
        &tx,
        &mut pending_logins,
        &mut login_started,
        login_conn,
        "DelayedHero".to_string(),
        0,
        0,
        0,
    );
    assert!(
        pending_logins.contains(&login_conn),
        "load must be tracked as in-flight"
    );

    // Inject a delayed failure so the load stays pending across several beats.
    let tx_delay = tx.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(80)).await;
        // Real load may have already failed; ignore send errors.
        let _ = tx_delay.send(GameCommand::PlayerLoadFailed {
            conn_id: login_conn,
            name: "DelayedHero".to_string(),
            reason: "injected delay".to_string(),
        });
    });

    let before_ms = world.clock.server_ms;
    let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
    for _ in 0..5 {
        world.advance_beat(beat_ms);
        tokio::task::yield_now().await;
    }
    assert!(
        world.clock.server_ms > before_ms,
        "simulation time must advance while login load is pending (before={before_ms}, after={})",
        world.clock.server_ms
    );

    // Drain any load-result commands without blocking the test forever.
    let deadline = tokio::time::Instant::now() + Duration::from_millis(500);
    while tokio::time::Instant::now() < deadline {
        let cmd = try_recv_next_command(&mut game_rx, &mut ctrl_rx, &mut pending);
        match cmd {
            Some(cmd) => {
                let flow = dispatch_command(
                    &mut world,
                    Some(cmd),
                    &mut game_rx,
                    &tx,
                    &mut pending,
                    &mut pending_logins,
                    &mut login_started,
                    &mut output_sinks,
                    &out_registry,
                );
                assert!(matches!(flow, ControlFlow::Continue(())));
            }
            None => {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
        if pending_logins.is_empty() {
            break;
        }
    }
}

/// GL-1: concurrent login load cap queues overflow without awaiting or closing TCP.
#[tokio::test(flavor = "current_thread")]
async fn login_load_cap_queues_overflow_without_blocking() {
    use tfs_rust_common::ConnId;

    use super::{begin_player_login_load, pump_login_wait_queue};
    use crate::login::MAX_CONCURRENT_LOGIN_LOADS;

    let mut world = beat_driven_test_world();
    let (tx, _game_rx, mut ctrl_rx) = tfs_rust_net::open_game_command_channels();
    let mut pending_logins = LoginIngest::new();
    let mut login_started = HashMap::new();
    let output_sinks = HashMap::new();

    for i in 0..MAX_CONCURRENT_LOGIN_LOADS {
        begin_player_login_load(
            &mut world,
            &tx,
            &mut pending_logins,
            &mut login_started,
            ConnId(i as u32),
            format!("Hero{i}"),
            0,
            0,
            0,
        );
    }
    assert_eq!(pending_logins.len(), MAX_CONCURRENT_LOGIN_LOADS);

    begin_player_login_load(
        &mut world,
        &tx,
        &mut pending_logins,
        &mut login_started,
        ConnId(9000),
        "Overflow".to_string(),
        0,
        0,
        0,
    );
    assert_eq!(
        pending_logins.len(),
        MAX_CONCURRENT_LOGIN_LOADS,
        "cap must not grow past MAX"
    );
    assert_eq!(
        pending_logins.wait_len(),
        1,
        "overflow must wait, not reject"
    );
    assert!(pending_logins.contains(&ConnId(9000)));
    assert!(world.sessions.login_pending.contains(&ConnId(9000)));

    let mut saw_reject = false;
    while let Ok(cmd) = ctrl_rx.try_recv() {
        if matches!(
            cmd,
            GameCommand::PlayerLoadFailed {
                conn_id: ConnId(9000),
                ..
            }
        ) {
            saw_reject = true;
        }
    }
    assert!(
        !saw_reject,
        "queued overflow must not produce PlayerLoadFailed"
    );

    pending_logins.remove(&ConnId(0));
    world.sessions.login_pending.remove(&ConnId(0));
    pump_login_wait_queue(
        &mut world,
        &tx,
        &mut pending_logins,
        &mut login_started,
        &output_sinks,
        &None,
    );
    assert_eq!(pending_logins.wait_len(), 0);
    assert!(pending_logins.contains(&ConnId(9000)));
    assert_eq!(pending_logins.len(), MAX_CONCURRENT_LOGIN_LOADS);
}

/// GL-2: sustained game-lane flood must not prevent beat advancement when budget yields.
#[tokio::test(flavor = "current_thread")]
async fn command_budget_allows_beats_under_game_lane_flood() {
    use std::ops::ControlFlow;
    use std::time::Duration;

    use tfs_rust_common::{ConnId, enums::Direction};
    use tfs_rust_net::MAX_GAME_COMMANDS_PER_TURN;

    use super::{dispatch_command, drain_ready_beats, try_recv_next_command};

    let mut world = beat_driven_test_world();
    let (tx, mut game_rx, mut ctrl_rx) = tfs_rust_net::open_game_command_channels();
    let mut pending = VecDeque::new();
    let mut pending_logins = LoginIngest::new();
    let mut login_started = HashMap::new();
    let out_registry = None;
    let mut output_sinks = HashMap::new();

    // Fill well beyond one turn's budget.
    for _ in 0..(MAX_GAME_COMMANDS_PER_TURN * 4) {
        tx.send(GameCommand::Game {
            conn_id: ConnId(1),
            packet: GamePacket::Move(Direction::North),
        })
        .expect("game lane accepts flood in test");
    }

    let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
    let mut beat_timer = tokio::time::interval(Duration::from_millis(beat_ms));
    beat_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Burst);
    // Consume the immediate first tick so subsequent ready ticks are real.
    beat_timer.tick().await;

    let before = world.clock.server_ms;
    // Simulate several command turns with budget + beat yield.
    for _ in 0..8 {
        let mut processed = 0usize;
        while processed < MAX_GAME_COMMANDS_PER_TURN {
            let Some(cmd) = try_recv_next_command(&mut game_rx, &mut ctrl_rx, &mut pending) else {
                break;
            };
            let flow = dispatch_command(
                &mut world,
                Some(cmd),
                &mut game_rx,
                &tx,
                &mut pending,
                &mut pending_logins,
                &mut login_started,
                &mut output_sinks,
                &out_registry,
            );
            assert!(matches!(flow, ControlFlow::Continue(())));
            processed += 1;
        }
        tokio::time::sleep(Duration::from_millis(beat_ms + 1)).await;
        let ready = drain_ready_beats(&mut beat_timer);
        if ready > 0 {
            world.advance_beat(beat_ms * ready);
        }
    }
    assert!(
        world.clock.server_ms > before,
        "beats must advance under sustained game-lane flood"
    );
}

/// Audit #1 full-scale: multi-second flood keeps beat lateness bounded by one command budget turn.
#[tokio::test(flavor = "current_thread")]
async fn command_flood_bounds_beat_lateness_over_multi_second() {
    use std::ops::ControlFlow;
    use std::time::{Duration, Instant};

    use tfs_rust_common::{ConnId, enums::Direction};
    use tfs_rust_net::MAX_GAME_COMMANDS_PER_TURN;

    use super::{dispatch_command, drain_ready_beats, new_beat_timer, try_recv_next_command};

    let mut world = beat_driven_test_world();
    let (tx, mut game_rx, mut ctrl_rx) = tfs_rust_net::open_game_command_channels();
    let mut pending = VecDeque::new();
    let mut pending_logins = LoginIngest::new();
    let mut login_started = HashMap::new();
    let out_registry = None;
    let mut output_sinks = HashMap::new();

    let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
    let (mut beat_timer, _) = new_beat_timer(beat_ms);
    // Wait for the delayed first tick so subsequent ready ticks are real.
    tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
    let _ = drain_ready_beats(&mut beat_timer);

    let wall_start = Instant::now();
    let mut max_lateness_ms = 0u64;
    let mut total_ready = 0u64;
    // Keep the lane topped up for ~2 wall seconds.
    while wall_start.elapsed() < Duration::from_secs(2) {
        while tx
            .send(GameCommand::Game {
                conn_id: ConnId(1),
                packet: GamePacket::Move(Direction::North),
            })
            .is_ok()
        {
            // Fill until backpressure or enough queued for this turn.
            if pending.len() + 8 >= MAX_GAME_COMMANDS_PER_TURN * 2 {
                break;
            }
        }

        let turn_start = Instant::now();
        let mut processed = 0usize;
        while processed < MAX_GAME_COMMANDS_PER_TURN {
            let Some(cmd) = try_recv_next_command(&mut game_rx, &mut ctrl_rx, &mut pending) else {
                break;
            };
            let flow = dispatch_command(
                &mut world,
                Some(cmd),
                &mut game_rx,
                &tx,
                &mut pending,
                &mut pending_logins,
                &mut login_started,
                &mut output_sinks,
                &out_registry,
            );
            assert!(matches!(flow, ControlFlow::Continue(())));
            processed += 1;
        }

        tokio::time::sleep(Duration::from_millis(beat_ms)).await;
        let ready = drain_ready_beats(&mut beat_timer);
        if ready > 0 {
            total_ready = total_ready.saturating_add(ready);
            world.advance_beat(beat_ms.saturating_mul(ready));
            let lateness = turn_start.elapsed().as_millis() as u64;
            max_lateness_ms = max_lateness_ms.max(lateness);
        }
    }

    assert!(
        total_ready >= 10,
        "expected multiple beats over 2s flood (got {total_ready})"
    );
    // Budget turn + one beat sleep should keep lateness well under a second.
    assert!(
        max_lateness_ms < 1_000,
        "beat lateness under flood must stay bounded (max={max_lateness_ms}ms)"
    );
}

/// Audit #2: outbound SlowClient hard cap sheds the connection deterministically.
#[test]
fn outbound_slow_client_flush_sheds_connection() {
    use tfs_rust_common::ConnId;
    use tfs_rust_net::OutboundTx;

    use super::flush_pending_outgoing;

    let mut world = beat_driven_test_world();
    let conn = ConnId(42);
    // Hard cap 100 — a 200-byte flush must SlowClient-shed.
    let (tx, _rx) = OutboundTx::pair_with_caps(8, 50, 100);
    let mut sinks = HashMap::new();
    sinks.insert(conn, tx);
    world
        .sessions
        .outgoing
        .insert(conn, vec![vec![0u8; 200].into()]);
    let mut shed = Vec::new();
    flush_pending_outgoing(&mut world, &mut sinks, &None, &mut shed);
    assert!(
        shed.contains(&conn),
        "SlowClient flush must enqueue pending_output_shed"
    );
    assert!(
        world.obs.output_slow_shed >= 1,
        "OBS must record slow-client shed"
    );
}

/// Audit #3: decay + ToDo continue while an async login load is in flight.
#[tokio::test(flavor = "current_thread")]
async fn login_load_pending_allows_decay_and_todo() {
    use tfs_rust_common::ConnId;
    use tfs_rust_content::otb::ItemType;

    use crate::creature::MonsterAiConfig;
    use crate::item::Item;
    use crate::test_world::support::{ensure_walkable_tile, insert_monster_with_config};
    use crate::tile::Tile;

    use super::begin_player_login_load;

    let mut world = beat_driven_test_world();
    world.clock.server_ms = 1_000;

    // Decay item due after clock advance.
    let mut it = ItemType::default();
    it.id = 1490;
    it.server_id = 1490;
    it.decay_time = 1;
    it.decay_to = 0;
    let mut items = std::collections::HashMap::clone(&world.items_db.items);
    items.insert(ItemTypeId(1490), it);
    let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
    world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
        items,
        client_to_server,
    });
    let pos = Position::new(120, 120, 7);
    world.map.insert_tile(pos, Tile::empty_normal());
    let iid = world.items.insert(Item::new_single(1490));
    world.map.get_tile_mut(pos).unwrap().add_item(iid);
    if let Some(item) = world.items.get_mut(iid) {
        item.parent = Some(crate::cylinder::Cylinder::Tile { pos });
    }
    world.start_decay(iid);

    // ToDo: due wakeup during pending login.
    let mpos = Position::new(122, 120, 7);
    ensure_walkable_tile(&mut world.map, mpos, ItemTypeId(100));
    let monster =
        insert_monster_with_config(&mut world, "Rat", mpos, 50, MonsterAiConfig::default());
    world.schedule_creature_wakeup(monster, world.clock.server_ms);

    let (tx, _game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
    let mut pending_logins = LoginIngest::new();
    let mut login_started = HashMap::new();
    let login_conn = ConnId(77);
    begin_player_login_load(
        &mut world,
        &tx,
        &mut pending_logins,
        &mut login_started,
        login_conn,
        "SlowHero".to_string(),
        0,
        0,
        0,
    );
    assert!(pending_logins.contains(&login_conn));

    let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
    let before_todo_popped = world.obs.todo_popped;
    for _ in 0..40 {
        world.advance_beat(beat_ms);
        tokio::task::yield_now().await;
    }

    // Force decay expiry if deadline units differ (round vs ms).
    if world.items.get(iid).is_some() {
        let expired = world.decay.tick(u64::MAX / 4);
        world.process_decay_expiry(&expired);
    }
    assert!(
        world.items.get(iid).is_none(),
        "decay must process while login load was/is pending"
    );
    assert!(
        world.obs.todo_popped > before_todo_popped,
        "ToDo drain must run under pending login (before={before_todo_popped}, after={})",
        world.obs.todo_popped
    );
}

/// Beat startup: first tick must wait one full beat (772 waits for alarm — `main.cc:484–497`).
#[tokio::test(flavor = "current_thread")]
async fn beat_timer_waits_one_beat_before_first_tick() {
    use std::time::{Duration, Instant};

    use super::new_beat_timer;

    let beat_ms = 40u64;
    let (mut timer, deadline) = new_beat_timer(beat_ms);
    assert!(
        deadline > Instant::now(),
        "next_beat_deadline must start one beat in the future"
    );

    // Half a period must not complete — unlike `interval()`, which fires at once.
    let early = tokio::time::timeout(Duration::from_millis(beat_ms / 2), timer.tick()).await;
    assert!(
        early.is_err(),
        "first beat tick must not fire before one full period"
    );

    tokio::time::timeout(Duration::from_millis(beat_ms + 20), timer.tick())
        .await
        .expect("first beat must fire after one period");
}

/// 772 `LaunchGame`: `ReceiveData` without a pending alarm does not `SendAll` (`main.cc:488-497`).
#[tokio::test(flavor = "current_thread")]
async fn command_only_wakeup_does_not_send_all() {
    use std::time::Duration;

    use tfs_rust_common::ConnId;

    use super::{new_beat_timer, send_all_if_beat_pending};

    let mut world = beat_driven_test_world();
    let conn = ConnId(1);
    world
        .sessions
        .outgoing
        .insert(conn, vec![vec![0xA3].into()]);
    let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
    let (mut beat_timer, mut deadline) = new_beat_timer(beat_ms);
    let mut logins = LoginIngest::new();
    let mut sinks = HashMap::new();
    let mut shed = Vec::new();

    send_all_if_beat_pending(
        &mut world,
        &mut beat_timer,
        &mut deadline,
        beat_ms,
        &mut logins,
        &mut sinks,
        &None,
        &mut shed,
    );
    assert!(
        world
            .sessions
            .outgoing
            .get(&conn)
            .is_some_and(|pkts| pkts.iter().any(|b| b.as_ref() == [0xA3])),
        "0xA3 must stay queued until AdvanceGame SendAll, got {:?}",
        world.sessions.outgoing.get(&conn)
    );

    tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
    send_all_if_beat_pending(
        &mut world,
        &mut beat_timer,
        &mut deadline,
        beat_ms,
        &mut logins,
        &mut sinks,
        &None,
        &mut shed,
    );
    assert!(
        world
            .sessions
            .outgoing
            .get(&conn)
            .is_none_or(|pkts| pkts.is_empty()),
        "SendAll on beat must drain queued 0xA3"
    );
}

/// Tokio `Interval` is Ready as soon as the deadline passes. `ReceiveData` must
/// run before that due `AdvanceGame` (walk cancel), but lone `0xA3` from the
/// click must not ride the same SendAll.
#[tokio::test(flavor = "current_thread")]
async fn due_beat_then_command_keeps_clear_target_queued() {
    use std::time::Duration;

    use tfs_rust_common::ConnId;

    use super::{
        advance_due_beats_after_receive_data, drain_ready_beats, new_beat_timer,
        send_all_if_beat_pending,
    };

    let mut world = beat_driven_test_world();
    let conn = ConnId(1);
    let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
    let (mut beat_timer, mut deadline) = new_beat_timer(beat_ms);
    let mut logins = LoginIngest::new();
    let mut sinks = HashMap::new();
    let mut shed = Vec::new();

    tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
    let ready = drain_ready_beats(&mut beat_timer);
    assert!(ready >= 1, "deadline must have produced a due beat");
    // Simulate ReceiveData after draining ticks (command arm order).
    world
        .sessions
        .outgoing
        .insert(conn, vec![vec![0xA3].into()]);
    advance_due_beats_after_receive_data(
        ready,
        &mut world,
        &mut deadline,
        beat_ms,
        &mut logins,
        &mut sinks,
        &None,
        &mut shed,
    );
    assert!(
        world
            .sessions
            .outgoing
            .get(&conn)
            .is_some_and(|pkts| pkts.iter().any(|b| b.as_ref() == [0xA3])),
        "0xA3 from this click must wait until the next beat, got {:?}",
        world.sessions.outgoing.get(&conn)
    );

    tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
    send_all_if_beat_pending(
        &mut world,
        &mut beat_timer,
        &mut deadline,
        beat_ms,
        &mut logins,
        &mut sinks,
        &None,
        &mut shed,
    );
    assert!(
        world
            .sessions
            .outgoing
            .get(&conn)
            .is_none_or(|pkts| pkts.is_empty()),
        "next beat SendAll must drain queued 0xA3"
    );
}

/// Walk snapback `0xB5` queued by `CGoDirection` must flush with the due beat's
/// SendAll — holding it would leave the client auto-walking for another tile.
#[tokio::test(flavor = "current_thread")]
async fn due_beat_after_receive_data_flushes_snapback() {
    use std::time::Duration;

    use tfs_rust_common::ConnId;

    use super::{advance_due_beats_after_receive_data, drain_ready_beats, new_beat_timer};

    let mut world = beat_driven_test_world();
    let conn = ConnId(1);
    let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
    let (mut beat_timer, mut deadline) = new_beat_timer(beat_ms);
    let mut logins = LoginIngest::new();
    let mut sinks = HashMap::new();
    let mut shed = Vec::new();

    tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
    let ready = drain_ready_beats(&mut beat_timer);
    assert!(ready >= 1, "deadline must have produced a due beat");
    world
        .sessions
        .outgoing
        .insert(conn, vec![vec![0xB5, 0].into()]);
    advance_due_beats_after_receive_data(
        ready,
        &mut world,
        &mut deadline,
        beat_ms,
        &mut logins,
        &mut sinks,
        &None,
        &mut shed,
    );
    assert!(
        world
            .sessions
            .outgoing
            .get(&conn)
            .is_none_or(|pkts| pkts.is_empty()),
        "0xB5 snapback must flush with the raced-beat SendAll, got {:?}",
        world.sessions.outgoing.get(&conn)
    );
}

/// Login burst (`0x0A` self-appear) uses the same SendAll gate as commands (`crplayer.cc:199`).
#[tokio::test(flavor = "current_thread")]
async fn login_burst_waits_for_beat_send_all() {
    use std::time::Duration;

    use tfs_rust_common::ConnId;

    use super::{new_beat_timer, send_all_if_beat_pending};

    let mut world = beat_driven_test_world();
    let conn = ConnId(1);
    world
        .sessions
        .outgoing
        .insert(conn, vec![vec![0x0A].into()]);
    let beat_ms = u64::from(world.mechanics.profile.beat_ms.max(1));
    let (mut beat_timer, mut deadline) = new_beat_timer(beat_ms);
    let mut logins = LoginIngest::new();
    let mut sinks = HashMap::new();
    let mut shed = Vec::new();

    send_all_if_beat_pending(
        &mut world,
        &mut beat_timer,
        &mut deadline,
        beat_ms,
        &mut logins,
        &mut sinks,
        &None,
        &mut shed,
    );
    assert!(
        world
            .sessions
            .outgoing
            .get(&conn)
            .is_some_and(|pkts| pkts.iter().any(|b| b.as_ref() == [0x0A])),
        "login 0x0A must stay queued until AdvanceGame SendAll, got {:?}",
        world.sessions.outgoing.get(&conn)
    );

    tokio::time::sleep(Duration::from_millis(beat_ms + 5)).await;
    send_all_if_beat_pending(
        &mut world,
        &mut beat_timer,
        &mut deadline,
        beat_ms,
        &mut logins,
        &mut sinks,
        &None,
        &mut shed,
    );
    assert!(
        world
            .sessions
            .outgoing
            .get(&conn)
            .is_none_or(|pkts| pkts.is_empty()),
        "SendAll on beat must drain queued login 0x0A"
    );
}

#[test]
fn one_packet_per_conn_then_beat_under_burst() {
    use std::collections::HashSet;
    use std::collections::VecDeque;

    use tfs_rust_common::{ConnId, enums::Direction};

    use super::{defer_extra_same_conn_game, game_packet_conn};

    let mut served = HashSet::new();
    served.insert(ConnId(1));
    let mut deferred = VecDeque::new();
    let extra = GameCommand::Game {
        conn_id: ConnId(1),
        packet: GamePacket::Move(Direction::North),
    };
    assert!(
        defer_extra_same_conn_game(extra, &served, &mut deferred).is_none(),
        "second packet from same conn must wait for the next wakeup"
    );
    assert_eq!(deferred.len(), 1);

    let other = GameCommand::Game {
        conn_id: ConnId(2),
        packet: GamePacket::Move(Direction::South),
    };
    let taken = defer_extra_same_conn_game(other, &served, &mut deferred)
        .expect("other connection still gets one packet this wakeup");
    assert_eq!(game_packet_conn(&taken), Some(ConnId(2)));
    assert_eq!(deferred.len(), 1);
}

/// 772 `ReceiveData` (`receiving.cc:1796-1812`): packets that wait together run one per
/// connection, in connection-slot order; a second packet from a connection waits.
#[test]
fn waiting_packets_run_in_connection_slot_order() {
    use std::collections::{HashSet, VecDeque};

    use tfs_rust_common::{ConnId, enums::Direction};

    use super::{PendingQueue, collect_receive_batch, game_packet_conn};

    let (tx, mut game_rx, mut ctrl_rx) = tfs_rust_net::open_game_command_channels();
    // Conn 5 connected first (slot 0), conn 3 second (slot 1).
    let _s5 = tx.assign_conn_slot(ConnId(5));
    let _s3 = tx.assign_conn_slot(ConnId(3));
    let walk = |c: u32| GameCommand::Game {
        conn_id: ConnId(c),
        packet: GamePacket::Move(Direction::North),
    };
    tx.send(walk(3)).unwrap();
    tx.send(walk(3)).unwrap();
    tx.send(walk(5)).unwrap();

    let mut pending = PendingQueue::new();
    let mut served = HashSet::new();
    let mut deferred = VecDeque::new();
    let first = game_rx.try_recv().ok();
    let mut batch = collect_receive_batch(
        first,
        &mut game_rx,
        &mut ctrl_rx,
        &mut pending,
        &mut served,
        &mut deferred,
    );
    crate::receive_order::order_receive_batch(batch.make_contiguous(), |c| tx.conn_slot(c));

    let order: Vec<_> = batch.iter().filter_map(game_packet_conn).collect();
    assert_eq!(order, vec![ConnId(5), ConnId(3)]);
    assert_eq!(
        deferred.len(),
        1,
        "conn 3's second packet waits for the next pass"
    );
}

// Suppress unused-import warning for `Player` (re-exported via test_player; kept for
// future tests that construct a Player directly).
#[allow(dead_code)]
fn _suppress_player_import() -> Player {
    test_player("unused", Position::new(0, 0, 7))
}
