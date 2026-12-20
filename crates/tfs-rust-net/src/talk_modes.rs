//! Talk-mode and message-class numbering for the 8.40+ clients.
//!
//! The game works in 7.72 numbers (`enums.hh:652-674`). The 8.40 client renumbered the
//! enum: NPC modes went in at 4-5, a channel message at 8, and the rest moved up. Talk
//! modes (`0xAA`, `0x96`) and message classes (`0xB4`) are one enum on the 8.60 client
//! (`docs/860/CLIENT_860_SEND.md` §5).
//!
//! | 7.72 | 8.60 |
//! |------|------|
//! | 1-3 say, whisper, yell | 1-3 |
//! | 4 private | 6 |
//! | 5 channel call | 7 |
//! | 6 GM request | 9 |
//! | 7 GM answer | 10 |
//! | 8 player answer | 11 |
//! | 9 GM broadcast | 12 |
//! | 10 GM channel call | 13 |
//! | 11 GM message | 14 |
//! | 12 channel mode | 15 |
//! | 13 anonymous broadcast | 12 (8.60 rejects 16 in `0xAA`) |
//! | 14 anonymous channel call | 17 |
//! | 15 anonymous message | 14 (8.60 rejects 18 in `0xAA`) |
//! | 16-17 monster say, yell | 19-20 |
//! | 18-23 admin … failure | 21-26 |
//! | [`TALK_TO_NPC`] (24, core only) | 4 (client → server) |
//! | [`TALK_FROM_NPC`] (25, core only) | 5 |
//!
//! 7.72 has no NPC modes, so the NPC channel (8.2) gets two core numbers past the 7.72
//! enum. They only exist on clients with `ProtocolCaps::npc_channel`.
//!
//! The 8.60 client disconnects on `0xAA` modes 4, 16 and 18 and on `0xB4` classes above
//! 29 (`CLIENT_860_RECV.md`), so no 7.72 value may reach it unconverted.

/// Core number for `TALK_TO_NPC`: a line typed into the NPC channel (8.2). Only NPCs
/// hear it; the client shows it to its own player.
pub const TALK_TO_NPC: u8 = 24;
/// Core number for `TALK_FROM_NPC`: an NPC's answer in the NPC channel (8.2), sent with
/// the NPC's position to the player it talks to only.
pub const TALK_FROM_NPC: u8 = 25;

/// 7.72 talk mode or message class → 8.40+ wire value (server → client).
#[must_use]
pub fn to_840(mode: u8) -> u8 {
    match mode {
        1..=3 => mode,
        4 => 6,
        5 => 7,
        6..=12 => mode + 3,
        13 => 12,
        14 => 17,
        15 => 14,
        16..=23 => mode + 3,
        TALK_FROM_NPC => 5,
        _ => mode,
    }
}

/// 8.40+ talk mode sent by the client in `0x96` → 7.72 mode.
///
/// `TALK_TO_NPC` (4) becomes the core [`TALK_TO_NPC`].
/// `TALK_CHANNEL_MESSAGE` (8) becomes a channel call.
#[must_use]
pub fn from_840(mode: u8) -> u8 {
    match mode {
        1..=3 => mode,
        4 => TALK_TO_NPC,
        6 => 4,
        7 | 8 => 5,
        9..=15 => mode - 3,
        16 => 13,
        17 => 14,
        18 => 15,
        _ => mode,
    }
}

/// Renumber the mode byte of one outgoing packet in place.
///
/// Handles a packet that starts with `0xB4` (text message: mode at byte 1) or `0xAA`
/// (speech: `u32 statement; str name; u16 level; u8 mode`). Anything else is left as is.
pub fn to_840_in_place(packet: &mut [u8]) {
    match packet.first() {
        Some(0xB4) => {
            if let Some(m) = packet.get_mut(1) {
                *m = to_840(*m);
            }
        }
        Some(0xAA) => {
            if packet.len() < 7 {
                return;
            }
            let name_len = usize::from(u16::from_le_bytes([packet[5], packet[6]]));
            let at = 7 + name_len + 2;
            if let Some(m) = packet.get_mut(at) {
                *m = to_840(*m);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_emits_a_mode_the_860_client_rejects() {
        for m in (1..=23u8).chain([TALK_FROM_NPC]) {
            let w = to_840(m);
            assert!(![4, 16, 18].contains(&w), "7.72 {m} → {w}");
            assert!(w <= 29);
        }
    }

    #[test]
    fn status_info_failure_shift_by_three() {
        assert_eq!(to_840(21), 24);
        assert_eq!(to_840(22), 25);
        assert_eq!(to_840(23), 26);
        assert_eq!(to_840(19), 22);
    }

    #[test]
    fn client_modes_round_trip_to_772() {
        for (wire, core) in [
            (1, 1),
            (2, 2),
            (3, 3),
            (6, 4),
            (7, 5),
            (9, 6),
            (10, 7),
            (11, 8),
        ] {
            assert_eq!(from_840(wire), core);
            assert_eq!(to_840(core), wire);
        }
        assert_eq!(from_840(4), TALK_TO_NPC);
        assert_eq!(to_840(TALK_FROM_NPC), 5);
        assert_eq!(from_840(8), 5);
        assert_eq!(from_840(17), 14);
    }

    #[test]
    fn rewrites_speech_and_text_packets() {
        let mut b4 = vec![0xB4, 21, 0, 0];
        to_840_in_place(&mut b4);
        assert_eq!(b4[1], 24);

        // 0xAA, statement 0, name "Rat", level 0, mode 16 (monster say), position.
        let mut aa = vec![
            0xAA, 0, 0, 0, 0, 3, 0, b'R', b'a', b't', 0, 0, 16, 1, 0, 1, 0, 7,
        ];
        to_840_in_place(&mut aa);
        assert_eq!(aa[12], 19);

        let mut other = vec![0x6A, 21];
        to_840_in_place(&mut other);
        assert_eq!(other, vec![0x6A, 21]);
    }

    #[test]
    fn npc_answer_goes_out_as_talk_from_npc() {
        // 0xAA, statement 0, name "Al", level 0, core TALK_FROM_NPC, position, text "hi".
        let mut aa = vec![
            0xAA,
            0,
            0,
            0,
            0,
            2,
            0,
            b'A',
            b'l',
            0,
            0,
            TALK_FROM_NPC,
            100,
            0,
            100,
            0,
            7,
            2,
            0,
            b'h',
            b'i',
        ];
        to_840_in_place(&mut aa);
        // `CLIENT_860_RECV.md` §2: mode 5 TALK_FROM_NPC carries a position.
        assert_eq!(aa[11], 5);
    }
}
