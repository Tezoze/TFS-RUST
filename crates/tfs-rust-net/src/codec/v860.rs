//! Classic 8.60 wire encoder. Every packet is the 8.0 one ([`Codec800`]) except the
//! bytes below, which come from the real CipSoft 8.60 client
//! (`docs/860/CLIENT_860_RECV.md`, `docs/860/WIRE_860.md`).
//!
//! - `AddCreature`: `u8 guildEmblem` for unknown creatures (`0x61`) and `u8 unpassable`
//!   for every creature, after the party shield (8.54).
//! - `0xA0` stats: capacity is a `u32` in hundredths of an ounce (8.40).
//! - `0x6A` add-thing: a `u8` stack position after the position (8.41).
//! - `0xA3` cancel target: a `u32` attack sequence; 0 always clears (8.60).
//! - `0x0B` gamemaster actions: exactly 20 bytes (8.50).
//! - `0x96` text window: the item is a bare `u16` id (client 0x411940).
//! - `0x83` / `0x85`: type 0 is not sent (the client asserts on it).
//! - Items: the fluid byte is the CipSoft fluid type, not the 8.0 colour ([`ItemPackets800`]).
//!
//! Talk-mode and message-class numbers stay the 7.72 ones here. The frame encoder
//! renumbers them for 8.60 ([`crate::talk_modes::to_860_in_place`]).

use tfs_rust_common::{Position, ProtocolCaps, ProtocolVersion};

use crate::NetworkMessage;
use crate::creature_encode::AddCreatureWire as CreatureWire;
use crate::creature_encode::OutfitWire as CreatureOutfitWire;

use super::v800::ItemPackets800;
use super::wire::{self, ContainerOpenWire, ItemTemplateArgs, PlayerSkillsWire, PlayerStatsWire};
use super::{Codec800, ProtocolCodec};

/// Zero-sized 8.60 codec. Unchanged packets forward to [`Codec800`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Codec860;

/// Length of the `0x0B` gamemaster-actions block the 8.60 client reads.
const GM_ACTIONS_LEN: usize = 20;

impl Codec860 {
    pub fn caps(&self) -> ProtocolCaps {
        ProtocolVersion::V860.caps()
    }

    /// 8.0 `AddCreature` plus the 8.54 emblem (unknown only) and unpassable bytes.
    pub fn write_add_creature(&self, msg: &mut NetworkMessage, c: &CreatureWire) {
        ProtocolCodec::write_add_creature(&Codec800, msg, c);
        if !c.known {
            msg.write_u8(c.guild_emblem);
        }
        msg.write_u8(c.walkthrough_blocked);
    }

    pub fn add_creature_wire_len(&self, c: &CreatureWire) -> usize {
        ProtocolCodec::add_creature_wire_len(&Codec800, c) + usize::from(!c.known) + 1
    }

    /// 8.0 stats with a `u32` capacity in hundredths (client `0xA0` reader).
    pub fn encode_player_stats(&self, s: &PlayerStatsWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0xA0);
        m.write_u16(s.health);
        m.write_u16(s.max_health);
        // The client reads a signed number: "infinite" (`u32::MAX`) would show as 0 and make every
        // ware too heavy to buy. 65535 oz is what 7.72 and 8.0 show for it.
        m.write_u32(if i32::try_from(s.free_capacity).is_ok() {
            s.free_capacity
        } else {
            u32::from(u16::MAX) * 100
        });
        if s.experience >= u64::from(u32::MAX) - 1 {
            m.write_u32(0);
        } else {
            m.write_u32(s.experience as u32);
        }
        m.write_u16(s.level);
        m.write_u8(s.level_percent);
        m.write_u16(s.mana);
        m.write_u16(s.max_mana);
        m.write_u8(s.magic_level);
        m.write_u8(s.magic_level_percent);
        m.write_u8(s.soul);
        m.write_u16(s.stamina_minutes);
        m
    }
}

impl ProtocolCodec for Codec860 {
    fn caps(&self) -> ProtocolCaps {
        Self::caps(self)
    }

    fn write_add_creature(&self, msg: &mut NetworkMessage, c: &CreatureWire) {
        Self::write_add_creature(self, msg, c);
    }

    fn add_creature_wire_len(&self, c: &CreatureWire) -> usize {
        Self::add_creature_wire_len(self, c)
    }

    fn encode_player_stats(&self, s: &PlayerStatsWire) -> NetworkMessage {
        Self::encode_player_stats(self, s)
    }

    fn encode_self_appear_login(
        &self,
        player_id: u32,
        server_beat: u16,
        can_report_bugs: bool,
        gamemaster_client: bool,
    ) -> NetworkMessage {
        let mut m = ProtocolCodec::encode_self_appear_login(
            &Codec800,
            player_id,
            server_beat,
            can_report_bugs,
            false,
        );
        if gamemaster_client {
            m.write_u8(0x0B);
            for _ in 0..GM_ACTIONS_LEN {
                m.write_u8(0xFF);
            }
        }
        m
    }

    fn encode_add_tile_item(
        &self,
        pos: Position,
        stack_pos: u8,
        args: ItemTemplateArgs,
        _otclient_stackpos: bool,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x6A);
        m.write_position(&pos);
        m.write_u8(stack_pos);
        ItemPackets800::V860.write_item(&mut m, args);
        m
    }

    fn encode_add_tile_creature(
        &self,
        pos: Position,
        stack_pos: u8,
        wire: &CreatureWire,
        _otclient_stackpos: bool,
    ) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x6A);
        m.write_position(&pos);
        m.write_u8(stack_pos);
        self.write_add_creature(&mut m, wire);
        m
    }

    /// The client clears its target only if `sequence` is 0 or its current attack / follow
    /// counter (0x4122d0), so a cancel for an older pick leaves a newer one alone.
    fn encode_clear_target(&self, sequence: u32) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0xA3);
        m.write_u32(sequence);
        m
    }

    fn write_tile_environment_prefix(&self, msg: &mut NetworkMessage) {
        ProtocolCodec::write_tile_environment_prefix(&Codec800, msg);
    }

    fn tile_environment_prefix_len(&self) -> usize {
        ProtocolCodec::tile_environment_prefix_len(&Codec800)
    }

    fn tile_description_caps_creatures(&self) -> bool {
        ProtocolCodec::tile_description_caps_creatures(&Codec800)
    }

    #[allow(clippy::too_many_arguments)]
    fn write_item_template(&self, msg: &mut NetworkMessage, args: ItemTemplateArgs) {
        ItemPackets800::V860.write_item(msg, args);
    }

    fn item_template_wire_len(&self, args: ItemTemplateArgs) -> usize {
        ProtocolCodec::item_template_wire_len(&Codec800, args)
    }

    fn write_outfit(&self, msg: &mut NetworkMessage, o: &CreatureOutfitWire) {
        ProtocolCodec::write_outfit(&Codec800, msg, o);
    }

    fn encode_player_skills(&self, s: &PlayerSkillsWire) -> NetworkMessage {
        ProtocolCodec::encode_player_skills(&Codec800, s)
    }

    fn encode_basic_data(
        &self,
        is_premium: bool,
        premium_ends_at: u32,
        vocation_client_id: u8,
    ) -> NetworkMessage {
        ProtocolCodec::encode_basic_data(&Codec800, is_premium, premium_ends_at, vocation_client_id)
    }

    fn encode_update_tile_item(
        &self,
        pos: Position,
        stack_pos: u8,
        args: ItemTemplateArgs,
    ) -> NetworkMessage {
        ItemPackets800::V860.encode_update_tile_item(pos, stack_pos, args)
    }

    fn encode_inventory_item(&self, slot: u8, args: ItemTemplateArgs) -> NetworkMessage {
        ItemPackets800::V860.encode_inventory_item(slot, args)
    }

    fn encode_add_container_item(
        &self,
        cid: u8,
        slot: u16,
        args: ItemTemplateArgs,
    ) -> NetworkMessage {
        ItemPackets800::V860.encode_add_container_item(cid, slot, args)
    }

    fn encode_update_container_item(
        &self,
        cid: u8,
        slot: u16,
        args: ItemTemplateArgs,
    ) -> NetworkMessage {
        ItemPackets800::V860.encode_update_container_item(cid, slot, args)
    }

    fn encode_remove_container_item(&self, cid: u8, slot: u16) -> NetworkMessage {
        ProtocolCodec::encode_remove_container_item(&Codec800, cid, slot)
    }

    fn encode_remove_tile_thing(&self, pos: Position, stackpos: u8) -> NetworkMessage {
        ProtocolCodec::encode_remove_tile_thing(&Codec800, pos, stackpos)
    }

    fn encode_remove_tile_creature_by_id(&self, creature_id: u32) -> NetworkMessage {
        ProtocolCodec::encode_remove_tile_creature_by_id(&Codec800, creature_id)
    }

    fn encode_creature_light(
        &self,
        creature_id: u32,
        level: u8,
        color: u8,
        access_player: bool,
    ) -> NetworkMessage {
        ProtocolCodec::encode_creature_light(&Codec800, creature_id, level, color, access_player)
    }

    fn encode_creature_turn(
        &self,
        creature_id: u32,
        stack_pos: u8,
        tile_pos: Position,
        direction: u8,
        can_walkthrough: bool,
    ) -> NetworkMessage {
        ProtocolCodec::encode_creature_turn(
            &Codec800,
            creature_id,
            stack_pos,
            tile_pos,
            direction,
            can_walkthrough,
        )
    }

    fn encode_cancel_walk(&self, direction: u8) -> NetworkMessage {
        ProtocolCodec::encode_cancel_walk(&Codec800, direction)
    }

    fn encode_container_open(&self, c: &ContainerOpenWire) -> NetworkMessage {
        ItemPackets800::V860.encode_container_open(c)
    }

    fn encode_animated_text(&self, w: &wire::AnimatedTextWire) -> NetworkMessage {
        ProtocolCodec::encode_animated_text(&Codec800, w)
    }

    /// Type 0 is never sent: the 8.60 client asserts `Effect.Type > 0` when it draws the
    /// effect (0x4e62f0) and disconnects.
    fn encode_magic_effect(&self, w: &wire::MagicEffectWire) -> NetworkMessage {
        if w.effect_id == 0 {
            return NetworkMessage::new();
        }
        ProtocolCodec::encode_magic_effect(&Codec800, w)
    }

    /// Type 0 is never sent: the 8.60 client asserts `Type>0` on reading it (0x4e5930).
    fn encode_distance_shoot(&self, w: &wire::DistanceShootWire) -> NetworkMessage {
        if w.shoot_type == 0 {
            return NetworkMessage::new();
        }
        ProtocolCodec::encode_distance_shoot(&Codec800, w)
    }

    fn encode_creature_health(&self, w: &wire::CreatureHealthWire) -> NetworkMessage {
        ProtocolCodec::encode_creature_health(&Codec800, w)
    }

    fn encode_creature_square(&self, w: &wire::CreatureSquareWire) -> NetworkMessage {
        ProtocolCodec::encode_creature_square(&Codec800, w)
    }

    fn encode_creature_speed(&self, w: &wire::CreatureSpeedWire) -> NetworkMessage {
        ProtocolCodec::encode_creature_speed(&Codec800, w)
    }

    fn encode_creature_outfit(
        &self,
        creature_id: u32,
        outfit: &CreatureOutfitWire,
    ) -> NetworkMessage {
        ProtocolCodec::encode_creature_outfit(&Codec800, creature_id, outfit)
    }

    fn encode_combat_damage_text_message(
        &self,
        w: &wire::CombatDamageNotifyWire,
    ) -> NetworkMessage {
        ProtocolCodec::encode_combat_damage_text_message(&Codec800, w)
    }

    fn encode_creature_say(&self, statement_id: u32, w: &wire::CreatureSayWire) -> NetworkMessage {
        ProtocolCodec::encode_creature_say(&Codec800, statement_id, w)
    }

    fn encode_to_channel(&self, statement_id: u32, w: &wire::ToChannelWire) -> NetworkMessage {
        ProtocolCodec::encode_to_channel(&Codec800, statement_id, w)
    }

    fn encode_private_message(
        &self,
        statement_id: u32,
        w: &wire::PrivateMessageWire,
    ) -> NetworkMessage {
        ProtocolCodec::encode_private_message(&Codec800, statement_id, w)
    }

    fn encode_channel_message(&self, w: &wire::ChannelMessageWire) -> NetworkMessage {
        ProtocolCodec::encode_channel_message(&Codec800, w)
    }

    fn encode_channels_dialog(&self, w: &wire::ChannelsDialogWire) -> NetworkMessage {
        ProtocolCodec::encode_channels_dialog(&Codec800, w)
    }

    fn encode_channel_open(&self, w: &wire::ChannelOpenWire) -> NetworkMessage {
        ProtocolCodec::encode_channel_open(&Codec800, w)
    }

    fn encode_create_private_channel(&self, w: &wire::CreatePrivateChannelWire) -> NetworkMessage {
        ProtocolCodec::encode_create_private_channel(&Codec800, w)
    }

    /// `0x96`: the 8.60 client reads `u32 windowId; u16 itemId; u16 maxLen; str text;
    /// str writer; str date` (0x411940). The item is a bare `u16`: no count or fluid byte,
    /// unlike the 8.0 codec's item template.
    fn encode_text_window(&self, w: &wire::TextWindowWire) -> NetworkMessage {
        let mut m = NetworkMessage::new();
        m.write_u8(0x96);
        m.write_u32(w.window_text_id);
        m.write_u16(w.item.client_id);
        let maxlen = if w.can_write {
            w.max_text_len
        } else {
            crate::message::wire_string_len(&w.text)
        };
        m.write_u16(maxlen);
        m.write_string(&w.text);
        m.write_string(&w.writer);
        match w.written_date.as_deref() {
            Some(date) if !date.is_empty() => m.write_string(date),
            _ => m.write_u16(0),
        }
        m
    }

    fn encode_house_window(&self, window_text_id: u32, text: &str) -> NetworkMessage {
        ProtocolCodec::encode_house_window(&Codec800, window_text_id, text)
    }

    fn encode_trade_item_request(
        &self,
        trader_name: &str,
        own_offer: bool,
        items: &[ItemTemplateArgs],
    ) -> NetworkMessage {
        ItemPackets800::V860.encode_trade_item_request(trader_name, own_offer, items)
    }

    fn encode_close_trade(&self) -> NetworkMessage {
        ProtocolCodec::encode_close_trade(&Codec800)
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_vip_entry(
        &self,
        guid: u32,
        name: &str,
        description: &str,
        icon: u32,
        notify: bool,
        status: u8,
    ) -> NetworkMessage {
        ProtocolCodec::encode_vip_entry(&Codec800, guid, name, description, icon, notify, status)
    }

    fn encode_vip_status(&self, guid: u32, status: u8) -> NetworkMessage {
        ProtocolCodec::encode_vip_status(&Codec800, guid, status)
    }

    fn failure_message_type(&self) -> u8 {
        ProtocolCodec::failure_message_type(&Codec800)
    }

    fn status_message_type(&self) -> u8 {
        ProtocolCodec::status_message_type(&Codec800)
    }

    fn periodic_ping_packet(&self, is_otclient: bool) -> NetworkMessage {
        ProtocolCodec::periodic_ping_packet(&Codec800, is_otclient)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creature(known: bool) -> CreatureWire {
        CreatureWire {
            id: 0x1000_0001,
            remove_known: 0,
            known,
            uptodate: known,
            creature_type: 0,
            name: "Rat".into(),
            health_percent: 100,
            direction: 2,
            outfit: CreatureOutfitWire {
                look_type: 21,
                ..Default::default()
            },
            light_level: 0,
            light_color: 0,
            step_speed: 200,
            skull: 0,
            party_shield: 0,
            guild_emblem: 2,
            speech_bubble: 0,
            helpers: 0,
            walkthrough_blocked: 1,
            access_player: false,
        }
    }

    #[test]
    fn unknown_creature_has_emblem_and_unpassable() {
        let c = creature(false);
        let mut m = NetworkMessage::new();
        Codec860.write_add_creature(&mut m, &c);
        let b = m.into_bytes();
        assert_eq!(b.len(), Codec860.add_creature_wire_len(&c));
        assert_eq!(&b[b.len() - 2..], &[2, 1]);
        let mut m800 = NetworkMessage::new();
        ProtocolCodec::write_add_creature(&Codec800, &mut m800, &c);
        assert_eq!(b.len(), m800.into_bytes().len() + 2);
    }

    #[test]
    fn known_creature_has_only_unpassable() {
        let c = creature(true);
        let mut m = NetworkMessage::new();
        Codec860.write_add_creature(&mut m, &c);
        let b = m.into_bytes();
        assert_eq!(b.len(), Codec860.add_creature_wire_len(&c));
        assert_eq!(b[b.len() - 1], 1);
    }

    #[test]
    fn stats_capacity_is_u32_hundredths() {
        let s = PlayerStatsWire {
            health: 150,
            max_health: 150,
            free_capacity: 40_050,
            total_capacity: 40_050,
            experience: 4200,
            level: 8,
            level_percent: 0,
            mana: 35,
            max_mana: 35,
            magic_level: 0,
            base_magic_level: 0,
            magic_level_percent: 0,
            soul: 100,
            stamina_minutes: 2520,
            base_speed_half: 0,
            regeneration_ticks_sec: 0,
            offline_training_time: 0,
        };
        let b = Codec860.encode_player_stats(&s).into_bytes();
        // 0xA0, hp u16, max u16, cap u32, exp u32, level u16, lvl% u8, mana u16, max u16,
        // ml u8, ml% u8, soul u8, stamina u16.
        assert_eq!(b.len(), 1 + 2 + 2 + 4 + 4 + 2 + 1 + 2 + 2 + 1 + 1 + 1 + 2);
        assert_eq!(u32::from_le_bytes(b[5..9].try_into().unwrap()), 40_050);
        let infinite = PlayerStatsWire {
            free_capacity: u32::MAX,
            ..s
        };
        let b = Codec860.encode_player_stats(&infinite).into_bytes();
        assert_eq!(u32::from_le_bytes(b[5..9].try_into().unwrap()), 6_553_500);
    }

    #[test]
    fn gm_actions_are_20_bytes() {
        let plain =
            ProtocolCodec::encode_self_appear_login(&Codec860, 1, 50, false, false).into_bytes();
        let gm =
            ProtocolCodec::encode_self_appear_login(&Codec860, 1, 50, false, true).into_bytes();
        assert_eq!(gm.len(), plain.len() + 1 + 20);
        assert_eq!(gm[plain.len()], 0x0B);
    }

    #[test]
    fn add_thing_carries_stackpos_and_clear_target_a_u32() {
        let pos = Position {
            x: 100,
            y: 100,
            z: 7,
        };
        let m =
            ProtocolCodec::encode_add_tile_creature(&Codec860, pos, 0xFF, &creature(false), false)
                .into_bytes();
        assert_eq!(m[0], 0x6A);
        assert_eq!(m[6], 0xFF);
        assert_eq!(
            ProtocolCodec::encode_clear_target(&Codec860, 0x0102_0304).into_bytes(),
            vec![0xA3, 4, 3, 2, 1]
        );
    }
}
