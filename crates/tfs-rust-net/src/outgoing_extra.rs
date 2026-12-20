//! Additional `ProtocolGame::send*` builders (this repo `src/protocolgame.cpp`).
// Pair with `outgoing.rs` — together cover the full server → client game opcode set.

use tfs_rust_common::{Position, ProtocolVersion};

use crate::NetworkMessage;
use crate::codec::{Codec1098, ItemTemplateArgs, PlayerSkillsWire, PlayerStatsWire};
use crate::creature_encode::OutfitWire;

/// `ProtocolGame::sendChannelsDialog` — channel list dialog (`protocolgame.cpp:1282`), `0xAB`.
///
/// C++ reference: `src/protocolgame.cpp` `ProtocolGame::sendChannelsDialog`.
/// 772 uses u8 for count, 1098 uses u16. This is the 772 version.
pub fn send_channels_dialog_full(channels: &[(u16, String)]) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xAB);
    let n = channels.len().min(u8::MAX as usize) as u8;
    m.write_u8(n);
    for (id, name) in channels.iter().take(n as usize) {
        m.write_u16(*id);
        m.write_string(name);
    }
    m
}

#[allow(deprecated)]
pub use crate::codec::wire::PlayerStats1098;

pub use crate::map_description::send_update_tile;

/// `ProtocolGame::sendAddCreature` self branch — `0x17` (`src/protocolgame.cpp` ~2771–2793).
/// Matches OTClient `parseLogin` / `GameNewSpeedLaw` + 1054/1058 + `GameIngameStore` tail.
#[deprecated(note = "use Codec::encode_self_appear_login")]
pub fn send_self_appear_login(player_id: u32) -> NetworkMessage {
    Codec1098.encode_self_appear_login(player_id, 0x32, false, false)
}

#[inline]
pub fn send_pending_state_entered() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x0A);
    m
}

#[inline]
pub fn send_enter_world() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x0F);
    m
}

pub fn send_fight_modes(fight: u8, chase: u8, secure: u8, pvp: u8) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xA7);
    m.write_u8(fight);
    m.write_u8(chase);
    m.write_u8(secure);
    m.write_u8(pvp);
    m
}

#[deprecated(note = "use Codec::encode_player_stats")]
pub fn send_player_stats_1098(s: &PlayerStatsWire) -> NetworkMessage {
    Codec1098.encode_player_stats(s)
}

/// `GameServerPlayerSkills` opcode `0xA1` — layout for **OTClient v8** with `GameAdditionalSkills` (≥1094).
///
/// `parsePlayerSkills`: one loop `skill = 0 .. lastSkill-1` with `lastSkill = 13` when `GameAdditionalSkills` is on.
/// Core skills 0–6 (Fist…Fishing): `u16` level, `u16` base, `u8` percent. Skills 7–12 (critical / leech): `u16`, `u16` only.
///
/// **Deviation from C++** `AddPlayerSkills` in this repo (~3289): TFS sends 7 core + **7** trailing `(u16,u16)` special rows.
/// OTC 1098 expects **6** extra skills **without** percent in the **same** loop — see `docs/OTCLIENT_INFO.md` §2.
// C++ reference (TFS classic shape): `src/protocolgame.cpp` `ProtocolGame::AddPlayerSkills`
#[deprecated(note = "use Codec::encode_player_skills")]
pub fn send_player_skills_1098(
    levels: &[u16; 7],
    bases: &[u16; 7],
    percents: &[u8; 7],
    additional_levels: &[u16; 6],
    additional_bases: &[u16; 6],
) -> NetworkMessage {
    Codec1098.encode_player_skills(&PlayerSkillsWire {
        levels: *levels,
        bases: *bases,
        percents: *percents,
        additional_levels: *additional_levels,
        additional_bases: *additional_bases,
    })
}

/// `ProtocolGame::sendBasicData` opcode `0x9F` — `0xFF` “known spells” + 255 bytes `0x00..=0xFE`.
// C++ reference: `src/protocolgame.cpp` `ProtocolGame::sendBasicData` (~1564)
#[deprecated(note = "use Codec::encode_basic_data")]
pub fn send_basic_data_1098(
    is_premium: bool,
    premium_ends_at: u32,
    vocation_client_id: u8,
) -> NetworkMessage {
    Codec1098.encode_basic_data(is_premium, premium_ends_at, vocation_client_id)
}

pub fn send_world_light(level: u8, color: u8, access_player: bool) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x82);
    m.write_u8(if access_player { 0xFF } else { level });
    m.write_u8(color);
    m
}

#[deprecated(note = "use Codec::encode_creature_light")]
pub fn send_creature_light(
    creature_id: u32,
    level: u8,
    color: u8,
    access_player: bool,
) -> NetworkMessage {
    Codec1098.encode_creature_light(creature_id, level, color, access_player)
}

/// `ProtocolGame::sendOpenPrivateChannel` — opcode `0xAD` (`gameserver/src/protocolgame.cpp:1111` /
/// `src/protocolgame.cpp:1296`). Era-identical layout: `byte + string receiver`.
pub fn send_open_private_channel(receiver: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(tfs_rust_common::protocol_opcodes::server::OPEN_PRIVATE_CHANNEL);
    m.write_string(receiver);
    m
}

pub fn send_channel_event(channel_id: u16, player_name: &str, event: u8) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xF3);
    m.write_u16(channel_id);
    m.write_string(player_name);
    m.write_u8(event);
    m
}

#[deprecated(note = "use Codec::encode_creature_outfit — 1098 AddOutfit only; crashes 772 clients")]
pub fn send_creature_outfit(creature_id: u32, outfit: &OutfitWire) -> NetworkMessage {
    Codec1098.encode_creature_outfit(creature_id, outfit)
}

pub fn send_creature_walkthrough(creature_id: u32, walkthrough: bool) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x92);
    m.write_u32(creature_id);
    m.write_u8(if walkthrough { 0x00 } else { 0x01 });
    m
}

pub fn send_creature_shield(creature_id: u32, shield: u8) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x91);
    m.write_u32(creature_id);
    m.write_u8(shield);
    m
}

pub fn send_creature_skull(creature_id: u32, skull: u8) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x90);
    m.write_u32(creature_id);
    m.write_u8(skull);
    m
}

pub fn send_creature_type(creature_id: u32, ty: u8) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x95);
    m.write_u32(creature_id);
    m.write_u8(ty);
    m
}

pub fn send_creature_helpers(creature_id: u32, helpers: u16) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x94);
    m.write_u32(creature_id);
    m.write_u16(helpers);
    m
}

/// Prefer [`crate::codec::ProtocolCodec::encode_creature_square`] — era-correct opcodes.
///
/// 1098-only helper kept for callers that already know the era (`0x93` + `0x01` + color).
pub fn send_creature_square(creature_id: u32, color: u8) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x93);
    m.write_u32(creature_id);
    m.write_u8(0x01);
    m.write_u8(color);
    m
}

pub fn send_tutorial(tutorial_id: u8) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xDC);
    m.write_u8(tutorial_id);
    m
}

pub fn send_add_marker(pos: Position, mark_type: u8, desc: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xDD);
    m.write_position(&pos);
    m.write_u8(mark_type);
    m.write_string(desc);
    m
}

/// 8.00 death dialog: `0x28` with no payload opens the client's "You are dead"
/// window (8.00 client decompile; new in 8.00, absent from 7.72).
pub fn send_death_dialog_800() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x28);
    m
}

pub fn send_relogin_window(unfair_fight_reduction: u8) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x28);
    m.write_u8(0x00);
    m.write_u8(unfair_fight_reduction);
    m
}

/// 8.55+ report answer — opcode `0xF2`, `str text` (8.60 client 0x414d70).
pub fn send_report_answer(text: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(tfs_rust_common::protocol_opcodes::server::REPORT_ANSWER);
    m.write_string(text);
    m
}

/// `ProtocolGame::sendClosePrivate` — opcode `0xB3` (`gameserver/src/protocolgame.cpp:1265` /
/// `src/protocolgame.cpp:1667`). Era-identical layout: `byte + u16 channelId`.
pub fn send_close_private(channel_id: u16) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(tfs_rust_common::protocol_opcodes::server::CLOSE_PRIVATE);
    m.write_u16(channel_id);
    m
}

/// `ProtocolGame::sendCreatePrivateChannel` — opcode `0xB2`. **Era-divergent** — use
/// [`Codec::encode_create_private_channel`](crate::codec::Codec::encode_create_private_channel)
/// instead. This 1098-shaped helper is retained only for tests that pin the legacy byte layout; it
/// hardcodes `"self"` as the owner name (the real 1098 path writes `player->getName()`).
#[deprecated(note = "era-divergent — use Codec::encode_create_private_channel")]
pub fn send_create_private_channel(channel_id: u16, name: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(tfs_rust_common::protocol_opcodes::server::CREATE_PRIVATE_CHANNEL);
    m.write_u16(channel_id);
    m.write_string(name);
    m.write_u16(0x01);
    m.write_string("self");
    m.write_u16(0x00);
    m
}

/// `ProtocolGame::sendChannelsDialog` with an empty channel list — opcode `0xAB`, count = 0.
/// Era-identical layout. For the full dialog with a channel list, use
/// [`Codec::encode_channels_dialog`](crate::codec::Codec::encode_channels_dialog) with a
/// populated [`ChannelsDialogWire`](crate::codec::ChannelsDialogWire).
pub fn send_channels_dialog_count() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(tfs_rust_common::protocol_opcodes::server::CHANNELS_DIALOG);
    m.write_u8(0);
    m
}

/// C++ `ProtocolGame::sendCancelTarget` (`src/protocolgame.cpp` ~2497).
pub fn send_cancel_target() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xA3);
    m.write_u32(0);
    m
}

/// C++ `ProtocolGame::sendCancelWalk` (`src/protocolgame.cpp` ~2515).
#[deprecated(note = "use Codec::encode_cancel_walk")]
pub fn send_cancel_walk(direction: u8) -> NetworkMessage {
    Codec1098.encode_cancel_walk(direction)
}

#[deprecated(note = "use Codec::encode_distance_shoot")]
pub fn send_distance_shoot(from: Position, to: Position, shoot_type: u8) -> NetworkMessage {
    use crate::codec::wire::DistanceShootWire;
    Codec1098.encode_distance_shoot(&DistanceShootWire {
        from,
        to,
        shoot_type,
    })
}

pub fn send_fyi_box(message: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x15);
    m.write_string(message);
    m
}

#[deprecated(note = "use Codec::encode_remove_tile_thing")]
pub fn send_remove_tile_thing(pos: Position, stackpos: u8) -> NetworkMessage {
    Codec1098.encode_remove_tile_thing(pos, stackpos)
}

#[deprecated(note = "use Codec::encode_remove_tile_creature_by_id")]
pub fn send_remove_tile_creature_by_id(creature_id: u32) -> NetworkMessage {
    Codec1098.encode_remove_tile_creature_by_id(creature_id)
}

/// C++ `ProtocolGame::sendAddCreature` non-self branch — opcode `0x6A` (`protocolgame.cpp` ~2730).
#[deprecated(note = "use Codec::encode_add_tile_creature")]
pub fn send_add_tile_creature(
    pos: Position,
    stack_pos: u8,
    wire: &crate::creature_encode::AddCreatureWire,
) -> NetworkMessage {
    Codec1098.encode_add_tile_creature(pos, stack_pos, wire)
}

pub fn send_close_container(cid: u8) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x6F);
    m.write_u8(cid);
    m
}

/// `ProtocolGame::sendContainer` — opcode `0x6E` (`src/protocolgame.cpp` ~1751).
/// `write_container_header` must write `addItem` + `addString(name)` (or browse-field bag + name).
/// `write_item` is called once per item in the window (`addItem` each).
#[deprecated(note = "use Codec::encode_container_open")]
#[allow(clippy::too_many_arguments)] // mirrors C++ `ProtocolGame::sendContainer` parameters (parity)
pub fn send_container_open(
    cid: u8,
    capacity: u8,
    has_parent: bool,
    unlocked: bool,
    pagination: bool,
    container_size: u16,
    first_index: u16,
    items_to_send: u8,
    write_container_header: impl FnOnce(&mut NetworkMessage),
    mut write_item: impl FnMut(&mut NetworkMessage),
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x6E);
    m.write_u8(cid);
    write_container_header(&mut m);
    m.write_u8(capacity);
    m.write_u8(u8::from(has_parent));
    m.write_u8(u8::from(unlocked));
    m.write_u8(u8::from(pagination));
    m.write_u16(container_size);
    m.write_u16(first_index);
    if u32::from(first_index) < u32::from(container_size) {
        m.write_u8(items_to_send);
        for _ in 0..items_to_send {
            write_item(&mut m);
        }
    } else {
        m.write_u8(0);
    }
    m
}

/// `ProtocolGame::sendQuestLog` (`800src/protocolgame.cpp` ~1580): `0xF0`, `u16`
/// count, then per started quest `u16 id`, name, `u8 completed`.
pub fn send_quest_log(quests: &[(u16, &str, bool)]) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xF0);
    let n = quests.len().min(u16::MAX as usize);
    m.write_u16(n as u16);
    for &(id, name, completed) in quests.iter().take(n) {
        m.write_u16(id);
        m.write_string(name);
        m.write_u8(u8::from(completed));
    }
    m
}

/// `ProtocolGame::sendQuestLine` (`800src/protocolgame.cpp` ~1597): `0xF1`, `u16`
/// quest id, `u8` count, then per started mission its name and description.
pub fn send_quest_line(quest_id: u16, missions: &[(&str, &str)]) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xF1);
    m.write_u16(quest_id);
    let n = missions.len().min(u8::MAX as usize);
    m.write_u8(n as u8);
    for &(name, desc) in missions.iter().take(n) {
        m.write_string(name);
        m.write_string(desc);
    }
    m
}

pub fn send_close_trade() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(tfs_rust_common::protocol_opcodes::server::CLOSE_TRADE);
    m
}

pub fn send_market_leave() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xF7);
    m
}

/// `ProtocolGame::sendMarketEnter` (`src/protocolgame.cpp` ~1894).
pub fn send_market_enter_full(
    bank_balance: u64,
    player_offer_count: u8,
    depot_wares: &[(u16, u16)],
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xF6);
    m.write_u64(bank_balance);
    m.write_u8(player_offer_count);
    let n = depot_wares.len().min(u16::MAX as usize) as u16;
    m.write_u16(n);
    for &(ware_id, cnt) in depot_wares.iter().take(n as usize) {
        m.write_u16(ware_id);
        m.write_u16(cnt);
    }
    m
}

/// One row on the NPC shop list (`AddShopItem`, `src/protocolgame.cpp` ~3448).
#[derive(Debug, Clone)]
pub struct ShopItemWire {
    pub client_id: u16,
    pub fluid_subtype: u8,
    pub is_fluid: bool,
    pub real_name: String,
    pub weight: u32,
    pub buy_price: u32,
    pub sell_price: u32,
}

/// `ProtocolGame::sendShop` — opcode `0x7A`.
///
/// 8.0 writes `getLiquidColor` (`800src/tools.cpp`), the 8.60 classic window the
/// server fluid type. 7.72 and 10.98 keep `serverFluidToClient`.
pub fn send_shop(
    npc_name: &str,
    items: &[ShopItemWire],
    version: ProtocolVersion,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x7A);
    // 8.60 client (0x40f6a0): no NPC name, `u8 n`, names kept to 34 bytes.
    let classic = version.caps().npc_shop_classic;
    let n = if classic {
        let n = items.len().min(u8::MAX as usize);
        m.write_u8(n as u8);
        n
    } else {
        m.write_string(npc_name);
        let n = items.len().min(u16::MAX as usize);
        m.write_u16(n as u16);
        n
    };
    for it in items.iter().take(n) {
        m.write_u16(it.client_id);
        if it.is_fluid {
            // 8.60 client: the byte is the fluid type itself, 7.72 numbering plus 13 rum,
            // 14 fruit juice, 15 coconut milk, 16 tea, 17 mead. The client keeps it as is
            // (0x40f6a0) and turns it into a sprite colour only when drawing (0x4fec60:
            // 2|10 purple, 5|11 red, 3|4|7|13|16|17 brown, 8|12|14 yellow, 9|15 white,
            // 6 green); look, buy and sell (0x405560/0x405710/0x4058f0) send it back.
            let color = if classic {
                it.fluid_subtype
            } else if version.raw() == 800 {
                crate::codec::liquid_color_800(it.fluid_subtype)
            } else {
                crate::item_encode::server_fluid_to_client(it.fluid_subtype)
            };
            m.write_u8(color);
        } else {
            m.write_u8(0x00);
        }
        m.write_string(&it.real_name);
        m.write_u32(it.weight);
        m.write_u32(it.buy_price);
        m.write_u32(it.sell_price);
    }
    m
}

/// `ProtocolGame::sendCloseShop` — opcode `0x7C`.
pub fn send_close_shop() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x7C);
    m
}

/// `ProtocolGame::sendSaleItemList` — opcode `0x7B`. Pairs are `(client_item_id, count)` per `addItemId`.
///
/// The 8.60 client reads the money as a `u32` (0x40f900); 10.98 as a `u64`.
pub fn send_sale_item_list(
    coins_total: u64,
    sale_counts: &[(u16, u8)],
    version: ProtocolVersion,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x7B);
    if version.caps().npc_shop_classic {
        m.write_u32(coins_total.min(u64::from(u32::MAX)) as u32);
    } else {
        m.write_u64(coins_total);
    }
    let n = sale_counts.len().min(u8::MAX as usize) as u8;
    m.write_u8(n);
    for &(client_id, cnt) in sale_counts.iter().take(n as usize) {
        m.write_u16(client_id);
        m.write_u8(cnt);
    }
    m
}

pub fn send_spell_cooldown(spell_id: u8, time_ms: u32) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xA4);
    m.write_u8(spell_id);
    m.write_u32(time_ms);
    m
}

pub fn send_spell_group_cooldown(group: u8, time_ms: u32) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xA5);
    m.write_u8(group);
    m.write_u32(time_ms);
    m
}

pub fn send_vip_status(guid: u32, status: u8) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(tfs_rust_common::protocol_opcodes::server::VIP_STATUS);
    m.write_u32(guid);
    m.write_u8(status);
    m
}

/// 7.72 stock-client outfit window — `gameserver/src/protocolgame.cpp` `sendOutfitWindow` else-branch.
///
/// `0xC8` + 772 `AddOutfit(current)` + first looktype + last looktype (premium expands the range).
pub fn send_outfit_window_772_classic(
    current: &OutfitWire,
    first_look_type: u16,
    last_look_type: u16,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xC8);
    crate::codec::Codec772.write_outfit(&mut m, current);
    m.write_u16(first_look_type);
    m.write_u16(last_look_type);
    m
}

/// 7.72 OTClient outfit window — named list, no addons (`gameserver` OTClient branch).
pub fn send_outfit_window_772_otclient(
    current: &OutfitWire,
    outfits: &[(u16, &str)],
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xC8);
    crate::codec::Codec772.write_outfit(&mut m, current);
    let noc = outfits.len().min(u8::MAX as usize) as u8;
    m.write_u8(noc);
    for &(look_type, name) in outfits.iter().take(noc as usize) {
        m.write_u16(look_type);
        m.write_string(name);
    }
    m
}

/// Classic 8.0 outfit window — `800src/protocolgame.cpp` `sendOutfitWindow` ~2182.
///
/// Current outfit (with addons, no mount) + named list `(lookType, name, addons)`.
/// No mount list. `send_outfit_window` always writes a mount count and must not
/// be used for this client.
pub fn send_outfit_window_800(current: &OutfitWire, outfits: &[(u16, &str, u8)]) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xC8);
    crate::codec::Codec800.write_outfit(&mut m, current);
    let noc = outfits.len().min(u8::MAX as usize) as u8;
    m.write_u8(noc);
    for &(look_type, name, addons) in outfits.iter().take(noc as usize) {
        m.write_u16(look_type);
        m.write_string(name);
        m.write_u8(addons);
    }
    m
}

/// Most outfits the 8.60 client's outfit window accepts (`AVAILABLE_OUTFITS`).
pub const OUTFIT_WINDOW_MAX_860: usize = 25;

/// 8.60 `0xC8`, from the real client (`docs/860/CLIENT_860_RECV.md`, 0x413d70):
/// the current outfit is always `u16 lookType` + 5 × u8 (no `lookTypeEx` branch, no mount),
/// then `u8 n` with n in 1..=25 (anything else disconnects the client), then
/// n × `{u16 lookType; str name(≤30); u8 addons}`.
///
/// Callers pass at least one outfit; an empty list falls back to the current look so the
/// client never sees n = 0.
pub fn send_outfit_window_860(current: &OutfitWire, outfits: &[(u16, &str, u8)]) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xC8);
    m.write_u16(current.look_type);
    m.write_u8(current.look_head);
    m.write_u8(current.look_body);
    m.write_u8(current.look_legs);
    m.write_u8(current.look_feet);
    m.write_u8(current.look_addons);
    let fallback = [(current.look_type, "Outfit", current.look_addons)];
    let list = if outfits.is_empty() {
        &fallback[..]
    } else {
        outfits
    };
    let n = list.len().min(OUTFIT_WINDOW_MAX_860);
    m.write_u8(n as u8);
    for &(look_type, name, addons) in &list[..n] {
        m.write_u16(look_type);
        m.write_string(truncate_utf8(name, 30));
        m.write_u8(addons);
    }
    m
}

fn truncate_utf8(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// 10.98 `ProtocolGame::sendOutfitWindow` — opcode `0xC8` (`src/protocolgame.cpp` ~3022).
pub fn send_outfit_window(
    current: &OutfitWire,
    outfits: &[(u16, &str, u8)],
    mounts: &[(u16, &str)],
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xC8);
    crate::creature_encode::write_outfit(&mut m, current);
    let noc = outfits.len().min(u8::MAX as usize) as u8;
    m.write_u8(noc);
    for &(look_type, name, addons) in outfits.iter().take(noc as usize) {
        m.write_u16(look_type);
        m.write_string(name);
        m.write_u8(addons);
    }
    let nm = mounts.len().min(u8::MAX as usize) as u8;
    m.write_u8(nm);
    for &(mount_cid, name) in mounts.iter().take(nm as usize) {
        m.write_u16(mount_cid);
        m.write_string(name);
    }
    m
}

pub fn send_house_window(window_text_id: u32, text: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x97);
    m.write_u8(0x00);
    m.write_u32(window_text_id);
    m.write_string(text);
    m
}

/// 772 `SendEditList` (`sending.cc:1136`) — type `1` guest, `2` subowner, `3` door.
pub fn send_edit_list(list_type: u8, id: u32, text: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x97);
    m.write_u8(list_type);
    m.write_u32(id);
    m.write_string(text);
    m
}

pub fn send_supply_used(client_id: u16) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xCE);
    m.write_u16(client_id);
    m
}

pub fn send_kill_tracker_header(monster_name: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xD1);
    m.write_string(monster_name);
    m
}

/// `ProtocolGame::sendTextWindow` with a real item (`src/protocolgame.cpp` ~2966).
pub fn send_text_window_item(
    window_text_id: u32,
    can_write: bool,
    maxlen: u16,
    item_writer: impl FnOnce(&mut NetworkMessage),
    text: &str,
    writer: &str,
    written_date: Option<&str>,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x96);
    m.write_u32(window_text_id);
    item_writer(&mut m);
    if can_write {
        m.write_u16(maxlen);
        m.write_string(text);
    } else {
        m.write_u16(crate::message::wire_string_len(text));
        m.write_string(text);
    }
    if !writer.is_empty() {
        m.write_string(writer);
    } else {
        m.write_u16(0);
    }
    if let Some(d) = written_date {
        m.write_string(d);
    } else {
        m.write_u16(0);
    }
    m
}

/// Second `sendTextWindow` overload — **1098** template item id (`src/protocolgame.cpp` ~2999).
/// 772 clients crash on the extra MARK + date bytes. Use `ProtocolCodec::encode_text_window`.
#[allow(clippy::too_many_arguments)] // mirrors C++ `sendTextWindow` item-template parameters (parity)
pub fn send_text_window_simple_item(
    window_text_id: u32,
    client_id: u16,
    count: u8,
    stackable: bool,
    is_splash_or_fluid: bool,
    is_animation: bool,
    with_description: bool,
    text: &str,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x96);
    m.write_u32(window_text_id);
    crate::item_encode::write_item_template(
        &mut m,
        ItemTemplateArgs {
            client_id,
            count,
            stackable,
            is_splash_or_fluid,
            is_animation,
            with_description,
        },
    );
    m.write_u16(crate::message::wire_string_len(text));
    m.write_string(text);
    m.write_u16(0);
    m.write_u16(0);
    m
}

/// One VIP line (`sendVIP`, `src/protocolgame.cpp` ~3097). Login sends one packet per entry.
pub fn send_vip_entry(
    guid: u32,
    name: &str,
    description: &str,
    icon: u32,
    notify: bool,
    status: u8,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(tfs_rust_common::protocol_opcodes::server::VIP_ENTRY);
    m.write_u32(guid);
    m.write_string(name);
    m.write_string(description);
    m.write_u32(icon.min(10));
    m.write_u8(u8::from(notify));
    m.write_u8(status);
    m
}

#[derive(Debug, Clone)]
pub struct MarketOfferWire {
    pub timestamp: u32,
    pub counter: u16,
    pub amount: u16,
    pub price: u32,
    pub player_name: String,
}

/// `sendMarketBrowseItem` — opcode `0xF9` (`src/protocolgame.cpp` ~1971).
pub fn send_market_browse_item_offers(
    item_client_id: u16,
    buy_offers: &[MarketOfferWire],
    sell_offers: &[MarketOfferWire],
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xF9);
    m.write_u16(item_client_id);
    m.write_u32(buy_offers.len() as u32);
    for o in buy_offers {
        m.write_u32(o.timestamp);
        m.write_u16(o.counter);
        m.write_u16(o.amount);
        m.write_u32(o.price);
        m.write_string(&o.player_name);
    }
    m.write_u32(sell_offers.len() as u32);
    for o in sell_offers {
        m.write_u32(o.timestamp);
        m.write_u16(o.counter);
        m.write_u16(o.amount);
        m.write_u32(o.price);
        m.write_string(&o.player_name);
    }
    m
}

/// `ProtocolGame::sendModalWindow` — opcode `0xFA` (`src/protocolgame.cpp` ~3145).
#[allow(clippy::too_many_arguments)] // mirrors C++ `ProtocolGame::sendModalWindow` parameters (parity)
pub fn send_modal_window(
    id: u32,
    title: &str,
    message: &str,
    buttons: &[(&str, u8)],
    choices: &[(&str, u8)],
    default_escape: u8,
    default_enter: u8,
    priority: bool,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xFA);
    m.write_u32(id);
    m.write_string(title);
    m.write_string(message);
    m.write_u8(buttons.len().min(u8::MAX as usize) as u8);
    for (s, bid) in buttons {
        m.write_string(s);
        m.write_u8(*bid);
    }
    m.write_u8(choices.len().min(u8::MAX as usize) as u8);
    for (s, cid) in choices {
        m.write_string(s);
        m.write_u8(*cid);
    }
    m.write_u8(default_escape);
    m.write_u8(default_enter);
    m.write_u8(u8::from(priority));
    m
}

/// C++ `ProtocolGame::sendCreatureSay` (`src/protocolgame.cpp` ~2427).
pub fn send_creature_say(
    statement_id: u32,
    name: &str,
    level: u16,
    speak_type: u8,
    pos: Position,
    text: &str,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xAA);
    m.write_u32(statement_id);
    m.write_string(name);
    m.write_u16(level);
    m.write_u8(speak_type);
    m.write_position(&pos);
    m.write_string(text);
    m
}

/// C++ `ProtocolGame::sendToChannel` (`src/protocolgame.cpp` ~2455). **Era-divergent** — writes the
/// 1098 layout (`u16 level` after the name). Use
/// [`Codec::encode_to_channel`](crate::codec::ProtocolCodec::encode_to_channel) instead; 772 omits
/// the `level` field (`gameserver/src/protocolgame.cpp:1442`) and writing it desyncs a 772 client.
#[deprecated(note = "era-divergent — use Codec::encode_to_channel")]
pub fn send_to_channel(
    statement_id: u32,
    speaker_name: Option<&str>,
    level: u16,
    speak_type: u8,
    channel_id: u16,
    text: &str,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xAA);
    m.write_u32(statement_id);
    if let Some(n) = speaker_name {
        m.write_string(n);
        m.write_u16(level);
    } else {
        m.write_u32(0);
    }
    m.write_u8(speak_type);
    m.write_u16(channel_id);
    m.write_string(text);
    m
}

/// C++ `ProtocolGame::sendPrivateMessage` (`src/protocolgame.cpp` ~2480). **Era-divergent** — writes
/// the 1098 layout (`u16 level` after the name). Use
/// [`Codec::encode_private_message`](crate::codec::ProtocolCodec::encode_private_message) instead;
/// 772 omits the `level` field (`gameserver/src/protocolgame.cpp:1465`).
#[deprecated(note = "era-divergent — use Codec::encode_private_message")]
pub fn send_private_message_speech(
    statement_id: u32,
    speaker_name: Option<&str>,
    level: u16,
    speak_type: u8,
    text: &str,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xAA);
    m.write_u32(statement_id);
    if let Some(n) = speaker_name {
        m.write_string(n);
        m.write_u16(level);
    } else {
        m.write_u32(0);
    }
    m.write_u8(speak_type);
    m.write_string(text);
    m
}

/// C++ `ProtocolGame::sendChannelMessage` (`src/protocolgame.cpp` ~1730). **Era-divergent** — writes
/// the 1098 layout (`u16 0` author-level after the author). Use
/// [`Codec::encode_channel_message`](crate::codec::ProtocolCodec::encode_channel_message) instead;
/// 772 omits that field (`gameserver/src/protocolgame.cpp:1306`).
#[deprecated(note = "era-divergent — use Codec::encode_channel_message")]
pub fn send_channel_message(author: &str, text: &str, speak: u8, channel: u16) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xAA);
    m.write_u32(0);
    m.write_string(author);
    m.write_u16(0);
    m.write_u8(speak);
    m.write_u16(channel);
    m.write_string(text);
    m
}

pub fn send_icons(icons: u16) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xA2);
    m.write_u16(icons);
    m
}

/// 7.72 status icons — `gameserver/src/protocolgame.cpp` `sendIcons` (~L1318): `0xA2` + **`u8`**
/// (`addByte(static_cast<uint8_t>(icons))`), vs 10.98's `u16`.
pub fn send_icons_classic(icons: u16) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xA2);
    m.write_u8(icons as u8);
    m
}

/// C++ `ProtocolGame::sendCreatureTurn` (`src/protocolgame.cpp` ~2404).
#[deprecated(note = "use Codec::encode_creature_turn")]
pub fn send_creature_turn(
    creature_id: u32,
    stack_pos: u8,
    tile_pos: Position,
    direction: u8,
    can_walkthrough: bool,
) -> NetworkMessage {
    Codec1098.encode_creature_turn(creature_id, stack_pos, tile_pos, direction, can_walkthrough)
}

/// Deprecated stub — use [`ProtocolCodec::encode_trade_item_request`] (name + item list).
#[deprecated(note = "use ProtocolCodec::encode_trade_item_request")]
pub fn send_trade_request(trader: &str, ack: bool) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(if ack {
        tfs_rust_common::protocol_opcodes::server::TRADE_OFFER_OWN
    } else {
        tfs_rust_common::protocol_opcodes::server::TRADE_OFFER_PARTNER
    });
    m.write_string(trader);
    m.write_u8(0);
    m
}

pub fn send_wait_list() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x65);
    m
}

pub fn send_floor_change_up() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xBE);
    m
}

/// `GameServerUnjustifiedStats` (`0xB7`) — OTClient `parseUnjustifiedStats`: **7× `u8`** after opcode.
// C++ bundled in this repo (`protocolgame.cpp`) matches; older stub used 8 bytes and drifted — see `docs/OTCLIENT_INFO.md`.
pub fn send_unjustified_stats_stub() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xB7);
    for _ in 0..7 {
        m.write_u8(0);
    }
    m
}

pub fn send_otc_features_raw() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x43);
    m.write_u16(1);
    m.write_u8(68);
    m.write_u8(1);
    m
}

pub fn send_market_detail_stub(item_id: u16) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xF8);
    m.write_u16(item_id);
    m
}

pub fn send_loot_stats_stub(creature_name: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xCF);
    m.write_u16(100);
    m.write_u8(0xFF);
    m.write_u8(0);
    m.write_string(creature_name);
    m
}

pub fn send_combat_analyzer_stub() -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xB6);
    m.write_u8(0);
    m.write_u32(0);
    m.write_u8(0);
    m.write_string("");
    m
}

/// Empty inventory slot (`sendInventoryItem` with `item == nullptr`).
pub fn send_inventory_slot_empty(slot: u8) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x79);
    m.write_u8(slot);
    m
}

/// C++ `sendAddTileItem` with template `addItem` (`src/protocolgame.cpp` ~2605).
#[deprecated(note = "use Codec::encode_add_tile_item")]
#[allow(clippy::too_many_arguments)] // mirrors C++ `sendAddTileItem` item-template parameters (parity)
pub fn send_add_tile_item_template(
    pos: Position,
    stack_pos: u8,
    client_id: u16,
    count: u8,
    stackable: bool,
    is_splash_or_fluid: bool,
    is_animation: bool,
    with_description: bool,
) -> NetworkMessage {
    Codec1098.encode_add_tile_item(
        pos,
        stack_pos,
        ItemTemplateArgs {
            client_id,
            count,
            stackable,
            is_splash_or_fluid,
            is_animation,
            with_description,
        },
    )
}

/// C++ `sendUpdateTileItem` template path (`src/protocolgame.cpp` ~2619).
#[deprecated(note = "use Codec::encode_update_tile_item")]
#[allow(clippy::too_many_arguments)] // mirrors C++ `sendUpdateTileItem` item-template parameters (parity)
pub fn send_update_tile_item_template(
    pos: Position,
    stack_pos: u8,
    client_id: u16,
    count: u8,
    stackable: bool,
    is_splash_or_fluid: bool,
    is_animation: bool,
    with_description: bool,
) -> NetworkMessage {
    Codec1098.encode_update_tile_item(
        pos,
        stack_pos,
        ItemTemplateArgs {
            client_id,
            count,
            stackable,
            is_splash_or_fluid,
            is_animation,
            with_description,
        },
    )
}

/// C++ `sendInventoryItem` with item (`src/protocolgame.cpp` ~2896).
#[deprecated(note = "use Codec::encode_inventory_item")]
pub fn send_inventory_item_template(
    slot: u8,
    client_id: u16,
    count: u8,
    stackable: bool,
    is_splash_or_fluid: bool,
    is_animation: bool,
    with_description: bool,
) -> NetworkMessage {
    Codec1098.encode_inventory_item(
        slot,
        ItemTemplateArgs {
            client_id,
            count,
            stackable,
            is_splash_or_fluid,
            is_animation,
            with_description,
        },
    )
}

/// `sendInventoryItem` with live `addItem(const Item*)` (`src/networkmessage.cpp` L117+).
#[allow(clippy::too_many_arguments)] // mirrors C++ live `addItem` inventory parameters (parity)
pub fn send_inventory_item_live(
    slot: u8,
    client_id: u16,
    count: u8,
    stackable: bool,
    is_splash_or_fluid: bool,
    is_animation: bool,
    with_description: bool,
    description: &str,
    duration_pickup: Option<(u32, u8)>,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0x78);
    m.write_u8(slot);
    crate::item_encode::write_item_live(
        &mut m,
        client_id,
        count,
        stackable,
        is_splash_or_fluid,
        is_animation,
        with_description,
        description,
        duration_pickup,
    );
    m
}

/// C++ `sendChannel` with no user lists — opcode `0xAC`. **Era-divergent** — use
/// [`Codec::encode_channel_open`](crate::codec::Codec::encode_channel_open) instead. This
/// 1098-shaped helper (empty `users` / `invited` counts) is retained only for tests; the 772 codec
/// omits the trailing user-list counts entirely.
#[deprecated(note = "era-divergent — use Codec::encode_channel_open")]
pub fn send_channel_open(channel_id: u16, channel_name: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(tfs_rust_common::protocol_opcodes::server::CHANNEL_OPEN);
    m.write_u16(channel_id);
    m.write_string(channel_name);
    m.write_u16(0);
    m.write_u16(0);
    m
}

/// `sendTextMessage` default branch — type + text only (`src/protocolgame.cpp` ~1583).
pub fn send_text_message_simple(message_type: u8, text: &str) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xB4);
    m.write_u8(message_type);
    m.write_string(text);
    m
}

/// Damage-style `sendTextMessage` (`MESSAGE_DAMAGE_DEALT` etc.).
pub fn send_text_message_damage(
    message_type: u8,
    pos: Position,
    primary_value: u32,
    primary_color: u8,
    secondary_value: u32,
    secondary_color: u8,
    text: &str,
) -> NetworkMessage {
    let mut m = NetworkMessage::new();
    m.write_u8(0xB4);
    m.write_u8(message_type);
    m.write_position(&pos);
    m.write_u32(primary_value);
    m.write_u8(primary_color);
    m.write_u32(secondary_value);
    m.write_u8(secondary_color);
    m.write_string(text);
    m
}

#[deprecated(note = "use Codec::encode_add_container_item")]
#[allow(clippy::too_many_arguments)] // mirrors C++ `sendAddContainerItem` item-template parameters (parity)
pub fn send_add_container_item_template(
    cid: u8,
    slot: u16,
    client_id: u16,
    count: u8,
    stackable: bool,
    is_splash_or_fluid: bool,
    is_animation: bool,
    with_description: bool,
) -> NetworkMessage {
    Codec1098.encode_add_container_item(
        cid,
        slot,
        ItemTemplateArgs {
            client_id,
            count,
            stackable,
            is_splash_or_fluid,
            is_animation,
            with_description,
        },
    )
}

#[deprecated(note = "use Codec::encode_update_container_item")]
#[allow(clippy::too_many_arguments)] // mirrors C++ `sendUpdateContainerItem` item-template parameters (parity)
pub fn send_update_container_item_template(
    cid: u8,
    slot: u16,
    client_id: u16,
    count: u8,
    stackable: bool,
    is_splash_or_fluid: bool,
    is_animation: bool,
    with_description: bool,
) -> NetworkMessage {
    Codec1098.encode_update_container_item(
        cid,
        slot,
        ItemTemplateArgs {
            client_id,
            count,
            stackable,
            is_splash_or_fluid,
            is_animation,
            with_description,
        },
    )
}

#[cfg(test)]
mod outfit_window_860_tests {
    use super::*;

    fn current() -> OutfitWire {
        OutfitWire {
            look_type: 128,
            look_head: 1,
            look_body: 2,
            look_legs: 3,
            look_feet: 4,
            look_addons: 0,
            look_mount: 0,
            look_type_ex: 0,
        }
    }

    #[test]
    fn never_sends_zero_or_more_than_25_outfits() {
        let b = send_outfit_window_860(&current(), &[]).into_bytes();
        assert_eq!(b[8], 1);
        let many: Vec<(u16, &str, u8)> = (0..40).map(|i| (128 + i, "X", 0)).collect();
        let b = send_outfit_window_860(&current(), &many).into_bytes();
        assert_eq!(b[8], 25);
        assert_eq!(b.len(), 9 + 25 * (2 + 2 + 1 + 1));
    }
}

#[cfg(test)]
mod shop_fluid_tests {
    use super::*;

    fn vial(fluid: u8) -> ShopItemWire {
        ShopItemWire {
            client_id: 2874,
            fluid_subtype: fluid,
            is_fluid: true,
            real_name: "vial".into(),
            weight: 180,
            buy_price: 5,
            sell_price: 0,
        }
    }

    /// The 8.60 client keeps the byte as the fluid type and colours it only when
    /// drawing (0x4fec60), so mana (10) and wine (2) go out as themselves.
    #[test]
    fn shop_860_sends_the_fluid_type() {
        let b = send_shop("Frodo", &[vial(10), vial(2)], ProtocolVersion::V860).into_bytes();
        assert_eq!(&b[..5], &[0x7A, 2, 0x3A, 0x0B, 10]);
        let second = 1 + 1 + 2 + 1 + 2 + 4 + 4 + 4 + 4;
        assert_eq!(&b[second..second + 3], &[0x3A, 0x0B, 2]);
    }

    #[test]
    fn shop_800_keeps_the_colour() {
        let b = send_shop("Frodo", &[vial(10)], ProtocolVersion::V800).into_bytes();
        let at = 1 + 2 + 5 + 2 + 2;
        assert_eq!(b[at], 2, "mana is purple on the 8.0 palette");
    }
}
