//! Refresh fields — 7.72 `RefreshCylinders` / `RefreshSector` / `RefreshMap`.
//!
//! The OTBM is the original map (`ORIGMAPPATH`). A field marked REFRESH is put back to its
//! OTBM state when its sector is refreshed. The original stack is kept as a
//! [`TileRefreshSnap`]: taken at boot for refresh fields that hold a container or a text
//! object (their contents and text change in place), and on the first stack change for the
//! rest. Houses are never refreshed (`House::addTile` clears REFRESH).
//!
//! Minute job (`main.c` `AdvanceGame`): `RefreshCylinders` (`operate.c`) steps
//! `RefreshedCylinders` XY columns (8 in the original `map.dat`) through the whole sector box, x inner and y outer, and refreshes each floor of it that
//! `SectorRefreshable` allows. `RefreshMap` (`operate.c`) does every sector, at reboot.
//! `RefreshSector` (`map.c`) deletes every non-creature object on each refresh field and
//! loads the original objects in file order with `LoadObjects` (no events). The second
//! half of `RefreshSector` (`operate.c`) then moves each creature whose field now holds an
//! `UNPASS` object to a free field, or else sends an NPC home and deletes a monster.
//!
//! 7.72 reads the sector on its reader thread and applies it the next second; Rust applies
//! it at once, inside the same minute job.

use slotmap::SlotMap;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;

use crate::container::{Container, ContainerRegistry};
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::item::attributes::{DecayState, ItemAttributes};
use crate::tile::{Tile, TileBody, flags};

/// 7.72 sector edge (`map.c` `x / 32`).
const SECTOR: i32 = 32;
/// `SectorRefreshable` player search radius (`operate.c`: `TFindCreatures(31, 31, ...)`).
const REFRESH_PLAYER_RADIUS: i32 = 31;
/// `RefreshSector` creature search radius (`operate.c`: `TFindCreatures(16, 16, ...)`).
const REFRESH_CREATURE_RADIUS: i32 = 16;
/// Tile bits that come from the map, not from the objects on it.
const MAP_FIELD_FLAGS: u32 =
    flags::PROTECTIONZONE | flags::NOPVPZONE | flags::NOLOGOUT | flags::PVPZONE | flags::REFRESH;

/// `RefreshCylinders` statics `RefreshX` / `RefreshY` (`operate.c`), both starting at
/// `0x7FFFFFFF` so the first call wraps to `(SectorXMin, SectorYMin)`.
#[derive(Debug)]
pub(crate) struct RefreshCylinderState {
    x: i32,
    y: i32,
}

impl Default for RefreshCylinderState {
    fn default() -> Self {
        Self {
            x: i32::MAX,
            y: i32::MAX,
        }
    }
}

impl RefreshCylinderState {
    /// One step of the `RefreshCylinders` loop body.
    fn advance(&mut self, min: (i32, i32), max: (i32, i32)) -> (i32, i32) {
        if self.x >= max.0 {
            self.x = min.0;
            if self.y >= max.1 {
                self.y = min.1;
            } else {
                self.y += 1;
            }
        } else {
            self.x += 1;
        }
        (self.x, self.y)
    }
}

/// One original map object with its contents — what `LoadObjects` recreates.
#[derive(Debug, Clone, PartialEq)]
pub struct RefreshItemSnap {
    pub item_type: ItemTypeId,
    pub count: u16,
    pub attributes: Option<Box<ItemAttributes>>,
    /// Container contents in slot order (slot 0 first).
    pub children: Vec<Self>,
}

impl RefreshItemSnap {
    fn from_item(
        id: ItemId,
        items: &SlotMap<ItemId, Item>,
        reg: &ContainerRegistry,
    ) -> Option<Self> {
        let item = items.get(id)?;
        let children = reg.get(id).map_or_default(|c| {
            c.items
                .iter()
                .filter_map(|&child| Self::from_item(child, items, reg))
                .collect()
        });
        let mut attributes = item.attributes.clone();
        // The original does not run; what is made from it starts anew.
        if let Some(attributes) = attributes.as_mut()
            && attributes.has_decay_state()
        {
            attributes.set_decaying(DecayState::False);
        }
        Some(Self {
            item_type: item.item_type,
            count: item.count,
            attributes,
            children,
        })
    }
}

/// A refresh field's original ground and stacks, in the tile's own vector order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TileRefreshSnap {
    pub ground: Option<RefreshItemSnap>,
    /// The ground type when the tile has no ground object (a bare type id).
    pub ground_type: Option<ItemTypeId>,
    pub down: Vec<RefreshItemSnap>,
    pub top: Vec<RefreshItemSnap>,
}

impl TileRefreshSnap {
    pub fn from_tile(
        body: &TileBody,
        items: &SlotMap<ItemId, Item>,
        reg: &ContainerRegistry,
    ) -> Self {
        let snap = |id: &ItemId| RefreshItemSnap::from_item(*id, items, reg);
        Self {
            ground: body.ground_item.as_ref().and_then(snap),
            ground_type: body.ground,
            down: body.down_items().iter().filter_map(snap).collect(),
            top: body.top_items().iter().filter_map(snap).collect(),
        }
    }
}

/// `SectorRefreshable` (`operate.c`): no player in the 31-field box around the sector's
/// centre may see the sector's floor. Every player body counts, connected or not.
fn sector_refreshable(sx: i32, sy: i32, z: i32, players: &[Position]) -> bool {
    let cx = sx * SECTOR + SECTOR / 2;
    let cy = sy * SECTOR + SECTOR / 2;
    for p in players {
        let (px, py, pz) = (i32::from(p.x), i32::from(p.y), i32::from(p.z));
        if (px - cx).abs() > REFRESH_PLAYER_RADIUS || (py - cy).abs() > REFRESH_PLAYER_RADIUS {
            continue;
        }
        if pz <= 7 && z <= 7 {
            return false;
        }
        if pz > 7 && (z - pz).abs() <= 2 {
            return false;
        }
    }
    true
}

impl GameWorld {
    /// Take a refresh field's original stack before its first change. No-op once taken, on
    /// houses, and on fields that are not REFRESH.
    pub(crate) fn snapshot_refresh_tile(&mut self, pos: Position) {
        if self.map.refresh_snapshots.contains_key(&pos)
            || !self.map.refresh_positions.contains(&pos)
        {
            return;
        }
        let Some(tile) = self.map.get_tile(pos) else {
            return;
        };
        if matches!(tile, Tile::House(_)) || tile.body().flags & flags::REFRESH == 0 {
            return;
        }
        let snap = TileRefreshSnap::from_tile(tile.body(), &self.items, &self.container_registry);
        self.map.refresh_snapshots.insert(pos, snap);
    }

    /// Boot: snapshot refresh fields whose objects change in place — container contents and
    /// written text never pass through the tile stack, so a lazy snapshot would come late.
    pub fn snapshot_in_place_refresh_tiles(&mut self) {
        let mut positions: Vec<Position> = self.map.refresh_positions.iter().copied().collect();
        positions.sort_unstable_by_key(|p| (p.z, p.y, p.x));
        for pos in positions {
            if self.tile_holds_in_place_objects(pos) {
                self.snapshot_refresh_tile(pos);
            }
        }
    }

    /// After the startup scripts: what they made of the map is the original. They give
    /// levers and chests their numbers, and a refresh must not take those off again. With
    /// `persistMapItems` the fields hold what was saved by then, so the originals taken
    /// while the map loaded stay.
    pub(crate) fn keep_startup_changes(&mut self) {
        if self.config.persist_map_items().unwrap_or(false) {
            return;
        }
        self.map.refresh_snapshots.clear();
        self.snapshot_in_place_refresh_tiles();
    }

    /// Whether a field holds a container or a text object — things that change without a
    /// tile stack change.
    pub(crate) fn tile_holds_in_place_objects(&self, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        body.down_items().iter().chain(body.top_items()).any(|&id| {
            self.container_registry.get(id).is_some()
                || self.items.get(id).is_some_and(|item| {
                    self.items_db.is_container(item.item_type)
                        || self
                            .items_db
                            .items
                            .get(&item.item_type)
                            .is_some_and(|t| t.can_write_text)
                })
        })
    }

    /// `RefreshMap` (`operate.c`): every sector of the box that `SectorRefreshable` allows.
    /// Reboot, shutdown and Lua `Game.refreshMap()`. It calls the `map.c` `RefreshSector`
    /// directly, so no creature is moved off a restored field.
    ///
    /// Only fields with a snapshot can change, so it goes to those, in the order of the
    /// original's loops. The box itself can be far too large to walk: a few fields in opposite
    /// corners of the 8.60 map make it 18 billion places.
    pub fn refresh_map(&mut self) -> u32 {
        let players = self.player_body_positions();
        let sector = |p: &Position| {
            let (x, y) = (i32::from(p.x), i32::from(p.y));
            (x / SECTOR, y / SECTOR, i32::from(p.z))
        };
        let mut changed: Vec<Position> = self.map.refresh_snapshots.keys().copied().collect();
        changed.sort_unstable_by_key(|p| (sector(p), p.x, p.y));
        let mut n = 0;
        for fields in changed.chunk_by(|a, b| sector(a) == sector(b)) {
            let (sx, sy, z) = sector(&fields[0]);
            if !sector_refreshable(sx, sy, z, &players) {
                continue;
            }
            for &pos in fields {
                self.refresh_one_tile(pos);
                n += 1;
            }
        }
        n
    }

    /// `RefreshCylinders` (`operate.c`): the next `RefreshedCylinders` XY columns of the
    /// sector box, every floor `SectorRefreshable` allows. The original `map.dat` sets
    /// `RefreshedCylinders = 8` (config `refreshedCylinders`), a full pass in 4.8 hours.
    pub fn refresh_cylinders(&mut self) -> u32 {
        let count = self.config.refreshed_cylinders().unwrap_or(8);
        (0..count).map(|_| self.refresh_next_cylinder()).sum()
    }

    /// One pass of the `RefreshCylinders` loop body: step to the next column, refresh it.
    pub(crate) fn refresh_next_cylinder(&mut self) -> u32 {
        let Some((min, max)) = self.map.grid.sector_bounds() else {
            return 0;
        };
        let (sx, sy) = self
            .refresh_cylinder_state
            .advance((min.0, min.1), (max.0, max.1));
        self.refresh_cylinder(sx, sy)
    }

    /// One cylinder of `RefreshCylinders`: every floor of sector column `sx`, `sy` that
    /// `SectorRefreshable` allows, through the `operate.c` `RefreshSector` (restore, then
    /// move creatures off blocking fields). Returns the fields restored.
    pub fn refresh_cylinder(&mut self, sx: i32, sy: i32) -> u32 {
        let Some((min, max)) = self.map.grid.sector_bounds() else {
            return 0;
        };
        let players = self.player_body_positions();
        let mut n = 0;
        for z in min.2..=max.2 {
            if sector_refreshable(sx, sy, z, &players) {
                n += self.refresh_sector(sx, sy, z);
            }
        }
        n
    }

    /// Positions of every player creature in the world, connected or not.
    fn player_body_positions(&self) -> Vec<Position> {
        self.creatures
            .values()
            .filter(|c| matches!(c, CreatureKind::Player(_)))
            .map(|c| c.position())
            .collect()
    }

    /// `RefreshSector` (`operate.c`) for one sector floor: restore its changed refresh fields,
    /// then move creatures off fields that now block them. The
    /// reader thread hands over only sectors that hold a refresh field, so a sector without
    /// one is left alone. Returns the fields restored.
    fn refresh_sector(&mut self, sx: i32, sy: i32, z: i32) -> u32 {
        let Ok(z) = u8::try_from(z) else {
            return 0;
        };
        let mut restored = 0;
        let mut has_refresh_field = false;
        for xx in 0..SECTOR {
            for yy in 0..SECTOR {
                let (Ok(x), Ok(y)) = (
                    u16::try_from(sx * SECTOR + xx),
                    u16::try_from(sy * SECTOR + yy),
                ) else {
                    continue;
                };
                let pos = Position::new(x, y, z);
                has_refresh_field |= self.map.refresh_positions.contains(&pos);
                if self.map.refresh_snapshots.contains_key(&pos) {
                    self.refresh_one_tile(pos);
                    restored += 1;
                }
            }
        }
        if has_refresh_field {
            self.refresh_displace_creatures(sx, sy, z);
        }
        restored
    }

    /// `RefreshSector` (`map.c`): delete every non-creature object, then `LoadObjects` the
    /// original ones in file order. No merge, specials, move events or packets: the sector
    /// is refreshed only while no player can see it.
    fn refresh_one_tile(&mut self, pos: Position) {
        let Some(snap) = self.map.refresh_snapshots.get(&pos).cloned() else {
            return;
        };
        let Some(tile) = self.map.get_tile_mut(pos) else {
            return;
        };
        let body = tile.body_mut();
        let mut old: Vec<ItemId> = body.ground_item.take().into_iter().collect();
        body.ground = None;
        old.append(body.down_items_mut());
        old.append(body.top_items_mut());
        body.flags &= MAP_FIELD_FLAGS;
        for id in old {
            if let Some(item) = self.items.get_mut(id) {
                item.parent = None;
            }
            self.delete_item_tree(id);
        }

        let ground = snap.ground.map(|g| self.create_refresh_item(&g, None));
        let down: Vec<ItemId> = snap
            .down
            .iter()
            .map(|it| self.create_refresh_item(it, None))
            .collect();
        let top: Vec<ItemId> = snap
            .top
            .iter()
            .map(|it| self.create_refresh_item(it, None))
            .collect();
        let placed: Vec<ItemId> = ground.iter().chain(&down).chain(&top).copied().collect();
        for &id in &placed {
            if let Some(item) = self.items.get_mut(id) {
                item.parent = Some(crate::cylinder::Cylinder::Tile { pos });
            }
        }
        let types: Vec<u16> = placed
            .iter()
            .filter_map(|&id| self.items.get(id).map(|i| i.item_type.get()))
            .collect();
        let items_db = std::sync::Arc::clone(&self.items_db);
        if let Some(tile) = self.map.get_tile_mut(pos) {
            let body = tile.body_mut();
            if let Some(g) = ground {
                body.ground_item = Some(g);
                body.ground =
                    ((self.items.get(g).map(|i| i.item_type)).map(ItemTypeId::get)).map(ItemTypeId);
            } else {
                body.ground = snap.ground_type.map(ItemTypeId::get).map(ItemTypeId);
            }
            *body.down_items_mut() = down;
            *body.top_items_mut() = top;
            for t in types {
                if let Some(it) = items_db.items.get(&ItemTypeId(t)) {
                    crate::map::apply_item_tile_flags(body, it, &items_db);
                }
            }
        }
        // `ChangeObject` starts each new object's expiry, contents included.
        let mut stack = placed;
        while let Some(id) = stack.pop() {
            if let Some(c) = self.container_registry.get(id) {
                stack.extend(c.items.iter().copied());
            }
            self.start_decay(id);
        }
    }

    /// Create one original object and its contents (`LoadObjects` `AppendObject`).
    fn create_refresh_item(&mut self, snap: &RefreshItemSnap, parent: Option<ItemId>) -> ItemId {
        let id = self.items.insert(Item {
            item_type: snap.item_type,
            count: snap.count,
            attributes: snap.attributes.clone(),
            parent: parent.map(|p| crate::cylinder::Cylinder::Container {
                item_id: p,
                index: crate::cylinder::INDEX_WHEREEVER,
            }),
        });
        if self.items_db.is_container(snap.item_type) || !snap.children.is_empty() {
            let slots: Vec<ItemId> = snap
                .children
                .iter()
                .map(|c| self.create_refresh_item(c, Some(id)))
                .collect();
            let slot_count = u32::try_from(slots.len()).unwrap_or(u32::MAX);
            let capacity = self.container_capacity(snap.item_type).max(slot_count);
            let mut c = Container::new(id, capacity);
            c.items.clone_from(&slots);
            self.container_registry.register(c);
            for slot in slots {
                if let Some(inner) = self.container_registry.get_mut(slot) {
                    inner.parent_container = Some(id);
                }
            }
            self.refresh_container_derived(id);
        }
        id
    }

    /// Second half of `RefreshSector` (`operate.c`): every creature within 16 fields of the
    /// sector's centre on its floor whose field holds an `UNPASS` object is moved to a free
    /// field (`SearchFreeField` distance 1, no house), else an NPC goes back to its start and
    /// a monster is deleted. A player there is only logged.
    fn refresh_displace_creatures(&mut self, sx: i32, sy: i32, z: u8) {
        let cx = sx * SECTOR + SECTOR / 2;
        let cy = sy * SECTOR + SECTOR / 2;
        let (Ok(ux), Ok(uy)) = (u16::try_from(cx), u16::try_from(cy)) else {
            return;
        };
        let radius = REFRESH_CREATURE_RADIUS as u16;
        let mut found = Vec::new();
        self.map
            .grid
            .collect_spectators_sector_order(ux, uy, z, radius, radius, &mut found);
        let mut seen = rustc_hash::FxHashSet::default();
        for cid in found {
            if !seen.insert(cid) {
                continue;
            }
            let Some(pos) = self.creatures.get(cid).map(|c| c.position()) else {
                continue;
            };
            if pos.z != z
                || (i32::from(pos.x) - cx).abs() > REFRESH_CREATURE_RADIUS
                || (i32::from(pos.y) - cy).abs() > REFRESH_CREATURE_RADIUS
                || !self.field_blocks_creature(pos)
            {
                continue;
            }
            self.refresh_move_creature_off(cid, pos);
        }
    }

    /// Whether a non-creature object on the field is `UNPASS`.
    fn field_blocks_creature(&self, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        let ground = body.ground.into_iter();
        let stacked = body
            .down_items()
            .iter()
            .chain(body.top_items())
            .filter_map(|&id| self.items.get(id).map(|i| i.item_type));
        ground
            .chain(stacked)
            .any(|t| self.items_db.is_unpassable_for_field(t))
    }

    fn refresh_move_creature_off(&mut self, cid: CreatureId, pos: Position) {
        if let Some(dest) = self.search_free_field(pos, 1) {
            self.move_creature_772(cid, dest);
            return;
        }
        match self.creatures.get(cid) {
            Some(CreatureKind::Npc(npc)) => {
                let home = npc.runtime.home_position;
                tracing::info!(?pos, ?home, "refresh: NPC set back to its start");
                self.move_creature_772(cid, home);
            }
            Some(CreatureKind::Monster(_)) => {
                tracing::info!(?pos, "refresh: monster deleted");
                self.remove_creature(cid);
            }
            Some(CreatureKind::Player(_)) => {
                tracing::error!(?pos, "refresh: player on a refreshed field");
            }
            None => {}
        }
    }
}

#[cfg(test)]
#[path = "sector_refresh_tests.rs"]
mod tests;
