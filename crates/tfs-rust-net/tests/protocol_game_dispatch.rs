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

/// `0x9B` is a rule-violation packet on 772; on 1098 it is another one, read and dropped.
#[test]
fn accepts_772_rule_violation_opcode() {
    let payload = [0x9Bu8];
    assert!(matches!(
        game_command_from_payload(ConnId(1), &payload, ProtocolVersion::V1098),
        Ok(GameCommand::Game {
            packet: GamePacket::NotUsed { opcode: 0x9B },
            ..
        })
    ));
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

fn str_field(out: &mut Vec<u8>, len: usize) {
    out.extend((len as u16).to_le_bytes());
    out.extend(std::iter::repeat_n(b'n', len));
}

fn parse_game(payload: &[u8], version: ProtocolVersion) -> GamePacket {
    match game_command_from_payload(ConnId(1), payload, version).expect("parse") {
        GameCommand::Game { packet, .. } => packet,
        other => panic!("expected Game, got {other:?}"),
    }
}

/// 772 name fields read into `char Name[30]` (rebuild `receiving.c` `CPrivateChannel`,
/// `CProcessRequest`, `CRemoveRequest`, `CInviteToChannel`, `CExcludeFromChannel`,
/// `CAddBuddy`): over-long names keep 29 raw bytes; 8.00 keeps the whole name.
#[test]
fn parse_772_truncates_name_fields_to_29_bytes() {
    for opcode in [0x9Au8, 0x9B, 0x9C, 0xAB, 0xAC, 0xDC] {
        let mut payload = vec![opcode];
        str_field(&mut payload, 40);
        let name = match parse_game(&payload, ProtocolVersion::V772) {
            GamePacket::OpenPrivateChannel { receiver } => receiver,
            GamePacket::ProcessRuleViolation { name }
            | GamePacket::RemoveRuleViolation { name }
            | GamePacket::ChannelInvite { name }
            | GamePacket::ChannelExclude { name }
            | GamePacket::VipAdd { name } => name,
            other => panic!("opcode {opcode:#x}: unexpected {other:?}"),
        };
        assert_eq!(name, "n".repeat(29), "opcode {opcode:#x}");
    }
    let mut payload = vec![0xDCu8];
    str_field(&mut payload, 40);
    match parse_game(&payload, ProtocolVersion::V800) {
        GamePacket::VipAdd { name } => assert_eq!(name.len(), 40),
        other => panic!("expected VipAdd, got {other:?}"),
    }
}

/// 772 `CRuleViolation` reads `char Name[30], Comment[200]` and keeps the trailing fields.
#[test]
fn parse_772_rule_violation_truncates_name_and_comment() {
    let mut payload = vec![0xE7u8];
    str_field(&mut payload, 40);
    payload.extend([3, 4]);
    str_field(&mut payload, 300);
    payload.extend(7u32.to_le_bytes());
    payload.push(1);
    match parse_game(&payload, ProtocolVersion::V772) {
        GamePacket::ClassicRuleViolation {
            name,
            reason,
            action,
            comment,
            statement_id,
            ip_banishment,
        } => {
            assert_eq!(name.len(), 29);
            assert_eq!((reason, action), (3, 4));
            assert_eq!(comment.len(), 199);
            assert_eq!(statement_id, 7);
            assert!(ip_banishment);
        }
        other => panic!("expected ClassicRuleViolation, got {other:?}"),
    }
}

/// 772 `CEditText` / `CEditList` read `char Text[4096]`; `CBugReport` reads `char Text[1024]`.
#[test]
fn parse_772_truncates_text_fields() {
    let mut payload = vec![0x89u8];
    payload.extend(9u32.to_le_bytes());
    str_field(&mut payload, 5000);
    match parse_game(&payload, ProtocolVersion::V772) {
        GamePacket::TextWindow { new_text, .. } => assert_eq!(new_text.len(), 4095),
        other => panic!("expected TextWindow, got {other:?}"),
    }
    let mut payload = vec![0x8Au8, 1];
    payload.extend(9u32.to_le_bytes());
    str_field(&mut payload, 5000);
    match parse_game(&payload, ProtocolVersion::V772) {
        GamePacket::HouseWindow { text, .. } => assert_eq!(text.len(), 4095),
        other => panic!("expected HouseWindow, got {other:?}"),
    }
    let mut payload = vec![0xE6u8];
    str_field(&mut payload, 2000);
    match parse_game(&payload, ProtocolVersion::V772) {
        GamePacket::BugReport(b) => assert_eq!(b.message.len(), 1023),
        other => panic!("expected BugReport, got {other:?}"),
    }
}
