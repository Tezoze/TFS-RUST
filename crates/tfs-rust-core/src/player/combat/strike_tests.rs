use super::*;
use crate::creature::{CreatureKind, MonsterAiConfig};
use crate::inventory::{InventorySlot, WEAPON_SHIELD, WEAPON_SWORD};
use crate::item::Item;
use crate::test_support::{
    beat_driven_test_world, ensure_walkable_tile, insert_monster_with_config,
    insert_spectator_player, minimal_world, sim_hero_player,
};
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::{ConnId, Position};
use tfs_rust_content::otb::ItemType;

fn adjacent_pos(p: Position) -> Position {
    Position::new(p.x + 1, p.y, p.z)
}

/// Equip a shield (defense=22) on the defender's Right slot for snapshot tests.
fn equip_shield(world: &mut GameWorld, cid: CreatureId) {
    let server_id = 2513u16;
    let it = ItemType {
        server_id,
        weapon_type: WEAPON_SHIELD,
        defense: 22,
        ..Default::default()
    };
    if !world.items_db.items.contains_key(&ItemTypeId(server_id)) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(ItemTypeId(server_id), it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }
    let iid = world.items.insert(Item::new_single(server_id));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Right as u8).unwrap();
        p.equipment_slots[idx] = Some(iid);
    }
}

#[test]
fn strike_cadence_advances_earliest_attack() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let player = world
        .creatures
        .insert(CreatureKind::Player(sim_hero_player("Hero", pos)));
    let cfg = MonsterAiConfig::default();
    let target = insert_monster_with_config(&mut world, "Rat", adjacent_pos(pos), 100, cfg);
    world.clock.server_ms = 1000;
    world.player_close_attack_strike(player, target);
    // `DelayAttack(200)` then `DelayAttack(attack_speed_ms=2000)` → 1000 + 2000 = 3000.
    let earliest = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .earliest_attack_ms;
    assert_eq!(earliest, 3000);
}

#[test]
fn strike_fist_fallback_runs_without_panic() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    // No weapon equipped → fist fallback (attack=7, SKILL_FIST).
    let player = world
        .creatures
        .insert(CreatureKind::Player(sim_hero_player("Hero", pos)));
    let cfg = MonsterAiConfig::default();
    let target = insert_monster_with_config(&mut world, "Rat", adjacent_pos(pos), 100, cfg);
    world.clock.server_ms = 500;
    world.player_close_attack_strike(player, target);
    let earliest = world
        .creatures
        .get(player)
        .unwrap()
        .base()
        .earliest_attack_ms;
    assert_eq!(earliest, 2500); // 500 + 2000
}

#[test]
fn strike_zero_melee_multiplier_deals_no_damage() {
    // Vocation `formula.melee_damage = 0` floors the rolled attack to 0 → no damage, ever.
    // Deterministic: the multiplier is applied post-probe, so the rng is irrelevant here.
    // N1 — multiplier only applies when `vocation_damage_multipliers` is on (1098).
    let mut world = minimal_world();
    world.mechanics.profile.vocation_damage_multipliers = true;
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.vocation_profile.formula.melee_damage = 0.0;
    player.skills.fist = 100;
    player.fist_attack = 100;
    let pid = world.creatures.insert(CreatureKind::Player(player));
    let mut cfg = MonsterAiConfig::default();
    cfg.defense = 0;
    cfg.armor = 0;
    let target = insert_monster_with_config(&mut world, "Rat", adjacent_pos(pos), 100, cfg);
    let hp_before = world.creatures.get(target).unwrap().base().health;
    for i in 0..5 {
        world.clock.server_ms = i * 3000;
        world.player_close_attack_strike(pid, target);
    }
    let hp_after = world.creatures.get(target).unwrap().base().health;
    assert_eq!(
        hp_after, hp_before,
        "zero melee_damage multiplier must deal no damage"
    );
    // No damage → ActivateLearning never fires → learning_points stays 0.
    let lp = world.creatures.get(pid).unwrap().base().learning_points;
    assert_eq!(lp, 0);
}

#[test]
fn strike_kills_target_stops_attack_and_activates_learning() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.fist = 100;
    player.fist_attack = 5000; // huge fist attack → ~99.99% kill chance per strike
    player.vocation_profile.formula.melee_damage = 1.0;
    let pid = world.creatures.insert(CreatureKind::Player(player));
    let mut cfg = MonsterAiConfig::default();
    cfg.defense = 0;
    cfg.armor = 0;
    let target = insert_monster_with_config(&mut world, "Rat", adjacent_pos(pos), 100, cfg);
    // 1 HP target.
    if let Some(m) = world.creatures.monster_mut(target) {
        m.base.health = 1;
        m.base.max_health = 1;
    }
    // Arm attack_target so StopAttack has something to clear on kill.
    if let Some(k) = world.creatures.get_mut(pid) {
        k.base_mut().attack_target = Some(target);
    }
    // Loop strikes until the target dies (fresh from_entropy rng per strike).
    let mut died = false;
    for i in 0..20 {
        if world.creature_is_dead(target) {
            died = true;
            break;
        }
        world.clock.server_ms = i * 3000;
        world.player_close_attack_strike(pid, target);
    }
    if world.creature_is_dead(target) {
        died = true;
    }
    assert!(died, "target should die within 20 strikes");
    // StopAttack cleared the attacker's attack_target on kill.
    let at = world.creatures.get(pid).unwrap().base().attack_target;
    assert!(
        at.is_none(),
        "attack_target must be cleared after target death"
    );
    // ActivateLearning fired on the killing blow (DamageDone > 0 → LearningPoints = 30).
    let lp = world.creatures.get(pid).unwrap().base().learning_points;
    assert_eq!(lp, 30);
}

#[test]
fn strike_player_target_snapshot_uses_shield_defense() {
    // PC-2: a player target contributes shield/weapon defend + shielding skill via
    // `melee_defense_snapshot_for` (was fist-only stub before PC-2).
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let defender = sim_hero_player("Def", adjacent_pos(pos));
    let defender_id = world.creatures.insert(CreatureKind::Player(defender));
    // Without a shield → fist fallback (fist_defense=5, SKILL_FIST=10).
    let snap = world.melee_defense_snapshot_for(defender_id);
    assert_eq!(snap.defense_value, 5);
    assert_eq!(snap.defense_skill, 10); // fist skill
    // Equip a shield → shield defense takes priority + shielding skill is used.
    equip_shield(&mut world, defender_id);
    let snap2 = world.melee_defense_snapshot_for(defender_id);
    assert_eq!(snap2.defense_value, 22); // shield defense
    assert_eq!(snap2.defense_skill, 10); // shielding skill (sim_hero defaults to 10)
}

#[test]
fn strike_learning_points_decrement_gated_on_active() {
    // The attack-probe LearningPoints decrement only fires when learning was already
    // active (LearningPoints > 0 before the strike). With 0 it stays 0 (no damage path
    // can ActivateLearning here because melee_damage multiplier is 0).
    let mut world = minimal_world();
    world.mechanics.profile.vocation_damage_multipliers = true;
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.vocation_profile.formula.melee_damage = 0.0; // no damage → no ActivateLearning
    player.base.learning_points = 5;
    let pid = world.creatures.insert(CreatureKind::Player(player));
    let cfg = MonsterAiConfig::default();
    let target = insert_monster_with_config(&mut world, "Rat", adjacent_pos(pos), 100, cfg);
    world.clock.server_ms = 0;
    world.player_close_attack_strike(pid, target);
    // One decrement from the attack probe (learning was active); no ActivateLearning
    // (zero multiplier → DamageDone = 0).
    let lp = world.creatures.get(pid).unwrap().base().learning_points;
    assert_eq!(lp, 4);
}

/// Bug fix: the killing-blow damage text must be sent even when the target dies.
/// `combat_execute_with_stimulus` calls `mark_dead` (body stays until ProcessCreatures).
/// Snapshot still covers `apply_creature_death` one-shot remove and killing-blow HP%.
#[test]
fn strike_killing_blow_sends_damage_text() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(
        &mut world.map,
        pos,
        crate::test_support::TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        adjacent_pos(pos),
        crate::test_support::TEST_SYNTHETIC_GROUND_WP,
    );
    let conn = ConnId(1);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.fist = 100;
    player.fist_attack = 5000;
    player.vocation_profile.formula.melee_damage = 1.0;
    let pid = insert_spectator_player(&mut world, conn, player);
    let mut cfg = MonsterAiConfig::default();
    cfg.defense = 0;
    cfg.armor = 0;
    let target = insert_monster_with_config(&mut world, "Rat", adjacent_pos(pos), 100, cfg);
    // 1 HP target — any hit kills it.
    if let Some(m) = world.creatures.monster_mut(target) {
        m.base.health = 1;
        m.base.max_health = 1;
    }
    world.clock.server_ms = 1000;
    world.sessions.outgoing.clear();
    // Loop strikes until the target dies (fresh from_entropy rng per strike).
    let mut died = false;
    for i in 0..20 {
        if world.creature_is_dead(target) {
            died = true;
            break;
        }
        world.clock.server_ms = i * 3000;
        world.sessions.outgoing.clear();
        world.player_close_attack_strike(pid, target);
    }
    if world.creature_is_dead(target) {
        died = true;
    }
    assert!(died, "target should die within 20 strikes");

    // The animated damage text (0x84) must have been sent to the spectator (attacker)
    // on the killing blow — even though the target is now removed from `world.creatures`.
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must have outgoing packets for the attacker");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0x84),
        "killing blow must send animated damage text (0x84) even after target death"
    );
}

/// 772 `TextualEffect` uses Damage after `if (Damage > HitPoints) Damage = HitPoints`
/// (`crmain.cc:690-765`). A huge melee roll into 15 HP must float "15", not the roll.
#[test]
fn strike_killing_blow_damage_text_is_remaining_hp() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(
        &mut world.map,
        pos,
        crate::test_support::TEST_SYNTHETIC_GROUND_WP,
    );
    ensure_walkable_tile(
        &mut world.map,
        adjacent_pos(pos),
        crate::test_support::TEST_SYNTHETIC_GROUND_WP,
    );
    let conn = ConnId(1);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.fist = 100;
    player.fist_attack = 5000;
    player.vocation_profile.formula.melee_damage = 1.0;
    let pid = insert_spectator_player(&mut world, conn, player);
    let mut cfg = MonsterAiConfig::default();
    cfg.defense = 0;
    cfg.armor = 0;
    let target = insert_monster_with_config(&mut world, "Rat", adjacent_pos(pos), 15, cfg);
    if let Some(m) = world.creatures.monster_mut(target) {
        m.base.health = 15;
        m.base.max_health = 15;
    }
    world.clock.server_ms = 1000;
    world.sessions.outgoing.clear();
    let mut killing_text_hp: Option<i32> = None;
    for i in 0..20 {
        if world.creature_is_dead(target) {
            break;
        }
        let remaining = world.creatures.get(target).map_or(0, |k| k.base().health);
        world.clock.server_ms = i * 3000;
        world.sessions.outgoing.clear();
        world.player_close_attack_strike(pid, target);
        if world.creature_is_dead(target) {
            killing_text_hp = Some(remaining);
            break;
        }
    }
    let remaining = killing_text_hp.expect("target should die within 20 strikes");

    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("must have outgoing packets for the attacker");
    let texts: Vec<String> = pkts
        .iter()
        .filter_map(|p| {
            // 772 `sendAnimatedText` (`0x84`): pos(5) + color + u16 len + text.
            if p.len() < 10 || p[0] != 0x84 {
                return None;
            }
            let len = u16::from_le_bytes([p[7], p[8]]) as usize;
            if p.len() < 9 + len {
                return None;
            }
            Some(String::from_utf8_lossy(&p[9..9 + len]).into_owned())
        })
        .collect();
    let expected = remaining.to_string();
    assert!(
        texts.iter().any(|t| t == &expected),
        "killing-blow animated text must be remaining HP ({remaining}), got {texts:?}"
    );
    assert!(
        texts
            .iter()
            .all(|t| t.parse::<i32>().is_ok_and(|n| n <= remaining)),
        "no animated damage text may exceed remaining HP ({remaining}), got {texts:?}"
    );
}

/// Chargeable weapon at count=1 is destroyed on wearout (not stuck at 1).
#[test]
fn chargeable_weapon_wearout_destroys_last_charge() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.fist = 50;
    player.fist_attack = 20;
    let pid = world.creatures.insert(CreatureKind::Player(player));
    let mut cfg = MonsterAiConfig::default();
    cfg.defense = 0;
    cfg.armor = 0;
    let target = insert_monster_with_config(&mut world, "Rat", adjacent_pos(pos), 100, cfg);

    // Chargeable sword: ItemType.charges > 0, item.count = 1.
    const SWORD_ID: ItemTypeId = ItemTypeId(2376);
    let it = ItemType {
        server_id: SWORD_ID.get(),
        weapon_type: WEAPON_SWORD,
        attack: 20,
        charges: 100,
        ..Default::default()
    };
    if !world.items_db.items.contains_key(&SWORD_ID) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(SWORD_ID, it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }
    let sword_iid = world.items.insert(Item::new(SWORD_ID, 1));
    if let Some(p) = world.creatures.player_mut(pid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Left as u8).unwrap();
        p.equipment_slots[idx] = Some(sword_iid);
    }

    world.clock.server_ms = 1000;
    world.player_close_attack_strike(pid, target);

    assert!(
        world.items.get(sword_iid).is_none(),
        "last charge must destroy the weapon"
    );
    assert!(
        world
            .get_player_inventory_item(pid, InventorySlot::Left as u8)
            .is_none(),
        "left hand slot must be cleared after wearout destroy"
    );
}

/// ProbeValue Increase before Get — a probe that levels the skill rolls with the new value
/// (`crskill.cc:535-544`, audit B5).
#[test]
fn probe_value_rolls_with_post_increase_skill() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    // Sword skill 10, tries just below L11 need (None voc mult 2.0 → need 50).
    player.skills.sword = 10;
    player.skills.sword_tries = 49;
    player.base.learning_points = 30;
    player.fist_attack = 0;
    let pid = world.creatures.insert(CreatureKind::Player(player));
    equip_item_sword(&mut world, pid, ItemTypeId(2377), 20);
    let mut cfg = MonsterAiConfig::default();
    cfg.defense = 0;
    cfg.armor = 0;
    let target = insert_monster_with_config(&mut world, "Rat", adjacent_pos(pos), 500, cfg);

    world.clock.server_ms = 1000;
    world.player_close_attack_strike(pid, target);

    let Some(CreatureKind::Player(p)) = world.creatures.get(pid) else {
        panic!()
    };
    assert_eq!(
        p.skills.sword, 11,
        "Increase(1) must level the skill before the damage ProbeValue Get()"
    );
    // DamageDone > 0 re-arms ActivateLearning → LearningPoints = 30 (`crcombat.cc:655`).
    assert_eq!(p.base.learning_points, 30);
}

fn equip_item_sword(world: &mut GameWorld, cid: CreatureId, item_type: ItemTypeId, attack: i32) {
    let it = ItemType {
        server_id: item_type.get(),
        weapon_type: WEAPON_SWORD,
        attack,
        defense: 10,
        ..Default::default()
    };
    if !world.items_db.items.contains_key(&item_type) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(item_type, it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }
    let iid = world.items.insert(Item::new_single(item_type));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Left as u8).unwrap();
        p.equipment_slots[idx] = Some(iid);
    }
}

/// Wield a sword with `attack` and an 8.1 element in the Left hand.
fn equip_element_sword(world: &mut GameWorld, cid: CreatureId, attack: i32, extra_defense: i32) {
    let server_id = 3280u16;
    let mut it = ItemType {
        server_id,
        weapon_type: WEAPON_SWORD,
        attack,
        defense: 20,
        extra_defense,
        ..Default::default()
    };
    it.abilities.element_type = Some(tfs_rust_common::enums::CombatType::Fire);
    it.abilities.element_damage = 1000;
    let mut items = std::collections::HashMap::clone(&world.items_db.items);
    items.insert(ItemTypeId(server_id), it);
    let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
    world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
        items,
        client_to_server,
    });
    let iid = world.items.insert(Item::new_single(server_id));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Left as u8).unwrap();
        p.equipment_slots[idx] = Some(iid);
    }
}

fn element_strikes(element_damage: bool) -> (i32, i32) {
    let mut world = minimal_world();
    world.mechanics.profile.weapon_element_damage = element_damage;
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.sword = 100;
    let pid = world.creatures.insert(CreatureKind::Player(player));
    // Physical attack 0: any damage is the element hit.
    equip_element_sword(&mut world, pid, 0, 0);
    let mut cfg = MonsterAiConfig::default();
    cfg.defense = 0;
    cfg.armor = 0;
    let target = insert_monster_with_config(&mut world, "Rat", adjacent_pos(pos), 100, cfg);
    if let Some(m) = world.creatures.monster_mut(target) {
        m.base.health = 1_000_000;
        m.base.max_health = 1_000_000;
    }
    for i in 0..10 {
        world.clock.server_ms = i * 3000;
        world.player_close_attack_strike(pid, target);
    }
    let hp = world.creatures.get(target).unwrap().base().health;
    (1_000_000, hp)
}

#[test]
fn strike_adds_the_weapon_element_from_8_1() {
    let (before, after) = element_strikes(true);
    assert!(after < before, "8.1+: the fire part of the sword hits");
    let (before, after) = element_strikes(false);
    assert_eq!(after, before, "before 8.1 a weapon has no element hit");
}

#[test]
fn defend_value_adds_weapon_extra_defense_from_8_1() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let pid = world
        .creatures
        .insert(CreatureKind::Player(sim_hero_player("Hero", pos)));
    equip_element_sword(&mut world, pid, 24, 1);
    world.mechanics.profile.weapon_extra_defense = false;
    assert_eq!(world.player_get_defend_value(pid).0, 20);
    world.mechanics.profile.weapon_extra_defense = true;
    assert_eq!(world.player_get_defend_value(pid).0, 21);
    // With a shield, the weapon's extra defense adds to the shield's defense.
    equip_shield(&mut world, pid);
    assert_eq!(world.player_get_defend_value(pid).0, 23);
}

#[test]
fn weapon_below_its_level_hits_with_half_attack_from_8_0() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut hero = sim_hero_player("Hero", pos);
    hero.level = 20;
    let pid = world.creatures.insert(CreatureKind::Player(hero));
    equip_element_sword(&mut world, pid, 46, 0);
    let mut items = std::collections::HashMap::clone(&world.items_db.items);
    items.get_mut(&ItemTypeId(3280)).unwrap().min_req_level = 55;
    world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
        items,
        client_to_server: std::collections::HashMap::new(),
    });
    // 7.72: a weapon above the player's level is not used (fist).
    world.mechanics.profile.weapon_under_level_percent = 0;
    assert_eq!(
        world.player_get_attack_value(pid).1,
        crate::player::combat::SkillNr::Fist
    );
    // 8.0: it is wielded, with the attack value halved (TFS 8.60 `unproperly`).
    world.mechanics.profile.weapon_under_level_percent = 50;
    assert_eq!(
        world.player_get_attack_value(pid),
        (23, crate::player::combat::SkillNr::Sword)
    );
    if let Some(p) = world.creatures.player_mut(pid) {
        p.level = 55;
    }
    assert_eq!(
        world.player_get_attack_value(pid),
        (46, crate::player::combat::SkillNr::Sword)
    );
}

/// The 8.0 catalog (`data/versions/800/item_changes.ron`) and 8.0 profile together: the fire sword is
/// level 30, attack 35, +1 defense, knights only (TibiaWiki "Fire Sword", 2007), and a
/// level-20 knight wields it with half the attack.
#[test]
fn fire_sword_on_800_catalog_needs_level_30() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let db = tfs_rust_content::items::ItemDatabase::load_version(
        &root,
        tfs_rust_common::ProtocolVersion::V800,
    )
    .expect("800 items.ron");
    let sword = db.items.get(&ItemTypeId(3280)).expect("fire sword");
    assert_eq!(
        (sword.attack, sword.extra_defense, sword.min_req_level),
        (35, 1, 30)
    );
    let mut world = minimal_world();
    world.mechanics =
        crate::formulas::Mechanics::for_version(tfs_rust_common::ProtocolVersion::V800);
    world.items_db = std::sync::Arc::new(db);
    let pos = Position::new(100, 100, 7);
    let mut hero = sim_hero_player("Hero", pos);
    hero.level = 20;
    let pid = world.creatures.insert(CreatureKind::Player(hero));
    let iid = world.items.insert(Item::new_single(3280));
    if let Some(p) = world.creatures.player_mut(pid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Left as u8).unwrap();
        p.equipment_slots[idx] = Some(iid);
    }
    assert_eq!(
        world.player_get_attack_value(pid),
        (17, crate::player::combat::SkillNr::Sword)
    );
    if let Some(p) = world.creatures.player_mut(pid) {
        p.level = 30;
    }
    assert_eq!(
        world.player_get_attack_value(pid),
        (35, crate::player::combat::SkillNr::Sword)
    );
}
