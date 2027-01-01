use super::*;
use crate::container::Container;
use crate::ids::CreatureId;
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
            client_id: ITEM_LETTER.get(),
            flags: 1 << 6,
            ..ItemType::default()
        },
    );
    db.items.insert(
        ITEM_LETTER_STAMPED,
        ItemType {
            id: ITEM_LETTER_STAMPED.get(),
            server_id: ITEM_LETTER_STAMPED.get(),
            client_id: ITEM_LETTER_STAMPED.get(),
            flags: 1 << 6,
            ..ItemType::default()
        },
    );
    db.items.insert(
        ITEM_PARCEL,
        ItemType {
            id: ITEM_PARCEL.get(),
            server_id: ITEM_PARCEL.get(),
            client_id: ITEM_PARCEL.get(),
            flags: 1 << 6,
            ..ItemType::default()
        },
    );
    db.items.insert(
        ITEM_PARCEL_STAMPED,
        ItemType {
            id: ITEM_PARCEL_STAMPED.get(),
            server_id: ITEM_PARCEL_STAMPED.get(),
            client_id: ITEM_PARCEL_STAMPED.get(),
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

fn online_player(world: &mut crate::game_world::GameWorld, name: &str, guid: u32) -> CreatureId {
    let start = Position::new(81, 80, 7);
    ensure_walkable_tile(&mut world.map, start, ItemTypeId(100));
    let mut p = test_player(name, start);
    p.guid = PlayerGuid::new(guid);
    if let Some(b) = p.persist.as_mut() {
        b.player_row.id = guid as i32;
    }
    let cid = insert_player(world, p);
    world.player_by_name.insert(name.into(), cid);
    world.player_by_guid.insert(PlayerGuid::new(guid), cid);
    cid
}

/// `sender` drops a letter to `to` from the hand onto the mailbox.
fn mail_letter(
    world: &mut crate::game_world::GameWorld,
    sender: CreatureId,
    pos: Position,
    to: &str,
) {
    let mut letter = Item::new_single(ITEM_LETTER);
    letter.set_text(format!("{to}\nThais\nHi"));
    let letter_id = world.items.insert(letter);
    world.note_item_move_for_house_save(
        Some(sender),
        &Cylinder::Inventory {
            player_id: sender,
            slot: 10,
        },
        &Cylinder::Tile { pos },
    );
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop letter");
}

fn with_scheduler(world: &mut crate::game_world::GameWorld) {
    let (tx, _game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
    world.scheduler = Some(std::rc::Rc::new(crate::scheduler::Scheduler::new(
        tx,
        tokio::runtime::Handle::current(),
    )));
}

/// The recipient's save carries the sender, or a crash gives the sender the letter back.
#[test]
fn mail_to_an_online_player_is_saved_with_the_sender() {
    let (mut world, pos) = setup_mailbox_world();
    let sender = online_player(&mut world, "Sender", 41);
    let hero = online_player(&mut world, "Hero", 42);
    mail_letter(&mut world, sender, pos, "Hero");

    let mut datas = vec![world.build_player_save_data(hero).expect("snapshot")];
    world.take_linked_house_saves(&mut datas);
    let guids: Vec<i32> = datas.iter().map(|d| d.player.id).collect();
    assert_eq!(guids, vec![42, 41]);
}

/// The write into an offline character's depot saves the sender in the same job.
#[test]
fn mail_to_an_offline_player_is_one_job_with_the_sender() {
    let _rt = crate::test_support::test_runtime().enter();
    let (mut world, pos) = setup_mailbox_world();
    with_scheduler(&mut world);
    world.houses.name_to_guid.insert("Offline".into(), 99);
    let sender = online_player(&mut world, "Sender", 41);
    world.player_saves.begin_step();
    mail_letter(&mut world, sender, pos, "Offline");

    let (_, jobs) = world.player_saves.take_for_flush();
    assert_eq!(jobs.len(), 1);
    let saved: Vec<i32> = jobs[0].players.iter().map(|d| d.player.id).collect();
    assert_eq!(saved, vec![41]);
    let mail = jobs[0].mail.as_ref().expect("the mail rides in the job");
    assert_eq!(mail.guid, PlayerGuid::new(99));
}

/// `TFS_TEST_DATABASE_URL=mysql://… cargo test -p tfs-rust-core offline_mail_commits -- --ignored`
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an empty scratch MariaDB"]
async fn offline_mail_commits_with_the_sender_and_only_once() {
    use crate::mail::append_gate::MailWrite;
    use tfs_rust_db::items::{ItemRecord, ItemStore, ItemTable};
    let url = std::env::var("TFS_TEST_DATABASE_URL").expect("TFS_TEST_DATABASE_URL");
    let db = tfs_rust_db::pool::DbPool::connect(&url, &Default::default())
        .await
        .expect("connect");
    let dir = tfs_rust_db::resolve_migrations_dir().expect("migrations dir");
    tfs_rust_db::run_migrations(&db, &dir)
        .await
        .expect("migrations");
    for sql in [
        "DELETE FROM accounts WHERE id = 9411",
        "INSERT INTO accounts (id, name, password) VALUES (9411, 'mailtest', 'x')",
        "INSERT INTO players (id, name, account_id, conditions) VALUES \
         (9441, 'Mail Sender', 9411, ''), (9499, 'Mail Target', 9411, '')",
    ] {
        db.lua_execute(sql).await.expect(sql);
    }
    let store = ItemStore::new(&db);
    let letter = |sid| ItemRecord {
        pid: 10,
        sid,
        itemtype: ITEM_LETTER.get(),
        count: 1,
        attributes: Vec::new(),
    };
    let count = async |id, table| store.load_items(id, table).await.expect("rows").len();

    let (mut world, pos) = setup_mailbox_world();
    with_scheduler(&mut world);
    world.save_db = db.clone();
    world.houses.name_to_guid.insert("Mail Target".into(), 9499);
    let sender = online_player(&mut world, "Mail Sender", 9441);

    // The sender's last save still holds the letter. A write that fails moves nothing.
    store
        .save_items(9441, ItemTable::Inventory, &[letter(101)])
        .await
        .expect("last save");
    let player = world.build_player_save_data(sender).expect("snapshot");
    let players = PlayerStore::new(&db);
    let write = async |target: u32, batch| {
        let mail = MailWrite::new(PlayerGuid::new(target), 1, ItemTable::Depot, batch);
        // Twice, as a retry after a commit whose answer was lost.
        for _ in 0..2 {
            let rows = mail.rows(&db).await?;
            players
                .save_players_and_world(&[&player], &Default::default(), None, Some(rows))
                .await?;
        }
        Ok::<_, tfs_rust_db::DbError>(())
    };
    write(9499, vec![letter(101), letter(101)])
        .await
        .expect_err("two rows with one sid are refused");
    assert_eq!(count(9441, ItemTable::Inventory).await, 1);
    assert_eq!(count(9499, ItemTable::Depot).await, 0);

    // The real path: off the sender and into the depot in one go.
    mail_letter(&mut world, sender, pos, "Mail Target");
    crate::persistence::player_save_queue::drain_player_save_queue(&mut world).await;
    assert_eq!(count(9441, ItemTable::Inventory).await, 0);
    assert_eq!(count(9499, ItemTable::Depot).await, 1);

    write(9499, vec![letter(101)]).await.expect("mail");
    assert_eq!(
        count(9499, ItemTable::Depot).await,
        2,
        "a retry adds nothing"
    );
    write(9498, vec![letter(101)])
        .await
        .expect("a deleted recipient does not hold up the sender's save");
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

/// `GetDepotNumber` (`map.c:1052`): a map town outside the `map.dat` depots is no address.
#[test]
fn non_depot_town_leaves_letter_unstamped() {
    let (mut world, pos) = setup_mailbox_world();
    world.map.towns.insert(
        10,
        TownData {
            id: 10,
            name: "Rookgaard".into(),
            temple_position: Position::new(100, 100, 7),
        },
    );
    let start = Position::new(81, 80, 7);
    ensure_walkable_tile(&mut world.map, start, ItemTypeId(100));
    let mut bob = test_player("Bob", start);
    bob.guid = PlayerGuid::new(7);
    let cid = insert_player(&mut world, bob);
    world.player_by_name.insert("Bob".into(), cid);
    world.player_by_guid.insert(PlayerGuid::new(7), cid);

    let mut rook = Item::new_single(ITEM_LETTER);
    rook.set_text("Bob\nRookgaard");
    let rook_id = world.items.insert(rook);
    world
        .internal_add_item_to_tile(pos, rook_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");
    assert_eq!(
        world.items.get(rook_id).map(|i| i.item_type),
        Some(ITEM_LETTER)
    );
    assert!(world.item_still_on_mailbox(rook_id));

    let mut thais = Item::new_single(ITEM_LETTER);
    thais.set_text("Bob\nthais");
    let thais_id = world.items.insert(thais);
    world
        .internal_add_item_to_tile(pos, thais_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");
    assert_eq!(
        world.items.get(thais_id).map(|i| i.item_type),
        Some(ITEM_LETTER_STAMPED)
    );
    assert!(!world.item_still_on_mailbox(thais_id));
}

/// `SendMail` (`moveuse.c:630-672`): with the depot not loaded the mail goes to the saved
/// depot without a capacity check, so a full locker does not refuse it.
#[test]
fn full_locker_with_depot_closed_still_gets_mail() {
    let (mut world, pos) = setup_mailbox_world();
    let start = Position::new(81, 80, 7);
    ensure_walkable_tile(&mut world.map, start, ItemTypeId(100));
    let mut hero = test_player("Hero", start);
    hero.guid = PlayerGuid::new(42);
    let cid = insert_player(&mut world, hero);
    world.player_by_name.insert("Hero".into(), cid);
    world.player_by_guid.insert(PlayerGuid::new(42), cid);
    let locker = world.player_get_depot_locker(cid, 1).expect("locker");
    for _ in 0..30 {
        if world.container_is_slot_full(locker) {
            break;
        }
        let filler = world.items.insert(Item::new_single(ITEM_LABEL));
        crate::house::add_to_container_front(&mut world, locker, filler);
    }
    assert!(world.container_is_slot_full(locker), "locker filled");

    let mut letter = Item::new_single(ITEM_LETTER);
    letter.set_text("Hero\nThais");
    let letter_id = world.items.insert(letter);
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");
    assert_eq!(
        world.items.get(letter_id).map(|i| i.item_type),
        Some(ITEM_LETTER_STAMPED)
    );
    assert!(
        world
            .container_registry
            .get(locker)
            .is_some_and(|c| c.items.first() == Some(&letter_id))
    );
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

/// What `spawn_mail_append` does without an I/O runtime: mark the queued mail in flight
/// and return the batch it would prepend to the recipient's depot rows.
fn start_mail_write(
    world: &mut crate::game_world::GameWorld,
    guid: PlayerGuid,
) -> Vec<tfs_rust_db::items::ItemRecord> {
    use crate::mail::delivery::MailPersistState;
    let mut batch = Vec::new();
    for p in &mut world.mail.outbox.get_mut(&guid).expect("outbox").pending {
        if p.persist == MailPersistState::Queued {
            crate::depot_append::prepend_offset_records(&mut batch, p.records.clone());
            p.persist = MailPersistState::InFlight(1);
        }
    }
    batch
}

/// Write the in-flight mail into `db` (the recipient's depot rows) and ack it.
fn finish_mail_write(
    world: &mut crate::game_world::GameWorld,
    guid: PlayerGuid,
    db: &mut Vec<tfs_rust_db::items::ItemRecord>,
    batch: Vec<tfs_rust_db::items::ItemRecord>,
) {
    *db = crate::mail::append_gate::rows_with_mail(Ok::<_, ()>(std::mem::take(db)), batch)
        .expect("rows");
    world.apply_mail_delivery_finished(guid, 1, true);
}

fn queue_offline_parcel(world: &mut crate::game_world::GameWorld, pos: Position) -> ItemId {
    world.houses.name_to_guid.insert("Offline".into(), 99);
    let parcel_id = world.items.insert(Item::new_single(ITEM_PARCEL));
    let mut label = Item::new_single(ITEM_LABEL);
    label.set_text("Offline\nThais");
    let label_id = world.items.insert(label);
    let mut parcel = Container::new(parcel_id, 10);
    parcel.internal_add_item_front(label_id);
    world.container_registry.register(parcel);
    world
        .internal_add_item_to_tile(pos, parcel_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop parcel");
    parcel_id
}

#[test]
fn login_after_ack_does_not_duplicate() {
    let (mut world, pos) = setup_mailbox_world();
    queue_offline_letter(&mut world, pos);
    let guid = PlayerGuid::new(99);
    let mut db = Vec::new();
    let batch = start_mail_write(&mut world, guid);
    finish_mail_write(&mut world, guid, &mut db, batch);
    let records = db;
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
    start_mail_write(&mut world, PlayerGuid::new(99));
    world.apply_mail_delivery_finished(PlayerGuid::new(99), 1, false);
    let pending = &world
        .mail
        .outbox
        .get(&tfs_rust_common::PlayerGuid::new(99))
        .expect("kept after fail")
        .pending;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].item_ids, vec![letter_id]);
}

/// A load that started before the mail write was confirmed may lack the mail: it is
/// loaded again rather than patched, so the DB stays the only copy.
#[test]
fn load_started_before_the_ack_is_loaded_again() {
    use crate::persistence::player_save_queue::LoginSaveGate;
    let (mut world, pos) = setup_mailbox_world();
    let guid = PlayerGuid::new(99);
    let conn = tfs_rust_common::ConnId(5);
    world.player_saves.note_load_started(conn);
    queue_offline_letter(&mut world, pos);
    let mut db = Vec::new();
    let batch = start_mail_write(&mut world, guid);
    finish_mail_write(&mut world, guid, &mut db, batch);
    assert!(
        !world.mail.outbox.contains_key(&guid),
        "written mail leaves"
    );
    assert_eq!(
        world.player_saves.login_gate(guid, conn),
        LoginSaveGate::Reload
    );
}

/// A parcel and then a letter to an offline character, both written: the login sees the
/// three DB rows (parcel, label, letter) once, not the outbox copies on top of them.
#[test]
fn two_written_mails_land_once_at_login() {
    let (mut world, pos) = setup_mailbox_world();
    let guid = PlayerGuid::new(99);
    let mut db = Vec::new();
    let parcel = queue_offline_parcel(&mut world, pos);
    let batch = start_mail_write(&mut world, guid);
    finish_mail_write(&mut world, guid, &mut db, batch);
    let letter = queue_offline_letter(&mut world, pos);
    let batch = start_mail_write(&mut world, guid);
    finish_mail_write(&mut world, guid, &mut db, batch);
    assert_eq!(db.len(), 3);
    assert!(!world.mail.outbox.contains_key(&guid));
    assert!(
        world.items_pending_release.contains(&parcel)
            && world.items_pending_release.contains(&letter),
        "the serialized mail's live items are freed once written"
    );

    assert!(!world.mail_login_should_defer(guid));
    let mut loaded = stub_loaded(99);
    loaded.items.depot = db;
    world.apply_outbox_to_loaded(guid, &mut loaded);
    assert_eq!(loaded.items.depot.len(), 3);
}

/// The login load finishes while the letter's write is still in flight: it is held,
/// loaded again on the ack, and then sees each mail once.
#[test]
fn login_during_the_second_write_sees_each_mail_once() {
    use crate::persistence::player_save_queue::{LoginReload, LoginSaveGate};
    let (mut world, pos) = setup_mailbox_world();
    let guid = PlayerGuid::new(99);
    let conn = tfs_rust_common::ConnId(5);
    let mut db = Vec::new();
    queue_offline_parcel(&mut world, pos);
    let batch = start_mail_write(&mut world, guid);
    finish_mail_write(&mut world, guid, &mut db, batch);
    queue_offline_letter(&mut world, pos);
    let batch = start_mail_write(&mut world, guid);

    world.player_saves.note_load_started(conn);
    assert_eq!(
        world.player_saves.login_gate(guid, conn),
        LoginSaveGate::Ready
    );
    assert!(world.mail_login_should_defer(guid));
    let held = LoginReload {
        conn_id: conn,
        name: "Offline".into(),
        operating_system: 0,
        otclient_v8: 0,
        peer_ip: 0,
    };
    assert_eq!(world.defer_login_for_mail(guid, held), None);
    assert!(world.take_deferred_login_if_mail_ready(guid).is_none());

    finish_mail_write(&mut world, guid, &mut db, batch);
    let reload = world
        .take_deferred_login_if_mail_ready(guid)
        .expect("held login is loaded again");
    assert_eq!(reload.conn_id, conn);

    world.player_saves.note_load_started(conn);
    assert_eq!(
        world.player_saves.login_gate(guid, conn),
        LoginSaveGate::Ready
    );
    assert!(!world.mail_login_should_defer(guid));
    let mut loaded = stub_loaded(99);
    loaded.items.depot = db;
    world.apply_outbox_to_loaded(guid, &mut loaded);
    assert_eq!(loaded.items.depot.len(), 3, "parcel, label, letter");
}

/// Opcodes of the packets `conn` got, in order, keeping only those in `wanted`.
fn sent_opcodes(
    world: &crate::game_world::GameWorld,
    conn: tfs_rust_common::ConnId,
    wanted: &[u8],
) -> Vec<u8> {
    world.sessions.outgoing.get(&conn).map_or_default(|pkts| {
        pkts.iter()
            .filter_map(|p| p.as_ref().first().copied())
            .filter(|op| wanted.contains(op))
            .collect()
    })
}

/// The first packet with opcode `op` that `conn` got.
fn first_packet(
    world: &crate::game_world::GameWorld,
    conn: tfs_rust_common::ConnId,
    op: u8,
) -> Vec<u8> {
    world
        .sessions
        .outgoing
        .get(&conn)
        .and_then(|pkts| pkts.iter().find(|p| p.as_ref().first() == Some(&op)))
        .map_or_default(|p| p.as_ref().to_vec())
}

fn carries_type(packet: &[u8], ty: ItemTypeId) -> bool {
    packet.windows(2).any(|w| w == ty.get().to_le_bytes())
}

const TILE_ADD: u8 = 0x6A;
const TILE_UPDATE: u8 = 0x6B;
const TILE_REMOVE: u8 = 0x6C;
const TILE_OPCODES: [u8; 3] = [TILE_ADD, TILE_UPDATE, TILE_REMOVE];

/// The mailbox world with a spectator next to the mailbox: `(world, mailbox, conn)`.
fn watched_mailbox_world() -> (
    crate::game_world::GameWorld,
    Position,
    tfs_rust_common::ConnId,
) {
    let (mut world, pos) = setup_mailbox_world();
    let conn = tfs_rust_common::ConnId(78);
    crate::test_support::insert_spectator_player(
        &mut world,
        conn,
        test_player("Watcher", Position::new(80, 81, 7)),
    );
    (world, pos, conn)
}

/// [`watched_mailbox_world`] whose name lookups really start (scheduler + I/O runtime).
fn lookup_world() -> (
    crate::game_world::GameWorld,
    Position,
    tfs_rust_common::ConnId,
    tokio::runtime::EnterGuard<'static>,
) {
    let rt = crate::test_support::test_runtime().enter();
    let (mut world, pos, conn) = watched_mailbox_world();
    let (tx, _game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
    world.scheduler = Some(std::rc::Rc::new(crate::scheduler::Scheduler::new(
        tx,
        tokio::runtime::Handle::current(),
    )));
    (world, pos, conn, rt)
}

/// Drop a letter for a name neither online nor cached: its lookup starts.
fn drop_letter_for_lookup(world: &mut crate::game_world::GameWorld, pos: Position) -> ItemId {
    let mut letter = Item::new_single(ITEM_LETTER);
    letter.set_text("Hero\nThais");
    let letter_id = world.items.insert(letter);
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");
    assert!(
        world.mail.lookups.contains_key(&letter_id),
        "lookup started"
    );
    letter_id
}

/// `SendMail` (`moveuse.c:620-622`) finds the character synchronously: an unknown name
/// returns before anything moves, so nobody sees the letter leave or come back.
#[test]
fn unknown_name_leaves_the_letter_untouched_on_the_mailbox() {
    use slotmap::Key;
    let (mut world, pos, conn, _rt) = lookup_world();
    world.sessions.outgoing.clear();
    let letter_id = drop_letter_for_lookup(&mut world, pos);
    let stack = world
        .map
        .get_tile(pos)
        .and_then(|t| t.get_item_stack_pos(letter_id));
    assert!(
        world.item_still_on_mailbox(letter_id),
        "stays during lookup"
    );
    world.apply_mail_lookup_finished(letter_id.data().as_ffi(), 1, None);
    assert_eq!(
        sent_opcodes(&world, conn, &TILE_OPCODES),
        vec![TILE_ADD],
        "only the drop itself; no removal or re-add"
    );
    assert_eq!(
        world.items.get(letter_id).map(|i| i.item_type),
        Some(ITEM_LETTER)
    );
    assert_eq!(
        world
            .map
            .get_tile(pos)
            .and_then(|t| t.get_item_stack_pos(letter_id)),
        stack,
        "same place on the mailbox"
    );
    assert!(world.mail.lookups.is_empty());
}

#[test]
fn lookup_success_delivers_letter_from_the_mailbox_to_locker() {
    use slotmap::Key;
    let (mut world, pos, _conn, _rt) = lookup_world();
    let letter_id = drop_letter_for_lookup(&mut world, pos);
    let start = Position::new(81, 80, 7);
    ensure_walkable_tile(&mut world.map, start, ItemTypeId(100));
    let mut hero = test_player("Hero", start);
    hero.guid = PlayerGuid::new(42);
    let cid = insert_player(&mut world, hero);
    world.player_by_guid.insert(PlayerGuid::new(42), cid);

    world.apply_mail_lookup_finished(letter_id.data().as_ffi(), 1, Some(PlayerGuid::new(42)));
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

/// Picked up during the lookup: the drop the lookup answered is over, nothing is sent.
#[test]
fn letter_taken_off_the_mailbox_during_lookup_is_not_delivered() {
    use slotmap::Key;
    let (mut world, pos, _conn, _rt) = lookup_world();
    let letter_id = drop_letter_for_lookup(&mut world, pos);
    let elsewhere = Position::new(82, 80, 7);
    ensure_walkable_tile(&mut world.map, elsewhere, ItemTypeId(100));
    world
        .detach_item_from_tile(pos, letter_id)
        .expect("pick up");
    world
        .internal_add_item_to_tile(elsewhere, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop elsewhere");
    world.houses.name_to_guid.insert("Hero".into(), 42);

    world.apply_mail_lookup_finished(letter_id.data().as_ffi(), 1, Some(PlayerGuid::new(42)));
    assert_eq!(
        world.items.get(letter_id).map(|i| i.item_type),
        Some(ITEM_LETTER)
    );
    assert_eq!(world.mail_tile_pos(letter_id), Some(elsewhere));
    assert!(world.mail.outbox.is_empty());
}

/// Picked up, readdressed to no depot town and dropped again during the lookup: the
/// result answers the first drop, and the second drop's `SendMail` sends nothing.
#[test]
fn letter_dropped_again_during_lookup_follows_its_new_address() {
    use slotmap::Key;
    let (mut world, pos, _conn, _rt) = lookup_world();
    let letter_id = drop_letter_for_lookup(&mut world, pos);
    world
        .detach_item_from_tile(pos, letter_id)
        .expect("pick up");
    if let Some(letter) = world.items.get_mut(letter_id) {
        letter.set_text("Hero\nNowhere");
    }
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop again");
    world.houses.name_to_guid.insert("Hero".into(), 42);

    world.apply_mail_lookup_finished(letter_id.data().as_ffi(), 1, Some(PlayerGuid::new(42)));
    assert_eq!(
        world.items.get(letter_id).map(|i| i.item_type),
        Some(ITEM_LETTER)
    );
    assert!(world.item_still_on_mailbox(letter_id));
    assert!(world.mail.outbox.is_empty());
    assert!(world.mail.lookups.is_empty());
}

/// The letter never leaves the map while its lookup runs, so a shutdown then (the
/// result is never applied) saves it with the map like any other item.
#[test]
fn letter_stays_on_the_map_while_its_lookup_runs() {
    let (mut world, pos, _conn, _rt) = lookup_world();
    let letter_id = drop_letter_for_lookup(&mut world, pos);
    assert!(
        world
            .map
            .get_tile(pos)
            .is_some_and(|t| t.get_item_stack_pos(letter_id).is_some()),
        "on the mailbox tile"
    );
    assert_eq!(
        world.items.get(letter_id).and_then(|i| i.parent),
        Some(Cylinder::Tile { pos })
    );
}

/// `SendMail` with the depot not loaded (`moveuse.c:647-651`): `Change` to the stamped
/// type on the mailbox first, then `Delete` removes it.
#[test]
fn offline_mail_is_stamped_on_the_mailbox_before_it_is_removed() {
    let (mut world, pos, conn) = watched_mailbox_world();
    world.sessions.outgoing.clear();
    queue_offline_letter(&mut world, pos);
    assert_eq!(
        sent_opcodes(&world, conn, &TILE_OPCODES),
        vec![TILE_ADD, TILE_UPDATE, TILE_REMOVE]
    );
    assert!(carries_type(
        &first_packet(&world, conn, TILE_UPDATE),
        ITEM_LETTER_STAMPED
    ));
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

/// `SendMail` to a player standing on that depot (`moveuse.c:631-637`): `Move` adds the
/// unstamped letter to the open locker, `Change` then updates it to the stamped type,
/// then "New mail has arrived.".
#[test]
fn loaded_depot_gets_the_letter_then_its_stamp_then_the_notice() {
    let (mut world, pos) = setup_mailbox_world();
    let conn = tfs_rust_common::ConnId(79);
    let mut hero = test_player("Hero", Position::new(81, 80, 7));
    hero.guid = PlayerGuid::new(42);
    let cid = crate::test_support::insert_spectator_player(&mut world, conn, hero);
    world.player_by_name.insert("Hero".into(), cid);
    world.player_by_guid.insert(PlayerGuid::new(42), cid);
    world.stepping_tiles.open_depot.insert(cid, 1);
    let locker = world.player_get_depot_locker(cid, 1).expect("locker");
    world
        .container_registry
        .add_container(cid, locker, Some(0), 0);
    world.sessions.outgoing.clear();

    let mut letter = Item::new_single(ITEM_LETTER);
    letter.set_text("Hero\nThais");
    let letter_id = world.items.insert(letter);
    world
        .internal_add_item_to_tile(pos, letter_id, crate::cylinder::CylinderFlags::NONE)
        .expect("drop");

    const CONTAINER_ADD: u8 = 0x70;
    const CONTAINER_UPDATE: u8 = 0x71;
    const TEXT_MESSAGE: u8 = 0xB4;
    assert_eq!(
        sent_opcodes(
            &world,
            conn,
            &[
                TILE_UPDATE,
                TILE_REMOVE,
                CONTAINER_ADD,
                CONTAINER_UPDATE,
                TEXT_MESSAGE
            ]
        ),
        vec![TILE_REMOVE, CONTAINER_ADD, CONTAINER_UPDATE, TEXT_MESSAGE]
    );
    assert!(carries_type(
        &first_packet(&world, conn, CONTAINER_ADD),
        ITEM_LETTER
    ));
    assert!(carries_type(
        &first_packet(&world, conn, CONTAINER_UPDATE),
        ITEM_LETTER_STAMPED
    ));
    assert_eq!(
        world
            .container_registry
            .get(locker)
            .and_then(|c| c.items.first().copied()),
        Some(letter_id)
    );
}

/// A sender with the parcel (and a bag inside it) open next to the mailbox.
/// Returns `(sender, conn, parcel window, bag window, parcel)`.
fn open_parcel_windows(
    world: &mut crate::game_world::GameWorld,
    addressee: &str,
) -> (
    crate::ids::CreatureId,
    tfs_rust_common::ConnId,
    u8,
    u8,
    ItemId,
) {
    let conn = tfs_rust_common::ConnId(77);
    let sender = crate::test_support::insert_spectator_player(
        world,
        conn,
        test_player("Sender", Position::new(80, 81, 7)),
    );
    let parcel_id = world.items.insert(Item::new_single(ITEM_PARCEL));
    let mut label = Item::new_single(ITEM_LABEL);
    label.set_text(format!("{addressee}\nThais"));
    let label_id = world.items.insert(label);
    let bag_id = world.items.insert(Item::new_single(ITEM_PARCEL));
    let coin_id = world.items.insert(Item::new_single(2148));
    let mut bag = Container::new(bag_id, 8);
    bag.internal_add_item_front(coin_id);
    bag.parent_container = Some(parcel_id);
    world.container_registry.register(bag);
    let mut parcel = Container::new(parcel_id, 10);
    parcel.internal_add_item_front(bag_id);
    parcel.internal_add_item_front(label_id);
    world.container_registry.register(parcel);
    let parcel_cid = world
        .container_registry
        .assign_cid(sender, parcel_id)
        .expect("parcel window");
    let bag_cid = world
        .container_registry
        .assign_cid(sender, bag_id)
        .expect("bag window");
    // Laid on the box with its mailbox flag off, so it is not mailed yet.
    let mailbox = Position::new(80, 80, 7);
    let set_mailbox = |world: &mut crate::game_world::GameWorld, on: bool| {
        if let Some(t) = world.map.get_tile_mut(mailbox) {
            t.body_mut().flags = if on {
                t.body().flags | tile_flags::MAILBOX
            } else {
                t.body().flags & !tile_flags::MAILBOX
            };
        }
    };
    set_mailbox(world, false);
    world
        .internal_add_item_to_tile(mailbox, parcel_id, crate::cylinder::CylinderFlags::NONE)
        .expect("parcel on mailbox");
    set_mailbox(world, true);
    world.sessions.outgoing.clear();
    (sender, conn, parcel_cid, bag_cid, parcel_id)
}

fn assert_parcel_windows_closed(
    world: &mut crate::game_world::GameWorld,
    sender: crate::ids::CreatureId,
    conn: tfs_rust_common::ConnId,
    windows: [u8; 2],
) {
    for ccid in windows {
        assert!(
            world
                .sessions
                .outgoing
                .get(&conn)
                .is_some_and(|pkts| pkts.iter().any(|p| p.as_ref() == [0x6F, ccid])),
            "window {ccid} gets 0x6F"
        );
        let from = Position::new(0xFFFF, 0x40 | u16::from(ccid), 0);
        assert!(
            world
                .internal_get_thing_move(sender, from, 0, 2148)
                .is_none()
        );
        // Sprite 0 is the client's map-container no-op; any real sprite reaches the lookup.
        assert!(
            world
                .player_move_thing(
                    conn,
                    sender,
                    from,
                    2148,
                    0,
                    Position::new(80, 81, 7),
                    1,
                    std::time::Instant::now(),
                    None,
                )
                .is_err(),
            "nothing can be taken out of mailed window {ccid}"
        );
    }
}

/// `SendMail` to an offline character: `Delete(Obj)` force-closes every window on the
/// parcel and on containers inside it before its contents are serialized away.
#[test]
fn mailing_an_open_parcel_offline_closes_its_windows() {
    let (mut world, pos) = setup_mailbox_world();
    world.houses.name_to_guid.insert("Offline".into(), 99);
    let (sender, conn, parcel_cid, bag_cid, parcel) = open_parcel_windows(&mut world, "Offline");
    let from = Position::new(0xFFFF, 0x40 | u16::from(bag_cid), 0);
    assert!(
        world
            .internal_get_thing_move(sender, from, 0, 2148)
            .is_some(),
        "bag window is usable before mailing"
    );
    world.apply_mailbox_send(pos, parcel);
    assert!(world.mail.outbox.contains_key(&PlayerGuid::new(99)));
    assert_parcel_windows_closed(&mut world, sender, conn, [parcel_cid, bag_cid]);
}

/// `SendMail` to an online character standing on that depot: `Move(0, …)` force-closes
/// the windows on the parcel (`CloseContainer(Obj, true)`).
#[test]
fn mailing_an_open_parcel_to_an_online_depot_closes_its_windows() {
    let (mut world, pos) = setup_mailbox_world();
    let start = Position::new(81, 80, 7);
    ensure_walkable_tile(&mut world.map, start, ItemTypeId(100));
    let mut hero = test_player("Hero", start);
    hero.guid = PlayerGuid::new(42);
    let hero_cid = insert_player(&mut world, hero);
    world.player_by_name.insert("Hero".into(), hero_cid);
    world.player_by_guid.insert(PlayerGuid::new(42), hero_cid);
    world.stepping_tiles.open_depot.insert(hero_cid, 1);
    let (sender, conn, parcel_cid, bag_cid, parcel) = open_parcel_windows(&mut world, "Hero");
    world.apply_mailbox_send(pos, parcel);
    let locker = world.player_get_depot_locker(hero_cid, 1).expect("locker");
    assert!(
        world
            .container_registry
            .get(locker)
            .is_some_and(|c| c.items.contains(&parcel))
    );
    assert_parcel_windows_closed(&mut world, sender, conn, [parcel_cid, bag_cid]);
}

/// A second login of a character whose first login is still held for its mail takes
/// the place of the first, and the first connection is handed back to be closed.
#[test]
fn a_second_held_login_hands_back_the_first_connection() {
    use crate::persistence::player_save_queue::LoginReload;
    use tfs_rust_common::{ConnId, PlayerGuid};
    let mut world = crate::test_support::minimal_world();
    let held = |conn: u32| LoginReload {
        conn_id: ConnId(conn),
        name: "Offline".into(),
        operating_system: 0,
        otclient_v8: 0,
        peer_ip: 0,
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
