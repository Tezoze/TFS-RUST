use super::*;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_db::ItemRecord;

use crate::container::ContainerType;
use crate::item::attributes::DecayState;
use crate::item::blob::write_item_blob;
use crate::test_world::support::{insert_player, minimal_world, test_player};
use tfs_rust_content::otb::ItemType;

#[test]
fn hydrate_pending_decay_reschedules_remaining_ms() {
    let mut world = minimal_world();
    // This test covers the optional server-millisecond decay clock (`decayClock = "serverMs"`).
    world.mechanics.profile.decay_clock = crate::formulas::DecayClockModel::ServerMilliseconds;
    world.clock.server_ms = 5_000;
    let mut it = ItemType::default();
    it.id = 2169;
    it.server_id = 2169;
    it.decay_time = 600;
    it.decay_to = 2168;
    let mut items = std::collections::HashMap::clone(&world.items_db.items);
    items.insert(ItemTypeId(2169), it);
    let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
    world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
        items,
        client_to_server,
    });

    let mut ring = Item::new_single(2169);
    ring.set_duration(120_000);
    ring.set_decaying(DecayState::True); // write as True; parse → Pending
    let blob = write_item_blob(&ring, world.items_db.as_ref());

    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("decay_login", pos));
    let rows = vec![ItemRecord {
        pid: 6, // CONST_SLOT_RING
        sid: 101,
        itemtype: 2169,
        count: 1,
        attributes: blob,
    }];
    world.hydrate_player_inventory_from_db(cid, &rows, &[], &[], &[]);

    let ring_id = world
        .creatures
        .get(cid)
        .and_then(|k| match k {
            CreatureKind::Player(p) => p.equipment_slots[5], // slot 6 → index 5
            _ => None,
        })
        .expect("ring equipped");
    assert_eq!(
        world.items.get(ring_id).map(|i| i.decaying()),
        Some(DecayState::True)
    );
    assert_eq!(
        world.decay.remaining_ms(ring_id, world.clock.server_ms),
        Some(120_000)
    );
}

#[test]
fn load_inbox_top_level_places_items_in_inbox() {
    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("inbox", pos));
    let rows = vec![
        ItemRecord {
            pid: 0,
            sid: 101,
            itemtype: 2148,
            count: 10,
            attributes: Vec::new(),
        },
        ItemRecord {
            pid: 0,
            sid: 102,
            itemtype: 2148,
            count: 5,
            attributes: Vec::new(),
        },
    ];
    world.hydrate_player_inventory_from_db(cid, &[], &[], &[], &rows);
    let inbox_id = world
        .creatures
        .get(cid)
        .and_then(|k| match k {
            CreatureKind::Player(p) => p.inbox_root,
            _ => None,
        })
        .expect("inbox root");
    let cont = world
        .container_registry
        .get(inbox_id)
        .expect("inbox container");
    assert_eq!(cont.container_type, ContainerType::Inbox);
    assert_eq!(cont.items.len(), 2);
}

#[test]
fn load_depot_nested_items_round_trip_structure() {
    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("depot_load", pos));
    let rows = vec![
        ItemRecord {
            pid: 1,
            sid: 101,
            itemtype: 1987,
            count: 1,
            attributes: Vec::new(),
        },
        ItemRecord {
            pid: 101,
            sid: 102,
            itemtype: 2148,
            count: 3,
            attributes: Vec::new(),
        },
    ];
    world.hydrate_player_inventory_from_db(cid, &[], &[], &rows, &[]);
    let chest_id = world
        .creatures
        .get(cid)
        .and_then(|k| match k {
            CreatureKind::Player(p) => p.depot_chests.get(&1).copied(),
            _ => None,
        })
        .expect("town 1 depot chest");
    let chest = world.container_registry.get(chest_id).expect("chest");
    assert_eq!(chest.items.len(), 1);
    let bag_id = chest.items[0];
    let bag = world.container_registry.get(bag_id).expect("nested bag");
    assert_eq!(bag.items.len(), 1);
    assert_eq!(world.items.get(bag.items[0]).map(|i| i.count), Some(3));
}

/// 772: loose locker items (pid = 0x10000 + town_id) must load into the locker,
/// not the chest — preserving their original placement.
#[test]
fn load_depot_loose_locker_items_go_to_locker() {
    let mut world = minimal_world();
    world.mechanics.profile.depot_locker_structure =
        crate::formulas::DepotLockerStructure::ClassicDepotChest;
    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("loose_load", pos));
    let rows = vec![
        // A coin placed directly in the locker (pid = 0x10000 + 1).
        ItemRecord {
            pid: 0x10001,
            sid: 101,
            itemtype: 2148,
            count: 5,
            attributes: Vec::new(),
        },
        // A bag placed directly in the locker, with a coin inside it.
        ItemRecord {
            pid: 0x10001,
            sid: 102,
            itemtype: 1987,
            count: 1,
            attributes: Vec::new(),
        },
        ItemRecord {
            pid: 102,
            sid: 103,
            itemtype: 2148,
            count: 2,
            attributes: Vec::new(),
        },
    ];
    world.hydrate_player_inventory_from_db(cid, &[], &[], &rows, &[]);

    // The locker should exist and contain the coin + bag (but NOT the chest —
    // the chest is structural and should also be there from auto-creation).
    let locker_id = world
        .creatures
        .get(cid)
        .and_then(|k| match k {
            CreatureKind::Player(p) => p.depot_lockers.get(&1).copied(),
            _ => None,
        })
        .expect("town 1 depot locker");
    let locker = world
        .container_registry
        .get(locker_id)
        .expect("locker registered");

    // Locker should contain: the depot chest (auto-created) + the coin + the bag.
    let chest_id = world
        .creatures
        .get(cid)
        .and_then(|k| match k {
            CreatureKind::Player(p) => p.depot_chests.get(&1).copied(),
            _ => None,
        })
        .expect("town 1 depot chest");

    let has_coin = locker.items.iter().any(|&id| {
        world
            .items
            .get(id)
            .is_some_and(|i| i.item_type == ItemTypeId(2148) && i.count == 5)
    });
    assert!(has_coin, "loose coin should be in the locker");

    let bag_in_locker = locker
        .items
        .iter()
        .find(|&&id| {
            world
                .items
                .get(id)
                .is_some_and(|i| i.item_type == ItemTypeId(1987))
        })
        .copied()
        .expect("bag should be in the locker");
    assert_ne!(bag_in_locker, chest_id, "bag should not be the chest");

    let bag_cont = world
        .container_registry
        .get(bag_in_locker)
        .expect("bag registered");
    assert_eq!(bag_cont.items.len(), 1);
    assert_eq!(
        world.items.get(bag_cont.items[0]).map(|i| i.count),
        Some(2),
        "inner coin should be in the bag"
    );

    // The chest should be empty (no items were placed in it).
    let chest = world
        .container_registry
        .get(chest_id)
        .expect("chest registered");
    assert!(
        chest.items.iter().all(|&id| {
            world
                .items
                .get(id)
                .is_some_and(|i| i.item_type != ItemTypeId(2148))
        }),
        "loose locker coin should NOT be in the chest"
    );
}

/// Offline `SendMails` prepends; after sid-shift the new letter is lowest sid → locker slot 0.
#[test]
fn load_depot_newest_locker_mail_is_slot_zero() {
    let mut world = minimal_world();
    world.mechanics.profile.depot_locker_structure =
        crate::formulas::DepotLockerStructure::ClassicDepotChest;
    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("mail_order", pos));
    let rows = vec![
        ItemRecord {
            pid: 0x10001,
            sid: 101,
            itemtype: 2598, // stamped letter — newest after prepend
            count: 1,
            attributes: Vec::new(),
        },
        ItemRecord {
            pid: 0x10001,
            sid: 102,
            itemtype: 2148, // older locker-loose item
            count: 5,
            attributes: Vec::new(),
        },
    ];
    world.hydrate_player_inventory_from_db(cid, &[], &[], &rows, &[]);
    let locker_id = world
        .creatures
        .get(cid)
        .and_then(|k| match k {
            CreatureKind::Player(p) => p.depot_lockers.get(&1).copied(),
            _ => None,
        })
        .expect("locker");
    let chest_id = world
        .creatures
        .get(cid)
        .and_then(|k| match k {
            CreatureKind::Player(p) => p.depot_chests.get(&1).copied(),
            _ => None,
        })
        .expect("chest");
    let locker = world.container_registry.get(locker_id).expect("reg");
    assert!(locker.items.len() >= 3, "letter + old item + chest");
    assert_eq!(
        world.items.get(locker.items[0]).map(|i| i.item_type),
        Some(ItemTypeId(2598)),
        "newest mail must be locker slot 0, not last-before-chest"
    );
    assert_eq!(
        world.items.get(locker.items[1]).map(|i| i.item_type),
        Some(ItemTypeId(2148))
    );
    assert_eq!(locker.items.last().copied(), Some(chest_id));
}

/// TFS `internalAddThing` is `push_front` while walking `sid` DESC (`iologindata.cpp`).
/// `Container::add_item` (push_back) reversed backpack slots on every login.
#[test]
fn hydrate_backpack_keeps_saved_sibling_order() {
    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("bp_order", pos));
    let rows = vec![
        ItemRecord {
            pid: 3, // CONST_SLOT_BACKPACK
            sid: 101,
            itemtype: 1987,
            count: 1,
            attributes: Vec::new(),
        },
        ItemRecord {
            pid: 101,
            sid: 102,
            itemtype: 2148,
            count: 10,
            attributes: Vec::new(),
        },
        ItemRecord {
            pid: 101,
            sid: 103,
            itemtype: 2148,
            count: 20,
            attributes: Vec::new(),
        },
    ];
    world.hydrate_player_inventory_from_db(cid, &rows, &[], &[], &[]);
    let bag_id = world
        .creatures
        .get(cid)
        .and_then(|k| match k {
            CreatureKind::Player(p) => p.equipment_slots[2],
            _ => None,
        })
        .expect("backpack equipped");
    let bag = world.container_registry.get(bag_id).expect("bag");
    let counts: Vec<u16> = bag
        .items
        .iter()
        .filter_map(|&id| world.items.get(id).map(|i| i.count))
        .collect();
    assert_eq!(
        counts,
        vec![10, 20],
        "sid 102 must occupy slot 0 after DESC + push_front"
    );
}

#[test]
fn backpack_order_survives_save_then_hydrate() {
    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("bp_roundtrip", pos));
    let bag = world.items.insert(Item::new_single(1987));
    if let Some(p) = world.creatures.player_mut(cid) {
        p.equipment_slots[2] = Some(bag);
    }
    let mut reg = std::mem::take(&mut world.container_registry);
    world.ensure_container_registered_simple(&mut reg, bag, cid);
    world.container_registry = reg;

    let older = world.items.insert(Item::new(2148, 1));
    let newer = world.items.insert(Item::new(2148, 2));
    world.container_add_thing(bag, 0, older).expect("add older");
    world.container_add_thing(bag, 0, newer).expect("add newer");
    let live: Vec<u16> = world
        .container_registry
        .get(bag)
        .expect("bag")
        .items
        .iter()
        .filter_map(|&id| world.items.get(id).map(|i| i.count))
        .collect();
    assert_eq!(live, vec![2, 1], "runtime push_front: newest first");

    let save = world.build_player_save_data(cid).expect("save");
    let cid2 = insert_player(&mut world, test_player("bp_loaded", pos));
    world.hydrate_player_inventory_from_db(cid2, &save.items.inventory, &[], &[], &[]);
    let bag2 = world
        .creatures
        .get(cid2)
        .and_then(|k| match k {
            CreatureKind::Player(p) => p.equipment_slots[2],
            _ => None,
        })
        .expect("loaded backpack");
    let loaded: Vec<u16> = world
        .container_registry
        .get(bag2)
        .expect("loaded bag")
        .items
        .iter()
        .filter_map(|&id| world.items.get(id).map(|i| i.count))
        .collect();
    assert_eq!(loaded, live);
}

/// A character with an 8.60 bag starts on rules that do not have it. The bag, and a bag in that
/// bag, keep what is in them through a login and a save.
#[test]
fn an_unknown_bag_keeps_its_contents_through_a_save() {
    const UNKNOWN: u16 = 60_001;
    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    let row = |pid, sid, itemtype, count| ItemRecord {
        pid,
        sid,
        itemtype,
        count,
        attributes: Vec::new(),
    };
    // Backpack slot: known bag > unknown bag > (gold, unknown bag > gold). Hand: unknown bag > gold.
    let rows = [
        row(3, 101, 1987, 1),
        row(6, 102, UNKNOWN, 1),
        row(101, 103, UNKNOWN, 1),
        row(102, 104, 2148, 11),
        row(103, 105, 2148, 22),
        row(103, 106, UNKNOWN, 1),
        row(106, 107, 2148, 33),
    ];
    // The save keeps parents before children; compare the trees, not the numbers.
    let tree = |rows: &[ItemRecord]| {
        let mut out: Vec<(Vec<u16>, i16)> = rows
            .iter()
            .map(|r| {
                let (mut path, mut pid) = (vec![r.itemtype], r.pid);
                while let Some(parent) = rows.iter().find(|p| p.sid == pid) {
                    path.push(parent.itemtype);
                    pid = parent.pid;
                }
                path.push(pid as u16);
                (path, r.count)
            })
            .collect();
        out.sort();
        out
    };
    let owner = insert_player(&mut world, test_player("Traveller", pos));
    world.hydrate_player_inventory_from_db(owner, &rows, &[], &rows, &rows);
    // A depot is saved only after the character opened one.
    world.player_set_last_depot_id(owner, 3);
    let save = world.build_player_save_data(owner).expect("save");
    assert_eq!(tree(&save.items.inventory), tree(&rows));
    let gold = |rows: &[ItemRecord]| {
        let mut n: Vec<i16> = rows
            .iter()
            .filter(|r| r.itemtype == 2148)
            .map(|r| r.count)
            .collect();
        n.sort_unstable();
        n
    };
    assert_eq!(gold(&save.items.depot), [11, 22, 33]);
    assert_eq!(gold(&save.items.inbox), [11, 22, 33]);
}
