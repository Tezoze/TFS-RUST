//! House `tile_store` blobs — TFS `IOMapSerialize::{saveTile,saveItem,loadHouseItems}`.
//! C++ reference: `iomapserialize.cpp` `saveTile` / `saveItem` / `loadItem` / `loadContainer`.
//! Pack: TFS DB blob format. Overlay: TVP `cleanHouseItems` for moveables so OTBM
//! chairs are not stacked with `tile_store` copies (`item.cpp` `isHouseItem`).
//!
//! Per-tile: `u16 x, u16 y, u8 z, u32 item_count`, then nested `saveItem` payloads.
//! Ground is never stored. Nested containers use `ATTR_CONTAINER_ITEMS` (23).

use tfs_rust_common::error::{Result, TfsRustError};
use tfs_rust_common::{Position, PropStream, PropWriteStream};
use tfs_rust_db::TileStoreRow;

use crate::container::ContainerType;
use crate::game_world::GameWorld;
use crate::ids::ItemId;
use crate::item::Item;
use crate::item::attributes::AttrType;
use crate::item::blob::{parse_item_blob_from_stream, write_item_blob};
use crate::refused::LogRefused;
use crate::tile::Tile;

/// Decoded house-tile item (tests + loader).
#[derive(Debug, Clone)]
pub struct LoadedHouseItem {
    pub server_id: u16,
    pub item: Item,
    pub children: Vec<LoadedHouseItem>,
}

fn item_door_id(item: &Item) -> u8 {
    item.attributes
        .as_deref()
        .map(|a| a.get_door_id())
        .unwrap_or(0)
}

/// Whether a map item should be written to `tile_store`.
/// TFS `saveTile` keeps: `moveable || door || (container && !empty) || canWriteText || bed`.
pub fn should_save_house_item(world: &GameWorld, item_id: ItemId) -> bool {
    let Some(item) = world.items.get(item_id) else {
        return false;
    };
    let Some(it) = world.items_db.items.get(&item.item_type) else {
        return item.attributes.is_some();
    };
    if it.moveable() {
        return true;
    }
    // TFS `saveTile`: doors by type, not only ATTR_HOUSEDOORID.
    if it.is_door() {
        return true;
    }
    if item_door_id(item) != 0 {
        return true;
    }
    if it.can_write_text {
        return true;
    }
    if it.is_bed() {
        return true;
    }
    if world.items_db.is_container(item.item_type)
        && world
            .container_registry
            .get(item_id)
            .is_some_and(|c| !c.items.is_empty())
    {
        return true;
    }
    false
}

fn tile_save_items(world: &GameWorld, tile: &Tile) -> Vec<ItemId> {
    let body = tile.body();
    let mut ids: Vec<ItemId> = body
        .down_items()
        .iter()
        .copied()
        .chain(body.top_items().iter().copied())
        .filter(|&id| should_save_house_item(world, id))
        .collect();
    // C++ `saveTile` push_front → reverse of tile list order.
    ids.reverse();
    ids
}

fn write_saved_item(world: &GameWorld, item_id: ItemId, w: &mut PropWriteStream) {
    let Some(item) = world.items.get(item_id) else {
        return;
    };
    w.write_u16(item.item_type);
    let attr = write_item_blob(item, &world.items_db);
    for b in attr {
        w.write_u8(b);
    }
    let children = world
        .container_registry
        .get(item_id)
        .map(|c| {
            let mut v = c.items.clone();
            v.reverse();
            v
        })
        .unwrap_or_default();
    if !children.is_empty() {
        w.write_u8(AttrType::ContainerItems as u8);
        w.write_u32(children.len() as u32);
        for child in children {
            write_saved_item(world, child, w);
        }
    }
    w.write_u8(0);
}

fn encode_one_tile(world: &GameWorld, pos: Position, tile: &Tile) -> Option<Vec<u8>> {
    let ids = tile_save_items(world, tile);
    if ids.is_empty() {
        return None;
    }
    let mut w = PropWriteStream::new();
    w.write_u16(pos.x);
    w.write_u16(pos.y);
    w.write_u8(pos.z);
    w.write_u32(ids.len() as u32);
    for id in ids {
        write_saved_item(world, id, &mut w);
    }
    Some(w.finish())
}

/// Encode the tiles of one house that have persistable items.
pub fn encode_house_tiles(world: &GameWorld, house_id: u32) -> Vec<TileStoreRow> {
    let Some(rec) = world.houses.records.get(&house_id) else {
        return Vec::new();
    };
    rec.tiles
        .iter()
        .filter_map(|&pos| {
            let tile = world.map.get_tile(pos)?;
            encode_one_tile(world, pos, tile).map(|data| TileStoreRow::new(house_id, data))
        })
        .collect()
}

/// Encode all house tiles that have persistable items (`saveHouseItems`).
pub fn encode_house_tile_store(world: &GameWorld) -> Vec<TileStoreRow> {
    let mut rows = Vec::new();
    for (house_id, rec) in &world.houses.records {
        for &pos in &rec.tiles {
            let Some(tile) = world.map.get_tile(pos) else {
                continue;
            };
            if let Some(data) = encode_one_tile(world, pos, tile) {
                rows.push(TileStoreRow::new(*house_id, data));
            }
        }
    }
    rows
}

fn read_saved_item(
    stream: &mut PropStream<'_>,
    items_db: &tfs_rust_content::items::ItemDatabase,
) -> Result<LoadedHouseItem> {
    let server_id = stream.read_u16()?;
    let is_container = items_db.is_container(server_id);
    let parsed = parse_item_blob_from_stream(stream, is_container)?;
    let mut item = Item::new_single(server_id);
    item.attributes = Some(Box::new(parsed.attrs));
    if let Some(st) = parsed.subtype_override {
        item.count = u16::from(st).max(1);
    }
    let mut children = Vec::new();
    if let Some(n) = parsed.container_item_count {
        for _ in 0..n {
            children.push(read_saved_item(stream, items_db)?);
        }
        let end = stream.read_u8()?;
        if end != 0 {
            return Err(TfsRustError::PropStream(
                "house item missing container attr end".into(),
            ));
        }
    }
    Ok(LoadedHouseItem {
        server_id,
        item,
        children,
    })
}

/// Decode one `tile_store.data` blob (one or more tiles concatenated).
pub fn decode_tile_store_blob(
    data: &[u8],
    items_db: &tfs_rust_content::items::ItemDatabase,
) -> Result<Vec<(Position, Vec<LoadedHouseItem>)>> {
    let mut stream = PropStream::new(data);
    let mut out = Vec::new();
    while let Ok(x) = stream.read_u16() {
        let y = stream.read_u16()?;
        let z = stream.read_u8()?;
        let count = stream.read_u32()?;
        let mut items = Vec::new();
        for _ in 0..count {
            items.push(read_saved_item(&mut stream, items_db)?);
        }
        out.push((Position::new(x, y, z), items));
    }
    Ok(out)
}

/// TVP `Item::isHouseItem` subset used before overlay: strip OTBM moveables so
/// `tile_store` does not stack another copy (`iomapserialize.cpp` `cleanHouseItems`).
/// Doors/beds stay — `place_loaded_item` still matches and `change_item_type`.
fn is_moveable_house_overlay(world: &GameWorld, item_id: ItemId) -> bool {
    let Some(item) = world.items.get(item_id) else {
        return false;
    };
    world
        .items_db
        .items
        .get(&item.item_type)
        .is_some_and(|t| t.moveable() || t.force_serialize)
}

fn house_container_tree(world: &GameWorld, root: ItemId) -> Vec<ItemId> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        out.push(id);
        if let Some(c) = world.container_registry.get(id) {
            stack.extend(c.items.iter().copied());
        }
    }
    out
}

fn strip_moveable_house_items(world: &mut GameWorld, pos: Position) {
    let roots: Vec<ItemId> = world
        .map
        .get_tile(pos)
        .map(|tile| {
            let body = tile.body();
            body.down_items()
                .iter()
                .copied()
                .chain(body.top_items().iter().copied())
                .filter(|&id| is_moveable_house_overlay(world, id))
                .collect()
        })
        .unwrap_or_default();
    for root in roots {
        let tree = house_container_tree(world, root);
        world
            .internal_remove_item_from_tile(pos, root, u16::MAX)
            .log_refused();
        for id in tree {
            world.container_registry.remove(id);
            world.items.remove(id);
        }
    }
}

fn place_loaded_item(
    world: &mut GameWorld,
    pos: Position,
    loaded: LoadedHouseItem,
) -> Option<ItemId> {
    let Some(loaded_it) = world.items_db.items.get(&loaded.server_id).cloned() else {
        tracing::warn!(
            itemtype = loaded.server_id,
            "house tile_store unknown item — skipped"
        );
        return None;
    };
    // Stationary door/bed/blackboard: match map item, attrs, then transform (TFS `loadItem`).
    // Moveable (or force-serialize) items are always created fresh.
    if !loaded_it.moveable() {
        if let Some(existing) = find_matching_stationary(world, pos, &loaded) {
            let map_type = world
                .items
                .get(existing)
                .map(|item| item.item_type)
                .unwrap_or(loaded.server_id);
            // Saved id is the pre-cutover server id of the map item. Keep the client id.
            let new_type = if super::legacy_ids::client_id(loaded.server_id) == Some(map_type) {
                map_type
            } else {
                loaded.server_id
            };
            if let Some(dst) = world.items.get_mut(existing) {
                dst.attributes = loaded.item.attributes;
                if loaded.item.count > 0 {
                    dst.count = loaded.item.count;
                }
            }
            // TFS `g_game.transformItem(item, id)` after unserializeAttr — open/closed door.
            world.change_item_type(existing, new_type);
            // The saved contents are the whole contents: drop what the OTBM put in this
            // stationary container at boot, or both copies would stand.
            let map_contents: Vec<ItemId> = world
                .container_registry
                .get(existing)
                .map(|c| c.items.clone())
                .unwrap_or_default();
            if !map_contents.is_empty() {
                if let Some(c) = world.container_registry.get_mut(existing) {
                    c.items.clear();
                }
                for id in map_contents {
                    world.delete_item_tree(id);
                }
                world.refresh_container_chain(existing);
            }
            for child in loaded.children {
                let Some(cid) = place_loaded_item(world, pos, child) else {
                    continue;
                };
                add_child_to_container(world, existing, cid);
            }
            return Some(existing);
        }
        // Map changed since save — TFS discards stationary via dummy read; do not add a 2nd door.
        tracing::debug!(
            itemtype = loaded.server_id,
            x = pos.x,
            y = pos.y,
            z = pos.z,
            "house tile_store stationary item with no map match — discarded"
        );
        return None;
    }
    let mut item = loaded.item;
    item.item_type = loaded.server_id;
    let iid = world.items.insert(item);
    if !loaded.children.is_empty() || world.items_db.is_container(loaded.server_id) {
        let cap = world.container_capacity(loaded.server_id);
        let mut reg = std::mem::take(&mut world.container_registry);
        reg.register(crate::container::Container::new(iid, cap));
        world.container_registry = reg;
    }
    for child in loaded.children {
        let Some(cid) = place_loaded_item(world, pos, child) else {
            continue;
        };
        add_child_to_container(world, iid, cid);
    }
    world
        .internal_add_item_to_tile(pos, iid, crate::cylinder::CylinderFlags::NO_LIMIT)
        .log_refused();
    Some(iid)
}

/// TFS `IOMapSerialize::loadItem` stationary match (`iomapserialize.cpp` ~152–165):
/// same id, else door↔door, else bed↔bed.
fn find_matching_stationary(
    world: &GameWorld,
    pos: Position,
    loaded: &LoadedHouseItem,
) -> Option<ItemId> {
    let it = world.items_db.items.get(&loaded.server_id)?;
    if it.moveable() {
        return None;
    }
    let tile = world.map.get_tile(pos)?;
    let loaded_is_door = it.is_door();
    let loaded_is_bed = it.is_bed();
    let want_door = item_door_id(&loaded.item);
    for &id in tile
        .body()
        .down_items()
        .iter()
        .chain(tile.body().top_items().iter())
    {
        let Some(item) = world.items.get(id) else {
            continue;
        };
        let Some(map_it) = world.items_db.items.get(&item.item_type) else {
            continue;
        };
        if item.item_type == loaded.server_id {
            return Some(id);
        }
        // tile_store still has the old server id of this map item (passthrough 1638 → 2338).
        if super::legacy_ids::client_id(loaded.server_id) == Some(item.item_type) {
            return Some(id);
        }
        if loaded_is_door && map_it.is_door() && item.item_type.abs_diff(loaded.server_id) == 1 {
            // Open/closed pair only. Any two doors used to match, which turned a
            // passthrough into a closed door after the id flip.
            if want_door != 0 && item_door_id(item) != 0 && item_door_id(item) != want_door {
                continue;
            }
            return Some(id);
        }
        if loaded_is_bed && map_it.is_bed() {
            return Some(id);
        }
    }
    None
}

fn add_child_to_container(world: &mut GameWorld, parent: ItemId, child: ItemId) {
    let mut reg = std::mem::take(&mut world.container_registry);
    if let Some(c) = reg.get_mut(parent) {
        c.internal_add_item_front(child);
    }
    if let Some(ch) = reg.get_mut(child) {
        ch.parent_container = Some(parent);
        ch.container_type = ContainerType::Normal;
    }
    world.container_registry = reg;
}

/// Hydrate `tile_store` rows onto the map (`IOMapSerialize::loadHouseItems`).
pub fn load_tile_store_into_world(world: &mut GameWorld, rows: &[TileStoreRow]) {
    let decoded = decode_all_tile_store_rows(rows, &world.items_db);
    apply_decoded_house_items(world, decoded);
}

/// Decode all `tile_store` blobs (CPU; safe off the game thread).
pub fn decode_all_tile_store_rows(
    rows: &[TileStoreRow],
    items_db: &tfs_rust_content::items::ItemDatabase,
) -> Vec<(Position, Vec<LoadedHouseItem>)> {
    let mut out = Vec::new();
    for row in rows {
        match decode_tile_store_blob(&row.data, items_db) {
            Ok(tiles) => out.extend(tiles),
            Err(e) => {
                tracing::warn!(
                    house_id = row.house_id_u32(),
                    error = %e,
                    "tile_store blob parse failed"
                );
            }
        }
    }
    out
}

pub fn apply_decoded_house_items(
    world: &mut GameWorld,
    tiles: Vec<(Position, Vec<LoadedHouseItem>)>,
) {
    for (pos, items) in tiles {
        // TVP `.tvph` `cleanHouseItems` before re-add — OTBM chairs are moveable
        // and `saveTile` persists them; classic load would stack a second copy.
        strip_moveable_house_items(world, pos);
        for item in items {
            let _ = place_loaded_item(world, pos, item);
        }
    }
}

impl GameWorld {
    /// Collect `tile_store` rows for save (`IOMapSerialize::saveHouseItems`).
    pub fn encode_house_tile_store(&self) -> Vec<TileStoreRow> {
        encode_house_tile_store(self)
    }

    pub fn load_house_tile_store(&mut self, rows: &[TileStoreRow]) {
        load_tile_store_into_world(self, rows);
    }
}

#[cfg(test)]
#[path = "serialize_tests.rs"]
mod tests;
