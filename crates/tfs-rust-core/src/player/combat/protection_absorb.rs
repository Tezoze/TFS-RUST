//! Player equipment absorb + jewelry WearOut.
//!
//! Pack surface: TFS `Player::blockHit` absorbPercent + `transformItem` charges
//! (`tvp-772/gameserver/src/player.cpp` ~1703–1731).
//! Corpus: `TCreature::Damage` PROTECTION+CLOTHES+BODYPOSITION+WearOut (`crmain.cc:540-574`).

use tfs_rust_common::enums::CombatType;
use tfs_rust_content::item_abilities::combat_absorb_index;

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::refused::LogRefused;

impl GameWorld {
    /// Reduce incoming damage from equipped `absorb_percent`, then WearOut chargeable jewelry.
    /// Sequential per item (`crmain.cc` / TFS `blockHit`). No-op for non-players.
    pub(crate) fn apply_player_protection_absorb(
        &mut self,
        target: CreatureId,
        combat_type: CombatType,
        mut primary: i32,
        mut secondary: i32,
    ) -> (i32, i32) {
        let slots = match self.creatures.get(target) {
            Some(CreatureKind::Player(p)) => p.equipment_slots,
            _ => return (primary, secondary),
        };
        // No 7.72 `ProtectionDamageTypes` mask has the periodic bits (32 poison, 64 fire,
        // 128 energy; `objects.srv`), so a field's timer `Damage` never reduces or wears
        // jewelry (`crmain.c` `TCreature::Damage` checks `PROTECTIONDAMAGETYPES & type`).
        if matches!(
            combat_type,
            CombatType::PoisonPeriodic | CombatType::FirePeriodic | CombatType::EnergyPeriodic
        ) {
            return (primary, secondary);
        }
        let absorb_idx = combat_absorb_index(combat_type);
        let mut wear: Vec<ItemId> = Vec::new();
        for (slot, slot_iid) in (1u8..).zip(slots) {
            let Some(slot_iid) = slot_iid else {
                continue;
            };
            let Some(item) = self.items.get(slot_iid) else {
                continue;
            };
            // `BODYPOSITION == b`: a talisman in the hand protects nobody.
            if !self.item_boosts_in_slot(item.item_type, slot) {
                continue;
            }
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                continue;
            };
            let pct = i32::from(it.abilities.absorb_percent[absorb_idx]);
            if pct == 0 {
                continue;
            }
            if it.charges > 0 && item.charges() == 0 {
                continue;
            }
            if primary >= 0 && secondary >= 0 {
                continue;
            }
            let factor = 100 - pct;
            primary = (primary * factor) / 100;
            secondary = (secondary * factor) / 100;
            if it.charges > 0 {
                wear.push(slot_iid);
            }
        }
        for iid in wear {
            self.player_protection_charge_wearout(target, iid);
        }
        (primary, secondary)
    }

    /// 772 WearOut `RemainingUses--` / destroy at 1 (`crmain.cc:554-564`).
    /// Uses the charges attribute, not stack `count` (weapons use count in strike wearout).
    fn player_protection_charge_wearout(&mut self, cid: CreatureId, iid: ItemId) {
        let charges = self.items.get(iid).map_or(0, |i| i.charges());
        if charges == 0 {
            return;
        }
        let slot = self.equipment_slot_for_item(cid, iid);
        let destroy = charges <= 1;
        if !destroy && let Some(item) = self.items.get_mut(iid) {
            item.set_charges(charges - 1);
        }
        let Some(slot) = slot else {
            return;
        };
        if destroy {
            self.internal_remove_item_from_inventory_slot(cid, slot, iid)
                .log_refused();
            self.items.remove(iid);
            self.recompute_player_inventory_weight(cid);
            self.broadcast_player_inventory_slot(cid, slot, None);
        } else {
            // `Change(Obj, REMAININGUSES, n)` announces nothing about the object itself
            // (only AMOUNT/liquid changes are announced) but `NotifyCreature` still sends
            // the player data (`operate.c` `Change`).
            let _ = (slot, iid);
            self.send_player_stats(cid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::{CombatDamage, CombatParams};
    use crate::inventory::InventorySlot;
    use crate::test_support::{insert_player, minimal_world, test_player};
    use tfs_rust_common::ItemTypeId;
    use tfs_rust_common::Position;
    use tfs_rust_content::item_abilities::combat_absorb_index;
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

    #[test]
    fn might_ring_absorbs_physical_and_wears_a_charge() {
        let mut world = minimal_world();
        let cid = insert_player(&mut world, test_player("Might", Position::new(100, 100, 7)));
        let mut it = ItemType {
            id: 2164,
            slot_position: 1 << (InventorySlot::Ring as u32 - 1),
            charges: 20,
            ..Default::default()
        };
        it.abilities.absorb_percent[combat_absorb_index(CombatType::Physical)] = 20;
        register_type(&mut world, ItemTypeId(2164), it);
        let typed = world.items_db.items.get(&ItemTypeId(2164)).expect("type");
        let iid = world
            .items
            .insert(crate::item::Item::from_item_type(typed, 1));
        let slot = InventorySlot::Ring as u8;
        if let Some(p) = world.creatures.player_mut(cid) {
            p.equipment_slots[crate::inventory::slot_to_array_index(slot).unwrap()] = Some(iid);
            p.base.health = 200;
            p.base.max_health = 200;
        }
        assert_eq!(world.items.get(iid).map(|i| i.charges()), Some(20));

        let applied = world.combat_execute_with_stimulus(
            None,
            cid,
            &CombatDamage {
                primary: (CombatType::Physical, -100),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams::default(),
        );
        assert_eq!(applied, 80, "20% absorb: 100 → 80");
        assert_eq!(world.items.get(iid).map(|i| i.charges()), Some(19));
        assert!(
            world.creatures.get(cid).is_some_and(
                |k| matches!(k, CreatureKind::Player(p) if p.equipment_slots[8] == Some(iid))
            ),
            "ring still equipped"
        );
    }

    #[test]
    fn last_protection_charge_destroys_jewelry() {
        let mut world = minimal_world();
        let cid = insert_player(&mut world, test_player("Ssa", Position::new(100, 100, 7)));
        let mut it = ItemType {
            id: 2197,
            slot_position: 1 << (InventorySlot::Necklace as u32 - 1),
            charges: 5,
            ..Default::default()
        };
        it.abilities.absorb_percent[combat_absorb_index(CombatType::Physical)] = 80;
        register_type(&mut world, ItemTypeId(2197), it);
        let mut item = crate::item::Item::new_single(2197);
        item.set_charges(1);
        let iid = world.items.insert(item);
        let slot = InventorySlot::Necklace as u8;
        if let Some(p) = world.creatures.player_mut(cid) {
            p.equipment_slots[crate::inventory::slot_to_array_index(slot).unwrap()] = Some(iid);
            p.base.health = 200;
            p.base.max_health = 200;
        }

        let _ = world.combat_execute_with_stimulus(
            None,
            cid,
            &CombatDamage {
                primary: (CombatType::Physical, -50),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams::default(),
        );
        assert!(world.items.get(iid).is_none(), "last charge destroys");
        assert!(
            world.creatures.get(cid).is_some_and(
                |k| matches!(k, CreatureKind::Player(p) if p.equipment_slots[1].is_none())
            ),
            "necklace slot empty"
        );
    }

    /// Absorb that integer-divides a damaging hit to 0 plays poff and skips armor
    /// (`crmain.cc:577` returns before `GetArmorStrength`).
    #[test]
    fn absorb_to_zero_poffs_without_armor_roll() {
        let mut world = crate::test_support::beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        crate::test_support::ensure_walkable_tile(
            &mut world.map,
            pos,
            crate::test_support::TEST_SYNTHETIC_GROUND_WP,
        );
        let conn = tfs_rust_common::ConnId(1);
        let cid = crate::test_support::insert_spectator_player(
            &mut world,
            conn,
            test_player("Might", pos),
        );
        if let Some(p) = world.creatures.player_mut(cid) {
            p.base.health = 200;
            p.base.max_health = 200;
        }
        let mut it = ItemType {
            id: 2164,
            slot_position: 1 << (InventorySlot::Ring as u32 - 1),
            ..Default::default()
        };
        it.abilities.absorb_percent[combat_absorb_index(CombatType::Physical)] = 100;
        register_type(&mut world, ItemTypeId(2164), it);
        let typed = world.items_db.items.get(&ItemTypeId(2164)).expect("type");
        let iid = world
            .items
            .insert(crate::item::Item::from_item_type(typed, 1));
        let slot = InventorySlot::Ring as u8;
        if let Some(p) = world.creatures.player_mut(cid) {
            p.equipment_slots[crate::inventory::slot_to_array_index(slot).unwrap()] = Some(iid);
        }
        world.sessions.outgoing.clear();
        let draws_before = world.parity_rng.draw_count();
        let mut params = CombatParams::default();
        params.armor = Some(20);
        let applied = world.combat_execute_with_stimulus(
            None,
            cid,
            &CombatDamage {
                primary: (CombatType::Physical, -1),
                secondary: (CombatType::Physical, 0),
            },
            &params,
        );
        assert_eq!(applied, 0);
        assert_eq!(world.creatures.get(cid).map(|k| k.base().health), Some(200));
        assert_eq!(
            world.parity_rng.draw_count(),
            draws_before,
            "armor RNG must not run when absorb zeroes the hit"
        );
        let pkts = world
            .sessions
            .outgoing
            .get(&conn)
            .expect("spectator must receive the poff");
        assert!(
            pkts.iter()
                .any(|p| p.len() >= 7 && p[0] == 0x83 && p[p.len() - 1] == 3),
            "fully absorbed hit must broadcast EFFECT_POFF (3), got {pkts:?}"
        );
    }

    /// A partial absorb still deals the remainder and does not poff.
    #[test]
    fn partial_absorb_does_not_poff() {
        let mut world = crate::test_support::beat_driven_test_world();
        let pos = Position::new(100, 100, 7);
        crate::test_support::ensure_walkable_tile(
            &mut world.map,
            pos,
            crate::test_support::TEST_SYNTHETIC_GROUND_WP,
        );
        let conn = tfs_rust_common::ConnId(1);
        let cid = crate::test_support::insert_spectator_player(
            &mut world,
            conn,
            test_player("Might", pos),
        );
        if let Some(p) = world.creatures.player_mut(cid) {
            p.base.health = 200;
            p.base.max_health = 200;
        }
        let mut it = ItemType {
            id: 2164,
            slot_position: 1 << (InventorySlot::Ring as u32 - 1),
            ..Default::default()
        };
        it.abilities.absorb_percent[combat_absorb_index(CombatType::Physical)] = 20;
        register_type(&mut world, ItemTypeId(2164), it);
        let typed = world.items_db.items.get(&ItemTypeId(2164)).expect("type");
        let iid = world
            .items
            .insert(crate::item::Item::from_item_type(typed, 1));
        let slot = InventorySlot::Ring as u8;
        if let Some(p) = world.creatures.player_mut(cid) {
            p.equipment_slots[crate::inventory::slot_to_array_index(slot).unwrap()] = Some(iid);
        }
        world.sessions.outgoing.clear();
        let applied = world.combat_execute_with_stimulus(
            None,
            cid,
            &CombatDamage {
                primary: (CombatType::Physical, -100),
                secondary: (CombatType::Physical, 0),
            },
            &CombatParams::default(),
        );
        assert_eq!(applied, 80, "20% absorb: 100 → 80");
        let poff = world.sessions.outgoing.get(&conn).is_some_and(|pkts| {
            pkts.iter()
                .any(|p| p.len() >= 7 && p[0] == 0x83 && p[p.len() - 1] == 3)
        });
        assert!(!poff, "partial absorb must not broadcast EFFECT_POFF");
    }
}
