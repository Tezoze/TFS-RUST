use crate::cylinder::{Cylinder, CylinderFlags};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::item::attributes::DecayState;
use crate::test_support::{insert_player, minimal_world, test_player};
use crate::tile::Tile;
use tfs_rust_common::{ItemTypeId, Position};
use tfs_rust_content::otb::ItemType;

/// Lit torch: 100 s, then gone.
const TORCH: u16 = 2051;
const BAG: u16 = 1987;
const DEPOT: u32 = 1;

fn depot_world() -> (GameWorld, CreatureId, ItemId, ItemId) {
    let mut world = minimal_world();
    world.mechanics.profile.decay_clock = crate::formulas::DecayClockModel::ServerMilliseconds;
    world.clock.server_ms = 10_000;
    let mut torch = ItemType::default();
    torch.id = TORCH;
    torch.server_id = TORCH;
    torch.decay_time = 100;
    torch.decay_to = 0;
    let mut items = std::collections::HashMap::clone(&world.items_db.items);
    items.insert(ItemTypeId(TORCH), torch);
    let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
    world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
        items,
        client_to_server,
    });
    let cid = insert_player(&mut world, test_player("Depot", Position::new(50, 50, 7)));
    let chest = world
        .player_get_depot_chest(cid, DEPOT, true)
        .expect("depot chest");
    let locker = world
        .player_get_depot_locker(cid, DEPOT)
        .expect("depot locker");
    (world, cid, locker, chest)
}

fn scheduled_ms(world: &GameWorld, iid: ItemId) -> Option<u64> {
    world.decay.remaining_ms(iid, world.clock.server_ms)
}

fn saved_duration(world: &GameWorld, iid: ItemId) -> i32 {
    let item = world.items.get(iid).expect("item");
    let blob = crate::game_world::save::write_item_blob_live(world, iid, item);
    crate::item::blob::parse_item_blob(&blob, false)
        .expect("parse")
        .attrs
        .get_duration_raw()
}

/// `LoadDepotBox` / `SaveDepotBox` (`moveuse.c:1067` / `:1076`): a lit torch in the depot
/// burns only while its owner stands on the switch, and keeps the time it had left.
#[test]
fn depot_torch_burns_only_while_the_depot_is_loaded() {
    let (mut world, cid, locker, chest) = depot_world();
    let torch = world.items.insert(Item::new_single(TORCH));
    world
        .container_add_thing(chest, 0, torch)
        .expect("torch into depot");
    assert_eq!(scheduled_ms(&world, torch), None, "unloaded depot: no cron");

    world.load_depot_box(cid, DEPOT, locker);
    assert_eq!(scheduled_ms(&world, torch), Some(100_000));
    assert_eq!(saved_duration(&world, torch), 100_000);

    world.clock.server_ms += 40_000;
    assert_eq!(
        saved_duration(&world, torch),
        60_000,
        "save writes time left"
    );
    world.unload_depot_box(cid);
    assert_eq!(scheduled_ms(&world, torch), None, "step off pauses");
    let item = world.items.get(torch).expect("torch");
    assert_eq!(item.decaying(), DecayState::False);
    assert_eq!(saved_duration(&world, torch), 60_000);

    world.clock.server_ms += 500_000;
    world.load_depot_box(cid, DEPOT, locker);
    assert_eq!(
        scheduled_ms(&world, torch),
        Some(60_000),
        "resumes, not restarts"
    );
}

/// A bag holding a burning torch carried into an unloaded depot pauses the torch; carried
/// back out onto the map, the torch burns on from where it stopped.
#[test]
fn contents_carried_across_an_unloaded_depot_pause_and_resume() {
    let (mut world, _cid, _locker, chest) = depot_world();
    let pos = Position::new(52, 50, 7);
    world.map.insert_tile(pos, Tile::empty_normal());
    let bag = world.items.insert(Item::new_single(BAG));
    world
        .container_registry
        .register(crate::container::Container::new(bag, 8));
    world
        .internal_add_item_to_tile(pos, bag, CylinderFlags::NO_LIMIT)
        .expect("bag on tile");
    let torch = world.items.insert(Item::new_single(TORCH));
    world
        .container_add_thing(bag, 0, torch)
        .expect("torch in bag");
    assert_eq!(scheduled_ms(&world, torch), Some(100_000));

    world.clock.server_ms += 30_000;
    world.detach_item_from_tile(pos, bag).expect("lift bag");
    world
        .container_add_thing(chest, 0, bag)
        .expect("bag into depot");
    assert_eq!(scheduled_ms(&world, torch), None);
    assert_eq!(saved_duration(&world, torch), 70_000);

    world.clock.server_ms += 300_000;
    world
        .container_detach_item(chest, bag)
        .expect("bag out of depot");
    world
        .internal_add_item_to_tile(pos, bag, CylinderFlags::NO_LIMIT)
        .expect("bag back on tile");
    assert_eq!(
        world.items.get(torch).and_then(|i| i.parent),
        Some(Cylinder::Container {
            item_id: bag,
            index: crate::cylinder::INDEX_WHEREEVER,
        })
    );
    assert_eq!(scheduled_ms(&world, torch), Some(70_000));
}
