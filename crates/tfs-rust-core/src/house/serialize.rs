//! House `tile_store` blobs — TFS `IOMapSerialize::{saveTile,saveItem,loadHouseItems}`.
//! C++ reference: `iomapserialize.cpp` `saveTile` / `saveItem` / `loadItem` / `loadContainer`.
//! Pack: TFS DB blob format. Overlay: TVP `cleanHouseItems` for moveables so OTBM
//! chairs are not stacked with `tile_store` copies (`item.cpp` `isHouseItem`).
//!
//! Per-tile: `u16 x, u16 y, u8 z, u32 item_count`, then nested `saveItem` payloads.
//! Ground is never stored. Nested containers use `ATTR_CONTAINER_ITEMS` (23).
//!
//! Corpus: once a house is saved, its fields load their contents only from the save
//! (`map.c` `PatchSector` 1764-1767 / 1806-1808: `House && SaveHouses` skips the map file).
//! A saved house always has at least one row; a house with nothing to store writes one
//! row with an empty blob so the next boot still knows it was saved.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::error::{Result, TfsRustError};
use tfs_rust_common::{Position, PropStream, PropWriteStream};
use tfs_rust_db::TileStoreRow;

use crate::container::ContainerType;
use crate::game_world::GameWorld;
use crate::game_world::save::write_item_blob_live;
use crate::ids::ItemId;
use crate::item::Item;
use crate::item::attributes::AttrType;
use crate::item::blob::parse_item_blob_from_stream;
use crate::refused::LogRefused;
use crate::tile::Tile;

/// Decoded house-tile item (tests + loader).
#[derive(Debug, Clone)]
pub struct LoadedHouseItem {
    pub server_id: ItemTypeId,
    pub item: Item,
    pub children: Vec<Self>,
}

/// Saved house items that found no place in this world: the item list or the map does not have
/// what they need. The next house save would leave them out for good.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct HouseItemLoss {
    /// How many of each type, things inside a lost bag included.
    pub items: BTreeMap<u16, u32>,
    pub houses: BTreeSet<u32>,
    /// `tile_store` rows that cannot be read at all.
    pub unreadable_rows: u32,
}

impl HouseItemLoss {
    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }

    /// Items and unreadable rows together.
    pub fn total(&self) -> u32 {
        self.items.values().sum::<u32>() + self.unreadable_rows
    }

    fn lose(&mut self, item: &LoadedHouseItem) {
        *self.items.entry(item.server_id.get()).or_default() += 1;
        self.lose_all(&item.children);
    }

    fn lose_all(&mut self, items: &[LoadedHouseItem]) {
        for item in items {
            self.lose(item);
        }
    }

    /// As [`Self::lose`], for an object that is already in the world.
    fn lose_placed(&mut self, world: &GameWorld, item_id: ItemId) {
        if let Some(item) = world.items.get(item_id) {
            *self.items.entry(item.item_type.get()).or_default() += 1;
        }
        self.lose_contents(world, item_id);
    }

    fn lose_contents(&mut self, world: &GameWorld, item_id: ItemId) {
        if let Some(container) = world.container_registry.get(item_id) {
            for &child in &container.items {
                self.lose_placed(world, child);
            }
        }
    }
}

fn item_door_id(item: &Item) -> u8 {
    item.attributes.as_deref().map_or(0, |a| a.get_door_id())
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

/// One saved object and its contents; a decaying object stores the time it has left
/// (`map.c` `SaveObjects`: `CronInfo(Obj, false)`), nested ones included.
fn write_saved_item(world: &GameWorld, item_id: ItemId, w: &mut PropWriteStream) {
    let Some(item) = world.items.get(item_id) else {
        return;
    };
    w.write_u16(item.item_type.get());
    let attr = write_item_blob_live(world, item_id, item);
    for b in attr {
        w.write_u8(b);
    }
    let children = world.container_registry.get(item_id).map_or_default(|c| {
        let mut v = c.items.clone();
        v.reverse();
        v
    });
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

/// Encode the fields of one house (its tiles and its hooked walls) that have persistable
/// items, or one empty-blob row marking the house as saved when none has (`map.c`
/// `PatchSector`: a saved house never reloads its contents from the map file).
pub fn encode_house_tiles(world: &GameWorld, house_id: u32) -> Vec<TileStoreRow> {
    if !world.houses.records.contains_key(&house_id) {
        return Vec::new();
    }
    let mut rows: Vec<TileStoreRow> = super::fields::house_saved_fields(world, house_id)
        .into_iter()
        .filter_map(|pos| {
            let tile = world.map.get_tile(pos)?;
            encode_one_tile(world, pos, tile).map(|data| TileStoreRow::new(house_id, data))
        })
        .collect();
    if rows.is_empty() {
        rows.push(TileStoreRow::new(house_id, Vec::new()));
    }
    rows
}

/// Encode every house (`saveHouseItems`); see [`encode_house_tiles`].
pub fn encode_house_tile_store(world: &GameWorld) -> Vec<TileStoreRow> {
    world
        .houses
        .records
        .keys()
        .flat_map(|&house_id| encode_house_tiles(world, house_id))
        .collect()
}

fn read_saved_item(stream: &mut PropStream<'_>) -> Result<LoadedHouseItem> {
    let server_id = stream.read_u16()?;
    // Contents are read whatever the catalog says of the type: a bag it does not know must
    // not make the rest of the field unreadable.
    let parsed = parse_item_blob_from_stream(stream, true)?;
    let mut item = Item::new_single(server_id);
    item.attributes = Some(Box::new(parsed.attrs));
    if let Some(st) = parsed.subtype_override {
        item.count = u16::from(st).max(1);
    }
    let mut children = Vec::new();
    if let Some(n) = parsed.container_item_count {
        for _ in 0..n {
            children.push(read_saved_item(stream)?);
        }
        let end = stream.read_u8()?;
        if end != 0 {
            return Err(TfsRustError::PropStream(
                "house item missing container attr end".into(),
            ));
        }
    }
    Ok(LoadedHouseItem {
        server_id: ItemTypeId(server_id),
        item,
        children,
    })
}

/// Decode one `tile_store.data` blob (one or more tiles concatenated).
pub fn decode_tile_store_blob(data: &[u8]) -> Result<Vec<(Position, Vec<LoadedHouseItem>)>> {
    let mut stream = PropStream::new(data);
    let mut out = Vec::new();
    while let Ok(x) = stream.read_u16() {
        let y = stream.read_u16()?;
        let z = stream.read_u8()?;
        let count = stream.read_u32()?;
        let mut items = Vec::new();
        for _ in 0..count {
            items.push(read_saved_item(&mut stream)?);
        }
        out.push((Position::new(x, y, z), items));
    }
    Ok(out)
}

/// Map items a saved house drops at boot: everything `saveTile` stores fresh (moveable or
/// force-serialize). Doors/beds/blackboards stay — `place_loaded_item` matches and
/// transforms them.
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

/// Drop the map-file contents of a saved house field: moveables, and whatever the map put
/// in stationary containers. The save is the only source (`map.c` `PatchSector` 1764-1767).
fn clear_saved_house_field(world: &mut GameWorld, pos: Position) {
    let mut roots = Vec::new();
    let mut stationary_containers = Vec::new();
    if let Some(tile) = world.map.get_tile(pos) {
        let body = tile.body();
        for &id in body.down_items().iter().chain(body.top_items().iter()) {
            if is_moveable_house_overlay(world, id) {
                roots.push(id);
            } else if world.container_registry.get(id).is_some() {
                stationary_containers.push(id);
            }
        }
    }
    for root in roots {
        world
            .internal_remove_item_from_tile(pos, root, u16::MAX)
            .log_refused();
        world.delete_item_tree(root);
    }
    for container in stationary_containers {
        let contents = world
            .container_registry
            .get_mut(container)
            .map_or_default(|c| std::mem::take(&mut c.items));
        if contents.is_empty() {
            continue;
        }
        for id in contents {
            world.delete_item_tree(id);
        }
        world.refresh_container_chain(container);
    }
}

/// Place one saved top-level object on its house tile. What cannot be placed, with everything
/// in it, goes on `loss`.
fn place_loaded_item(
    world: &mut GameWorld,
    pos: Position,
    loaded: LoadedHouseItem,
    loss: &mut HouseItemLoss,
) -> Option<ItemId> {
    let Some(loaded_it) = world.items_db.items.get(&loaded.server_id).cloned() else {
        loss.lose(&loaded);
        return None;
    };
    // Stationary door/bed/blackboard: match map item, attrs, then transform (TFS `loadItem`).
    // Moveable (or force-serialize) items are always created fresh.
    if !loaded_it.moveable() {
        if let Some(existing) = find_matching_stationary(world, pos, &loaded) {
            let map_type = world
                .items
                .get(existing)
                .map_or(loaded.server_id, |item| item.item_type);
            // Saved id is the pre-cutover server id of the map item. Keep the client id.
            let new_type = if super::legacy_ids::client_id(loaded.server_id) == Some(map_type.get())
            {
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
            // Map contents were dropped by `clear_saved_house_field`; the save refills it.
            place_loaded_children(world, existing, loaded.children, loss);
            return Some(existing);
        }
        // Map changed since save — TFS discards stationary via dummy read; do not add a 2nd door.
        // It belongs to the map, but what somebody put into it does not.
        loss.lose_all(&loaded.children);
        tracing::debug!(
            itemtype = %loaded.server_id,
            x = pos.x,
            y = pos.y,
            z = pos.z,
            "house tile_store stationary item with no map match — discarded"
        );
        return None;
    }
    let iid = build_loaded_tree(world, loaded, loss);
    // `AppendObject` never merges: two saved stacks on one field stay two objects.
    let flags = crate::cylinder::CylinderFlags::NO_LIMIT
        .union(crate::cylinder::CylinderFlags::NO_MERGE)
        .union(crate::cylinder::CylinderFlags::IGNORE_AUTO_STACK);
    if world.internal_add_item_to_tile(pos, iid, flags).is_err() {
        loss.lose_placed(world, iid);
        world.delete_item_tree(iid);
        return None;
    }
    Some(iid)
}

/// Create a saved object and its contents off-map. The caller places the root; children
/// go only into their container (`map.c` `LoadObjects` 1395-1415, `AppendObject(Con, …)`).
fn build_loaded_tree(
    world: &mut GameWorld,
    loaded: LoadedHouseItem,
    loss: &mut HouseItemLoss,
) -> ItemId {
    let mut item = loaded.item;
    item.item_type = loaded.server_id;
    let iid = world.items.insert(item);
    if !loaded.children.is_empty() || world.items_db.is_container(loaded.server_id) {
        let cap = world.container_capacity(loaded.server_id);
        let mut reg = std::mem::take(&mut world.container_registry);
        reg.register(crate::container::Container::new(iid, cap));
        world.container_registry = reg;
    }
    place_loaded_children(world, iid, loaded.children, loss);
    iid
}

/// Fill `parent` with saved contents and start their expiry, as the top-level tile add
/// does (`map.c` `LoadObjects`: `CronChange` per object, nested ones included).
fn place_loaded_children(
    world: &mut GameWorld,
    parent: ItemId,
    children: Vec<LoadedHouseItem>,
    loss: &mut HouseItemLoss,
) {
    for child in children {
        if !world.items_db.items.contains_key(&child.server_id) {
            loss.lose(&child);
            continue;
        }
        let cid = build_loaded_tree(world, child, loss);
        add_child_to_container(world, parent, cid);
        world.start_decay(cid);
    }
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
        if super::legacy_ids::client_id(loaded.server_id) == Some(item.item_type.get()) {
            return Some(id);
        }
        if loaded_is_door
            && map_it.is_door()
            && item.item_type.get().abs_diff(loaded.server_id.get()) == 1
        {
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
    if let Some(ch) = world.items.get_mut(child) {
        ch.parent = Some(crate::cylinder::Cylinder::Container {
            item_id: parent,
            index: crate::cylinder::INDEX_WHEREEVER,
        });
    }
}

/// Hydrate `tile_store` rows onto the map (`IOMapSerialize::loadHouseItems`).
pub fn load_tile_store_into_world(world: &mut GameWorld, rows: &[TileStoreRow]) -> HouseItemLoss {
    apply_decoded_house_items(world, decode_all_tile_store_rows(rows))
}

/// Decoded `tile_store`: the houses saved at least once, and the saved tiles.
#[derive(Debug, Default)]
pub struct DecodedHouseItems {
    /// Houses with any row. Their fields take nothing from the map file.
    pub saved_houses: HashSet<u32>,
    /// House, field, and what lies on it.
    pub tiles: Vec<(u32, Position, Vec<LoadedHouseItem>)>,
    /// Houses with a row that cannot be read, once per row.
    pub unreadable: Vec<u32>,
}

/// Decode all `tile_store` blobs (CPU; safe off the game thread).
pub fn decode_all_tile_store_rows(rows: &[TileStoreRow]) -> DecodedHouseItems {
    let mut out = DecodedHouseItems::default();
    for row in rows {
        // A row that fails to parse still marks its house as saved: reviving the map
        // furniture next to the parsed rows would duplicate it.
        let house_id = row.house_id_u32();
        out.saved_houses.insert(house_id);
        match decode_tile_store_blob(&row.data) {
            Ok(tiles) => {
                let tiles = tiles.into_iter().map(|(pos, items)| (house_id, pos, items));
                out.tiles.extend(tiles);
            }
            Err(e) => {
                tracing::warn!(house_id, error = %e, "tile_store blob parse failed");
                out.unreadable.push(house_id);
            }
        }
    }
    out
}

/// Overlay the save onto the map. Every field of a saved house, hooked walls included, is
/// cleared of its map-file contents first, rows or not (`map.c` `PatchSector` 1764-1767,
/// 1806-1808). Houses never saved (fresh database) keep the mapper's furniture.
///
/// Returns what the next house save would lose: this changes the world only, so a caller can
/// still stop before anything is written.
#[must_use]
pub fn apply_decoded_house_items(
    world: &mut GameWorld,
    decoded: DecodedHouseItems,
) -> HouseItemLoss {
    let mut fields: Vec<Position> = decoded
        .saved_houses
        .iter()
        .flat_map(|&id| super::fields::house_saved_fields(world, id))
        .chain(decoded.tiles.iter().map(|(_, pos, _)| *pos))
        .collect();
    fields.sort_unstable_by_key(|p| (p.z, p.y, p.x));
    fields.dedup();
    for pos in fields {
        clear_saved_house_field(world, pos);
    }
    let mut loss = HouseItemLoss {
        unreadable_rows: decoded.unreadable.len() as u32,
        houses: decoded.unreadable.into_iter().collect(),
        ..HouseItemLoss::default()
    };
    for (house_id, pos, items) in decoded.tiles {
        let before = loss.total();
        // A save writes the fields of the houses only.
        let is_saved = super::fields::house_field_owner(world, pos).is_some();
        for item in items {
            let placed = place_loaded_item(world, pos, item, &mut loss);
            if let Some(id) = placed.filter(|_| !is_saved) {
                if is_moveable_house_overlay(world, id) {
                    loss.lose_placed(world, id);
                } else {
                    loss.lose_contents(world, id);
                }
            }
        }
        if loss.total() > before {
            loss.houses.insert(house_id);
        }
    }
    loss
}

impl GameWorld {
    /// Collect `tile_store` rows for save (`IOMapSerialize::saveHouseItems`).
    pub fn encode_house_tile_store(&self) -> Vec<TileStoreRow> {
        encode_house_tile_store(self)
    }

    pub fn load_house_tile_store(&mut self, rows: &[TileStoreRow]) -> HouseItemLoss {
        load_tile_store_into_world(self, rows)
    }
}

#[cfg(test)]
#[path = "serialize_tests.rs"]
mod tests;
