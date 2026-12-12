//! `game_command_from_payload` → `GameCommand::Game`.

use tfs_rust_common::enums::Direction;
use tfs_rust_common::{ConnId, GameCommand, GamePacket, ProtocolVersion};
use tfs_rust_net::protocol_game::game_command_from_payload;

#[test]
fn parses_enter_game() {
    let payload = [0x0Fu8];
    let cmd =
        game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V1098).expect("parse");
    match cmd {
        GameCommand::Game { packet, .. } => {
            assert!(matches!(packet, GamePacket::EnterGame));
        }
        _ => panic!("expected Game"),
    }
}

#[test]
fn parses_move_north() {
    let payload = [0x65u8];
    let cmd =
        game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V1098).expect("parse");
    match cmd {
        GameCommand::Game { conn_id, packet } => {
            assert_eq!(conn_id, ConnId(1));
            match packet {
                GamePacket::Move(Direction::North) => {}
                p => panic!("expected Move North, got {p:?}"),
            }
        }
        _ => panic!("expected Game"),
    }
}

/// 772 rejects 1098-only opcodes (e.g. market `0xF4`) — version-keyed dispatch (Phase A2).
#[test]
fn rejects_1098_only_opcode_on_772() {
    let payload = [0xF4u8]; // MARKET_LEAVE — absent in 7.72
    assert!(game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V772).is_err());
    // Same opcode is valid on 1098.
    assert!(game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V1098).is_ok());
}

/// 772-only rule-violation opcode `0x9B` parses on 772 but not 1098.
#[test]
fn accepts_772_rule_violation_opcode() {
    let payload = [0x9Bu8];
    // 1098 does not dispatch 0x9B (uses 0xF2 instead).
    assert!(game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V1098).is_err());
    // 772 dispatches it; payload is empty so the structured parse may still fail, but the opcode is
    // recognized as supported (not the "not valid for protocol" rejection).
    let err = game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V772)
        .err()
        .map_or_default(|e| e.to_string());
    assert!(
        !err.contains("not valid for protocol"),
        "0x9B should be a supported 772 opcode, got: {err}"
    );
}

#[test]
fn parse_auto_walk_valid() {
    // payload: opcode 0x64, length 3, directions: East(1), North(3), West(5)
    let payload = [0x64, 3, 1, 3, 5];
    for version in [ProtocolVersion::V772, ProtocolVersion::V1098] {
        let cmd = game_command_from_payload(ConnId(1), &payload, version).expect("parse");
        match cmd {
            GameCommand::Game { packet, .. } => match packet {
                GamePacket::AutoWalk { path } => {
                    assert_eq!(
                        path,
                        vec![Direction::West, Direction::North, Direction::East]
                    );
                }
                p => panic!("expected AutoWalk, got {p:?}"),
            },
            _ => panic!("expected Game command"),
        }
    }
}

#[test]
fn parse_auto_walk_invalid_length() {
    // payload: opcode 0x64, length 2, but has 3 direction bytes (extra trailing byte).
    // 7.72 `CGoPath` reads `Steps` bytes and ignores the rest; 1098 rejects it.
    let payload = [0x64, 2, 1, 3, 5];
    assert!(game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V1098).is_err());
    assert_eq!(
        auto_walk_path(&payload, ProtocolVersion::V772),
        vec![Direction::North, Direction::East]
    );

    // payload: opcode 0x64, length 4, but only has 3 direction bytes (missing byte)
    let payload = [0x64, 4, 1, 3, 5];
    for version in [ProtocolVersion::V772, ProtocolVersion::V1098] {
        assert!(game_command_from_payload(ConnId(1), &payload, version).is_err());
    }
}

fn auto_walk_path(payload: &[u8], version: ProtocolVersion) -> Vec<Direction> {
    match game_command_from_payload(ConnId(1), payload, version).expect("parse") {
        GameCommand::Game {
            packet: GamePacket::AutoWalk { path },
            ..
        } => path,
        other => panic!("expected AutoWalk, got {other:?}"),
    }
}

#[test]
fn parse_auto_walk_long_paths() {
    // 7.72 `CGoPath` has no step cap (`receiving.cc:137`); 1098 has none either.
    let mut payload = vec![0x64, 200];
    payload.extend(std::iter::repeat_n(1, 200));
    for version in [ProtocolVersion::V772, ProtocolVersion::V1098] {
        assert_eq!(auto_walk_path(&payload, version).len(), 200);
    }
}

#[test]
fn parse_auto_walk_772_skips_bad_directions_and_allows_zero_steps() {
    // `CGoPath` skips a byte that is not 1-8 (`receiving.cc:156-158`).
    let payload = [0x64, 4, 1, 0, 9, 7];
    assert_eq!(
        auto_walk_path(&payload, ProtocolVersion::V772),
        vec![Direction::South, Direction::East]
    );
    assert!(game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V1098).is_err());
    // Zero steps only clears the walk.
    assert!(auto_walk_path(&[0x64, 0], ProtocolVersion::V772).is_empty());
}

/// Classic 8.0 accepts the 772 opcode set and rejects market.
#[test]
fn rejects_market_opcode_on_800() {
    let payload = [0xF4u8];
    assert!(game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V800).is_err());
    let err = game_command_from_payload(ConnId(1), &[0x9Bu8], ProtocolVersion::V800)
        .err()
        .map_or_default(|e| e.to_string());
    assert!(
        !err.contains("not valid for protocol"),
        "0x9B should be a supported 800 opcode, got: {err}"
    );
}

#[test]
fn parse_auto_walk_800_allows_over_128() {
    let mut payload = vec![0x64, 129];
    payload.extend(std::iter::repeat_n(1, 129));
    let cmd = game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V800).expect("parse");
    match cmd {
        GameCommand::Game { packet, .. } => match packet {
            GamePacket::AutoWalk { path } => assert_eq!(path.len(), 129),
            p => panic!("expected AutoWalk, got {p:?}"),
        },
        _ => panic!("expected Game command"),
    }
}

#[test]
fn parse_set_outfit_800_reads_addons_not_mount() {
    // lookType 128, colors 1..4, addons 3. No mount u16.
    let payload = [0xD3, 128, 0, 1, 2, 3, 4, 3];
    let cmd = game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V800).expect("parse");
    match cmd {
        GameCommand::Game { packet, .. } => match packet {
            GamePacket::SetOutfit(o) => {
                assert_eq!(o.look_type, 128);
                assert_eq!(o.look_addons, 3);
                assert_eq!(o.look_mount, 0);
            }
            p => panic!("expected SetOutfit, got {p:?}"),
        },
        _ => panic!("expected Game command"),
    }
}

#[test]
fn parse_say_800_anonymous_channel_is_mode_14() {
    // The 8.00 client keeps the 7.72 mode numbers: 14 is TALK_ANONYMOUS_CHANNELCALL.
    let payload = [0x96, 14, 1, 0, 2, 0, b'h', b'i'];
    let cmd = game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V800).expect("parse");
    match cmd {
        GameCommand::Game { packet, .. } => match packet {
            GamePacket::Say(s) => {
                assert_eq!(s.speak_class, 14);
                assert_eq!(s.channel_id, 1);
                assert_eq!(s.text, "hi");
            }
            p => panic!("expected Say, got {p:?}"),
        },
        _ => panic!("expected Game command"),
    }
}

/// Classic `0xE6` is the text alone (772 `CBugReport`, `receiving.cc:1492`); 10.98 adds a
/// category byte first.
#[test]
fn parse_bug_report_classic_is_text_only() {
    let payload = [0xE6u8, 3, 0, b'b', b'u', b'g'];
    for version in [ProtocolVersion::V772, ProtocolVersion::V800] {
        let cmd = game_command_from_payload(ConnId(1), &payload, version).expect("parse");
        match cmd {
            GameCommand::Game {
                packet: GamePacket::BugReport(p),
                ..
            } => {
                assert_eq!(p.message, "bug");
                assert_eq!(p.position, None);
            }
            other => panic!("expected BugReport, got {other:?}"),
        }
    }
    let modern = [0xE6u8, 3, 3, 0, b'b', b'u', b'g'];
    match game_command_from_payload(ConnId(1), &modern, ProtocolVersion::V1098).expect("parse") {
        GameCommand::Game {
            packet: GamePacket::BugReport(p),
            ..
        } => {
            assert_eq!(p.category, 3);
            assert_eq!(p.message, "bug");
        }
        other => panic!("expected BugReport, got {other:?}"),
    }
}

/// 772 `CTalk` truncates the text into `char Text[256]` and still processes it
/// (`receiving.cc:806-807`, `utils.cc:290-313`); no parse error, so no bad-packet count.
#[test]
fn parse_say_772_truncates_long_text_to_255_bytes() {
    let mut payload = vec![0x96u8, 1, 44, 1];
    payload.extend((0..300u32).map(|i| b'a' + (i % 26) as u8));
    let cmd = game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V772)
        .expect("772 long say must parse");
    match cmd {
        GameCommand::Game {
            packet: GamePacket::Say(s),
            ..
        } => {
            let expected: String = (0..255u32)
                .map(|i| (b'a' + (i % 26) as u8) as char)
                .collect();
            assert_eq!(s.text, expected);
        }
        other => panic!("expected Say, got {other:?}"),
    }
    assert!(game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V800).is_err());
}

/// 772 private-message addressee fits `char Addressee[30]` (`receiving.cc:786`).
#[test]
fn parse_say_772_truncates_addressee_to_29_bytes() {
    let mut payload = vec![0x96u8, 4, 40, 0];
    payload.extend([b'n'; 40]);
    payload.extend([2, 0, b'h', b'i']);
    let cmd = game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V772).expect("parse");
    match cmd {
        GameCommand::Game {
            packet: GamePacket::Say(s),
            ..
        } => {
            assert_eq!(s.receiver, "n".repeat(29));
            assert_eq!(s.text, "hi");
        }
        other => panic!("expected Say, got {other:?}"),
    }
}
