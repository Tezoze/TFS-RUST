use super::*;
use crate::creature::CreatureKind;
use crate::inventory::InventorySlot;
use crate::item::Item;
use crate::test_support::{minimal_world, sim_hero_player};
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_content::otb::ItemType;

/// Insert an item into the world + items_db, equip it in `slot`.
fn equip_item(
    world: &mut GameWorld,
    cid: CreatureId,
    slot: u8,
    item_type: ItemTypeId,
    it: ItemType,
) {
    // Register the ItemType if not already present.
    if !world.items_db.items.contains_key(&item_type) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(item_type, it);
        // Rebuild the Arc — tests own the only reference.
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }
    let iid = world.items.insert(Item::new_single(item_type));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(slot).unwrap();
        p.equipment_slots[idx] = Some(iid);
    }
}

fn make_weapon(server_id: ItemTypeId, weapon_type: u8, attack: i32, defense: i32) -> ItemType {
    ItemType {
        server_id: server_id.get(),
        weapon_type,
        attack,
        defense,
        ..Default::default()
    }
}

fn make_shield(server_id: ItemTypeId, defense: i32) -> ItemType {
    ItemType {
        server_id: server_id.get(),
        weapon_type: WEAPON_SHIELD,
        defense,
        ..Default::default()
    }
}

fn make_armor_piece(server_id: ItemTypeId, slot_position: u32, armor: i32) -> ItemType {
    ItemType {
        server_id: server_id.get(),
        slot_position,
        armor,
        ..Default::default()
    }
}

fn make_bow(server_id: ItemTypeId, ammo_type: u8) -> ItemType {
    ItemType {
        server_id: server_id.get(),
        weapon_type: WEAPON_DISTANCE,
        ammo_type,
        attack: 0, // bows themselves have 0 attack; ammo provides it
        ..Default::default()
    }
}

fn make_ammo(server_id: ItemTypeId, ammo_type: u8, attack: i32) -> ItemType {
    ItemType {
        server_id: server_id.get(),
        weapon_type: WEAPON_AMMO,
        ammo_type,
        attack,
        ..Default::default()
    }
}

#[test]
fn attack_value_fist_fallback() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    // No weapon equipped → fist fallback: RaceData.Attack=7, SKILL_FIST.
    let (value, skill) = world.player_get_attack_value(cid);
    assert_eq!(value, 7);
    assert_eq!(skill, SkillNr::Fist);
}

#[test]
fn attack_value_melee_sword() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2377),
        make_weapon(ItemTypeId(2377), WEAPON_SWORD, 15, 8),
    );
    let (value, skill) = world.player_get_attack_value(cid);
    assert_eq!(value, 15);
    assert_eq!(skill, SkillNr::Sword);
}

#[test]
fn attack_value_bow_uses_ammo() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    // Bow in Left slot, arrows in Ammo slot.
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 2),
    );
    equip_item(
        &mut world,
        cid,
        InventorySlot::Ammo as u8,
        ItemTypeId(2544),
        make_ammo(ItemTypeId(2544), 2, 30),
    );
    let (value, skill) = world.player_get_attack_value(cid);
    assert_eq!(value, 30); // ammo's attack value
    assert_eq!(skill, SkillNr::Distance);
}

#[test]
fn attack_value_throw_weapon() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    // Throw weapon (distance, no ammo_type) in Left slot.
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2389),
        make_weapon(ItemTypeId(2389), WEAPON_DISTANCE, 25, 0),
    );
    let (value, skill) = world.player_get_attack_value(cid);
    assert_eq!(value, 25);
    assert_eq!(skill, SkillNr::Distance);
}

#[test]
fn defend_value_shield_priority() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    // Sword in Left, shield in Right.
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2377),
        make_weapon(ItemTypeId(2377), WEAPON_SWORD, 15, 8),
    );
    equip_item(
        &mut world,
        cid,
        InventorySlot::Right as u8,
        ItemTypeId(2513),
        make_shield(ItemTypeId(2513), 22),
    );
    let (value, skill) = world.player_get_defend_value(cid);
    assert_eq!(value, 22); // shield defense takes priority
    assert_eq!(skill, SkillNr::Shielding);
}

#[test]
fn defend_value_weapon_without_shield() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2377),
        make_weapon(ItemTypeId(2377), WEAPON_SWORD, 15, 8),
    );
    let (value, skill) = world.player_get_defend_value(cid);
    assert_eq!(value, 8); // weapon defense
    assert_eq!(skill, SkillNr::Sword);
}

#[test]
fn defend_value_bow_zero_defense() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 2),
    );
    let (value, skill) = world.player_get_defend_value(cid);
    assert_eq!(value, 0); // bow reduces defense to 0
    assert_eq!(skill, SkillNr::Distance);
}

#[test]
fn defend_value_fist_fallback() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    let (value, skill) = world.player_get_defend_value(cid);
    assert_eq!(value, 5); // RaceData.Defend=5
    assert_eq!(skill, SkillNr::Fist);
}

#[test]
fn armor_strength_sum_equipped_pieces() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    use crate::inventory::{SLOTP_ARMOR, SLOTP_HEAD, SLOTP_LEGS};
    equip_item(
        &mut world,
        cid,
        InventorySlot::Head as u8,
        ItemTypeId(2457),
        make_armor_piece(ItemTypeId(2457), SLOTP_HEAD, 5),
    );
    equip_item(
        &mut world,
        cid,
        InventorySlot::Armor as u8,
        ItemTypeId(2463),
        make_armor_piece(ItemTypeId(2463), SLOTP_ARMOR, 10),
    );
    equip_item(
        &mut world,
        cid,
        InventorySlot::Legs as u8,
        ItemTypeId(2647),
        make_armor_piece(ItemTypeId(2647), SLOTP_LEGS, 3),
    );
    let armor = world.player_get_armor_strength(cid);
    assert_eq!(armor, 18); // 5 + 10 + 3, raw sum (no randomization)
}

#[test]
fn armor_strength_empty_equipment() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    let armor = world.player_get_armor_strength(cid);
    assert_eq!(armor, 0); // RaceData.Armor=0 for human
}

#[test]
fn skill_nr_from_weapon_type() {
    use crate::inventory::WEAPON_NONE;
    assert_eq!(SkillNr::from_weapon_type(WEAPON_SWORD), SkillNr::Sword);
    assert_eq!(SkillNr::from_weapon_type(WEAPON_CLUB), SkillNr::Club);
    assert_eq!(SkillNr::from_weapon_type(WEAPON_AXE), SkillNr::Axe);
    assert_eq!(SkillNr::from_weapon_type(WEAPON_SHIELD), SkillNr::Shielding);
    assert_eq!(
        SkillNr::from_weapon_type(WEAPON_DISTANCE),
        SkillNr::Distance
    );
    assert_eq!(SkillNr::from_weapon_type(WEAPON_AMMO), SkillNr::Distance);
    assert_eq!(SkillNr::from_weapon_type(WEAPON_NONE), SkillNr::Fist);
    assert_eq!(SkillNr::from_tfs_skill_id(6), Some(SkillNr::Fishing));
    assert_eq!(SkillNr::from_tfs_skill_id(7), None);
}

#[test]
fn skill_nr_level_resolution() {
    let skills = PlayerSkills::with_levels(10, 15, 20, 25, 30, 35, 40, 5);
    assert_eq!(SkillNr::Fist.level(&skills), 10);
    assert_eq!(SkillNr::Club.level(&skills), 15);
    assert_eq!(SkillNr::Sword.level(&skills), 20);
    assert_eq!(SkillNr::Axe.level(&skills), 25);
    assert_eq!(SkillNr::Distance.level(&skills), 30);
    assert_eq!(SkillNr::Shielding.level(&skills), 35);
}

#[test]
fn attack_value_non_player_returns_zero() {
    let world = minimal_world();
    // No creature at all — should return (0, Fist) gracefully.
    let fake_id = CreatureId::from(slotmap::KeyData::default());
    let (value, skill) = world.player_get_attack_value(fake_id);
    assert_eq!(value, 0);
    assert_eq!(skill, SkillNr::Fist);
}

/// Synthetic Close+Missile in opposite hands → melee dispatch, distance 1 (audit B1/B2).
#[test]
fn category_precedence_close_over_missile() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Right as u8,
        ItemTypeId(2377),
        make_weapon(ItemTypeId(2377), WEAPON_SWORD, 15, 8),
    );
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 2),
    );
    let (value, skill) = world.player_get_attack_value(cid);
    assert_eq!(value, 15);
    assert_eq!(skill, SkillNr::Sword);
    assert_eq!(world.player_weapon_distance(cid), 1);
}

/// Later hand slot overwrites the same category — Left (6) wins over Right (5) for shields.
#[test]
fn later_hand_slot_overwrites_same_category() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Right as u8,
        ItemTypeId(2510),
        make_shield(ItemTypeId(2510), 10),
    );
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2511),
        make_shield(ItemTypeId(2511), 20),
    );
    let w = world.player_get_combat_weapons(cid);
    let left_iid = world
        .get_player_inventory_item(cid, InventorySlot::Left as u8)
        .unwrap();
    assert_eq!(w.shield, Some(left_iid));
    let (def, _) = world.player_get_defend_value(cid);
    assert_eq!(def, 20);
}

/// Bow without matching ammo keeps Distance skill (not Fist) — audit B1.
#[test]
fn bow_without_ammo_keeps_distance_skill() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 2),
    );
    let (value, skill) = world.player_get_attack_value(cid);
    assert_eq!(value, 0);
    assert_eq!(skill, SkillNr::Distance);
    assert_eq!(world.player_weapon_distance(cid), 3);
}

/// Shield only → Fist true, distance 1 — audit B3.
#[test]
fn shield_only_still_fists() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2510),
        make_shield(ItemTypeId(2510), 18),
    );
    let w = world.player_get_combat_weapons(cid);
    assert!(w.fist);
    assert!(w.shield.is_some());
    assert!(w.close.is_none());
    assert_eq!(world.player_weapon_distance(cid), 1);
    let (atk, skill) = world.player_get_attack_value(cid);
    assert_eq!(atk, 7);
    assert_eq!(skill, SkillNr::Fist);
}

/// Underleveled item-flag weapon skipped in resolution; armor path unaffected — B3.
#[test]
fn underleveled_weapon_skipped_in_resolution() {
    let mut world = minimal_world();
    world.mechanics.profile.weapon_under_level_percent = 0; // 7.72
    let mut hero = sim_hero_player("Hero", Position::new(100, 100, 7));
    hero.level = 8;
    let cid = world.creatures.insert(CreatureKind::Player(hero));
    let mut axe = make_weapon(ItemTypeId(2387), WEAPON_AXE, 40, 12);
    axe.min_req_level = 30;
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2387),
        axe,
    );
    let (value, skill) = world.player_get_attack_value(cid);
    assert_eq!(value, 7);
    assert_eq!(skill, SkillNr::Fist);
    assert!(world.player_get_combat_weapons(cid).fist);
}

/// Wrong vocation on item-flag weapon → skipped — B3.
#[test]
fn wrong_profession_weapon_skipped() {
    use std::sync::Arc;
    use tfs_rust_content::vocations::{VocationDef, VocationFormula, VocationRegistry};

    let mut world = minimal_world();
    let mut vocations = std::collections::HashMap::new();
    vocations.insert(
        1u16,
        VocationDef {
            id: 1,
            client_id: 3,
            name: "Sorcerer".into(),
            description: "a sorcerer".into(),
            from_vocation: 1,
            gain_cap: 0,
            gain_hp: 0,
            gain_mana: 0,
            gain_hp_ticks: 0,
            gain_hp_amount: 0,
            gain_mana_ticks: 0,
            gain_mana_amount: 0,
            mana_multiplier: 0.0,
            attack_speed_ms: 0,
            base_speed: 0,
            soul_max: 0,
            gain_soul_ticks: 0,
            allow_pvp: false,
            base_hp: 0,
            base_mana: 0,
            base_cap: 0,
            formula: VocationFormula::default(),
            skill_multipliers: [0.0; 7],
        },
    );
    world.vocations = Arc::new(VocationRegistry { vocations });

    let mut hero = sim_hero_player("Hero", Position::new(100, 100, 7));
    hero.vocation_id = 1;
    hero.level = 50;
    let cid = world.creatures.insert(CreatureKind::Player(hero));
    let mut axe = make_weapon(ItemTypeId(2387), WEAPON_AXE, 40, 12);
    axe.voc_equip_names = vec!["knight".into()];
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2387),
        axe,
    );
    let (value, skill) = world.player_get_attack_value(cid);
    assert_eq!(value, 7);
    assert_eq!(skill, SkillNr::Fist);
}

/// Equipped wand → CombatWeapons.wand set — B1 (strike still uses WandDef separately).
#[test]
fn wand_resolution_still_uses_wand_def() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2190),
        ItemType {
            server_id: 2190,
            weapon_type: crate::inventory::WEAPON_WAND,
            ..Default::default()
        },
    );
    let w = world.player_resolve_combat_weapons(cid);
    assert!(w.wand.is_some());
    assert!(!w.fist);
    assert_eq!(world.player_weapon_distance(cid), 3);
    // Default `ItemType.shoot_range` is 1 — wands use that field, not a const 3.
    assert_eq!(world.player_weapon_max_range(cid), 1);
    let (atk, skill) = world.player_get_attack_value(cid);
    assert_eq!(atk, 0);
    assert_eq!(skill, SkillNr::Fist);
}

/// G9 — ranged GetDistance≠1 → enqueue prepends Wait(100) (`cract.cc:1358-1360`).
#[test]
fn ranged_attack_builder_prepends_wait_100() {
    let mut world = minimal_world();
    let cid = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 2),
    );
    assert_eq!(world.player_weapon_distance(cid), 3);
    assert!(world.enqueue_creature_attack(cid));
    let todo = &world.creatures.get(cid).unwrap().base().todo;
    assert_eq!(todo.queue.len(), 2);
    assert!(matches!(
        todo.queue[0],
        crate::creature::todo::CreatureAction::Wait { deadline_ms: 100 }
    ));
    assert!(matches!(
        todo.queue[1],
        crate::creature::todo::CreatureAction::Attack
    ));
}
