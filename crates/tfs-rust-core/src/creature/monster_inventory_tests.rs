use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use tfs_rust_common::ItemTypeId;

use slotmap::SlotMap;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{BloodType, CombatType};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monsters::{
    LootBlock, MAX_LOOTCHANCE, MonsterDefenses, MonsterOutfit, MonsterType, MonsterTypeFlags,
};
use tfs_rust_content::otb::ItemType;

use super::{
    DEFAULT_MONSTER_BAG_TYPE, ITEM_FULLSPLASH, ITEM_SMALLSPLASH, MonsterInventory,
    effective_monster_combat_stats,
};
use crate::combat::{CombatDamage, CombatParams};
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::inventory::{SLOTP_ARMOR, SLOTP_LEFT, SLOTP_RIGHT, WEAPON_SHIELD, WEAPON_SWORD};
use crate::item::Item;
use crate::test_support::{bag_item_type, insert_monster, pickup_item_type};
use crate::test_world::support::{ensure_walkable_tile, insert_player, minimal_world, test_player};

fn armor_item_type(server_id: ItemTypeId, armor: i32) -> ItemType {
    let mut it = pickup_item_type(server_id);
    it.armor = armor;
    it.slot_position = SLOTP_ARMOR;
    it
}

fn sword_item_type(server_id: ItemTypeId, attack: i32) -> ItemType {
    let mut it = pickup_item_type(server_id);
    it.weapon_type = WEAPON_SWORD;
    it.attack = attack;
    it
}

fn shield_item_type(server_id: ItemTypeId, defense: i32) -> ItemType {
    let mut it = pickup_item_type(server_id);
    it.weapon_type = WEAPON_SHIELD;
    it.defense = defense;
    it.slot_position = SLOTP_LEFT | SLOTP_RIGHT;
    it
}

fn beat_world(items: HashMap<ItemTypeId, ItemType>) -> GameWorld {
    let mut world = minimal_world();
    world.mechanics =
        crate::formulas::Mechanics::for_version(tfs_rust_common::ProtocolVersion::V772);
    world.items_db = Arc::new(ItemDatabase {
        items,
        client_to_server: HashMap::new(),
    });
    world
}

fn splash_item_type(server_id: ItemTypeId) -> ItemType {
    ItemType {
        id: server_id.get(),
        server_id: server_id.get(),
        group: ItemType::GROUP_SPLASH,
        flags: 1 << 13,
        always_on_top_order: 2,
        ..ItemType::default()
    }
}

fn bottom_blocker_type(server_id: ItemTypeId) -> ItemType {
    ItemType {
        id: server_id.get(),
        server_id: server_id.get(),
        flags: 1 << 0,
        allow_pickupable: true,
        always_on_top_order: 2,
        ..ItemType::default()
    }
}

fn splash_world() -> GameWorld {
    let mut items = HashMap::new();
    items.insert(ITEM_FULLSPLASH, splash_item_type(ITEM_FULLSPLASH));
    items.insert(ITEM_SMALLSPLASH, splash_item_type(ITEM_SMALLSPLASH));
    beat_world(items)
}

#[test]
fn item_decay_schedule_uses_seconds_to_ms_not_beat_units() {
    let mut items = HashMap::new();
    items.insert(
        1487u16,
        ItemType {
            decay_time: 200,
            decay_to: 1488,
            ..ItemType::default()
        },
    );
    let db = ItemDatabase {
        items: tfs_rust_content::items::key_by_item_type_id(items),
        client_to_server: HashMap::new(),
    };
    let (deadline, replace) = super::item_decay_schedule(&db, ItemTypeId(1487), 1_000);
    assert_eq!(deadline, 201_000, "200s → +200_000 ms from clock");
    assert_eq!(replace, Some(1488));

    let (missing_deadline, missing_replace) = super::item_decay_schedule(&db, ItemTypeId(9999), 0);
    assert_eq!(missing_deadline, 600_000, "unknown type defaults to 600s");
    assert_eq!(missing_replace, None);
}

fn insert_test_monster(world: &mut GameWorld, pos: Position) -> CreatureId {
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(150));
    insert_monster(world, "Rat", pos, 200)
}

#[test]
fn test_e6_equipped_armor_increases_armor() {
    let mut items = HashMap::new();
    items.insert(2464u16, armor_item_type(ItemTypeId(2464), 10));
    let mut world_items = SlotMap::<ItemId, Item>::with_key();
    let mut inv = MonsterInventory::default();
    let armor_id = world_items.insert(Item::new(2464, 1));
    // Slot 4 (armor) → equipment[3]
    inv.equipment[3] = Some(armor_id);

    let items_db = ItemDatabase {
        items: tfs_rust_content::items::key_by_item_type_id(items),
        client_to_server: HashMap::new(),
    };
    let (skill, attack, armor) =
        effective_monster_combat_stats(15, 7, 1, &inv, &world_items, &items_db);
    assert_eq!(skill, 15);
    assert_eq!(attack, 7);
    assert_eq!(armor, 11, "race armor 1 + equipped chain 10");
}

#[test]
fn test_e6_weapon_overrides_attack() {
    let mut items = HashMap::new();
    items.insert(2406u16, sword_item_type(ItemTypeId(2406), 25));
    let mut world_items = SlotMap::<ItemId, Item>::with_key();
    let mut inv = MonsterInventory::default();
    let sword_id = world_items.insert(Item::new(2406, 1));
    inv.equipment[4] = Some(sword_id);

    let items_db = ItemDatabase {
        items: tfs_rust_content::items::key_by_item_type_id(items),
        client_to_server: HashMap::new(),
    };
    let (_, attack, _) = effective_monster_combat_stats(15, 7, 1, &inv, &world_items, &items_db);
    assert_eq!(attack, 25);
}

#[test]
fn recompute_monster_combat_does_not_double_add_armor() {
    let mut world = beat_world(tfs_rust_content::items::key_by_item_type_id(HashMap::from(
        [(2464, armor_item_type(ItemTypeId(2464), 10))],
    )));
    let pos = Position::new(100, 100, 7);
    let monster = insert_test_monster(&mut world, pos);
    let armor_id = world.items.insert(Item::new(2464, 1));
    {
        let CreatureKind::Monster(m) = world.creatures.get_mut(monster).unwrap() else {
            panic!("expected monster");
        };
        m.race_armor = 20;
        m.armor = 20;
        m.race_defense = 5;
        m.defense = 5;
        m.race_melee_attack = 7;
        m.melee_attack = 7;
        m.race_melee_skill = 9;
        m.melee_skill = 9;
        m.inventory.equipment[3] = Some(armor_id);
    }
    world.recompute_monster_combat_from_equipment(monster);
    world.recompute_monster_combat_from_equipment(monster);
    let CreatureKind::Monster(m) = world.creatures.get(monster).unwrap() else {
        panic!("expected monster");
    };
    assert_eq!(m.race_armor, 20);
    assert_eq!(m.armor, 30, "race 20 + chain 10, not double-counted");
}

#[test]
fn monster_live_armor_and_defend_match_get_armor_strength_and_get_defend_value() {
    let mut sword = sword_item_type(ItemTypeId(2406), 25);
    sword.defense = 11;
    let mut world = beat_world(tfs_rust_content::items::key_by_item_type_id(HashMap::from(
        [
            (2464, armor_item_type(ItemTypeId(2464), 10)),
            (2406, sword),
            (2511, shield_item_type(ItemTypeId(2511), 25)),
        ],
    )));
    let pos = Position::new(100, 100, 7);
    let monster = insert_test_monster(&mut world, pos);
    {
        let CreatureKind::Monster(m) = world.creatures.get_mut(monster).unwrap() else {
            panic!("expected monster");
        };
        m.race_armor = 1;
        m.armor = 1;
        m.race_defense = 5;
        m.defense = 5;
        m.race_melee_skill = 15;
        m.melee_skill = 15;
    }

    assert_eq!(world.monster_get_armor_strength(monster), 1);
    assert_eq!(world.monster_get_defend_value(monster), (5, 15));

    let armor_id = world.items.insert(Item::new(2464, 1));
    {
        let CreatureKind::Monster(m) = world.creatures.get_mut(monster).unwrap() else {
            panic!("expected monster");
        };
        m.inventory.equipment[3] = Some(armor_id);
    }
    assert_eq!(world.monster_get_armor_strength(monster), 11);

    let sword_id = world.items.insert(Item::new(2406, 1));
    {
        let CreatureKind::Monster(m) = world.creatures.get_mut(monster).unwrap() else {
            panic!("expected monster");
        };
        // Right hand = slot 5 → equipment[4]
        m.inventory.equipment[4] = Some(sword_id);
    }
    assert_eq!(world.monster_get_defend_value(monster), (11, 15));

    let shield_id = world.items.insert(Item::new(2511, 1));
    {
        let CreatureKind::Monster(m) = world.creatures.get_mut(monster).unwrap() else {
            panic!("expected monster");
        };
        // Left hand = slot 6 → equipment[5]
        m.inventory.equipment[5] = Some(shield_id);
    }
    assert_eq!(world.monster_get_defend_value(monster), (25, 15));
    assert!(world.monster_has_shield(monster));

    let snap = world.melee_defense_snapshot_for(monster);
    assert_eq!(snap.armor, 11);
    assert_eq!(snap.defense_value, 25);
    assert_eq!(snap.defense_skill, 15);
    assert!(snap.has_shield);
}

fn rat_with_loot() -> MonsterType {
    MonsterType {
        name: "Rat".into(),
        filename: "rat.xml".into(),
        name_description: "a rat".into(),
        race: "blood".into(),
        experience: 5,
        carry_strength: None,
        speed: 27,
        health_now: 20,
        health_max: 20,
        outfit: MonsterOutfit {
            corpse_id: 2813,
            ..MonsterOutfit::default()
        },
        flags: MonsterTypeFlags::default(),
        mana_cost: 0,
        loot: vec![LootBlock {
            id: 2148,
            countmax: 4,
            chance: MAX_LOOTCHANCE,
            sub_type: 0,
            action_id: 0,
            text: String::new(),
            child_loot: Vec::new(),
        }],
        attack_spells: Vec::new(),
        defenses: MonsterDefenses {
            armor: Some(1),
            defense: Some(3),
            spells: Vec::new(),
            immunity_poison: false,
            immunity_fire: false,
            immunity_energy: false,
            immunity_life_drain: false,
            see_invisible: false,
            immunity_physical: false,
            immunity_paralyze: false,
            immunity_outfit: false,
            ..MonsterDefenses::default()
        },
        max_summons: 0,
        summons: Vec::new(),
        talk_texts: Vec::new(),
        events: Vec::new(),
    }
}

fn stackable_pickup_item_type(server_id: ItemTypeId) -> ItemType {
    let mut it = pickup_item_type(server_id);
    it.flags |= 1 << 7; // ItemType::FLAG_STACKABLE
    it
}

#[test]
fn test_e6_corpse_contains_spawn_loot() {
    let mut items = HashMap::new();
    items.insert(
        DEFAULT_MONSTER_BAG_TYPE,
        bag_item_type(DEFAULT_MONSTER_BAG_TYPE),
    );
    items.insert(
        ItemTypeId(2148u16),
        stackable_pickup_item_type(ItemTypeId(2148)),
    );
    items.insert(ItemTypeId(2813u16), {
        let mut c = bag_item_type(ItemTypeId(2813));
        c.xml_attributes.insert("containersize".into(), "5".into());
        c
    });
    let mut world = beat_world(items);
    world.seed_parity_rng(42);

    let pos = Position::new(100, 100, 7);
    let monster = insert_test_monster(&mut world, pos);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.corpse_id = ItemTypeId(2813);
    }

    world.roll_monster_spawn_loot(monster, &rat_with_loot().loot);

    let inventory = world
        .creatures
        .get(monster)
        .and_then(|k| match k {
            CreatureKind::Monster(m) => Some(m.inventory.clone()),
            _ => None,
        })
        .expect("monster");

    // Gold coins are stackable, not weapons — they must not create a bag.
    // In the decompile they would fill an empty hand slot via `CreateAtCreature`
    // (`crnonpl.cc:2081`) and then be moved into the corpse.
    assert!(
        inventory.bag().is_none(),
        "stackable gold loot must not leave a bag"
    );
    let has_gold = inventory.equipment.iter().any(|s| s.is_some());
    assert!(
        has_gold,
        "guaranteed gold loot must be stored on the monster"
    );

    world.drop_monster_corpse(
        pos,
        ItemTypeId(2813),
        tfs_rust_common::enums::BloodType::Blood,
        &inventory,
    );

    let tile = world.map.get_tile(pos).expect("tile");
    let corpse_item_id = tile
        .body()
        .down_items()
        .iter()
        .find(|id| {
            world
                .items
                .get(**id)
                .is_some_and(|i| i.item_type == ItemTypeId(2813))
        })
        .copied()
        .expect("corpse on tile");

    let snapshot: BTreeSet<_> = inventory.equipment.iter().copied().flatten().collect();

    world.hydrate_container_if_needed(corpse_item_id);
    let cont = world
        .container_registry
        .get(corpse_item_id)
        .expect("corpse container");
    let corpse_ids: BTreeSet<_> = cont.items.iter().copied().collect();
    assert_eq!(
        corpse_ids, snapshot,
        "corpse ItemIds must equal the spawn inventory snapshot (identity move, not regenerate)"
    );
}

/// Loot that fits nowhere falls onto the monster's tile, merges into a matching
/// cumulative pile and `TMonster::TMonster` deletes the merged pile
/// (crnonpl.cc:2089-2093, operate.cc `Create` merge with top object).
#[test]
fn spawn_loot_falling_onto_a_pile_deletes_the_pile() {
    let mut items = HashMap::new();
    items.insert(
        DEFAULT_MONSTER_BAG_TYPE,
        bag_item_type(DEFAULT_MONSTER_BAG_TYPE),
    );
    let mut gold = stackable_pickup_item_type(ItemTypeId(2148));
    gold.weight = 10;
    items.insert(ItemTypeId(2148u16), gold);
    let mut world = beat_world(items);
    world.seed_parity_rng(42);

    let pos = Position::new(100, 100, 7);
    let monster = insert_test_monster(&mut world, pos);
    let pile = world.items.insert(crate::item::Item::new(2148, 10));
    world
        .internal_add_item_to_tile(pos, pile, crate::cylinder::CylinderFlags::NO_LIMIT)
        .expect("pile on tile");
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.carry_strength = Some(0);
    }

    world.roll_monster_spawn_loot(monster, &rat_with_loot().loot);

    assert!(
        world.items.get(pile).is_none(),
        "the merged pile must be deleted"
    );
}

#[test]
fn test_e6_summon_spawns_without_loot() {
    let mut items = HashMap::new();
    items.insert(
        DEFAULT_MONSTER_BAG_TYPE,
        bag_item_type(DEFAULT_MONSTER_BAG_TYPE),
    );
    items.insert(
        ItemTypeId(2148u16),
        stackable_pickup_item_type(ItemTypeId(2148)),
    );
    let mut world = beat_world(items);
    world.seed_parity_rng(99);

    let pos = Position::new(100, 100, 7);
    let player = insert_player(&mut world, test_player("Hero", pos));
    let monster = insert_test_monster(&mut world, pos);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.base.master = Some(player);
    }

    world.roll_monster_spawn_loot(monster, &rat_with_loot().loot);

    let Some(CreatureKind::Monster(m)) = world.creatures.get(monster) else {
        panic!("monster")
    };
    assert!(m.inventory.equipment.iter().all(|s| s.is_none()));
}

#[test]
fn test_e6_rat_experience_on_death() {
    let mut world = beat_world(HashMap::new());
    let pos = Position::new(100, 100, 7);
    let player = insert_player(&mut world, test_player("Hero", pos));
    let exp_before = match world.creatures.get(player) {
        Some(CreatureKind::Player(p)) => p.experience,
        _ => 0,
    };

    let monster = insert_test_monster(&mut world, pos);
    if let Some(m) = world.creatures.monster_mut(monster) {
        m.experience = 5;
    }

    let applied = world.combat_execute_with_stimulus(
        Some(player),
        monster,
        &CombatDamage {
            primary: (CombatType::Physical, -100),
            secondary: (CombatType::Physical, 0),
        },
        &CombatParams::default(),
    );
    assert!(applied > 0, "lethal hit must apply");
    world.process_creatures();
    assert!(
        world.creatures.get(monster).is_none(),
        "monster must be removed after ProcessCreatures destructor"
    );

    let exp_after = match world.creatures.get(player) {
        Some(CreatureKind::Player(p)) => p.experience,
        _ => 0,
    };
    assert_eq!(
        exp_after.saturating_sub(exp_before),
        5,
        "rat race experience=5 must grant to sole killer"
    );
}

/// Death pool replaces hit splatter — 772 `CreatePool` (`operate.cc:2596-2629`).
#[test]
fn death_pool_replaces_hit_splatter_on_tile() {
    let mut world = splash_world();
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let victim = insert_test_monster(&mut world, pos);

    let blood = world.creature_blood_type(victim);
    world.create_blood_pool(blood, pos);

    let after_hit: BTreeSet<u16> = world
        .map
        .get_tile(pos)
        .into_iter()
        .flat_map(|t| {
            t.body()
                .top_items()
                .iter()
                .chain(t.body().down_items().iter())
        })
        .filter_map(|&iid| world.items.get(iid).map(|it| it.item_type.get()))
        .collect();
    assert!(
        after_hit.contains(&ITEM_SMALLSPLASH.get()),
        "physical hit must leave small splatter"
    );
    assert!(
        !after_hit.contains(&ITEM_FULLSPLASH.get()),
        "death pool must not exist before kill"
    );

    world.create_death_blood_pool(pos, BloodType::Blood);

    let after_death: BTreeSet<u16> = world
        .map
        .get_tile(pos)
        .into_iter()
        .flat_map(|t| {
            t.body()
                .top_items()
                .iter()
                .chain(t.body().down_items().iter())
        })
        .filter_map(|&iid| world.items.get(iid).map(|it| it.item_type.get()))
        .collect();
    assert!(
        after_death.contains(&ITEM_FULLSPLASH.get()),
        "death pool must be placed on the tile"
    );
    assert!(
        !after_death.contains(&ITEM_SMALLSPLASH.get()),
        "CreatePool must replace hit splatter with death pool"
    );
}

/// CreatePool NOROOM when a Bottom non-pool (table) occupies the tile.
#[test]
fn create_liquid_splash_aborts_on_bottom_non_pool() {
    let mut items = HashMap::new();
    items.insert(ITEM_SMALLSPLASH, splash_item_type(ITEM_SMALLSPLASH));
    items.insert(ItemTypeId(1622u16), bottom_blocker_type(ItemTypeId(1622)));
    let mut world = beat_world(items);
    let pos = Position::new(100, 100, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let table_id = world.items.insert(Item::new(1622, 1));
    if let Some(tile) = world.map.get_tile_mut(pos) {
        tile.add_item(table_id);
    }
    let items_before = world.items.len();
    world.create_liquid_splash(pos, ITEM_SMALLSPLASH.get(), 5);
    assert_eq!(world.items.len(), items_before);
    let body = world.map.get_tile(pos).unwrap().body();
    assert_eq!(body.down_items(), &[table_id]);
    assert!(body.top_items().is_empty());
}

#[test]
fn create_liquid_splash_missing_tile_does_not_leak() {
    let mut world = splash_world();
    let pos = Position::new(100, 100, 7);
    let items_before = world.items.len();
    let decay_before = world.decay.live_count();
    world.create_liquid_splash(pos, ITEM_SMALLSPLASH.get(), 5);
    assert_eq!(world.items.len(), items_before);
    assert_eq!(world.decay.live_count(), decay_before);
}
