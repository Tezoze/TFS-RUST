use super::*;
use crate::cylinder::Cylinder;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::test_support::{insert_player, minimal_world, pickup_item_type, test_player};
use crate::tile::{Tile, TileBody};
use std::sync::Arc;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::enums::ZoneType;

fn workspace_data() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn load_pack_ids(world: &mut GameWorld) {
    world.tool_ids = load_from_data_dir(&workspace_data());
}

fn named(world: &GameWorld, key: &str) -> u16 {
    world
        .tool_ids
        .named(key)
        .unwrap_or_else(|| panic!("defs missing ids.{key}"))
}

fn register_types(world: &mut GameWorld, ids: &[u16]) {
    let db = Arc::get_mut(&mut world.items_db).expect("unique items_db");
    for &id in ids {
        db.items
            .entry(ItemTypeId(id))
            .or_insert_with(|| pickup_item_type(ItemTypeId(id)));
    }
}

fn place_ground(world: &mut GameWorld, pos: Position, type_id: ItemTypeId, aid: u16) -> ItemId {
    let mut item = Item::new_single(type_id);
    if aid != 0 {
        item.set_action_id(aid);
    }
    item.parent = Some(Cylinder::Tile { pos });
    let iid = world.items.insert(item);
    world.map.insert_tile(
        pos,
        Tile::Normal(TileBody {
            ground: Some(type_id),
            ground_item: Some(iid),
            stacks: None,
            flags: 0,
            zone: ZoneType::Normal,
        }),
    );
    iid
}

fn req_destroy(player: CreatureId, target: ItemId, to: Position, is_ud: bool) -> ToolUseRequest {
    ToolUseRequest {
        kind: ToolUseKind::DestroyItem,
        player: player.data().as_ffi(),
        item: None,
        target_item: Some(target.data().as_ffi()),
        target_creature: None,
        target_is_item_userdata: is_ud,
        target_itemid: worldless_type(),
        target_actionid: 0,
        from: (0, 0, 0),
        to: (to.x, to.y, to.z),
        quest: None,
    }
}

fn worldless_type() -> Option<u16> {
    None
}

#[test]
fn load_tools_lua_ids() {
    let tables = load_from_data_dir(&workspace_data());
    assert_eq!(tables.action_ids.get("pickHole").copied(), Some(4003));
    assert_eq!(tables.action_ids.get("sandHole").copied(), Some(4002));
    assert!(!tables.action_ids.contains_key("levelDoor"));
    assert!(!tables.action_ids.contains_key("citizenship"));
    assert!(tables.pick_grounds.contains(&354));
    assert!(tables.pick_grounds.contains(&355));
    assert!(tables.holes.contains(&593));
    assert_eq!(tables.jungle_grass.get(&3696), Some(&3695));
    assert!(tables.rope_spots.contains(&386));
    assert!(tables.rope_spots.contains(&421));
    assert!(tables.named_ids.contains_key("pumpkin"));
    assert!(tables.named_ids.contains_key("wheatMature"));
    assert!(!tables.scarab_monster.is_empty());
    assert!(tables.sand_hole_chance > 0);
    assert_eq!(tables.move_item_policy.quest_object_aid_min, Some(1000));
    assert_eq!(tables.move_item_policy.quest_object_aid_max, Some(2000));
    assert_eq!(
        tables.move_item_policy.pre_move_transforms.get(&2927),
        Some(&2912)
    );
    assert_eq!(
        tables.move_item_policy.post_move_transforms.get(&3482),
        Some(&3481)
    );
    assert_eq!(tables.move_item_policy.post_move_effect_id, Some(3));
}

#[test]
fn defs_rope_spots_384_418() {
    let tables = load_from_data_dir(&workspace_data());
    assert_eq!(tables.rope_spots.len(), 2);
    assert!(tables.rope_spots.contains(&386));
    assert!(tables.rope_spots.contains(&421));
}

#[test]
fn destroy_item_unique_skip() {
    let mut world = minimal_world();
    register_types(&mut world, &[1442, 2256]);
    if let Some(db) = Arc::get_mut(&mut world.items_db)
        && let Some(t) = db.items.get_mut(&ItemTypeId(1442))
    {
        t.destroy_to = 2256;
    }
    let mut item = Item::new_single(1442);
    item.set_unique_id(1);
    let iid = world.items.insert(item);
    let cid = insert_player(&mut world, test_player("D", Position::new(50, 50, 7)));
    FORCE_DICE_1_3.with(|c| c.set(Some(1)));
    let mut req = req_destroy(cid, iid, Position::new(50, 50, 7), true);
    req.target_itemid = Some(1442);
    assert!(!apply(&mut world, &req));
    assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(1442));
    FORCE_DICE_1_3.with(|c| c.set(None));
}

#[test]
fn destroy_item_container_position() {
    let mut world = minimal_world();
    register_types(&mut world, &[1442, 2256]);
    if let Some(db) = Arc::get_mut(&mut world.items_db)
        && let Some(t) = db.items.get_mut(&ItemTypeId(1442))
    {
        t.destroy_to = 2256;
    }
    let iid = world.items.insert(Item::new_single(1442));
    let cid = insert_player(&mut world, test_player("C", Position::new(50, 50, 7)));
    FORCE_DICE_1_3.with(|c| c.set(Some(1)));
    let mut req = req_destroy(cid, iid, Position::new(CONTAINER_POSITION, 0, 0), true);
    req.target_itemid = Some(1442);
    assert!(apply(&mut world, &req));
    assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(1442));
    FORCE_DICE_1_3.with(|c| c.set(None));
}

#[test]
fn destroy_item_one_in_three_transforms() {
    let mut world = minimal_world();
    register_types(&mut world, &[1442, 2256]);
    if let Some(db) = Arc::get_mut(&mut world.items_db)
        && let Some(t) = db.items.get_mut(&ItemTypeId(1442))
    {
        t.destroy_to = 2256;
    }
    let iid = world.items.insert(Item::new_single(1442));
    let cid = insert_player(&mut world, test_player("T", Position::new(50, 50, 7)));
    FORCE_DICE_1_3.with(|c| c.set(Some(1)));
    let mut req = req_destroy(cid, iid, Position::new(50, 50, 7), true);
    req.target_itemid = Some(1442);
    assert!(apply(&mut world, &req));
    assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(2256));
    FORCE_DICE_1_3.with(|c| c.set(None));
}

#[test]
fn destroy_item_not_userdata_false() {
    let mut world = minimal_world();
    let cid = insert_player(&mut world, test_player("Z", Position::new(50, 50, 7)));
    let req = ToolUseRequest {
        kind: ToolUseKind::DestroyItem,
        player: cid.data().as_ffi(),
        item: None,
        target_item: None,
        target_creature: None,
        target_is_item_userdata: false,
        target_itemid: Some(0),
        target_actionid: 0,
        from: (0, 0, 0),
        to: (50, 50, 7),
        quest: None,
    };
    assert!(!apply(&mut world, &req));
}

#[test]
fn knife_pumpkin_to_head() {
    let mut world = minimal_world();
    load_pack_ids(&mut world);
    let pumpkin = named(&world, "pumpkin");
    let head = named(&world, "pumpkinhead");
    register_types(&mut world, &[pumpkin, head]);
    let iid = world.items.insert(Item::new_single(pumpkin));
    let cid = insert_player(&mut world, test_player("K", Position::new(50, 50, 7)));
    let req = ToolUseRequest {
        kind: ToolUseKind::Knife,
        player: cid.data().as_ffi(),
        item: None,
        target_item: Some(iid.data().as_ffi()),
        target_creature: None,
        target_is_item_userdata: true,
        target_itemid: Some(pumpkin),
        target_actionid: 0,
        from: (0, 0, 0),
        to: (50, 50, 7),
        quest: None,
    };
    assert!(apply(&mut world, &req));
    assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(head));
}

#[test]
fn pick_hole_pick_grounds_aid() {
    let mut world = minimal_world();
    load_pack_ids(&mut world);
    let dest = named(&world, "pickHoleOpen");
    let dirt = *world
        .tool_ids
        .pick_grounds
        .iter()
        .next()
        .expect("pickGrounds");
    let aid = world.tool_ids.pick_hole_aid().expect("pickHole aid");
    register_types(&mut world, &[dirt, dest]);
    let pos = Position::new(50, 50, 7);
    let below = Position::new(50, 50, 8);
    let iid = place_ground(&mut world, pos, ItemTypeId(dirt), aid);
    world.map.insert_tile(
        below,
        Tile::Normal(TileBody {
            ground: Some(ItemTypeId(100)),
            ground_item: None,
            stacks: None,
            flags: 0,
            zone: ZoneType::Normal,
        }),
    );
    let cid = insert_player(&mut world, test_player("P", pos));
    let req = ToolUseRequest {
        kind: ToolUseKind::Pick,
        player: cid.data().as_ffi(),
        item: None,
        target_item: Some(iid.data().as_ffi()),
        target_creature: None,
        target_is_item_userdata: true,
        target_itemid: Some(dirt),
        target_actionid: aid,
        from: (pos.x, pos.y, pos.z),
        to: (pos.x, pos.y, pos.z),
        quest: None,
    };
    assert!(apply(&mut world, &req));
    assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(dest));
}

#[test]
fn scythe_immature_cancel_and_mature_wheat() {
    let mut world = minimal_world();
    load_pack_ids(&mut world);
    let wheat_growing = named(&world, "wheatGrowing");
    let wheat_mature = named(&world, "wheatMature");
    let wheat_cut = named(&world, "wheatCut");
    let wheat_bunch = named(&world, "wheatBunch");
    register_types(
        &mut world,
        &[wheat_growing, wheat_mature, wheat_cut, wheat_bunch],
    );
    let cid = insert_player(&mut world, test_player("S", Position::new(50, 50, 7)));
    let growing = world.items.insert(Item::new_single(wheat_growing));
    let req_g = ToolUseRequest {
        kind: ToolUseKind::Scythe,
        player: cid.data().as_ffi(),
        item: None,
        target_item: Some(growing.data().as_ffi()),
        target_creature: None,
        target_is_item_userdata: true,
        target_itemid: Some(wheat_growing),
        target_actionid: 0,
        from: (0, 0, 0),
        to: (50, 50, 7),
        quest: None,
    };
    assert!(apply(&mut world, &req_g));
    assert_eq!(
        world.items.get(growing).unwrap().item_type,
        ItemTypeId(wheat_growing)
    );

    let pos = Position::new(51, 50, 7);
    world.map.insert_tile(
        pos,
        Tile::Normal(TileBody {
            ground: Some(ItemTypeId(100)),
            ground_item: None,
            stacks: None,
            flags: 0,
            zone: ZoneType::Normal,
        }),
    );
    let mature = world.items.insert(Item::new_single(wheat_mature));
    let req_m = ToolUseRequest {
        kind: ToolUseKind::Scythe,
        player: cid.data().as_ffi(),
        item: None,
        target_item: Some(mature.data().as_ffi()),
        target_creature: None,
        target_is_item_userdata: true,
        target_itemid: Some(wheat_mature),
        target_actionid: 0,
        from: (0, 0, 0),
        to: (pos.x, pos.y, pos.z),
        quest: None,
    };
    assert!(apply(&mut world, &req_m));
    assert_eq!(
        world.items.get(mature).unwrap().item_type,
        ItemTypeId(wheat_cut)
    );
}

#[test]
fn shovel_hole_transform_plus_one() {
    let mut world = minimal_world();
    load_pack_ids(&mut world);
    let hole = *world.tool_ids.holes.iter().next().expect("holes");
    let open = hole.saturating_add(1);
    register_types(&mut world, &[hole, open]);
    let pos = Position::new(50, 50, 7);
    let below = Position::new(50, 50, 8);
    let iid = place_ground(&mut world, pos, ItemTypeId(hole), 0);
    world.map.insert_tile(
        below,
        Tile::Normal(TileBody {
            ground: Some(ItemTypeId(100)),
            ground_item: None,
            stacks: None,
            flags: 0,
            zone: ZoneType::Normal,
        }),
    );
    let cid = insert_player(&mut world, test_player("H", pos));
    let req = ToolUseRequest {
        kind: ToolUseKind::Shovel,
        player: cid.data().as_ffi(),
        item: None,
        target_item: Some(iid.data().as_ffi()),
        target_creature: None,
        target_is_item_userdata: true,
        target_itemid: Some(hole),
        target_actionid: 0,
        from: (pos.x, pos.y, pos.z),
        to: (pos.x, pos.y, pos.z),
        quest: None,
    };
    assert!(apply(&mut world, &req));
    assert_eq!(world.items.get(iid).unwrap().item_type, ItemTypeId(open));
}

fn rope_req(
    player: CreatureId,
    pos: Position,
    itemid: Option<u16>,
    creature: Option<u64>,
) -> ToolUseRequest {
    ToolUseRequest {
        kind: ToolUseKind::Rope,
        player: player.data().as_ffi(),
        item: None,
        target_item: None,
        target_creature: creature,
        target_is_item_userdata: itemid.is_some(),
        target_itemid: itemid,
        target_actionid: 0,
        from: (pos.x, pos.y, pos.z),
        to: (pos.x, pos.y, pos.z),
        quest: None,
    }
}

fn rope_spot_world() -> (GameWorld, Position, CreatureId) {
    let mut world = minimal_world();
    load_pack_ids(&mut world);
    register_types(&mut world, &[386, 100, 2001]);
    let pos = Position::new(50, 50, 7);
    place_ground(&mut world, pos, ItemTypeId(386), 0);
    place_ground(&mut world, Position::new(50, 51, 6), ItemTypeId(100), 0);
    let cid = insert_player(&mut world, test_player("R", pos));
    world.map.register_creature_at(pos, cid);
    (world, pos, cid)
}

#[test]
fn rope_on_empty_spot_climbs() {
    let (mut world, pos, cid) = rope_spot_world();
    assert!(apply(&mut world, &rope_req(cid, pos, None, None)));
    assert_eq!(
        world.creatures.get(cid).unwrap().position(),
        Position::new(50, 51, 6)
    );
    let (mut world, pos, cid) = rope_spot_world();
    assert!(apply(&mut world, &rope_req(cid, pos, Some(386), None)));
    assert_eq!(
        world.creatures.get(cid).unwrap().position(),
        Position::new(50, 51, 6)
    );
}

#[test]
fn rope_on_creature_or_item_does_not_climb() {
    let (mut world, pos, cid) = rope_spot_world();
    let other = insert_player(&mut world, test_player("Occ", pos));
    world.map.register_creature_at(pos, other);
    assert!(!apply(
        &mut world,
        &rope_req(cid, pos, None, Some(other.data().as_ffi()))
    ));
    assert_eq!(world.creatures.get(cid).unwrap().position(), pos);

    let (mut world, pos, cid) = rope_spot_world();
    let bag = world.items.insert(Item::new_single(2001));
    world.map.get_tile_mut(pos).unwrap().add_item(bag);
    assert!(!apply(&mut world, &rope_req(cid, pos, Some(2001), None)));
    assert_eq!(world.creatures.get(cid).unwrap().position(), pos);
}

#[test]
fn multiuse_rope_spot_requires_the_ground() {
    use crate::creature::todo::ActionObjectRef;

    let (mut world, pos, cid) = rope_spot_world();
    world.map.get_tile_mut(pos).unwrap().remove_creature(cid);
    let ground = ActionObjectRef {
        pos,
        stack_pos: 0,
        sprite_id: 386,
        creature_id: None,
    };
    assert!(world.multiuse_target_is_best(ground));

    world.map.register_creature_at(pos, cid);
    assert!(!world.multiuse_target_is_best(ground));
    let on_creature = ActionObjectRef {
        creature_id: Some(cid),
        ..ground
    };
    assert!(world.multiuse_target_is_best(on_creature));

    let (mut world, pos, cid) = rope_spot_world();
    world.map.get_tile_mut(pos).unwrap().remove_creature(cid);
    let bag = world.items.insert(Item::new_single(2001));
    world.map.get_tile_mut(pos).unwrap().add_item(bag);
    let ground = ActionObjectRef {
        pos,
        stack_pos: 0,
        sprite_id: 386,
        creature_id: None,
    };
    assert!(!world.multiuse_target_is_best(ground));
    let on_bag = ActionObjectRef {
        sprite_id: 2001,
        ..ground
    };
    assert!(world.multiuse_target_is_best(on_bag));
}
