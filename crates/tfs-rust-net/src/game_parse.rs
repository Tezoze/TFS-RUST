//! Decode client → game packets (opcode first byte). Matches `ProtocolGame::parsePacket`.
// C++ reference: 1098 repo-root `src/protocolgame.cpp`; 772 `gameserver/src/protocolgame.cpp`
// (incoming `case 0x..` switch ~L466–528). Opcode support is version-keyed via
// `protocol_opcodes::client::is_supported` (Phase A2).

use tfs_rust_common::ProtocolVersion;
use tfs_rust_common::enums::Direction;
use tfs_rust_common::error::{Result, TfsRustError};
use tfs_rust_common::game_packet::{
    BugReportPayload, GamePacket, RuleViolationPayload, SayPayload, SetOutfitPayload, ThrowPayload,
    UseItemExPayload, UseItemPayload,
};
use tfs_rust_common::protocol_opcodes::client as C;

use crate::NetworkMessage;

/// Read opcode byte and dispatch to structured `GamePacket` for the connection's `version`.
pub fn parse_game_packet(
    msg: &mut NetworkMessage,
    version: ProtocolVersion,
) -> Result<(u8, GamePacket)> {
    let opcode = msg.read_u8()?;
    let packet = parse_game_opcode(opcode, msg, version)?;
    Ok((opcode, packet))
}

/// Parse payload after the opcode byte. Rejects opcodes the active protocol version does not dispatch
/// (`protocol_opcodes::client::is_supported`) so a 772 client cannot drive 1098-only handlers (and
/// vice versa).
pub fn parse_game_opcode(
    opcode: u8,
    msg: &mut NetworkMessage,
    version: ProtocolVersion,
) -> Result<GamePacket> {
    if !C::is_supported(opcode, version) {
        return Err(TfsRustError::Protocol(format!(
            "client game opcode 0x{opcode:02x} not valid for protocol {version}"
        )));
    }
    if version.raw() == 1098 && C::NOT_USED_V1098.contains(&opcode) {
        msg.skip(msg.unread_bytes())?;
        return Ok(GamePacket::NotUsed { opcode });
    }
    match opcode {
        C::ENTER_GAME => Ok(GamePacket::EnterGame),
        C::LOGOUT => Ok(GamePacket::Logout),
        C::PING_BACK => Ok(GamePacket::PingBack),
        C::PING => Ok(GamePacket::Ping),
        C::EXTENDED_OPCODE => parse_extended_opcode(msg),
        C::AUTO_WALK => parse_auto_walk(msg, version),
        C::MOVE_NORTH => Ok(GamePacket::Move(Direction::North)),
        C::MOVE_EAST => Ok(GamePacket::Move(Direction::East)),
        C::MOVE_SOUTH => Ok(GamePacket::Move(Direction::South)),
        C::MOVE_WEST => Ok(GamePacket::Move(Direction::West)),
        C::STOP_AUTO_WALK => Ok(GamePacket::StopAutoWalk),
        C::MOVE_NORTHEAST => Ok(GamePacket::Move(Direction::NorthEast)),
        C::MOVE_SOUTHEAST => Ok(GamePacket::Move(Direction::SouthEast)),
        C::MOVE_SOUTHWEST => Ok(GamePacket::Move(Direction::SouthWest)),
        C::MOVE_NORTHWEST => Ok(GamePacket::Move(Direction::NorthWest)),
        C::TURN_NORTH => Ok(GamePacket::Turn(Direction::North)),
        C::TURN_EAST => Ok(GamePacket::Turn(Direction::East)),
        C::TURN_SOUTH => Ok(GamePacket::Turn(Direction::South)),
        C::TURN_WEST => Ok(GamePacket::Turn(Direction::West)),
        // The 10.98 client adds the item's data byte (0x41cea0); OTClient may leave it out.
        C::EQUIP_OBJECT => {
            let sprite_id = msg.read_u16()?;
            if msg.unread_bytes() > 0 {
                msg.skip(1)?;
            }
            Ok(GamePacket::EquipObject { sprite_id })
        }
        C::THROW => parse_throw(msg),
        C::LOOK_IN_SHOP => Ok(GamePacket::LookInShop {
            item_id: msg.read_u16()?,
            count: msg.read_u8()?,
        }),
        C::PURCHASE => Ok(GamePacket::PlayerPurchase {
            item_id: msg.read_u16()?,
            count: msg.read_u8()?,
            amount: msg.read_u8()?,
            ignore_cap: msg.read_u8()? != 0,
            in_backpacks: msg.read_u8()? != 0,
        }),
        C::SALE => Ok(GamePacket::PlayerSale {
            item_id: msg.read_u16()?,
            count: msg.read_u8()?,
            amount: msg.read_u8()?,
            ignore_equipped: msg.read_u8()? != 0,
        }),
        C::CLOSE_SHOP => Ok(GamePacket::CloseShop),
        C::REQUEST_TRADE => Ok(GamePacket::RequestTrade {
            pos: msg.read_position()?,
            sprite_id: msg.read_u16()?,
            stack_pos: msg.read_u8()?,
            player_id: msg.read_u32()?,
        }),
        C::LOOK_IN_TRADE => Ok(GamePacket::LookInTrade {
            counter_offer: msg.read_u8()? == 0x01,
            index: msg.read_u8()?,
        }),
        C::ACCEPT_TRADE => Ok(GamePacket::AcceptTrade),
        C::CLOSE_TRADE => Ok(GamePacket::CloseTrade),
        C::USE_ITEM => parse_use_item(msg),
        C::USE_ITEM_EX => parse_use_item_ex(msg),
        C::USE_WITH_CREATURE => Ok(GamePacket::UseWithCreature {
            from_pos: msg.read_position()?,
            sprite_id: msg.read_u16()?,
            from_stack_pos: msg.read_u8()?,
            creature_id: msg.read_u32()?,
        }),
        C::ROTATE_ITEM => Ok(GamePacket::RotateItem {
            pos: msg.read_position()?,
            sprite_id: msg.read_u16()?,
            stack_pos: msg.read_u8()?,
        }),
        C::CLOSE_CONTAINER => Ok(GamePacket::CloseContainer {
            cid: msg.read_u8()?,
        }),
        C::UP_ARROW_CONTAINER => Ok(GamePacket::UpArrowContainer {
            cid: msg.read_u8()?,
        }),
        C::TEXT_WINDOW => Ok(GamePacket::TextWindow {
            window_text_id: msg.read_u32()?,
            new_text: read_string_772(msg, version, 4096)?,
        }),
        C::HOUSE_WINDOW => Ok(GamePacket::HouseWindow {
            door_id: msg.read_u8()?,
            house_id: msg.read_u32()?,
            text: read_string_772(msg, version, 4096)?,
        }),
        C::WRAP_ITEM => Ok(GamePacket::WrapItem {
            pos: msg.read_position()?,
            sprite_id: msg.read_u16()?,
            stack_pos: msg.read_u8()?,
        }),
        C::LOOK_AT => {
            let pos = msg.read_position()?;
            msg.skip(2)?; // spriteId
            let stack_pos = msg.read_u8()?;
            Ok(GamePacket::LookAt { pos, stack_pos })
        }
        C::LOOK_IN_BATTLE_LIST => Ok(GamePacket::LookInBattleList {
            creature_id: msg.read_u32()?,
        }),
        // `u32` creature (0x41f360).
        C::JOIN_AGGRESSION => {
            msg.skip(msg.unread_bytes().min(4))?;
            Ok(GamePacket::JoinAggression)
        }
        C::SAY => parse_say(msg, version),
        C::REQUEST_CHANNELS => Ok(GamePacket::RequestChannels),
        C::OPEN_CHANNEL => Ok(GamePacket::OpenChannel {
            channel_id: msg.read_u16()?,
        }),
        C::CLOSE_CHANNEL => Ok(GamePacket::CloseChannel {
            channel_id: msg.read_u16()?,
        }),
        C::OPEN_PRIVATE_CHANNEL => Ok(GamePacket::OpenPrivateChannel {
            receiver: read_string_772(msg, version, 30)?,
        }),
        C::CLOSE_NPC_CHANNEL => Ok(GamePacket::CloseNpcChannel),
        C::FIGHT_MODES => {
            let raw_fight_mode = msg.read_u8()?;
            let raw_chase_mode = msg.read_u8()?;
            let raw_secure_mode = msg.read_u8()?;
            // OTClient v8 may send PVP mode as 4th byte (`GamePVPMode`); official client sends 3.
            let raw_pvp_mode = if msg.unread_bytes() > 0 {
                msg.read_u8()?
            } else {
                0
            };
            Ok(GamePacket::FightModes {
                raw_fight_mode,
                raw_chase_mode,
                raw_secure_mode,
                raw_pvp_mode,
            })
        }
        // C++ reads one `uint32_t`; second read is commented out (`src/protocolgame.cpp` ~1034).
        // The 8.60 client appends a u32 sequence to attack/follow (`CLIENT_860_SEND.md` 0xA1/0xA2).
        C::ATTACK => {
            let creature_id = msg.read_u32()?;
            // OTClient leaves the sequence out on 10.98 unless it has `GameAttackSeq`.
            let sequence = if version.caps().attack_sequence
                && (version.raw() == 860 || msg.unread_bytes() >= 4)
            {
                msg.read_u32()?
            } else {
                0
            };
            Ok(GamePacket::Attack {
                creature_id,
                sequence,
            })
        }
        C::FOLLOW => {
            let creature_id = msg.read_u32()?;
            // OTClient leaves the sequence out on 10.98 unless it has `GameAttackSeq`.
            let sequence = if version.caps().attack_sequence
                && (version.raw() == 860 || msg.unread_bytes() >= 4)
            {
                msg.read_u32()?
            } else {
                0
            };
            Ok(GamePacket::Follow {
                creature_id,
                sequence,
            })
        }
        C::PARTY_INVITE => Ok(GamePacket::PartyInvite {
            target_id: msg.read_u32()?,
        }),
        C::PARTY_JOIN => Ok(GamePacket::PartyJoin {
            target_id: msg.read_u32()?,
        }),
        C::PARTY_REVOKE_INVITE => Ok(GamePacket::PartyRevokeInvite {
            target_id: msg.read_u32()?,
        }),
        C::PARTY_PASS_LEADERSHIP => Ok(GamePacket::PartyPassLeadership {
            target_id: msg.read_u32()?,
        }),
        C::PARTY_LEAVE => Ok(GamePacket::PartyLeave),
        // The 8.60 client sends `u32 active` (`CLIENT_860_SEND.md` 0xA8), the 10.98 client too
        // (0x422510); earlier clients and OTClient a u8.
        C::PARTY_SHARE_EXPERIENCE => Ok(GamePacket::PartyShareExperience {
            active: if version.raw() >= 860 && msg.unread_bytes() >= 4 {
                msg.read_u32()? == 1
            } else {
                msg.read_u8()? == 1
            },
        }),
        C::CREATE_PRIVATE_CHANNEL => Ok(GamePacket::CreatePrivateChannel),
        C::CHANNEL_INVITE => Ok(GamePacket::ChannelInvite {
            name: read_string_772(msg, version, 30)?,
        }),
        C::CHANNEL_EXCLUDE => Ok(GamePacket::ChannelExclude {
            name: read_string_772(msg, version, 30)?,
        }),
        C::CANCEL_ATTACK_AND_FOLLOW => Ok(GamePacket::CancelAttackAndFollow),
        C::UPDATE_TILE => Ok(GamePacket::UpdateTile {
            pos: msg.read_position()?,
        }),
        C::UPDATE_CONTAINER => Ok(GamePacket::UpdateContainer {
            cid: msg.read_u8()?,
        }),
        C::BROWSE_FIELD => Ok(GamePacket::BrowseField {
            pos: msg.read_position()?,
        }),
        C::SEEK_IN_CONTAINER => Ok(GamePacket::SeekInContainer {
            cid: msg.read_u8()?,
            index: msg.read_u16()?,
        }),
        C::REQUEST_OUTFIT => Ok(GamePacket::RequestOutfit),
        C::SET_OUTFIT => parse_set_outfit(msg, version),
        C::TOGGLE_MOUNT => Ok(GamePacket::ToggleMount {
            mount: msg.read_u8()? != 0,
        }),
        C::VIP_ADD => Ok(GamePacket::VipAdd {
            name: read_string_772(msg, version, 30)?,
        }),
        C::VIP_REMOVE => Ok(GamePacket::VipRemove {
            guid: msg.read_u32()?,
        }),
        C::VIP_EDIT => Ok(GamePacket::VipEdit {
            guid: msg.read_u32()?,
            description: msg.read_string()?,
            icon: msg.read_u32()?,
            notify: msg.read_u8()? != 0,
        }),
        C::BUG_REPORT => parse_bug_report(msg, version),
        C::THANK_YOU => {
            if version.raw() >= 1098 {
                // `u32` statement (0x423c70).
                msg.skip(msg.unread_bytes().min(4))?;
                Ok(GamePacket::ThankYou)
            } else {
                Ok(GamePacket::ClassicRuleViolation {
                    name: read_string_772(msg, version, 30)?,
                    reason: msg.read_u8()?,
                    action: msg.read_u8()?,
                    comment: read_string_772(msg, version, 200)?,
                    statement_id: msg.read_u32()?,
                    ip_banishment: msg.read_u8()? != 0,
                })
            }
        }
        C::v772::PROCESS_RULE_VIOLATION_REPORT => Ok(GamePacket::ProcessRuleViolation {
            name: read_string_772(msg, version, 30)?,
        }),
        C::v772::CLOSE_RULE_VIOLATION_REPORT => Ok(GamePacket::RemoveRuleViolation {
            name: read_string_772(msg, version, 30)?,
        }),
        C::v772::CANCEL_RULE_VIOLATION_REPORT => Ok(GamePacket::CancelRuleViolation),
        C::DEBUG_ASSERT => Ok(GamePacket::DebugAssert {
            assert_line: read_string_772(msg, version, 65)?,
            date: read_string_772(msg, version, 27)?,
            description: read_string_772(msg, version, 2049)?,
            comment: read_string_772(msg, version, 513)?,
        }),
        C::QUEST_LOG => Ok(GamePacket::QuestLog),
        C::QUEST_LINE => Ok(GamePacket::QuestLine {
            quest_id: msg.read_u16()?,
        }),
        C::RULE_VIOLATION_REPORT => parse_rule_violation(msg),
        C::GET_OBJECT_INFO => Ok(GamePacket::GetObjectInfo),
        C::MARKET_LEAVE => Ok(GamePacket::MarketLeave),
        C::MARKET_BROWSE => Ok(GamePacket::MarketBrowse {
            browse_id: msg.read_u16()?,
        }),
        C::MARKET_CREATE_OFFER => Ok(GamePacket::MarketCreateOffer {
            offer_type: msg.read_u8()?,
            sprite_id: msg.read_u16()?,
            amount: msg.read_u16()?,
            price: msg.read_u32()?,
            anonymous: msg.read_u8()? != 0,
        }),
        C::MARKET_CANCEL_OFFER => Ok(GamePacket::MarketCancelOffer {
            timestamp: msg.read_u32()?,
            counter: msg.read_u16()?,
        }),
        C::MARKET_ACCEPT_OFFER => Ok(GamePacket::MarketAcceptOffer {
            timestamp: msg.read_u32()?,
            counter: msg.read_u16()?,
            amount: msg.read_u16()?,
        }),
        C::STORE_OPEN => {
            // Which button it was: the Store's own or one that leads to a category.
            let _from = msg.read_u8()?;
            Ok(GamePacket::StoreOpen {
                category: msg.read_string()?,
            })
        }
        C::STORE_BROWSE => {
            let _always_zero = msg.read_u8()?;
            Ok(GamePacket::StoreBrowse {
                category: msg.read_string()?,
            })
        }
        C::STORE_BUY => {
            let offer = msg.read_u32()?;
            let named = msg.read_u8()? == 1;
            Ok(GamePacket::StoreBuy {
                offer: offer.into(),
                new_name: if named {
                    Some(msg.read_string()?)
                } else {
                    None
                },
            })
        }
        C::STORE_HISTORY => Ok(GamePacket::StoreHistory {
            page: 0,
            per_page: msg.read_u8()?,
        }),
        C::STORE_HISTORY_PAGE => Ok(GamePacket::StoreHistory {
            page: msg.read_u32()?.into(),
            per_page: msg.read_u8()?,
        }),
        C::GIFT_COINS => Ok(GamePacket::GiftCoins {
            name: msg.read_string()?,
            amount: msg.read_u32()?.into(),
        }),
        C::MODAL_WINDOW_ANSWER => Ok(GamePacket::ModalWindowAnswer {
            window_id: msg.read_u32()?,
            button: msg.read_u8()?,
            choice: msg.read_u8()?,
        }),
        _ => Err(TfsRustError::Protocol(format!(
            "unknown client game opcode 0x{opcode:02x}"
        ))),
    }
}

fn parse_extended_opcode(msg: &mut NetworkMessage) -> Result<GamePacket> {
    Ok(GamePacket::ExtendedOpcode {
        opcode: msg.read_u8()?,
        buffer: msg.read_string()?,
    })
}

fn parse_auto_walk(msg: &mut NetworkMessage, version: ProtocolVersion) -> Result<GamePacket> {
    let n = msg.read_u8()? as usize;
    let len_invalid = match version.raw() {
        // 7.72 `CGoPath` (`receiving.cc:120-170`) reads `Steps` bytes with no cap; zero steps
        // is a valid packet that only clears the walk.
        772 => msg.unread_bytes() < n,
        // `800src/protocolgame.cpp` `parseAutoWalk` ~734: empty or truncated, no 128 cap.
        800 | 860 | 1098 => n == 0 || msg.unread_bytes() != n,
        other => unreachable!("unsupported protocol version {other}"),
    };
    if len_invalid {
        return Err(TfsRustError::Protocol("invalid auto-walk length".into()));
    }
    let mut raw_dirs = Vec::with_capacity(n);
    for _ in 0..n {
        raw_dirs.push(msg.read_u8()?);
    }
    tracing::debug!(
        version = version.raw(),
        numdirs = n,
        ?raw_dirs,
        "autowalk: parsed packet"
    );
    // C++ reads with `getPreviousByte()` — last queued step is executed first (`protocolgame.cpp` ~857–889).
    let mut path = Vec::with_capacity(n);
    for raw in raw_dirs.into_iter().rev() {
        match raw_dir_to_direction(raw) {
            Ok(dir) => path.push(dir),
            // 7.72 `CGoPath` skips a byte that is not a direction (`default: continue`).
            Err(_) if version.raw() == 772 => {}
            Err(e) => return Err(e),
        }
    }
    tracing::debug!(?path, "autowalk: execution-order path (rev of wire)");
    Ok(GamePacket::AutoWalk { path })
}

fn raw_dir_to_direction(raw: u8) -> Result<Direction> {
    match raw {
        1 => Ok(Direction::East),
        2 => Ok(Direction::NorthEast),
        3 => Ok(Direction::North),
        4 => Ok(Direction::NorthWest),
        5 => Ok(Direction::West),
        6 => Ok(Direction::SouthWest),
        7 => Ok(Direction::South),
        8 => Ok(Direction::SouthEast),
        _ => Err(TfsRustError::Protocol(format!(
            "invalid auto-walk direction {raw}"
        ))),
    }
}

fn parse_use_item(msg: &mut NetworkMessage) -> Result<GamePacket> {
    Ok(GamePacket::UseItem(UseItemPayload {
        pos: msg.read_position()?,
        sprite_id: msg.read_u16()?,
        stack_pos: msg.read_u8()?,
        index: msg.read_u8()?,
    }))
}

fn parse_use_item_ex(msg: &mut NetworkMessage) -> Result<GamePacket> {
    Ok(GamePacket::UseItemEx(UseItemExPayload {
        from_pos: msg.read_position()?,
        from_sprite_id: msg.read_u16()?,
        from_stack_pos: msg.read_u8()?,
        to_pos: msg.read_position()?,
        to_sprite_id: msg.read_u16()?,
        to_stack_pos: msg.read_u8()?,
    }))
}

fn parse_throw(msg: &mut NetworkMessage) -> Result<GamePacket> {
    Ok(GamePacket::Throw(ThrowPayload {
        from_pos: msg.read_position()?,
        sprite_id: msg.read_u16()?,
        from_stack_pos: msg.read_u8()?,
        to_pos: msg.read_position()?,
        count: msg.read_u8()?,
    }))
}

/// `ProtocolGame::parseSetOutfit`.
///
/// - **772:** `lookType` + head/body/legs/feet only (`gameserver/src/protocolgame.cpp` ~790).
/// - **800:** + `lookAddons`, no mount (`800src/protocolgame.cpp` ~769, mount byte omitted).
/// - **1098:** + `lookAddons` + `lookMount` (`src/protocolgame.cpp`).
fn parse_set_outfit(msg: &mut NetworkMessage, version: ProtocolVersion) -> Result<GamePacket> {
    let look_type = msg.read_u16()?;
    let look_head = msg.read_u8()?;
    let look_body = msg.read_u8()?;
    let look_legs = msg.read_u8()?;
    let look_feet = msg.read_u8()?;
    let (look_addons, look_mount) = match version.raw() {
        772 => (0u8, 0u16),
        800 | 860 => (msg.read_u8()?, 0u16),
        1098 => (msg.read_u8()?, msg.read_u16()?),
        other => unreachable!("unsupported protocol version {other}"),
    };
    Ok(GamePacket::SetOutfit(SetOutfitPayload {
        look_type,
        look_head,
        look_body,
        look_legs,
        look_feet,
        look_addons,
        look_mount,
    }))
}

/// Trailing field a `parseSay` packet carries after its speak-class byte.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SayField {
    /// Private message: a length-prefixed receiver name (`msg.getString()`).
    Receiver,
    /// Channel talk: a `uint16_t` channel id (`msg.get<uint16_t>()`).
    Channel,
    /// Local speech (say/whisper/yell/broadcast/unknown): no field before the text.
    None,
}

/// Which trailing field `ProtocolGame::parseSay` reads for `speak_class` under `version`.
///
/// **The `SpeakClasses` enum values differ by era**, so this MUST be version-keyed — the byte
/// that means "channel talk" in 772 (`5`) means "private message" in 1098, and reading the wrong
/// trailing field (string vs. `u16`) desyncs the stream (observed as `EOF reading u16`).
///
/// C++ reference:
/// - 772  `gameserver/src/protocolgame.cpp:919-943` (`parseSay` switch) + `const.h:61-77`:
///   `TALKTYPE_PRIVATE=4`, `TALKTYPE_PRIVATE_RED=11`, `TALKTYPE_RVR_ANSWER=7` → receiver;
///   `TALKTYPE_CHANNEL_Y=5`, `TALKTYPE_CHANNEL_R1=10`, `TALKTYPE_CHANNEL_R2=14` → channel id.
/// - 1098 repo-root `src/protocolgame.cpp:984-1005` + `const.h:163-178`:
///   `TALKTYPE_PRIVATE_TO=5`, `TALKTYPE_PRIVATE_RED_TO=16` → receiver;
///   `TALKTYPE_CHANNEL_Y=7`, `TALKTYPE_CHANNEL_R1=14` → channel id.
fn say_field(speak_class: u8, version: ProtocolVersion) -> SayField {
    match version.raw() {
        // 7.72 `CTalk` (`receiving.c`) also reads an addressee for
        // `TALK_ANONYMOUS_MESSAGE` (15).
        772 => match speak_class {
            4 | 11 | 7 | 15 => SayField::Receiver, // PRIVATE, PRIVATE_RED, RVR_ANSWER, ANONYMOUS
            5 | 10 | 14 => SayField::Channel,      // CHANNEL_Y, CHANNEL_R1, CHANNEL_R2
            _ => SayField::None,
        },
        800 => match speak_class {
            4 | 11 | 7 => SayField::Receiver, // PRIVATE, PRIVATE_RED, RVR_ANSWER
            5 | 10 | 14 => SayField::Channel, // CHANNEL_Y, CHANNEL_R1, CHANNEL_R2
            _ => SayField::None,
        },
        // 8.60 client `0x96` senders (0x4077a0 / 0x407c50 in `CLIENT_860_SEND.md`).
        860 => match speak_class {
            6 | 10 | 14 | 18 => SayField::Receiver, // PRIVATE, GM_ANSWER, GM_MESSAGE, ANONYMOUS_MESSAGE
            7 | 8 | 13 | 17 => SayField::Channel, // CHANNEL_CALL, CHANNEL_MESSAGE, GM/ANON CHANNELCALL
            _ => SayField::None,
        },
        1098 => match speak_class {
            5 | 16 => SayField::Receiver, // PRIVATE_TO, PRIVATE_RED_TO (0x41f9e0)
            7 | 14 => SayField::Channel,  // CHANNEL_Y, CHANNEL_R1
            _ => SayField::None,
        },
        _ => SayField::None,
    }
}

/// 772 `TReadBuffer::readString` into `char X[buf_size]` keeps `buf_size - 1` raw bytes and
/// skips the rest (`utils.cc:290-313`; buffer sizes from rebuild `receiving.c`). Other
/// codecs keep the full string.
fn read_string_772(
    msg: &mut NetworkMessage,
    version: ProtocolVersion,
    buf_size: usize,
) -> Result<String> {
    if version.raw() == 772 {
        msg.read_string_truncated(buf_size)
    } else {
        msg.read_string()
    }
}

fn parse_say(msg: &mut NetworkMessage, version: ProtocolVersion) -> Result<GamePacket> {
    let wire_class = msg.read_u8()?;
    let is_772 = version.raw() == 772;
    let mut channel_id = 0u16;
    let mut receiver = String::new();

    // The trailing field depends on both the speak class AND the protocol era (see `say_field`).
    match say_field(wire_class, version) {
        // 772 `CTalk` reads the addressee into `char Addressee[30]` (`receiving.cc:786`).
        SayField::Receiver if is_772 => receiver = msg.read_string_truncated(30)?,
        SayField::Receiver => receiver = msg.read_string()?,
        SayField::Channel => channel_id = msg.read_u16()?,
        SayField::None => {}
    }

    // 772 `CTalk` truncates into `char Text[256]` and still processes the command
    // (`receiving.cc:806-807`, `utils.cc:290-313`).
    if is_772 {
        let text = msg.read_string_truncated(256)?;
        return Ok(GamePacket::Say(SayPayload {
            speak_class: wire_class,
            channel_id,
            receiver,
            text,
        }));
    }
    let text = msg.read_string()?;
    // 8.00 / 10.98 `parseSay` drop texts longer than 255 bytes
    // (800 `protocolgame.cpp:896`, 1098 `src/protocolgame.cpp:1007-1009`); the caller
    // logs and keeps reading (`protocol_game.rs:130-133`).
    if text.len() > 255 {
        return Err(TfsRustError::Protocol(
            "parseSay: text exceeds 255-byte limit".into(),
        ));
    }
    // 772 speak classes are what `game_world_chat` switches on. The 8.00 client uses the
    // same numbers; those of the 8.60 and 10.98 clients are mapped back here.
    let speak_class = crate::talk_modes::from_client(wire_class, &version.caps());
    Ok(GamePacket::Say(SayPayload {
        speak_class,
        channel_id,
        receiver,
        text,
    }))
}

/// `0xE6` bug report. The classic clients (7.72, 8.0) send only the text:
/// 772 `CBugReport` (`receiving.cc:1492`) reads one string and logs it with the
/// reporter's own position. 10.98 adds a category byte and, for map bugs, a position.
fn parse_bug_report(msg: &mut NetworkMessage, version: ProtocolVersion) -> Result<GamePacket> {
    const BUG_CATEGORY_MAP: u8 = 0;
    /// TFS `BUG_CATEGORY_OTHER`, handed to `onReportBug` for classic reports.
    const BUG_CATEGORY_OTHER: u8 = 3;
    if version.raw() < 1098 {
        return Ok(GamePacket::BugReport(BugReportPayload {
            category: BUG_CATEGORY_OTHER,
            message: read_string_772(msg, version, 1024)?,
            position: None,
        }));
    }
    let category = msg.read_u8()?;
    let message = msg.read_string()?;
    let position = if category == BUG_CATEGORY_MAP {
        Some(msg.read_position()?)
    } else {
        None
    };
    Ok(GamePacket::BugReport(BugReportPayload {
        category,
        message,
        position,
    }))
}

fn parse_rule_violation(msg: &mut NetworkMessage) -> Result<GamePacket> {
    const REPORT_TYPE_NAME: u8 = 0;
    const REPORT_TYPE_STATEMENT: u8 = 1;

    let report_type = msg.read_u8()?;
    let report_reason = msg.read_u8()?;
    let target_name = msg.read_string()?;
    let comment = msg.read_string()?;
    let mut translation = String::new();
    let mut statement_id: Option<u32> = None;
    match report_type {
        REPORT_TYPE_NAME => {
            translation = msg.read_string()?;
        }
        REPORT_TYPE_STATEMENT => {
            translation = msg.read_string()?;
            statement_id = Some(msg.read_u32()?);
        }
        _ => {}
    }
    Ok(GamePacket::RuleViolationReport(RuleViolationPayload {
        report_type,
        report_reason,
        target_name,
        comment,
        translation,
        statement_id,
    }))
}

#[cfg(test)]
mod tests_860 {
    use super::*;

    fn parse(bytes: &[u8]) -> (GamePacket, usize) {
        let mut msg = NetworkMessage::from_bytes(bytes);
        let (_, p) = parse_game_packet(&mut msg, ProtocolVersion::V860).expect("parse");
        (p, msg.unread_bytes())
    }

    #[test]
    fn attack_and_follow_consume_the_sequence() {
        let (p, left) = parse(&[0xA1, 1, 0, 0, 0x40, 7, 0, 0, 0]);
        assert!(matches!(
            p,
            GamePacket::Attack {
                creature_id: 0x4000_0001,
                sequence: 7
            }
        ));
        assert_eq!(left, 0);
        let (p, left) = parse(&[0xA2, 2, 0, 0, 0x40, 8, 0, 0, 0]);
        assert!(matches!(
            p,
            GamePacket::Follow {
                creature_id: 0x4000_0002,
                sequence: 8
            }
        ));
        assert_eq!(left, 0);
    }

    #[test]
    fn shared_exp_reads_u32() {
        let (p, left) = parse(&[0xA8, 1, 0, 0, 0]);
        assert!(matches!(
            p,
            GamePacket::PartyShareExperience { active: true }
        ));
        assert_eq!(left, 0);
    }

    #[test]
    fn say_private_and_channel_map_back_to_772_classes() {
        // 6 PRIVATE_MESSAGE + receiver "Bob" + text "hi" → 772 PRIVATE (4).
        let (p, _) = parse(&[0x96, 6, 3, 0, b'B', b'o', b'b', 2, 0, b'h', b'i']);
        let GamePacket::Say(s) = p else { panic!() };
        assert_eq!(
            (s.speak_class, s.receiver.as_str(), s.text.as_str()),
            (4, "Bob", "hi")
        );
        // 8 CHANNEL_MESSAGE + channel 5 → 772 CHANNEL_Y (5).
        let (p, _) = parse(&[0x96, 8, 5, 0, 2, 0, b'h', b'i']);
        let GamePacket::Say(s) = p else { panic!() };
        assert_eq!((s.speak_class, s.channel_id), (5, 5));
        // 4 TO_NPC (NPC channel, no receiver or channel id) → core TALK_TO_NPC.
        let (p, left) = parse(&[0x96, 4, 2, 0, b'h', b'i']);
        let GamePacket::Say(s) = p else { panic!() };
        assert_eq!(
            (s.speak_class, s.channel_id, s.text.as_str()),
            (crate::talk_modes::TALK_TO_NPC, 0, "hi")
        );
        assert_eq!(left, 0);
    }

    #[test]
    fn rule_violation_queue_packets() {
        // `CLIENT_860_SEND.md` §4: 0x9B / 0x9C `str name`, 0x9D empty.
        let (p, left) = parse(&[0x9B, 3, 0, b'A', b'n', b'n']);
        assert!(matches!(p, GamePacket::ProcessRuleViolation { ref name } if name == "Ann"));
        assert_eq!(left, 0);
        let (p, left) = parse(&[0x9C, 3, 0, b'A', b'n', b'n']);
        assert!(matches!(p, GamePacket::RemoveRuleViolation { ref name } if name == "Ann"));
        assert_eq!(left, 0);
        let (p, left) = parse(&[0x9D]);
        assert!(matches!(p, GamePacket::CancelRuleViolation));
        assert_eq!(left, 0);
        let (p, left) = parse(&[0x9E]);
        assert!(matches!(p, GamePacket::CloseNpcChannel));
        assert_eq!(left, 0);
        // 0x96 mode 9 GAMEMASTER_REQUEST (text only) → 7.72 6; 11 PLAYER_ANSWER → 8;
        // 10 GAMEMASTER_ANSWER + receiver → 7.
        let (p, _) = parse(&[0x96, 9, 2, 0, b'h', b'i']);
        let GamePacket::Say(s) = p else { panic!() };
        assert_eq!((s.speak_class, s.text.as_str()), (6, "hi"));
        let (p, _) = parse(&[0x96, 11, 2, 0, b'o', b'k']);
        let GamePacket::Say(s) = p else { panic!() };
        assert_eq!((s.speak_class, s.text.as_str()), (8, "ok"));
        let (p, left) = parse(&[0x96, 10, 3, 0, b'A', b'n', b'n', 2, 0, b'o', b'k']);
        let GamePacket::Say(s) = p else { panic!() };
        assert_eq!((s.speak_class, s.receiver.as_str()), (7, "Ann"));
        assert_eq!(left, 0);
    }

    #[test]
    fn set_outfit_reads_addons_without_mount() {
        let (p, left) = parse(&[0xD3, 128, 0, 1, 2, 3, 4, 3]);
        let GamePacket::SetOutfit(o) = p else {
            panic!()
        };
        assert_eq!((o.look_type, o.look_addons, o.look_mount), (128, 3, 0));
        assert_eq!(left, 0);
    }
}
