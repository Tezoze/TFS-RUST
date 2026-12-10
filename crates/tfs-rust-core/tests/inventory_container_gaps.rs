//! Regression tests for inventory / container parity gaps (Phase 1–2 audit).

use slotmap::SlotMap;
use tfs_rust_common::PlayerGuid;
use tfs_rust_common::Position;
use tfs_rust_common::enums::ZoneType;
use tfs_rust_core::house::{GUEST_LIST, HouseManager, HouseVisitor, SUBOWNER_LIST};
use tfs_rust_core::ids::ItemId;
use tfs_rust_core::map::Map;

fn who(id: u32, name: &'static str) -> HouseVisitor<'static> {
    HouseVisitor {
        guid: PlayerGuid::new(id),
        name,
        guild: None,
    }
}

#[test]
fn house_manager_is_invited_owner() {
    let mut h = HouseManager::default();
    h.set_owner(42, PlayerGuid::new(1000));
    assert!(h.is_invited(42, &who(1000, "Owner")));
    assert!(!h.is_invited(42, &who(999, "Stranger")));
}

#[test]
fn house_manager_guest_and_subowner() {
    let mut h = HouseManager::default();
    h.set_owner(1, PlayerGuid::new(10));
    h.apply_list_row(1, GUEST_LIST, "Guest", |_| None);
    h.apply_list_row(1, SUBOWNER_LIST, "Sub", |_| None);
    assert!(h.is_invited(1, &who(10, "Owner")));
    assert!(h.is_invited(1, &who(20, "Guest")));
    assert!(h.is_invited(1, &who(30, "Sub")));
    assert!(!h.is_invited(1, &who(40, "Stranger")));
}

#[test]
fn unknown_house_id_is_not_restricted() {
    let h = HouseManager::default();
    assert!(h.is_invited(9999, &who(1, "Anyone")));
}

#[test]
fn map_find_item_position_finds_down_item() {
    let mut items: SlotMap<ItemId, u8> = SlotMap::with_key();
    let iid = items.insert(0);
    let pos = Position::new(10, 20, 7);
    let body = tfs_rust_core::tile::TileBody {
        ground: Some(tfs_rust_common::ItemTypeId(100)),

        ground_item: None,
        stacks: tfs_rust_core::tile::TileBody::stacks_from(vec![iid], Vec::new(), Vec::new()),
        flags: 0,
        zone: ZoneType::Normal,
    };
    let mut m = Map {
        width: 100,
        height: 100,
        grid: tfs_rust_core::map::SparseGrid::new(),
        towns: std::collections::HashMap::new(),
        waypoints: std::collections::HashMap::new(),
        house_tiles: Vec::new(),
        refresh_positions: rustc_hash::FxHashSet::default(),
        refresh_snapshots: std::collections::HashMap::new(),
        live_dirty: rustc_hash::FxHashSet::default(),
        live_baselines: std::collections::HashMap::new(),
        loaded_container_contents: Vec::new(),
    };
    m.insert_tile(pos, tfs_rust_core::tile::Tile::Normal(body));
    assert_eq!(m.find_item_position(iid), Some(pos));
}
