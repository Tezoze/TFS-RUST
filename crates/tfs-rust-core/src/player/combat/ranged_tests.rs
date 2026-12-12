use super::*;
use crate::combat::math::probe_hit;
use crate::creature::CreatureKind;
use crate::inventory::{
    InventorySlot, WEAPON_AMMO, WEAPON_DISTANCE, WEAPON_NONE, WEAPON_SWORD, WEAPON_WAND,
};
use crate::item::Item;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
    insert_monster_with_config, insert_spectator_player, minimal_world, sim_hero_player,
};
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::{ConnId, Position};
use tfs_rust_content::otb::ItemType;
use tfs_rust_content::weapons::{WandDef, WeaponRegistry};

/// Equip an item into a player slot, registering the ItemType if needed.
fn equip_item(
    world: &mut GameWorld,
    cid: CreatureId,
    slot: u8,
    item_type: ItemTypeId,
    it: ItemType,
) {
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
        let idx = crate::inventory::slot_to_array_index(slot).unwrap();
        p.equipment_slots[idx] = Some(iid);
    }
}

fn make_bow(server_id: ItemTypeId, ammo_type: u8, shoot_range: i32) -> ItemType {
    ItemType {
        server_id: server_id.get(),
        weapon_type: WEAPON_DISTANCE,
        ammo_type,
        shoot_range,
        ..Default::default()
    }
}

fn make_ammo(server_id: ItemTypeId, ammo_type: u8, attack: i32, shoot_effect: u8) -> ItemType {
    ItemType {
        server_id: server_id.get(),
        weapon_type: WEAPON_AMMO,
        ammo_type,
        attack,
        shoot_effect: Some(shoot_effect),
        ..Default::default()
    }
}

fn make_throwing(
    server_id: ItemTypeId,
    attack: i32,
    shoot_range: i32,
    shoot_effect: u8,
) -> ItemType {
    ItemType {
        server_id: server_id.get(),
        weapon_type: WEAPON_DISTANCE,
        attack,
        shoot_range,
        shoot_effect: Some(shoot_effect),
        ..Default::default()
    }
}

fn make_wand(server_id: ItemTypeId, shoot_effect: u8) -> ItemType {
    ItemType {
        server_id: server_id.get(),
        weapon_type: WEAPON_WAND,
        shoot_effect: Some(shoot_effect),
        // Existing strike tests stand at chebyshev 2 and model vortex (range 3).
        shoot_range: 3,
        ..Default::default()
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

fn register_wand(world: &mut GameWorld, item_id: ItemTypeId, def: WandDef) {
    let mut w = WeaponRegistry::clone(&world.weapons);
    w.wands.insert(item_id.get(), def);
    world.weapons = std::sync::Arc::new(w);
}

/// `probe_hit` with `diff == 0` always hits (C++ `crskill.cc:560-566`).
#[test]
fn probe_hit_diff_zero_always_hits() {
    let parity = crate::sim_glibc_rand::GlibcRngState::seed(1);
    for _ in 0..100 {
        assert!(probe_hit(0, 0, 100, &parity));
        assert!(probe_hit(100, 0, 0, &parity));
    }
}

/// `probe_hit` with `prob == 0` never hits (the `<=` makes `rand%100 == 0` the only hit,
/// but `prob == 0` means `rand%100 <= 0` is true only when `rand%100 == 0` — 1% chance).
/// Use a high skill so the `skill >= rand%diff` gate always passes, isolating the prob roll.
#[test]
fn probe_hit_prob_zero_rarely_hits() {
    let parity = crate::sim_glibc_rand::GlibcRngState::seed(2);
    let mut hits = 0;
    for _ in 0..1000 {
        if probe_hit(1000, 100, 0, &parity) {
            hits += 1;
        }
    }
    // ~1% hit rate (binomial μ=10, σ≈3.15); allow 0..=25 to avoid flakiness.
    assert!(hits <= 25, "expected ~1% hits, got {hits}");
}

/// `probe_hit` with `prob == 100` always hits when the skill gate passes.
#[test]
fn probe_hit_prob_100_always_hits_when_skill_passes() {
    let parity = crate::sim_glibc_rand::GlibcRngState::seed(3);
    for _ in 0..1000 {
        // skill=1000, diff=100 → rand%100 is 0..99, skill >= that always → prob roll 100.
        assert!(probe_hit(1000, 100, 100, &parity));
    }
}

/// `probe_hit` with low skill vs high difficulty mostly misses the skill gate.
#[test]
fn probe_hit_low_skill_high_diff_misses() {
    let parity = crate::sim_glibc_rand::GlibcRngState::seed(4);
    let mut hits = 0;
    for _ in 0..1000 {
        // skill=0, diff=100 → rand%100 is 0..99; 0 >= rand is only true when rand==0 (1%).
        if probe_hit(0, 100, 100, &parity) {
            hits += 1;
        }
    }
    assert!(hits <= 30, "expected ~1% hits, got {hits}");
}

/// Skill-gate failure must advance the glibc stream by exactly one draw
/// (`crskill.cc:560-565` — no second `rand()%100`). Audit B4.
#[test]
fn probe_hit_draws_one_rand_when_skill_gate_fails() {
    let parity = crate::sim_glibc_rand::GlibcRngState::seed(42);
    let control = crate::sim_glibc_rand::GlibcRngState::seed(42);
    // skill=-1 always fails `skill >= rand()%diff` after the first draw.
    assert!(!probe_hit(-1, 100, 100, &parity));
    let _ = control.rand_mod(100);
    for _ in 0..16 {
        assert_eq!(
            parity.rand(),
            control.rand(),
            "skill-gate miss must consume exactly one rand()"
        );
    }
}

/// Wand strike drains mana and deals typed damage.
#[test]
fn wand_strike_drains_mana_and_deals_damage() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.mana = 100;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    // Target at cheb=2 (within wand range 3).
    let target_pos = Position::new(102, 100, 7);
    let target = insert_monster_with_config(
        &mut world,
        "Rat",
        target_pos,
        100,
        crate::creature::MonsterAiConfig::default(),
    );
    // Equip a wand (item id 2190) with energy element, damage 8..18, mana cost 2.
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2190),
        make_wand(
            ItemTypeId(2190),
            tfs_rust_common::enums::ShootEffect::Energy as u8,
        ),
    );
    register_wand(
        &mut world,
        ItemTypeId(2190),
        WandDef {
            item_id: 2190,
            level: 7,
            mana_cost: 2,
            element: CombatType::Energy,
            damage_min: 8,
            damage_max: 18,
            ..Default::default()
        },
    );
    world.clock.server_ms = 1000;
    world.player_ranged_attack_strike(cid, target);

    // Mana was drained by 2.
    let mana_after = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.mana,
        _ => 0,
    };
    assert_eq!(mana_after, 98, "wand strike should drain 2 mana");

    // Target took energy damage (8..18 → strength=13, variation=5 → 8..18 range).
    let hp_after = world.creatures.get(target).map_or(0, |k| k.base().health);
    assert!(
        hp_after < 100,
        "target should have taken damage, hp={hp_after}"
    );

    // `DelayAttack(2000)` — earliest attack advanced by 2s.
    let earliest = world.creatures.get(cid).unwrap().base().earliest_attack_ms;
    assert_eq!(earliest, 3000);
}

/// Per-type wand `shoot_range` (`items.xml` `range`, `crcombat.cc:706`).
/// Cosmic energy (1) misses at 2. Snakebite (4) hits at 4. Plague (2) misses at 3.
/// Vortex (3) still hits at 3.
#[test]
fn wand_shoot_range_follows_item() {
    fn strike_at(range: i32, cheb: i32) -> (i32, i32) {
        let mut world = minimal_world();
        let pos = Position::new(100, 100, 7);
        let mut player = sim_hero_player("Hero", pos);
        player.mana = 100;
        let cid = world.creatures.insert(CreatureKind::Player(player));
        let target_pos = Position::new((100 + cheb) as u16, 100, 7);
        let target = insert_monster_with_config(
            &mut world,
            "Rat",
            target_pos,
            100,
            crate::creature::MonsterAiConfig::default(),
        );
        let mut wand = make_wand(ItemTypeId(2190), 0);
        wand.shoot_range = range;
        equip_item(
            &mut world,
            cid,
            InventorySlot::Left as u8,
            ItemTypeId(2190),
            wand,
        );
        register_wand(
            &mut world,
            ItemTypeId(2190),
            WandDef {
                item_id: 2190,
                mana_cost: 1,
                element: tfs_rust_common::enums::CombatType::Energy,
                damage_min: 10,
                damage_max: 10,
                ..Default::default()
            },
        );
        world.clock.server_ms = 1000;
        world.player_ranged_attack_strike(cid, target);
        let hp = world.creatures.get(target).map_or(0, |k| k.base().health);
        let mana = match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.mana,
            _ => 0,
        };
        (hp, mana)
    }

    let (hp, mana) = strike_at(1, 2);
    assert_eq!(hp, 100, "cosmic energy (range 1) misses at chebyshev 2");
    assert_eq!(mana, 100, "a range miss must not spend mana");

    let (hp, mana) = strike_at(4, 4);
    assert_eq!(hp, 90, "snakebite (range 4) hits at chebyshev 4");
    assert_eq!(mana, 99);

    let (hp, mana) = strike_at(2, 3);
    assert_eq!(hp, 100, "plague (range 2) misses at chebyshev 3");
    assert_eq!(mana, 100);

    let (hp, mana) = strike_at(3, 3);
    assert_eq!(hp, 90, "vortex (range 3) still hits at chebyshev 3");
    assert_eq!(mana, 99);
}

/// Bow with no line of sight throws `TARGETHIDDEN`: no text, dest stays,
/// pending Go snapback, queue is `Wait(0)` (`crcombat.cc:787-790`, `cract.cc:870-887`).
#[test]
fn bow_without_line_of_sight_yields_without_text() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    let block = Position::new(101, 100, 7);
    let target_pos = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, block, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, target_pos, TEST_SYNTHETIC_GROUND_WP);
    if let Some(tile) = world.map.get_tile_mut(block) {
        tile.body_mut().flags |= crate::tile::flags::UNTHROW;
    }
    let conn = ConnId(1);
    let cid = insert_spectator_player(&mut world, conn, sim_hero_player("Hero", pos));
    let target = insert_monster_with_config(
        &mut world,
        "Rat",
        target_pos,
        100,
        crate::creature::MonsterAiConfig::default(),
    );
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 1, 6),
    );
    let arrow_iid = world.items.insert(Item::new(2544, 10));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Ammo as u8).unwrap();
        p.equipment_slots[idx] = Some(arrow_iid);
        p.base.attack_target = Some(target);
        p.base.chase_mode = crate::creature::ChaseMode::None;
        p.base
            .todo
            .queue
            .push_back(crate::creature::todo::CreatureAction::Go);
    }
    let arrow_it = make_ammo(ItemTypeId(2544), 1, 25, 0);
    if !world.items_db.items.contains_key(&ItemTypeId(2544)) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(ItemTypeId(2544), arrow_it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }
    world.clock.server_ms = 1_000;
    world.sessions.outgoing.clear();
    let _ = world.player_execute_attack(cid);

    let base = world.creatures.get(cid).unwrap().base();
    assert_eq!(base.attack_target, Some(target));
    assert!(!base.todo.has_attack());
    assert!(matches!(
        base.todo.queue.front(),
        Some(crate::creature::todo::CreatureAction::Wait { deadline_ms: 1_000 })
    ));
    let hp = world.creatures.get(target).map(|k| k.base().health);
    assert_eq!(hp, Some(100), "a hidden target must not be hit");
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("pending Go must snapback");
    assert!(
        pkts.iter().any(|b| !b.is_empty() && b[0] == 0xB5),
        "TARGETHIDDEN must snapback a pending Go, got {pkts:?}"
    );
    assert!(
        pkts.iter().all(|b| b.first() != Some(&0xB4)),
        "TARGETHIDDEN must not send a cancel string, got {pkts:?}"
    );
}

/// Fire wand animated text uses COLOR_ORANGE (198), not blood COLOR_RED (180).
/// Regression: `player_wand_attack` previously hardcoded `CombatType::Physical` into notify.
/// Uses 772 codec — 1098 `encode_animated_text` is a no-op.
#[test]
fn wand_fire_animated_text_uses_orange_not_blood_red() {
    let mut world = beat_driven_test_world();
    let pos = Position::new(100, 100, 7);
    let target_pos = Position::new(102, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, target_pos, TEST_SYNTHETIC_GROUND_WP);
    let mut player = sim_hero_player("Hero", pos);
    player.mana = 100;
    player.level = 13; // meet wand level gate (WandDef.level = 13)
    let conn = ConnId(1);
    let cid = insert_spectator_player(&mut world, conn, player);
    let target = insert_monster_with_config(
        &mut world,
        "Rat",
        target_pos,
        100,
        crate::creature::MonsterAiConfig::default(),
    );
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2187),
        make_wand(
            ItemTypeId(2187),
            tfs_rust_common::enums::ShootEffect::Fire as u8,
        ),
    );
    register_wand(
        &mut world,
        ItemTypeId(2187),
        WandDef {
            item_id: 2187,
            level: 13,
            mana_cost: 3,
            element: CombatType::Fire,
            damage_min: 20,
            damage_max: 20,
            ..Default::default()
        },
    );
    world.clock.server_ms = 1000;
    world.sessions.outgoing.clear();
    world.player_ranged_attack_strike(cid, target);

    const COLOR_ORANGE: u8 = 198; // crmain.cc:749 DAMAGE_FIRE
    const COLOR_RED: u8 = 180; // blood-family physical
    let pkts = world
        .sessions
        .outgoing
        .get(&conn)
        .expect("spectator must receive packets");
    let anim = pkts
        .iter()
        .find(|b| b.len() >= 7 && b[0] == 0x84)
        .expect("must send animated damage text 0x84");
    assert_eq!(
        anim[6], COLOR_ORANGE,
        "fire wand text color must be ORANGE(198), got {} (blood red would be {})",
        anim[6], COLOR_RED
    );
}

/// Wand strike with insufficient mana sends OUTOFAMMO and does not drain or damage.
#[test]
fn wand_strike_insufficient_mana_sends_outofammo() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.mana = 1; // less than mana_cost=2
    let cid = world.creatures.insert(CreatureKind::Player(player));
    let target_pos = Position::new(102, 100, 7);
    let target = insert_monster_with_config(
        &mut world,
        "Rat",
        target_pos,
        100,
        crate::creature::MonsterAiConfig::default(),
    );
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2190),
        make_wand(ItemTypeId(2190), 0),
    );
    register_wand(
        &mut world,
        ItemTypeId(2190),
        WandDef {
            item_id: 2190,
            mana_cost: 2,
            element: CombatType::Energy,
            damage_min: 8,
            damage_max: 18,
            ..Default::default()
        },
    );
    world.clock.server_ms = 1000;
    world.player_ranged_attack_strike(cid, target);

    // Mana unchanged.
    let mana_after = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.mana,
        _ => 0,
    };
    assert_eq!(
        mana_after, 1,
        "mana should not be drained on insufficient mana"
    );

    // Target HP unchanged.
    let hp_after = world.creatures.get(target).map_or(0, |k| k.base().health);
    assert_eq!(
        hp_after, 100,
        "target should not take damage on insufficient mana"
    );
}

/// Bow + ammo strike consumes one ammo and deals physical damage.
#[test]
fn bow_strike_consumes_ammo_and_deals_damage() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.dist = 100; // high skill for reliable hits
    let cid = world.creatures.insert(CreatureKind::Player(player));
    let target_pos = Position::new(103, 100, 7); // cheb=3, within bow range 6
    let target = insert_monster_with_config(
        &mut world,
        "Rat",
        target_pos,
        100,
        crate::creature::MonsterAiConfig::default(),
    );
    // Bow (item 2456, ammo_type=1=arrow, shoot_range=6) + arrows (item 2544, attack=25).
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 1, 6),
    );
    // Equip a stack of 10 arrows.
    let arrow_iid = world.items.insert(Item::new(2544, 10));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Ammo as u8).unwrap();
        p.equipment_slots[idx] = Some(arrow_iid);
    }
    // Register the arrow ItemType with shoot_effect=Arrow (3).
    let arrow_it = make_ammo(
        ItemTypeId(2544),
        1,
        25,
        tfs_rust_common::enums::ShootEffect::Arrow as u8,
    );
    if !world.items_db.items.contains_key(&ItemTypeId(2544)) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(ItemTypeId(2544), arrow_it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }
    world.clock.server_ms = 1000;
    world.player_ranged_attack_strike(cid, target);

    // Ammo stack decremented from 10 to 9.
    let arrow_count = world.items.get(arrow_iid).map_or(0, |i| i.count);
    assert_eq!(arrow_count, 9, "ammo stack should decrement by 1");

    // `DelayAttack(2000)`.
    let earliest = world.creatures.get(cid).unwrap().base().earliest_attack_ms;
    assert_eq!(earliest, 3000);
}

/// Bow with no ammo sends OUTOFAMMO and does not strike.
#[test]
fn bow_strike_no_ammo_sends_outofammo() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.dist = 100;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    let target_pos = Position::new(102, 100, 7);
    let target = insert_monster_with_config(
        &mut world,
        "Rat",
        target_pos,
        100,
        crate::creature::MonsterAiConfig::default(),
    );
    // Bow equipped, no ammo in ammo slot.
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 1, 6),
    );
    world.clock.server_ms = 1000;
    world.player_ranged_attack_strike(cid, target);

    // Target HP unchanged.
    let hp_after = world.creatures.get(target).map_or(0, |k| k.base().health);
    assert_eq!(hp_after, 100, "target should not take damage with no ammo");
}

/// Bow with mismatched ammo type (bolts in a bow) sends OUTOFAMMO and does not strike.
/// `crcombat.cc:121` `AMMOTYPE == BOWAMMOTYPE`; TFS `player.cpp:211`
/// `ammoItem->getAmmoType() != it.ammoType`.
#[test]
fn bow_strike_mismatched_ammo_type_sends_outofammo() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.dist = 100;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    let target_pos = Position::new(102, 100, 7);
    let target = insert_monster_with_config(
        &mut world,
        "Rat",
        target_pos,
        100,
        crate::creature::MonsterAiConfig::default(),
    );
    // Bow with ammo_type=1 (arrow). Equip in Left slot.
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 1, 6),
    );
    // Bolts with ammo_type=2 (bolt) — wrong type for this bow.
    let bolt_iid = world.items.insert(Item::new(2543, 10));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Ammo as u8).unwrap();
        p.equipment_slots[idx] = Some(bolt_iid);
    }
    // Register the bolt ItemType with ammo_type=2.
    let bolt_it = make_ammo(
        ItemTypeId(2543),
        2,
        30,
        tfs_rust_common::enums::ShootEffect::Bolt as u8,
    );
    if !world.items_db.items.contains_key(&ItemTypeId(2543)) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(ItemTypeId(2543), bolt_it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }
    world.clock.server_ms = 1000;
    world.player_ranged_attack_strike(cid, target);

    // Target HP unchanged — mismatched ammo should not fire.
    let hp_after = world.creatures.get(target).map_or(0, |k| k.base().health);
    assert_eq!(
        hp_after, 100,
        "target should not take damage with mismatched ammo"
    );

    // Bolt stack unchanged — no consumption.
    let bolt_count = world.items.get(bolt_iid).map_or(0, |i| i.count);
    assert_eq!(bolt_count, 10, "mismatched ammo should not be consumed");
}

/// Throwing weapon strike consumes one charge and deals physical damage.
#[test]
fn throwing_strike_consumes_charge_and_deals_damage() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.dist = 100;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    let target_pos = Position::new(103, 100, 7); // cheb=3, within spear range 7
    let target = insert_monster_with_config(
        &mut world,
        "Rat",
        target_pos,
        100,
        crate::creature::MonsterAiConfig::default(),
    );
    // Spear (item 2389, attack=25, shoot_range=7, shoot_effect=Spear=1).
    let spear_iid = world.items.insert(Item::new(2389, 5));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Left as u8).unwrap();
        p.equipment_slots[idx] = Some(spear_iid);
    }
    let spear_it = make_throwing(
        ItemTypeId(2389),
        25,
        7,
        tfs_rust_common::enums::ShootEffect::Spear as u8,
    );
    if !world.items_db.items.contains_key(&ItemTypeId(2389)) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(ItemTypeId(2389), spear_it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }
    world.clock.server_ms = 1000;
    world.player_ranged_attack_strike(cid, target);

    // Spear stack decremented from 5 to 4.
    let spear_count = world.items.get(spear_iid).map_or(0, |i| i.count);
    assert_eq!(
        spear_count, 4,
        "throwing weapon stack should decrement by 1"
    );
}

/// Mana shield absorbs damage to mana first, spilling remainder to HP.
#[test]
fn mana_shield_absorbs_damage_to_mana() {
    use crate::condition::{ActiveCondition, ConditionData, add_condition_merge};
    use tfs_rust_common::enums::ConditionType;

    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.mana = 50;
    player.base.health = 100;
    player.base.max_health = 100;
    // Add mana shield condition.
    add_condition_merge(
        &mut player.base.active_conditions,
        ActiveCondition::new(
            1,
            0,
            ConditionType::ManaShield,
            ConditionData::Generic { ticks: 100 },
            Some(100),
        ),
    );
    let cid = world.creatures.insert(CreatureKind::Player(player));

    // Apply 30 damage — fully absorbed by mana (50 >= 30).
    let absorbed = world.apply_mana_shield(None, cid, 30);
    assert_eq!(absorbed, 30, "mana shield should absorb all 30 damage");
    let (mana, hp) = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => (p.mana, p.base.health),
        _ => (0, 0),
    };
    assert_eq!(mana, 20, "mana should be drained by 30");
    assert_eq!(hp, 100, "HP should be untouched");

    // Apply 50 damage — mana (20) absorbs 20, remainder 30 spills to HP via the caller.
    let absorbed = world.apply_mana_shield(None, cid, 50);
    assert_eq!(
        absorbed, 20,
        "mana shield should absorb only remaining 20 mana"
    );
    let (mana, hp) = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => (p.mana, p.base.health),
        _ => (0, 0),
    };
    assert_eq!(mana, 0, "mana should be fully drained");
    assert_eq!(
        hp, 100,
        "HP untouched by apply_mana_shield itself (caller spills)"
    );
}

/// Mana shield is no-op for players without the condition.
#[test]
fn mana_shield_noop_without_condition() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.mana = 100;
    let cid = world.creatures.insert(CreatureKind::Player(player));

    let absorbed = world.apply_mana_shield(None, cid, 30);
    assert_eq!(absorbed, 0, "no mana shield condition → no absorb");
    let mana = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.mana,
        _ => 0,
    };
    assert_eq!(mana, 100, "mana should be unchanged");
}

/// Mana shield is no-op for monsters (monster mana is not a thing in 772).
#[test]
fn mana_shield_noop_for_monsters() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let target = insert_monster_with_config(
        &mut world,
        "Rat",
        pos,
        100,
        crate::creature::MonsterAiConfig::default(),
    );
    let absorbed = world.apply_mana_shield(None, target, 30);
    assert_eq!(absorbed, 0, "mana shield should not apply to monsters");
}

/// Typed immunity blocks wand damage and emits `EFFECT_BLOCK_HIT` (4).
#[test]
fn wand_strike_energy_immune_monster_takes_no_damage() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.mana = 100;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    let target_pos = Position::new(102, 100, 7);
    let mut cfg = crate::creature::MonsterAiConfig::default();
    cfg.immunity_energy = true;
    let target = insert_monster_with_config(&mut world, "EnergyImmune", target_pos, 100, cfg);
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2190),
        make_wand(ItemTypeId(2190), 0),
    );
    register_wand(
        &mut world,
        ItemTypeId(2190),
        WandDef {
            item_id: 2190,
            mana_cost: 2,
            element: CombatType::Energy,
            damage_min: 8,
            damage_max: 18,
            ..Default::default()
        },
    );
    world.clock.server_ms = 1000;
    world.player_ranged_attack_strike(cid, target);

    // Mana was still drained (C++ `CheckMana` runs before `Damage`).
    let mana_after = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.mana,
        _ => 0,
    };
    assert_eq!(
        mana_after, 98,
        "mana should be drained even if target is immune"
    );

    // Target HP unchanged (immunity blocks damage).
    let hp_after = world.creatures.get(target).map_or(0, |k| k.base().health);
    assert_eq!(hp_after, 100, "energy-immune monster should take no damage");
}

/// `classify_player_ranged_arm` returns `Wand` for an equipped wand.
#[test]
fn classify_arm_wand() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let cid = world
        .creatures
        .insert(CreatureKind::Player(sim_hero_player("Hero", pos)));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2190),
        make_wand(ItemTypeId(2190), 0),
    );
    assert_eq!(world.classify_player_ranged_arm(cid), RangedArm::Wand);
}

/// `classify_player_ranged_arm` returns `Distance` for an equipped bow.
#[test]
fn classify_arm_bow() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let cid = world
        .creatures
        .insert(CreatureKind::Player(sim_hero_player("Hero", pos)));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 1, 6),
    );
    assert_eq!(world.classify_player_ranged_arm(cid), RangedArm::Distance);
}

/// `classify_player_ranged_arm` returns `None` for melee / empty.
#[test]
fn classify_arm_none_for_melee() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let cid = world
        .creatures
        .insert(CreatureKind::Player(sim_hero_player("Hero", pos)));
    assert_eq!(world.classify_player_ranged_arm(cid), RangedArm::None);
}

/// Unscripted fallback detection from typed special-effect attrs / `poisondamagecycles`.
#[test]
fn ammo_special_effect_poison_detection() {
    let mut poison = tfs_rust_content::otb::ItemType::default();
    poison
        .xml_attributes
        .insert("poisondamagecycles".into(), "50".into());
    assert_eq!(
        AmmoSpecialEffect::from_item_type(&poison),
        (AmmoSpecialEffect::Poison, 50)
    );

    let mut burst = tfs_rust_content::otb::ItemType::default();
    burst.ammo_special_effect = 2;
    burst.ammo_effect_strength = 30;
    assert_eq!(
        AmmoSpecialEffect::from_item_type(&burst),
        (AmmoSpecialEffect::Burst, 30)
    );

    let none = tfs_rust_content::otb::ItemType::default();
    assert_eq!(
        AmmoSpecialEffect::from_item_type(&none),
        (AmmoSpecialEffect::None, 0)
    );
}

/// DistanceAttack does not subtract target defense when the attacker has no shield.
/// Target with huge defense + zero armor still takes damage; defend timestamps unchanged.
#[test]
fn distance_attack_no_attacker_shield_skips_defense_subtraction() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.dist = 100;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    let target_pos = Position::new(103, 100, 7);
    let mut cfg = crate::creature::MonsterAiConfig::default();
    cfg.defense = 500;
    cfg.armor = 0;
    cfg.melee_skill = 100;
    let target = insert_monster_with_config(&mut world, "Tank", target_pos, 100, cfg);
    let defend_before = world
        .creatures
        .get(target)
        .unwrap()
        .base()
        .earliest_defend_ms;

    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 1, 6),
    );
    let arrow_iid = world.items.insert(Item::new(2544, 10));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Ammo as u8).unwrap();
        p.equipment_slots[idx] = Some(arrow_iid);
    }
    let arrow_it = make_ammo(
        ItemTypeId(2544),
        1,
        50,
        tfs_rust_common::enums::ShootEffect::Arrow as u8,
    );
    if !world.items_db.items.contains_key(&ItemTypeId(2544)) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(ItemTypeId(2544), arrow_it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }
    world.clock.server_ms = 1000;
    // Retry until a hit lands (high skill → almost always).
    let mut damaged = false;
    for i in 0..20 {
        if !world.creatures.contains_key(target) {
            damaged = true;
            break;
        }
        let hp = world.creatures.get(target).unwrap().base().health;
        if hp < 100 {
            damaged = true;
            break;
        }
        // Restock ammo if depleted.
        if world
            .get_player_inventory_item(cid, InventorySlot::Ammo as u8)
            .is_none()
        {
            let iid = world.items.insert(Item::new(2544, 10));
            if let Some(p) = world.creatures.player_mut(cid) {
                let idx = crate::inventory::slot_to_array_index(InventorySlot::Ammo as u8).unwrap();
                p.equipment_slots[idx] = Some(iid);
            }
        }
        world.clock.server_ms = 1000 + i * 3000;
        world.player_ranged_attack_strike(cid, target);
    }
    assert!(
        damaged
            || world
                .creatures
                .get(target)
                .is_some_and(|k| k.base().health < 100),
        "ranged hit must deal damage despite huge target defense (no attacker shield)"
    );
    if let Some(k) = world.creatures.get(target) {
        assert_eq!(
            k.base().earliest_defend_ms,
            defend_before,
            "defend gate must not advance without attacker shield"
        );
    }
}

/// Scripted ammo (`has_on_use`) skips native physical damage on hit.
#[test]
fn scripted_ammo_skips_native_primary_damage() {
    use tfs_rust_content::weapons::{DistanceWeaponDef, WeaponConsumeAction, WeaponRegistry};

    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let target_pos = Position::new(103, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, target_pos, TEST_SYNTHETIC_GROUND_WP);
    for x in 100..=103u16 {
        ensure_walkable_tile(
            &mut world.map,
            Position::new(x, 100, 7),
            TEST_SYNTHETIC_GROUND_WP,
        );
    }

    let mut player = sim_hero_player("Hero", pos);
    player.skills.dist = 100;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    world.map.register_creature_at(pos, cid);

    let mut cfg = crate::creature::MonsterAiConfig::default();
    cfg.armor = 0;
    cfg.defense = 0;
    let target = insert_monster_with_config(&mut world, "Primary", target_pos, 100, cfg);

    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 1, 6),
    );
    let arrow_iid = world.items.insert(Item::new(2546, 5));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Ammo as u8).unwrap();
        p.equipment_slots[idx] = Some(arrow_iid);
    }
    let burst_it = make_ammo(
        ItemTypeId(2546),
        1,
        50, // high attack — would natively deal damage if scripted path were skipped
        tfs_rust_common::enums::ShootEffect::BurstArrow as u8,
    );
    if !world.items_db.items.contains_key(&ItemTypeId(2546)) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(ItemTypeId(2546), burst_it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }

    let mut registry = WeaponRegistry::default();
    registry.distance.insert(
        2546,
        DistanceWeaponDef {
            item_id: 2546,
            consume_action: WeaponConsumeAction::RemoveCount,
            has_on_use: true,
            ..Default::default()
        },
    );
    world.weapons = std::sync::Arc::new(registry);

    world.clock.server_ms = 1000;
    // NullEventDispatcher: onUseWeapon is a no-op; native damage must still be skipped.
    for i in 0..30 {
        if world
            .get_player_inventory_item(cid, InventorySlot::Ammo as u8)
            .is_none()
        {
            let iid = world.items.insert(Item::new(2546, 5));
            if let Some(p) = world.creatures.player_mut(cid) {
                let idx = crate::inventory::slot_to_array_index(InventorySlot::Ammo as u8).unwrap();
                p.equipment_slots[idx] = Some(iid);
            }
        }
        if let Some(k) = world.creatures.get_mut(target) {
            k.base_mut().health = 100;
        }
        world.clock.server_ms = 1000 + i * 3000;
        world.player_ranged_attack_strike(cid, target);
    }
    let hp = world.creatures.get(target).map_or(0, |k| k.base().health);
    assert_eq!(
        hp, 100,
        "has_on_use must skip native DistanceAttack damage (hp={hp})"
    );
}

/// Throw with `action(move)` + `breakChance(0)` always drops 1 to the impact tile.
#[test]
fn throwing_break_chance_zero_moves_to_drop_tile() {
    use tfs_rust_content::weapons::{DistanceWeaponDef, WeaponConsumeAction, WeaponRegistry};

    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.dist = 100;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    let target_pos = Position::new(103, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    ensure_walkable_tile(&mut world.map, target_pos, TEST_SYNTHETIC_GROUND_WP);
    let target = insert_monster_with_config(
        &mut world,
        "Rat",
        target_pos,
        100,
        crate::creature::MonsterAiConfig::default(),
    );

    let spear_iid = world.items.insert(Item::new(2389, 5));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Left as u8).unwrap();
        p.equipment_slots[idx] = Some(spear_iid);
    }
    let spear_it = make_throwing(
        ItemTypeId(2389),
        25,
        7,
        tfs_rust_common::enums::ShootEffect::Spear as u8,
    );
    if !world.items_db.items.contains_key(&ItemTypeId(2389)) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(ItemTypeId(2389), spear_it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }
    let mut reg = WeaponRegistry::clone(&world.weapons);
    reg.distance.insert(
        2389,
        DistanceWeaponDef {
            item_id: 2389,
            break_chance: 0,
            consume_action: WeaponConsumeAction::Move,
            ..Default::default()
        },
    );
    world.weapons = std::sync::Arc::new(reg);

    world.clock.server_ms = 1000;
    world.player_ranged_attack_strike(cid, target);

    let spear_count = world.items.get(spear_iid).map_or(0, |i| i.count);
    assert_eq!(
        spear_count, 4,
        "stack should decrement when moving to ground"
    );

    // Dropped spear on target tile (hit) or adjacent (miss).
    let mut found_drop = false;
    for dy in -1i32..=1 {
        for dx in -1i32..=1 {
            let p = Position::new(
                (i32::from(target_pos.x) + dx) as u16,
                (i32::from(target_pos.y) + dy) as u16,
                target_pos.z,
            );
            if let Some(tile) = world.map.get_tile(p) {
                for &iid in tile
                    .body()
                    .down_items()
                    .iter()
                    .chain(tile.body().top_items().iter())
                {
                    if world
                        .items
                        .get(iid)
                        .is_some_and(|i| i.item_type == ItemTypeId(2389))
                    {
                        found_drop = true;
                    }
                }
            }
        }
    }
    assert!(found_drop, "breakChance=0 must Move spear onto drop tile");
}

/// On hit with learning open, Probe + GetAttackDamage each Increase(1) — two tries, LP−2.
#[test]
fn distance_hit_trains_skill_twice_when_learning() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.dist = 100;
    player.skills.dist_tries = 0;
    player.base.learning_points = 2;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    let target_pos = Position::new(103, 100, 7);
    let target = insert_monster_with_config(
        &mut world,
        "Rat",
        target_pos,
        100,
        crate::creature::MonsterAiConfig::default(),
    );
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 1, 6),
    );
    let arrow_iid = world.items.insert(Item::new(2544, 10));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Ammo as u8).unwrap();
        p.equipment_slots[idx] = Some(arrow_iid);
    }
    let arrow_it = make_ammo(
        ItemTypeId(2544),
        1,
        25,
        tfs_rust_common::enums::ShootEffect::Arrow as u8,
    );
    if !world.items_db.items.contains_key(&ItemTypeId(2544)) {
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(ItemTypeId(2544), arrow_it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }

    world.clock.server_ms = 1000;
    // Retry until a hit lands (high skill → almost always).
    for _ in 0..20 {
        if let Some(p) = world.creatures.player_mut(cid) {
            p.base.learning_points = 2;
            p.skills.dist_tries = 0;
        }
        if let Some(item) = world.items.get_mut(arrow_iid) {
            item.count = 10;
        }
        world.player_ranged_attack_strike(cid, target);
        let (lp, tries) = match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => (p.base.learning_points, p.skills.dist_tries),
            _ => (0, 0),
        };
        if tries >= 2 {
            assert_eq!(tries, 2, "Probe + GetAttackDamage → two tries");
            // DamageDone > 0 → ActivateLearning sets LP=30 after the two burns.
            assert_eq!(
                lp, 30,
                "ActivateLearning must refresh LearningPoints after a damaging hit"
            );
            return;
        }
    }
    panic!("expected a distance hit within 20 attempts");
}

/// Underleveled wand (Lua `weapon:level`) is skipped — not classified as Wand.
#[test]
fn underleveled_wand_not_classified() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.level = 8; // below Inferno / Cosmic Energy gate (26)
    let cid = world.creatures.insert(CreatureKind::Player(player));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2187),
        make_wand(ItemTypeId(2187), 0),
    );
    register_wand(
        &mut world,
        ItemTypeId(2187),
        WandDef {
            item_id: 2187,
            level: 26,
            mana_cost: 13,
            element: CombatType::Fire,
            damage_min: 55,
            damage_max: 75,
            ..Default::default()
        },
    );
    assert_eq!(
        world.classify_player_ranged_arm(cid),
        RangedArm::None,
        "level gate must skip wand like GetWeapon continue"
    );
    assert_eq!(world.player_weapon_range(cid), 1);
}

/// Wand with vocation filter and no matching registry entry is not usable.
#[test]
fn wrong_vocation_wand_not_classified() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let mut player = sim_hero_player("Hero", pos);
    player.vocation_id = 4; // knight-ish; registry empty → name lookup fails
    player.level = 50;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2190),
        make_wand(ItemTypeId(2190), 0),
    );
    let mut vocs = std::collections::HashMap::new();
    vocs.insert("Sorcerer".into(), true);
    register_wand(
        &mut world,
        ItemTypeId(2190),
        WandDef {
            item_id: 2190,
            level: 7,
            mana_cost: 2,
            element: CombatType::Energy,
            damage_min: 8,
            damage_max: 18,
            vocations: vocs,
        },
    );
    assert_eq!(world.classify_player_ranged_arm(cid), RangedArm::None);
}

/// Hand/ammo equip triggers CheckCombatValues DelayAttack(2000) only when the
/// resolved CombatWeapons snapshot changes (`crcombat.cc:128-147`).
#[test]
fn weapon_slot_change_delays_attack() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let cid = world
        .creatures
        .insert(CreatureKind::Player(sim_hero_player("Hero", pos)));
    world.clock.server_ms = 5_000;
    // Equip a sword so the snapshot differs from the default fist cache.
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2377),
        make_weapon(ItemTypeId(2377), WEAPON_SWORD, 15, 8),
    );
    world.player_maybe_delay_attack_on_weapon_slot_change(cid, InventorySlot::Left as u8);
    let earliest = world.creatures.get(cid).unwrap().base().earliest_attack_ms;
    assert_eq!(earliest, 7_000);
    // Idempotent second call with unchanged snapshot — no further delay.
    world.clock.server_ms = 8_000;
    world.player_maybe_delay_attack_on_weapon_slot_change(cid, InventorySlot::Left as u8);
    let earliest2 = world.creatures.get(cid).unwrap().base().earliest_attack_ms;
    assert_eq!(
        earliest2, 7_000,
        "unchanged CombatWeapons must not DelayAttack"
    );
    // Non-weapon slots do not delay.
    world.player_maybe_delay_attack_on_weapon_slot_change(cid, InventorySlot::Head as u8);
    let earliest3 = world.creatures.get(cid).unwrap().base().earliest_attack_ms;
    assert_eq!(earliest3, 7_000, "head slot must not DelayAttack");
}

/// Equipping a non-weapon into a free hand does not change combat fields — G11.
#[test]
fn identical_weapon_swap_does_not_delay_attack() {
    let mut world = minimal_world();
    let pos = Position::new(100, 100, 7);
    let cid = world
        .creatures
        .insert(CreatureKind::Player(sim_hero_player("Hero", pos)));
    // Sword in Right; cache primed to match.
    equip_item(
        &mut world,
        cid,
        InventorySlot::Right as u8,
        ItemTypeId(2377),
        make_weapon(ItemTypeId(2377), WEAPON_SWORD, 15, 8),
    );
    let snap = world.player_resolve_combat_weapons(cid);
    if let Some(p) = world.creatures.player_mut(cid) {
        p.last_combat_weapons = snap;
    }
    // Non-weapon (WEAPON_NONE) in Left — Close/Fist unchanged.
    equip_item(
        &mut world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2667),
        ItemType {
            server_id: 2667,
            weapon_type: WEAPON_NONE,
            ..Default::default()
        },
    );
    world.clock.server_ms = 5_000;
    world.player_maybe_delay_attack_on_weapon_slot_change(cid, InventorySlot::Left as u8);
    let earliest = world.creatures.get(cid).unwrap().base().earliest_attack_ms;
    assert_eq!(
        earliest, 0,
        "non-weapon hand equip must not DelayAttack when combat fields unchanged"
    );
}

/// Put a bow in the left hand and a stack of arrows (`attack`) in the ammo slot.
fn equip_bow_and_arrows(world: &mut GameWorld, cid: CreatureId, attack: i32) -> ItemId {
    equip_item(
        world,
        cid,
        InventorySlot::Left as u8,
        ItemTypeId(2456),
        make_bow(ItemTypeId(2456), 1, 6),
    );
    let arrows = make_ammo(
        ItemTypeId(2544),
        1,
        attack,
        tfs_rust_common::enums::ShootEffect::Arrow as u8,
    );
    let mut items = std::collections::HashMap::clone(&world.items_db.items);
    items.insert(ItemTypeId(2544), arrows);
    let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
    world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
        items,
        client_to_server,
    });
    let arrow_iid = world.items.insert(Item::new(2544, 100));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(InventorySlot::Ammo as u8).unwrap();
        p.equipment_slots[idx] = Some(arrow_iid);
    }
    arrow_iid
}

/// A 0-damage arrow hit is `Damage <= 0` → only `EFFECT_POFF` (`crcombat.cc:812`,
/// `crmain.cc:577-580`); no extra `EFFECT_BLOCK_HIT` from the strike itself.
#[test]
fn zero_damage_arrow_hit_plays_only_poff() {
    let mut world = minimal_world();
    crate::test_support::lay_arena_tiles(&mut world.map, 101, 100, 4, 7, TEST_SYNTHETIC_GROUND_WP);
    let pos = Position::new(100, 100, 7);
    let conn = ConnId(1);
    let mut player = sim_hero_player("Hero", pos);
    player.skills.dist = 100;
    // Attack 0 and level 1: no attack or level term, so every hit rolls 0.
    player.level = 1;
    let cid = insert_spectator_player(&mut world, conn, player);
    let mut cfg = crate::creature::MonsterAiConfig::default();
    cfg.armor = 0;
    cfg.defense = 0;
    let target =
        insert_monster_with_config(&mut world, "Rat", Position::new(103, 100, 7), 100, cfg);
    equip_bow_and_arrows(&mut world, cid, 0);

    let mut hits = 0;
    for i in 0..10u64 {
        if let Some(p) = world.creatures.player_mut(cid) {
            p.base.learning_points = 2;
        }
        world.sessions.outgoing.clear();
        world.clock.server_ms = 1000 + i * 3000;
        world.player_ranged_attack_strike(cid, target);
        // Probe + GetAttackDamage burn two learning points only on a hit.
        if world
            .creatures
            .player(cid)
            .is_some_and(|p| p.base.learning_points == 0)
        {
            hits += 1;
        }
        let effects: Vec<u8> = world.sessions.outgoing.get(&conn).map_or_default(|pkts| {
            pkts.iter()
                .filter(|p| p.len() >= 7 && p[0] == 0x83)
                .map(|p| p[p.len() - 1])
                .collect()
        });
        assert_eq!(
            effects,
            vec![3],
            "a 0-damage arrow plays a single EFFECT_POFF"
        );
    }
    assert!(hits > 0, "skill 100 must land at least one hit in 10 shots");
    assert_eq!(
        world.creatures.get(target).map(|k| k.base().health),
        Some(100)
    );
}

/// Native burst arrow is a `TDamageImpact(PHYSICAL, AllowDefense=false)` through
/// `CircleShapeSpell` (`crcombat.cc:837-842`, `magic.cc:459-498`): PZ tiles are skipped
/// and `Damage` subtracts the victim's armor (`crmain.cc:623-629`).
#[test]
fn native_burst_arrow_applies_armor_and_skips_pz() {
    use tfs_rust_common::enums::ZoneType;

    let mut world = minimal_world();
    crate::test_support::lay_arena_tiles(&mut world.map, 103, 100, 4, 7, TEST_SYNTHETIC_GROUND_WP);
    let mut player = sim_hero_player("Hero", Position::new(100, 100, 7));
    player.level = 50;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    let unarmored = |armor| {
        let mut cfg = crate::creature::MonsterAiConfig::default();
        cfg.armor = armor;
        cfg.defense = 0;
        cfg
    };
    let center = Position::new(103, 100, 7);
    let plain = insert_monster_with_config(&mut world, "Plain", center, 100, unarmored(0));
    let armored = insert_monster_with_config(
        &mut world,
        "Armored",
        Position::new(104, 100, 7),
        100,
        unarmored(10_000),
    );
    let pz_pos = Position::new(103, 101, 7);
    let sheltered = insert_monster_with_config(&mut world, "Sheltered", pz_pos, 100, unarmored(0));
    if let Some(tile) = world.map.get_tile_mut(pz_pos) {
        tile.body_mut().zone = ZoneType::Protection;
    }

    world.seed_parity_rng(1);
    world.native_burst_arrow_impact(cid, center, 30);

    let hp = |w: &GameWorld, id| w.creatures.get(id).map_or(0, |k| k.base().health);
    assert!(
        hp(&world, plain) < 100,
        "unarmored victim at the centre takes damage"
    );
    assert_eq!(hp(&world, armored), 100, "armor eats the burst");
    assert_eq!(hp(&world, sheltered), 100, "PZ tile is skipped");
}

/// `TSkillProbe::Probe` runs `Increase(1)` before `rand()` (`crskill.cc:546-549`):
/// a try that levels distance rolls the hit gate with the new `Act`.
#[test]
fn distance_probe_rolls_with_skill_after_level_up_try() {
    use crate::player::combat::SkillNr;
    use crate::sim_glibc_rand::GlibcRngState;

    let mut world = minimal_world();
    crate::test_support::lay_arena_tiles(&mut world.map, 101, 100, 4, 7, TEST_SYNTHETIC_GROUND_WP);
    let mut player = sim_hero_player("Hero", Position::new(100, 100, 7));
    player.skills.dist = 20;
    let cid = world.creatures.insert(CreatureKind::Player(player));
    world
        .map
        .register_creature_at(Position::new(100, 100, 7), cid);
    let mut cfg = crate::creature::MonsterAiConfig::default();
    cfg.armor = 0;
    cfg.defense = 0;
    let target =
        insert_monster_with_config(&mut world, "Rat", Position::new(103, 100, 7), 100, cfg);
    equip_bow_and_arrows(&mut world, cid, 50);

    // One Probe try reaches level 21.
    let profile = world.mechanics.profile;
    let per_try = profile.combat_skill_tries(world.config.rate_skill().unwrap_or(1.0));
    let idx = SkillNr::Distance.try_index();
    let need = {
        let p = world.creatures.player(cid).unwrap();
        crate::combat::math::req_skill_tries(
            &world.mechanics.hooks,
            idx as i32,
            21,
            profile.skill_tries.skill_base[idx],
            f64::from(p.vocation_profile.skill_multipliers[idx]),
            profile.skill_tries.min_level[idx],
        )
    };
    assert!(need >= per_try && per_try > 0);
    if let Some(p) = world.creatures.player_mut(cid) {
        p.skills.dist_tries = need - per_try;
        p.base.learning_points = 2;
    }

    // Distance 3 → `Diff = 45`. Pick a seed whose gate roll is exactly the new level:
    // level 20 fails the gate, level 21 passes and the 90% chance roll hits.
    let seed = (1..100_000u32)
        .find(|&s| {
            let rng = GlibcRngState::seed(s);
            rng.rand_mod(45) == 21 && rng.rand_mod(100) <= 90
        })
        .unwrap();
    world.seed_parity_rng(seed);
    world.clock.server_ms = 1000;
    world.player_ranged_attack_strike(cid, target);

    let p = world.creatures.player(cid).unwrap();
    assert!(p.skills.dist >= 21, "Probe try levels distance");
    // Hit → `GetAttackDamage` burns the second learning point.
    assert_ne!(
        p.base.learning_points, 1,
        "the gate rolled with the new level and hit"
    );
}

/// The original `TCreature::Damage` draws `GetArmorStrength` before the race immunity
/// check (byte-exact rebuild `crmain.c:733-767`): a `NoHit` target still costs one armor
/// draw, then plays `EFFECT_BLOCK_HIT`.
#[test]
fn immune_monster_hit_still_draws_armor_roll() {
    let mut world = minimal_world();
    let attacker = world.creatures.insert(CreatureKind::Player(sim_hero_player(
        "Hero",
        Position::new(100, 100, 7),
    )));
    let mut cfg = crate::creature::MonsterAiConfig::default();
    cfg.armor = 20;
    let target =
        insert_monster_with_config(&mut world, "Ghost", Position::new(101, 100, 7), 100, cfg);
    if let Some(CreatureKind::Monster(m)) = world.creatures.get_mut(target) {
        m.immunity_physical = true;
    }
    let draws_before = world.parity_rng.draw_count();
    let dealt = world.combat_execute_with_stimulus(
        Some(attacker),
        target,
        &CombatDamage {
            primary: (CombatType::Physical, -50),
            secondary: (CombatType::Physical, 0),
        },
        &CombatParams {
            armor: Some(20),
            ..CombatParams::default()
        },
    );
    assert_eq!(dealt, 0);
    assert_eq!(
        world.parity_rng.draw_count(),
        draws_before + 1,
        "one armor draw before the immunity block"
    );
    assert_eq!(
        world.creatures.get(target).map(|k| k.base().health),
        Some(100)
    );
}
