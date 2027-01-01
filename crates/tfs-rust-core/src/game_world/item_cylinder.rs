//! Item cylinder resolution and tile add/remove.
//!
//! - `Game::internalGetCylinder`, `internalGetThing`, `internalAddItem`, `internalRemoveItem` — `game.cpp`.
//! - `Tile::queryAdd` / `Tile::addThing` (ground, splash replace, always-on-top insert) — `tile.cpp`.

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;

use crate::creature::CreatureKind;
use crate::cylinder::{Cylinder, CylinderFlags, INDEX_WHEREEVER};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::refused::LogRefused;
use crate::return_value::ReturnValue;
use crate::thing::{LookTarget, Thing};

impl GameWorld {
    // === Item Movement (B.4) ===
    // C++ reference: `src/game.cpp` Game::internalMoveItem (~1078), internalAddItem (~1287),
    //                internalRemoveItem (~1376), internalGetCylinder (~197), internalGetThing (~213).

    /// Resolve a client-encoded position to a `Cylinder`.
    // C++ ref: src/game.cpp:197 Game::internalGetCylinder
    pub fn internal_get_cylinder(&self, cid: CreatureId, pos: Position) -> Option<Cylinder> {
        if pos.x != 0xFFFF {
            // Map tile
            if self.map.get_tile(pos).is_some() {
                return Some(Cylinder::Tile { pos });
            }
            return None;
        }
        // Container (y & 0x40) — `game.cpp` `internalGetCylinder` container branch.
        if pos.y & 0x40 != 0 {
            let client_cid = (pos.y & 0x0F) as u8;
            if let Some(pos) = self.browsed_field(cid, client_cid) {
                return Some(Cylinder::Tile { pos });
            }
            let container_id = self
                .container_registry
                .get_container_by_cid(cid, client_cid)?;
            let place = self
                .container_registry
                .place_of_window_slot(cid, client_cid, pos.z);
            // A place of a later page must not read as one of the special destinations.
            let index = if pos.z < 254 && place >= 254 {
                INDEX_WHEREEVER
            } else {
                i32::try_from(place).unwrap_or(INDEX_WHEREEVER)
            };
            return Some(Cylinder::Container {
                item_id: container_id,
                index,
            });
        }
        // Inventory slot
        Some(Cylinder::Inventory {
            player_id: cid,
            slot: pos.y as u8,
        })
    }

    /// 772 `GetTopObject(x, y, z, true)` — first non-BANK/CLIP/BOTTOM/TOP/creature object.
    /// Used for the top moveable check in the Move path.
    // C++ ref: `info.cc:366-388` `GetTopObject`
    /// 772 `GetTopObject(x, y, z, true)` — first non-BANK/CLIP/BOTTOM/TOP/creature object.
    /// `ignore` is an optional `ItemId` to skip (used by the 772 `Move` `Ignore` parameter).
    pub(crate) fn get_top_object_for_move(
        &self,
        pos: Position,
        ignore: Option<ItemId>,
    ) -> Option<ItemId> {
        let tile = self.map.get_tile(pos)?;
        let body = tile.body();

        // Ground is always skipped (BANK).
        // Cip order: ground → top items → creatures → down items.
        for &iid in body.top_items() {
            if ignore == Some(iid) {
                continue;
            }
            if let Some(i) = self.items.get(iid)
                && let Some(t) = self.items_db.items.get(&i.item_type)
            {
                // TOP / CLIP / BOTTOM render categories are always-on-top.
                // `CheckTopMoveObject` only accepts the first *moveable* object (T4).
                if !t.always_on_top() && t.moveable() {
                    return Some(iid);
                }
            }
        }
        // Creatures are skipped when Move=true.
        for &iid in body.down_items() {
            if ignore == Some(iid) {
                continue;
            }
            if let Some(i) = self.items.get(iid)
                && let Some(t) = self.items_db.items.get(&i.item_type)
            {
                // Cip BOTTOM (pools) sit below creatures; LOW (incl. magic fields) after.
                // Skip BOTTOM / always-on-top / immovable when picking the top move object.
                if !t.is_cip_priority_bottom() && !t.always_on_top() && t.moveable() {
                    return Some(iid);
                }
            }
        }
        None
    }

    /// Resolve a client-encoded position to a `Thing` (item or creature on a tile).
    // C++ ref: src/game.cpp:213 Game::internalGetThing (STACKPOS_MOVE path)
    pub fn internal_get_thing_move(
        &self,
        cid: CreatureId,
        pos: Position,
        stack_pos: u8,
        sprite_id: u16,
    ) -> Option<Thing> {
        if pos.x != 0xFFFF {
            self.map.get_tile(pos)?;
            // 772 `CMoveObject` sets `RNum = 1` and `GetObject` walks the tile list for the
            // client `TypeID` (`info.cc:398-432`), allowing a buried item to be moved by sprite.
            // The top moveable candidate is `GetTopObject(true)` (`info.cc:366-388`).
            if let Some(top_item_id) = self.get_top_object_for_move(pos, None)
                && self.validate_item_sprite(top_item_id, sprite_id)
            {
                return Some(Thing::Item(top_item_id));
            }
            if let Some(item_id) = self.find_tile_item_by_client_sprite(pos, sprite_id) {
                return Some(Thing::Item(item_id));
            }
            // 7.72 `GetObject` walks the field for the first object of the client's type
            // (`info.c` `GetObject`); a creature is type 99, so only a packet naming 99
            // moves the creature. A stale packet naming an object that is gone finds
            // nothing (`NOTACCESSIBLE`) instead of pushing whoever stands there.
            if sprite_id != 99 {
                return None;
            }
            return self.find_tile_bottom_visible_creature(pos, cid);
        }
        // An open container: `GetContainerObject(Con, RNum)` takes the slot from the
        // packet's stack byte, and the object must be of the client's type
        // (`info.c` `GetObject`).
        if pos.y & 0x40 != 0 {
            let client_cid = (pos.y & 0x0F) as u8;
            if let Some(iid) = self.browsed_item(cid, client_cid, stack_pos) {
                return self
                    .validate_item_sprite(iid, sprite_id)
                    .then_some(Thing::Item(iid));
            }
            let slot = self
                .container_registry
                .place_of_window_slot(cid, client_cid, stack_pos);
            let container_id = self
                .container_registry
                .get_container_by_cid(cid, client_cid)?;
            let c = self.container_registry.get(container_id)?;
            let iid = c.get_item(slot)?;
            return self
                .validate_item_sprite(iid, sprite_id)
                .then_some(Thing::Item(iid));
        }
        // A body slot: `GetBodyObject`, then the same type check.
        let slot = pos.y as u8;
        if let Some(iid) = self.get_player_inventory_item(cid, slot) {
            return self
                .validate_item_sprite(iid, sprite_id)
                .then_some(Thing::Item(iid));
        }
        None
    }

    /// 772 `Tile::getBottomVisibleCreature` (`tile.cpp:295-314`) — first visible creature
    /// on `pos`, iterating top-first (reverse), skipping invisible + ghost-mode players.
    /// The 8.60 client keeps the newest creature last and drags the last one (`0x4e0100`), so this
    /// is the one it means too.
    /// No sprite matching — matches TVP 772 `internalGetThing` STACKPOS_MOVE behavior.
    pub(crate) fn find_tile_bottom_visible_creature(
        &self,
        pos: Position,
        _viewer: CreatureId,
    ) -> Option<Thing> {
        let tile = self.map.get_tile(pos)?;
        let body = tile.body();
        for &creature_id in body.creatures().iter().rev() {
            let Some(c) = self.creatures.get(creature_id) else {
                continue;
            };
            // Skip invisible creatures and ghost-mode players (772 `tile.cpp:306-311`).
            if let CreatureKind::Player(p) = c
                && p.ghost_mode
            {
                continue;
            }
            return Some(Thing::Creature(creature_id));
        }
        None
    }

    /// 772 `GetObject` `getDisguise()` match for `CUseObject` (use path still uses sprite
    /// matching). Not used by the move/throw path — see `find_tile_bottom_visible_creature`.
    #[allow(dead_code)]
    pub(crate) fn find_tile_creature_by_client_sprite(
        &self,
        pos: Position,
        sprite_id: u16,
    ) -> Option<Thing> {
        let tile = self.map.get_tile(pos)?;
        let body = tile.body();
        for &creature_id in body.creatures().iter().rev() {
            let Some(c) = self.creatures.get(creature_id) else {
                continue;
            };
            if c.base().outfit.look_type as u16 == sprite_id {
                return Some(Thing::Creature(creature_id));
            }
        }
        None
    }

    /// C++ `Game::internalGetThing` with `STACKPOS_LOOK` — `game.cpp` ~223–224.
    /// Client `stack_pos` is ignored for map tiles (uses `getTopVisibleThing`).
    pub fn internal_get_thing_look(
        &self,
        cid: CreatureId,
        pos: Position,
        _stack_pos: u8,
    ) -> Option<LookTarget> {
        if pos.x != 0xFFFF {
            let tile = self.map.get_tile(pos)?;
            return self.top_visible_look_target_on_tile(tile, cid);
        }
        if pos.y & 0x40 != 0 {
            let client_cid = (pos.y & 0x0F) as u8;
            if let Some(iid) = self.browsed_item(cid, client_cid, pos.z) {
                return Some(LookTarget::Item(iid));
            }
            let slot = self
                .container_registry
                .place_of_window_slot(cid, client_cid, pos.z);
            let container_id = self
                .container_registry
                .get_container_by_cid(cid, client_cid)?;
            let c = self.container_registry.get(container_id)?;
            let iid = c.get_item(slot)?;
            return Some(LookTarget::Item(iid));
        }
        let slot = pos.y as u8;
        let iid = self.get_player_inventory_item(cid, slot)?;
        Some(LookTarget::Item(iid))
    }

    /// C++ `Tile::getTopVisibleThing` — `tile.cpp` ~322–347.
    pub(crate) fn top_visible_look_target_on_tile(
        &self,
        tile: &crate::tile::Tile,
        viewer: CreatureId,
    ) -> Option<LookTarget> {
        tile.top_visible_look_target(
            // 7.72 `GetTopObject` takes any creature: an invisible monster keeps its place on
            // the client's square and can be looked at.
            |cid| {
                self.can_see_creature(viewer, cid)
                    || (self.creatures.monster(cid).is_some()
                        && self.viewer_has_creature_on_client(viewer, cid))
            },
            |iid| self.item_is_opaque_for_look(iid),
        )
    }

    /// First non-`lookThrough` item in the look stack walk.
    pub(crate) fn item_is_opaque_for_look(&self, item_id: ItemId) -> bool {
        let Some(item) = self.items.get(item_id) else {
            return true;
        };
        !self
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(|t| t.look_through())
    }

    /// 772 `Move` (`operate.cc:1311-1319`) — a failed `Merge` falls through to a separate
    /// stack; only `DESTROYED` (source/dest missing) is left for the caller to hit later.
    /// Returns `Some(target)` only when the merge is legal.
    pub(crate) fn tile_merge_target(
        &self,
        item_id: ItemId,
        pos: Position,
        count: u16,
    ) -> Option<ItemId> {
        // `GetTopObject(x, y, z, true)`: something unmoveable on top, such as a fire field,
        // keeps the stack below it apart.
        let target = self
            .map
            .get_tile(pos)?
            .body()
            .down_items()
            .iter()
            .copied()
            .find(|&iid| {
                self.items
                    .get(iid)
                    .and_then(|i| self.items_db.items.get(&i.item_type))
                    .is_some_and(|t| !t.is_cip_priority_bottom() && !t.always_on_top())
            })?;
        self.merge_check(item_id, target, count)
            .ok()
            .map(|_| target)
    }

    /// Query if a tile can accept an item.
    // C++ ref: src/tile.cpp:629-702 Tile::queryAdd for items
    pub(crate) fn query_add_item_to_tile(
        &self,
        pos: Position,
        item_id: ItemId,
        flags: CylinderFlags,
    ) -> Result<(), ReturnValue> {
        let Some(tile) = self.map.get_tile(pos) else {
            return Err(ReturnValue::NotPossible);
        };
        // Max items check
        if tile.total_item_count() >= 0xFFFF {
            return Err(ReturnValue::NotPossible);
        }
        if flags.contains(CylinderFlags::NO_LIMIT) {
            return Ok(());
        }
        // C++ ref: `operate.cc:451` `IsMapBlocked` — BANK/UNPASS/UNLAY/HANG hooks;
        // `CheckMapDestination` / `CheckMapPlace` throw `NOROOM` (`operate.cc:486`, `:601`).
        if self.is_map_blocked(pos, item_id) {
            return Err(ReturnValue::NotEnoughRoom);
        }
        let Some(item) = self.items.get(item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        let it = self.items_db.items.get(&item.item_type);
        // Blocking item can't be placed where non-ghost creatures are
        let is_blocking = it.is_some_and(|t| t.block_solid());
        if is_blocking && !flags.contains(CylinderFlags::IGNORE_BLOCK_CREATURE) {
            let body = tile.body();
            if !body.creatures().is_empty() {
                return Err(ReturnValue::NotEnoughRoom);
            }
        }
        Ok(())
    }

    /// 772 `IsMapBlocked` — destination tile validity for thrown/placed items (`operate.cc:451`).
    /// Returns `true` when the tile cannot accept `item_id`.
    pub(crate) fn is_map_blocked(&self, pos: Position, item_id: ItemId) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return true;
        };
        let body = tile.body();
        let Some(item) = self.items.get(item_id) else {
            return true;
        };
        let Some(it) = self.items_db.items.get(&item.item_type) else {
            return true;
        };

        let is_unpass = it.block_solid();
        let is_hang = it.is_hangable();
        let has_bank = body.ground.is_some();
        let has_hook =
            (body.flags & (crate::tile::flags::HOOKEAST | crate::tile::flags::HOOKSOUTH)) != 0;

        let mut has_unpass = false;
        let mut has_unlay = false;
        let mut has_hang = false;

        // Ground contributes to the coordinate flags as well.
        if let Some(ground_id) = body.ground
            && let Some(t) = self.items_db.items.get(&ground_id)
        {
            if t.block_solid() {
                has_unpass = true;
            }
            if t.is_unlay() {
                has_unlay = true;
            }
            if t.is_hangable() {
                has_hang = true;
            }
        }

        for &iid in body.top_items().iter().chain(body.down_items().iter()) {
            if let Some(i) = self.items.get(iid)
                && let Some(t) = self.items_db.items.get(&i.item_type)
            {
                if t.block_solid() {
                    has_unpass = true;
                }
                if t.is_unlay() {
                    has_unlay = true;
                }
                if t.is_hangable() {
                    has_hang = true;
                }
            }
        }

        if has_bank && !has_unpass {
            return false;
        }
        if !is_unpass {
            if has_bank && !has_unlay {
                return false;
            }
            if is_hang && has_hook && !has_hang {
                return false;
            }
        }
        true
    }

    /// 772 `ObjectInRange` — `posz == ObjZ && |dx| <= Range && |dy| <= Range`
    /// (`info.cc:247-249`). Inventory/container sources are always "in range".
    pub(crate) fn object_in_range(&self, actor: CreatureId, pos: Position, range: u32) -> bool {
        if pos.x == 0xFFFF {
            return true;
        }
        let Some(k) = self.creatures.get(actor) else {
            return false;
        };
        let pp = k.position();
        if pp.z != pos.z {
            return false;
        }
        let dx = (i32::from(pp.x) - i32::from(pos.x)).unsigned_abs();
        let dy = (i32::from(pp.y) - i32::from(pos.y)).unsigned_abs();
        dx <= range && dy <= range
    }

    /// 772 `ObjectAccessible` (`info.cc:252-300`).
    ///
    /// Inventory/container sources (`pos.x == 0xFFFF`) skip the map range (owner already
    /// resolved). `HANG` items on a `HOOKSOUTH`/`HOOKEAST` tile require the actor on the
    /// interior side (south of south-hooks, east of east-hooks) then [`Self::object_in_range`].
    /// Used by Use (`operate.cc:2495`) and Turn (`operate.cc:2568`), not only move/throw.
    pub(crate) fn object_accessible(
        &self,
        actor: CreatureId,
        pos: Position,
        item_id: ItemId,
        range: u32,
    ) -> bool {
        if pos.x == 0xFFFF {
            return true;
        }
        let hangable = self
            .items
            .get(item_id)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            .is_some_and(|t| t.is_hangable());
        if hangable && let Some(tile) = self.map.get_tile(pos) {
            let flags = tile.body().flags;
            if (flags & (crate::tile::flags::HOOKEAST | crate::tile::flags::HOOKSOUTH)) != 0 {
                let Some(actor_pos) = self.creatures.get(actor).map(|k| k.position()) else {
                    return false;
                };
                if !self.is_hang_hook_accessible(pos, actor_pos, flags) {
                    return false;
                }
            }
        }
        self.object_in_range(actor, pos, range)
    }

    /// 772 `INVENTORY_ANY` resolution (`cract.cc:501-547`).
    /// Scans equipment slots first, then nested containers, and returns the first
    /// cylinder that can accept `count` items. `count == 0` is treated as `1`.
    pub(crate) fn resolve_inventory_any(
        &mut self,
        cid: CreatureId,
        item_id: ItemId,
        count: u32,
        flags: CylinderFlags,
    ) -> Result<Cylinder, ReturnValue> {
        let Some((item_type, amount)) = self.items.get(item_id).map(|i| (i.item_type, i.count))
        else {
            return Err(ReturnValue::NotPossible);
        };
        // The search asks for the whole object, also when only a part of a stack moves
        // (`CheckInventoryDestination` with `Split` false).
        let count = count.max(1).max(u32::from(amount));
        let stackable = self
            .items_db
            .items
            .get(&item_type)
            .is_some_and(|it| it.stackable());

        // Pass 1 (`cract.cc:501-522`): every body slot that accepts the object is taken in
        // turn; the first one that is not a hand or the ammo slot ends the search. So a hand
        // or ammo object lands in the LAST free one of right hand, left hand and ammo. An
        // occupied slot has no room, also for more of a stack; only an object for both hands
        // may stay where it is (`CheckInventoryDestination`). Its weight comes later.
        let two_handed = self
            .items_db
            .items
            .get(&item_type)
            .is_some_and(|it| it.slot_position & crate::inventory::SLOTP_TWO_HAND != 0);
        let mut found = None;
        for slot in crate::inventory::PLAYER_INVENTORY_SLOT_FIRST
            ..=crate::inventory::PLAYER_INVENTORY_SLOT_LAST
        {
            let in_hand = slot == crate::inventory::InventorySlot::Right as u8
                || slot == crate::inventory::InventorySlot::Left as u8;
            match self.get_player_inventory_item(cid, slot) {
                Some(there) if two_handed && in_hand && there == item_id => {
                    found = Some(slot);
                    continue;
                }
                Some(_) => continue,
                None => {}
            }
            if matches!(
                self.player_query_add(cid, slot, item_id, count, flags),
                Err(rv) if !matches!(
                    rv,
                    ReturnValue::NotEnoughCapacity | ReturnValue::NeedExchange
                )
            ) {
                continue;
            }
            found = Some(slot);
            if ![
                crate::inventory::InventorySlot::Right as u8,
                crate::inventory::InventorySlot::Left as u8,
                crate::inventory::InventorySlot::Ammo as u8,
            ]
            .contains(&slot)
            {
                break;
            }
        }
        if let Some(slot) = found {
            return Ok(Cylinder::Inventory {
                player_id: cid,
                slot,
            });
        }

        // Pass 2 (`cract.cc:524-540`): the containers worn in the body slots themselves (not
        // the containers inside them); the last one that accepts the object wins.
        let mut found = None;
        for slot in crate::inventory::PLAYER_INVENTORY_SLOT_FIRST
            ..=crate::inventory::PLAYER_INVENTORY_SLOT_LAST
        {
            let Some(container_id) = self.get_player_inventory_item(cid, slot) else {
                continue;
            };
            let is_container = self
                .items
                .get(container_id)
                .is_some_and(|i| self.items_db.is_container(i.item_type));
            // `IsHeldByContainer(Con, Obj)`: not into itself.
            if container_id == item_id || !is_container {
                continue;
            }
            self.hydrate_container_if_needed(container_id);
            // 8.60 auto-stacking: a stack of its kind with room takes it, even in a full bag.
            let partial = (stackable && self.mechanics.profile.container_autostack_any_slot)
                .then(|| {
                    let items = &self.container_registry.get(container_id)?.items;
                    items.iter().position(|&child| {
                        child != item_id
                            && self.items_stack_mergeable(item_id, child)
                            && self.items.get(child).is_some_and(|c| c.count < 100)
                    })
                })
                .flatten();
            let index = match partial {
                Some(index) => index as i32,
                None if self
                    .container_registry
                    .get(container_id)
                    .is_some_and(|c| !c.is_full())
                    || self.container_is_chest(container_id) =>
                {
                    crate::cylinder::INDEX_WHEREEVER
                }
                None => continue,
            };
            found = Some(Cylinder::Container {
                item_id: container_id,
                index,
            });
        }
        found.ok_or(ReturnValue::NotEnoughRoom)
    }

    /// Validate that an item exists in the specified cylinder.
    pub(crate) fn validate_item_in_cylinder(
        &self,
        cylinder: &Cylinder,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        match cylinder {
            Cylinder::Tile { pos } => {
                let tile = self.map.get_tile(*pos).ok_or(ReturnValue::NotPossible)?;
                if !tile.has_item(item_id) {
                    return Err(ReturnValue::NotPossible);
                }
                Ok(())
            }
            Cylinder::Container {
                item_id: container_id,
                ..
            } => {
                let c = self
                    .container_registry
                    .get(*container_id)
                    .ok_or(ReturnValue::NotPossible)?;
                if !c.contains(item_id) {
                    return Err(ReturnValue::NotPossible);
                }
                Ok(())
            }
            Cylinder::Inventory { player_id, slot } => {
                self.validate_inventory_item(*player_id, *slot, item_id)
            }
        }
    }

    /// Add an item to a tile, handling stackable merge.
    /// Returns the ItemId that ended up on the tile (may differ if merged into existing stack).
    // C++ ref: src/game.cpp:1287 Game::internalAddItem (tile path)
    pub fn internal_add_item_to_tile(
        &mut self,
        pos: Position,
        item_id: ItemId,
        flags: CylinderFlags,
    ) -> Result<ItemId, ReturnValue> {
        let (pos, extra) = self.floor_change_chain_item(pos);
        let flags = if extra & crate::walk::FLAG_NOLIMIT != 0 {
            flags.union(CylinderFlags::NO_LIMIT)
        } else {
            flags
        };
        self.snapshot_refresh_tile(pos);
        self.note_live_tile(pos);
        let is_stackable;
        let item_type;
        let item_count;
        {
            let item = self.items.get(item_id).ok_or(ReturnValue::NotPossible)?;
            item_type = item.item_type;
            item_count = item.count;
            is_stackable = self
                .items_db
                .items
                .get(&item.item_type)
                .is_some_and(|t| t.stackable());
        }

        // Try stackable merge with the top object only (T22). 772 `Move` calls
        // `GetTopObject(Con, true)` before `Merge`; `Merge` throws `TOOMANYPARTS`,
        // `NOMATCH`, or `NOTCUMULABLE` when the merge is impossible.
        // 772 only auto-merges when `OldCon != Con` (T23), signaled by IGNORE_AUTO_STACK.
        if is_stackable
            && !flags.contains(CylinderFlags::IGNORE_AUTO_STACK)
            && !flags.contains(CylinderFlags::NO_MERGE)
            && let Some(target_id) = self.tile_merge_target(item_id, pos, item_count)
        {
            if let Some(target) = self.items.get_mut(target_id) {
                target.count = target.count.saturating_add(item_count);
            }
            // Get stack pos for update packet
            let (tvp_stack, cip_stack) = self.item_stack_pos_pair(pos, target_id);
            self.broadcast_tile_item_update(pos, target_id, tvp_stack, cip_stack);

            // Fully merged — remove the source item from SlotMap
            self.cancel_item_decay(item_id);
            self.items.remove(item_id);
            self.start_decay(target_id);
            crate::lua::scope::fire_item_move_events(self, target_id, pos, true);
            if !flags.contains(CylinderFlags::DEFER_COLLISION) {
                self.item_collision_772(target_id);
            }
            return Ok(target_id);
        }

        // Add item to tile. Always-on-top items (splashes/pools, ladders, signs, borders) live in
        // the top-item group, which the client renders BEFORE creatures — C++ `Tile::addThing`
        // (`tile.cpp:1455`). Routing them into down_items (after creatures) shifts every creature's
        // client stackpos by one, desyncing subsequent creature moves (e.g. a blood splash under a
        // player froze their movement).
        //
        // Top items are inserted sorted by `alwaysOnTopOrder` (ascending), matching C++
        // `Tile::addThing` (`tile.cpp:898-906`): the new item is inserted before the first existing
        // top item with `alwaysOnTopOrder >= new`. The 772 client's `0x6A` (add tile item) omits
        // stackpos, so the client places the item by `.dat` `alwaysOnTopOrder` — if our server
        // vector order doesn't match, `0x6C` remove hits the wrong client stackpos (e.g. a splash
        // and ladder both order 2: server appends splash after ladder, client inserts splash
        // before ladder → remove at server stackpos deletes the ladder on the client).
        let item_type_info = self.items_db.items.get(&item_type);
        let is_ground = item_type_info.is_some_and(|t| t.is_ground_tile());
        let is_magic_field = item_type_info.is_some_and(|t| t.is_magic_field());
        let is_splash = item_type_info.is_some_and(|t| t.is_splash());

        // TFS `Tile::addThing` magic-field replace (`tile.cpp:917-938`) / 772 `CreateField`.
        if is_magic_field {
            self.remove_replaceable_magic_fields_on_tile(pos);
        }

        // TFS `Tile::addThing` ground arm (`tile.cpp` ~852–867): `isGroundTile` before
        // always-on-top / down stack. Empty bank → setGround; occupied → replace.
        if is_ground {
            return self.add_ground_item_to_tile(pos, item_id, item_type);
        }

        // 772 `CreatePool` (`operate.cc:2585-2619`): delete any existing `LIQUIDPOOL`
        // on the tile, then create — hit splatter (768-770) is replaced by the death
        // pool (~TCreature `:216-226`) on the same tile.
        if is_splash {
            self.remove_existing_liquid_pools_on_tile(pos);
        }

        self.stack_item_on_tile(pos, item_id, item_type)?;
        if let Some(it) = self.items_db.items.get(&item_type)
            && let Some(tile) = self.map.get_tile_mut(pos)
        {
            crate::map::apply_item_tile_flags(tile.body_mut(), it, &self.items_db);
        }

        if let Some(item) = self.items.get_mut(item_id) {
            item.parent = Some(crate::cylinder::Cylinder::Tile { pos });
        }

        self.note_rope_spot_landing(pos, item_id);

        // Stackpos of the item as it now sits on the tile — TVP vs Cip map-container order.
        let (tvp_stack, cip_stack) = self.item_stack_pos_pair(pos, item_id);

        // Broadcast add
        self.broadcast_tile_item_add(pos, item_id, tvp_stack, cip_stack);

        // 772 `Create` enters the object's expiry in the cron table before any collision
        // runs, so a fresh field's `CronInfo` is its full time (`moveuse.cc:1119-1124`).
        self.start_decay(item_id);
        // TFS `AddItemField` / `onStepInField` — fields under standing creatures deal DoT.
        // (Lua `onStepInField` is a C++ native; movements.xml cannot register it as a Lua global.)
        if is_magic_field {
            self.apply_magic_field_to_tile_creatures(pos, item_id);
        }
        crate::lua::scope::fire_item_move_events(self, item_id, pos, true);
        self.apply_tile_item_specials(pos, item_id);
        // 772 `Create`: `MovementEvent` then `CollisionEvent(Obj, Con)` (`operate.cc:1217-1218`).
        // A `Move` runs both at its very end, after `NotifyCreature` (`operate.cc:1448-1455`).
        if !flags.contains(CylinderFlags::DEFER_COLLISION) {
            self.fire_movement_event(item_id);
            self.item_collision_772(item_id);
        }
        Ok(item_id)
    }

    /// Put an item into the list of the field its type belongs to: always-on-top items sorted by
    /// their order, before the first with the same or a higher one, any other as the newest.
    fn stack_item_on_tile(
        &mut self,
        pos: Position,
        item_id: ItemId,
        item_type: ItemTypeId,
    ) -> Result<(), ReturnValue> {
        let order = |id: ItemTypeId| {
            let it = self.items_db.items.get(&id);
            it.map_or(0, |t| t.always_on_top_order)
        };
        let always_on_top =
            (self.items_db.items.get(&item_type)).is_some_and(|t| t.always_on_top());
        let new_order = order(item_type);
        let tile = self.map.get_tile_mut(pos).ok_or(ReturnValue::NotPossible)?;
        if always_on_top {
            // C++ `tile.cpp:901`: `if (itemType.alwaysOnTopOrder <= Item::items[(*it)->getID()].alwaysOnTopOrder)`.
            let top = tile.body().top_items();
            let insert_at = top
                .iter()
                .position(|&id| {
                    new_order <= self.items.get(id).map_or(0, |other| order(other.item_type))
                })
                .unwrap_or(top.len());
            tile.add_top_item_at(item_id, insert_at);
        } else {
            tile.add_item(item_id);
        }
        Ok(())
    }

    /// The item changed its type between always on top and ordinary, as a door does on 8.0 when
    /// it opens. The client is told that it is gone and then that it is there, and sorts it as
    /// its new type; `old_stack` is where it lay before the change.
    pub(crate) fn restack_changed_item(
        &mut self,
        pos: Position,
        item_id: ItemId,
        old_stack: (u8, u8),
    ) {
        let Some(item_type) = self.items.get(item_id).map(|item| item.item_type) else {
            return;
        };
        self.broadcast_tile_item_remove(pos, old_stack.0, old_stack.1);
        if let Some(tile) = self.map.get_tile_mut(pos) {
            tile.remove_item_by_id(item_id);
        }
        self.stack_item_on_tile(pos, item_id, item_type)
            .log_refused();
        let (tvp_stack, cip_stack) = self.item_stack_pos_pair(pos, item_id);
        self.broadcast_tile_item_add(pos, item_id, tvp_stack, cip_stack);
    }

    /// Remove splash/pool items before `CreatePool` — 772 deletes every existing
    /// bottom `LIQUIDPOOL` regardless of decay chain (`operate.cc:2585-2619`).
    fn remove_existing_liquid_pools_on_tile(&mut self, pos: Position) {
        let existing: Vec<ItemId> = self.map.get_tile(pos).map_or_default(|t| {
            let b = t.body();
            b.top_items()
                .iter()
                .chain(b.down_items().iter())
                .copied()
                .filter(|&iid| {
                    self.items
                        .get(iid)
                        .and_then(|it| self.items_db.items.get(&it.item_type))
                        .is_some_and(|ty| ty.is_splash())
                })
                .collect()
        });
        for iid in existing {
            self.internal_remove_item_from_tile(pos, iid, u16::MAX)
                .log_refused();
        }
    }

    fn add_ground_item_to_tile(
        &mut self,
        pos: Position,
        item_id: ItemId,
        item_type: ItemTypeId,
    ) -> Result<ItemId, ReturnValue> {
        let old_ground = self
            .map
            .get_tile(pos)
            .and_then(|t| t.body().ground_item)
            .filter(|&old_id| old_id != item_id);

        if let Some(old_id) = old_ground {
            let old_type = self.items.get(old_id).map(|i| i.item_type);
            if let Some(old_type) = old_type
                && let Some(old_it) = self.items_db.items.get(&old_type).cloned()
                && let Some(tile) = self.map.get_tile(pos)
            {
                let rem = crate::map::tile_remaining_props(
                    tile.body(),
                    &self.items,
                    &self.items_db,
                    old_id,
                );
                if let Some(tile) = self.map.get_tile_mut(pos) {
                    crate::map::reset_item_tile_flags(
                        tile.body_mut(),
                        &old_it,
                        &rem,
                        &self.items_db,
                    );
                }
            }
        }

        {
            let tile = self.map.get_tile_mut(pos).ok_or(ReturnValue::NotPossible)?;
            tile.set_ground(item_id, item_type);
            if let Some(it) = self.items_db.items.get(&item_type) {
                crate::map::apply_item_tile_flags(tile.body_mut(), it, &self.items_db);
            }
        }

        if let Some(item) = self.items.get_mut(item_id) {
            item.parent = Some(crate::cylinder::Cylinder::Tile { pos });
        }

        let (tvp_stack, cip_stack) = self.item_stack_pos_pair(pos, item_id);
        if old_ground.is_some() {
            self.broadcast_tile_item_update(pos, item_id, tvp_stack, cip_stack);
        } else {
            self.broadcast_tile_item_add(pos, item_id, tvp_stack, cip_stack);
        }

        if let Some(old_id) = old_ground {
            if let Some(item) = self.items.get_mut(old_id) {
                item.parent = None;
            }
            self.cancel_item_decay(old_id);
            self.items.remove(old_id);
        }

        crate::lua::scope::fire_item_move_events(self, item_id, pos, true);
        self.start_decay(item_id);
        self.apply_tile_item_specials(pos, item_id);
        Ok(item_id)
    }

    /// Detach `item_id` from the tile without destroying the SlotMap entry (cylinder moves).
    ///
    /// Resets tile flags while the item is still on the tile — TFS `Tile::removeThing` →
    /// `resetTileFlags` (`tile.cpp:1537-1596`). Call sites that previously used only
    /// `remove_item_by_id` left stale `BLOCKSOLID` / path flags (e.g. after moving a table).
    pub(crate) fn detach_item_from_tile(
        &mut self,
        pos: Position,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        self.snapshot_refresh_tile(pos);
        self.note_live_tile(pos);
        let item_type = self
            .items
            .get(item_id)
            .map(|i| i.item_type)
            .ok_or(ReturnValue::NotPossible)?;
        let (tvp_stack, cip_stack) = self.item_stack_pos_pair(pos, item_id);
        if let Some(old_it) = self.items_db.items.get(&item_type).cloned()
            && let Some(tile) = self.map.get_tile(pos)
        {
            let rem =
                crate::map::tile_remaining_props(tile.body(), &self.items, &self.items_db, item_id);
            if let Some(tile) = self.map.get_tile_mut(pos) {
                crate::map::reset_item_tile_flags(tile.body_mut(), &old_it, &rem, &self.items_db);
            }
        }
        let tile = self.map.get_tile_mut(pos).ok_or(ReturnValue::NotPossible)?;
        if tile.remove_item_by_id(item_id).is_none() {
            return Err(ReturnValue::NotPossible);
        }
        self.broadcast_tile_item_remove(pos, tvp_stack, cip_stack);
        if let Some(item) = self.items.get_mut(item_id) {
            item.parent = None;
        }
        crate::lua::scope::fire_item_move_events(self, item_id, pos, false);
        Ok(())
    }

    /// Remove an item (or count of a stackable) from a tile.
    // C++ ref: src/game.cpp:1376 Game::internalRemoveItem
    pub fn internal_remove_item_from_tile(
        &mut self,
        pos: Position,
        item_id: ItemId,
        count: u16,
    ) -> Result<(), ReturnValue> {
        self.snapshot_refresh_tile(pos);
        self.note_live_tile(pos);
        let item = self.items.get(item_id).ok_or(ReturnValue::NotPossible)?;
        let is_stackable = self
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(|t| t.stackable());
        let item_count = item.count;

        if is_stackable && count < item_count {
            // Partial removal — just reduce count and send update
            if let Some(item) = self.items.get_mut(item_id) {
                item.count -= count;
            }
            let (tvp_stack, cip_stack) = self.item_stack_pos_pair(pos, item_id);
            self.broadcast_tile_item_update(pos, item_id, tvp_stack, cip_stack);
            crate::lua::scope::fire_item_move_events(self, item_id, pos, false);
        } else {
            // 7.72 `Delete` of a whole object: `NotifyTrades(Obj)` before it is announced.
            self.notify_trades(item_id);
            self.detach_item_from_tile(pos, item_id)?;
            // 772 `Delete` closes windows and deletes the contents (`operate.cc:1685`).
            self.delete_item_tree(item_id);
        }
        Ok(())
    }
}

#[cfg(test)]
mod detach_tile_flag_tests {
    use super::*;
    use crate::cylinder::{Cylinder, CylinderFlags};
    use crate::item::Item;
    use crate::test_support::minimal_world;
    use crate::tile::{Tile, flags};
    use tfs_rust_common::Position;
    use tfs_rust_content::otb::ItemType;

    fn register_type(world: &mut GameWorld, item_type_id: ItemTypeId, mut it: ItemType) {
        it.id = item_type_id.get();
        it.server_id = item_type_id.get();
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(item_type_id, it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }

    /// Tile→Tile move must clear source `BLOCKSOLID` (tables / furniture).
    /// Regression: move used `remove_item_by_id` without `resetTileFlags`.
    #[test]
    fn tile_to_tile_move_clears_source_blocksolid() {
        let mut world = minimal_world();
        const TABLE: ItemTypeId = ItemTypeId(9201);
        let mut table = ItemType::default();
        table.block_solid_override = Some(true);
        table.moveable_override = Some(true);
        register_type(&mut world, TABLE, table);

        let from = Position::new(60, 60, 7);
        let to = Position::new(61, 60, 7);
        for pos in [from, to] {
            world.map.insert_tile(pos, Tile::empty_normal());
            if let Some(tile) = world.map.get_tile_mut(pos) {
                tile.body_mut().ground = Some(ItemTypeId(100));
            }
        }

        let iid = world.items.insert(Item::new_single(TABLE));
        world
            .internal_add_item_to_tile(from, iid, CylinderFlags::NO_LIMIT)
            .expect("place table");
        assert_ne!(
            world.map.get_tile(from).unwrap().body().flags & flags::BLOCKSOLID,
            0,
            "table sets BLOCKSOLID on source"
        );

        world
            .internal_move_item(
                None,
                Cylinder::Tile { pos: from },
                Cylinder::Tile { pos: to },
                iid,
                1,
                CylinderFlags::NO_LIMIT,
                None,
            )
            .expect("move table");

        assert_eq!(
            world.map.get_tile(from).unwrap().body().flags & flags::BLOCKSOLID,
            0,
            "source tile must be walkable after table leaves"
        );
        assert_ne!(
            world.map.get_tile(to).unwrap().body().flags & flags::BLOCKSOLID,
            0,
            "dest tile must take BLOCKSOLID from the table"
        );
        assert!(
            world
                .map
                .get_tile(from)
                .unwrap()
                .body()
                .down_items()
                .is_empty(),
            "table gone from source"
        );
    }
}

/// M2: tile AddItem/RemoveItem fires `EventDispatcher::on_item_move` after the
/// cylinder change, with no actor, sibling snapshot (aid 3052), mutation scope.
/// Lua `executeAddRemItem` signature is covered in `tfs-rust-lua` `move_events`.
#[cfg(test)]
mod item_move_event_tests {
    use super::*;
    use crate::cylinder::{Cylinder, CylinderFlags};
    use crate::event_dispatcher::{EventDispatcher, TileMoveEventItem};
    use crate::ids::ItemId;
    use crate::item::Item;
    use crate::test_support::minimal_world;
    use crate::tile::Tile;
    use std::sync::{Arc, Mutex};
    use tfs_rust_common::Position;
    use tfs_rust_content::otb::ItemType;

    const TILE_AID_TYPE: ItemTypeId = ItemTypeId(9202);
    const DROP_TYPE: ItemTypeId = ItemTypeId(2148);
    const BRIDGE_AID: u16 = 3052;

    #[derive(Clone, Debug)]
    struct ItemMoveCall {
        item: ItemId,
        item_type: ItemTypeId,
        action_id: u16,
        pos: Position,
        is_add: bool,
        tile_items: Vec<TileMoveEventItem>,
        script_scope_active: bool,
    }

    #[derive(Default)]
    struct ItemMoveRecorder {
        calls: Mutex<Vec<ItemMoveCall>>,
    }

    struct ItemMoveRecorderProxy(Arc<ItemMoveRecorder>);

    impl EventDispatcher for ItemMoveRecorderProxy {
        fn on_item_move(
            &self,
            item: ItemId,
            item_type: ItemTypeId,
            action_id: u16,
            _unique_id: u16,
            pos: Position,
            is_add: bool,
            tile_items: &[TileMoveEventItem],
        ) {
            let script_scope_active = tfs_rust_lua::context::current_ctx(|_| true).unwrap_or(false);
            self.0.calls.lock().expect("lock").push(ItemMoveCall {
                item,
                item_type,
                action_id,
                pos,
                is_add,
                tile_items: tile_items.to_vec(),
                script_scope_active,
            });
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    fn register_type(world: &mut GameWorld, item_type_id: ItemTypeId, mut it: ItemType) {
        it.id = item_type_id.get();
        it.server_id = item_type_id.get();
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(item_type_id, it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }

    fn insert_walkable(world: &mut GameWorld, pos: Position) {
        world.map.insert_tile(pos, Tile::empty_normal());
        if let Some(tile) = world.map.get_tile_mut(pos) {
            tile.body_mut().ground = Some(ItemTypeId(100));
        }
    }

    fn place_aid_sibling(world: &mut GameWorld, pos: Position) -> ItemId {
        register_type(
            world,
            TILE_AID_TYPE,
            ItemType {
                moveable_override: Some(true),
                ..Default::default()
            },
        );
        let mut tile_item = Item::new_single(TILE_AID_TYPE);
        tile_item.set_action_id(BRIDGE_AID);
        let sibling = world.items.insert(tile_item);
        world
            .internal_add_item_to_tile(pos, sibling, CylinderFlags::NO_LIMIT)
            .expect("place aid-3052 tile item");
        sibling
    }

    fn install_recorder(world: &mut GameWorld) -> Arc<ItemMoveRecorder> {
        let recorder = Arc::new(ItemMoveRecorder::default());
        world.events = std::rc::Rc::new(ItemMoveRecorderProxy(recorder.clone()));
        recorder
    }

    fn assert_add_snapshot(call: &ItemMoveCall, dropped: ItemId, sibling: ItemId, dest: Position) {
        assert!(call.is_add, "drop/move onto tile is AddItem");
        assert_eq!(call.item, dropped);
        assert_eq!(call.item_type, DROP_TYPE);
        assert_eq!(call.action_id, 0, "moved gold has no action_id");
        assert_eq!(call.pos, dest);
        assert!(
            call.script_scope_active,
            "on_item_move must run inside mutation + ScriptContext scope"
        );
        assert!(
            call.tile_items
                .iter()
                .any(|t| t.item_id == sibling && t.action_id == BRIDGE_AID),
            "tile_items must contain the aid-3052 sibling; got {:?}",
            call.tile_items
        );
        // Snapshot is the full tile after add — moved item is present as itself
        // (`call.item == dropped` above). Lua `dispatch_item_move` skips
        // `sibling.item_id == moved` when firing ITEMTILE.
        assert!(
            call.tile_items.iter().any(|t| t.item_id == dropped),
            "moved item present in tile_items (equal to the moved id)"
        );
        assert_ne!(sibling, dropped);
    }

    /// Drop via `internal_add_item_to_tile` (no actor) onto an aid-3052 tile.
    #[test]
    fn add_item_to_aid_tile_fires_on_item_move() {
        let mut world = minimal_world();
        let dest = Position::new(60, 60, 7);
        insert_walkable(&mut world, dest);
        let sibling = place_aid_sibling(&mut world, dest);

        let recorder = install_recorder(&mut world);
        let dropped = world.items.insert(Item::new_single(DROP_TYPE));
        world
            .internal_add_item_to_tile(dest, dropped, CylinderFlags::NO_LIMIT)
            .expect("drop gold");

        let calls = recorder.calls.lock().expect("lock");
        assert_eq!(calls.len(), 1, "one AddItem fire; got {calls:?}");
        assert_add_snapshot(&calls[0], dropped, sibling, dest);
    }

    /// Tile→tile `internal_move_item` with `actor = None` still fires AddItem
    /// (and RemoveItem on the source) after the cylinder change.
    #[test]
    fn move_item_onto_aid_tile_with_no_actor_fires_on_item_move() {
        let mut world = minimal_world();
        let from = Position::new(60, 60, 7);
        let dest = Position::new(61, 60, 7);
        insert_walkable(&mut world, from);
        insert_walkable(&mut world, dest);
        // RemoveItem fires when the source tile still has an action-id sibling.
        place_aid_sibling(&mut world, from);
        let sibling = place_aid_sibling(&mut world, dest);

        let dropped = world.items.insert(Item::new_single(DROP_TYPE));
        world
            .internal_add_item_to_tile(from, dropped, CylinderFlags::NO_LIMIT)
            .expect("place gold on source");

        let recorder = install_recorder(&mut world);
        world
            .internal_move_item(
                None,
                Cylinder::Tile { pos: from },
                Cylinder::Tile { pos: dest },
                dropped,
                1,
                CylinderFlags::NO_LIMIT,
                None,
            )
            .expect("move gold with no actor");

        let calls = recorder.calls.lock().expect("lock");
        assert!(
            calls
                .iter()
                .any(|c| !c.is_add && c.item == dropped && c.pos == from),
            "RemoveItem on source; got {calls:?}"
        );
        let add = calls
            .iter()
            .find(|c| c.is_add && c.item == dropped && c.pos == dest)
            .expect("AddItem on dest");
        assert_add_snapshot(add, dropped, sibling, dest);
        assert!(
            add.script_scope_active && calls.iter().any(|c| !c.is_add && c.script_scope_active),
            "both add and remove run under mutation/ScriptContext scope"
        );
    }
}
