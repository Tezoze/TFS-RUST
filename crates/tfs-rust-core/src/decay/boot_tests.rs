use std::path::Path;

use tfs_rust_common::{ItemTypeId, Position};

use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::ItemId;
use crate::item::Item;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_world_with_synthetic_ground_data, ensure_walkable_tile,
};
use crate::tile::flags;

const POS: Position = Position { x: 80, y: 80, z: 7 };
const GRASS: ItemTypeId = ItemTypeId(102);
const CHEST: u16 = 2472;
/// Spikes that are down: up after 1 s, down again after 3.
const HOLES: u16 = 2147;
const SPIKES: u16 = 2148;
/// A torch that burnt down is gone after 300 s.
const BURNT_TORCH: u16 = 2926;

/// The item types of 7.72 and one field.
fn world() -> GameWorld {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let mut world =
        beat_driven_world_with_synthetic_ground_data(&data, Some(TEST_SYNTHETIC_GROUND_WP.get()))
            .expect("world");
    ensure_walkable_tile(&mut world.map, POS, GRASS);
    world
}

/// As `Map::from_otbm` leaves an object: placed, and nothing told of it.
fn lay(world: &mut GameWorld, id: u16) -> ItemId {
    let mut item = Item::new_single(id);
    item.parent = Some(Cylinder::Tile { pos: POS });
    let item = world.items.insert(item);
    let body = world.map.get_tile_mut(POS).expect("tile").body_mut();
    body.down_items_mut().insert(0, item);
    item
}

fn put_inside(world: &mut GameWorld, container: ItemId, id: u16) -> ItemId {
    let mut item = Item::new_single(id);
    item.parent = Some(Cylinder::Container {
        item_id: container,
        index: crate::cylinder::INDEX_WHEREEVER,
    });
    let item = world.items.insert(item);
    world.map.loaded_container_contents = vec![(container, vec![item])];
    world.register_loaded_map_containers();
    item
}

fn rounds(world: &mut GameWorld, n: u32) {
    for _ in 0..n {
        world.clock.round_nr += 1;
        let due = world.decay.tick(world.decay_clock_now());
        world.process_decay_expiry(&due);
    }
}

fn type_of(world: &GameWorld, item: ItemId) -> Option<u16> {
    world.items.get(item).map(|i| i.item_type.get())
}

/// `LoadMap` → `LoadObjects` → `AppendObject` → `ChangeObject` → `CronExpire` (`map.cc`).
#[test]
fn a_new_world_starts_the_things_of_its_map() {
    let mut old = world();
    let trap = lay(&mut old, HOLES);
    let mut world = GameWorld::new(
        old.map,
        old.items,
        Box::new(crate::event_dispatcher::NullEventDispatcher),
        old.config,
        old.db,
        crate::spawn::SpawnManager::from_zones(Vec::new()),
        old.items_db,
        old.monsters_db,
        old.npcs_db,
        old.groups,
        old.vocations,
        old.codec,
        old.mechanics,
    );
    rounds(&mut world, 1);
    assert_eq!(type_of(&world, trap), Some(SPIKES));
    rounds(&mut world, 3);
    assert_eq!(type_of(&world, trap), Some(HOLES));
    rounds(&mut world, 1);
    assert_eq!(type_of(&world, trap), Some(SPIKES));
}

#[test]
fn a_thing_in_a_chest_of_the_map_starts() {
    let mut world = world();
    let chest = lay(&mut world, CHEST);
    let torch = put_inside(&mut world, chest, BURNT_TORCH);
    world.start_map_decay();
    rounds(&mut world, 299);
    assert_eq!(type_of(&world, torch), Some(BURNT_TORCH));
    rounds(&mut world, 1);
    assert_eq!(type_of(&world, torch), None);
}

/// The rewards of the quest chests of 8.0 and 8.60 lie in the chest, among them an ice cream cone
/// that melts in two minutes.
#[test]
fn a_reward_in_a_quest_chest_waits_for_its_finder() {
    let numbers: [fn(&mut Item); 2] = [|i| i.set_unique_id(4038), |i| i.set_action_id(2000)];
    for number in numbers {
        let mut world = world();
        let chest = lay(&mut world, CHEST);
        number(world.items.get_mut(chest).expect("chest"));
        let reward = put_inside(&mut world, chest, BURNT_TORCH);
        world.start_map_decay();
        world.start_decay(chest);
        rounds(&mut world, 301);
        assert_eq!(type_of(&world, reward), Some(BURNT_TORCH));

        // Whoever takes it out starts it.
        world
            .container_registry
            .get_mut(chest)
            .expect("chest")
            .items
            .clear();
        world
            .internal_add_item_to_tile(POS, reward, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("placed");
        rounds(&mut world, 300);
        assert_eq!(type_of(&world, reward), None);
    }
}

/// `RefreshSector` → `LoadObjects`: what comes back is new and starts over.
#[test]
fn a_restored_field_decays_again() {
    let mut world = world();
    let body = world.map.get_tile_mut(POS).expect("tile").body_mut();
    body.flags |= flags::REFRESH;
    world.map.refresh_positions.insert(POS);
    let torch = lay(&mut world, BURNT_TORCH);
    world.start_map_decay();
    rounds(&mut world, 300);
    assert_eq!(type_of(&world, torch), None);

    assert_eq!(world.refresh_map(), 1);
    let there = |world: &GameWorld| {
        world
            .map
            .get_tile(POS)
            .expect("tile")
            .body()
            .down_items()
            .to_vec()
    };
    let again = there(&world);
    assert_eq!(again.len(), 1);
    assert_eq!(type_of(&world, again[0]), Some(BURNT_TORCH));
    rounds(&mut world, 299);
    assert_eq!(there(&world), again);
    rounds(&mut world, 1);
    assert!(there(&world).is_empty());
}
