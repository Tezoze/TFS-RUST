use tfs_rust_common::enums::Direction;
use tfs_rust_common::game_packet::GamePacket;

use super::game_packet_requires_timed_action;

#[test]
fn walk_ping_and_extended_are_never_gated() {
    assert!(!game_packet_requires_timed_action(&GamePacket::Move(
        Direction::North
    )));
    assert!(!game_packet_requires_timed_action(&GamePacket::AutoWalk {
        path: Vec::new()
    }));
    assert!(!game_packet_requires_timed_action(
        &GamePacket::StopAutoWalk
    ));
    assert!(!game_packet_requires_timed_action(&GamePacket::Ping));
    assert!(!game_packet_requires_timed_action(
        &GamePacket::ExtendedOpcode {
            opcode: 1,
            buffer: String::new(),
        }
    ));
    assert!(!game_packet_requires_timed_action(&GamePacket::Say(
        tfs_rust_common::game_packet::SayPayload {
            speak_class: 1,
            channel_id: 0,
            receiver: String::new(),
            text: "hi".into(),
        }
    )));
}

#[test]
fn attack_is_not_gated() {
    // C++ `CAttack` (`receiving.cc:1133-1155`) has no `EarliestAttackTime` check —
    // `SetAttackDest` runs unconditionally. The attack cooldown lives in `CanToDoAttack`
    // (`crcombat.cc:442-511`) at `TDAttack` execute time, not at packet receipt.
    assert!(!game_packet_requires_timed_action(&GamePacket::Attack {
        creature_id: 1,
        sequence: 0
    }));
    assert!(!game_packet_requires_timed_action(&GamePacket::Follow {
        creature_id: 1,
        sequence: 0
    }));
}

#[test]
fn use_item_defers_to_handler_not_game_loop_gate() {
    assert!(!game_packet_requires_timed_action(&GamePacket::UseItem(
        tfs_rust_common::game_packet::UseItemPayload {
            pos: tfs_rust_common::Position::new(0, 0, 7),
            sprite_id: 100,
            stack_pos: 0,
            index: 0,
        }
    )));
}

/// F8 S6 — `Throw`/`RotateItem` now route through the ToDo engine (Wait{100} +
/// CalculateDelay gate), so the receipt-time `player_packet_action_ready` gate is
/// redundant and must not drop them. Mirrors `use_item_defers_to_handler_not_game_loop_gate`.
#[test]
fn throw_and_rotate_item_defer_to_handler_not_game_loop_gate() {
    assert!(!game_packet_requires_timed_action(&GamePacket::Throw(
        tfs_rust_common::game_packet::ThrowPayload {
            from_pos: tfs_rust_common::Position::new(0, 0, 7),
            sprite_id: 100,
            from_stack_pos: 0,
            to_pos: tfs_rust_common::Position::new(1, 0, 7),
            count: 1,
        }
    )));
    assert!(!game_packet_requires_timed_action(
        &GamePacket::RotateItem {
            pos: tfs_rust_common::Position::new(0, 0, 7),
            sprite_id: 100,
            stack_pos: 0,
        }
    ));
}

#[test]
fn trade_packets_are_not_timed_action_gated() {
    assert!(!game_packet_requires_timed_action(
        &GamePacket::RequestTrade {
            pos: tfs_rust_common::Position::new(100, 100, 7),
            sprite_id: 2148,
            stack_pos: 0,
            player_id: 11,
        }
    ));
    assert!(!game_packet_requires_timed_action(
        &GamePacket::LookInTrade {
            counter_offer: false,
            index: 0,
        }
    ));
    assert!(!game_packet_requires_timed_action(&GamePacket::AcceptTrade));
    assert!(!game_packet_requires_timed_action(&GamePacket::CloseTrade));
}

#[test]
fn step_speed_model_follows_profile() {
    use crate::formulas::StepSpeedModel;
    let world = crate::test_world::support::minimal_world();
    // Phase 6: `beat_driven_loop` field is removed; `step_speed` is the profile knob.
    // `minimal_world()` uses V1098 → TfsLog.
    assert_eq!(world.mechanics.profile.step_speed, StepSpeedModel::TfsLog);
}

/// 772 `COpenChannel` / `CInviteToChannel` / `CExcludeFromChannel` (`receiving.cc:1256-1321`)
/// have no `Earliest*` gate: a pending attack cooldown must not drop them.
#[test]
fn channel_packets_pass_receipt_gate_during_attack_cooldown() {
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
        insert_spectator_player, test_player,
    };
    use tfs_rust_common::{ConnId, Position};

    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    let cid = insert_spectator_player(&mut world, ConnId(1), test_player("Owner", pos));
    let now = world.now_ms();
    if let Some(k) = world.creatures.get_mut(cid) {
        k.base_mut().delay_attack_ms(now, 60_000);
    }
    let attack = GamePacket::Attack {
        creature_id: 1,
        sequence: 0,
    };
    assert!(
        !world.player_packet_action_ready(cid, &attack),
        "cooldown active"
    );
    for packet in [
        GamePacket::CreatePrivateChannel,
        GamePacket::ChannelInvite { name: "Bob".into() },
        GamePacket::ChannelExclude { name: "Bob".into() },
    ] {
        assert!(
            super::command_allowed(&mut world, ConnId(1), &packet),
            "{packet:?} must not be dropped"
        );
    }
}

/// The 8.55-8.60 report dialog (`0xF2`) waits for the `0xF2` answer: never dropped by the
/// action lockout (`sim/860/chat/report_name_npc_creature`).
#[test]
fn rule_violation_report_is_not_gated() {
    assert!(!game_packet_requires_timed_action(
        &GamePacket::RuleViolationReport(tfs_rust_common::game_packet::RuleViolationPayload {
            report_type: 0,
            report_reason: 0,
            target_name: "Bob".into(),
            comment: String::new(),
            translation: String::new(),
            statement_id: None,
        })
    ));
}
