//! Item ability apply/remove on equip — TFS `MoveEvent::EquipItem` / `DeEquipItem`.
//!
//! Domain: `src/movement.cpp` `EquipItem` / `DeEquipItem` (abilities from `items.xml`).
//! Outcomes: transform-on-equip, speed / skill / stat / regen / suppress / mana shield /
//! invisible — matching TFS `changeSpeed` + `setVarSkill` / `setVarStats` + conditions.

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::enums::ConditionType;
use tfs_rust_content::item_abilities::{
    CONDITION_DRUNK, ItemAbilities, STAT_MAGICPOINTS, STAT_MAXHITPOINTS, STAT_MAXMANAPOINTS,
    STAT_SOULPOINTS,
};

use crate::condition::{ActiveCondition, ConditionData, add_condition_merge};
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};

impl GameWorld {
    /// TFS `Game::changeSpeed` — adjust `varSpeed` and announce (`game.cpp` ~3855).
    pub(crate) fn change_creature_speed(&mut self, cid: CreatureId, delta: i32) {
        if let Some(kind) = self.creatures.get_mut(cid) {
            kind.base_mut().var_speed += delta;
        }
        self.announce_creature_speed(cid);
    }

    /// TFS `Player::sendIcons` / 772 `TPlayer::CheckState` — `0xA2` condition icons.
    ///
    /// 772 only sends when the state byte changes (`crplayer.cc:1249-1252`). We keep
    /// [`Player::client_icons`] as `OldState` and skip redundant packets.
    pub(crate) fn send_player_icons(&mut self, cid: CreatureId) {
        let icons = self.player_client_icons(cid, None);
        self.send_player_icon_state(cid, icons);
    }

    /// 772 `TSkillBase::SetTimer` runs `DelTimer` first (`crskill.cc:1206-1213`),
    /// and both call `CheckState`: re-arming a running timer first sends the
    /// state without it. Call before replacing a player's `ctype` timer.
    pub(crate) fn send_player_icons_timer_cleared(
        &mut self,
        cid: CreatureId,
        ctype: ConditionType,
    ) {
        let icons = self.player_client_icons(cid, Some(ctype));
        self.send_player_icon_state(cid, icons);
    }

    fn send_player_icon_state(&mut self, cid: CreatureId, icons: u16) {
        let prev = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.client_icons,
            _ => return,
        };
        if prev == icons {
            return;
        }
        let Some(conn_id) = self.conn_for_creature(cid).or_else(|| {
            // Fallback if reverse index drifted (should not happen after `register_conn_mapping`).
            self.sessions
                .conn_to_creature
                .iter()
                .find_map(|(c, id)| (*id == cid).then_some(*c))
        }) else {
            tracing::debug!(?cid, icons, "send_player_icons: no conn mapping — skipped");
            return;
        };
        if let Some(p) = self.creatures.player_mut(cid) {
            p.client_icons = icons;
        }
        use tfs_rust_net::outgoing_extra::{send_icons, send_icons_classic};
        let packet = if self.codec.caps().icons_u16 {
            send_icons(icons).into_bytes()
        } else {
            send_icons_classic(icons).into_bytes()
        };
        self.enqueue_outgoing(conn_id, packet);
    }

    /// TFS `Player::getClientIcons` — `player.cpp` ~387–415 (subset: conditions + suppress).
    fn player_client_icons(&self, cid: CreatureId, cleared: Option<ConditionType>) -> u16 {
        use tfs_rust_content::item_abilities::{
            CONDITION_BLEEDING, CONDITION_CURSED, CONDITION_DAZZLED, CONDITION_DROWN,
            CONDITION_ENERGY, CONDITION_FIRE, CONDITION_FREEZING, CONDITION_POISON,
        };
        // `src/const.h` ICON_* bits.
        const ICON_POISON: u16 = 1 << 0;
        const ICON_BURN: u16 = 1 << 1;
        const ICON_ENERGY: u16 = 1 << 2;
        const ICON_DRUNK: u16 = 1 << 3;
        const ICON_MANASHIELD: u16 = 1 << 4;
        const ICON_PARALYZE: u16 = 1 << 5;
        const ICON_HASTE: u16 = 1 << 6;
        const ICON_SWORDS: u16 = 1 << 7;
        const ICON_DROWNING: u16 = 1 << 8;
        const ICON_FREEZING: u16 = 1 << 9;
        const ICON_DAZZLED: u16 = 1 << 10;
        const ICON_CURSED: u16 = 1 << 11;
        // 8.4 "You are strengthened" (bit 12 on the 8.60 client, `caps.icon_strengthened`).
        const ICON_STRENGTHENED: u16 = 1 << 12;
        const ICON_BLEEDING: u16 = 1 << 15;
        let strengthened_icon = self.codec.caps().icon_strengthened;

        let Some(p) = self.creatures.player(cid) else {
            return 0;
        };
        let suppress = p.condition_suppressions;
        let mut icons: u16 = 0;
        for cond in &p.base.active_conditions {
            // `CheckState` tests `TimerValue() > 0` (`crplayer.cc:1223-1245`): a timer
            // whose last Event ran stays listed until the next tick but shows no icon.
            let spent_poison = cond.ctype == ConditionType::Poison
                && matches!(cond.data, ConditionData::Damage { total_rank: 0, .. });
            if Some(cond.ctype) == cleared || !cond.skill_effect_active() || spent_poison {
                continue;
            }
            if let ConditionData::SpellBuff(b) = &cond.data {
                if strengthened_icon && b.flags & crate::condition::BUFF_STRENGTHENED != 0 {
                    icons |= ICON_STRENGTHENED;
                }
                continue;
            }
            let bit = match cond.ctype {
                ConditionType::Poison if suppress & CONDITION_POISON == 0 => ICON_POISON,
                ConditionType::Fire if suppress & CONDITION_FIRE == 0 => ICON_BURN,
                ConditionType::Energy if suppress & CONDITION_ENERGY == 0 => ICON_ENERGY,
                ConditionType::Drunk if suppress & CONDITION_DRUNK == 0 => ICON_DRUNK,
                ConditionType::ManaShield => ICON_MANASHIELD,
                ConditionType::Paralyze => ICON_PARALYZE,
                ConditionType::Haste => ICON_HASTE,
                ConditionType::Infight => ICON_SWORDS,
                ConditionType::Freezing if suppress & CONDITION_FREEZING == 0 => ICON_FREEZING,
                ConditionType::Dazzled if suppress & CONDITION_DAZZLED == 0 => ICON_DAZZLED,
                ConditionType::Cursed if suppress & CONDITION_CURSED == 0 => ICON_CURSED,
                ConditionType::Bleeding if suppress & CONDITION_BLEEDING == 0 => ICON_BLEEDING,
                _ => 0,
            };
            // Drown uses CONDITION_DROWN bit in suppressions; we have no Drown ctype yet.
            let _ = CONDITION_DROWN;
            let _ = ICON_DROWNING;
            icons |= bit;
        }
        if p.base.drunkenness > 0
            && suppress & CONDITION_DRUNK == 0
            && cleared != Some(ConditionType::Drunk)
        {
            icons |= ICON_DRUNK;
        }
        // 8.4: "strengthened" for any temporary skill boost, rings included (TibiaWiki
        // "Updates/8.4"; see docs/860/TIBIAWIKI_UPDATES_780_860.md): a running skill
        // timer that raises a skill, or a dressed ring whose boost is active.
        if self.codec.caps().icon_strengthened && self.player_is_strengthened(cid, cleared) {
            icons |= ICON_STRENGTHENED;
        }
        // 772 `CheckState` — swords while `RoundNr < EarliestLogoutRound` (`crplayer.cc:1246`).
        // Also covers the case where Infight was cleared early but the logout round remains.
        if p.earliest_logout_round > self.clock.round_nr {
            icons |= ICON_SWORDS;
        }
        // 8.5 icons (`ProtocolCaps::pz_icons`). The protection-zone block replaces the
        // logout block icon while it lasts (TibiaWiki `Protection Zone Block` rev 253143).
        if self.codec.caps().pz_icons {
            const ICON_PZ_BLOCK: u16 = 1 << 13;
            const ICON_PZ: u16 = 1 << 14;
            if p.earliest_protection_zone_round > self.clock.round_nr {
                icons = (icons & !ICON_SWORDS) | ICON_PZ_BLOCK;
            }
            if self.tile_in_protection_zone(p.base.position) {
                icons |= ICON_PZ;
            }
        }
        icons
    }

    /// Whether a temporary skill boost is running (8.4 strengthened icon): an
    /// `Attributes` timer with a positive skill, or a ring with an active skill boost.
    fn player_is_strengthened(&self, cid: CreatureId, cleared: Option<ConditionType>) -> bool {
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        let timer = cleared != Some(ConditionType::Attributes)
            && p.base.active_conditions.iter().any(|c| {
                matches!(
                    c.data,
                    ConditionData::Attributes { melee, shielding, distance, magic }
                        if melee > 0 || shielding > 0 || distance > 0 || magic > 0
                ) && c.skill_effect_active()
            });
        let ring = crate::inventory::InventorySlot::Ring as u8;
        let ring_boost = p.is_item_ability_enabled(ring)
            && self
                .get_player_inventory_item(cid, ring)
                .and_then(|iid| self.items.get(iid))
                .and_then(|item| self.items_db.items.get(&item.item_type))
                // Fist to shielding; fishing is not a fighting skill.
                .is_some_and(|it| it.abilities.skills[..6].iter().any(|&v| v > 0));
        timer || ring_boost
    }

    /// TFS `MoveEvent::EquipItem` ability body — `movement.cpp` ~716–813.
    pub(crate) fn apply_equip_item_abilities(
        &mut self,
        cid: CreatureId,
        item_id: ItemId,
        slot: u8,
    ) {
        let already = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.is_item_ability_enabled(slot),
            _ => return,
        };
        if already {
            return;
        }

        let Some(item_type) = self.items.get(item_id).map(|i| i.item_type) else {
            return;
        };
        let type_charges = self
            .items_db
            .items
            .get(&item_type)
            .and_then(|it| (!it.stackable() && it.charges != 0).then_some(it.charges));
        if let Some(charges) = type_charges
            && let Some(item) = self.items.get_mut(item_id)
            && !item.attributes.as_deref().is_some_and(|a| a.has_charges())
        {
            item.set_charges(charges.min(u32::from(u16::MAX)) as u16);
        }

        // 7.72 `NotifyChangeInventory` (`cract.cc`) counts a `SKILLBOOST` only when the
        // object's `BODYPOSITION` is the slot it is in: a ring in a hand boosts nothing.
        if !self.item_boosts_in_slot(item_type, slot) {
            return;
        }
        // Ring changes on equip are the 7.72 `moveuse.dat` Movement rules, run after
        // `NotifyCreature` (`movement_event.rs`); the abilities follow the current type.
        let ability_type = item_type;

        let abilities = self
            .items_db
            .items
            .get(&ability_type)
            .map_or_default(|it| it.abilities.clone());

        if let Some(p) = self.creatures.player_mut(cid) {
            p.set_item_ability(slot, true);
        }

        self.apply_item_abilities_delta(cid, slot, &abilities, 1);
    }

    /// TFS `MoveEvent::DeEquipItem` ability body — `movement.cpp` ~816–893.
    pub(crate) fn remove_equip_item_abilities(
        &mut self,
        cid: CreatureId,
        item_id: ItemId,
        slot: u8,
    ) {
        let enabled = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.is_item_ability_enabled(slot),
            _ => return,
        };
        if !enabled {
            return;
        }

        let Some(item_type) = self.items.get(item_id).map(|i| i.item_type) else {
            if let Some(p) = self.creatures.player_mut(cid) {
                p.set_item_ability(slot, false);
            }
            return;
        };

        let abilities = self
            .items_db
            .items
            .get(&item_type)
            .map_or_default(|it| it.abilities.clone());

        if let Some(p) = self.creatures.player_mut(cid) {
            p.set_item_ability(slot, false);
        }

        self.apply_item_abilities_delta(cid, slot, &abilities, -1);
    }

    /// 7.72 `NotifyChangeInventory` after a body object changed type in place
    /// (`cract.cc`): the old type's boosts go, the new type's come, and the skills are
    /// sent once.
    pub(crate) fn swap_equip_item_abilities(
        &mut self,
        cid: CreatureId,
        slot: u8,
        old_type: ItemTypeId,
        new_type: ItemTypeId,
    ) {
        let abilities_of = |world: &Self, ty: u16| {
            world
                .items_db
                .items
                .get(&ItemTypeId(ty))
                .map_or_default(|it| it.abilities.clone())
        };
        let old = abilities_of(self, old_type.get());
        let new = abilities_of(self, new_type.get());
        let a = self.apply_item_abilities_delta_quiet(cid, slot, &old, -1);
        let b = self.apply_item_abilities_delta_quiet(cid, slot, &new, 1);
        self.send_ability_updates(cid, a.merge(b));
    }

    /// Apply (`sign = 1`) or reverse (`sign = -1`) one item's ability modifiers.
    fn apply_item_abilities_delta(
        &mut self,
        cid: CreatureId,
        slot: u8,
        abilities: &ItemAbilities,
        sign: i32,
    ) {
        let updates = self.apply_item_abilities_delta_quiet(cid, slot, abilities, sign);
        self.send_ability_updates(cid, updates);
    }

    /// Skills, then player data, then icons, for what an ability change touched.
    fn send_ability_updates(&mut self, cid: CreatureId, updates: AbilityUpdates) {
        if updates.skills {
            self.send_player_skills(cid);
        }
        if updates.stats {
            self.send_player_stats(cid);
        }
        // A skill ring changes the 8.4 strengthened icon.
        if updates.icons || (updates.skills && self.codec.caps().icon_strengthened) {
            self.send_player_icons(cid);
        }
    }

    /// [`Self::apply_item_abilities_delta`] without the client updates.
    fn apply_item_abilities_delta_quiet(
        &mut self,
        cid: CreatureId,
        slot: u8,
        abilities: &ItemAbilities,
        sign: i32,
    ) -> AbilityUpdates {
        let mut need_icons = false;

        if abilities.invisible {
            need_icons = true;
            if sign > 0 {
                if let Some(kind) = self.creatures.get_mut(cid) {
                    add_condition_merge(
                        &mut kind.base_mut().active_conditions,
                        ActiveCondition::new(
                            u32::from(slot),
                            u32::from(slot),
                            ConditionType::Invisible,
                            ConditionData::Generic { ticks: -1 },
                            None,
                        ),
                    );
                }
                // TFS `ConditionInvisible::startCondition` → `internalCreatureChangeVisible(false)`.
                self.announce_player_change_visible(cid, false);
            } else {
                let still_invisible = if let Some(kind) = self.creatures.get_mut(cid) {
                    kind.base_mut().active_conditions.retain(|c| {
                        !(c.ctype == ConditionType::Invisible && c.id == u32::from(slot))
                    });
                    kind.base().is_invisible()
                } else {
                    false
                };
                if !still_invisible {
                    // `ConditionInvisible::endCondition` → visible again when no other invis.
                    self.announce_player_change_visible(cid, true);
                }
            }
        }

        if abilities.mana_shield {
            need_icons = true;
            if sign > 0 {
                if let Some(kind) = self.creatures.get_mut(cid) {
                    add_condition_merge(
                        &mut kind.base_mut().active_conditions,
                        ActiveCondition::new(
                            u32::from(slot),
                            u32::from(slot),
                            ConditionType::ManaShield,
                            ConditionData::Generic { ticks: -1 },
                            None,
                        ),
                    );
                }
            } else if let Some(kind) = self.creatures.get_mut(cid) {
                kind.base_mut()
                    .active_conditions
                    .retain(|c| !(c.ctype == ConditionType::ManaShield && c.id == u32::from(slot)));
            }
        }

        if abilities.speed != 0 {
            self.change_creature_speed(cid, abilities.speed * sign);
        }

        if abilities.condition_suppressions != 0 {
            need_icons = true;
            if let Some(p) = self.creatures.player_mut(cid) {
                if sign > 0 {
                    p.condition_suppressions |= abilities.condition_suppressions;
                    if abilities.condition_suppressions & CONDITION_DRUNK != 0 {
                        p.base.drunkenness = 0;
                    }
                } else {
                    p.condition_suppressions &= !abilities.condition_suppressions;
                }
            }
        }

        // 7.72 `NotifyChangeInventory` (`cract.cc`) sends the skills whenever a
        // `SKILLBOOST` delta changed: speed, illusion, regeneration, mana shield and the
        // drunk guard are skills there too, not only the combat skills.
        let mut need_skills = abilities.speed != 0
            || abilities.invisible
            || abilities.mana_shield
            || abilities.regeneration
            || abilities.condition_suppressions != 0;
        let mut need_stats = false;

        if let Some(p) = self.creatures.player_mut(cid) {
            for (i, &delta) in abilities.skills.iter().enumerate() {
                if delta != 0 {
                    p.dact_skills[i] += delta * sign;
                    need_skills = true;
                }
            }

            for (i, &delta) in abilities.stats.iter().enumerate() {
                if delta != 0 {
                    p.var_stats[i] += delta * sign;
                    need_stats = true;
                }
            }

            for (i, &pct) in abilities.stats_percent.iter().enumerate() {
                if pct == 0 {
                    continue;
                }
                let default = match i {
                    STAT_MAXHITPOINTS => p.base.max_health,
                    STAT_MAXMANAPOINTS => p.max_mana,
                    STAT_SOULPOINTS => p.economy.soul,
                    STAT_MAGICPOINTS => p.skills.maglevel,
                    _ => 0,
                };
                let adj = ((default as f32) * (((pct - 100) as f32) / 100.0)).floor() as i32;
                if adj != 0 {
                    p.var_stats[i] += adj * sign;
                    need_stats = true;
                }
            }
        }

        // Slot still holds the item during de-equip — increment DAct rather than rescan.
        if abilities.regeneration {
            let dact = abilities.health_ticks / 1000;
            if let Some(p) = self.creatures.player_mut(cid) {
                if sign > 0 {
                    p.item_regen_interval = p.item_regen_interval.saturating_add(dact);
                } else {
                    p.item_regen_interval = p.item_regen_interval.saturating_sub(dact);
                }
            }
        }
        AbilityUpdates {
            skills: need_skills,
            stats: need_stats,
            icons: need_icons,
        }
    }

    /// TFS `Player::sendCreatureChangeVisible` player branch — empty outfit when invisible.
    ///
    /// C++: `player.h` ~789–800 (`Outfit_t{}` vs `getCurrentOutfit`).
    pub(crate) fn announce_player_change_visible(&mut self, cid: CreatureId, visible: bool) {
        if self.monster_invisibility_hides_from_tile(cid) {
            self.sync_monster_invisibility_on_tile(cid, visible);
            return;
        }
        let Some(kind) = self.creatures.get(cid) else {
            return;
        };
        let pos = kind.position();
        let wire_id = crate::login_out::creature_wire_id(cid, kind);
        let outfit = if visible {
            let o = &kind.base().outfit;
            tfs_rust_net::creature_encode::OutfitWire {
                look_type: o.look_type.max(0) as u16,
                look_head: o.look_head.clamp(0, 255) as u8,
                look_body: o.look_body.clamp(0, 255) as u8,
                look_legs: o.look_legs.clamp(0, 255) as u8,
                look_feet: o.look_feet.clamp(0, 255) as u8,
                look_addons: o.look_addons.clamp(0, 255) as u8,
                look_mount: 0,
                look_type_ex: 0,
            }
        } else {
            tfs_rust_net::creature_encode::OutfitWire {
                look_type: 0,
                look_head: 0,
                look_body: 0,
                look_legs: 0,
                look_feet: 0,
                look_addons: 0,
                look_mount: 0,
                look_type_ex: 0,
            }
        };
        let msg = self
            .codec
            .encode_creature_outfit(wire_id, &self.codec.known_look(outfit));
        // `AnnounceChangedCreature(CREATURE_OUTFIT_CHANGED)` (`operate.cc:61-90`): knowers in
        // game state only.
        self.broadcast_to_knowers(cid, pos, wire_id, msg.into_bytes());
    }

    /// `NotifyChangeInventory` (`cract.c:700-727`) after a boosted body object of
    /// `item_type` left slot `slot`: its boosts go, then the skills and the state icons.
    /// The caller sends the player data, which 7.72 always sends last.
    pub(crate) fn strip_departed_item_abilities(
        &mut self,
        cid: CreatureId,
        slot: u8,
        item_type: ItemTypeId,
    ) {
        let Some(p) = self.creatures.player_mut(cid) else {
            return;
        };
        if !p.is_item_ability_enabled(slot) {
            return;
        }
        p.set_item_ability(slot, false);
        let abilities = self
            .items_db
            .items
            .get(&item_type)
            .map_or_default(|it| it.abilities.clone());
        let updates = self.apply_item_abilities_delta_quiet(cid, slot, &abilities, -1);
        if updates.skills {
            self.send_player_skills(cid);
        }
        if updates.icons {
            self.send_player_icons(cid);
        }
    }

    /// Prefer `resolve_item_parent_cylinder` / `Cylinder::Inventory` (DEC-1). Kept for
    /// debugging when parent links are missing.
    #[allow(dead_code)]
    pub(crate) fn find_equipment_owner(&self, item_id: ItemId) -> Option<(CreatureId, u8)> {
        for (cid, kind) in self.creatures.iter() {
            let CreatureKind::Player(p) = kind else {
                continue;
            };
            for (idx, slot_item) in p.equipment_slots.iter().enumerate() {
                if *slot_item == Some(item_id) {
                    return Some((cid, (idx as u8) + 1));
                }
            }
        }
        None
    }
}

/// Which client updates an ability change needs.
#[derive(Debug, Clone, Copy, Default)]
struct AbilityUpdates {
    skills: bool,
    stats: bool,
    icons: bool,
}

impl AbilityUpdates {
    fn merge(self, other: Self) -> Self {
        Self {
            skills: self.skills || other.skills,
            stats: self.stats || other.stats,
            icons: self.icons || other.icons,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::InventorySlot;
    use crate::item::attributes::DecayState;
    use crate::test_support::{insert_player, minimal_world, test_player};
    use tfs_rust_common::Position;
    use tfs_rust_content::otb::ItemType;

    fn register_type(world: &mut GameWorld, item_type_id: ItemTypeId, mut it: ItemType) {
        it.id = item_type_id.get();
        it.server_id = item_type_id.get();
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(item_type_id, it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }

    fn equip_with_abilities(
        world: &mut GameWorld,
        cid: CreatureId,
        slot: u8,
        item_type_id: ItemTypeId,
        abilities: ItemAbilities,
    ) -> ItemId {
        let mut it = ItemType::default();
        it.abilities = abilities;
        // Boosts count only in the object's own body position (`cract.cc`).
        it.slot_position = 1 << (slot - 1);
        register_type(world, item_type_id, it);
        let iid = world
            .items
            .insert(crate::item::Item::new_single(item_type_id));
        if let Some(p) = world.creatures.player_mut(cid) {
            let idx = crate::inventory::slot_to_array_index(slot).expect("slot");
            p.equipment_slots[idx] = Some(iid);
        }
        world.apply_equip_item_abilities(cid, iid, slot);
        iid
    }

    #[test]
    fn boots_of_haste_adds_var_speed_on_equip_and_clears_on_deequip() {
        let mut world = minimal_world();
        let cid = insert_player(
            &mut world,
            test_player("BootsTest", Position::new(100, 100, 7)),
        );
        let slot = InventorySlot::Feet as u8;
        let mut abl = ItemAbilities::default();
        abl.speed = 20;
        let iid = equip_with_abilities(&mut world, cid, slot, ItemTypeId(2195), abl);
        assert_eq!(
            match world.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => p.base.var_speed,
                _ => panic!(),
            },
            20
        );
        world.remove_equip_item_abilities(cid, iid, slot);
        assert_eq!(
            match world.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => p.base.var_speed,
                _ => panic!(),
            },
            0
        );
    }

    /// 8.4: a skill ring shows the strengthened icon (`0xA2` bit `0x1000`, 8.60 client
    /// tooltip table); 8.0 has no such icon.
    #[test]
    fn skill_ring_shows_strengthened_icon_from_8_4() {
        for (version, expect) in [
            (tfs_rust_common::ProtocolVersion::V800, false),
            (tfs_rust_common::ProtocolVersion::V860, true),
        ] {
            let mut world = minimal_world();
            world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
            let conn = tfs_rust_common::ConnId(7);
            let cid = crate::test_support::insert_spectator_player(
                &mut world,
                conn,
                test_player("Ringer", Position::new(100, 100, 7)),
            );
            let mut abl = ItemAbilities::default();
            abl.skills[tfs_rust_common::enums::Skill::Sword as usize] = 4;
            let iid = equip_with_abilities(
                &mut world,
                cid,
                InventorySlot::Ring as u8,
                ItemTypeId(3091),
                abl,
            );
            let icons = |world: &GameWorld| {
                world.sessions.outgoing.get(&conn).and_then(|pkts| {
                    pkts.iter()
                        .rev()
                        .find(|b| b.first() == Some(&0xA2))
                        .map(|b| u16::from_le_bytes([b[1], b[2]]))
                })
            };
            assert_eq!(
                icons(&world).is_some_and(|i| i & 0x1000 != 0),
                expect,
                "{version}"
            );
            world.remove_equip_item_abilities(cid, iid, InventorySlot::Ring as u8);
            assert!(icons(&world).is_none_or(|i| i & 0x1000 == 0), "{version}");
        }
    }

    #[test]
    fn skill_ring_adds_var_skill_for_combat_reads() {
        let mut world = minimal_world();
        let cid = insert_player(
            &mut world,
            test_player("SkillRing", Position::new(100, 100, 7)),
        );
        if let Some(p) = world.creatures.player_mut(cid) {
            p.skills.sword = 10;
        }
        let slot = InventorySlot::Ring as u8;
        let mut abl = ItemAbilities::default();
        abl.skills[tfs_rust_common::enums::Skill::Sword as usize] = 4;
        let _iid = equip_with_abilities(&mut world, cid, slot, ItemTypeId(2210), abl);
        let Some(CreatureKind::Player(p)) = world.creatures.get(cid) else {
            panic!()
        };
        assert_eq!(p.skill_level(crate::player::combat::SkillNr::Sword), 14);
    }

    #[test]
    fn inactive_time_ring_transforms_and_applies_speed() {
        let mut world = minimal_world();
        let cid = insert_player(
            &mut world,
            test_player("TimeRing", Position::new(100, 100, 7)),
        );
        let slot = InventorySlot::Ring as u8;

        let mut inactive = ItemType::default();
        inactive.slot_position = 1 << (slot - 1);
        inactive
            .xml_attributes
            .insert("transformequipto".into(), "2206".into());
        register_type(&mut world, ItemTypeId(2169), inactive);

        let mut active = ItemType::default();
        active.slot_position = 1 << (slot - 1);
        active.abilities.speed = 30;
        active.decay_time = 600;
        active.decay_to = 0;
        active
            .xml_attributes
            .insert("duration".into(), "600".into());
        active.xml_attributes.insert("decayto".into(), "0".into());
        active
            .xml_attributes
            .insert("transformdeequipto".into(), "2169".into());
        register_type(&mut world, ItemTypeId(2206), active);

        let iid = world.items.insert(crate::item::Item::new_single(2169));
        if let Some(p) = world.creatures.player_mut(cid) {
            p.equipment_slots[slot_to_idx(slot)] = Some(iid);
        }
        if let Some(item) = world.items.get_mut(iid) {
            item.parent = Some(crate::cylinder::Cylinder::Inventory {
                player_id: cid,
                slot,
            });
        }
        // 7.72 `Move`: `NotifyCreature`, then the `moveuse.dat` Movement rule changes the
        // dressed ring and `Change` swaps the boosts (`operate.cc`, `cract.cc`).
        world.apply_equip_item_abilities(cid, iid, slot);
        world.fire_movement_event(iid);

        assert_eq!(
            world.items.get(iid).map(|i| i.item_type),
            Some(ItemTypeId(2206))
        );
        assert_eq!(
            match world.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => p.base.var_speed,
                _ => panic!(),
            },
            30
        );
        assert!(
            world
                .items
                .get(iid)
                .is_some_and(|i| i.decaying() == DecayState::True),
            "active ring should be decaying"
        );

        world.remove_equip_item_abilities(cid, iid, slot);
        if let Some(item) = world.items.get_mut(iid) {
            item.parent = None;
        }
        world.fire_movement_event(iid);
        assert_eq!(
            world.items.get(iid).map(|i| i.item_type),
            Some(ItemTypeId(2169))
        );
        assert_eq!(
            match world.creatures.get(cid) {
                Some(CreatureKind::Player(p)) => p.base.var_speed,
                _ => panic!(),
            },
            0
        );
    }

    #[test]
    fn life_ring_sets_item_regen_interval_not_regeneration_condition() {
        let mut world = minimal_world();
        let cid = insert_player(
            &mut world,
            test_player("LifeRing", Position::new(100, 100, 7)),
        );
        let slot = InventorySlot::Ring as u8;
        let mut abl = ItemAbilities::default();
        abl.regeneration = true;
        abl.health_gain = 1;
        abl.health_ticks = 3000;
        abl.mana_gain = 4;
        abl.mana_ticks = 3000;
        let iid = equip_with_abilities(&mut world, cid, slot, ItemTypeId(2205), abl);
        let Some(CreatureKind::Player(p)) = world.creatures.get(cid) else {
            panic!()
        };
        assert_eq!(
            p.item_regen_interval, 3,
            "life ring DAct = healthticks/1000"
        );
        assert!(
            !p.base
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::Regeneration),
            "pack items must not arm ConditionType::Regeneration"
        );
        world.remove_equip_item_abilities(cid, iid, slot);
        let Some(CreatureKind::Player(p)) = world.creatures.get(cid) else {
            panic!()
        };
        assert_eq!(p.item_regen_interval, 0);
    }

    #[test]
    fn dwarven_ring_suppresses_drunk() {
        let mut world = minimal_world();
        let cid = insert_player(
            &mut world,
            test_player("Dwarven", Position::new(100, 100, 7)),
        );
        if let Some(p) = world.creatures.player_mut(cid) {
            p.base.drunkenness = 10;
        }
        let slot = InventorySlot::Ring as u8;
        let mut abl = ItemAbilities::default();
        abl.condition_suppressions = CONDITION_DRUNK;
        let _iid = equip_with_abilities(&mut world, cid, slot, ItemTypeId(2215), abl);
        let (suppress, drunk) = match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => (p.condition_suppressions, p.base.drunkenness),
            _ => panic!(),
        };
        assert_eq!(suppress & CONDITION_DRUNK, CONDITION_DRUNK);
        assert_eq!(drunk, 0);
    }

    #[test]
    fn energy_ring_mana_shield_condition() {
        let mut world = minimal_world();
        let cid = insert_player(
            &mut world,
            test_player("Energy", Position::new(100, 100, 7)),
        );
        let slot = InventorySlot::Ring as u8;
        let mut abl = ItemAbilities::default();
        abl.mana_shield = true;
        let _iid = equip_with_abilities(&mut world, cid, slot, ItemTypeId(2204), abl);
        let has = match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p
                .base
                .active_conditions
                .iter()
                .any(|c| c.ctype == ConditionType::ManaShield),
            _ => false,
        };
        assert!(has);
    }

    #[test]
    fn stealth_ring_adds_invisible_condition() {
        let mut world = minimal_world();
        let cid = insert_player(
            &mut world,
            test_player("Stealth", Position::new(100, 100, 7)),
        );
        let slot = InventorySlot::Ring as u8;
        let mut abl = ItemAbilities::default();
        abl.invisible = true;
        let iid = equip_with_abilities(&mut world, cid, slot, ItemTypeId(2202), abl);
        let has = match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.base.is_invisible(),
            _ => false,
        };
        assert!(has);
        world.remove_equip_item_abilities(cid, iid, slot);
        let has = match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.base.is_invisible(),
            _ => true,
        };
        assert!(!has);
    }

    fn slot_to_idx(slot: u8) -> usize {
        crate::inventory::slot_to_array_index(slot).unwrap()
    }
}
