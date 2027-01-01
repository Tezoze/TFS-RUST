use super::*;
use crate::item::Item;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, bag_item_type, beat_driven_test_world, ensure_walkable_tile,
    insert_spectator_player, pickup_item_type, test_player,
};
use tfs_rust_common::{ItemTypeId, ProtocolVersion};
use tfs_rust_net::Codec;

const CONN: ConnId = ConnId(1);
const HERE: Position = Position {
    x: 100,
    y: 100,
    z: 7,
};
const FIELD: Position = Position {
    x: 101,
    y: 100,
    z: 7,
};
/// `0xF - ((101 % 3) * 3 + 100 % 3)`
const WINDOW: u8 = 0xF - (2 * 3 + 1);
const BAG: ItemTypeId = ItemTypeId(2853);
const SWORD: ItemTypeId = ItemTypeId(3264);

/// A player beside a field with a bag and `swords` swords on it, the last of them on top.
fn world(swords: usize) -> (GameWorld, CreatureId, Vec<ItemId>) {
    let mut world = beat_driven_test_world();
    world.codec = Codec::from_version(ProtocolVersion::V1098).expect("codec");
    let types = std::sync::Arc::make_mut(&mut world.items_db);
    types.items.insert(BAG, bag_item_type(BAG));
    types.items.insert(SWORD, pickup_item_type(SWORD));
    for x in 98..=104 {
        let pos = Position::new(x, 100, 7);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
    }
    let cid = insert_spectator_player(&mut world, CONN, test_player("Hero", HERE));
    let kinds = std::iter::once(BAG).chain(std::iter::repeat_n(SWORD, swords));
    let items = kinds.map(|kind| put(&mut world, kind)).collect();
    (world, cid, items)
}

fn put(world: &mut GameWorld, kind: ItemTypeId) -> ItemId {
    let item = world.items.insert(Item::new_single(kind));
    let flags = crate::cylinder::CylinderFlags::NO_LIMIT;
    world
        .internal_add_item_to_tile(FIELD, item, flags)
        .expect("on the field");
    item
}

/// First object and number of objects of every 0x6E sent, and the windows closed (0x6F).
fn sent(world: &mut GameWorld) -> (Vec<(u16, u8)>, Vec<u8>) {
    let packets = world.flush_output_buffers().remove(&CONN);
    let (mut shown, mut closed) = (Vec::new(), Vec::new());
    for p in packets.unwrap_or_default() {
        match p.first() {
            Some(0x6E) => {
                let name = b"\x0c\0Browse Field";
                let at = p.windows(name.len()).position(|w| w == name).expect("name");
                let rest = &p[at + name.len()..];
                // Capacity, no parent, not unlocked, pages, objects, first object.
                assert_eq!((p[1], &rest[..4]), (WINDOW, &[30u8, 0, 0, 1][..]));
                shown.push((u16::from_le_bytes([rest[6], rest[7]]), rest[8]));
            }
            Some(0x6F) => closed.push(p[1]),
            _ => {}
        }
    }
    (shown, closed)
}

fn place(slot: u8) -> Position {
    Position::new(0xFFFF, 0x40 | u16::from(WINDOW), slot)
}

#[test]
fn shows_the_field_and_closes_when_asked_again() {
    let (mut w, cid, _) = world(2);
    w.player_browse_field(CONN, cid, FIELD);
    assert_eq!(sent(&mut w), (vec![(0, 3)], vec![]));
    w.player_browse_field(CONN, cid, FIELD);
    assert_eq!(sent(&mut w), (vec![], vec![WINDOW]));
}

#[test]
fn places_name_the_objects_from_the_lowest_up() {
    let (mut w, cid, items) = world(2);
    w.player_browse_field(CONN, cid, FIELD);
    for (slot, &item) in items.iter().enumerate() {
        let at = place(slot as u8);
        assert_eq!(w.resolve_item_at_position(cid, at, 0), Some(item));
    }
    assert_eq!(w.resolve_item_at_position(cid, place(3), 0), None);
    assert_eq!(
        w.internal_get_cylinder(cid, place(0)),
        Some(crate::cylinder::Cylinder::Tile { pos: FIELD })
    );
}

/// An object with another on it can be taken; the window follows.
#[test]
fn a_covered_object_moves_out_of_the_window() {
    let (mut w, cid, items) = world(2);
    let take = |w: &mut GameWorld, from: Position| {
        let now = std::time::Instant::now();
        w.player_move_item(CONN, cid, from, SWORD.get(), 0, HERE, 1, items[1], now)
    };
    assert_eq!(take(&mut w, FIELD), Err(ReturnValue::NotPossible));
    w.player_browse_field(CONN, cid, FIELD);
    sent(&mut w);
    assert_eq!(take(&mut w, place(1)), Ok(()));
    assert_eq!(sent(&mut w), (vec![(0, 2)], vec![]));
    let here = w.map.get_tile(HERE).unwrap().body();
    assert!(here.down_items().contains(&items[1]));
}

#[test]
fn a_change_on_the_field_is_shown_and_no_change_is_not() {
    let (mut w, cid, _) = world(1);
    w.player_browse_field(CONN, cid, FIELD);
    sent(&mut w);
    assert_eq!(sent(&mut w), (vec![], vec![]));
    put(&mut w, SWORD);
    assert_eq!(sent(&mut w), (vec![(0, 3)], vec![]));
}

#[test]
fn closes_when_the_player_walks_away() {
    let (mut w, cid, _) = world(1);
    w.player_browse_field(CONN, cid, FIELD);
    sent(&mut w);
    w.move_creature_772(cid, Position::new(98, 100, 7));
    assert_eq!(w.resolve_item_at_position(cid, place(0), 0), None);
    assert_eq!(sent(&mut w).1, [WINDOW]);
}

#[test]
fn turns_pages_and_goes_back_when_the_last_one_empties() {
    let (mut w, cid, items) = world(30);
    w.player_browse_field(CONN, cid, FIELD);
    assert_eq!(sent(&mut w).0, [(0, 30)]);
    w.player_seek_in_container(CONN, cid, WINDOW, 30);
    assert_eq!(sent(&mut w).0, [(30, 1)]);
    assert_eq!(
        w.resolve_item_at_position(cid, place(0), 0),
        Some(items[30])
    );
    for wrong in [7, 60] {
        w.player_seek_in_container(CONN, cid, WINDOW, wrong);
        assert_eq!(sent(&mut w).0, []);
    }
    w.remove_item_count(items[30], 1).expect("removed");
    assert_eq!(sent(&mut w).0, [(0, 30)]);
}

/// A container on the field has the arrow up, which leads to the field.
#[test]
fn up_from_a_container_on_the_field() {
    let (mut w, cid, items) = world(1);
    w.container_registry
        .register(crate::container::Container::new(items[0], 20));
    w.container_registry
        .add_container(cid, items[0], Some(WINDOW), 0)
        .expect("open");
    w.player_up_container(CONN, cid, WINDOW);
    assert_eq!(sent(&mut w), (vec![(0, 2)], vec![]));
    assert_eq!(w.container_registry.get_container_by_cid(cid, WINDOW), None);
}

#[test]
fn walks_to_a_field_farther_away_first() {
    let (mut w, cid, _) = world(1);
    w.map.unregister_creature_at(HERE, cid);
    let far = Position::new(98, 100, 7);
    w.map.register_creature_at(far, cid);
    w.creatures.get_mut(cid).unwrap().base_mut().position = far;
    w.player_browse_field(CONN, cid, FIELD);
    assert_eq!(sent(&mut w).0, []);
    let todo = &w.creatures.get(cid).unwrap().base().todo.queue;
    assert_eq!(
        todo.back(),
        Some(&CreatureAction::BrowseField { pos: FIELD })
    );
}

#[test]
fn older_clients_have_no_browse_field() {
    let (mut w, cid, _) = world(1);
    w.codec = Codec::from_version(ProtocolVersion::V860).expect("codec");
    w.player_browse_field(CONN, cid, FIELD);
    assert!(w.browse_windows.is_empty());
}
