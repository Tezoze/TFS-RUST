use super::*;
use crate::inventory::{SLOTP_HAND, WEAPON_SWORD, WEAPON_WAND};
use crate::item::Item;
use crate::test_support::{beat_driven_test_world, insert_player, test_player};
use slotmap::SlotMap;
use std::sync::Arc;
use tfs_rust_common::Position;
use tfs_rust_content::otb::ItemType;

fn sword_type() -> ItemType {
    ItemType {
        slot_position: SLOTP_LEFT | SLOTP_RIGHT,
        weapon_type: 1, // sword
        ..Default::default()
    }
}

fn shield_type() -> ItemType {
    ItemType {
        slot_position: SLOTP_RIGHT,
        weapon_type: WEAPON_SHIELD,
        ..Default::default()
    }
}

fn two_hand_type() -> ItemType {
    ItemType {
        slot_position: SLOTP_TWO_HAND | SLOTP_LEFT | SLOTP_RIGHT,
        weapon_type: 1,
        ..Default::default()
    }
}

fn head_type() -> ItemType {
    ItemType {
        slot_position: SLOTP_HEAD,
        ..Default::default()
    }
}

fn shovel_type() -> ItemType {
    ItemType {
        slot_position: SLOTP_HAND,
        weapon_type: WEAPON_NONE,
        ..Default::default()
    }
}

#[test]
fn head_item_fits_head_slot() {
    let ret = evaluate_player_inventory_slot_query(
        InventorySlot::Head as u8,
        false,
        &head_type(),
        ItemId::default(),
        1,
        None,
        None,
    );
    assert_eq!(ret, Ok(()));
}

#[test]
fn non_classic_sword_in_right_slot_cannot_be_dressed() {
    let ret = evaluate_player_inventory_slot_query(
        InventorySlot::Right as u8,
        false,
        &sword_type(),
        ItemId::default(),
        1,
        None,
        None,
    );
    assert_eq!(ret, Err(ReturnValue::CannotBeDressed));
}

#[test]
fn non_classic_shield_in_right_slot_ok() {
    let ret = evaluate_player_inventory_slot_query(
        InventorySlot::Right as u8,
        false,
        &shield_type(),
        ItemId::default(),
        1,
        None,
        None,
    );
    assert_eq!(ret, Ok(()));
}

#[test]
fn two_handed_with_left_occupied_needs_free_hands() {
    // C++ `CONST_SLOT_LEFT` + non-classic: `inventory[CONST_SLOT_RIGHT]` blocks two-hand
    // (`player.cpp` ~2522–2523).
    let right_id = SlotMap::<ItemId, ()>::with_key().insert(());
    let right = OccupiedSlot {
        item_id: right_id,
        slot_position: SLOTP_RIGHT,
        weapon_type: 1,
    };
    let ret = evaluate_player_inventory_slot_query(
        InventorySlot::Left as u8,
        false,
        &two_hand_type(),
        ItemId::default(),
        1,
        None,
        Some(right),
    );
    assert_eq!(ret, Err(ReturnValue::BothHandsNeedToBeFree));
}

#[test]
fn dual_weapon_blocked() {
    let mut sm: SlotMap<ItemId, ()> = SlotMap::with_key();
    let left_id = sm.insert(());
    let move_id = sm.insert(());
    let left = OccupiedSlot {
        item_id: left_id,
        slot_position: SLOTP_LEFT,
        weapon_type: 1,
    };
    let ret = evaluate_player_inventory_slot_query(
        InventorySlot::Right as u8,
        true,
        &sword_type(),
        move_id,
        1,
        Some(left),
        None,
    );
    assert_eq!(ret, Err(ReturnValue::CanOnlyUseOneWeapon));
}

/// L7 — 772 allows a shield in each hand (`isWeapon()` excludes shields, so
/// `ONEWEAPONONLY` never fires). Two shields → `NoError`.
#[test]
fn dual_shield_allowed_772() {
    let mut sm: SlotMap<ItemId, ()> = SlotMap::with_key();
    let left_id = sm.insert(());
    let move_id = sm.insert(());
    let left = OccupiedSlot {
        item_id: left_id,
        slot_position: SLOTP_LEFT,
        weapon_type: WEAPON_SHIELD,
    };
    let ret = evaluate_player_inventory_slot_query(
        InventorySlot::Right as u8,
        true,
        &shield_type(),
        move_id,
        1,
        Some(left),
        None,
    );
    assert_eq!(ret, Ok(()));
}

#[test]
fn classic_ammo_slot_accepts_non_ammo() {
    let generic = ItemType {
        slot_position: SLOTP_HAND,
        ..Default::default()
    };
    let ret = evaluate_player_inventory_slot_query(
        InventorySlot::Ammo as u8,
        true,
        &generic,
        ItemId::default(),
        1,
        None,
        None,
    );
    assert_eq!(ret, Ok(()));
}

/// Regression: tools (e.g. shovel) in hand slots — `player.cpp` ~2516–2552 with classic slots.
#[test]
fn classic_hand_slots_accept_tools_like_tfs() {
    let shovel = shovel_type();
    for slot in [InventorySlot::Left as u8, InventorySlot::Right as u8] {
        let ret = evaluate_player_inventory_slot_query(
            slot,
            true,
            &shovel,
            ItemId::default(),
            1,
            None,
            None,
        );
        assert_eq!(ret, Ok(()), "slot {slot}");
    }
}

#[test]
fn non_classic_hand_slots_reject_tools_like_tfs() {
    let shovel = shovel_type();
    for slot in [InventorySlot::Left as u8, InventorySlot::Right as u8] {
        let ret = evaluate_player_inventory_slot_query(
            slot,
            false,
            &shovel,
            ItemId::default(),
            1,
            None,
            None,
        );
        assert_eq!(ret, Err(ReturnValue::CannotBeDressed), "slot {slot}");
    }
}

#[test]
fn non_classic_left_shield_cannot_be_dressed() {
    let ret = evaluate_player_inventory_slot_query(
        InventorySlot::Left as u8,
        false,
        &shield_type(),
        ItemId::default(),
        1,
        None,
        None,
    );
    assert_eq!(ret, Err(ReturnValue::CannotBeDressed));
}

#[test]
fn player_max_count_index_maps_wherever() {
    assert_eq!(
        GameWorld::player_max_count_index(InventorySlot::Wherever as u8),
        INDEX_WHEREEVER
    );
    assert_eq!(GameWorld::player_max_count_index(3), 3);
}

#[test]
fn player_inventory_slot_range_matches_creature_h() {
    assert_eq!(PLAYER_INVENTORY_SLOT_FIRST, 1);
    assert_eq!(PLAYER_INVENTORY_SLOT_LAST, 10);
}

/// 772 hand slots must accept any pickupable item (TVP `operate.cc:675-732`)
/// — the old TFS `classicEquipmentSlots` gate was off by default on 772.
#[test]
fn classic_hand_slots_accept_tools_in_772_world() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    let cid = insert_player(&mut world, test_player("Hero", pos));
    let item_id = world.items.insert(Item::new(2148, 1));

    for slot in [InventorySlot::Left as u8, InventorySlot::Right as u8] {
        let rv = world.player_query_add(cid, slot, item_id, 1, CylinderFlags::NONE);
        assert_eq!(
            rv,
            Ok(()),
            "772 hand slot {slot} must accept a generic pickupable item"
        );
    }
}

fn wand_type() -> ItemType {
    ItemType {
        slot_position: SLOTP_HAND,
        weapon_type: WEAPON_WAND,
        allow_pickupable: true,
        ..Default::default()
    }
}

/// 772 classic hand slots allow a wand (weapon) in either hand when the opposite hand is empty.
#[test]
fn classic_hand_slots_accept_wand_when_other_hand_empty() {
    let wand = wand_type();
    for slot in [InventorySlot::Left as u8, InventorySlot::Right as u8] {
        let ret = evaluate_player_inventory_slot_query(
            slot,
            true,
            &wand,
            ItemId::default(),
            1,
            None,
            None,
        );
        assert_eq!(
            ret,
            Ok(()),
            "772 hand slot {slot} must accept a wand when the other hand is empty"
        );
    }
}

/// 772 classic hand slots reject a second weapon (e.g. sword + wand).
#[test]
fn classic_hand_slots_reject_two_weapons() {
    let mut sm: SlotMap<ItemId, ()> = SlotMap::with_key();
    let left_id = sm.insert(());
    let move_id = sm.insert(());
    let left = OccupiedSlot {
        item_id: left_id,
        slot_position: SLOTP_LEFT,
        weapon_type: WEAPON_SWORD,
    };
    let ret = evaluate_player_inventory_slot_query(
        InventorySlot::Right as u8,
        true,
        &wand_type(),
        move_id,
        1,
        Some(left),
        None,
    );
    assert_eq!(ret, Err(ReturnValue::CanOnlyUseOneWeapon));
}

/// 772 classic hand slots allow a wand opposite a shield.
#[test]
fn classic_hand_slots_allow_wand_with_shield() {
    let mut sm: SlotMap<ItemId, ()> = SlotMap::with_key();
    let left_id = sm.insert(());
    let move_id = sm.insert(());
    let left = OccupiedSlot {
        item_id: left_id,
        slot_position: SLOTP_LEFT,
        weapon_type: WEAPON_SHIELD,
    };
    let ret = evaluate_player_inventory_slot_query(
        InventorySlot::Right as u8,
        true,
        &wand_type(),
        move_id,
        1,
        Some(left),
        None,
    );
    assert_eq!(ret, Ok(()));
}

/// Full 772 world: a fresh player can query-add a wand into either empty hand.
#[test]
fn wand_query_adds_to_empty_hand_in_772_world() {
    let mut world = beat_driven_test_world();
    let mut items_db = (*world.items_db).clone();
    items_db
        .items
        .insert(tfs_rust_common::ItemTypeId(1234), wand_type());
    world.items_db = Arc::new(items_db);

    let pos = Position::new(100, 100, 7);
    let cid = insert_player(&mut world, test_player("Mage", pos));
    let item_id = world.items.insert(Item::new(1234, 1));

    for slot in [InventorySlot::Left as u8, InventorySlot::Right as u8] {
        let rv = world.player_query_add(cid, slot, item_id, 1, CylinderFlags::NONE);
        assert_eq!(
            rv,
            Ok(()),
            "772 hand slot {slot} must accept a wand when both hands are empty"
        );
    }
}

fn world_with_types(types: &[(u16, ItemType)]) -> GameWorld {
    let mut world = beat_driven_test_world();
    let mut items_db = (*world.items_db).clone();
    for (id, it) in types {
        items_db
            .items
            .insert(tfs_rust_common::ItemTypeId(*id), it.clone());
    }
    world.items_db = Arc::new(items_db);
    world
}

/// 8.0 (`one_shield_only`): the second shield is refused; 7.72 takes one per hand.
#[test]
fn second_shield_is_refused_from_8_0() {
    let shield = ItemType {
        slot_position: SLOTP_LEFT | SLOTP_RIGHT,
        weapon_type: WEAPON_SHIELD,
        allow_pickupable: true,
        ..Default::default()
    };
    for (one_shield_only, expected) in [
        (false, Ok(())),
        (true, Err(ReturnValue::CanOnlyUseOneShield)),
    ] {
        let mut world = world_with_types(&[(2509, shield.clone())]);
        world.mechanics.profile.one_shield_only = one_shield_only;
        let cid = insert_player(&mut world, test_player("Hero", Position::new(100, 100, 7)));
        let worn = world.items.insert(Item::new(2509, 1));
        if let Some(p) = world.creatures.player_mut(cid) {
            let idx = crate::inventory::slot_to_array_index(InventorySlot::Left as u8).unwrap();
            p.equipment_slots[idx] = Some(worn);
        }
        let second = world.items.insert(Item::new(2509, 1));
        let rv = world.player_query_add(
            cid,
            InventorySlot::Right as u8,
            second,
            1,
            CylinderFlags::NONE,
        );
        assert_eq!(rv, expected, "one_shield_only = {one_shield_only}");
    }
}

/// 8.2 (`equipment_requirements`): an armor with a level and vocation is refused to a
/// player who does not meet them; before 8.2 it is not checked.
#[test]
fn limited_armor_needs_level_and_vocation_from_8_2() {
    let armor = ItemType {
        slot_position: SLOTP_ARMOR,
        allow_pickupable: true,
        min_req_level: 60,
        voc_equip_names: vec!["knight".into(), "elite knight".into()],
        ..Default::default()
    };
    let mut world = world_with_types(&[(8049, armor)]);
    let cid = insert_player(&mut world, test_player("Hero", Position::new(100, 100, 7)));
    let item = world.items.insert(Item::new(8049, 1));
    let slot = InventorySlot::Armor as u8;
    world.mechanics.profile.equipment_requirements = false;
    assert_eq!(
        world.player_query_add(cid, slot, item, 1, CylinderFlags::NONE),
        Ok(())
    );
    world.mechanics.profile.equipment_requirements = true;
    assert_eq!(
        world.player_query_add(cid, slot, item, 1, CylinderFlags::NONE),
        Err(ReturnValue::YouDontHaveRequiredProfession)
    );
    let mut items_db = (*world.items_db).clone();
    items_db
        .items
        .get_mut(&tfs_rust_common::ItemTypeId(8049))
        .unwrap()
        .voc_equip_names
        .clear();
    world.items_db = Arc::new(items_db);
    assert_eq!(
        world.player_query_add(cid, slot, item, 1, CylinderFlags::NONE),
        Err(ReturnValue::NotEnoughLevel)
    );
    if let Some(p) = world.creatures.player_mut(cid) {
        p.level = 60;
    }
    assert_eq!(
        world.player_query_add(cid, slot, item, 1, CylinderFlags::NONE),
        Ok(())
    );
}
