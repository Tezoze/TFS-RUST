//! Protocol version and wire capability flags.
//!
//! C++ reference: 7.72 `gameserver/src/protocolgame.cpp`, `networkmessage.cpp`;
//! 8.0 `800src/protocolgame.cpp` (classic layouts; OT mount/wings omitted);
//! 8.60 the real CipSoft client (`docs/860/CLIENT_860_RECV.md`, `CLIENT_860_SEND.md`);
//! 10.98 repo-root `src/protocolgame.cpp`, `networkmessage.cpp`.

use std::fmt;

/// Supported Tibia client protocol version (772 = 7.72, 800 = 8.0, 860 = 8.60, 1098 = 10.98).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProtocolVersion(u16);

impl ProtocolVersion {
    pub const V772: Self = Self(772);
    pub const V800: Self = Self(800);
    pub const V860: Self = Self(860);
    pub const V1098: Self = Self(1098);

    pub fn raw(self) -> u16 {
        self.0
    }

    pub fn caps(self) -> ProtocolCaps {
        ProtocolCaps::for_version(self)
    }
}

impl fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl TryFrom<u16> for ProtocolVersion {
    type Error = String;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        match value {
            772 => Ok(Self::V772),
            800 => Ok(Self::V800),
            860 => Ok(Self::V860),
            1098 => Ok(Self::V1098),
            other => Err(format!(
                "unsupported clientVersion `{other}` (supported: 772, 800, 860, 1098)"
            )),
        }
    }
}

/// Executable §2 wire-format matrix — one struct per connection, no scattered `if version` checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProtocolCaps {
    pub adler_checksum: bool,
    pub prelogin_challenge: bool,
    pub account_name_login: bool,
    pub session_key_login: bool,
    pub item_mark_byte: bool,
    pub item_animation_byte: bool,
    pub creature_type_byte: bool,
    pub outfit_addons: bool,
    pub outfit_mount: bool,
    /// "Browse Field" (0xCB), and the arrow up from a container on a field to it.
    pub browse_field: bool,
    /// Market (0xF4-0xF8 sent, 0xF6-0xF9 received). From 9.4.
    pub market: bool,
    /// Dialogs of the server with buttons and choices (0xFA, answer 0xF9). From 9.6.
    pub modal_windows: bool,
    /// "Unjustified Points" (0xB7). From 10.5.
    pub unjustified_points: bool,
    /// The Store with Tibia Coins (0xFA-0xFE and 0xEF sent), and the Store inbox. From 10.5.
    pub store: bool,
    pub speed_halved: bool,
    pub stats_u64_experience: bool,
    pub stats_capacity_u32: bool,
    pub skills_u16: bool,
    pub icons_u16: bool,
    /// 772 `NotifyGo` (`cract.cc:1400-1460`) never emits a self-move creature packet
    /// (`0x6D`/`0x6C`) for the player's own move — the viewport is updated purely via
    /// `SendFloors` (0xBE/0xBF) + `SendRow` (0x65-0x68). 1098 `sendMoveCreature`
    /// (`protocolgame.cpp:2827-2870`) emits the leading self-packet. `false` for 772,
    /// `true` for 1098. See `docs/772_FLOOR_CHANGE_DESYNC.md` Phase 1/2.
    pub move_creature_self_packet: bool,
    /// Max entries in `knownCreatureSet` before `checkCreatureAsKnown` emits `remove_known`.
    /// 772: 150 (`KnownCreatureTable[150]` / TVP `size() > 150`). 1098: 1300 (TFS).
    pub known_creature_limit: u16,
    pub self_appear_opcode: u8,
    pub initial_buffer_position: u8,
    pub xtea_length_slack: u8,
    /// Object hotkeys. Off below protocol 780: `CheckSpecialCoordinates` rejects
    /// `INVENTORY_ANY` on use (`receiving.cc:29-39`), and `CUseOnCreature` drops a
    /// player target (`receiving.cc:512-514`). From 780 the client may use a carried
    /// rune or item by sprite id, including on monsters, players, and yourself.
    pub hotkey_object_use: bool,
    /// Monster invisibility removes the body from the tile (`0x6C`) and puts it
    /// back with `0x6A`. Off below protocol 841: 772 restores `OrgOutfit` and
    /// sends an outfit packet (`crmain.cc:636-641`). From 8.41 the client no
    /// longer receives the creature: TibiaWiki `Updates/8.41` rev 231312, "Invisible
    /// creatures will really be invisible for bots (It will be impossible to aim missile
    /// runes on the coordinate of an invisible creature)". The OT 8.0 source
    /// (`800src/player.h` `sendCreatureChangeVisible`) already did it, but CipSoft's 8.0
    /// did not. Players stay on the empty-outfit `0x8E` path in every version.
    pub monster_invis_removes_from_tile: bool,
    /// Body offsets of the RSA block in the first packet: `(game, login)`. Counted from the
    /// start of the body handed to the parser (after the outer length; the adler checksum is
    /// included when present). `None` keeps the era's built-in candidate list (772, 1098).
    /// 8.60 client: game 9, login 21 (`CLIENT_860_SEND.md` §1.1, §2.2).
    pub first_packet_rsa_offsets: Option<(usize, usize)>,
    /// Game login echoes the `0x1F` challenge after inline credentials (no session key).
    /// From 841 (OTClient `GameChallengeOnLogin`); 8.60 client builder `0x4162d0`.
    pub challenge_echo_inline: bool,
    /// Largest outer frame length (the `u16` before the body) the client accepts.
    /// 8.60 client receive buffer is 16394 bytes, so 16392 (`CLIENT_860_RECV.md`).
    /// `None` keeps the checksum-tied default (16 KiB without adler, 64 KiB with).
    pub max_outer_frame_len: Option<usize>,
    /// Standalone `0x6A` add-thing carries a `u8` stack position after the position.
    /// From 841 (OTClient). 8.60 client: 0xFF means on top.
    pub add_thing_stackpos: bool,
    /// The client keeps the creatures of a field oldest first: one that steps on goes behind
    /// those already there. From 854 (OTClient `Tile::addThing`); 8.60 client `0x4e2d60`
    /// (it stops only before a thing that is no creature), where the 8.0 client `0x4ce0f0`
    /// still puts the newest in front. The tile description, and every stack position, must
    /// count the same way, or a move takes the wrong creature.
    pub creatures_oldest_first: bool,
    /// `AddCreature` appends `u8 guildEmblem` (unknown creatures only) and `u8 unpassable`
    /// (always). From 854 (OTClient `GameCreatureEmblems`); checked on the 8.60 client.
    pub creature_emblem_and_unpassable: bool,
    /// Attack `0xA1` and follow `0xA2` carry a trailing `u32` sequence, and `0xA3`
    /// cancel-target carries a `u32`. From 860 (OTClient `GameAttackSeq`).
    pub attack_sequence: bool,
    /// Length of the `0x0B` gamemaster-actions tail after self-appear. 8.0: 32.
    /// 8.40: 23 (OTClient). 8.50+: 20 (OTClient; 8.60 client reads exactly 20).
    /// `0` = never sent.
    pub gm_actions_len: u8,
    /// Talk modes (`0xAA`, `0x96`) and message classes (`0xB4`) use the 8.40 numbering:
    /// NPC modes at 4-5, channel message at 8, everything from the 7.72 private message up
    /// moved by two or three. The game always works in 7.72 numbers; the frame encoder and
    /// `0x96` parser convert. From 840 (OTClient); table checked on the 8.60 client.
    pub talk_modes_840: bool,
    /// Talk modes and message classes use the 10.55+ numbering (OTClient), and `0xB4`
    /// carries the damage, mana and experience numbers that `0x84` animated text showed
    /// before. The 10.98 client ends the connection on a number it does not know
    /// (0x4339d0, 0x435010).
    pub talk_modes_1055: bool,
    /// Quest log `0xF0` / `0xF1`. From 790 (TibiaWiki 7.9).
    pub quest_log: bool,
    /// "You are dead" dialog `0x28`. From 790 (TibiaWiki 7.9).
    pub death_dialog: bool,
    /// NPC channel (8.2, TibiaWiki `NPCs Channel`, news 748): an NPC answers the player it
    /// talks to with `TALK_FROM_NPC` (`0xAA` mode 5 on the 8.60 client, with a position)
    /// to that player only, and the client's NPC tab sends `TALK_TO_NPC` (`0x96` mode 4)
    /// and `0x9E` when it is closed (`CLIENT_860_RECV.md` §2, `CLIENT_860_SEND.md` §4).
    pub npc_channel: bool,
    /// Party shields 5-10 for the shared-experience states (`0x91` and the creature
    /// packets): 5 / 6 shared, 7 / 8 not shared and blinking (this member stops it),
    /// 9 / 10 not shared. From 810 (TibiaWiki `Updates/8.10`: "Every party member can see
    /// the state of shared XP on his party icon"); the 8.60 client takes 0-10 and blinks 7
    /// and 8 (`CLIENT_860_SEND.md` §5.3, 0x4f4540).
    pub party_shared_exp_shields: bool,
    /// The party channel (8.4, TibiaWiki `Updates/8.40`): `0xB3` closes it when the player
    /// leaves the party.
    pub party_channel: bool,
    /// Player name reports `0xF2` (Ctrl+J), from 855 (TibiaWiki `Updates/8.55` rev 305973,
    /// `Report Feature` rev 315210). The server answers with `0xF2` `str text`, which ends
    /// the client's ten-minute report wait (`CLIENT_860_RECV.md`, 0x414d70; sender
    /// 0x4a3cf0).
    pub name_reports: bool,
    /// Statement and bot reports, from 856 (`Report Feature`). Every listener of a public
    /// channel line gets its statement id; before, only gamemasters with the log right
    /// did (7.72 `LogListener`).
    pub statement_reports: bool,
    /// 860 (`Updates/8.60` rev 320953): statements are reportable in party, guild and
    /// private chat channels, the default channel and private messages too.
    pub statement_reports_everywhere: bool,
    /// NPC trade window in the classic layout (8.2, TibiaWiki "NPC Trade", news 772):
    /// `0x7A` with `u8 n` and no NPC name, `0x7B` with a `u32` money (8.60 client
    /// 0x40f6a0, 0x40f900). Off: the 10.98 layout (`str npcName; u16 n`, `u64` money).
    pub npc_shop_classic: bool,
    /// Server-sent tutorial hint `0xDC` (`u8 id`) and automap mark `0xDD`
    /// (`pos; u8 icon; str text`). 8.2 (Tutorial Island, city guides marking the
    /// automap); both read by the 8.60 client (0x4145d0, 0x414780).
    pub tutorial_and_map_marks: bool,
    /// The 8.4 "strengthened" icon: bit `0x1000` of the `0xA2` icons. The 8.60 client tests
    /// bits 0-14 only (getters 0x45d720-0x45d800, icon chooser 0x431092, tooltip table at
    /// VA 0x63918c: burning 1, poisoned 0, electrified 2, freezing 9, dazzled 10, cursed 11,
    /// drowning 8, drunk 3, magic shield 4, paralysed 5, hasted 6, strengthened 12, fight 7,
    /// PZ block 13, in PZ 14).
    pub icon_strengthened: bool,
    /// `0xA2` icons carry the 8.5 protection-zone block (bit 13) and "in a protection
    /// zone" (bit 14) icons (TibiaWiki `Updates/8.50` rev 320162). The 8.60 client reads
    /// bits 0-14 of the `u16` (accessors 0x45d720-0x45d800; bits 13 and 14 at 0x45d7f0
    /// and 0x45d800); which bit is which follows OTClient `Otc::IconPzBlock` / `IconPz`.
    pub pz_icons: bool,
}

impl ProtocolCaps {
    pub fn for_version(version: ProtocolVersion) -> Self {
        let v = version.raw();
        match v {
            // 800 is the 772 frame with outfit addons and u16 icons (`800src/protocolgame.cpp`
            // `AddOutfit` ~2386, `sendIcons` ~1331). No mount byte.
            // 860 keeps the classic layouts and adds the 8.40+ frame (adler, account name,
            // challenge) and the 8.41-8.60 packet bytes. Checked on the real 8.60 client.
            772 | 800 | 860 => Self {
                adler_checksum: v >= 840,
                prelogin_challenge: v >= 841,
                account_name_login: v >= 840,
                session_key_login: false,
                item_mark_byte: false,
                item_animation_byte: false,
                creature_type_byte: false,
                outfit_addons: v >= 780,
                outfit_mount: false,
                browse_field: false,
                market: false,
                modal_windows: false,
                unjustified_points: false,
                store: false,
                speed_halved: false,
                stats_u64_experience: false,
                stats_capacity_u32: v >= 840,
                skills_u16: false,
                icons_u16: v >= 780,
                icon_strengthened: v >= 840,
                move_creature_self_packet: false,
                known_creature_limit: if v >= 860 { 250 } else { 150 },
                self_appear_opcode: 0x0A,
                // 2 inner length (+ 4 adler from 840).
                initial_buffer_position: if v >= 840 { 8 } else { 4 },
                xtea_length_slack: if v >= 840 { 6 } else { 4 },
                hotkey_object_use: v >= 780,
                monster_invis_removes_from_tile: v >= 841,
                first_packet_rsa_offsets: if v >= 840 { Some((9, 21)) } else { None },
                challenge_echo_inline: v >= 841,
                max_outer_frame_len: if v >= 840 { Some(16392) } else { None },
                add_thing_stackpos: v >= 841,
                creatures_oldest_first: v >= 854,
                creature_emblem_and_unpassable: v >= 854,
                attack_sequence: v >= 860,
                pz_icons: v >= 850,
                talk_modes_840: v >= 840,
                talk_modes_1055: false,
                gm_actions_len: if v >= 850 {
                    20
                } else if v >= 840 {
                    23
                } else if v >= 800 {
                    32
                } else {
                    0
                },
                quest_log: v >= 790,
                death_dialog: v >= 790,
                npc_channel: v >= 820,
                party_shared_exp_shields: v >= 810,
                party_channel: v >= 840,
                name_reports: v >= 855,
                statement_reports: v >= 856,
                statement_reports_everywhere: v >= 860,
                npc_shop_classic: v >= 820,
                tutorial_and_map_marks: v >= 820,
            },
            1098 => Self {
                adler_checksum: true,
                prelogin_challenge: true,
                account_name_login: true,
                session_key_login: true,
                item_mark_byte: true,
                item_animation_byte: true,
                creature_type_byte: true,
                outfit_addons: true,
                outfit_mount: true,
                browse_field: true,
                market: true,
                modal_windows: true,
                unjustified_points: true,
                store: true,
                speed_halved: true,
                stats_u64_experience: true,
                stats_capacity_u32: true,
                skills_u16: true,
                icons_u16: true,
                icon_strengthened: true,
                move_creature_self_packet: true,
                known_creature_limit: 1300,
                self_appear_opcode: 0x17,
                initial_buffer_position: 8,
                xtea_length_slack: 6,
                hotkey_object_use: true,
                monster_invis_removes_from_tile: true,
                first_packet_rsa_offsets: None,
                challenge_echo_inline: false,
                max_outer_frame_len: None,
                add_thing_stackpos: true,
                creatures_oldest_first: true, // 10.98 client 0x571ee0
                creature_emblem_and_unpassable: false,
                attack_sequence: true, // 0x421370, 0x421550 (sent), 0xA3 reads a u32
                pz_icons: true,
                talk_modes_840: false,
                talk_modes_1055: true,
                gm_actions_len: 0,
                quest_log: true,    // the layout of 8.60
                death_dialog: true, // `u8 kind; u8 percent` (0x42a060)
                npc_channel: true,
                party_shared_exp_shields: true,
                party_channel: true,
                name_reports: true,
                statement_reports: true,
                statement_reports_everywhere: true,
                npc_shop_classic: false, // its own shop layout
                tutorial_and_map_marks: true,
            },
            other => unreachable!("unsupported protocol version {other}"),
        }
    }
}

/// Parse `clientVersion` / `TFS_PROTOCOL_VERSION` after range check.
pub fn protocol_version_from_raw(raw: i64) -> Result<ProtocolVersion, String> {
    if raw < 0 || raw > i64::from(u16::MAX) {
        return Err(format!("clientVersion out of range: {raw}"));
    }
    ProtocolVersion::try_from(raw as u16)
}

/// Like [`protocol_version_from_raw`] but maps integer conversion failure to a message.
pub fn protocol_version_from_u16(raw: u16) -> Result<ProtocolVersion, String> {
    ProtocolVersion::try_from(raw)
}

/// Helper for config paths that use `i64` then cast.
pub fn protocol_version_from_i64(raw: i64) -> Result<ProtocolVersion, String> {
    protocol_version_from_raw(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_supported_versions() {
        for v in [
            ProtocolVersion::V772,
            ProtocolVersion::V800,
            ProtocolVersion::V860,
            ProtocolVersion::V1098,
        ] {
            let round = ProtocolVersion::try_from(v.raw()).expect("supported version");
            assert_eq!(round, v);
        }
    }

    #[test]
    fn unsupported_version_rejected() {
        assert!(ProtocolVersion::try_from(861).is_err());
        assert!(ProtocolVersion::try_from(810).is_err());
    }

    #[test]
    fn known_creature_limit_is_era_tuned() {
        assert_eq!(ProtocolVersion::V772.caps().known_creature_limit, 150);
        assert_eq!(ProtocolVersion::V800.caps().known_creature_limit, 150);
        assert_eq!(ProtocolVersion::V1098.caps().known_creature_limit, 1300);
    }

    #[test]
    fn hotkey_object_use_starts_at_780() {
        assert!(!ProtocolVersion::V772.caps().hotkey_object_use);
        assert!(ProtocolVersion::V800.caps().hotkey_object_use);
        assert!(ProtocolVersion::V1098.caps().hotkey_object_use);
    }

    #[test]
    fn monster_invis_tile_remove_starts_at_841() {
        assert!(!ProtocolVersion::V772.caps().monster_invis_removes_from_tile);
        assert!(!ProtocolVersion::V800.caps().monster_invis_removes_from_tile);
        assert!(ProtocolVersion::V860.caps().monster_invis_removes_from_tile);
        assert!(
            ProtocolVersion::V1098
                .caps()
                .monster_invis_removes_from_tile
        );
    }

    #[test]
    fn caps_860_match_the_real_client() {
        let c = ProtocolVersion::V860.caps();
        assert!(c.adler_checksum && c.prelogin_challenge && c.account_name_login);
        assert!(!c.session_key_login && c.challenge_echo_inline);
        assert_eq!(c.first_packet_rsa_offsets, Some((9, 21)));
        assert_eq!(c.initial_buffer_position, 8);
        assert_eq!(c.max_outer_frame_len, Some(16392));
        assert!(c.outfit_addons && !c.outfit_mount && c.icons_u16 && c.stats_capacity_u32);
        assert!(!c.skills_u16 && !c.stats_u64_experience && !c.speed_halved);
        assert!(!c.item_mark_byte && !c.item_animation_byte && !c.creature_type_byte);
        assert!(c.add_thing_stackpos && c.creature_emblem_and_unpassable && c.attack_sequence);
        assert!(c.creatures_oldest_first);
        assert_eq!(c.gm_actions_len, 20);
        assert_eq!(c.self_appear_opcode, 0x0A);
        assert!(c.npc_shop_classic && c.tutorial_and_map_marks && c.icon_strengthened);
    }

    #[test]
    fn caps_772_and_800_unchanged_by_860_fields() {
        for v in [ProtocolVersion::V772, ProtocolVersion::V800] {
            let c = v.caps();
            assert!(!c.adler_checksum && !c.prelogin_challenge && !c.account_name_login);
            assert_eq!(c.initial_buffer_position, 4);
            assert_eq!(c.xtea_length_slack, 4);
            assert_eq!(c.first_packet_rsa_offsets, None);
            assert_eq!(c.max_outer_frame_len, None);
            assert!(!c.add_thing_stackpos && !c.creature_emblem_and_unpassable);
            assert!(!c.creatures_oldest_first);
            assert!(!c.attack_sequence && !c.challenge_echo_inline);
            assert!(!c.npc_shop_classic && !c.tutorial_and_map_marks && !c.icon_strengthened);
        }
        assert_eq!(ProtocolVersion::V772.caps().gm_actions_len, 0);
        assert_eq!(ProtocolVersion::V800.caps().gm_actions_len, 32);
        assert!(!ProtocolVersion::V772.caps().outfit_addons);
        assert!(ProtocolVersion::V800.caps().outfit_addons);
        assert!(!ProtocolVersion::V772.caps().quest_log);
        assert!(
            ProtocolVersion::V800.caps().quest_log && ProtocolVersion::V800.caps().death_dialog
        );
    }
}
