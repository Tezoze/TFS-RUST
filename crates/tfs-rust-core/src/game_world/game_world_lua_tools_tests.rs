use super::*;
use crate::test_support::{
    ensure_walkable_tile, insert_player, minimal_world, pickup_item_type, test_player,
};
use crate::tile::{Tile, TileBody};
use std::sync::Arc;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::PlayerGuid;
use tfs_rust_common::ScriptContext;
use tfs_rust_common::enums::ZoneType;

fn register_item_type(world: &mut GameWorld, id: u16, stackable: bool) {
    let mut it = pickup_item_type(ItemTypeId(id));
    it.id = id;
    if stackable {
        it.flags = 1 << 7;
    }
    let mut db = (*world.items_db).clone();
    db.items.insert(ItemTypeId(id), it);
    world.items_db = Arc::new(db);
}

fn register_ground_type(world: &mut GameWorld, id: u16) {
    use tfs_rust_content::otb::ItemType;
    let mut it = pickup_item_type(ItemTypeId(id));
    it.id = id;
    it.server_id = id;
    it.group = ItemType::GROUP_GROUND;
    let mut db = (*world.items_db).clone();
    db.items.insert(ItemTypeId(id), it);
    world.items_db = Arc::new(db);
}

/// Splash 2016/2019: OTB `GROUP_SPLASH` + FLAG_ALWAYSONTOP, typical order 2.
fn register_splash_type(world: &mut GameWorld, id: u16) {
    use tfs_rust_content::otb::ItemType;
    let mut it = pickup_item_type(ItemTypeId(id));
    it.id = id;
    it.server_id = id;
    it.group = ItemType::GROUP_SPLASH;
    it.flags = 1 << 13; // FLAG_ALWAYSONTOP
    it.always_on_top_order = 2;
    let mut db = (*world.items_db).clone();
    db.items.insert(ItemTypeId(id), it);
    world.items_db = Arc::new(db);
}

/// Unmoveable furniture — 772 `objects.srv` Bottom (no LiquidPool). Not TAKE.
fn register_bottom_blocker_type(world: &mut GameWorld, id: u16) {
    use tfs_rust_content::otb::ItemType;
    let it = ItemType {
        id,
        server_id: id,
        client_id: id,
        flags: 1 << 0,          // FLAG_BLOCK_SOLID
        allow_pickupable: true, // place-onto, not TAKE
        always_on_top_order: 2,
        ..ItemType::default()
    };
    let mut db = (*world.items_db).clone();
    db.items.insert(ItemTypeId(id), it);
    world.items_db = Arc::new(db);
}

/// Corpse without TAKE — still not Bottom in `objects.srv`.
fn register_unmoveable_corpse_type(world: &mut GameWorld, id: u16) {
    use tfs_rust_content::otb::ItemType;
    let mut it = ItemType {
        id,
        server_id: id,
        client_id: id,
        ..ItemType::default()
    };
    it.xml_attributes
        .insert("corpsetype".into(), "blood".into());
    let mut db = (*world.items_db).clone();
    db.items.insert(ItemTypeId(id), it);
    world.items_db = Arc::new(db);
}

#[test]
fn lua_script_add_skill_tries_advances_fishing() {
    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("Fisher", pos));
    let id = cid.data().as_ffi();
    let before = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.skills.fishing_tries,
        _ => panic!("player"),
    };
    assert!(world.lua_script_add_skill_tries(id, 6, 1).unwrap());
    let after = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.skills.fishing_tries,
        _ => panic!("player"),
    };
    assert_eq!(after, before + 1);
    assert_eq!(world.get_player_effective_skill(id, 6), Some(10));
    assert!(!world.lua_script_add_skill_tries(0, 6, 1).unwrap());
}

#[test]
fn lua_script_tile_add_item_and_create_item_land_on_tile() {
    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    register_item_type(&mut world, 2667, true);

    let added = world
        .lua_script_tile_add_item(50, 50, 7, ItemTypeId(2667), 1, 0)
        .unwrap();
    assert!(added.is_some());
    let iid = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(added.unwrap()));
    assert_eq!(
        world.items.get(iid).map(|i| i.item_type),
        Some(ItemTypeId(2667))
    );

    let created = world
        .lua_script_game_create_item(ItemTypeId(2667), 1, Some((50, 50, 7)))
        .unwrap();
    assert!(created.is_some());

    let detached = world
        .lua_script_game_create_item(ItemTypeId(2667), 1, None)
        .unwrap();
    assert!(detached.is_some());
    let det = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(detached.unwrap()));
    assert!(world.items.get(det).is_some());
    assert!(world.items.get(det).unwrap().parent.is_none());
}

/// R2: detached `Game.createItem(bag)` hydrates the registry so `addItem` works.
#[test]
fn lua_script_game_create_item_hydrates_container_for_add_item() {
    let mut world = minimal_world();
    let detached = world
        .lua_script_game_create_item(ItemTypeId(1987), 1, None)
        .unwrap()
        .expect("bag");
    let det = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(detached));
    assert!(
        world.container_registry.get(det).is_some(),
        "CreateItem hydrates Container (TFS Item::CreateItem)"
    );
    let gold = world
        .lua_script_container_add_item(detached, ItemTypeId(2148), 1, -1, 0)
        .unwrap();
    assert!(gold.is_some(), "hydrated bag accepts addItem");
}

/// R3: detached `createItem` gold lands in a worn bag via `addItemEx`.
#[test]
fn r3_add_item_ex_moves_detached_item_into_player_backpack() {
    use crate::container::Container;
    use crate::item::Item;
    use tfs_rust_lua::LuaMoveDestination;

    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let cid = insert_player(&mut world, test_player("Quest", pos));
    let bp = world.items.insert(Item::new_single(1987));
    {
        let CreatureKind::Player(p) = world.creatures.get_mut(cid).expect("player") else {
            panic!("not player");
        };
        p.equipment_slots[2] = Some(bp);
    }
    if let Some(item) = world.items.get_mut(bp) {
        item.parent = Some(crate::cylinder::Cylinder::Inventory {
            player_id: cid,
            slot: 3,
        });
    }
    world.container_registry.register(Container::new(bp, 20));

    let gold = world
        .lua_script_game_create_item(ItemTypeId(2148), 40, None)
        .unwrap()
        .expect("gold");
    let rv = world
        .lua_script_add_item_ex(
            gold,
            LuaMoveDestination::Player {
                creature_id: cid.data().as_ffi(),
            },
            false,
            -1,
            0,
        )
        .unwrap();
    assert_eq!(rv, ReturnValue::NoError as i32);
    let gold_id = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(gold));
    assert!(
        world.items.get(gold_id).unwrap().parent.is_some(),
        "addItemEx must stamp parent"
    );
    let again = world
        .lua_script_add_item_ex(
            gold,
            LuaMoveDestination::Player {
                creature_id: cid.data().as_ffi(),
            },
            false,
            -1,
            0,
        )
        .unwrap();
    assert_eq!(again, ReturnValue::NotPossible as i32);
}

/// R3: `container:addItemEx` into a detached bag (loot `createLootItem`).
#[test]
fn r3_add_item_ex_into_detached_container() {
    use tfs_rust_lua::LuaMoveDestination;

    let mut world = minimal_world();
    let bag = world
        .lua_script_game_create_item(ItemTypeId(1987), 1, None)
        .unwrap()
        .expect("bag");
    let gold = world
        .lua_script_game_create_item(ItemTypeId(2148), 1, None)
        .unwrap()
        .expect("gold");
    let rv = world
        .lua_script_add_item_ex(
            gold,
            LuaMoveDestination::Container { item_id: bag },
            false,
            -1,
            0,
        )
        .unwrap();
    assert_eq!(rv, ReturnValue::NoError as i32);
    let bag_id = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(bag));
    assert_eq!(
        world.container_registry.get(bag_id).map(|c| c.size()),
        Some(1)
    );
}

/// R5: `Game.createTile` inserts a missing tile so `createItem` can land.
/// Mintwallin lever: `createTile` then `createItem(1284)` — 1284 is OTB group ground.
#[test]
fn r5_create_tile_get_or_create_then_create_item_lands() {
    let mut world = minimal_world();
    register_ground_type(&mut world, 1284);
    let pos = Position::new(32426, 32201, 14);
    assert!(world.map.get_tile(pos).is_none());
    world
        .lua_script_game_create_tile(pos.x, pos.y, pos.z, true)
        .unwrap();
    assert!(world.map.get_tile(pos).is_some());
    world
        .lua_script_game_create_tile(pos.x, pos.y, pos.z, true)
        .unwrap();
    let item = world
        .lua_script_game_create_item(ItemTypeId(1284), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap();
    assert!(item.is_some(), "createItem after createTile must land");
    let iid = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(item.unwrap()));
    let body = world.map.get_tile(pos).unwrap().body();
    assert_eq!(body.ground, Some(ItemTypeId(1284)));
    assert_eq!(body.ground_item, Some(iid));
    assert!(
        body.down_items().is_empty() && body.top_items().is_empty(),
        "drawbridge must be the bank, not a stack overlay"
    );
}

/// TFS `addThing` replaces an existing ground item (`tile.cpp` ~852–867).
#[test]
fn create_item_group_ground_replaces_existing_bank() {
    let mut world = minimal_world();
    register_ground_type(&mut world, 1284);
    register_ground_type(&mut world, 493);
    let pos = Position::new(50, 50, 7);
    world
        .lua_script_game_create_tile(pos.x, pos.y, pos.z, true)
        .unwrap();
    let first = world
        .lua_script_game_create_item(ItemTypeId(1284), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("drawbridge");
    let first_id = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(first));
    let water = world
        .lua_script_game_create_item(ItemTypeId(493), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("water");
    let water_id = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(water));
    let body = world.map.get_tile(pos).unwrap().body();
    assert_eq!(body.ground, Some(ItemTypeId(493)));
    assert_eq!(body.ground_item, Some(water_id));
    assert!(world.items.get(first_id).is_none(), "old ground released");
    assert!(world.items.get(water_id).is_some());
}

/// Rat-bridge dirt 4799 is OTB group NONE + always-on-top — must not replace water.
#[test]
fn create_item_always_on_top_does_not_replace_ground() {
    let mut world = minimal_world();
    register_ground_type(&mut world, 493);
    let mut dirt = pickup_item_type(ItemTypeId(4799));
    dirt.id = 4799;
    dirt.server_id = 4799;
    dirt.flags = 1 << 13; // FLAG_ALWAYSONTOP
    dirt.always_on_top_order = 1;
    let mut db = (*world.items_db).clone();
    db.items.insert(ItemTypeId(4799), dirt);
    world.items_db = Arc::new(db);

    let pos = Position::new(50, 50, 7);
    world
        .lua_script_game_create_tile(pos.x, pos.y, pos.z, true)
        .unwrap();
    let water = world
        .lua_script_game_create_item(ItemTypeId(493), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("water");
    let dirt_id = world
        .lua_script_game_create_item(ItemTypeId(4799), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("dirt");
    let water_iid = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(water));
    let dirt_iid = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(dirt_id));
    let body = world.map.get_tile(pos).unwrap().body();
    assert_eq!(body.ground, Some(ItemTypeId(493)));
    assert_eq!(body.ground_item, Some(water_iid));
    assert_eq!(body.top_items(), &[dirt_iid]);
    assert!(
        world.items.get(water_iid).is_some(),
        "water bank must survive dirt overlay"
    );
}

/// TFS `Tile::addThing` splash replace (`tile.cpp` ~868–882): one splash on the top stack.
#[test]
fn create_item_splash_replaces_existing_top_splash() {
    let mut world = minimal_world();
    register_splash_type(&mut world, 2016);
    let pos = Position::new(50, 50, 7);
    world
        .lua_script_game_create_tile(pos.x, pos.y, pos.z, true)
        .unwrap();
    let first = world
        .lua_script_game_create_item(ItemTypeId(2016), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("first splash");
    let first_id = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(first));
    let second = world
        .lua_script_game_create_item(ItemTypeId(2016), 5, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("second splash");
    let second_id = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(second));
    let body = world.map.get_tile(pos).unwrap().body();
    assert_eq!(body.top_items(), &[second_id]);
    assert!(world.items.get(first_id).is_none(), "old splash released");
    assert_eq!(world.items.get(second_id).map(|i| i.count), Some(5));
}

/// 772 `CreatePool` skips TOP (ladders) and still `Create`s the pool.
/// Sorted insert: equal `alwaysOnTopOrder` → splash before ladder (`tile.rs` `add_top_item_at`).
#[test]
fn create_item_splash_lands_on_ladder_tile() {
    let mut world = minimal_world();
    register_splash_type(&mut world, 2016);
    let mut ladder = pickup_item_type(ItemTypeId(1386));
    ladder.id = 1386;
    ladder.server_id = 1386;
    ladder.flags = 1 << 13; // FLAG_ALWAYSONTOP
    ladder.always_on_top_order = 2;
    let mut db = (*world.items_db).clone();
    db.items.insert(ItemTypeId(1386), ladder);
    world.items_db = Arc::new(db);

    let pos = Position::new(50, 50, 7);
    world
        .lua_script_game_create_tile(pos.x, pos.y, pos.z, true)
        .unwrap();
    let ladder_id = world
        .lua_script_game_create_item(ItemTypeId(1386), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("ladder");
    let ladder_iid = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(ladder_id));
    let splash = world
        .lua_script_game_create_item(ItemTypeId(2016), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("772 CreatePool places splash on ladder tiles");
    let splash_iid = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(splash));
    let body = world.map.get_tile(pos).unwrap().body();
    assert_eq!(
        body.top_items(),
        &[splash_iid, ladder_iid],
        "equal alwaysOnTopOrder: splash inserts before ladder"
    );
}

/// Combat `create_liquid_splash` replace goes through `internal_add_item_to_tile`.
#[test]
fn create_liquid_splash_leaves_one_splash() {
    let mut world = minimal_world();
    register_splash_type(&mut world, 2019);
    let pos = Position::new(50, 50, 7);
    world
        .lua_script_game_create_tile(pos.x, pos.y, pos.z, true)
        .unwrap();
    world.create_liquid_splash(pos, 2019, 2);
    let first = world.map.get_tile(pos).unwrap().body().top_items()[0];
    assert_eq!(world.items.get(first).map(|i| i.count), Some(2));
    world.create_liquid_splash(pos, 2019, 4);
    let body = world.map.get_tile(pos).unwrap().body();
    assert_eq!(body.top_items().len(), 1);
    assert!(world.items.get(first).is_none(), "first splash released");
    let remaining = body.top_items()[0];
    assert_eq!(world.items.get(remaining).map(|i| i.count), Some(4));
    assert_eq!(world.items.get(remaining).map(|i| i.fluid_type()), Some(4));
}

/// 772 `CreatePool` `NOROOM` (`operate.cc:2616-2617`) — Bottom non-pool aborts silently.
#[test]
fn create_liquid_splash_aborts_on_bottom_non_pool() {
    let mut world = minimal_world();
    register_splash_type(&mut world, 2019);
    register_bottom_blocker_type(&mut world, 1622);
    let pos = Position::new(50, 50, 7);
    world
        .lua_script_game_create_tile(pos.x, pos.y, pos.z, true)
        .unwrap();
    let table = world
        .lua_script_game_create_item(ItemTypeId(1622), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("table");
    let table_iid = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(table));
    let items_before = world.items.len();
    let decay_before = world.decay.live_count();
    world.create_liquid_splash(pos, 2019, 2);
    assert_eq!(
        world.items.len(),
        items_before,
        "NOROOM must not leak splash"
    );
    assert_eq!(world.decay.live_count(), decay_before);
    let body = world.map.get_tile(pos).unwrap().body();
    assert_eq!(body.down_items(), &[table_iid]);
    assert!(
        body.top_items().is_empty(),
        "no combat pool on Bottom furniture"
    );
}

/// `objects.srv` Corpse has no Bottom — CreatePool still Create's (PRIORITY_LOW).
#[test]
fn create_liquid_splash_lands_on_corpse_tile() {
    let mut world = minimal_world();
    register_splash_type(&mut world, 2019);
    register_unmoveable_corpse_type(&mut world, 2808);
    let pos = Position::new(50, 50, 7);
    world
        .lua_script_game_create_tile(pos.x, pos.y, pos.z, true)
        .unwrap();
    let corpse = world
        .lua_script_game_create_item(ItemTypeId(2808), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("corpse");
    let corpse_iid = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(corpse));
    world.create_liquid_splash(pos, 2019, 2);
    let body = world.map.get_tile(pos).unwrap().body();
    assert_eq!(body.down_items(), &[corpse_iid]);
    assert_eq!(
        body.top_items().len(),
        1,
        "combat splash lands beside corpse"
    );
    assert_eq!(
        world.items.get(body.top_items()[0]).map(|i| i.item_type),
        Some(ItemTypeId(2019))
    );
}

/// Lua `Game.createItem` is generic Create, not CreatePool — still lands on Bottom.
#[test]
fn lua_create_item_splash_lands_on_bottom_blocker() {
    let mut world = minimal_world();
    register_splash_type(&mut world, 2016);
    register_bottom_blocker_type(&mut world, 1622);
    let pos = Position::new(50, 50, 7);
    world
        .lua_script_game_create_tile(pos.x, pos.y, pos.z, true)
        .unwrap();
    world
        .lua_script_game_create_item(ItemTypeId(1622), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("table");
    let splash = world
        .lua_script_game_create_item(ItemTypeId(2016), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap();
    assert!(
        splash.is_some(),
        "fluids.lua spill is not CreatePool NOROOM"
    );
    let splash_iid = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(splash.unwrap()));
    let body = world.map.get_tile(pos).unwrap().body();
    assert!(body.top_items().contains(&splash_iid));
}

/// Combat splash on a ladder: a ladder is `Bottom` in `objects.srv` (1948), so
/// `CreatePool` throws NOROOM (operate.c; parity scenario `pool_refused_on_ladder`).
#[test]
fn create_liquid_splash_refused_on_ladder_tile() {
    let mut world = minimal_world();
    register_splash_type(&mut world, 2019);
    let mut ladder = pickup_item_type(ItemTypeId(1386));
    ladder.id = 1386;
    ladder.server_id = 1386;
    ladder.flags = 1 << 13;
    ladder.always_on_top_order = 2;
    let mut db = (*world.items_db).clone();
    db.items.insert(ItemTypeId(1386), ladder);
    world.items_db = Arc::new(db);

    let pos = Position::new(50, 50, 7);
    world
        .lua_script_game_create_tile(pos.x, pos.y, pos.z, true)
        .unwrap();
    let ladder_id = world
        .lua_script_game_create_item(ItemTypeId(1386), 1, Some((pos.x, pos.y, pos.z)))
        .unwrap()
        .expect("ladder");
    let ladder_iid = crate::ids::ItemId::from(slotmap::KeyData::from_ffi(ladder_id));
    world.create_liquid_splash(pos, 2019, 2);
    let body = world.map.get_tile(pos).unwrap().body();
    assert_eq!(body.top_items(), &[ladder_iid]);
}

#[test]
fn create_liquid_splash_missing_tile_does_not_leak() {
    let mut world = minimal_world();
    register_splash_type(&mut world, 2019);
    let pos = Position::new(50, 50, 7);
    let items_before = world.items.len();
    let decay_before = world.decay.live_count();
    world.create_liquid_splash(pos, 2019, 2);
    assert_eq!(world.items.len(), items_before);
    assert_eq!(world.decay.live_count(), decay_before);
    assert!(world.map.get_tile(pos).is_none());
}

#[test]
fn player_is_pz_locked_matches_protection_zone_round() {
    let mut world = minimal_world();
    world.clock.round_nr = 100;
    let pos = Position::new(50, 50, 7);
    let cid = insert_player(&mut world, test_player("Locked", pos));
    let id = cid.data().as_ffi();
    assert_eq!(world.player_is_pz_locked(id), Some(false));
    if let Some(p) = world.creatures.player_mut(cid) {
        p.earliest_protection_zone_round = 160;
    }
    assert_eq!(world.player_is_pz_locked(id), Some(true));
}

#[test]
fn tile_get_bottom_creature_is_oldest() {
    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let a = insert_player(&mut world, test_player("A", pos));
    let b = insert_player(&mut world, test_player("B", pos));
    if let Some(tile) = world.map.get_tile_mut(pos) {
        tile.add_creature(a);
        tile.add_creature(b);
    }
    let bottom = world.tile_get_bottom_creature(50, 50, 7).unwrap();
    assert_eq!(bottom, a.data().as_ffi());
    let top = world.tile_get_top_creature(50, 50, 7).unwrap();
    assert_eq!(top, b.data().as_ffi());
}

#[test]
fn get_fluid_type_and_ground_item() {
    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    register_item_type(&mut world, 2016, false);
    let mut splash = Item::new(2016, 1);
    splash.set_fluid_type(5);
    let iid = world.items.insert(splash);
    world.map.insert_tile(
        pos,
        Tile::Normal(TileBody {
            ground: Some(ItemTypeId(100)),
            ground_item: Some(iid),
            stacks: None,
            flags: 0,
            zone: ZoneType::Normal,
        }),
    );
    let sid = iid.data().as_ffi();
    assert_eq!(world.get_item_data(sid).map(|d| d.fluid_type), Some(5));
    assert_eq!(world.tile_get_ground_item(50, 50, 7), Some(sid));
}

#[test]
fn target_combat_with_no_caster_deals_hp() {
    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let cid = insert_player(&mut world, test_player("Victim", pos));
    let id = cid.data().as_ffi();
    let hp_before = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.base.health,
        _ => panic!("player"),
    };
    assert!(
        world
            .lua_script_target_combat_health(None, id, 1, -50, -50, 0)
            .unwrap()
    );
    let hp_after = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.base.health,
        _ => panic!("player"),
    };
    assert!(
        hp_after < hp_before,
        "expected HP loss: {hp_before} → {hp_after}"
    );
}

#[test]
fn set_ghost_mode_is_readable() {
    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let cid = insert_player(&mut world, test_player("Ghost", pos));
    let id = cid.data().as_ffi();
    assert!(!world.is_creature_in_ghost_mode(id));
    world.lua_script_set_ghost_mode(id, true).unwrap();
    assert!(world.is_creature_in_ghost_mode(id));
    world.lua_script_set_ghost_mode(id, false).unwrap();
    assert!(!world.is_creature_in_ghost_mode(id));
}

#[test]
fn set_ghost_mode_removes_then_readds_for_normal_viewers() {
    use tfs_rust_common::ConnId;

    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let mut ghost = test_player("Sparkle", pos);
    ghost.guid = PlayerGuid::new(11);
    let mut viewer = test_player("Witness", pos);
    viewer.guid = PlayerGuid::new(22);
    let ghost_id = crate::test_support::insert_spectator_player(&mut world, ConnId(1), ghost);
    let _viewer = crate::test_support::insert_spectator_player(&mut world, ConnId(2), viewer);

    world
        .lua_script_set_ghost_mode(ghost_id.data().as_ffi(), true)
        .unwrap();
    let on = world
        .sessions
        .outgoing
        .get(&ConnId(2))
        .cloned()
        .unwrap_or_default();
    assert!(
        on.iter()
            .any(|p| p.first() == Some(&0x6C) && p.last() == Some(&1)),
        "ghost on should 0x6C the ghost's stack, not the witness behind them: {on:?}"
    );
    assert!(
        on.iter().all(|p| p.first() != Some(&0x8E)),
        "ghost on must not 0x8E a client that is losing the body: {on:?}"
    );

    world.sessions.outgoing.clear();
    world
        .lua_script_set_ghost_mode(ghost_id.data().as_ffi(), false)
        .unwrap();
    let off = world
        .sessions
        .outgoing
        .get(&ConnId(2))
        .cloned()
        .unwrap_or_default();
    assert!(
        off.iter().any(|p| p.first() == Some(&0x6A)),
        "ghost off should 0x6A-add the body back: {off:?}"
    );
    assert!(
        off.iter().all(|p| p.first() != Some(&0x8E)),
        "ghost off must not 0x8E a client that no longer has the body: {off:?}"
    );
}

#[test]
fn set_ghost_mode_keeps_body_for_access_viewers() {
    use std::collections::HashMap;

    use tfs_rust_common::ConnId;
    use tfs_rust_common::protocol_opcodes::server;
    use tfs_rust_content::groups::Group;

    let mut world = minimal_world();
    let groups = std::sync::Arc::make_mut(&mut world.groups);
    groups.groups.insert(
        6,
        Group {
            id: 6,
            name: "god".into(),
            access: true,
            max_depot_items: 0,
            max_vip_entries: 0,
            flags: HashMap::new(),
        },
    );
    let pos = Position::new(50, 50, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let mut ghost = test_player("Sparkle", pos);
    ghost.guid = PlayerGuid::new(11);
    ghost.group_id = 6;
    let mut gm = test_player("God", pos);
    gm.guid = PlayerGuid::new(33);
    gm.group_id = 6;
    let ghost_id = crate::test_support::insert_spectator_player(&mut world, ConnId(1), ghost);
    crate::test_support::insert_spectator_player(&mut world, ConnId(3), gm);

    world
        .lua_script_set_ghost_mode(ghost_id.data().as_ffi(), true)
        .unwrap();
    let on = world
        .sessions
        .outgoing
        .get(&ConnId(3))
        .expect("access outfit");
    assert!(
        on.iter().any(|p| {
            p.first() == Some(&server::CREATURE_OUTFIT)
                && p.get(1..5) == Some(&11u32.to_le_bytes())
                && p.get(5..7) == Some(&[0, 0])
        }),
        "access viewer keeps the ghost via empty outfit: {on:?}"
    );
    assert!(
        on.iter().all(|p| p.first() != Some(&0x6C)),
        "access viewer must not lose the tile creature: {on:?}"
    );

    world.sessions.outgoing.clear();
    world
        .lua_script_set_ghost_mode(ghost_id.data().as_ffi(), false)
        .unwrap();
    let off = world
        .sessions
        .outgoing
        .get(&ConnId(3))
        .expect("access restore");
    assert!(
        off.iter().any(|p| {
            p.first() == Some(&server::CREATURE_OUTFIT) && p.get(1..5) == Some(&11u32.to_le_bytes())
        }),
        "access viewer restores the outfit in place: {off:?}"
    );
    assert!(
        off.iter().all(|p| p.first() != Some(&0x6A)),
        "access viewer must not be re-added: {off:?}"
    );
}

#[test]
fn set_ghost_mode_sends_empty_outfit_to_self() {
    use tfs_rust_common::ConnId;
    use tfs_rust_common::protocol_opcodes::server;

    let mut world = minimal_world();
    let pos = Position::new(50, 50, 7);
    ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
    let cid = insert_player(&mut world, test_player("Sparkle", pos));
    let guid = match world.creatures.get(cid) {
        Some(CreatureKind::Player(p)) => p.guid,
        _ => panic!("player"),
    };
    let conn = ConnId(1);
    world.register_conn_mapping(conn, cid);
    world
        .lua_script_set_ghost_mode(cid.data().as_ffi(), true)
        .unwrap();
    let pkts = world.sessions.outgoing.get(&conn).expect("outfit packet");
    assert!(
        pkts.iter().any(|p| {
            p.first() == Some(&server::CREATURE_OUTFIT)
                && p.get(1..5) == Some(&guid.get().to_le_bytes())
                && p.get(5..7) == Some(&[0, 0])
        }),
        "ghost should send 0x8E lookType 0 (invisible animation) to self: {pkts:?}"
    );
}

#[test]
fn creature_remove_unknown_id_is_ok() {
    let mut world = minimal_world();
    world.lua_script_creature_remove(0).unwrap();
}

/// `kick.lua` / `ban.lua` call `target:remove()`: the character must be saved and its
/// connection closed, not just taken off the map (`crplayer.cc:231-245`).
#[test]
fn creature_remove_player_saves_and_schedules_close() {
    let _rt = crate::test_support::test_runtime().enter();
    let mut world = minimal_world();
    let (tx, _game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
    world.scheduler = Some(std::rc::Rc::new(crate::scheduler::Scheduler::new(
        tx,
        tokio::runtime::Handle::current(),
    )));
    let pos = Position::new(50, 50, 7);
    let guid = PlayerGuid::new(77);
    let mut player = test_player("Kicked", pos);
    player.guid = guid;
    if let Some(p) = player.persist.as_mut() {
        p.player_row.id = 77;
    }
    let cid = insert_player(&mut world, player);
    let conn = tfs_rust_common::ConnId(9);
    world.register_conn_mapping(conn, cid);

    world
        .lua_script_creature_remove(cid.data().as_ffi())
        .unwrap();

    assert!(world.player_saves.has_pending_save(guid), "save queued");
    assert!(
        world.sessions.idle_kicks.contains(&(conn, true)),
        "connection scheduled for close"
    );
    assert!(world.creatures.get(cid).is_none(), "body removed");
    assert!(!world.sessions.conn_to_creature.contains_key(&conn));
}

#[test]
fn session_ipv4_packs_low_octet_first() {
    let packed = u32::from_le_bytes([127, 0, 0, 1]);
    // Game.convertIpToString: band(ip, 0xFF) is first octet.
    assert_eq!(packed & 0xFF, 127);
    assert_eq!((packed >> 8) & 0xFF, 0);
    assert_eq!((packed >> 24) & 0xFF, 1);
}
