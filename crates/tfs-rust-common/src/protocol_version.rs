//! Protocol version and wire capability flags.
//!
//! C++ reference: 7.72 `gameserver/src/protocolgame.cpp`, `networkmessage.cpp`;
//! 8.0 `800src/protocolgame.cpp` (classic layouts; OT mount/wings omitted);
//! 10.98 repo-root `src/protocolgame.cpp`, `networkmessage.cpp`.

use std::fmt;

/// Supported Tibia client protocol version (e.g. 772 = 7.72, 800 = 8.0, 1098 = 10.98).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProtocolVersion(u16);

impl ProtocolVersion {
    pub const V772: Self = Self(772);
    pub const V800: Self = Self(800);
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
            1098 => Ok(Self::V1098),
            other => Err(format!(
                "unsupported clientVersion `{other}` (supported: 772, 800, 1098)"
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
    /// back with `0x6A`. Off below protocol 780: 772 restores `OrgOutfit` and
    /// sends an outfit packet (`crmain.cc:636-641`). From 780 the client no
    /// longer receives the sprite (`800src/player.h` `sendCreatureChangeVisible`;
    /// `map.cpp` `moveCreature` skips the step when `canSeeCreature` is false).
    /// Players stay on the empty-outfit `0x8E` path in every version.
    pub monster_invis_removes_from_tile: bool,
}

impl ProtocolCaps {
    pub fn for_version(version: ProtocolVersion) -> Self {
        match version.raw() {
            // 800 is the 772 frame with outfit addons and u16 icons (`800src/protocolgame.cpp`
            // `AddOutfit` ~2386, `sendIcons` ~1331). No mount byte.
            772 | 800 => Self {
                adler_checksum: false,
                prelogin_challenge: false,
                account_name_login: false,
                session_key_login: false,
                item_mark_byte: false,
                item_animation_byte: false,
                creature_type_byte: false,
                outfit_addons: version.raw() == 800,
                outfit_mount: false,
                speed_halved: false,
                stats_u64_experience: false,
                stats_capacity_u32: false,
                skills_u16: false,
                icons_u16: version.raw() == 800,
                move_creature_self_packet: false,
                known_creature_limit: 150,
                self_appear_opcode: 0x0A,
                initial_buffer_position: 4,
                xtea_length_slack: 4,
                hotkey_object_use: version.raw() >= 780,
                monster_invis_removes_from_tile: version.raw() >= 780,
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
                speed_halved: true,
                stats_u64_experience: true,
                stats_capacity_u32: true,
                skills_u16: true,
                icons_u16: true,
                move_creature_self_packet: true,
                known_creature_limit: 1300,
                self_appear_opcode: 0x17,
                initial_buffer_position: 8,
                xtea_length_slack: 6,
                hotkey_object_use: true,
                monster_invis_removes_from_tile: version.raw() >= 780,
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
            ProtocolVersion::V1098,
        ] {
            let round = ProtocolVersion::try_from(v.raw()).expect("supported version");
            assert_eq!(round, v);
        }
    }

    #[test]
    fn unsupported_version_rejected() {
        assert!(ProtocolVersion::try_from(860).is_err());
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
    fn monster_invis_tile_remove_starts_at_780() {
        assert!(!ProtocolVersion::V772.caps().monster_invis_removes_from_tile);
        assert!(ProtocolVersion::V800.caps().monster_invis_removes_from_tile);
        assert!(
            ProtocolVersion::V1098
                .caps()
                .monster_invis_removes_from_tile
        );
    }
}
