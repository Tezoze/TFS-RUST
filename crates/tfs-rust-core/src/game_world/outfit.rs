//! Player request / change outfit (`0xD2` / `0xD3`).
//!
//! - Domain: TFS `Game::playerRequestOutfit` / `playerChangeOutfit` / `internalCreatureChangeOutfit`.
//! - Outcomes / wire 772: `gameserver/src/protocolgame.cpp` `sendOutfitWindow`, `parseSetOutfit`;
//!   `gameserver/src/game.cpp` `playerChangeOutfit` (no addons/mount).
//! - 1098: repo-root `src/game.cpp` / `protocolgame.cpp` (addons; mounts: `player/mounts.rs`).

use tfs_rust_common::enums::ConditionType;
use tfs_rust_common::game_packet::SetOutfitPayload;
use tfs_rust_common::{CLIENTOS_OTCLIENT_LINUX, ConnId, PlayerSex, Position};
use tfs_rust_net::Codec;
use tfs_rust_net::creature_encode::OutfitWire;
use tfs_rust_net::outgoing_extra::{
    send_outfit_window, send_outfit_window_772_classic, send_outfit_window_772_otclient,
    send_outfit_window_800, send_outfit_window_860,
};

use crate::creature::{CreatureKind, Outfit, OutfitEntry};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::login_out::creature_wire_id;
use tfs_rust_lua::ScriptResult;

impl GameWorld {
    /// `Game::playerRequestOutfit` — open outfit dialog (`0xC8`).
    pub fn player_request_outfit(&mut self, conn_id: ConnId, cid: CreatureId) {
        if !self.allow_change_outfit() {
            return;
        }
        let Some(p) = self.creatures.player(cid) else {
            return;
        };

        let sex = p.sex;
        let sex_byte = match sex {
            PlayerSex::Female => 0u8,
            PlayerSex::Male => 1u8,
        };
        let is_premium = self.player_is_premium(cid);
        let is_access = self.player_is_access_player(cid);
        let otclient = p.operating_system >= CLIENTOS_OTCLIENT_LINUX || p.otclient_v8 != 0;

        let current = {
            let o = &p.base.outfit;
            let mut look_type = o.look_type.max(0) as u16;
            if look_type == 0
                && let Some(first) = self.outfits_db.outfits_for_sex(sex_byte).first()
            {
                look_type = first.looktype;
            }
            OutfitWire {
                look_type,
                look_head: o.look_head.clamp(0, 255) as u8,
                look_body: o.look_body.clamp(0, 255) as u8,
                look_legs: o.look_legs.clamp(0, 255) as u8,
                look_feet: o.look_feet.clamp(0, 255) as u8,
                look_addons: o.look_addons.clamp(0, 255) as u8,
                look_mount: self.player_current_mount(cid).map_or(0, |m| m.client_id),
                look_type_ex: 0,
            }
        };

        let current = self.codec.known_look(current);
        let msg = match &self.codec {
            Codec::V772(_) => {
                if otclient {
                    let mut list: Vec<(u16, String)> = Vec::new();
                    if is_access {
                        list.push((75, "Gamemaster".into()));
                    }
                    for outfit in self.outfits_db.outfits_for_sex(sex_byte) {
                        if list.len() >= u8::MAX as usize {
                            break;
                        }
                        // OTClient list shows all enabled outfits for sex (gameserver loop).
                        list.push((outfit.looktype, outfit.name.clone()));
                    }
                    let refs: Vec<(u16, &str)> =
                        list.iter().map(|(lt, n)| (*lt, n.as_str())).collect();
                    send_outfit_window_772_otclient(&current, &refs)
                } else {
                    let (first, last) = classic_772_looktype_range(sex, is_premium);
                    send_outfit_window_772_classic(&current, first, last)
                }
            }
            Codec::V1098(_) | Codec::V800(_) | Codec::V860(_) => {
                let owned = match self.creatures.get(cid) {
                    Some(CreatureKind::Player(p)) => p.outfits.clone(),
                    _ => Vec::new(),
                };
                let mut list: Vec<(u16, String, u8)> = Vec::new();
                if is_access {
                    list.push((75, "Gamemaster".into(), 0));
                }
                for outfit in self.outfits_db.outfits_for_sex(sex_byte) {
                    if list.len() >= u8::MAX as usize {
                        break;
                    }
                    let Some(addons) =
                        self.outfit_addons_for_window(is_access, is_premium, outfit, &owned)
                    else {
                        continue;
                    };
                    list.push((outfit.looktype, outfit.name.clone(), addons));
                }
                let refs: Vec<(u16, &str, u8)> = list
                    .iter()
                    .map(|(lt, n, a)| (*lt, n.as_str(), *a))
                    .collect();
                if matches!(self.codec, Codec::V800(_)) {
                    send_outfit_window_800(&current, &refs)
                } else if matches!(self.codec, Codec::V860(_)) {
                    send_outfit_window_860(&current, &refs)
                } else {
                    let mounts = self.mounts_for_window(cid);
                    let mounts: Vec<(u16, &str)> =
                        mounts.iter().map(|(look, n)| (*look, n.as_str())).collect();
                    send_outfit_window(&current, &refs, &mounts)
                }
            }
        };
        self.enqueue_encoded(conn_id, msg);
    }

    /// `Game::playerChangeOutfit` — apply client outfit selection.
    pub fn player_change_outfit(
        &mut self,
        _conn_id: ConnId,
        cid: CreatureId,
        payload: SetOutfitPayload,
    ) {
        if !self.allow_change_outfit() {
            return;
        }
        let addons = match &self.codec {
            Codec::V772(_) => 0u8,
            Codec::V1098(_) | Codec::V800(_) | Codec::V860(_) => payload.look_addons,
        };

        if !self.player_outfit_allowed(cid, &payload, addons) {
            return;
        }

        let mut new_outfit = Outfit {
            look_type: i32::from(payload.look_type),
            look_head: i32::from(payload.look_head),
            look_body: i32::from(payload.look_body),
            look_legs: i32::from(payload.look_legs),
            look_feet: i32::from(payload.look_feet),
            look_addons: i32::from(addons),
            look_type_ex: 0,
            look_mount: 0,
        };

        if !self.script_allows_outfit(cid, &new_outfit) {
            return;
        }
        let Some(look_mount) = self.player_choose_mount_look(cid, payload.look_mount) else {
            return;
        };
        self.set_mount_look(cid, look_mount);
        new_outfit.look_mount = look_mount;
        let Some(p) = self.creatures.player_mut(cid) else {
            return;
        };
        p.base.outfit = new_outfit.clone();

        let has_outfit_condition = p
            .base
            .active_conditions
            .iter()
            .any(|c| c.ctype == ConditionType::Outfit);
        if has_outfit_condition {
            return;
        }

        self.internal_creature_change_outfit(cid, &new_outfit);
    }

    /// Whether `payload` may be worn. The 7.72 classic window (`CSetOutfit`,
    /// `receiving.cc:1073-1096`) allows the sex's range only (premium for the upper ones)
    /// and colours up to 132; OTClient and newer protocols use the outfit list.
    fn player_outfit_allowed(
        &self,
        cid: CreatureId,
        payload: &SetOutfitPayload,
        addons: u8,
    ) -> bool {
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        let otclient = p.operating_system >= CLIENTOS_OTCLIENT_LINUX || p.otclient_v8 != 0;
        if matches!(self.codec, Codec::V772(_)) && !otclient {
            let (first, last) = classic_772_looktype_range(p.sex, self.player_is_premium(cid));
            let colours = [
                payload.look_head,
                payload.look_body,
                payload.look_legs,
                payload.look_feet,
            ];
            return (first..=last).contains(&payload.look_type)
                && colours.iter().all(|&c| c <= 132);
        }
        self.player_can_wear(cid, payload.look_type, addons)
    }

    /// `Game::internalCreatureChangeOutfit` — set current look + spectator `0x8E`.
    pub fn internal_creature_change_outfit(&mut self, cid: CreatureId, outfit: &Outfit) {
        if let Some(kind) = self.creatures.get_mut(cid) {
            kind.base_mut().outfit = outfit.clone();
        }

        let Some(kind) = self.creatures.get(cid) else {
            return;
        };
        if kind
            .base()
            .active_conditions
            .iter()
            .any(|c| c.ctype == ConditionType::Invisible && c.skill_effect_active())
        {
            return;
        }

        let pos = kind.position();
        let wire_id = creature_wire_id(cid, kind);
        let wire = OutfitWire {
            look_type: outfit.look_type.max(0) as u16,
            look_head: outfit.look_head.clamp(0, 255) as u8,
            look_body: outfit.look_body.clamp(0, 255) as u8,
            look_legs: outfit.look_legs.clamp(0, 255) as u8,
            look_feet: outfit.look_feet.clamp(0, 255) as u8,
            look_addons: outfit.look_addons.clamp(0, 255) as u8,
            look_mount: crate::login_out::wire_look_mount(outfit),
            look_type_ex: crate::login_out::wire_look_type_ex(
                self,
                outfit.look_type_ex.clamp(0, i32::from(u16::MAX)) as u16,
            ),
        };
        let msg = self
            .codec
            .encode_creature_outfit(wire_id, &self.codec.known_look(wire));
        self.broadcast_to_knowers(cid, pos, wire_id, msg.into_bytes());
    }

    /// `Player::canWear` — access / premium / unlocked / owned addons.
    pub fn player_can_wear(&self, cid: CreatureId, look_type: u16, addons: u8) -> bool {
        if self.player_is_access_player(cid) {
            return true;
        }
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        let sex_byte = match p.sex {
            PlayerSex::Female => 0u8,
            PlayerSex::Male => 1u8,
        };
        let Some(def) = self.outfits_db.get_by_sex_looktype(sex_byte, look_type) else {
            return false;
        };
        if def.premium && !self.player_is_premium(cid) {
            return false;
        }

        match &self.codec {
            Codec::V772(_) => {
                if def.unlocked {
                    return true;
                }
                p.outfits.iter().any(|e| e.look_type == look_type)
            }
            Codec::V1098(_) | Codec::V800(_) | Codec::V860(_) => {
                if def.unlocked && addons == 0 {
                    return true;
                }
                for entry in &p.outfits {
                    if entry.look_type == look_type {
                        // `Player::canWear` — `800src/player.cpp`.
                        return (entry.addons & addons) == addons;
                    }
                }
                false
            }
        }
    }

    /// `Player::addOutfit` — `800src/player.cpp`. `addons == 0` unlocks the look with no addon bits.
    pub fn player_add_outfit(&mut self, cid: CreatureId, look_type: u16, addons: u8) -> bool {
        let Some(p) = self.creatures.player_mut(cid) else {
            return false;
        };
        if let Some(entry) = p.outfits.iter_mut().find(|e| e.look_type == look_type) {
            entry.addons |= addons;
        } else {
            p.outfits.push(OutfitEntry { look_type, addons });
        }
        true
    }

    pub fn player_add_outfit_u64(&mut self, creature_u64: u64, look_type: u16, addons: u8) -> bool {
        let Some(cid) = self.resolve_creature_u64(creature_u64) else {
            return false;
        };
        self.player_add_outfit(cid, look_type, addons)
    }

    /// `Player::removeOutfit` — erases the look. Returns `None` when `cid` is not a player.
    pub fn player_remove_outfit(&mut self, cid: CreatureId, look_type: u16) -> Option<bool> {
        let p = self.creatures.player_mut(cid)?;
        let before = p.outfits.len();
        p.outfits.retain(|e| e.look_type != look_type);
        Some(p.outfits.len() != before)
    }

    pub fn player_remove_outfit_u64(&mut self, creature_u64: u64, look_type: u16) -> Option<bool> {
        let cid = self.resolve_creature_u64(creature_u64)?;
        self.player_remove_outfit(cid, look_type)
    }

    /// `Player::removeOutfitAddon` — clears bits and keeps the entry when the mask hits 0.
    pub fn player_remove_outfit_addon(
        &mut self,
        cid: CreatureId,
        look_type: u16,
        addons: u8,
    ) -> Option<bool> {
        let p = self.creatures.player_mut(cid)?;
        let Some(entry) = p.outfits.iter_mut().find(|e| e.look_type == look_type) else {
            return Some(false);
        };
        entry.addons &= !addons;
        Some(true)
    }

    pub fn player_remove_outfit_addon_u64(
        &mut self,
        creature_u64: u64,
        look_type: u16,
        addons: u8,
    ) -> Option<bool> {
        let cid = self.resolve_creature_u64(creature_u64)?;
        self.player_remove_outfit_addon(cid, look_type, addons)
    }

    fn allow_change_outfit(&self) -> bool {
        self.config.get_bool("allowChangeOutfit").unwrap_or(true)
    }

    /// `Player::getOutfitAddons` — returns `None` when the outfit is not shown in the window.
    fn outfit_addons_for_window(
        &self,
        is_access: bool,
        is_premium: bool,
        outfit: &tfs_rust_content::outfits::Outfit,
        owned: &[crate::creature::OutfitEntry],
    ) -> Option<u8> {
        if is_access {
            return Some(3);
        }
        if outfit.premium && !is_premium {
            return None;
        }
        for entry in owned {
            if entry.look_type == outfit.looktype {
                return Some(entry.addons);
            }
        }
        if !outfit.unlocked {
            return None;
        }
        Some(0)
    }

    /// `player:sendOutfitWindow()` — TFS `luaPlayerSendOutfitWindow`.
    pub fn lua_script_send_outfit_window(&mut self, creature_u64: u64) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "sendOutfitWindow: creature not found".to_string())?;
        if let Some(conn) = self.conn_for_creature(cid) {
            self.player_request_outfit(conn, cid);
        }
        Ok(())
    }

    /// `player:sendTutorial(id)`: the 8.2 tutorial hint `0xDC` (`caps.tutorial_and_map_marks`).
    pub fn lua_script_send_tutorial(
        &mut self,
        creature_u64: u64,
        tutorial_id: u8,
    ) -> ScriptResult<bool> {
        if !self.codec.caps().tutorial_and_map_marks {
            return Ok(false);
        }
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "sendTutorial: creature not found".to_string())?;
        let Some(conn) = self.conn_for_creature(cid) else {
            return Ok(false);
        };
        let pkt = tfs_rust_net::outgoing_extra::send_tutorial(tutorial_id);
        self.enqueue_outgoing(conn, pkt.into_bytes());
        Ok(true)
    }

    /// `player:sendExtendedOpcode(opcode, buffer)`: other clients would drop the connection.
    pub fn lua_script_send_extended_opcode(
        &mut self,
        creature_u64: u64,
        opcode: u8,
        buffer: &str,
    ) -> ScriptResult<bool> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "sendExtendedOpcode: creature not found".to_string())?;
        if !self
            .creatures
            .player(cid)
            .is_some_and(crate::creature::Player::is_otclient)
        {
            return Ok(false);
        }
        let Some(conn) = self.conn_for_creature(cid) else {
            return Ok(false);
        };
        let pkt = tfs_rust_net::outgoing::send_extended_opcode(opcode, buffer);
        self.enqueue_outgoing(conn, pkt.into_bytes());
        Ok(true)
    }

    /// `player:addMapMark(pos, icon, text)`: the 8.2 automap mark `0xDD`
    /// (`caps.tutorial_and_map_marks`). The 8.60 client keeps 511 bytes of the text.
    pub fn lua_script_add_map_mark(
        &mut self,
        creature_u64: u64,
        (x, y, z): (u16, u16, u8),
        icon: u8,
        text: &str,
    ) -> ScriptResult<bool> {
        if !self.codec.caps().tutorial_and_map_marks {
            return Ok(false);
        }
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "addMapMark: creature not found".to_string())?;
        let Some(conn) = self.conn_for_creature(cid) else {
            return Ok(false);
        };
        let pkt = tfs_rust_net::outgoing_extra::send_add_marker(Position { x, y, z }, icon, text);
        self.enqueue_outgoing(conn, pkt.into_bytes());
        Ok(true)
    }

    /// `player:setOutfit(outfit)` — TFS `luaPlayerSetOutfit` / `internalCreatureChangeOutfit`.
    pub fn lua_script_set_outfit(
        &mut self,
        creature_u64: u64,
        look_type: i32,
        look_head: i32,
        look_body: i32,
        look_legs: i32,
        look_feet: i32,
        look_addons: i32,
    ) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_u64)
            .ok_or_else(|| "setOutfit: creature not found".to_string())?;
        let new_outfit = Outfit {
            look_type,
            look_head,
            look_body,
            look_legs,
            look_feet,
            look_addons,
            look_type_ex: 0,
            // The script changes the clothes, not what the player rides.
            look_mount: self
                .creatures
                .get(cid)
                .map_or(0, |k| k.base().outfit.look_mount),
        };
        // Players, and NPCs through `npc:setOutfit` (TFS `luaCreatureSetOutfit`).
        if self.creatures.player(cid).is_none() && self.creatures.npc(cid).is_none() {
            return Err("setOutfit: not a player or npc".into());
        }
        if !self.script_allows_outfit(cid, &new_outfit) {
            return Ok(());
        }
        self.internal_creature_change_outfit(cid, &new_outfit);
        Ok(())
    }
}

/// Stock 7.72 client looktype range — `gameserver` `sendOutfitWindow` else-branch.
fn classic_772_looktype_range(sex: PlayerSex, premium: bool) -> (u16, u16) {
    match sex {
        PlayerSex::Male => {
            if premium {
                (128, 134)
            } else {
                (128, 131)
            }
        }
        PlayerSex::Female => {
            if premium {
                (136, 142)
            } else {
                (136, 139)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{beat_driven_test_world, insert_spectator_player, test_player};
    use tfs_rust_common::{Position, ProtocolVersion};
    use tfs_rust_content::outfits::{Outfit, OutfitDatabase};
    use tfs_rust_net::NetworkMessage;

    /// 8.2 tutorial hint `0xDC` and automap mark `0xDD`, read by the 8.60 client
    /// (0x4145d0, 0x414780); not sent to an 8.0 client.
    #[test]
    fn tutorial_hint_and_map_mark_from_8_2() {
        for (version, expect) in [
            (ProtocolVersion::V800, false),
            (ProtocolVersion::V860, true),
        ] {
            let mut world = beat_driven_test_world();
            world.codec = Codec::from_version(version).expect("codec");
            let conn = ConnId(3);
            let cid = insert_spectator_player(
                &mut world,
                conn,
                test_player("Guide", Position::new(100, 100, 7)),
            );
            let id = slotmap::Key::data(&cid).as_ffi();
            assert_eq!(world.lua_script_send_tutorial(id, 5).unwrap(), expect);
            assert_eq!(
                world
                    .lua_script_add_map_mark(id, (100, 101, 7), 3, "Depot")
                    .unwrap(),
                expect
            );
            let pkts = world
                .sessions
                .outgoing
                .get(&conn)
                .cloned()
                .unwrap_or_default();
            let hint = pkts.iter().find(|b| b.first() == Some(&0xDC));
            let mark = pkts.iter().find(|b| b.first() == Some(&0xDD));
            if expect {
                assert_eq!(hint.unwrap()[..], [0xDC, 5]);
                assert_eq!(
                    mark.unwrap()[..],
                    [
                        0xDD, 100, 0, 101, 0, 7, 3, 5, 0, b'D', b'e', b'p', b'o', b't'
                    ]
                );
            } else {
                assert!(hint.is_none() && mark.is_none());
            }
        }
    }

    fn load_test_outfits() -> OutfitDatabase {
        let mut outfits = std::collections::HashMap::new();
        for (sex, base) in [(1u8, 128u16), (0u8, 136u16)] {
            for i in 0..7u16 {
                let looktype = base + i;
                outfits.insert(
                    looktype,
                    Outfit {
                        looktype,
                        outfit_type: sex,
                        name: format!("Outfit{looktype}"),
                        premium: i >= 4,
                        unlocked: true,
                        enabled: true,
                    },
                );
            }
        }
        OutfitDatabase { outfits }
    }

    fn setup_player(world: &mut GameWorld, name: &str, conn: ConnId) -> CreatureId {
        let pos = Position::new(100, 100, 7);
        insert_spectator_player(world, conn, test_player(name, pos))
    }

    #[test]
    fn change_outfit_updates_look_and_broadcasts_0x8e() {
        let mut world = beat_driven_test_world();
        world.outfits_db = std::sync::Arc::new(load_test_outfits());
        world.codec = Codec::from_version(ProtocolVersion::V772).expect("772");
        let conn = ConnId(1);
        let cid = setup_player(&mut world, "Hero", conn);

        world.player_change_outfit(
            conn,
            cid,
            SetOutfitPayload {
                look_type: 130,
                look_head: 10,
                look_body: 20,
                look_legs: 30,
                look_feet: 40,
                look_addons: 0,
                look_mount: 0,
            },
        );

        let CreatureKind::Player(p) = world.creatures.get(cid).unwrap() else {
            panic!("player");
        };
        assert_eq!(p.base.outfit.look_type, 130);
        assert_eq!(p.base.outfit.look_head, 10);

        let pkts = world
            .sessions
            .outgoing
            .get(&conn)
            .cloned()
            .unwrap_or_default();
        assert!(
            pkts.iter().any(|b| b.first() == Some(&0x8E)),
            "expected CREATURE_OUTFIT 0x8E broadcast, got {pkts:?}"
        );
    }

    #[test]
    fn request_outfit_772_classic_sends_0xc8_range() {
        let mut world = beat_driven_test_world();
        world.outfits_db = std::sync::Arc::new(load_test_outfits());
        world.codec = Codec::from_version(ProtocolVersion::V772).expect("772");
        let conn = ConnId(2);
        let cid = setup_player(&mut world, "Citizen", conn);
        if let Some(p) = world.creatures.player_mut(cid) {
            p.operating_system = 1; // stock client
            p.sex = PlayerSex::Male;
            p.premium_ends_at = 0;
        }

        world.player_request_outfit(conn, cid);
        let pkts = world.sessions.outgoing.remove(&conn).unwrap_or_default();
        let body = pkts
            .into_iter()
            .find(|b| b.first() == Some(&0xC8))
            .expect("0xC8");
        assert!(body.len() >= 1 + 6 + 4);
        let mut msg = NetworkMessage::from_bytes(&body[1..]);
        let look = msg.read_u16().unwrap();
        assert!(look != 0);
        let _h = msg.read_u8().unwrap();
        let _b = msg.read_u8().unwrap();
        let _l = msg.read_u8().unwrap();
        let _f = msg.read_u8().unwrap();
        assert_eq!(msg.read_u16().unwrap(), 128);
        assert_eq!(msg.read_u16().unwrap(), 131); // free account
    }

    #[test]
    fn parse_set_outfit_772_ignores_trailing_addons() {
        use tfs_rust_common::game_packet::GamePacket;
        use tfs_rust_net::game_parse::parse_game_opcode;

        let mut msg = NetworkMessage::new();
        msg.write_u16(128);
        msg.write_u8(1);
        msg.write_u8(2);
        msg.write_u8(3);
        msg.write_u8(4);
        let pkt = parse_game_opcode(0xD3, &mut msg, ProtocolVersion::V772).unwrap();
        match pkt {
            GamePacket::SetOutfit(p) => {
                assert_eq!(p.look_type, 128);
                assert_eq!(p.look_addons, 0);
                assert_eq!(p.look_mount, 0);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn premium_outfit_rejected_for_free_account() {
        let mut world = beat_driven_test_world();
        world.outfits_db = std::sync::Arc::new(load_test_outfits());
        world.codec = Codec::from_version(ProtocolVersion::V772).expect("772");
        let conn = ConnId(3);
        let cid = setup_player(&mut world, "Free", conn);
        if let Some(p) = world.creatures.player_mut(cid) {
            p.premium_ends_at = 0;
            p.base.outfit.look_type = 128;
        }

        world.player_change_outfit(
            conn,
            cid,
            SetOutfitPayload {
                look_type: 134, // premium warrior
                look_head: 0,
                look_body: 0,
                look_legs: 0,
                look_feet: 0,
                look_addons: 0,
                look_mount: 0,
            },
        );
        let CreatureKind::Player(p) = world.creatures.get(cid).unwrap() else {
            panic!("player");
        };
        assert_eq!(p.base.outfit.look_type, 128);
    }

    #[test]
    fn add_outfit_ors_addons_and_remove_keeps_zero_mask() {
        let mut world = beat_driven_test_world();
        let cid = setup_player(&mut world, "Hero", ConnId(9));

        assert!(world.player_add_outfit(cid, 128, 0));
        assert!(world.player_add_outfit(cid, 128, 1));
        assert!(world.player_add_outfit(cid, 128, 2));
        let CreatureKind::Player(p) = world.creatures.get(cid).unwrap() else {
            panic!("player");
        };
        assert_eq!(p.outfits[0].addons, 3);

        assert_eq!(world.player_remove_outfit_addon(cid, 128, 1), Some(true));
        let CreatureKind::Player(p) = world.creatures.get(cid).unwrap() else {
            panic!("player");
        };
        assert_eq!(p.outfits.len(), 1);
        assert_eq!(p.outfits[0].addons, 2);

        assert_eq!(world.player_remove_outfit_addon(cid, 999, 1), Some(false));
        assert_eq!(world.player_remove_outfit(cid, 128), Some(true));
        assert_eq!(world.player_remove_outfit(cid, 128), Some(false));
    }

    #[test]
    fn has_outfit_follows_can_wear_on_800() {
        let mut world = beat_driven_test_world();
        world.outfits_db = std::sync::Arc::new(load_test_outfits());
        world.codec = Codec::from_version(ProtocolVersion::V800).expect("800");
        let cid = setup_player(&mut world, "Hero", ConnId(10));

        assert!(world.player_can_wear(cid, 128, 0));
        assert!(!world.player_can_wear(cid, 128, 1));
        assert!(world.player_add_outfit(cid, 128, 1));
        assert!(world.player_can_wear(cid, 128, 1));
        assert!(!world.player_can_wear(cid, 128, 2));
        assert!(world.player_can_wear(cid, 128, 0));
    }
}
