use super::*;
use crate::creature::CreatureKind;
use crate::item::Item;
use crate::test_support::minimal_world;
use crate::tile::Tile;
use tfs_rust_common::ItemTypeId;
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

fn place_on_tile(world: &mut GameWorld, pos: Position, type_id: ItemTypeId) -> ItemId {
    world.map.insert_tile(pos, Tile::empty_normal());
    let iid = world.items.insert(Item::new_single(type_id));
    world.map.get_tile_mut(pos).expect("tile").add_item(iid);
    if let Some(item) = world.items.get_mut(iid) {
        item.parent = Some(crate::cylinder::Cylinder::Tile { pos });
    }
    iid
}

#[test]
fn start_decay_schedules_deadline_from_typed_duration() {
    let mut world = minimal_world();
    // This test covers the optional server-millisecond decay clock (`decayClock = "serverMs"`).
    world.mechanics.profile.decay_clock = crate::formulas::DecayClockModel::ServerMilliseconds;
    world.clock.server_ms = 10_000;
    let mut it = ItemType::default();
    it.decay_time = 200;
    it.decay_to = 1488;
    register_type(&mut world, ItemTypeId(1487), it);

    let iid = world.items.insert(Item::new_single(1487));
    world.start_decay(iid);

    assert_eq!(
        world.items.get(iid).map(|i| i.decaying()),
        Some(DecayState::True)
    );
    assert_eq!(
        world.decay.remaining_ms(iid, world.clock.server_ms),
        Some(200_000)
    );
}

#[test]
fn instance_decay_without_type_duration_transforms() {
    let mut world = minimal_world();
    // This test covers the optional server-millisecond decay clock (`decayClock = "serverMs"`).
    world.mechanics.profile.decay_clock = crate::formulas::DecayClockModel::ServerMilliseconds;
    world.clock.server_ms = 1_000;

    let mut on = ItemType::default();
    on.decay_time = 0;
    on.decay_to = -1;
    register_type(&mut world, ItemTypeId(2773), on);
    register_type(&mut world, ItemTypeId(2772), ItemType::default());

    let pos = Position::new(10, 10, 7);
    let iid = place_on_tile(&mut world, pos, ItemTypeId(2773));
    assert!(!world.can_decay(iid));
    assert!(
        !world
            .game_is_decaying_item_in_position(pos, ItemTypeId(2773))
            .unwrap()
    );

    assert!(world.set_item_decay(iid, 240, 2772));
    assert!(
        world
            .game_is_decaying_item_in_position(pos, ItemTypeId(2773))
            .unwrap()
    );
    assert_eq!(
        world.decay.remaining_ms(iid, world.clock.server_ms),
        Some(240_000)
    );

    let plain_pos = Position::new(11, 10, 7);
    let plain = place_on_tile(&mut world, plain_pos, ItemTypeId(2773));
    assert!(!world.can_decay(plain));
    assert!(
        !world
            .game_is_decaying_item_in_position(plain_pos, ItemTypeId(2773))
            .unwrap()
    );

    let expired = world.decay.tick(world.clock.server_ms + 240_000);
    assert_eq!(expired.len(), 1);
    world.process_decay_expiry(&expired);
    assert_eq!(
        world.items.get(iid).map(|i| i.item_type),
        Some(ItemTypeId(2772))
    );
    assert!(
        !world
            .game_is_decaying_item_in_position(pos, ItemTypeId(2773))
            .unwrap()
    );
}

#[test]
fn can_decay_false_with_unique_id() {
    let mut world = minimal_world();
    let mut it = ItemType::default();
    it.decay_time = 100;
    it.decay_to = 0;
    register_type(&mut world, ItemTypeId(1000), it);

    let iid = world.items.insert(Item::new_single(1000));
    if let Some(item) = world.items.get_mut(iid) {
        item.set_unique_id(42);
    }
    assert!(!world.can_decay(iid));
    world.start_decay(iid);
    assert!(
        world
            .decay
            .remaining_ms(iid, world.clock.server_ms)
            .is_none()
    );
}

#[test]
fn tile_item_decays_to_next_type_and_reschedules() {
    let mut world = minimal_world();
    // This test covers the optional server-millisecond decay clock (`decayClock = "serverMs"`).
    world.mechanics.profile.decay_clock = crate::formulas::DecayClockModel::ServerMilliseconds;
    world.clock.server_ms = 1_000;

    let mut stage1 = ItemType::default();
    stage1.decay_time = 10;
    stage1.decay_to = 2810;
    register_type(&mut world, ItemTypeId(2806), stage1);

    let mut stage2 = ItemType::default();
    stage2.decay_time = 20;
    stage2.decay_to = 0;
    register_type(&mut world, ItemTypeId(2810), stage2);

    let pos = Position::new(50, 50, 7);
    let iid = place_on_tile(&mut world, pos, ItemTypeId(2806));
    world.start_decay(iid);

    let expired = world.decay.tick(world.clock.server_ms + 10_000);
    assert_eq!(expired.len(), 1);
    world.process_decay_expiry(&expired);

    assert_eq!(
        world.items.get(iid).map(|i| i.item_type),
        Some(ItemTypeId(2810))
    );
    assert!(
        world.map.get_tile(pos).is_some_and(|t| t.has_item(iid)),
        "transformed item remains on tile"
    );
    assert_eq!(
        world.decay.remaining_ms(iid, world.clock.server_ms),
        Some(20_000)
    );
}

#[test]
fn tile_item_decayto_zero_removes() {
    let mut world = minimal_world();
    world.clock.server_ms = 1_000;

    let mut it = ItemType::default();
    it.decay_time = 5;
    it.decay_to = 0;
    register_type(&mut world, ItemTypeId(1490), it);

    let pos = Position::new(51, 51, 7);
    let iid = place_on_tile(&mut world, pos, ItemTypeId(1490));
    world.start_decay(iid);

    let expired = world.decay.tick(world.clock.server_ms + 5_000);
    world.process_decay_expiry(&expired);

    assert!(world.items.get(iid).is_none());
    assert!(world.map.get_tile(pos).is_none_or(|t| !t.has_item(iid)));
}

#[test]
fn stopduration_pause_keeps_remaining_unscheduled() {
    let mut world = minimal_world();
    // This test covers the optional server-millisecond decay clock (`decayClock = "serverMs"`).
    world.mechanics.profile.decay_clock = crate::formulas::DecayClockModel::ServerMilliseconds;
    world.clock.server_ms = 5_000;

    let mut lit = ItemType::default();
    lit.decay_time = 3000;
    lit.decay_to = 2041;
    register_type(&mut world, ItemTypeId(2042), lit);

    let mut unlit = ItemType::default();
    unlit.stop_time = true;
    unlit.decay_time = 0;
    unlit.decay_to = -1;
    register_type(&mut world, ItemTypeId(2041), unlit);

    let iid = world.items.insert(Item::new_single(2042));
    world.start_decay(iid);
    // Burn 1000ms of the 3000s lamp.
    world.clock.server_ms = 6_000;
    let before = world
        .decay
        .remaining_ms(iid, world.clock.server_ms)
        .unwrap();
    assert!(before < 3_000_000);

    world.change_item_type(iid, ItemTypeId(2041));
    assert_eq!(
        world.items.get(iid).map(|i| i.item_type),
        Some(ItemTypeId(2041))
    );
    assert_eq!(
        world.items.get(iid).map(|i| i.decaying()),
        Some(DecayState::False)
    );
    assert!(
        world
            .decay
            .remaining_ms(iid, world.clock.server_ms)
            .is_none()
    );
    let kept = world.item_duration_raw_ms(iid) as u64;
    assert_eq!(kept, before);
}

#[test]
fn stopduration_resume_restarts_with_remaining() {
    let mut world = minimal_world();
    // This test covers the optional server-millisecond decay clock (`decayClock = "serverMs"`).
    world.mechanics.profile.decay_clock = crate::formulas::DecayClockModel::ServerMilliseconds;
    world.clock.server_ms = 1_000;

    let mut lit = ItemType::default();
    lit.decay_time = 100;
    lit.decay_to = 0;
    register_type(&mut world, ItemTypeId(2042), lit);

    let mut unlit = ItemType::default();
    unlit.stop_time = true;
    register_type(&mut world, ItemTypeId(2041), unlit);

    let iid = world.items.insert(Item::new_single(2042));
    if let Some(item) = world.items.get_mut(iid) {
        item.set_duration(40_000);
    }
    world.start_decay(iid);
    world.clock.server_ms = 11_000; // 10s elapsed → 30s left
    world.change_item_type(iid, ItemTypeId(2041));
    let paused = world.item_duration_raw_ms(iid);
    assert_eq!(paused, 30_000);

    world.change_item_type(iid, ItemTypeId(2042));
    assert_eq!(
        world.items.get(iid).map(|i| i.decaying()),
        Some(DecayState::True)
    );
    assert_eq!(
        world.decay.remaining_ms(iid, world.clock.server_ms),
        Some(30_000)
    );
}

#[test]
fn stop_decay_returns_item_ms_under_round_clock() {
    use crate::formulas::DecayClockModel;

    let mut world = minimal_world();
    world.mechanics.profile.decay_clock = DecayClockModel::RoundNumber;
    world.clock.round_nr = 100;

    let mut lit = ItemType::default();
    lit.decay_time = 30; // 30s → 30 rounds on schedule
    lit.decay_to = 2041;
    register_type(&mut world, ItemTypeId(2042), lit);

    let mut unlit = ItemType::default();
    unlit.stop_time = true;
    register_type(&mut world, ItemTypeId(2041), unlit);

    let iid = world.items.insert(Item::new_single(2042));
    world.start_decay(iid);
    world.clock.round_nr = 110; // 10 rounds elapsed → 20s left
    assert_eq!(
        world.stop_decay(iid),
        20_000,
        "stop_decay must return item ms, not rounds"
    );
    assert_eq!(world.item_duration_raw_ms(iid), 20_000);

    // Resume path via change_item_type must keep item-ms (not raw rounds).
    if let Some(item) = world.items.get_mut(iid) {
        item.set_duration(20_000);
    }
    world.start_decay(iid);
    world.clock.round_nr = 110;
    world.change_item_type(iid, ItemTypeId(2041));
    assert_eq!(world.item_duration_raw_ms(iid), 20_000);
}

#[test]
fn expire_stop_at_due_round_stores_one_round() {
    use crate::formulas::DecayClockModel;

    let mut world = minimal_world();
    world.mechanics.profile.decay_clock = DecayClockModel::RoundNumber;
    world.clock.round_nr = 100;

    let mut lit = ItemType::default();
    lit.decay_time = 30;
    lit.decay_to = 2041;
    register_type(&mut world, ItemTypeId(2042), lit);

    let mut unlit = ItemType::default();
    unlit.stop_time = true;
    register_type(&mut world, ItemTypeId(2041), unlit);

    let iid = world.items.insert(Item::new_single(2042));
    world.start_decay(iid);
    world.clock.round_nr = 130;
    let expired = world.decay.tick(world.decay_clock_now());
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].1.saved_remaining, 1);
    world.process_decay_expiry(&expired);
    assert_eq!(
        world.item_duration_raw_ms(iid),
        1000,
        "due-round CronInfo is 1 round, not a full decayTime"
    );

    world.change_item_type(iid, ItemTypeId(2042));
    assert_eq!(
        world.item_decay_remaining_ms(iid),
        Some(1_000),
        "resume arms the saved remainder"
    );
}

/// `ChangeObject` (`map.cc`): only an `EXPIRESTOP` type hands its time on. A tree out of its
/// package, or a body cut with a knife, has the whole time of its new type.
#[test]
fn a_decaying_thing_that_becomes_another_one_starts_over() {
    let mut world = minimal_world();
    world.mechanics.profile.decay_clock = crate::formulas::DecayClockModel::RoundNumber;
    for (id, seconds) in [(2812, 21_600), (2986, 100)] {
        let mut kind = ItemType::default();
        kind.decay_time = seconds;
        kind.decay_to = 0;
        register_type(&mut world, ItemTypeId(id), kind);
    }
    let iid = world.items.insert(Item::new_single(2812));
    world.start_decay(iid);
    world.clock.round_nr += 1000;
    world.change_item_type(iid, ItemTypeId(2986));
    assert_eq!(world.item_decay_remaining_ms(iid), Some(100_000));
}

#[test]
fn item_decay_remaining_ms_uses_round_clock() {
    use crate::formulas::DecayClockModel;

    let mut world = minimal_world();
    world.mechanics.profile.decay_clock = DecayClockModel::RoundNumber;
    world.clock.round_nr = 100;
    world.clock.server_ms = 50_000; // must not be used as heap "now"

    let mut it = ItemType::default();
    it.decay_time = 30;
    it.decay_to = 0;
    register_type(&mut world, ItemTypeId(1490), it);

    let iid = world.items.insert(Item::new_single(1490));
    world.start_decay(iid);
    world.clock.round_nr = 110;
    assert_eq!(
        world.item_decay_remaining_ms(iid),
        Some(20_000),
        "look/save helper must convert rounds → item ms"
    );
    // Bug shape: querying with server_ms would yield 0 / nonsense.
    assert_eq!(
        world.decay.remaining_ms(iid, world.clock.server_ms),
        Some(1),
        "sanity: raw heap query with server_ms is the CronInfo floor, not 20s"
    );
}

#[test]
fn tile_add_schedules_decaying_type() {
    use crate::cylinder::CylinderFlags;

    let mut world = minimal_world();
    // This test covers the optional server-millisecond decay clock (`decayClock = "serverMs"`).
    world.mechanics.profile.decay_clock = crate::formulas::DecayClockModel::ServerMilliseconds;
    world.clock.server_ms = 2_000;

    let mut it = ItemType::default();
    it.decay_time = 200;
    it.decay_to = 1488;
    register_type(&mut world, ItemTypeId(1487), it);

    let pos = Position::new(60, 60, 7);
    world.map.insert_tile(pos, Tile::empty_normal());
    let iid = world.items.insert(Item::new_single(1487));
    let placed = world
        .internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT)
        .expect("add");
    assert_eq!(placed, iid);
    assert_eq!(
        world.decay.remaining_ms(iid, world.clock.server_ms),
        Some(200_000)
    );
}

#[test]
fn tile_remove_cancels_decay() {
    use crate::cylinder::CylinderFlags;

    let mut world = minimal_world();
    world.clock.server_ms = 2_000;

    let mut it = ItemType::default();
    it.decay_time = 50;
    it.decay_to = 0;
    register_type(&mut world, ItemTypeId(1490), it);

    let pos = Position::new(61, 61, 7);
    world.map.insert_tile(pos, Tile::empty_normal());
    let iid = world.items.insert(Item::new_single(1490));
    world
        .internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT)
        .expect("add");
    assert!(
        world
            .decay
            .remaining_ms(iid, world.clock.server_ms)
            .is_some()
    );

    world
        .internal_remove_item_from_tile(pos, iid, u16::MAX)
        .expect("remove");
    assert!(
        world
            .decay
            .remaining_ms(iid, world.clock.server_ms)
            .is_none()
    );
    assert!(world.items.get(iid).is_none());
}

#[test]
fn can_decay_false_with_quest_action_id() {
    let mut world = minimal_world();
    let mut it = ItemType::default();
    it.decay_time = 100;
    it.decay_to = 0;
    register_type(&mut world, ItemTypeId(1001), it);

    let iid = world.items.insert(Item::new_single(1001));
    if let Some(item) = world.items.get_mut(iid) {
        item.set_action_id(1500);
    }
    assert!(!world.can_decay(iid));
}

/// A depot nobody has loaded keeps its objects off the cron (`moveuse.c:1067`).
#[test]
fn can_decay_false_inside_unloaded_depot() {
    use crate::test_world::support::{insert_player, test_player};

    let mut world = minimal_world();
    let mut it = ItemType::default();
    it.decay_time = 100;
    it.decay_to = 0;
    register_type(&mut world, ItemTypeId(2169), it);

    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("depot_decay", pos));
    let chest = world
        .player_get_depot_chest(cid, 1, true)
        .expect("depot chest");
    let iid = world.items.insert(Item::new_single(2169));
    if let Some(cont) = world.container_registry.get_mut(chest) {
        let _ = cont.add_item(iid);
    }
    if let Some(item) = world.items.get_mut(iid) {
        item.parent = Some(crate::cylinder::Cylinder::Container {
            item_id: chest,
            index: crate::cylinder::INDEX_WHEREEVER,
        });
    }
    assert!(!world.can_decay(iid));
    world.start_decay(iid);
    assert!(
        world
            .decay
            .remaining_ms(iid, world.clock.server_ms)
            .is_none()
    );
}

#[test]
fn corpse_empty_trims_excess_before_stage_transform() {
    use crate::container::Container;
    use std::collections::HashMap;

    let mut world = minimal_world();
    world.clock.server_ms = 1_000;

    let mut stage1 = ItemType::default();
    stage1.group = ItemType::GROUP_CONTAINER;
    stage1.max_items = 7;
    stage1.decay_time = 10;
    stage1.decay_to = 2810;
    stage1.xml_attributes = HashMap::from([("corpsetype".into(), "blood".into())]);
    register_type(&mut world, ItemTypeId(2806), stage1);

    let mut stage2 = ItemType::default();
    stage2.group = ItemType::GROUP_CONTAINER;
    stage2.max_items = 3;
    stage2.decay_time = 20;
    stage2.decay_to = 0;
    stage2.xml_attributes = HashMap::from([("corpsetype".into(), "blood".into())]);
    register_type(&mut world, ItemTypeId(2810), stage2);

    let pos = Position::new(70, 70, 7);
    let corpse = place_on_tile(&mut world, pos, ItemTypeId(2806));
    world.container_registry.register(Container::new(corpse, 7));

    let mut loot_ids = Vec::new();
    for _ in 0..5 {
        let loot = world.items.insert(Item::new_single(2148));
        if let Some(cont) = world.container_registry.get_mut(corpse) {
            let _ = cont.add_item(loot);
        }
        loot_ids.push(loot);
    }

    world.start_decay(corpse);
    let expired = world.decay.tick(world.clock.server_ms + 10_000);
    world.process_decay_expiry(&expired);

    assert_eq!(
        world.items.get(corpse).map(|i| i.item_type),
        Some(ItemTypeId(2810))
    );
    let remaining = world
        .container_registry
        .get(corpse)
        .map_or(0, |c| c.items.len());
    assert_eq!(remaining, 3);
    // First two children destroyed (Empty walks from front).
    assert!(world.items.get(loot_ids[0]).is_none());
    assert!(world.items.get(loot_ids[1]).is_none());
    assert!(world.items.get(loot_ids[2]).is_some());
}

#[test]
fn non_corpse_empty_moves_excess_to_tile() {
    use crate::container::Container;

    let mut world = minimal_world();
    world.clock.server_ms = 1_000;

    let mut bag = ItemType::default();
    bag.group = ItemType::GROUP_CONTAINER;
    bag.max_items = 5;
    bag.decay_time = 5;
    bag.decay_to = 0;
    register_type(&mut world, ItemTypeId(1988), bag);

    let pos = Position::new(71, 71, 7);
    let bag_id = place_on_tile(&mut world, pos, ItemTypeId(1988));
    world.container_registry.register(Container::new(bag_id, 5));

    let loot = world.items.insert(Item::new_single(2148));
    if let Some(cont) = world.container_registry.get_mut(bag_id) {
        let _ = cont.add_item(loot);
    }

    world.start_decay(bag_id);
    let expired = world.decay.tick(world.clock.server_ms + 5_000);
    world.process_decay_expiry(&expired);

    assert!(world.items.get(bag_id).is_none());
    assert!(
        world.map.get_tile(pos).is_some_and(|t| t.has_item(loot)),
        "loot moved to tile before bag removed"
    );
}

#[test]
fn field_expire_transforms_via_cron() {
    use crate::cylinder::CylinderFlags;

    let mut world = minimal_world();
    world.clock.server_ms = 1_000;

    let mut fire = ItemType::default();
    fire.decay_time = 200;
    fire.decay_to = 1488;
    register_type(&mut world, ItemTypeId(1487), fire);

    let mut mid = ItemType::default();
    mid.decay_time = 200;
    mid.decay_to = 0;
    register_type(&mut world, ItemTypeId(1488), mid);

    let pos = Position::new(72, 72, 7);
    world.map.insert_tile(pos, Tile::empty_normal());
    let iid = world.items.insert(Item::new_single(1487));
    world
        .internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT)
        .expect("add field");

    let expired = world.decay.tick(world.clock.server_ms + 200_000);
    world.process_decay_expiry(&expired);

    assert_eq!(
        world.items.get(iid).map(|i| i.item_type),
        Some(ItemTypeId(1488))
    );
    assert!(
        world
            .decay
            .remaining_ms(iid, world.clock.server_ms)
            .is_some()
    );
}

#[test]
fn equipped_decay_strips_abilities_via_parent() {
    use crate::inventory::InventorySlot;
    use crate::test_world::support::{insert_player, test_player};
    use tfs_rust_content::item_abilities::ItemAbilities;

    let mut world = minimal_world();
    world.clock.server_ms = 1_000;
    let pos = Position::new(80, 80, 7);
    let cid = insert_player(&mut world, test_player("ring_decay", pos));
    let slot = InventorySlot::Ring as u8;

    let mut ring = ItemType::default();
    ring.slot_position = 1 << 8;
    ring.decay_time = 10;
    ring.decay_to = 0;
    let mut abl = ItemAbilities::default();
    abl.speed = 15;
    ring.abilities = abl;
    register_type(&mut world, ItemTypeId(2169), ring);

    let iid = world.items.insert(Item::new_single(2169));
    if let Some(p) = world.creatures.player_mut(cid) {
        let idx = crate::inventory::slot_to_array_index(slot).expect("slot");
        p.equipment_slots[idx] = Some(iid);
    }
    if let Some(item) = world.items.get_mut(iid) {
        item.parent = Some(crate::cylinder::Cylinder::Inventory {
            player_id: cid,
            slot,
        });
    }
    world.apply_equip_item_abilities(cid, iid, slot);
    assert_eq!(
        match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.base.var_speed,
            _ => panic!("player"),
        },
        30
    );

    world.start_decay(iid);
    let expired = world.decay.tick(world.clock.server_ms + 10_000);
    assert_eq!(expired.len(), 1);
    world.process_decay_expiry(&expired);

    assert!(world.items.get(iid).is_none());
    assert_eq!(
        match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.base.var_speed,
            _ => panic!("player"),
        },
        0,
        "equip abilities stripped via parent cylinder, not owner scan"
    );
}

#[test]
fn decay_burst_processes_many_expiries() {
    let mut world = minimal_world();
    world.clock.server_ms = 1_000;

    let mut it = ItemType::default();
    it.decay_time = 5;
    it.decay_to = 0;
    register_type(&mut world, ItemTypeId(1490), it);

    let mut ids = Vec::new();
    for i in 0..12 {
        let pos = Position::new(90 + i, 90, 7);
        let iid = place_on_tile(&mut world, pos, ItemTypeId(1490));
        world.start_decay(iid);
        ids.push(iid);
    }

    let expired = world.decay.tick(world.clock.server_ms + 5_000);
    assert_eq!(expired.len(), 12);
    world.process_decay_expiry(&expired);

    for iid in ids {
        assert!(world.items.get(iid).is_none(), "burst item removed");
    }
}

/// Audit #5 full-scale: thousands of tile expiries with wall-time bound.
#[test]
fn decay_burst_thousands_bounded_wall_time() {
    use std::time::Instant;

    let mut world = minimal_world();
    world.clock.server_ms = 1_000;

    let mut it = ItemType::default();
    it.decay_time = 5;
    it.decay_to = 0;
    register_type(&mut world, ItemTypeId(1490), it);

    const N: usize = 2_000;
    let mut ids = Vec::with_capacity(N);
    for i in 0..N {
        let x = 50 + (i % 200) as u16;
        let y = 50 + (i / 200) as u16;
        let pos = Position::new(x, y, 7);
        let iid = place_on_tile(&mut world, pos, ItemTypeId(1490));
        world.start_decay(iid);
        ids.push(iid);
    }

    let start = Instant::now();
    let expired = world.decay.tick(world.clock.server_ms + 5_000);
    assert_eq!(expired.len(), N);
    world.process_decay_expiry(&expired);
    let elapsed = start.elapsed();

    for iid in &ids {
        assert!(world.items.get(*iid).is_none(), "burst item removed");
    }
    assert!(
        elapsed.as_secs() < 5,
        "2k decay burst must finish in <5s (took {elapsed:?})"
    );
}

#[test]
fn corpse_empty_remainder_zero_destroys_all_loot() {
    use crate::container::Container;
    use std::collections::HashMap;

    let mut world = minimal_world();
    world.clock.server_ms = 1_000;

    let mut stage1 = ItemType::default();
    stage1.group = ItemType::GROUP_CONTAINER;
    stage1.max_items = 7;
    stage1.decay_time = 10;
    stage1.decay_to = 2148;
    stage1.xml_attributes = HashMap::from([("corpsetype".into(), "blood".into())]);
    register_type(&mut world, ItemTypeId(2806), stage1);

    let mut coin = ItemType::default();
    coin.decay_time = 0;
    coin.decay_to = -1;
    register_type(&mut world, ItemTypeId(2148), coin);

    let pos = Position::new(75, 75, 7);
    let corpse = place_on_tile(&mut world, pos, ItemTypeId(2806));
    world.container_registry.register(Container::new(corpse, 7));

    let mut loot_ids = Vec::new();
    for _ in 0..5 {
        let loot = world.items.insert(Item::new_single(2148));
        if let Some(cont) = world.container_registry.get_mut(corpse) {
            let _ = cont.add_item(loot);
        }
        if let Some(item) = world.items.get_mut(loot) {
            item.parent = Some(crate::cylinder::Cylinder::Container {
                item_id: corpse,
                index: crate::cylinder::INDEX_WHEREEVER,
            });
        }
        loot_ids.push(loot);
    }

    world.start_decay(corpse);
    let expired = world.decay.tick(world.clock.server_ms + 10_000);
    world.process_decay_expiry(&expired);

    assert_eq!(
        world.items.get(corpse).map(|i| i.item_type),
        Some(ItemTypeId(2148))
    );
    assert!(
        world
            .container_registry
            .get(corpse)
            .is_none_or(|c| c.items.is_empty()),
        "remainder==0 fast path clears all corpse loot"
    );
    for loot in loot_ids {
        assert!(world.items.get(loot).is_none());
    }
}

/// Phase 2 doors: closed→open transform must clear `BLOCKSOLID` so the tile is walkable.
/// C++ `Tile::updateThing` — `resetTileFlags` + `setTileFlags` (`tile.cpp:963-966`).
#[test]
fn transform_door_updates_blocksolid_tile_flag() {
    use crate::cylinder::CylinderFlags;
    use crate::tile::flags;

    let mut world = minimal_world();
    const CLOSED: ItemTypeId = ItemTypeId(9101);
    const OPEN: ItemTypeId = ItemTypeId(9102);

    let mut closed = ItemType::default();
    closed.block_solid_override = Some(true);
    closed.moveable_override = Some(false);
    register_type(&mut world, CLOSED, closed);

    let mut open = ItemType::default();
    open.block_solid_override = Some(false);
    open.moveable_override = Some(false);
    register_type(&mut world, OPEN, open);

    let pos = Position::new(50, 50, 7);
    world.map.insert_tile(pos, Tile::empty_normal());
    if let Some(tile) = world.map.get_tile_mut(pos) {
        tile.body_mut().ground = Some(ItemTypeId(100));
    }

    let iid = world.items.insert(Item::new_single(CLOSED));
    world
        .internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT)
        .expect("place closed door");

    assert_ne!(
        world.map.get_tile(pos).expect("tile").body().flags & flags::BLOCKSOLID,
        0,
        "closed door must set BLOCKSOLID"
    );

    world.change_item_type(iid, OPEN);
    assert_eq!(world.items.get(iid).map(|i| i.item_type), Some(OPEN));
    assert_eq!(
        world.map.get_tile(pos).expect("tile").body().flags & flags::BLOCKSOLID,
        0,
        "open door must clear BLOCKSOLID"
    );

    world.change_item_type(iid, CLOSED);
    assert_ne!(
        world.map.get_tile(pos).expect("tile").body().flags & flags::BLOCKSOLID,
        0,
        "re-close must restore BLOCKSOLID"
    );
}

/// Water → drawbridge must clear `BLOCKSOLID`. The ground being transformed
/// used to count as a remaining solid thing, so the flag stuck.
#[test]
fn transform_solid_ground_clears_blocksolid() {
    use crate::cylinder::CylinderFlags;
    use crate::tile::flags;

    let mut world = minimal_world();
    const WATER: ItemTypeId = ItemTypeId(622);
    const BRIDGE: ItemTypeId = ItemTypeId(1771);

    let mut water = ItemType::default();
    water.group = ItemType::GROUP_GROUND;
    water.block_solid_override = Some(true);
    water.moveable_override = Some(false);
    register_type(&mut world, WATER, water);

    let mut bridge = ItemType::default();
    bridge.group = ItemType::GROUP_GROUND;
    bridge.block_solid_override = Some(false);
    bridge.speed = 90;
    register_type(&mut world, BRIDGE, bridge);

    let pos = Position::new(50, 50, 7);
    world.map.insert_tile(pos, Tile::empty_normal());
    let iid = world.items.insert(Item::new_single(WATER));
    world
        .internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT)
        .expect("place water");
    assert_eq!(
        world.map.get_tile(pos).expect("tile").body().ground,
        Some(WATER)
    );
    assert_ne!(
        world.map.get_tile(pos).expect("tile").body().flags & flags::BLOCKSOLID,
        0,
        "water must set BLOCKSOLID"
    );

    world.change_item_type(iid, BRIDGE);
    let body = world.map.get_tile(pos).expect("tile").body();
    assert_eq!(body.ground, Some(BRIDGE));
    assert_eq!(
        body.flags & flags::BLOCKSOLID,
        0,
        "drawbridge must clear BLOCKSOLID"
    );
}

/// Phase 2: magic-field remove clears `MAGICFIELD` tile flag.
#[test]
fn remove_magic_field_clears_magicfield_flag() {
    use crate::cylinder::CylinderFlags;
    use crate::tile::flags;

    let mut world = minimal_world();
    const FIELD: ItemTypeId = ItemTypeId(9103);
    let mut field = ItemType::default();
    field.type_tag = 6; // ITEM_TYPE_MAGICFIELD
    field.flags = 1 << 2; // FLAG_BLOCK_PATHFIND, `Avoid` in objects.srv
    register_type(&mut world, FIELD, field);

    let pos = Position::new(51, 51, 7);
    world.map.insert_tile(pos, Tile::empty_normal());
    if let Some(tile) = world.map.get_tile_mut(pos) {
        tile.body_mut().ground = Some(ItemTypeId(100));
    }

    let iid = world.items.insert(Item::new_single(FIELD));
    world
        .internal_add_item_to_tile(pos, iid, CylinderFlags::NO_LIMIT)
        .expect("place field");
    assert_ne!(
        world.map.get_tile(pos).expect("tile").body().flags & flags::MAGICFIELD,
        0
    );

    world
        .internal_remove_item_from_tile(pos, iid, u16::MAX)
        .expect("remove field");
    assert_eq!(
        world.map.get_tile(pos).expect("tile").body().flags & flags::MAGICFIELD,
        0,
        "removing magic field must clear MAGICFIELD flag"
    );
}

/// Open a window on `container` for a fresh viewer on `pos`; returns `(viewer, client_cid)`.
fn open_window_for_viewer(
    world: &mut GameWorld,
    conn: tfs_rust_common::ConnId,
    pos: Position,
    container: ItemId,
) -> (crate::ids::CreatureId, u8) {
    let viewer = crate::test_support::insert_spectator_player(
        world,
        conn,
        crate::test_support::test_player("Viewer", pos),
    );
    let ccid = world
        .container_registry
        .assign_cid(viewer, container)
        .expect("cid");
    world.sessions.outgoing.clear();
    (viewer, ccid)
}

fn sent_close_container(world: &GameWorld, conn: tfs_rust_common::ConnId, ccid: u8) -> bool {
    world
        .sessions
        .outgoing
        .get(&conn)
        .is_some_and(|pkts| pkts.iter().any(|p| p.as_ref() == [0x6F, ccid]))
}

/// `Empty` closes windows before the count check (`operate.c:1184`), even with no excess.
#[test]
fn corpse_decay_closes_open_window_even_without_excess() {
    use crate::container::Container;
    use std::collections::HashMap;

    let mut world = minimal_world();
    world.clock.server_ms = 1_000;
    let mut stage1 = ItemType::default();
    stage1.group = ItemType::GROUP_CONTAINER;
    stage1.max_items = 10;
    stage1.decay_time = 10;
    stage1.decay_to = 4241;
    stage1.xml_attributes = HashMap::from([("corpsetype".into(), "blood".into())]);
    register_type(&mut world, ItemTypeId(4240), stage1.clone());
    stage1.decay_to = 0;
    register_type(&mut world, ItemTypeId(4241), stage1);

    let pos = Position::new(70, 70, 7);
    let corpse = place_on_tile(&mut world, pos, ItemTypeId(4240));
    world
        .container_registry
        .register(Container::new(corpse, 10));
    let loot = world.items.insert(Item::new_single(2148));
    if let Some(cont) = world.container_registry.get_mut(corpse) {
        let _ = cont.add_item(loot);
    }
    let conn = tfs_rust_common::ConnId(41);
    let (viewer, ccid) = open_window_for_viewer(&mut world, conn, pos, corpse);

    world.start_decay(corpse);
    let expired = world.decay.tick(world.clock.server_ms + 10_000);
    world.process_decay_expiry(&expired);

    assert_eq!(
        world.items.get(corpse).map(|i| i.item_type),
        Some(ItemTypeId(4241))
    );
    assert!(sent_close_container(&world, conn, ccid));
    assert!(
        world
            .container_registry
            .open_container_entries(viewer)
            .is_empty()
    );
    assert!(world.items.get(loot).is_some());
}

/// `Change` to a non-container closes every window first (`operate.c:1077`).
#[test]
fn container_to_non_container_change_closes_window() {
    use crate::container::Container;

    let mut world = minimal_world();
    let mut bag = ItemType::default();
    bag.group = ItemType::GROUP_CONTAINER;
    bag.max_items = 8;
    register_type(&mut world, ItemTypeId(4241), bag);
    register_type(&mut world, ItemTypeId(4242), ItemType::default());

    let pos = Position::new(72, 70, 7);
    let cont = place_on_tile(&mut world, pos, ItemTypeId(4241));
    world.container_registry.register(Container::new(cont, 8));
    let conn = tfs_rust_common::ConnId(42);
    let (viewer, ccid) = open_window_for_viewer(&mut world, conn, pos, cont);

    world.change_item_type(cont, ItemTypeId(4242));

    assert_eq!(
        world.items.get(cont).map(|i| i.item_type),
        Some(ItemTypeId(4242))
    );
    assert!(sent_close_container(&world, conn, ccid));
    assert!(
        world
            .container_registry
            .open_container_entries(viewer)
            .is_empty()
    );
}

/// The blue djinn corpse is a `Corpse` in `objects.srv` (4182 -> 4183 -> 4184): when it
/// stops being a container its loot is deleted, not dropped (`operate.c` `Empty`).
#[test]
fn djinn_corpse_expiry_deletes_loot() {
    use crate::container::Container;
    use crate::cylinder::{Cylinder, INDEX_WHEREEVER};

    const GOLD_COIN: u16 = 3031;
    let mut world = minimal_world();
    world.mechanics.profile.decay_clock = crate::formulas::DecayClockModel::RoundNumber;
    let data = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    world.items_db =
        std::sync::Arc::new(crate::test_support::load_items_db_for(&data).expect("772 items.ron"));
    for id in [4182, 4183, 4184] {
        assert!(
            world.items_db.items[&ItemTypeId(id)].is_corpse(),
            "{id} is a Corpse type"
        );
    }

    let pos = Position::new(76, 76, 7);
    let corpse = place_on_tile(&mut world, pos, ItemTypeId(4182));
    world
        .container_registry
        .register(Container::new(corpse, 10));
    let loot = world.items.insert(Item::new(GOLD_COIN, 30));
    if let Some(cont) = world.container_registry.get_mut(corpse) {
        let _ = cont.add_item(loot);
    }
    if let Some(item) = world.items.get_mut(loot) {
        item.parent = Some(Cylinder::Container {
            item_id: corpse,
            index: INDEX_WHEREEVER,
        });
    }

    world.start_decay(corpse);
    let expired = world.decay.tick(u64::MAX);
    world.process_decay_expiry(&expired);
    assert_eq!(
        world.items.get(corpse).map(|i| i.item_type),
        Some(ItemTypeId(4183))
    );
    assert!(
        world.items.get(loot).is_some(),
        "4183 still holds 10 objects"
    );

    let expired = world.decay.tick(u64::MAX);
    world.process_decay_expiry(&expired);
    assert_eq!(
        world.items.get(corpse).map(|i| i.item_type),
        Some(ItemTypeId(4184))
    );
    assert!(world.items.get(loot).is_none(), "corpse loot is deleted");
    let tile = world.map.get_tile(pos).expect("tile");
    assert!(!tile.has_item(loot), "nothing dropped on the field");
    assert_eq!(
        tile.body().down_items().len() + tile.body().top_items().len(),
        1
    );
}

/// `Change` calls `NotifyTrades` for any object (`operate.c:1085-1086`): an offered bag
/// whose content changes type in it cancels the trade.
#[test]
fn change_inside_an_offered_bag_cancels_the_trade() {
    use crate::test_world::support::{insert_player, test_player};
    use crate::trade::TradeSide;

    let mut world = minimal_world();
    register_type(&mut world, ItemTypeId(4251), ItemType::default());
    register_type(&mut world, ItemTypeId(4252), ItemType::default());
    let pos = Position::new(60, 60, 7);
    let trader = insert_player(&mut world, test_player("Trader", pos));
    let partner = insert_player(&mut world, test_player("Partner", Position::new(61, 60, 7)));
    let bag = place_on_tile(&mut world, pos, ItemTypeId(1987));
    world
        .container_registry
        .register(crate::container::Container::new(bag, 8));
    let inner = world.items.insert(Item::new_single(4251));
    world.container_add_thing(bag, 0, inner).expect("into bag");
    world.trades.sides.insert(
        trader,
        TradeSide {
            partner,
            item: bag,
            accepted: false,
            house_id: None,
        },
    );

    world.change_item_type(inner, ItemTypeId(4252));
    assert!(!world.trades.sides.contains_key(&trader));
}

/// Same for an offered object lying on a field (`operate.c:1086`).
#[test]
fn change_of_an_offered_tile_item_cancels_the_trade() {
    use crate::test_world::support::{insert_player, test_player};
    use crate::trade::TradeSide;

    let mut world = minimal_world();
    register_type(&mut world, ItemTypeId(4251), ItemType::default());
    register_type(&mut world, ItemTypeId(4252), ItemType::default());
    let pos = Position::new(62, 60, 7);
    let trader = insert_player(&mut world, test_player("Trader", pos));
    let partner = insert_player(&mut world, test_player("Partner", Position::new(63, 60, 7)));
    let offer = place_on_tile(&mut world, pos, ItemTypeId(4251));
    world.trades.sides.insert(
        trader,
        TradeSide {
            partner,
            item: offer,
            accepted: false,
            house_id: None,
        },
    );

    world.change_item_type(offer, ItemTypeId(4252));
    assert!(!world.trades.sides.contains_key(&trader));
}

/// A container that changes into a non-container stops accepting objects
/// (`map.c:671` `PlaceObject`): its registry entry goes with the change.
#[test]
fn container_changed_into_non_container_refuses_objects() {
    use crate::container::Container;
    use crate::return_value::ReturnValue;

    let mut world = minimal_world();
    let mut bag = ItemType::default();
    bag.group = ItemType::GROUP_CONTAINER;
    bag.max_items = 8;
    register_type(&mut world, ItemTypeId(4241), bag);
    register_type(&mut world, ItemTypeId(4242), ItemType::default());

    let pos = Position::new(74, 70, 7);
    let cont = place_on_tile(&mut world, pos, ItemTypeId(4241));
    world.container_registry.register(Container::new(cont, 8));
    world.change_item_type(cont, ItemTypeId(4242));
    assert!(world.container_registry.get(cont).is_none());

    let coin = world.items.insert(Item::new_single(2148));
    assert_eq!(
        world.container_add_thing(cont, 0, coin),
        Err(ReturnValue::NotPossible)
    );
}

/// A stale registry entry on a non-container type does not take objects either.
#[test]
fn stale_registry_entry_on_non_container_refuses_objects() {
    use crate::container::Container;
    use crate::return_value::ReturnValue;

    let mut world = minimal_world();
    register_type(&mut world, ItemTypeId(4242), ItemType::default());
    let pos = Position::new(76, 70, 7);
    let plain = place_on_tile(&mut world, pos, ItemTypeId(4242));
    world.container_registry.register(Container::new(plain, 8));

    let coin = world.items.insert(Item::new_single(2148));
    assert_eq!(
        world.container_add_thing(plain, 0, coin),
        Err(ReturnValue::NotPossible)
    );
    assert!(
        world
            .container_registry
            .get(plain)
            .is_some_and(|c| c.items.is_empty())
    );
}
