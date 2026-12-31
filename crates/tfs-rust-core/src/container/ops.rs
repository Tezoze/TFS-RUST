//! Container `query*` / `addThing` / `removeThing` — TFS-style cylinder domain, idiomatic Rust.
//! Domain: `src/container.cpp` `Container::queryAdd`, `queryDestination`, `addThing`, `removeThing`.
//! 772 outcomes: `operate.cc:606` `CheckContainerDestination`, `:621` `CheckContainerPlace`,
//!              `:646` `CheckDepotSpace`, `:1275` `Move`, `:1449` `Merge`,
//!              `map.cc:2017` `PlaceObject`, `cract.cc:475` `TCreature::Move` destination resolution.

use crate::container::ui::ContainerContentChange;
use crate::container::{ContainerIterator, ContainerType};
use crate::cylinder::{
    Cylinder, CylinderFlags, INDEX_ADD_WHEREVER, INDEX_MOVE_UP, INDEX_WHEREEVER,
};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::player_inventory_query_add::PlayerDestResolution;
use crate::return_value::ReturnValue;
/// Result of `Container::queryDestination` (`container.cpp` ~369–428).
pub(crate) enum ContainerDestResolution {
    /// Keep adding to this container (`subCylinder == this` in C++).
    StayHere {
        index: i32,
        dest_stack_item: Option<ItemId>,
    },
    /// Follow nested container or parent (`subCylinder != this`).
    Redirect(Cylinder),
}

impl GameWorld {
    /// Walk `parent_container` to the topmost item in the chain (`Thing::getTopParent` — `thing.cpp`).
    pub(crate) fn top_container_item_id(&self, mut id: ItemId) -> ItemId {
        while let Some(p) = self
            .container_registry
            .get(id)
            .and_then(|c| c.parent_container)
        {
            id = p;
        }
        id
    }

    /// Return the player that ultimately carries `container_item_id`, if any.
    pub(crate) fn get_container_owner(&self, container_item_id: ItemId) -> Option<CreatureId> {
        let root = self.top_container_item_id(container_item_id);
        let parent = self.items.get(root)?.parent?;
        if let Cylinder::Inventory { player_id, .. } = parent {
            Some(player_id)
        } else {
            None
        }
    }

    /// Return the player that ultimately owns `item_id`, if any.
    /// 772 `GetObjectCreatureID(Obj)` — the actor's own items skip `CheckWeight`.
    pub(crate) fn item_owner(&self, item_id: ItemId) -> Option<CreatureId> {
        let item = self.items.get(item_id)?;
        match item.parent? {
            Cylinder::Inventory { player_id, .. } => Some(player_id),
            Cylinder::Container { item_id: cid, .. } => self.get_container_owner(cid),
            Cylinder::Tile { .. } => None,
        }
    }

    /// 772 `CHEST` flag — unlimited container capacity (`operate.cc:612`/`625`).
    pub(crate) fn container_is_chest(&self, container_item_id: ItemId) -> bool {
        self.items
            .get(container_item_id)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            .is_some_and(|t| t.is_chest())
    }

    /// TFS `Item::equals` for stacking — minimal: same type, fluid, charges (`item.cpp`).
    pub(crate) fn items_stack_mergeable(&self, a: ItemId, b: ItemId) -> bool {
        let Some(ia) = self.items.get(a) else {
            return false;
        };
        let Some(ib) = self.items.get(b) else {
            return false;
        };
        if ia.item_type != ib.item_type {
            return false;
        }
        let splash = self.items_db.is_splash_or_fluid_for_server(ia.item_type);
        !(splash && ia.fluid_type() != ib.fluid_type())
    }

    /// Recompute `total_weight` / `total_item_count` for one container instance.
    // C++ ref: derived from `getWeight` / `getItemHoldingCount` (`container.cpp`).
    pub(crate) fn refresh_container_derived(&mut self, container_item_id: ItemId) {
        let Some(c) = self.container_registry.get(container_item_id) else {
            return;
        };
        let tw: u32 = c
            .items
            .iter()
            .map(|&ch| self.item_recursive_weight_oz(ch))
            .sum();
        let th = ContainerIterator::new(&self.container_registry, container_item_id).count() as u32;
        if let Some(c) = self.container_registry.get_mut(container_item_id) {
            c.total_weight = tw;
            c.total_item_count = th;
        }
    }

    pub(crate) fn refresh_container_chain(&mut self, mut container_item_id: ItemId) {
        loop {
            self.refresh_container_derived(container_item_id);
            let Some(p) = self
                .container_registry
                .get(container_item_id)
                .and_then(|c| c.parent_container)
            else {
                break;
            };
            container_item_id = p;
        }
    }

    /// Subtree weight and holding count for one item — expiry batch deltas without full refresh.
    ///
    /// Outcomes: decompile `Empty` / `CronExpire` container trim (`operate.cc`).
    pub(crate) fn item_subtree_weight_and_holding_count(&self, item_id: ItemId) -> (u32, u32) {
        let weight = self.item_recursive_weight_oz(item_id);
        let holding = 1u32.saturating_add(
            ContainerIterator::new(&self.container_registry, item_id).count() as u32,
        );
        (weight, holding)
    }

    /// Subtract removed subtree stats up the parent container chain (expiry empty batch path).
    pub(crate) fn apply_container_remove_delta_chain(
        &mut self,
        mut container_item_id: ItemId,
        weight_delta: u32,
        count_delta: u32,
    ) {
        if weight_delta == 0 && count_delta == 0 {
            return;
        }
        loop {
            if let Some(c) = self.container_registry.get_mut(container_item_id) {
                c.total_weight = c.total_weight.saturating_sub(weight_delta);
                c.total_item_count = c.total_item_count.saturating_sub(count_delta);
            }
            let Some(p) = self
                .container_registry
                .get(container_item_id)
                .and_then(|c| c.parent_container)
            else {
                break;
            };
            container_item_id = p;
        }
    }

    /// Whether `player` carries `container_root` in equipment or nested bags.
    // C++ ref: implicit via `Cylinder` parent chain to `Player`.
    pub(crate) fn player_holds_container_tree(
        &self,
        player: CreatureId,
        container_root: ItemId,
    ) -> bool {
        let Some(p) = self.creatures.player(player) else {
            return false;
        };
        for slot_item in p
            .equipment_slots
            .iter()
            .chain([&p.store_inbox_root])
            .flatten()
        {
            if *slot_item == container_root {
                return true;
            }
            if let Some(c) = self.container_registry.get(*slot_item)
                && c.is_holding_item(&self.container_registry, container_root)
            {
                return true;
            }
        }
        false
    }

    /// Whether `bag` is in `outer`, at any depth. A bag in itself would make every walk through its
    /// contents endless, so this also asks the item where it is when the bag's record does not say.
    fn bag_is_inside(&self, bag: ItemId, outer: ItemId) -> bool {
        let holder = |id: ItemId| {
            let recorded = self.container_registry.get(id)?.parent_container;
            recorded.or_else(|| self.item_holder(id))
        };
        std::iter::successors(holder(bag), |&id| holder(id)).any(|id| id == outer)
    }

    /// The container that an item says it is in.
    pub(crate) fn item_holder(&self, id: ItemId) -> Option<ItemId> {
        let parent = self.items.get(id)?.parent.as_ref()?;
        parent.as_container()
    }

    /// TFS `Container::queryAdd` — `container.cpp` ~243–366.
    pub(crate) fn container_query_add(
        &mut self,
        container_item_id: ItemId,
        index: i32,
        item_id: ItemId,
        count: u32,
        flags: CylinderFlags,
        actor: Option<CreatureId>,
    ) -> Result<(), ReturnValue> {
        if flags.contains(CylinderFlags::CHILD_IS_OWNER) {
            return Ok(());
        }
        let Some(cont) = self.container_registry.get(container_item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        let chest = self.container_is_chest(container_item_id);
        // TFS 1098 `DepotLocker::queryAdd` blocks direct adds (`depotlocker.cpp:22-30`).
        // 772 allows placing items directly in the locker (`operate.cc` `CheckDepotSpace`
        // only checks the depot-wide item count, not container capacity).
        if cont.depot_locker_town_id.is_some()
            && !flags.contains(CylinderFlags::NO_LIMIT)
            && matches!(
                self.mechanics.profile.depot_locker_structure,
                crate::formulas::DepotLockerStructure::TfsMarketInbox
            )
        {
            return Err(ReturnValue::ContainerNotEnoughRoom);
        }
        if matches!(
            cont.container_type,
            ContainerType::Inbox | ContainerType::StoreInbox
        ) && !flags.contains(CylinderFlags::NO_LIMIT)
        {
            return Err(ReturnValue::ContainerNotEnoughRoom);
        }
        if !cont.unlocked {
            return Err(ReturnValue::NotPossible);
        }

        // 772 `CheckDepotSpace` only rejects moving **into** the depot (T26).
        let dest_top = self.top_container_item_id(container_item_id);
        let source_cid = self
            .items
            .get(item_id)
            .and_then(|i| i.parent.as_ref().copied())
            .and_then(|p| match p {
                Cylinder::Container { item_id: id, .. } => Some(id),
                Cylinder::Tile { .. } | Cylinder::Inventory { .. } => None,
            });
        let source_top = source_cid.map(|id| self.top_container_item_id(id));
        let same_depot = source_top == Some(dest_top);

        let Some(item) = self.items.get(item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        if container_item_id == item_id {
            return Err(ReturnValue::ThisIsImpossible);
        }

        if !same_depot && !flags.contains(CylinderFlags::NO_LIMIT) {
            // Any depth inside the depot counts, not just the chest or locker itself.
            let add_count = self.depot_add_count_for_item(item_id, count);
            self.check_depot_space(container_item_id, add_count, actor)?;
        }

        if item.is_store_item()
            && !matches!(
                cont.container_type,
                ContainerType::Depot | ContainerType::StoreInbox
            )
        {
            return Err(ReturnValue::ItemCannotBeMovedThere);
        }

        let cylinder = cont
            .parent_container
            .and_then(|pid| self.container_registry.get(pid));
        if self
            .items
            .get(container_item_id)
            .is_some_and(|ci| ci.is_store_item())
            && cylinder.is_some_and(|p| p.container_type == ContainerType::StoreInbox)
        {
            return if item.is_store_item() {
                Err(ReturnValue::ItemCannotBeMovedThere)
            } else {
                Err(ReturnValue::CannotMoveItemIsNotStoreItem)
            };
        }

        if self.bag_is_inside(container_item_id, item_id) {
            return Err(ReturnValue::ThisIsImpossible);
        }
        let mut cyl: Option<ItemId> = cont.parent_container;
        if !flags.contains(CylinderFlags::NO_LIMIT) {
            while let Some(pid) = cyl {
                if let Some(pc) = self.container_registry.get(pid)
                    && pc.container_type == ContainerType::Inbox
                {
                    return Err(ReturnValue::ContainerNotEnoughRoom);
                }
                cyl = self
                    .container_registry
                    .get(pid)
                    .and_then(|c| c.parent_container);
            }
            if index == INDEX_WHEREEVER && !chest && cont.size() >= cont.capacity as usize {
                return Err(ReturnValue::ContainerNotEnoughRoom);
            }
        }

        // No house check: 7.72 `Move` (`operate.c`) never asks `IsInvited`; the only
        // house gate is the walk (`TPlayer::MovePossible`, `crplayer.c:1931`).

        // 772 `CheckWeight(ConOwnerID, Obj, Count)` (`operate.cc:806` / `Move:1367-1369`):
        // the destination container's owner pays the weight, not the actor.
        if !flags.contains(CylinderFlags::NO_LIMIT)
            && let Some(owner) = self.get_container_owner(container_item_id)
            && !self.player_has_capacity(owner, item_id, count, flags)
        {
            return Err(ReturnValue::NotEnoughCapacity);
        }

        Ok(())
    }

    /// TFS `Container::queryRemove` — `container.cpp` ~331–365.
    pub(crate) fn container_query_remove(
        &self,
        container_item_id: ItemId,
        item_id: ItemId,
        count: u32,
        flags: CylinderFlags,
        _actor: Option<CreatureId>,
    ) -> Result<(), ReturnValue> {
        let Some(cont) = self.container_registry.get(container_item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        if !cont.contains(item_id) {
            return Err(ReturnValue::NotPossible);
        }
        let Some(item) = self.items.get(item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        let it = self.items_db.items.get(&item.item_type);
        if it.is_some_and(|t| t.stackable()) && (count == 0 || count > u32::from(item.count)) {
            return Err(ReturnValue::NotPossible);
        }
        if !it.is_some_and(|t| t.moveable()) && !flags.contains(CylinderFlags::IGNORE_NOT_MOVEABLE)
        {
            return Err(ReturnValue::NotMoveable);
        }
        Ok(())
    }

    /// TFS `Container::queryMaxCount` — `container.cpp` ~311–329.
    pub(crate) fn container_query_max_count(
        &mut self,
        container_item_id: ItemId,
        index: i32,
        item_id: ItemId,
        count: u32,
        flags: CylinderFlags,
    ) -> Result<u32, ReturnValue> {
        let Some(item) = self.items.get(item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        let it = self.items_db.items.get(&item.item_type);
        if flags.contains(CylinderFlags::NO_LIMIT) {
            return Ok(count.max(1));
        }
        let Some(cont) = self.container_registry.get(container_item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        if flags.contains(CylinderFlags::NO_LIMIT) || self.container_is_chest(container_item_id) {
            return Ok(count.max(1));
        }
        let free_slots = (cont.capacity as i32 - cont.size() as i32).max(0) as u32;
        let container_items: Vec<ItemId> = cont.items.clone();

        if it.is_some_and(|t| t.stackable()) {
            let mut n = 0u32;
            // 772 `CheckContainerPlace` only considers the targeted slot, not a whole-container scan.
            if index == INDEX_WHEREEVER && self.mechanics.profile.container_autostack_any_slot {
                for (slot_index, &container_item) in container_items.iter().enumerate() {
                    let slot_index = slot_index as i32;
                    if container_item != item_id
                        && self.items_stack_mergeable(item_id, container_item)
                        && self
                            .items
                            .get(container_item)
                            .is_some_and(|ci| ci.count < 100)
                        && self
                            .container_query_add(
                                container_item_id,
                                slot_index,
                                item_id,
                                count,
                                flags,
                                None,
                            )
                            .is_ok()
                    {
                        let room = 100u32.saturating_sub(u32::from(
                            self.items.get(container_item).map_or(0, |i| i.count),
                        ));
                        n = n.saturating_add(room);
                    }
                }
            } else if index >= 0 {
                let idx = index as usize;
                if let Some(dest_id) = container_items.get(idx).copied()
                    && self.items_stack_mergeable(item_id, dest_id)
                    && self.items.get(dest_id).is_some_and(|d| d.count < 100)
                    && self
                        .container_query_add(container_item_id, index, item_id, count, flags, None)
                        .is_ok()
                {
                    n = 100u32
                        .saturating_sub(u32::from(self.items.get(dest_id).map_or(0, |i| i.count)));
                }
            }
            let max_query = free_slots.saturating_mul(100).saturating_add(n);
            if max_query < count {
                return Err(ReturnValue::ContainerNotEnoughRoom);
            }
            Ok(max_query)
        } else {
            if free_slots == 0 {
                return Err(ReturnValue::ContainerNotEnoughRoom);
            }
            Ok(free_slots)
        }
    }

    /// TFS `Container::queryDestination` — `container.cpp` ~369–428.
    pub(crate) fn container_query_destination(
        &mut self,
        container_item_id: ItemId,
        index: &mut i32,
        item_id: ItemId,
        source_parent_container: Option<ItemId>,
        flags: CylinderFlags,
    ) -> Result<ContainerDestResolution, ReturnValue> {
        let Some(cont) = self.container_registry.get(container_item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        if !cont.unlocked {
            return Ok(ContainerDestResolution::StayHere {
                index: *index,
                dest_stack_item: None,
            });
        }

        if *index == INDEX_MOVE_UP {
            *index = INDEX_WHEREEVER;
            // 772 `TCreature::Move` with `DestZ == 254` sets `DestCon = DestCon.getContainer()`;
            // if NONE it throws `NOTACCESSIBLE` (`cract.cc:563-566`). For a bag in a body slot the
            // resolved parent cylinder is the inventory slot, so the item gets equipped.
            let parent_cyl = self.resolve_item_parent_cylinder(container_item_id);
            let Some(parent) = parent_cyl else {
                return Err(ReturnValue::NotPossible);
            };
            return Ok(ContainerDestResolution::Redirect(parent));
        }

        // What has pages can hold more than one page of its size.
        let places = if cont.pagination {
            cont.size().max(cont.capacity as usize)
        } else {
            cont.capacity as usize
        };
        if *index == INDEX_ADD_WHEREVER || *index >= places as i32 {
            *index = INDEX_WHEREEVER;
        }

        let Some(item) = self.items.get(item_id) else {
            return Err(ReturnValue::NotPossible);
        };

        let mut dest_from_index: Option<ItemId> = None;
        if *index != INDEX_WHEREEVER {
            let idx = *index as usize;
            if let Some(at_slot) = cont.get_item(idx) {
                if self.container_registry.get(at_slot).is_some() {
                    *index = INDEX_WHEREEVER;
                    return Ok(ContainerDestResolution::Redirect(Cylinder::Container {
                        item_id: at_slot,
                        index: INDEX_WHEREEVER,
                    }));
                }
                dest_from_index = Some(at_slot);
            }
        }

        let auto_stack = !flags.contains(CylinderFlags::IGNORE_AUTO_STACK);
        let stackable = self
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(|t| t.stackable());

        // C++ sets `*destItem` from `getItemByIndex(index)` before the `getParent() != this` autostack guard.
        if auto_stack
            && stackable
            && let Some(dest_id) = dest_from_index
            && dest_id != item_id
            && self.items_stack_mergeable(item_id, dest_id)
            && self.items.get(dest_id).is_some_and(|d| d.count < 100)
        {
            return Ok(ContainerDestResolution::StayHere {
                index: *index,
                dest_stack_item: Some(dest_id),
            });
        }

        // 772 only merges into the targeted slot; TFS 1.x may scan the whole container.
        if auto_stack
            && stackable
            && self.mechanics.profile.container_autostack_any_slot
            && source_parent_container != Some(container_item_id)
        {
            for (n, &list_item) in cont.items.iter().enumerate() {
                if list_item != item_id
                    && self.items_stack_mergeable(item_id, list_item)
                    && self.items.get(list_item).is_some_and(|d| d.count < 100)
                {
                    return Ok(ContainerDestResolution::StayHere {
                        index: n as i32,
                        dest_stack_item: Some(list_item),
                    });
                }
            }
        }

        Ok(ContainerDestResolution::StayHere {
            index: *index,
            dest_stack_item: None,
        })
    }

    /// TFS cylinder chain — `Game::internalMoveItem` + `Player::queryDestination` /
    /// `Container::queryDestination` / `Tile::queryDestination`.
    ///
    /// Returns the resolved cylinder, optional stack-merge target, and flags (floor-change
    /// remaps set `FLAG_NOLIMIT` — `tile.cpp` ~819–820).
    pub(crate) fn resolve_move_destination(
        &mut self,
        mut to: Cylinder,
        item_id: ItemId,
        source_parent: Option<ItemId>,
        mut flags: CylinderFlags,
    ) -> Result<(Cylinder, Option<ItemId>, CylinderFlags), ReturnValue> {
        let mut to_merge_item: Option<ItemId> = None;
        let mut floor_n = 0u32;
        loop {
            match to {
                Cylinder::Inventory { player_id, slot } => {
                    match self.player_query_destination(player_id, slot, item_id, flags)? {
                        PlayerDestResolution::Redirect(next) => {
                            if let Cylinder::Container { item_id: cid, .. } = next {
                                self.hydrate_container_if_needed(cid);
                            }
                            to = next;
                            floor_n += 1;
                            if floor_n >= 16 {
                                break;
                            }
                            continue;
                        }
                        PlayerDestResolution::StayHere {
                            slot: resolved_slot,
                            dest_stack_item,
                        } => {
                            to_merge_item = dest_stack_item;
                            to = Cylinder::Inventory {
                                player_id,
                                slot: resolved_slot,
                            };
                            break;
                        }
                    }
                }
                Cylinder::Container {
                    item_id: cid,
                    mut index,
                } => {
                    let res = self.container_query_destination(
                        cid,
                        &mut index,
                        item_id,
                        source_parent,
                        flags,
                    )?;
                    match res {
                        ContainerDestResolution::Redirect(next) => {
                            if let Cylinder::Container { item_id: cid, .. } = next {
                                self.hydrate_container_if_needed(cid);
                            }
                            to = next;
                            floor_n += 1;
                            if floor_n >= 16 {
                                break;
                            }
                            continue;
                        }
                        ContainerDestResolution::StayHere {
                            index: idx,
                            dest_stack_item,
                        } => {
                            to_merge_item = dest_stack_item;
                            to = Cylinder::Container {
                                item_id: cid,
                                index: idx,
                            };
                            break;
                        }
                    }
                }
                Cylinder::Tile { pos } => {
                    // TFS `Tile::queryDestination` (`tile.cpp` ~735–830) — holes/stairs/ladders.
                    let (dest, extra) = self.floor_change_chain_item(pos);
                    if extra & crate::walk::FLAG_NOLIMIT != 0 {
                        flags = flags.union(CylinderFlags::NO_LIMIT);
                    }
                    to_merge_item = self.map.get_tile(dest).and_then(|t| t.get_top_down_item());
                    to = Cylinder::Tile { pos: dest };
                    break;
                }
            }
        }
        Ok((to, to_merge_item, flags))
    }

    pub(crate) fn get_thing_index_in_container(
        &self,
        container_item_id: ItemId,
        item_id: ItemId,
    ) -> Option<i32> {
        let c = self.container_registry.get(container_item_id)?;
        c.index_of(item_id).map(|i| i as i32)
    }

    /// Remove an item from a container list but keep the `ItemId` in `GameWorld::items` (move to tile / other container).
    pub(crate) fn container_detach_item(
        &mut self,
        container_item_id: ItemId,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        self.container_detach_item_quiet(container_item_id, item_id)?;
        self.notify_container_owner_carry_weight(container_item_id);
        Ok(())
    }

    /// [`Self::container_detach_item`] without the carrier's player data.
    pub(crate) fn container_detach_item_quiet(
        &mut self,
        container_item_id: ItemId,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        let slot_idx = self
            .get_thing_index_in_container(container_item_id, item_id)
            .ok_or(ReturnValue::NotPossible)? as u16;
        {
            let cont = self
                .container_registry
                .get_mut(container_item_id)
                .ok_or(ReturnValue::NotPossible)?;
            cont.remove_specific_item(item_id)
                .map_err(|_| ReturnValue::NotPossible)?;
        }
        if let Some(ch) = self.container_registry.get_mut(item_id) {
            ch.parent_container = None;
        }
        if let Some(item) = self.items.get_mut(item_id) {
            item.parent = None;
        }
        self.refresh_container_chain(container_item_id);
        self.announce_container_content_changed(
            container_item_id,
            ContainerContentChange::Remove { slot: slot_idx },
        );
        Ok(())
    }

    /// TFS `Container::removeThing` — `container.cpp` ~435–462.
    pub(crate) fn container_remove_thing(
        &mut self,
        container_item_id: ItemId,
        item_id: ItemId,
        count: u32,
    ) -> Result<(), ReturnValue> {
        let idx = self
            .get_thing_index_in_container(container_item_id, item_id)
            .ok_or(ReturnValue::NotPossible)? as usize;
        let is_stackable = self
            .items
            .get(item_id)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            .is_some_and(|t| t.stackable());
        let item_count = self.items.get(item_id).map_or(0, |i| i.count);

        if is_stackable && count < u32::from(item_count) {
            if let Some(item) = self.items.get_mut(item_id) {
                item.count = item_count.saturating_sub(count as u16);
            }
            self.refresh_container_chain(container_item_id);
            self.notify_container_content_changed(
                container_item_id,
                ContainerContentChange::Update { slot: idx as u16 },
            );
            return Ok(());
        } else {
            // 7.72 `Delete` of a whole object: `NotifyTrades(Obj)` before it is announced.
            self.notify_trades(item_id);
            {
                let cont = self
                    .container_registry
                    .get_mut(container_item_id)
                    .ok_or(ReturnValue::NotPossible)?;
                cont.remove_item(idx)
                    .map_err(|_| ReturnValue::NotPossible)?;
            }
            if let Some(ch) = self.container_registry.get_mut(item_id) {
                ch.parent_container = None;
            }
            if let Some(item) = self.items.get_mut(item_id) {
                item.parent = None;
            }
            // 772 `Delete` closes windows and deletes the contents (`operate.cc:1685`).
            self.delete_item_tree(item_id);
        }
        self.refresh_container_chain(container_item_id);
        self.notify_container_content_changed(
            container_item_id,
            ContainerContentChange::Remove { slot: idx as u16 },
        );
        Ok(())
    }

    /// TFS `Container::addThing` — `container.cpp` ~414–433 (`push_front`).
    pub(crate) fn container_add_thing(
        &mut self,
        container_item_id: ItemId,
        index: i32,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        self.container_add_thing_quiet(container_item_id, index, item_id)?;
        self.notify_container_owner_carry_weight(container_item_id);
        self.start_decay(item_id);
        Ok(())
    }

    /// [`Self::container_add_thing`] without the carrier's player data and without
    /// starting the object's decay.
    ///
    /// Only a `CONTAINER` or `CHEST` type accepts objects (`map.c:671` `PlaceObject`,
    /// `operate.c:757` `Create`); a registry entry left on an item that has changed into a
    /// known non-container type does not make it one. Virtual depot types missing from the
    /// item table (inbox, market on 772 data) keep their registry entry as the source of
    /// truth.
    pub(crate) fn container_add_thing_quiet(
        &mut self,
        container_item_id: ItemId,
        index: i32,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        let chest = self.container_is_chest(container_item_id);
        if !chest
            && self
                .items
                .get(container_item_id)
                .and_then(|i| self.items_db.items.get(&i.item_type))
                .is_some_and(|t| !t.is_container())
        {
            return Err(ReturnValue::NotPossible);
        }
        let cap = self
            .container_registry
            .get(container_item_id)
            .map(|c| c.capacity)
            .ok_or(ReturnValue::NotPossible)?;
        if !chest && index >= cap as i32 {
            return Err(ReturnValue::NotPossible);
        }
        {
            let cont = self
                .container_registry
                .get_mut(container_item_id)
                .ok_or(ReturnValue::NotPossible)?;
            if !chest && cont.is_full() {
                return Err(ReturnValue::ContainerNotEnoughRoom);
            }
            cont.items.insert(0, item_id);
        }
        if self.items_db.is_container(
            self.items
                .get(item_id)
                .map_or(tfs_rust_common::ItemTypeId(0), |i| i.item_type),
        ) {
            let mut reg = std::mem::take(&mut self.container_registry);
            self.ensure_container_registered(
                &mut reg,
                item_id,
                CreatureId::default(),
                ContainerType::Normal,
                None,
            );
            self.container_registry = reg;
            if let Some(ch) = self.container_registry.get_mut(item_id) {
                ch.parent_container = Some(container_item_id);
            }
        }
        if let Some(item) = self.items.get_mut(item_id) {
            item.parent = Some(crate::cylinder::Cylinder::Container {
                item_id: container_item_id,
                index: crate::cylinder::INDEX_WHEREEVER,
            });
        }
        self.refresh_container_chain(container_item_id);
        self.announce_container_content_changed(
            container_item_id,
            ContainerContentChange::Add { slot: 0 },
        );
        Ok(())
    }

    // Removed: `container_insert_item_at`. 772 exchange paths must push to the front (index 1);
    // use `container_add_thing` instead.
}

#[cfg(test)]
mod depot_query_tests {
    use super::*;
    use tfs_rust_common::Position;

    use crate::container::Container;
    use crate::creature::CreatureKind;
    use crate::cylinder::CylinderFlags;
    use crate::item::Item;
    use crate::item::constants::ITEM_INBOX;
    use crate::return_value::ReturnValue;
    use crate::test_world::support::{insert_player, minimal_world, test_player};

    /// 7.72 `Move` has no house check (`operate.c`); only walking in is gated
    /// (`crplayer.c:1931`). An uninvited player beside the house fills a bag lying on it.
    #[test]
    fn uninvited_player_adds_into_bag_on_house_tile() {
        use crate::tile::{HouseTile, Tile, TileBody};
        use tfs_rust_common::PlayerGuid;

        let mut world = minimal_world();
        let house_pos = Position::new(50, 50, 7);
        world.map.insert_tile(
            house_pos,
            Tile::House(HouseTile {
                inner: TileBody::new(),
                house_id: 1,
            }),
        );
        world.houses.ensure_houses([1]);
        world.houses.set_owner(1, PlayerGuid::new(10));
        let bag = world.items.insert(Item::new_single(1987));
        world.container_registry.register(Container::new(bag, 8));
        world
            .internal_add_item_to_tile(house_pos, bag, CylinderFlags::NO_LIMIT)
            .expect("bag on house tile");
        let cid = insert_player(
            &mut world,
            test_player("Stranger", Position::new(51, 50, 7)),
        );
        let coin = world.items.insert(Item::new_single(2148));
        let ret = world.container_query_add(bag, -1, coin, 1, CylinderFlags::NONE, Some(cid));
        assert_eq!(ret, Ok(()));
    }

    /// The record of the bag may lack its parent; the item knows where it is all the same.
    #[test]
    fn a_bag_does_not_go_into_a_bag_deep_inside_it_with_a_parent_unrecorded() {
        let mut world = minimal_world();
        let bags = [(); 3].map(|()| world.items.insert(Item::new_single(1987)));
        for bag in bags {
            world.container_registry.register(Container::new(bag, 8));
        }
        for held in bags.windows(2) {
            let holder = world.container_registry.get_mut(held[0]).expect("bag");
            holder.items.push(held[1]);
            world.items[held[1]].parent = Some(Cylinder::Container {
                item_id: held[0],
                index: INDEX_WHEREEVER,
            });
        }
        for flags in [CylinderFlags::NONE, CylinderFlags::NO_LIMIT] {
            let ret = world.container_query_add(bags[2], -1, bags[0], 1, flags, None);
            assert_eq!(ret, Err(ReturnValue::ThisIsImpossible));
        }
    }

    #[test]
    fn inbox_blocks_player_move_without_no_limit() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let cid = insert_player(&mut world, test_player("inbox", pos));
        let inbox_id = world.player_get_inbox(cid, true).expect("inbox");
        let coin = world.items.insert(Item::new_single(2148));
        let ret = world.container_query_add(inbox_id, -1, coin, 1, CylinderFlags::NONE, Some(cid));
        assert_eq!(ret, Err(ReturnValue::ContainerNotEnoughRoom));
    }

    /// 772 `CheckDepotSpace` throws CONTAINERFULL, not a depot-specific message (`sending.cc:302`).
    #[test]
    fn depot_query_add_at_limit_returns_container_full() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let cid = insert_player(&mut world, test_player("depot", pos));
        let chest = world
            .player_get_depot_chest(cid, 1, true)
            .expect("depot chest");

        let uni_id = world.items.insert(Item::new_single(ITEM_INBOX));
        {
            let mut reg = std::mem::take(&mut world.container_registry);
            reg.register(Container::new(uni_id, 5));
            if let Some(chest_cont) = reg.get_mut(chest) {
                chest_cont.parent_container = Some(uni_id);
                chest_cont.max_depot_items = 1;
            }
            if let Some(uni) = reg.get_mut(uni_id) {
                uni.total_item_count = 1;
                let _ = uni.add_item(chest);
            }
            world.container_registry = reg;
        }

        let coin = world.items.insert(Item::new_single(2148));
        let ret = world.container_query_add(chest, -1, coin, 1, CylinderFlags::NONE, Some(cid));
        assert_eq!(ret, Err(ReturnValue::ContainerNotEnoughRoom));
    }

    /// A 772 locker whose chest may hold one depot item; returns `(player, chest)`.
    fn classic_depot_with_limit_one(world: &mut GameWorld) -> (CreatureId, ItemId) {
        world.mechanics.profile.depot_locker_structure =
            crate::formulas::DepotLockerStructure::ClassicDepotChest;
        let pos = Position::new(50, 50, 7);
        let cid = insert_player(world, test_player("full", pos));
        world.player_get_depot_locker(cid, 1).expect("locker");
        let chest = world
            .creatures
            .player(cid)
            .and_then(|p| p.depot_chests.get(&1).copied())
            .expect("chest");
        if let Some(c) = world.container_registry.get_mut(chest) {
            c.max_depot_items = 1;
        }
        (cid, chest)
    }

    /// `operate.cc:646-672`: the destination counts when held by the depot at any depth.
    #[test]
    fn bag_inside_full_depot_refuses_with_container_full() {
        let mut world = minimal_world();
        let (cid, chest) = classic_depot_with_limit_one(&mut world);
        let bag = world.items.insert(Item::new_single(1987));
        world
            .container_add_thing(chest, 0, bag)
            .expect("bag in chest");

        let coin = world.items.insert(Item::new_single(2148));
        let ret = world.container_query_add(bag, -1, coin, 1, CylinderFlags::NONE, Some(cid));
        assert_eq!(ret, Err(ReturnValue::ContainerNotEnoughRoom));
    }

    /// `Merge` checks depot space with 0 objects (`operate.cc:1507`): a full depot still
    /// takes more of a stack it already holds.
    #[test]
    fn merge_onto_depot_stack_succeeds_when_full() {
        let mut world = minimal_world();
        if let Some(it) = std::sync::Arc::make_mut(&mut world.items_db)
            .items
            .get_mut(&tfs_rust_common::ItemTypeId(2148))
        {
            it.flags |= 1 << 7; // ItemType::FLAG_STACKABLE
        }
        let (cid, chest) = classic_depot_with_limit_one(&mut world);
        let stored = world.items.insert(Item::new(2148, 50));
        world
            .container_add_thing(chest, 0, stored)
            .expect("stack in chest");

        let bp = world.items.insert(Item::new_single(1987));
        world
            .internal_add_item_to_inventory_slot(
                cid,
                crate::inventory::InventorySlot::Backpack as u8,
                bp,
            )
            .expect("backpack");
        let carried = world.items.insert(Item::new(2148, 10));
        world
            .container_add_thing(bp, 0, carried)
            .expect("coins in backpack");

        let ret = world.internal_move_item(
            Some(cid),
            Cylinder::Container {
                item_id: bp,
                index: 0,
            },
            Cylinder::Container {
                item_id: chest,
                index: 0,
            },
            carried,
            10,
            CylinderFlags::NONE,
            None,
        );
        assert_eq!(ret, Ok(stored));
        assert_eq!(world.items.get(stored).map(|i| i.count), Some(60));
    }

    /// `CheckDepotSpace(…, 0)` from `Merge` (`operate.cc:665-670`): a depot already over its
    /// limit refuses a merge from outside it with CONTAINERFULL.
    #[test]
    fn merge_onto_depot_stack_refused_when_over_limit() {
        let mut world = minimal_world();
        if let Some(it) = std::sync::Arc::make_mut(&mut world.items_db)
            .items
            .get_mut(&tfs_rust_common::ItemTypeId(2148))
        {
            it.flags |= 1 << 7; // ItemType::FLAG_STACKABLE
        }
        let (cid, chest) = classic_depot_with_limit_one(&mut world);
        let stored = world.items.insert(Item::new(2148, 50));
        world
            .container_add_thing(chest, 0, stored)
            .expect("stack in chest");
        // Limit drops below what the depot holds (premium lapsed).
        if let Some(c) = world.container_registry.get_mut(chest) {
            c.max_depot_items = 0;
        }

        let bp = world.items.insert(Item::new_single(1987));
        world
            .internal_add_item_to_inventory_slot(
                cid,
                crate::inventory::InventorySlot::Backpack as u8,
                bp,
            )
            .expect("backpack");
        let carried = world.items.insert(Item::new(2148, 10));
        world
            .container_add_thing(bp, 0, carried)
            .expect("coins in backpack");

        // Straight to `Merge`: the leftover move would refuse on its own count.
        let ret = world.stack_merge_772(Some(cid), carried, stored, 10, CylinderFlags::NONE);
        assert_eq!(ret, Err(ReturnValue::ContainerNotEnoughRoom));
        assert_eq!(world.items.get(stored).map(|i| i.count), Some(50));
        assert_eq!(world.items.get(carried).map(|i| i.count), Some(10));
    }

    /// 772: depot count excludes the chest itself (`CountObjects(locker) - 1`).
    /// Adding to the chest when the locker has only the chest (0 real items) should
    /// succeed when max_depot_items = 1.
    #[test]
    fn depot_count_excludes_chest_772() {
        let mut world = minimal_world();
        world.mechanics.profile.depot_locker_structure =
            crate::formulas::DepotLockerStructure::ClassicDepotChest;
        let pos = Position::new(50, 50, 7);
        let cid = insert_player(&mut world, test_player("count", pos));

        let _locker = world.player_get_depot_locker(cid, 1).expect("locker");
        let chest = world
            .creatures
            .get(cid)
            .and_then(|k| match k {
                CreatureKind::Player(p) => p.depot_chests.get(&1).copied(),
                _ => None,
            })
            .expect("chest");

        // Set max_depot_items = 1 on the chest.
        if let Some(chest_cont) = world.container_registry.get_mut(chest) {
            chest_cont.max_depot_items = 1;
        }

        // Locker has: chest only (0 real depot items). Adding 1 coin should succeed
        // because count (0) + 1 <= max (1).
        let coin = world.items.insert(Item::new_single(2148));
        let ret = world.container_query_add(chest, -1, coin, 1, CylinderFlags::NONE, Some(cid));
        assert_eq!(ret, Ok(()), "should succeed — chest excluded from count");
    }

    /// 772: `getItemHoldingCount` on a depot locker excludes the chest itself.
    #[test]
    fn depot_locker_holding_count_excludes_chest_772() {
        let mut world = minimal_world();
        world.mechanics.profile.depot_locker_structure =
            crate::formulas::DepotLockerStructure::ClassicDepotChest;
        let pos = Position::new(50, 50, 7);
        let cid = insert_player(&mut world, test_player("hc", pos));

        let locker = world.player_get_depot_locker(cid, 1).expect("locker");
        let chest = world
            .creatures
            .get(cid)
            .and_then(|k| match k {
                CreatureKind::Player(p) => p.depot_chests.get(&1).copied(),
                _ => None,
            })
            .expect("chest");

        // Empty depot: locker has only the chest.
        let data = world.script_container_data(locker).expect("data");
        assert_eq!(
            data.item_holding_count, 0,
            "empty depot should report 0 items (chest excluded)"
        );

        // Add a coin to the chest.
        let coin = world.items.insert(Item::new_single(2148));
        if let Some(cont) = world.container_registry.get_mut(chest) {
            let _ = cont.add_item(coin);
        }
        world.refresh_container_derived(chest);
        world.refresh_container_derived(locker);

        let data = world.script_container_data(locker).expect("data");
        assert_eq!(
            data.item_holding_count, 1,
            "1 coin in chest should report 1 (chest excluded)"
        );
    }
}
