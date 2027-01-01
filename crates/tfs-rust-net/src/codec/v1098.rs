//! 10.98 / OTCv8 wire encoder — moved from `outgoing_extra`, `item_encode`, `creature_encode`.
//!
//! C++ reference: repo-root `src/protocolgame.cpp`, `src/networkmessage.cpp`.

use tfs_rust_common::protocol_opcodes::server;
use tfs_rust_common::{Position, ProtocolCaps, ProtocolVersion};

use crate::NetworkMessage;
use crate::creature_encode::{AddCreatureWire, OutfitWire, write_add_creature, write_outfit};
use crate::item_encode::{item_template_wire_len, write_item_live, write_item_template};
use crate::talk_modes::CLASS_1055;

use super::wire::{
    AnimatedTextWire, ChannelMessageWire, ChannelOpenWire, ChannelsDialogWire,
    CombatDamageNotifyWire, CreatePrivateChannelWire, CreatureHealthWire, CreatureSayWire,
    CreatureSpeedWire, CreatureSquareWire, DistanceShootWire, ItemTemplateArgs, MagicEffectWire,
    PlayerSkillsWire, PlayerStatsWire, PrivateMessageWire, TextWindowWire, ToChannelWire,
};

/// Zero-sized 10.98 codec (stateless; caps from `ProtocolVersion::V1098`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Codec1098;

impl Codec1098 {
    pub fn caps(&self) -> ProtocolCaps {
        ProtocolVersion::V1098.caps()
    }

    /// Mirrors C++ `NetworkMessage::addItem(uint16_t, uint8_t)` template field list (parity); the
    /// arg-struct form is `ItemTemplateArgs`, used at the higher-level call sites.
    #[allow(clippy::too_many_arguments)]
    pub fn write_item_template(&self, msg: &mut NetworkMessage, args: ItemTemplateArgs) {
        write_item_template(msg, args);
    }

    pub fn write_item_template_args(&self, msg: &mut NetworkMessage, args: ItemTemplateArgs) {
        self.write_item_template(msg, args);
    }

    pub fn item_template_wire_len(&self, args: ItemTemplateArgs) -> usize {
        item_template_wire_len(args)
    }

    pub fn write_add_creature(&self, msg: &mut NetworkMessage, c: &AddCreatureWire) {
        write_add_creature(msg, c);
    }

    pub fn add_creature_wire_len(&self, c: &AddCreatureWire) -> usize {
        crate::creature_encode::add_creature_wire_len(c)
    }

    pub fn write_outfit(&self, msg: &mut NetworkMessage, o: &OutfitWire) {
        write_outfit(msg, o);
    }

    /// `ProtocolGame::AddPlayerStats` opcode `0xA0` (1098 layout).
    pub fn encode_player_stats(&self, s: &PlayerStatsWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0xA0);
        m.write_u16(s.health);
        m.write_u16(s.max_health);
        // The client reads signed numbers (0x4761e0): "infinite" (`u32::MAX`) would show as 0.
        // 65535 oz is what the older versions show for it.
        for capacity in [s.free_capacity, s.total_capacity] {
            m.write_u32(if i32::try_from(capacity).is_ok() {
                capacity
            } else {
                u32::from(u16::MAX) * 100
            });
        }
        m.write_u64(s.experience);
        m.write_u16(s.level);
        m.write_u8(s.level_percent);
        m.write_u16(100);
        m.write_u16(0);
        m.write_u16(0);
        m.write_u16(0);
        m.write_u16(100);
        m.write_u16(s.mana);
        m.write_u16(s.max_mana);
        m.write_u8(s.magic_level);
        m.write_u8(s.base_magic_level);
        m.write_u8(s.magic_level_percent);
        m.write_u8(s.soul);
        m.write_u16(s.stamina_minutes);
        m.write_u16(s.base_speed_half);
        m.write_u16(s.regeneration_ticks_sec);
        m.write_u16(s.offline_training_time);
        m.write_u16(0);
        m.write_u8(0);
        m
    }

    /// `GameServerPlayerSkills` opcode `0xA1` — OTClient v8 thirteen-skill layout.
    pub fn encode_player_skills(&self, s: &PlayerSkillsWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0xA1);
        for i in 0..7 {
            m.write_u16(s.levels[i]);
            m.write_u16(s.bases[i]);
            m.write_u8(s.percents[i]);
        }
        for i in 0..6 {
            m.write_u16(s.additional_levels[i]);
            m.write_u16(s.additional_bases[i]);
        }
        m
    }

    /// `ProtocolGame::sendBasicData` opcode `0x9F`.
    pub fn encode_basic_data(
        &self,
        is_premium: bool,
        premium_ends_at: u32,
        vocation_client_id: u8,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x9F);
        if is_premium {
            m.write_u8(1);
            m.write_u32(premium_ends_at);
        } else {
            m.write_u8(0);
            m.write_u32(0);
        }
        m.write_u8(vocation_client_id);
        m.write_u16(0xFF);
        for spell_id in 0u16..=254 {
            m.write_u8(spell_id as u8);
        }
        m
    }

    /// `ProtocolGame::sendAddCreature` self branch — opcode `0x17` (1098).
    /// Opcode is version-keyed via `protocol_opcodes::server::self_appear` (Phase A2).
    /// `server_beat` is ignored: 1098 reference (`src/protocolgame.cpp:2775`) hardcodes `0x32` (50).
    pub fn encode_self_appear_login(
        &self,
        player_id: u32,
        _server_beat: u16,
        _can_report_bugs: bool,
        _gamemaster_client: bool,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(tfs_rust_common::protocol_opcodes::server::self_appear(
            ProtocolVersion::V1098,
        ));
        m.write_u32(player_id);
        m.write_u16(0x32);
        m.write_double_tfs(857.36, 3);
        m.write_double_tfs(261.29, 3);
        m.write_double_tfs(-4795.01, 3);
        m.write_u8(0);
        m.write_u8(0);
        m.write_u8(0);
        m.write_string("");
        m.write_u16(25);
        m
    }

    pub fn encode_add_tile_item(
        &self,
        pos: Position,
        stack_pos: u8,
        args: ItemTemplateArgs,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x6A);
        m.write_position(&pos);
        m.write_u8(stack_pos);
        self.write_item_template_args(&mut m, args);
        m
    }

    pub fn encode_update_tile_item(
        &self,
        pos: Position,
        stack_pos: u8,
        args: ItemTemplateArgs,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x6B);
        m.write_position(&pos);
        m.write_u8(stack_pos);
        self.write_item_template_args(&mut m, args);
        m
    }

    pub fn encode_inventory_item(&self, slot: u8, args: ItemTemplateArgs) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x78);
        m.write_u8(slot);
        self.write_item_template_args(&mut m, args);
        m
    }

    /// Mirrors C++ live `NetworkMessage::addItem(const Item*, bool)` field list (parity).
    #[allow(clippy::too_many_arguments)]
    pub fn encode_inventory_item_live(
        &self,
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
        write_item_live(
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

    pub fn encode_add_container_item(
        &self,
        cid: u8,
        slot: u16,
        args: ItemTemplateArgs,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x70);
        m.write_u8(cid);
        m.write_u16(slot);
        self.write_item_template_args(&mut m, args);
        m
    }

    pub fn encode_update_container_item(
        &self,
        cid: u8,
        slot: u16,
        args: ItemTemplateArgs,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x71);
        m.write_u8(cid);
        m.write_u16(slot);
        self.write_item_template_args(&mut m, args);
        m
    }

    /// 10.98 `sendRemoveContainerItem` opcode `0x72` (`src/protocolgame.cpp` ~2952): cid + `u16`
    /// slot + optional `lastItem` (written as `0x00` when absent).
    pub fn encode_remove_container_item(&self, cid: u8, slot: u16) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x72);
        m.write_u8(cid);
        m.write_u16(slot);
        m.write_u16(0);
        m
    }

    pub fn encode_add_tile_creature(
        &self,
        pos: Position,
        stack_pos: u8,
        wire: &AddCreatureWire,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x6A);
        m.write_position(&pos);
        m.write_u8(stack_pos);
        self.write_add_creature(&mut m, wire);
        m
    }

    /// 10.98 `RemoveTileThing` opcode `0x6C` (`protocolgame.cpp:3340`): position + `u8` stackpos.
    /// Silently returns an empty message when `stackpos >= 10` — C++ gates on
    /// `stackpos < 10`; items beyond the 10-slot client tile stack are invisible.
    pub fn encode_remove_tile_thing(&self, pos: Position, stackpos: u8) -> NetworkMessage {
        if stackpos >= 10 {
            return NetworkMessage::new();
        }
        let mut m = NetworkMessage::new();
        m.write_u8(0x6C);
        m.write_position(&pos);
        m.write_u8(stackpos);
        m
    }

    pub fn encode_remove_tile_creature_by_id(&self, creature_id: u32) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x6C);
        m.write_u16(0xFFFF);
        m.write_u32(creature_id);
        m
    }

    pub fn encode_creature_light(
        &self,
        creature_id: u32,
        level: u8,
        color: u8,
        access_player: bool,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x8D);
        m.write_u32(creature_id);
        m.write_u8(if access_player { 0xFF } else { level });
        m.write_u8(color);
        m
    }

    /// C++ `ProtocolGame::sendCreatureTurn` (`src/protocolgame.cpp` ~2404).
    pub fn encode_creature_turn(
        &self,
        creature_id: u32,
        stack_pos: u8,
        tile_pos: Position,
        direction: u8,
        can_walkthrough: bool,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x6B);
        if stack_pos >= 10 {
            m.write_u16(0xFFFF);
            m.write_u32(creature_id);
        } else {
            m.write_position(&tile_pos);
            m.write_u8(stack_pos);
        }
        m.write_u16(0x63);
        m.write_u32(creature_id);
        m.write_u8(direction);
        m.write_u8(if can_walkthrough { 0x00 } else { 0x01 });
        m
    }

    pub fn encode_cancel_walk(&self, direction: u8) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0xB5);
        m.write_u8(direction);
        m
    }

    /// Opcode `0xA3`: the 10.98 client reads the sequence of the attack it ends.
    pub fn encode_clear_target(&self, sequence: u32) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0xA3);
        m.write_u32(sequence);
        m
    }

    /// `ProtocolGame::sendContainer` opcode `0x6E` (`src/protocolgame.cpp` ~1751): cid + container
    /// item + name + `u8` capacity + `u8` hasParent + `u8` unlocked + `u8` pagination + `u16` size +
    /// `u16` firstIndex + (`u8` count + items) when `firstIndex < size`.
    pub fn encode_container_open(&self, c: &super::wire::ContainerOpenWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x6E);
        m.write_u8(c.cid);
        self.write_item_template_args(&mut m, c.header_item);
        m.write_string(&c.name);
        m.write_u8(c.capacity);
        m.write_u8(u8::from(c.has_parent));
        m.write_u8(u8::from(c.unlocked));
        m.write_u8(u8::from(c.pagination));
        m.write_u16(c.total_size);
        m.write_u16(c.first_index);
        if u32::from(c.first_index) < u32::from(c.total_size) {
            let n = c.items.len().min(u8::MAX as usize) as u8;
            m.write_u8(n);
            for args in c.items.iter().take(n as usize) {
                self.write_item_template_args(&mut m, *args);
            }
        } else {
            m.write_u8(0);
        }
        m
    }

    /// 10.98 has no `0x84`: numbers go out as `0xB4` ([`Self::encode_number_message`]).
    pub fn encode_animated_text(&self, _w: &AnimatedTextWire) -> NetworkMessage {
        NetworkMessage::new()
    }

    /// 10.98 `ProtocolGame::sendMagicEffect` — opcode [`server::MAGIC_EFFECT`].
    pub fn encode_magic_effect(&self, w: &MagicEffectWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(server::MAGIC_EFFECT);
        m.write_position(&w.pos);
        m.write_u8(w.effect_id);
        m
    }

    /// 10.98 `ProtocolGame::sendDistanceShoot` — opcode [`server::DISTANCE_SHOOT`] (~2544).
    pub fn encode_distance_shoot(&self, w: &DistanceShootWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(server::DISTANCE_SHOOT);
        m.write_position(&w.from);
        m.write_position(&w.to);
        m.write_u8(w.shoot_type);
        m
    }

    /// 10.98 `ProtocolGame::sendCreatureHealth` — opcode [`server::CREATURE_HEALTH`].
    pub fn encode_creature_health(&self, w: &CreatureHealthWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(server::CREATURE_HEALTH);
        m.write_u32(w.creature_id);
        m.write_u8(w.health_percent);
        m
    }

    /// 10.98 `ProtocolGame::sendCreatureSquare` — `src/protocolgame.cpp:1406`: `0x93` + id + `0x01` + color.
    pub fn encode_creature_square(&self, w: &CreatureSquareWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x93);
        m.write_u32(w.creature_id);
        m.write_u8(0x01);
        m.write_u8(w.color);
        m
    }

    /// 10.98 `ProtocolGame::sendChangeSpeed` — `src/protocolgame.cpp` ~2505.
    /// Two halved `u16` values: `baseSpeed/2` then `speed/2`.
    pub fn encode_creature_speed(&self, w: &CreatureSpeedWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(server::CREATURE_SPEED);
        m.write_u32(w.creature_id);
        m.write_u16(w.base_speed / 2);
        m.write_u16(w.speed / 2);
        m
    }

    /// 10.98 `ProtocolGame::sendCreatureOutfit` — `src/protocolgame.cpp` (`0x8E` + id + `AddOutfit`).
    pub fn encode_creature_outfit(&self, creature_id: u32, outfit: &OutfitWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(server::CREATURE_OUTFIT);
        m.write_u32(creature_id);
        self.write_outfit(&mut m, outfit);
        m
    }

    /// `0xB4` with one number over a field: `class; position; u32 value; u8 color; text`.
    /// Damage (23, 24, 27) has a second number, here 0 (10.98 client 0x435010).
    /// `class` leaves with [`CLASS_1055`], which the frame writer takes off.
    pub fn encode_number_message(
        &self,
        class: u8,
        pos: Position,
        value: u32,
        color: u8,
        text: &str,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(server::TEXT_MESSAGE);
        m.write_u8(class | CLASS_1055);
        m.write_position(&pos);
        m.write_u32(value);
        m.write_u8(color);
        if matches!(class, 23 | 24 | 27) {
            m.write_u32(0);
            m.write_u8(0);
        }
        m.write_string(text);
        m
    }

    /// 10.98 `Game::combatChangeHealth` damage `sendTextMessage` branch (`src/const.h` `MESSAGE_DAMAGE_RECEIVED`).
    pub fn encode_combat_damage_text_message(&self, w: &CombatDamageNotifyWire) -> NetworkMessage {
        const MESSAGE_DAMAGE_RECEIVED: u8 = 24;
        self.encode_number_message(
            MESSAGE_DAMAGE_RECEIVED,
            w.pos,
            w.damage,
            w.damage_color,
            &w.text,
        )
    }

    /// 10.98 `ProtocolGame::sendCreatureSay` — opcode `0xAA` (`src/protocolgame.cpp` ~2427):
    /// `u32 statementId + name + u16 level + u8 speakType + pos + text`.
    pub fn encode_creature_say(&self, statement_id: u32, w: &CreatureSayWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0xAA);
        m.write_u32(statement_id);
        m.write_string(&w.speaker_name);
        m.write_u16(w.level);
        m.write_u8(w.speak_type);
        m.write_position(&w.pos);
        m.write_string(&w.text);
        m
    }

    /// 10.98 `ProtocolGame::sendToChannel` — opcode `0xAA` (`src/protocolgame.cpp` ~1730):
    /// `u32 statementId + name + u16 level + u8 speakType + u16 channelId + text`.
    /// Anonymous (`speaker_name = None`) writes `u32 0` in place of `name + level`.
    pub fn encode_to_channel(&self, statement_id: u32, w: &ToChannelWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0xAA);
        m.write_u32(statement_id);
        match &w.speaker_name {
            Some(name) => {
                m.write_string(name);
                m.write_u16(w.level);
            }
            None => m.write_u32(0),
        }
        m.write_u8(w.speak_type);
        m.write_u16(w.channel_id);
        m.write_string(&w.text);
        m
    }

    /// 10.98 `ProtocolGame::sendPrivateMessage` — opcode `0xAA` (`src/protocolgame.cpp` ~2480):
    /// `u32 statementId + name + u16 level + u8 speakType + text`.
    /// Anonymous (`speaker_name = None`) writes `u32 0` in place of `name + level`.
    pub fn encode_private_message(
        &self,
        statement_id: u32,
        w: &PrivateMessageWire,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0xAA);
        m.write_u32(statement_id);
        match &w.speaker_name {
            Some(name) => {
                m.write_string(name);
                m.write_u16(w.level);
            }
            None => m.write_u32(0),
        }
        m.write_u8(w.speak_type);
        m.write_string(&w.text);
        m
    }

    /// 10.98 `ProtocolGame::sendChannelMessage` — opcode `0xAA` (`src/protocolgame.cpp:1730`):
    /// `u32 0 + author + u16 0 + u8 speakType + u16 channel + text`.
    pub fn encode_channel_message(&self, w: &ChannelMessageWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0xAA);
        m.write_u32(0);
        m.write_string(&w.author);
        m.write_u16(0);
        m.write_u8(w.speak_type);
        m.write_u16(w.channel_id);
        m.write_string(&w.text);
        m
    }

    /// 10.98 `ProtocolGame::sendChannelsDialog` — opcode `0xAB` (`src/protocolgame.cpp:1687`):
    /// `byte + u8 count + [u16 id + string name]*`. Era-identical to 772.
    pub fn encode_channels_dialog(&self, w: &ChannelsDialogWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(server::CHANNELS_DIALOG);
        let n = w.channels.len().min(u8::MAX as usize) as u8;
        m.write_u8(n);
        for &(id, ref name) in w.channels.iter().take(n as usize) {
            m.write_u16(id);
            m.write_string(name);
        }
        m
    }

    /// 10.98 `ProtocolGame::sendChannel` — opcode `0xAC` (`src/protocolgame.cpp:1702`):
    /// `byte + u16 id + string name + u16 usersCount + [string userName]* +
    /// u16 invitedCount + [string invitedName]*`.
    pub fn encode_channel_open(&self, w: &ChannelOpenWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(server::CHANNEL_OPEN);
        m.write_u16(w.channel_id);
        m.write_string(&w.name);
        m.write_u16(w.users.len().min(u16::MAX as usize) as u16);
        for name in &w.users {
            m.write_string(name);
        }
        m.write_u16(w.invited.len().min(u16::MAX as usize) as u16);
        for name in &w.invited {
            m.write_string(name);
        }
        m
    }

    /// 10.98 `ProtocolGame::sendCreatePrivateChannel` — opcode `0xB2`
    /// (`src/protocolgame.cpp:1675`): `byte + u16 id + string name + u16(1) + string ownerName +
    /// u16 invitedCount + [string invitedName]*`. C++ writes `player->getName()` as the single owner.
    pub fn encode_create_private_channel(&self, w: &CreatePrivateChannelWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(server::CREATE_PRIVATE_CHANNEL);
        m.write_u16(w.channel_id);
        m.write_string(&w.name);
        // C++ always emits exactly one owner entry (`add<uint16_t>(0x01)` + `player->getName()`).
        m.write_u16(0x01);
        m.write_string(&w.owner_name);
        m.write_u16(w.invited.len().min(u16::MAX as usize) as u16);
        for name in &w.invited {
            m.write_string(name);
        }
        m
    }

    /// 10.98 `ProtocolGame::sendTextWindow` template-item overload — opcode `0x96`
    /// (`src/protocolgame.cpp:2999`): `byte + u32 windowTextId + addItem(itemId, 1, otclientV8)
    /// + u16 text.size() + addString(text) + empty writer + empty date`.
    pub fn encode_text_window(&self, w: &TextWindowWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(server::TEXT_WINDOW);
        m.write_u32(w.window_text_id);
        self.write_item_template_args(&mut m, w.item);
        let maxlen = if w.can_write {
            w.max_text_len
        } else {
            crate::message::wire_string_len(&w.text)
        };
        m.write_u16(maxlen);
        m.write_string(&w.text);
        m.write_string(&w.writer);
        m.write_string(w.written_date.as_deref().unwrap_or(""));
        m
    }

    /// `ProtocolGame::sendTradeItemRequest` — `src/protocolgame.cpp`.
    pub fn encode_trade_item_request(
        &self,
        trader_name: &str,
        own_offer: bool,
        items: &[ItemTemplateArgs],
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(if own_offer {
            tfs_rust_common::protocol_opcodes::server::TRADE_OFFER_OWN
        } else {
            tfs_rust_common::protocol_opcodes::server::TRADE_OFFER_PARTNER
        });
        m.write_string(trader_name);
        m.write_u8(items.len().min(255) as u8);
        for args in items.iter().take(255) {
            self.write_item_template_args(&mut m, *args);
        }
        m
    }

    /// `ProtocolGame::sendCloseTrade` — `src/protocolgame.cpp`.
    pub fn encode_close_trade(&self) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(tfs_rust_common::protocol_opcodes::server::CLOSE_TRADE);
        m
    }

    /// `ProtocolGame::sendVIP` — `src/protocolgame.cpp` ~3097.
    #[allow(clippy::too_many_arguments)]
    pub fn encode_vip_entry(
        &self,
        guid: u32,
        name: &str,
        description: &str,
        icon: u32,
        notify: bool,
        status: u8,
    ) -> NetworkMessage {
        crate::outgoing_extra::send_vip_entry(guid, name, description, icon, notify, status)
    }

    /// `ProtocolGame::sendVIPStatus` — `src/protocolgame.cpp`.
    pub fn encode_vip_status(&self, guid: u32, status: u8) -> NetworkMessage {
        crate::outgoing_extra::send_vip_status(guid, status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 10.98 client: `0xA3` is followed by a `u32`.
    #[test]
    fn clear_target_carries_the_sequence() {
        let b = Codec1098.encode_clear_target(7).into_bytes();
        assert_eq!(b, [0xA3, 7, 0, 0, 0]);
    }

    #[test]
    fn infinite_capacity_is_65535_ounces() {
        let stats = PlayerStatsWire {
            health: 1,
            max_health: 1,
            free_capacity: u32::MAX,
            total_capacity: 40_050,
            experience: 0,
            level: 1,
            level_percent: 0,
            mana: 0,
            max_mana: 0,
            magic_level: 0,
            base_magic_level: 0,
            magic_level_percent: 0,
            soul: 0,
            stamina_minutes: 0,
            base_speed_half: 0,
            regeneration_ticks_sec: 0,
            offline_training_time: 0,
        };
        let b = Codec1098.encode_player_stats(&stats).into_bytes();
        assert_eq!(b[5..9], 6_553_500_u32.to_le_bytes());
        assert_eq!(b[9..13], 40_050_u32.to_le_bytes());
    }

    /// 10.98 client 0x435010: a second number only after 23, 24 and 27.
    #[test]
    fn number_messages_have_the_numbers_the_client_reads() {
        let pos = Position::new(1, 2, 7);
        for (class, second) in [(23, 5), (24, 5), (27, 5), (26, 0), (29, 0), (43, 0)] {
            let mut b = Codec1098
                .encode_number_message(class, pos, 9, 180, "x")
                .into_bytes();
            let caps = tfs_rust_common::ProtocolVersion::V1098.caps();
            crate::talk_modes::to_client_in_place(&mut b, &caps);
            assert_eq!(b[..2], [0xB4, class]);
            assert_eq!(b.len(), 2 + 5 + 5 + second + 3, "{class}");
        }
    }
}
