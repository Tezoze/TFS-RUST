use super::*;
use crate::container::Container;
use crate::item::Item;
use crate::test_support::{
    beat_driven_test_world, ensure_walkable_tile, insert_player, test_player,
};
use crate::tile::flags as tile_flags;
use std::sync::Arc;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::PlayerGuid;
use tfs_rust_content::items::ITEM_TYPE_MAILBOX;
use tfs_rust_content::otb::ItemType;
use tfs_rust_content::otbm::TownData;

fn setup_mailbox_world() -> (crate::game_world::GameWorld, Position) {
    let mut world = beat_driven_test_world();
    let mut db = (*world.items_db).clone();
    db.items.insert(
        ItemTypeId(2593),
        ItemType {
            id: 2593,
            server_id: 2593,
            type_tag: ITEM_TYPE_MAILBOX,
            ..ItemType::default()
        },
    );
    db.items.insert(
        ITEM_LETTER,
        ItemType {
            id: ITEM_LETTER.get(),
            server_id: ITEM_LETTER.get(),
            flags: 1 << 6,
            ..ItemType::default()
        },
    );
    db.items.insert(
        ITEM_LETTER_STAMPED,
        ItemType {
            id: ITEM_LETTER_STAMPED.get(),
            server_id: ITEM_LETTER_STAMPED.get(),
            flags: 1 << 6,
            ..ItemType::default()
        },
    );
    db.items.insert(
        ITEM_PARCEL,
        ItemType {
            id: ITEM_PARCEL.get(),
            server_id: ITEM_PARCEL.get(),
            flags: 1 << 6,
            ..ItemType::default()
        },
    );
    db.items.insert(
        ITEM_PARCEL_STAMPED,
        ItemType {
            id: ITEM_PARCEL_STAMPED.get(),
            server_id: ITEM_PARCEL_STAMPED.get(),
            flags: 1 << 6,
            ..ItemType::default()
        },
    );
    db.items.insert(
        ITEM_LABEL,
        ItemType {
            id: ITEM_LABEL.get(),
            server_id: ITEM_LABEL.get(),
            flags: 1 << 6,
            ..ItemType::default()
        },
    );
    world.items_db = Arc::new(db);
    world.map.towns.insert(
        1,
        TownData {
            id: 1,
            name: "Thais".into(),
            temple_position: Position::new(100, 100, 7),
        },
    );
    let pos = Position::new(80, 80, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    if let Some(t) = world.map.get_tile_mut(pos) {
        t.body_mut().flags |= tile_flags::MAILBOX;
    }
    let box_id = world.items.insert(Item::new_single(2593));
    world
        .internal_add_item_to_tile(pos, box_id, crate::cylinder::CylinderFlags::NO_LIMIT)
        .expect("place mailbox");
    (world, pos)
}

#[test]
fn parse_trims_and_requires_two_lines() {
    assert_eq!(
        parse_mail_address("  Hero  \n  Thais  \nHello"),
        Some(("Hero".into(), "Thais".into()))
    );
    assert!(parse_mail_address("Hero\n").is_none());
    assert!(parse_mail_address("\nThais").is_none());
    let long = format!("{}\nThais", "a".repeat(30));
    assert!(parse_mail_address(&long).is_none());
    let ok = format!("{}\nThais", "a".repeat(29));
    assert!(parse_mail_address(&ok).is_some());
}

#[test]
fn letter_to_online_player_stamps_and_lands_in_town_locker() {
    let (mut world, pos) = setup_mailbox_world();
    let start = Position::new(81, 80, 7);
    ensure_walkable_tile(&mut world.map, start, ItemTypeId(100));
    let mut hero = test_player("Hero", start);
    hero.guid = PlayerGuid::new(42);
    let cid = insert_player(&mut world, hero);
    world.player_by_name.insert("Hero".into(), cid);
    world.player_by_guid.insert(PlayerGuid::new(42), cid);

    let mut letter = Item::new_single(ITEM_LETTER);
    letter.set_text("Hero\nThais\nHi");
    let letter_id = world.items.insert(letter);
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop letter");

    assert!(
        world.items.get(letter_id).is_some(),
        "item instance survives"
    );
    assert_eq!(
        world.items.get(letter_id).map(|i| i.item_type),
        Some(ITEM_LETTER_STAMPED)
    );
    assert!(
        !world.item_still_on_mailbox(letter_id),
        "must leave the mailbox tile"
    );
    let locker = world
        .player_get_depot_locker(cid, 1)
        .expect("locker created");
    let chest = world
        .player_get_depot_chest(cid, 1, false)
        .expect("chest still nested in locker");
    assert!(
        world
            .container_registry
            .get(locker)
            .is_some_and(|c| c.items.contains(&letter_id)),
        "772 SendMail lands in the locker, beside the chest"
    );
    assert!(
        world
            .container_registry
            .get(chest)
            .is_some_and(|c| !c.items.contains(&letter_id)),
        "must not bury the letter inside the depot chest"
    );
    assert!(
        world
            .container_registry
            .get(locker)
            .is_some_and(|c| c.items.contains(&chest)),
        "chest remains a locker child"
    );
    assert_eq!(
        world
            .script_container_data(locker)
            .map(|d| d.item_holding_count),
        Some(1),
        "depot-tile holding count must include the letter without a depot shuffle"
    );
    let last = match world.creatures.get(cid) {
        Some(crate::creature::CreatureKind::Player(p)) => p.last_depot_id,
        _ => -1,
    };
    assert_eq!(
        last, 1,
        "mail must mark last_depot_id so logout saves the locker"
    );
}

#[test]
fn unknown_town_leaves_letter_unstamped() {
    let (mut world, pos) = setup_mailbox_world();
    let mut letter = Item::new_single(ITEM_LETTER);
    letter.set_text("Hero\nCarlin");
    let letter_id = world.items.insert(letter);
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");
    assert_eq!(
        world.items.get(letter_id).map(|i| i.item_type),
        Some(ITEM_LETTER)
    );
    assert!(world.item_still_on_mailbox(letter_id));
}

#[test]
fn parcel_uses_label_text() {
    let (mut world, pos) = setup_mailbox_world();
    let start = Position::new(81, 80, 7);
    ensure_walkable_tile(&mut world.map, start, ItemTypeId(100));
    let mut hero = test_player("Hero", start);
    hero.guid = PlayerGuid::new(7);
    let cid = insert_player(&mut world, hero);
    world.player_by_name.insert("Hero".into(), cid);
    world.player_by_guid.insert(PlayerGuid::new(7), cid);

    let parcel_id = world.items.insert(Item::new_single(ITEM_PARCEL));
    let mut label = Item::new_single(ITEM_LABEL);
    label.set_text("Hero\nThais");
    let label_id = world.items.insert(label);
    let mut reg = std::mem::take(&mut world.container_registry);
    reg.register(Container::new(parcel_id, 10));
    if let Some(c) = reg.get_mut(parcel_id) {
        c.internal_add_item_front(label_id);
    }
    world.container_registry = reg;

    world
        .internal_add_item_to_tile(pos, parcel_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop parcel");
    assert_eq!(
        world.items.get(parcel_id).map(|i| i.item_type),
        Some(ITEM_PARCEL_STAMPED)
    );
    let locker = world.player_get_depot_locker(cid, 1).expect("locker");
    let chest = world.player_get_depot_chest(cid, 1, false).expect("chest");
    assert!(
        world
            .container_registry
            .get(locker)
            .is_some_and(|c| c.items.contains(&parcel_id))
    );
    assert!(
        world
            .container_registry
            .get(chest)
            .is_some_and(|c| !c.items.contains(&parcel_id))
    );
    assert_eq!(
        world
            .script_container_data(locker)
            .map(|d| d.item_holding_count),
        Some(2),
        "holding count is parcel + label (chest excluded)"
    );
}

#[test]
fn offline_guid_queues_mail_outbox() {
    let (mut world, pos) = setup_mailbox_world();
    world.houses.name_to_guid.insert("Offline".into(), 99);
    let mut letter = Item::new_single(ITEM_LETTER);
    letter.set_text("Offline\nThais");
    let letter_id = world.items.insert(letter);
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");
    assert_eq!(
        world.items.get(letter_id).map(|i| i.item_type),
        Some(ITEM_LETTER_STAMPED)
    );
    assert!(
        !world.houses.pending_depot_dumps.contains_key(&99),
        "mail must not use house pending_depot_dumps"
    );
    let pending = &world
        .mail
        .outbox
        .get(&tfs_rust_common::PlayerGuid::new(99))
        .expect("mail outbox")
        .pending;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].item_ids, vec![letter_id]);
    assert_eq!(pending[0].town_id, 1);
    assert!(
        pending[0]
            .records
            .iter()
            .any(|r| r.pid == crate::depot_append::LOCKER_ROOT_PID_BASE + 1
                && r.itemtype == ITEM_LETTER_STAMPED.get()),
        "offline serialize uses locker-root pid so load_depot_table places beside the chest"
    );
    assert!(
        !pending[0].records.is_empty(),
        "serialize now for DB append / login splice"
    );
}

pub(crate) fn stub_loaded(guid: i32) -> tfs_rust_db::player::LoadedPlayerData {
    tfs_rust_db::player::LoadedPlayerData {
        player: tfs_rust_db::player::PlayerRecord {
            id: guid,
            name: "Offline".into(),
            account_id: 1,
            group_id: 1,
            sex: 0,
            vocation: 0,
            experience: 0,
            level: 8,
            maglevel: 0,
            health: 100,
            healthmax: 100,
            blessings: 0,
            mana: 50,
            manamax: 50,
            manaspent: 0,
            soul: 100,
            lookbody: 0,
            lookfeet: 0,
            lookhead: 0,
            looklegs: 0,
            looktype: 128,
            lookaddons: 0,
            posx: 100,
            posy: 100,
            posz: 7,
            cap: 400,
            lastlogin: 0,
            lastlogout: 0,
            lastip: 0,
            conditions: None,
            skulltime: 0,
            murder_timestamps: String::new(),
            skull: 0,
            town_id: 1,
            balance: 0,
            offlinetraining_time: 0,
            offlinetraining_skill: 0,
            stamina: 2520,
            skill_fist: 10,
            skill_fist_tries: 0,
            skill_club: 10,
            skill_club_tries: 0,
            skill_sword: 10,
            skill_sword_tries: 0,
            skill_axe: 10,
            skill_axe_tries: 0,
            skill_dist: 10,
            skill_dist_tries: 0,
            skill_shielding: 10,
            skill_shielding_tries: 0,
            skill_fishing: 10,
            skill_fishing_tries: 0,
            direction: 0,
            save: 1,
            onlinetime: 0,
            deletion: 0,
            food_remaining: 0,
            soul_cycle: 0,
            soul_count: 0,
            soul_max_count: 0,
        },
        premium_ends_at: 0,
        account_type: 1,
        spells: Vec::new(),
        storage: Vec::new(),
        vip_list: Vec::new(),
        guild: None,
        items: tfs_rust_db::player::PlayerItemPayload::default(),
    }
}

fn queue_offline_letter(world: &mut crate::game_world::GameWorld, pos: Position) -> ItemId {
    world.houses.name_to_guid.insert("Offline".into(), 99);
    let mut letter = Item::new_single(ITEM_LETTER);
    letter.set_text("Offline\nThais");
    let letter_id = world.items.insert(letter);
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");
    letter_id
}

#[test]
fn login_before_ack_sees_mail() {
    let (mut world, pos) = setup_mailbox_world();
    queue_offline_letter(&mut world, pos);
    // No Tokio runtime in this test → append is not in flight; splice on apply.
    assert!(!world.mail_login_should_defer(PlayerGuid::new(99)));
    let mut loaded = stub_loaded(99);
    world.apply_outbox_to_loaded(PlayerGuid::new(99), &mut loaded);
    assert!(
        loaded
            .items
            .depot
            .iter()
            .any(|r| r.itemtype == ITEM_LETTER_STAMPED.get()),
        "stale load must receive spliced mail"
    );
    let letter_sid = loaded
        .items
        .depot
        .iter()
        .find(|r| r.itemtype == ITEM_LETTER_STAMPED.get())
        .map(|r| r.sid)
        .expect("letter sid");
    assert_eq!(
        letter_sid, 101,
        "spliced mail must keep lowest sid so login puts it at locker slot 0"
    );
    assert!(
        !world
            .mail
            .outbox
            .contains_key(&tfs_rust_common::PlayerGuid::new(99))
    );
}

#[test]
fn login_splice_prepends_ahead_of_existing_locker_items() {
    let (mut world, pos) = setup_mailbox_world();
    queue_offline_letter(&mut world, pos);
    let mut loaded = stub_loaded(99);
    loaded.items.depot.push(tfs_rust_db::items::ItemRecord {
        pid: crate::depot_append::LOCKER_ROOT_PID_BASE + 1,
        sid: 101,
        itemtype: 2148,
        count: 1,
        attributes: Vec::new(),
    });
    world.apply_outbox_to_loaded(PlayerGuid::new(99), &mut loaded);
    let letter = loaded
        .items
        .depot
        .iter()
        .find(|r| r.itemtype == ITEM_LETTER_STAMPED.get())
        .expect("letter");
    let coin = loaded
        .items
        .depot
        .iter()
        .find(|r| r.itemtype == 2148)
        .expect("old locker item");
    assert!(
        letter.sid < coin.sid,
        "new mail sid {} must be below existing locker item sid {} (slot 0 after load)",
        letter.sid,
        coin.sid
    );
}

#[test]
fn login_after_ack_does_not_duplicate() {
    let (mut world, pos) = setup_mailbox_world();
    queue_offline_letter(&mut world, pos);
    let records = world
        .mail
        .outbox
        .get(&tfs_rust_common::PlayerGuid::new(99))
        .expect("outbox")
        .pending[0]
        .records
        .clone();
    let appended: Vec<(i32, i32, u16)> =
        records.iter().map(|r| (r.pid, r.sid, r.itemtype)).collect();
    world.apply_mail_delivery_finished(PlayerGuid::new(99), true, appended);
    assert!(!world.mail_login_should_defer(PlayerGuid::new(99)));
    let mut loaded = stub_loaded(99);
    loaded.items.depot = records;
    let n = loaded.items.depot.len();
    world.apply_outbox_to_loaded(PlayerGuid::new(99), &mut loaded);
    assert_eq!(
        loaded.items.depot.len(),
        n,
        "fresh load already has appended sids — no splice"
    );
    assert!(
        !world
            .mail
            .outbox
            .contains_key(&tfs_rust_common::PlayerGuid::new(99))
    );
}

#[test]
fn house_dump_skips_online_guid() {
    let (mut world, _pos) = setup_mailbox_world();
    let start = Position::new(81, 80, 7);
    ensure_walkable_tile(&mut world.map, start, ItemTypeId(100));
    let mut hero = test_player("Hero", start);
    hero.guid = PlayerGuid::new(42);
    let cid = insert_player(&mut world, hero);
    world.player_by_name.insert("Hero".into(), cid);
    world.player_by_guid.insert(PlayerGuid::new(42), cid);
    let letter_id = world.items.insert(Item::new_single(ITEM_LETTER_STAMPED));
    assert!(world.apply_house_depot_dump_if_online(PlayerGuid::new(42), vec![letter_id], 1));
    let locker = world.player_get_depot_locker(cid, 1).expect("live locker");
    let chest = world
        .player_get_depot_chest(cid, 1, false)
        .expect("live chest");
    assert!(
        world
            .container_registry
            .get(locker)
            .is_some_and(|c| c.items.contains(&letter_id)),
        "house dump must land in the locker"
    );
    assert!(
        world
            .container_registry
            .get(chest)
            .is_none_or(|c| !c.items.contains(&letter_id)),
        "house dump must not nest in the chest"
    );
}

#[test]
fn two_offline_letters_accumulate_in_outbox() {
    let (mut world, pos) = setup_mailbox_world();
    queue_offline_letter(&mut world, pos);
    queue_offline_letter(&mut world, pos);
    let pending = &world
        .mail
        .outbox
        .get(&tfs_rust_common::PlayerGuid::new(99))
        .expect("outbox")
        .pending;
    assert_eq!(
        pending.len(),
        2,
        "second letter must not overwrite the first"
    );
    assert_eq!(
        pending
            .iter()
            .filter(|p| p
                .records
                .iter()
                .any(|r| r.itemtype == ITEM_LETTER_STAMPED.get()))
            .count(),
        2
    );
}

#[test]
fn failed_append_keeps_outbox() {
    let (mut world, pos) = setup_mailbox_world();
    let letter_id = queue_offline_letter(&mut world, pos);
    world.apply_mail_delivery_finished(PlayerGuid::new(99), false, Vec::new());
    let pending = &world
        .mail
        .outbox
        .get(&tfs_rust_common::PlayerGuid::new(99))
        .expect("kept after fail")
        .pending;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].item_ids, vec![letter_id]);
}

#[test]
fn stale_load_after_ack_splices_missing_rows() {
    let (mut world, pos) = setup_mailbox_world();
    queue_offline_letter(&mut world, pos);
    let records = world
        .mail
        .outbox
        .get(&tfs_rust_common::PlayerGuid::new(99))
        .expect("outbox")
        .pending[0]
        .records
        .clone();
    let appended: Vec<(i32, i32, u16)> =
        records.iter().map(|r| (r.pid, r.sid, r.itemtype)).collect();
    world.apply_mail_delivery_finished(PlayerGuid::new(99), true, appended);
    let mut loaded = stub_loaded(99);
    world.apply_outbox_to_loaded(PlayerGuid::new(99), &mut loaded);
    assert!(
        loaded
            .items
            .depot
            .iter()
            .any(|r| r.itemtype == ITEM_LETTER_STAMPED.get()),
        "ack then stale PlayerLoaded must still splice"
    );
    assert!(
        !world
            .mail
            .outbox
            .contains_key(&tfs_rust_common::PlayerGuid::new(99))
    );
}

#[test]
fn stamp_after_detach_keeps_parent_none() {
    let (mut world, pos) = setup_mailbox_world();
    let letter_id = world.items.insert(Item::new_single(ITEM_LETTER));
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");
    world.detach_item_from_tile(pos, letter_id).expect("detach");
    assert!(
        world
            .items
            .get(letter_id)
            .is_some_and(|i| i.parent.is_none()),
        "SendMail holds the letter with no cylinder parent"
    );
    assert!(
        world.discover_item_parent(letter_id).is_none(),
        "must not invent a tile parent (full-map scan) for detached mail"
    );
    world.change_item_type(letter_id, ITEM_LETTER_STAMPED);
    assert_eq!(
        world.items.get(letter_id).map(|i| i.item_type),
        Some(ITEM_LETTER_STAMPED)
    );
    assert!(
        world
            .items
            .get(letter_id)
            .is_some_and(|i| i.parent.is_none()),
        "stamp must not re-parent onto a tile"
    );
}

#[test]
fn failed_name_lookup_restores_letter_to_mailbox() {
    use slotmap::Key;
    let (mut world, pos) = setup_mailbox_world();
    let mut letter = Item::new_single(ITEM_LETTER);
    letter.set_text("Nobody\nThais");
    let letter_id = world.items.insert(letter);
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");
    world.detach_item_from_tile(pos, letter_id).expect("hold");
    let ffi = letter_id.data().as_ffi();
    world.mail.lookup_holds.insert(ffi, pos);
    world.apply_mail_lookup_finished(ffi, 1, None);
    assert_eq!(
        world.items.get(letter_id).map(|i| i.item_type),
        Some(ITEM_LETTER)
    );
    assert!(world.item_still_on_mailbox(letter_id));
    assert!(world.mail.lookup_holds.is_empty());
}

#[test]
fn lookup_success_delivers_held_letter_to_locker() {
    use slotmap::Key;
    let (mut world, pos) = setup_mailbox_world();
    let start = Position::new(81, 80, 7);
    ensure_walkable_tile(&mut world.map, start, ItemTypeId(100));
    let mut hero = test_player("Hero", start);
    hero.guid = PlayerGuid::new(42);
    let cid = insert_player(&mut world, hero);
    world.player_by_guid.insert(PlayerGuid::new(42), cid);

    let mut letter = Item::new_single(ITEM_LETTER);
    letter.set_text("Hero\nThais");
    let letter_id = world.items.insert(letter);
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");
    world.detach_item_from_tile(pos, letter_id).expect("hold");
    let ffi = letter_id.data().as_ffi();
    world.mail.lookup_holds.insert(ffi, pos);
    world.apply_mail_lookup_finished(ffi, 1, Some(PlayerGuid::new(42)));
    let locker = world.player_get_depot_locker(cid, 1).expect("locker");
    assert!(
        world
            .container_registry
            .get(locker)
            .is_some_and(|c| c.items.contains(&letter_id))
    );
    assert_eq!(
        world.items.get(letter_id).map(|i| i.item_type),
        Some(ITEM_LETTER_STAMPED)
    );
}

#[test]
fn open_locker_gets_mail_at_front_slot() {
    let (mut world, pos) = setup_mailbox_world();
    let start = Position::new(81, 80, 7);
    ensure_walkable_tile(&mut world.map, start, ItemTypeId(100));
    let mut hero = test_player("Hero", start);
    hero.guid = PlayerGuid::new(42);
    let cid = insert_player(&mut world, hero);
    world.player_by_name.insert("Hero".into(), cid);
    world.player_by_guid.insert(PlayerGuid::new(42), cid);
    let locker = world.player_get_depot_locker(cid, 1).expect("open locker");
    world
        .container_registry
        .add_container(cid, locker, Some(0), 0);

    let mut letter = Item::new_single(ITEM_LETTER);
    letter.set_text("Hero\nThais");
    let letter_id = world.items.insert(letter);
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");

    let items = world
        .container_registry
        .get(locker)
        .map_or_default(|c| c.items.clone());
    assert_eq!(items.first().copied(), Some(letter_id));
}

/// A second login of a character whose first login is still held for its mail takes
/// the place of the first, and the first connection is handed back to be closed.
#[test]
fn a_second_held_login_hands_back_the_first_connection() {
    use crate::mail::delivery::DeferredLogin;
    use tfs_rust_common::{ConnId, PlayerGuid};
    let mut world = crate::test_support::minimal_world();
    let held = |conn: u32| DeferredLogin {
        conn_id: ConnId(conn),
        name: "Offline".into(),
        operating_system: 0,
        otclient_v8: 0,
        peer_ip: 0,
        loaded: stub_loaded(99),
    };
    let guid = PlayerGuid::new(99);
    assert_eq!(world.defer_login_for_mail(guid, held(1)), None);
    assert_eq!(world.defer_login_for_mail(guid, held(2)), Some(ConnId(1)));
    assert_eq!(
        world.defer_login_for_mail(guid, held(2)),
        None,
        "the same connection again is not closed"
    );
    assert_eq!(world.mail.deferred_login[&guid].conn_id, ConnId(2));
}
