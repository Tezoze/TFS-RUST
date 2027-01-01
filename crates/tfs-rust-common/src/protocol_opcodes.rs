//! Client → game and game → client opcode bytes (game protocol).
//!
//! Per-version opcode tables (Phase A2 — `docs/PROTOCOL_VERSIONING.md` §2.7, §4.3).
//! C++ reference:
//! - **1098** (canonical here): repo-root `src/protocolgame.cpp` — `parsePacket` (incoming),
//!   `ProtocolGame::send*` (outgoing).
//! - **772**: `gameserver/src/protocolgame.cpp` `parsePacket` (incoming switch ~L466–528) — sole
//!   wire authority for 7.72. Byte values for *shared* commands are identical across both eras; only
//!   a handful diverge (rule-violation block) or are era-exclusive (see grouping below).

use crate::protocol_version::ProtocolVersion;

/// First byte of an **incoming** game packet (client → server).
///
/// Byte values are shared between 772 and 1098 **unless** marked otherwise. Era-exclusive opcodes are
/// grouped at the end. Use [`client::is_supported`] to gate dispatch by the connection's version.
pub mod client {
    /// OTClient `ClientEnterGame` / `sendEnterGame` (e.g. `protocolgamesend.cpp`). Single-byte, no payload.
    /// TFS 1.4.2 `ProtocolGame::parsePacket`: no `case 0x0F` when `player` is set — falls through to `default` (no-op).
    pub const ENTER_GAME: u8 = 0x0F;
    pub const LOGOUT: u8 = 0x14;
    pub const PING_BACK: u8 = 0x1D;
    pub const PING: u8 = 0x1E;
    pub const EXTENDED_OPCODE: u8 = 0x32;
    pub const AUTO_WALK: u8 = 0x64;
    pub const MOVE_NORTH: u8 = 0x65;
    pub const MOVE_EAST: u8 = 0x66;
    pub const MOVE_SOUTH: u8 = 0x67;
    pub const MOVE_WEST: u8 = 0x68;
    pub const STOP_AUTO_WALK: u8 = 0x69;
    pub const MOVE_NORTHEAST: u8 = 0x6A;
    pub const MOVE_SOUTHEAST: u8 = 0x6B;
    pub const MOVE_SOUTHWEST: u8 = 0x6C;
    pub const MOVE_NORTHWEST: u8 = 0x6D;
    pub const TURN_NORTH: u8 = 0x6F;
    pub const TURN_EAST: u8 = 0x70;
    pub const TURN_SOUTH: u8 = 0x71;
    pub const TURN_WEST: u8 = 0x72;
    pub const EQUIP_OBJECT: u8 = 0x77;
    pub const THROW: u8 = 0x78;
    pub const LOOK_IN_SHOP: u8 = 0x79;
    pub const PURCHASE: u8 = 0x7A;
    pub const SALE: u8 = 0x7B;
    pub const CLOSE_SHOP: u8 = 0x7C;
    pub const REQUEST_TRADE: u8 = 0x7D;
    pub const LOOK_IN_TRADE: u8 = 0x7E;
    pub const ACCEPT_TRADE: u8 = 0x7F;
    pub const CLOSE_TRADE: u8 = 0x80;
    pub const USE_ITEM: u8 = 0x82;
    pub const USE_ITEM_EX: u8 = 0x83;
    pub const USE_WITH_CREATURE: u8 = 0x84;
    pub const ROTATE_ITEM: u8 = 0x85;
    pub const CLOSE_CONTAINER: u8 = 0x87;
    pub const UP_ARROW_CONTAINER: u8 = 0x88;
    pub const TEXT_WINDOW: u8 = 0x89;
    pub const HOUSE_WINDOW: u8 = 0x8A;
    pub const WRAP_ITEM: u8 = 0x8B;
    pub const LOOK_AT: u8 = 0x8C;
    pub const LOOK_IN_BATTLE_LIST: u8 = 0x8D;
    pub const JOIN_AGGRESSION: u8 = 0x8E;
    pub const SAY: u8 = 0x96;
    pub const REQUEST_CHANNELS: u8 = 0x97;
    pub const OPEN_CHANNEL: u8 = 0x98;
    pub const CLOSE_CHANNEL: u8 = 0x99;
    pub const OPEN_PRIVATE_CHANNEL: u8 = 0x9A;
    pub const CLOSE_NPC_CHANNEL: u8 = 0x9E;
    pub const FIGHT_MODES: u8 = 0xA0;
    pub const ATTACK: u8 = 0xA1;
    pub const FOLLOW: u8 = 0xA2;
    pub const PARTY_INVITE: u8 = 0xA3;
    pub const PARTY_JOIN: u8 = 0xA4;
    pub const PARTY_REVOKE_INVITE: u8 = 0xA5;
    pub const PARTY_PASS_LEADERSHIP: u8 = 0xA6;
    pub const PARTY_LEAVE: u8 = 0xA7;
    pub const PARTY_SHARE_EXPERIENCE: u8 = 0xA8;
    pub const CREATE_PRIVATE_CHANNEL: u8 = 0xAA;
    pub const CHANNEL_INVITE: u8 = 0xAB;
    pub const CHANNEL_EXCLUDE: u8 = 0xAC;
    pub const CANCEL_ATTACK_AND_FOLLOW: u8 = 0xBE;
    pub const UPDATE_TILE: u8 = 0xC9;
    pub const UPDATE_CONTAINER: u8 = 0xCA;
    pub const BROWSE_FIELD: u8 = 0xCB;
    pub const SEEK_IN_CONTAINER: u8 = 0xCC;
    pub const REQUEST_OUTFIT: u8 = 0xD2;
    pub const SET_OUTFIT: u8 = 0xD3;
    pub const TOGGLE_MOUNT: u8 = 0xD4;
    pub const VIP_ADD: u8 = 0xDC;
    pub const VIP_REMOVE: u8 = 0xDD;
    pub const VIP_EDIT: u8 = 0xDE;
    pub const BUG_REPORT: u8 = 0xE6;
    pub const THANK_YOU: u8 = 0xE7;
    pub const DEBUG_ASSERT: u8 = 0xE8;
    pub const QUEST_LOG: u8 = 0xF0;
    pub const QUEST_LINE: u8 = 0xF1;
    pub const RULE_VIOLATION_REPORT: u8 = 0xF2;
    pub const GET_OBJECT_INFO: u8 = 0xF3;
    pub const MARKET_LEAVE: u8 = 0xF4;
    pub const MARKET_BROWSE: u8 = 0xF5;
    pub const MARKET_CREATE_OFFER: u8 = 0xF6;
    pub const MARKET_CANCEL_OFFER: u8 = 0xF7;
    pub const MARKET_ACCEPT_OFFER: u8 = 0xF8;
    pub const MODAL_WINDOW_ANSWER: u8 = 0xF9;
    pub const GIFT_COINS: u8 = 0xEF;
    pub const STORE_OPEN: u8 = 0xFA;
    pub const STORE_BROWSE: u8 = 0xFB;
    pub const STORE_BUY: u8 = 0xFC;
    pub const STORE_HISTORY: u8 = 0xFD;
    pub const STORE_HISTORY_PAGE: u8 = 0xFE;

    /// What only the 10.98 client sends and this server has no use for: the client's frame
    /// statistics, two channel-name strings, and which offer of the Store is looked at (names
    /// from the client; senders 0x41bf30, 0x420c20, 0x4265d0). They are read and dropped.
    pub const NOT_USED_V1098: &[u8] = &[0x1F, 0x9B, 0x9C, 0xE9];

    /// 7.72-only incoming opcodes (`gameserver/src/protocolgame.cpp` `parsePacket` ~L504–506).
    /// 10.98 collapses the rule-violation flow into a single [`RULE_VIOLATION_REPORT`] (`0xF2`).
    pub mod v772 {
        pub const PROCESS_RULE_VIOLATION_REPORT: u8 = 0x9B;
        pub const CLOSE_RULE_VIOLATION_REPORT: u8 = 0x9C;
        pub const CANCEL_RULE_VIOLATION_REPORT: u8 = 0x9D;
        /// `CL_CMD_RULE_VIOLATION` — same byte as 1098 `THANK_YOU`.
        pub const RULE_VIOLATION: u8 = 0xE7;
    }

    /// Every incoming opcode the 10.98 client protocol dispatches (repo-root `src/protocolgame.cpp`
    /// `parsePacket`). This is the canonical 10.98 set; `0x0F` (ENTER_GAME) falls through to the
    /// default no-op in C++ but is parsed here as a semantic `EnterGame`.
    const SUPPORTED_V1098: &[u8] = &[
        ENTER_GAME,
        LOGOUT,
        PING_BACK,
        PING,
        EXTENDED_OPCODE,
        AUTO_WALK,
        MOVE_NORTH,
        MOVE_EAST,
        MOVE_SOUTH,
        MOVE_WEST,
        STOP_AUTO_WALK,
        MOVE_NORTHEAST,
        MOVE_SOUTHEAST,
        MOVE_SOUTHWEST,
        MOVE_NORTHWEST,
        TURN_NORTH,
        TURN_EAST,
        TURN_SOUTH,
        TURN_WEST,
        EQUIP_OBJECT,
        THROW,
        LOOK_IN_SHOP,
        PURCHASE,
        SALE,
        CLOSE_SHOP,
        REQUEST_TRADE,
        LOOK_IN_TRADE,
        ACCEPT_TRADE,
        CLOSE_TRADE,
        USE_ITEM,
        USE_ITEM_EX,
        USE_WITH_CREATURE,
        ROTATE_ITEM,
        CLOSE_CONTAINER,
        UP_ARROW_CONTAINER,
        TEXT_WINDOW,
        HOUSE_WINDOW,
        WRAP_ITEM,
        LOOK_AT,
        LOOK_IN_BATTLE_LIST,
        JOIN_AGGRESSION,
        SAY,
        REQUEST_CHANNELS,
        OPEN_CHANNEL,
        CLOSE_CHANNEL,
        OPEN_PRIVATE_CHANNEL,
        CLOSE_NPC_CHANNEL,
        FIGHT_MODES,
        ATTACK,
        FOLLOW,
        PARTY_INVITE,
        PARTY_JOIN,
        PARTY_REVOKE_INVITE,
        PARTY_PASS_LEADERSHIP,
        PARTY_LEAVE,
        PARTY_SHARE_EXPERIENCE,
        CREATE_PRIVATE_CHANNEL,
        CHANNEL_INVITE,
        CHANNEL_EXCLUDE,
        CANCEL_ATTACK_AND_FOLLOW,
        UPDATE_TILE,
        UPDATE_CONTAINER,
        BROWSE_FIELD,
        SEEK_IN_CONTAINER,
        REQUEST_OUTFIT,
        SET_OUTFIT,
        TOGGLE_MOUNT,
        VIP_ADD,
        VIP_REMOVE,
        VIP_EDIT,
        BUG_REPORT,
        THANK_YOU,
        DEBUG_ASSERT,
        QUEST_LOG,
        QUEST_LINE,
        RULE_VIOLATION_REPORT,
        GET_OBJECT_INFO,
        MARKET_LEAVE,
        MARKET_BROWSE,
        MARKET_CREATE_OFFER,
        MARKET_CANCEL_OFFER,
        MARKET_ACCEPT_OFFER,
        MODAL_WINDOW_ANSWER,
        GIFT_COINS,
        STORE_OPEN,
        STORE_BROWSE,
        STORE_BUY,
        STORE_HISTORY,
        STORE_HISTORY_PAGE,
    ];

    /// 10.98 opcodes with **no** 7.72 equivalent (`docs/PROTOCOL_VERSIONING.md` §2.7): modern shop,
    /// market, quest-log, mount, equip, wrap, browse/seek-container, VIP-edit, and the `0xF2`
    /// rule-violation report (7.72 uses the [`v772`] trio instead).
    const V772_REMOVED: &[u8] = &[
        EQUIP_OBJECT,
        LOOK_IN_SHOP,
        PURCHASE,
        SALE,
        CLOSE_SHOP,
        WRAP_ITEM,
        JOIN_AGGRESSION,
        CLOSE_NPC_CHANNEL,
        BROWSE_FIELD,
        SEEK_IN_CONTAINER,
        TOGGLE_MOUNT,
        VIP_EDIT,
        THANK_YOU,
        QUEST_LOG,
        QUEST_LINE,
        RULE_VIOLATION_REPORT,
        GET_OBJECT_INFO,
        MARKET_LEAVE,
        MARKET_BROWSE,
        MARKET_CREATE_OFFER,
        MARKET_CANCEL_OFFER,
        MARKET_ACCEPT_OFFER,
        MODAL_WINDOW_ANSWER,
        GIFT_COINS,
        STORE_OPEN,
        STORE_BROWSE,
        STORE_BUY,
        STORE_HISTORY,
        STORE_HISTORY_PAGE,
    ];

    /// Incoming opcodes unique to 7.72 (the [`v772`] rule-violation trio).
    const V772_ADDED: &[u8] = &[
        v772::PROCESS_RULE_VIOLATION_REPORT,
        v772::CLOSE_RULE_VIOLATION_REPORT,
        v772::CANCEL_RULE_VIOLATION_REPORT,
        v772::RULE_VIOLATION,
    ];

    /// Does the 10.98 client protocol dispatch `op`?
    fn is_supported_v1098(op: u8) -> bool {
        SUPPORTED_V1098.contains(&op)
    }

    /// Does the 7.72 client protocol dispatch `op`? Derived from the 10.98 set minus
    /// [`V772_REMOVED`] plus [`V772_ADDED`], matching `gameserver/src/protocolgame.cpp` `parsePacket`.
    fn is_supported_v772(op: u8) -> bool {
        (is_supported_v1098(op) && !V772_REMOVED.contains(&op)) || V772_ADDED.contains(&op)
    }

    /// Is `op` a valid incoming opcode for `version`? Gates dispatch so each era only accepts its own
    /// client packets (`docs/PROTOCOL_VERSIONING.md` §2.7, §4.3). Unknown / unsupported opcodes are
    /// rejected by the caller (`game_parse`).
    pub fn is_supported(op: u8, version: super::ProtocolVersion) -> bool {
        match version.raw() {
            772 => is_supported_v772(op),
            // Classic 8.0 is the 772 set plus the quest log (`0xF0` / `0xF1`), which
            // the 8.00 client added. Market and mount (`800src` OT extras) stay out.
            800 => is_supported_v772(op) || op == QUEST_LOG || op == QUEST_LINE,
            // 8.60 adds the NPC trade window (8.2), close-NPC-channel and the `0xF2` player
            // report. The 7.72 rule-violation trio and `0xE7` stay. Sender list:
            // `docs/860/CLIENT_860_SEND.md` §4 (all 64 send sites of the real client).
            860 => {
                is_supported_v772(op)
                    || matches!(
                        op,
                        QUEST_LOG
                            | QUEST_LINE
                            | LOOK_IN_SHOP
                            | PURCHASE
                            | SALE
                            | CLOSE_SHOP
                            | CLOSE_NPC_CHANNEL
                            | RULE_VIOLATION_REPORT
                    )
            }
            1098 => is_supported_v1098(op) || NOT_USED_V1098.contains(&op),
            _ => false,
        }
    }
}

/// First payload byte of an **outgoing** game packet (server → client), after encryption/checksum framing.
///
/// Most server→client opcode **byte values** are shared between 772 and 1098; the layouts differ
/// (handled per-codec), not the opcode. The exception is the self-appear opcode, which is genuinely
/// version-keyed (`0x0A` in 772 vs `0x17` in 1098) — use [`server::self_appear`].
pub mod server {
    pub const MAP_DESCRIPTION: u8 = 0x64;
    pub const MAGIC_EFFECT: u8 = 0x83;
    /// 7.72 only — `ProtocolGame::sendAnimatedText` (`gameserver/src/protocolgame.cpp` ~1255).
    /// Server→client opcode; unrelated to client→server [`client::USE_WITH_CREATURE`] (`0x84`).
    pub const ANIMATED_TEXT: u8 = 0x84;
    /// `ProtocolGame::sendDistanceShoot` — `gameserver/src/protocolgame.cpp` ~1535;
    /// repo-root `src/protocolgame.cpp` ~2544 (shared opcode + layout).
    pub const DISTANCE_SHOOT: u8 = 0x85;
    pub const CREATURE_HEALTH: u8 = 0x8C;
    /// `ProtocolGame::sendCreatureOutfit` — `0x8E` + creature id + `AddOutfit`.
    /// 772: `gameserver/src/protocolgame.cpp` ~1119; 1098: repo-root `src/protocolgame.cpp`.
    /// Outfit body differs by era (772: no addons/mount); always encode via `ProtocolCodec`.
    pub const CREATURE_OUTFIT: u8 = 0x8E;
    /// `SV_CMD_CREATURE_SPEED` — `sending.cc:1039` `SendCreatureSpeed` (772) /
    /// `src/protocolgame.cpp` `sendChangeSpeed` (1098). 772 sends one `u16` (`GetSpeed()`),
    /// 1098 sends two halved `u16`s (`baseSpeed/2`, `speed/2`).
    pub const CREATURE_SPEED: u8 = 0x8F;
    pub const SEND_PING: u8 = 0x1D;
    pub const SEND_PING_BACK: u8 = 0x1E;
    pub const TEXT_MESSAGE: u8 = 0xB4;
    pub const EXTENDED_OPCODE: u8 = 0x32;
    /// OTCv8 feature list (`ProtocolGame::sendFeatures` / `sendOTCFeatures` — opcode 0x43).
    pub const OTCV8_FEATURES: u8 = 0x43;

    // Chat-channel server→client opcodes (CH-0). Byte values are shared across 772 and 1098;
    // only the *layouts* diverge for `CHANNEL_OPEN` / `CREATE_PRIVATE_CHANNEL` (handled per-codec).
    // 772: `gameserver/src/protocolgame.cpp` `sendChannelsDialog` (~1282), `sendChannel` (~1297),
    //      `sendCreatePrivateChannel` (~1273), `sendClosePrivate` (~1265), `sendOpenPrivateChannel` (~1111).
    // 1098: repo-root `src/protocolgame.cpp` `sendChannelsDialog` (~1687), `sendChannel` (~1702),
    //       `sendCreatePrivateChannel` (~1675), `sendClosePrivate` (~1667), `sendOpenPrivateChannel` (~1296).
    /// `sendChannelsDialog` — channel list dialog. Era-identical layout.
    pub const CHANNELS_DIALOG: u8 = 0xAB;
    /// `sendChannel` — open-channel ack. 1098 appends user/invited name lists; 772 stops after name.
    pub const CHANNEL_OPEN: u8 = 0xAC;
    /// `sendOpenPrivateChannel` — open a private (tell) channel with `receiver`. Era-identical layout.
    pub const OPEN_PRIVATE_CHANNEL: u8 = 0xAD;
    /// `sendCreatePrivateChannel` — ack a newly-created private channel. 1098 appends owner + invited
    /// name lists; 772 stops after the channel name.
    pub const CREATE_PRIVATE_CHANNEL: u8 = 0xB2;
    /// `sendClosePrivate` — close a private channel by id. Era-identical layout.
    pub const CLOSE_PRIVATE: u8 = 0xB3;
    /// 8.55+ answer to a player report (`0xF2` `str text`): the client shows it in green and
    /// ends its report wait (`docs/860/CLIENT_860_RECV.md`, 0x414d70).
    pub const REPORT_ANSWER: u8 = 0xF2;
    /// `ProtocolGame::sendTextWindow` — read-only / writable text dialog (spellbook, letters).
    /// 772: `gameserver/src/protocolgame.cpp:1925`; 1098: `src/protocolgame.cpp:2999`.
    /// Layout differs (772 has no date; 772 `addItem` has no MARK); opcode is shared.
    pub const TEXT_WINDOW: u8 = 0x96;
    /// `ProtocolGame::sendHouseWindow` — house access-list editor.
    /// 772: `gameserver/src/protocolgame.cpp:1937`; 1098: `src/protocolgame.cpp:3012`.
    /// Layout: `0x97 | u8 0x00 | u32 windowTextId | string text`.
    pub const HOUSE_WINDOW: u8 = 0x97;
    /// Own-offer trade window — `ProtocolGame::sendTradeItemRequest` ack.
    /// 772: `gameserver/src/protocolgame.cpp`; 1098: `src/protocolgame.cpp`.
    pub const TRADE_OFFER_OWN: u8 = 0x7D;
    /// Partner-offer trade window — same layout as [`TRADE_OFFER_OWN`].
    pub const TRADE_OFFER_PARTNER: u8 = 0x7E;
    /// Close trade window. Distinct from client [`super::client::CLOSE_TRADE`] (`0x80`).
    pub const CLOSE_TRADE: u8 = 0x7F;
    /// One VIP list line — `ProtocolGame::sendVIP`.
    /// 772: `gameserver/src/protocolgame.cpp` (`guid` + name + online byte).
    /// 1098: `src/protocolgame.cpp` (~3097) adds description / icon / notify / status.
    pub const VIP_ENTRY: u8 = 0xD2;
    /// VIP online status — 1098 `sendVIPStatus` (`guid` + status byte).
    /// 772 login notify is `guid` only (`sendVIP` companion).
    pub const VIP_STATUS: u8 = 0xD3;
    /// 772 VIP logout — `gameserver/src/protocolgame.cpp` `sendVIPLogout` (`guid` only).
    /// Not used on 1098 (status 0 goes out as [`VIP_STATUS`]).
    pub const VIP_LOGOUT: u8 = 0xD4;

    /// Self-appear opcode (`ProtocolGame::sendAddCreature` self branch). Version-keyed:
    /// 772 = `0x0A` (`gameserver/src/protocolgame.cpp`), 1098 = `0x17` (repo-root `src/protocolgame.cpp`).
    /// Sourced from [`ProtocolCaps::self_appear_opcode`](crate::ProtocolCaps) — single source of truth.
    #[inline]
    pub fn self_appear(version: super::ProtocolVersion) -> u8 {
        version.caps().self_appear_opcode
    }
}
