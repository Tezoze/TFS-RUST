//! Game map: sparse chunk grid, LOS helpers.
// C++ reference: `map.h` / `map.cpp`.

mod grid;
mod los;
mod otbm_ids;
mod otbm_load;
mod sector_index;

pub use otbm_ids::{MapItemIds, map_item_ids};

use std::collections::HashMap;

use rustc_hash::FxHashSet;
use slotmap::SlotMap;
use tfs_rust_common::Position;
use tfs_rust_content::items::ItemDatabase;

use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::item::attributes::ItemAttributes;
use crate::tile::{Tile, TileBody, flags};

pub use grid::{CHUNK_AREA, CHUNK_SIZE, SECTOR_SIZE, SparseGrid};
pub use los::walk_grid_line;

/// Runtime map state (sparse chunk grid + metadata).
#[derive(Debug)]
pub struct Map {
    pub width: u16,
    pub height: u16,
    pub grid: SparseGrid,
    pub towns: HashMap<u32, tfs_rust_content::otbm::TownData>,
    pub waypoints: HashMap<String, Position>,
    /// OTBM `HOUSETILE` membership collected at build (TFS `House::addTile` during parse).
    /// Drained by [`crate::house::ownership`] `house_scan_map` — not a full-grid walk.
    pub house_tiles: Vec<(u32, Position, Vec<ItemId>)>,
    /// Non-house `TILEFLAG_REFRESH` positions from OTBM. Cylinder raster keys off this
    /// set so lazy snapshots cannot shrink which ORIGMAP XY columns are paced.
    pub refresh_positions: FxHashSet<Position>,
    /// Item clones for REFRESH restore. Empty at load; filled on first stack mutation.
    pub refresh_snapshots: HashMap<Position, crate::sector_refresh::TileRefreshSnap>,
    /// Non-house tiles whose stack changed since the OTBM (or the last live-map load).
    pub live_dirty: FxHashSet<Position>,
    /// Full item tree at the moment a tile first became dirty — the OTBM original.
    /// A later save omits the tile when the live tree matches this clone.
    pub live_baselines: HashMap<Position, LiveTileBaseline>,
    /// Contents of OTBM containers, `(container, items in slot order)`, outermost first.
    /// The map has no container registry, so `GameWorld::register_loaded_map_containers`
    /// drains this at boot (7.72 `LoadObjects` puts a map object's contents in it too).
    pub loaded_container_contents: Vec<(ItemId, Vec<ItemId>)>,
}

/// One item in a live-map baseline, including nested container contents.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveItemBaseline {
    pub item_type: u16,
    pub count: u16,
    pub attributes: Option<Box<ItemAttributes>>,
    pub children: Vec<LiveItemBaseline>,
}

/// Ground plus both stacks, captured before the first mutation of a tile.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveTileBaseline {
    pub ground: Option<LiveItemBaseline>,
    pub down: Vec<LiveItemBaseline>,
    pub top: Vec<LiveItemBaseline>,
}

impl Map {
    pub fn insert_tile(&mut self, pos: Position, tile: Tile) {
        self.grid.insert_tile(pos.x, pos.y, pos.z, tile);
    }

    pub fn get_tile(&self, pos: Position) -> Option<&Tile> {
        self.grid.get_tile(pos.x, pos.y, pos.z)
    }

    pub fn get_tile_mut(&mut self, pos: Position) -> Option<&mut Tile> {
        self.grid.get_tile_mut(pos.x, pos.y, pos.z)
    }

    /// Clone the load-time stack on first mutation of a REFRESH tile.
    ///
    /// No-op when a snap already exists, the tile is a house, or `pos` is not in
    /// [`Self::refresh_positions`]. Restore uses this clone, not live ItemIds.
    pub fn snapshot_refresh_if_needed(&mut self, pos: Position, items: &SlotMap<ItemId, Item>) {
        if self.refresh_snapshots.contains_key(&pos) {
            return;
        }
        if !self.refresh_positions.contains(&pos) {
            return;
        }
        let Some(tile) = self.get_tile(pos) else {
            return;
        };
        if matches!(tile, Tile::House(_)) {
            return;
        }
        if tile.body().flags & flags::REFRESH == 0 {
            return;
        }
        let snap = crate::sector_refresh::TileRefreshSnap::from_tile(tile.body(), items);
        self.refresh_snapshots.insert(pos, snap);
    }

    /// Find a tile that holds `item_id` (down or top stack). Used for house / auto-close checks.
    // C++ ref: `Thing::getTile` / map item position queries (`game.cpp`).
    pub fn find_item_position(&self, item_id: ItemId) -> Option<Position> {
        self.grid.find_item_position(item_id)
    }

    pub fn for_each_tile(&self, f: impl FnMut(Position, &Tile)) {
        self.grid.for_each_tile(f);
    }

    /// True if tile blocks movement (no tile = blocked).
    pub fn is_walkable(&self, pos: Position) -> bool {
        match self.get_tile(pos) {
            Some(t) => {
                let body = t.body();
                body.flags & flags::BLOCK_SOLID == 0 && body.ground.is_some()
            }
            None => false,
        }
    }

    /// C++ `Map::isTileClear` (repo-root `src/map.cpp:496-508`) — blocks sight **only** on
    /// `CONST_PROP_BLOCKPROJECTILE` (Rust `UNTHROW`, set from `ItemType::block_projectile`).
    /// A missing tile does **not** block (C++ returns `true` for null tiles).
    pub(crate) fn blocks_sight(&self, pos: Position) -> bool {
        match self.get_tile(pos) {
            Some(t) => {
                let body = t.body();
                body.flags & flags::UNTHROW != 0
            }
            None => false,
        }
    }

    /// Update tile stack + 16×16 sector spatial index (`Map::moveCreature` — `map.cpp`).
    ///
    /// Audit #3: a creature placed on a void (unloaded) tile would be silently dropped from
    /// both the tile stack and the chunk spatial index. Surface the violation instead —
    /// `tracing::error!` in release, `debug_assert!` panic in debug/test. Never panics in
    /// release (per `tfs-packets.md` validation rules).
    pub fn register_creature_at(&mut self, pos: Position, id: CreatureId) {
        self.register_creature_role_at(pos, id, false);
    }

    /// Same as [`Self::register_creature_at`] with player-list membership for sector find.
    pub fn register_creature_role_at(&mut self, pos: Position, id: CreatureId, is_player: bool) {
        let tile_present = self.get_tile(pos).is_some();
        if let Some(t) = self.get_tile_mut(pos) {
            let body = t.body();
            if !body.creatures().contains(&id) {
                t.add_creature(id);
            }
        }
        self.grid
            .register_creature_role(pos.x, pos.y, pos.z, id, is_player);
        if !tile_present {
            tracing::error!(
                x = pos.x, y = pos.y, z = pos.z, creature = ?id,
                "register_creature_at: target tile is void (unloaded); \
                 creature dropped from tile stack + sector spatial index"
            );
            debug_assert!(
                tile_present,
                "register_creature_at: target tile at {:?} must exist (void placement)",
                pos
            );
        }
    }

    /// Move a creature between two tiles. Tile stacks update as an unregister + register; the
    /// 16×16 sector lists keep the creature's place inside one block (`MoveChainCreature`,
    /// `crmain.cc:1059-1072`).
    pub fn move_creature_between(
        &mut self,
        from: Position,
        to: Position,
        id: CreatureId,
        is_player: bool,
    ) {
        if let Some(t) = self.get_tile_mut(from) {
            t.remove_creature(id);
        }
        let tile_present = self.get_tile(to).is_some();
        if let Some(t) = self.get_tile_mut(to)
            && !t.body().creatures().contains(&id)
        {
            t.add_creature(id);
        }
        self.grid
            .relocate_creature((from.x, from.y), (to.x, to.y, to.z), id, is_player);
        debug_assert!(
            tile_present,
            "move_creature_between: target tile at {to:?} must exist"
        );
    }

    /// Audit #3 / #7: unregistering on a void tile is a silent no-op in the old code; log at
    /// `warn` so untracked-state bugs are observable. Routes through the grid's `pub(super)`
    /// seam so the dual lists cannot desync via direct grid calls (audit #7).
    pub fn unregister_creature_at(&mut self, pos: Position, id: CreatureId) {
        let tile_present = self.get_tile(pos).is_some();
        if let Some(t) = self.get_tile_mut(pos) {
            t.remove_creature(id);
        }
        self.grid.unregister_creature(pos.x, pos.y, pos.z, id);
        if !tile_present {
            tracing::warn!(
                x = pos.x, y = pos.y, z = pos.z, creature = ?id,
                "unregister_creature_at: target tile is void (unloaded); \
                 creature was not tracked at this position"
            );
        }
    }

    /// Debug-only dual-list consistency check (audit #7). No-op in release builds.
    pub fn debug_assert_creature_lists_agree(&self) {
        self.grid.debug_assert_creature_lists_agree();
    }
}

/// Props still contributed by other things on a tile (excluding one item).
/// Used by [`reset_item_tile_flags`] — C++ `Tile::hasProperty(exclude, prop)`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TileRemainingProps {
    pub block_solid: bool,
    pub immovable_block_solid: bool,
    pub block_path: bool,
    pub no_field_block_path: bool,
    pub immovable_block_path: bool,
    pub immovable_no_field_block_path: bool,
    pub supports_hangable: bool,
    pub unthrow: bool,
    pub hook_east: bool,
    pub hook_south: bool,
}

/// Scan tile for property contributors excluding `exclude` — C++ `Tile::hasProperty(exclude, …)`.
pub(crate) fn tile_remaining_props(
    body: &TileBody,
    items: &SlotMap<ItemId, Item>,
    items_db: &ItemDatabase,
    exclude: ItemId,
) -> TileRemainingProps {
    let mut out = TileRemainingProps::default();
    let mut consider = |it: &tfs_rust_content::otb::ItemType| {
        if it.block_solid() {
            out.block_solid = true;
            if !it.moveable() {
                out.immovable_block_solid = true;
            }
        }
        if it.block_path_find() {
            out.block_path = true;
            if !it.is_magic_field() {
                out.no_field_block_path = true;
                if !it.moveable() {
                    out.immovable_no_field_block_path = true;
                }
            }
            if !it.moveable() {
                out.immovable_block_path = true;
            }
        }
        if it.block_projectile() {
            out.unthrow = true;
        }
        // 772 `HookEast`/`HookSouth` live on wall pieces (`objects.srv` TypeID 1270/1271),
        // not on `HANG` lamps. OTB: `FLAG_VERTICAL` → east hook, `FLAG_HORIZONTAL` → south.
        if it.is_vertical() {
            out.hook_east = true;
        }
        if it.is_horizontal() {
            out.hook_south = true;
        }
        if it.is_vertical() || it.is_horizontal() {
            out.supports_hangable = true;
        }
    };

    // The departing ground is `exclude`. Counting `body.ground` here left
    // BLOCKSOLID set after water → drawbridge (`change_item_type`).
    if body.ground_item != Some(exclude)
        && let Some(ground_type) = body.ground
        && let Some(it) = items_db.items.get(&ground_type)
    {
        consider(it);
    }
    for &iid in body.down_items().iter().chain(body.top_items().iter()) {
        if iid == exclude {
            continue;
        }
        if let Some(item) = items.get(iid)
            && let Some(it) = items_db.items.get(&item.item_type)
        {
            consider(it);
        }
    }
    out
}

/// Clear tile flags that the departing item contributed and no remaining thing still needs.
/// C++ ref: `Tile::resetTileFlags` — `src/tile.cpp:1537-1596`.
pub(crate) fn reset_item_tile_flags(
    body: &mut TileBody,
    departing: &tfs_rust_content::otb::ItemType,
    remaining: &TileRemainingProps,
    items_db: &ItemDatabase,
) {
    if departing.floor_change != 0
        || departing
            .xml_attributes
            .get("floorchange")
            .is_some_and(|s| !s.is_empty())
    {
        body.flags &= !flags::FLOORCHANGE;
    }

    if departing.block_solid() && !remaining.block_solid {
        body.flags &= !flags::BLOCKSOLID;
    }
    if departing.block_solid() && !departing.moveable() && !remaining.immovable_block_solid {
        body.flags &= !flags::IMMOVABLEBLOCKSOLID;
    }
    if departing.block_path_find() && !remaining.block_path {
        body.flags &= !flags::BLOCKPATH;
    }
    if departing.block_path_find() && !departing.is_magic_field() && !remaining.no_field_block_path
    {
        body.flags &= !flags::NOFIELDBLOCKPATH;
    }
    if departing.block_path_find() && !departing.moveable() && !remaining.immovable_block_path {
        body.flags &= !flags::IMMOVABLEBLOCKPATH;
    }
    if departing.block_path_find()
        && !departing.is_magic_field()
        && !departing.moveable()
        && !remaining.immovable_no_field_block_path
    {
        body.flags &= !flags::IMMOVABLENOFIELDBLOCKPATH;
    }
    if departing.block_projectile() && !remaining.unthrow {
        body.flags &= !flags::UNTHROW;
    }
    if departing.is_vertical() && !remaining.hook_east {
        body.flags &= !flags::HOOKEAST;
    }
    if departing.is_horizontal() && !remaining.hook_south {
        body.flags &= !flags::HOOKSOUTH;
    }
    if (departing.is_vertical() || departing.is_horizontal()) && !remaining.supports_hangable {
        body.flags &= !flags::SUPPORTS_HANGABLE;
    }
    // TFS resets these unconditionally when the departing item is of that kind.
    if departing.is_teleport() {
        body.flags &= !flags::TELEPORT;
    }
    if departing.is_magic_field() {
        body.flags &= !flags::MAGICFIELD;
    }
    if departing.is_mailbox() {
        body.flags &= !flags::MAILBOX;
    }
    if departing.is_trashholder() {
        body.flags &= !flags::TRASHHOLDER;
    }
    if departing.is_bed() {
        body.flags &= !flags::BED;
    }
    if items_db.is_depot(departing.server_id) {
        body.flags &= !flags::DEPOT;
    }
}

/// Set runtime tile-state flags from an item's OTB properties, matching C++ `Tile::setTileFlags`.
/// C++ ref: src/tile.cpp:1478-1535
pub(crate) fn apply_item_tile_flags(
    body: &mut TileBody,
    item_type: &tfs_rust_content::otb::ItemType,
    items_db: &ItemDatabase,
) {
    if body.flags & flags::FLOORCHANGE == 0 {
        let typed = u32::from(item_type.floor_change);
        if typed != 0 {
            body.flags |= typed;
        } else if let Some(fc) = item_type.xml_attributes.get("floorchange") {
            let fc_flag = match fc.as_str() {
                "down" => flags::FLOORCHANGE_DOWN,
                "north" => flags::FLOORCHANGE_NORTH,
                "south" => flags::FLOORCHANGE_SOUTH,
                "east" => flags::FLOORCHANGE_EAST,
                "west" => flags::FLOORCHANGE_WEST,
                "southalt" => flags::FLOORCHANGE_SOUTH_ALT,
                "eastalt" => flags::FLOORCHANGE_EAST_ALT,
                _ => 0,
            };
            body.flags |= fc_flag;
        }
    }

    if item_type.block_solid() {
        body.flags |= flags::BLOCKSOLID;
    }

    if item_type.block_solid() && !item_type.moveable() {
        body.flags |= flags::IMMOVABLEBLOCKSOLID;
    }

    if item_type.block_path_find() {
        body.flags |= flags::BLOCKPATH;
    }

    // C++ `CONST_PROP_NOFIELDBLOCKPATH` / `IMMOVABLENOFIELDBLOCKPATH` — `!isMagicField() && blockPathFind` (`src/item.cpp`).
    if item_type.block_path_find() && !item_type.is_magic_field() {
        body.flags |= flags::NOFIELDBLOCKPATH;
        if !item_type.moveable() {
            body.flags |= flags::IMMOVABLENOFIELDBLOCKPATH;
        }
    }

    if item_type.block_path_find() && !item_type.moveable() {
        body.flags |= flags::IMMOVABLEBLOCKPATH;
    }

    // 772 `UNTHROW` — projectile-block, distinct from BLOCKSOLID/BLOCKPATH (`info.cc` `ThrowPossible`).
    if item_type.block_projectile() {
        body.flags |= flags::UNTHROW;
    }

    // 772 `CoordinateFlag(HOOKSOUTH/HOOKEAST)` (`map.cc:2415-2425`, `objects.cc:142-144`).
    // Walls carry the hook (`objects.srv` brick 1270 `HookEast` / 1271 `HookSouth`); hangables
    // carry `Hang` only. OTB `FLAG_VERTICAL` ≡ `HookEast`; `FLAG_HORIZONTAL` ≡ `HookSouth`
    // (TFS `isVertical`/`isHorizontal`; `clientid_output` 1270 vertical / 1271 horizontal).
    if item_type.is_vertical() {
        body.flags |= flags::HOOKEAST;
    }
    if item_type.is_horizontal() {
        body.flags |= flags::HOOKSOUTH;
    }

    if items_db.is_depot(item_type.server_id) {
        body.flags |= flags::DEPOT;
    }

    if item_type.is_teleport() {
        body.flags |= flags::TELEPORT;
    }

    if item_type.is_magic_field() {
        body.flags |= flags::MAGICFIELD;
    }

    if item_type.is_mailbox() {
        body.flags |= flags::MAILBOX;
    }

    if item_type.is_trashholder() {
        body.flags |= flags::TRASHHOLDER;
    }

    if item_type.is_bed() {
        body.flags |= flags::BED;
    }

    // C++ `CONST_PROP_SUPPORTHANGABLE` — `it.isHorizontal || it.isVertical` (`src/item.cpp`).
    if item_type.is_vertical() || item_type.is_horizontal() {
        body.flags |= flags::SUPPORTS_HANGABLE;
    }
}

#[cfg(test)]
mod tile_flag_tests;
