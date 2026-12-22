//! One Item move between Cylinders.
//!
//! Corpus: `Move` — `operate.cc:1282`. After the shared top-object check, a map
//! destination, an inventory slot, and a container each keep their own check
//! (`operate.cc:1357-1376`). Those three checks are [`GameWorld::check_resolved_destination`].
//!
//! Pack surface: `Game::internalMoveItem` — `game.cpp` ~1078.

use tfs_rust_common::Position;

use crate::cylinder::{Cylinder, CylinderFlags, CylinderLink};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::player_inventory_notifications::NotificationParent;
use crate::return_value::ReturnValue;
use crate::tile::flags as tilestate;
use crate::walk::are_in_range_1_1_0;

impl GameWorld {
    /// 772 `Count = -1` ("move entire stack") sentinel.
    pub(crate) const MOVE_ALL: u16 = u16::MAX;

    /// Position of a cylinder for Lua `MoveEvent` coordinates.
    fn cylinder_position(&self, cyl: &Cylinder) -> Option<Position> {
        match cyl {
            Cylinder::Tile { pos } => Some(*pos),
            Cylinder::Inventory { player_id, .. } => {
                Some(self.creatures.get(*player_id)?.position())
            }
            Cylinder::Container { item_id: cid, .. } => self.script_item_position(*cid),
        }
    }

    /// 772 `CheckMoveObject` / `ObjectAccessible` (`operate.cc:418-447`, `info.cc:252-300`).
    fn check_move_object(
        &self,
        actor: Option<CreatureId>,
        from: &Cylinder,
        to: &Cylinder,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        // 772 `CheckMoveObject` (`operate.cc:419-421`): `CreatureID == 0` skips every check.
        let Some(actor) = actor else {
            return Ok(());
        };

        let Some(item) = self.items.get(item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        let Some(it) = self.items_db.items.get(&item.item_type) else {
            return Err(ReturnValue::NotPossible);
        };

        if !it.moveable() {
            return Err(ReturnValue::NotMoveable);
        }

        let take = !matches!(to, Cylinder::Tile { .. });
        if take && !it.pickupable() {
            return Err(ReturnValue::CannotPickup);
        }

        // Owner check: the item belongs to the player whose inventory/container holds it.
        // For owned objects `ObjectAccessible` returns true without a range check (`info.cc:258-264`).
        let owner = match from {
            Cylinder::Inventory { player_id, .. } => Some(*player_id),
            Cylinder::Container { item_id: cid, .. } => self.get_container_owner(*cid),
            Cylinder::Tile { .. } => None,
        };
        if let Some(owner_id) = owner
            && actor != owner_id
        {
            return Err(ReturnValue::NotPossible);
        }

        // 772 `ObjectAccessible(CreatureID, Obj, 1)` for ownerless (tile) sources
        // (`info.cc:252-300`): Chebyshev range + HANG hook side.
        if let Cylinder::Tile { pos } = from
            && !self.object_accessible(actor, *pos, item_id, 1)
        {
            return Err(ReturnValue::NotPossible);
        }

        Ok(())
    }

    /// 772 `ObjectAccessible` hook-side geometry (`info.cc:279-295`) at range 1:
    /// `HOOKEAST` rejects `posx < ObjX` (west/outside); `HOOKSOUTH` rejects `posy < ObjY`
    /// (north/outside). Chebyshev adjacency is required first (`areInRange<1,1,0>`).
    pub(crate) fn is_hang_hook_accessible(
        &self,
        pos: Position,
        actor_pos: Position,
        flags: u32,
    ) -> bool {
        if !are_in_range_1_1_0(actor_pos, pos) {
            return false;
        }
        if (flags & tilestate::HOOKEAST) != 0 && actor_pos.x < pos.x {
            return false;
        }
        if (flags & tilestate::HOOKSOUTH) != 0 && actor_pos.y < pos.y {
            return false;
        }
        true
    }

    /// 772 `CheckMapDestination` (`operate.cc:489-573`) — destination tile validation
    /// for actor-driven moves. Gated on `actor.is_some()` by the caller.
    fn check_map_destination(
        &self,
        actor: CreatureId,
        item_id: ItemId,
        from: &Cylinder,
        to: &Cylinder,
    ) -> Result<(), ReturnValue> {
        let Cylinder::Tile { pos: to_pos } = to else {
            return Ok(());
        };
        let Some(item) = self.items.get(item_id) else {
            return Err(ReturnValue::NotPossible);
        };
        let Some(it) = self.items_db.items.get(&item.item_type) else {
            return Err(ReturnValue::NotPossible);
        };
        let Some(actor_pos) = self.creatures.get(actor).map(|k| k.position()) else {
            return Err(ReturnValue::NotPossible);
        };
        let from_pos = self.cylinder_position(from).unwrap_or(actor_pos);

        // 772 `IsMapBlocked` → `NOROOM` comes first (`operate.cc:485-487`); a spot with
        // no ground (or no tile at all) is blocked.
        if self.is_map_blocked(*to_pos, item_id) {
            return Err(ReturnValue::NotEnoughRoom);
        }
        // 772 `!TAKE && !ObjectInRange(Creature, dest, 2)` → `OUTOFRANGE`
        // (`operate.cc:489-490`). XML `allowpickupable` is place-*onto* (tables),
        // not TAKE — use [`ItemType::takeable`], not [`ItemType::pickupable`].
        if !it.takeable() && !self.object_in_range(actor, *to_pos, 2) {
            return Err(ReturnValue::DestinationOutOfReach);
        }
        // 772 `CheckMapDestination` (`operate.cc:537-578`): a `HANG` object going onto a
        // hook is checked against the hook side instead of `ThrowPossible`: another floor
        // is `UPSTAIRS`/`DOWNSTAIRS`, the wrong side or too far is `OUTOFRANGE`.
        let Some(tile) = self.map.get_tile(*to_pos) else {
            return Err(ReturnValue::NotPossible);
        };
        let hook_flags = tile.body().flags & (tilestate::HOOKEAST | tilestate::HOOKSOUTH);
        if hook_flags != 0 && it.is_hangable() {
            if actor_pos.z > to_pos.z {
                return Err(ReturnValue::FirstGoUpStairs);
            }
            if actor_pos.z < to_pos.z {
                return Err(ReturnValue::FirstGoDownStairs);
            }
            if !self.is_hang_hook_accessible(*to_pos, actor_pos, hook_flags) {
                return Err(ReturnValue::DestinationOutOfReach);
            }
            return Ok(());
        }
        // 772 `ThrowPossible` / `canThrowObjectTo` (`info.cc:1154`).
        if !self.map.throw_possible(from_pos, *to_pos, 1) {
            return Err(ReturnValue::CannotThrow);
        }
        Ok(())
    }

    /// Move an item between cylinders. Handles tile↔tile with stackable merge/split.
    /// Returns the ItemId that ended up at the destination.
    // C++ ref: src/game.cpp:1078 Game::internalMoveItem
    /// 772 `Move` destination checks — `operate.cc:1357-1376`.
    ///
    /// A map Tile, an inventory slot, and a container stay three checks. A slot
    /// exchange clears the merge target (`game.cpp` ~1157). Chest-full exceptions
    /// stay in the transfer arms; this function does not apply them.
    fn check_resolved_destination(
        &mut self,
        acting_player: Option<CreatureId>,
        from_cylinder: &Cylinder,
        to_work: Cylinder,
        item_id: ItemId,
        count: u16,
        flags: CylinderFlags,
        mut to_merge_item: Option<ItemId>,
    ) -> Result<Option<ItemId>, ReturnValue> {
        if let Cylinder::Tile { pos } = to_work {
            let rv = self.query_add_item_to_tile(pos, item_id, flags);
            rv?;
        }
        if let Cylinder::Inventory {
            player_id: to_pid,
            slot: to_slot,
        } = to_work
        {
            let move_count = {
                let stackable = self
                    .items
                    .get(item_id)
                    .and_then(|i| self.items_db.items.get(&i.item_type))
                    .is_some_and(|t| t.stackable());
                if stackable {
                    self.items
                        .get(item_id)
                        .map_or(1, |i| u32::from(i.count).min(u32::from(count)))
                } else {
                    // Fluids store subtype in `count` (0 = empty). Non-stackables move as one object.
                    1
                }
            };
            let rv = self.player_query_add(to_pid, to_slot, item_id, move_count, flags);
            match rv {
                Err(ReturnValue::NeedExchange) => {
                    self.try_resolve_inventory_need_exchange(
                        acting_player,
                        from_cylinder,
                        to_pid,
                        to_slot,
                        item_id,
                        to_merge_item,
                        flags,
                    )?;
                    to_merge_item = None;
                }
                Ok(()) => {}
                Err(e) => return Err(e),
            }
        }
        if let Cylinder::Container {
            item_id: cid,
            index,
        } = to_work
        {
            let m_pre = self.items.get(item_id).map_or(1, |i| i.count);
            let m_pre = m_pre.min(count);
            let ret = self.container_query_add(
                cid,
                index,
                item_id,
                u32::from(m_pre),
                flags,
                acting_player,
            );
            ret?;
        }
        Ok(to_merge_item)
    }

    pub fn internal_move_item(
        &mut self,
        acting_player: Option<CreatureId>,
        from_cylinder: Cylinder,
        to_cylinder: Cylinder,
        item_id: ItemId,
        count: u16,
        flags: CylinderFlags,
        ignore: Option<ItemId>,
    ) -> Result<ItemId, ReturnValue> {
        // Validate source has the item
        self.validate_item_in_cylinder(&from_cylinder, item_id)?;

        // 772 `CheckTopMoveObject` (`operate.cc:296-341`) — only players are subject to the
        // top-object rule; the walk stops at the first low object, so an item under a
        // magic field is not the top move object (`top_move_772`). `ignore` lets the 772
        // catch-and-swap (T8) re-check the source after the swapped dest item has been
        // placed on top of the source tile. 7.4 has no such rule (docs/740.md).
        if self.mechanics.profile.only_top_item_moves
            && let Cylinder::Tile { pos } = from_cylinder
            && acting_player.is_some_and(|a| self.creatures.player(a).is_some())
            && self.top_move_object_772(pos, ignore) != Some(crate::thing::Thing::Item(item_id))
        {
            return Err(ReturnValue::NotPossible);
        }

        self.check_move_object(acting_player, &from_cylinder, &to_cylinder, item_id)?;
        self.note_item_move_for_house_save(acting_player, &from_cylinder, &to_cylinder);

        // 772 `Move` `CloseContainer(Obj, true)` for `CreatureID == 0`.
        if acting_player.is_none() {
            let item_type = self
                .items
                .get(item_id)
                .map_or(tfs_rust_common::ItemTypeId(0), |i| i.item_type);
            if self.items_db.is_container(item_type) {
                self.auto_close_all_containers_for_item(item_id);
            }
        }

        let source_parent = from_cylinder.as_container();

        // 772 `CheckMapDestination` against the **aimed** tile (`operate.cc:489-573`).
        // TFS remaps holes/stairs in `queryDestination` *after* throw LOS (`game.cpp` ~1058, ~1102).
        if let (Some(actor), Cylinder::Tile { .. }) = (acting_player, &to_cylinder) {
            self.check_map_destination(actor, item_id, &from_cylinder, &to_cylinder)?;
        }

        // Stacks merged or moved by part into a slot or a container: 7.72 `TCreature::Move`.
        if let Some(done) = self.try_stack_move_772(
            acting_player,
            &from_cylinder,
            &to_cylinder,
            item_id,
            count,
            flags,
        ) {
            let moved = done?;
            self.notify_trades(moved);
            return Ok(moved);
        }

        let (to_work, mut to_merge_item, flags) =
            self.resolve_move_destination(to_cylinder, item_id, source_parent, flags)?;

        // The 772 `Move`/`Merge` `Ignore` parameter must not merge with the ignored item.
        to_merge_item = to_merge_item.filter(|&id| ignore != Some(id));

        // 772 `Move` `NoMerge` parameter — skip auto-merging for this call.
        if flags.contains(CylinderFlags::NO_MERGE) {
            to_merge_item = None;
        }
        // On its own square the item found there is itself, or one it does not merge with.
        if from_cylinder == to_work && matches!(to_work, Cylinder::Tile { .. }) {
            to_merge_item = None;
        }

        // 772 `Move()` only auto-merges on a tile when `OldCon != Con` (T23).
        let flags = if from_cylinder == to_work {
            flags.union(CylinderFlags::IGNORE_AUTO_STACK)
        } else {
            flags
        };
        // The trap collision runs once, at the end of this move.
        let flags = flags.union(CylinderFlags::DEFER_COLLISION);

        to_merge_item = self.check_resolved_destination(
            acting_player,
            &from_cylinder,
            to_work,
            item_id,
            count,
            flags,
            to_merge_item,
        )?;

        let item = self.items.get(item_id).ok_or(ReturnValue::NotPossible)?;
        let is_stackable = self
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(|t| t.stackable());
        let item_count = item.count;

        let m = if is_stackable {
            count.min(item_count)
        } else {
            // Fluids/splashes store subtype in `count` (`0` = empty). 772 `Move` always
            // relocates the whole non-cumulative object (`receiving.cc` only rejects
            // `CUMULATIVE && Count == 0`).
            1
        };

        if to_merge_item == Some(item_id) {
            return Ok(item_id);
        }

        let max_query_count: u32 = match to_work {
            Cylinder::Container {
                item_id: cid,
                index,
            } => self.container_query_max_count(cid, index, item_id, u32::from(m), flags)?,
            Cylinder::Inventory {
                player_id: to_pid,
                slot: to_slot,
            } => self.player_query_max_count(
                to_pid,
                Self::player_max_count_index(to_slot),
                item_id,
                u32::from(m),
                flags,
            )?,
            Cylinder::Tile { .. } => u32::from(m),
        };
        let mut m_move = m.min(max_query_count as u16);

        if let Some(merge_id) = to_merge_item {
            m_move = m_move.min(self.stack_merge_room(merge_id));
        }

        if let Cylinder::Inventory { player_id, .. } = &from_cylinder {
            let rv = self.player_query_remove(*player_id, item_id, u32::from(m_move), flags);
            rv?;
        }

        if let Some(actor) = acting_player
            && self.creatures.player(actor).is_some()
        {
            let rv = crate::lua::scope::fire_on_player_move_item(
                self,
                actor,
                item_id,
                m_move,
                from_cylinder,
                to_work,
            );
            rv?;
        }

        let dest_id = (|| {
            match (&from_cylinder, &to_work) {
                (Cylinder::Tile { pos: from_pos }, Cylinder::Tile { pos: to_pos }) => {
                    let from_pos = *from_pos;
                    let to_pos = *to_pos;

                    if is_stackable && m < item_count {
                        // Partial stack move. 7.72 `Move` announces a new object at the
                        // destination first, then the remainder left behind
                        // (`operate.cc:1426-1435`); `Merge` changes the remainder first.
                        let new_item = self
                            .items
                            .get(item_id)
                            .ok_or(ReturnValue::NotPossible)?
                            .clone_for_split(m);
                        let new_id = self.items.insert(new_item);
                        // A merge only happens when the tile's top object takes this stack
                        // (`internal_add_item_to_tile`'s own test), not whenever the tile has a
                        // top object: a throw onto a trap or a bag is a `Move`.
                        let merging = to_merge_item.is_some()
                            && !flags.contains(CylinderFlags::IGNORE_AUTO_STACK)
                            && !flags.contains(CylinderFlags::NO_MERGE)
                            && self.tile_merge_target(new_id, to_pos, m).is_some();
                        if !merging {
                            self.internal_add_item_to_tile(to_pos, new_id, flags)?;
                        }
                        if let Some(src) = self.items.get_mut(item_id) {
                            src.count -= m;
                        }
                        let (tvp_src_stack_pos, cip_src_stack_pos) =
                            self.item_stack_pos_pair(from_pos, item_id);
                        self.broadcast_tile_item_update(
                            from_pos,
                            item_id,
                            tvp_src_stack_pos,
                            cip_src_stack_pos,
                        );
                        if merging {
                            self.internal_add_item_to_tile(to_pos, new_id, flags)?;
                        }
                        Ok(new_id)
                    } else {
                        // Full move — reset source tile flags (TFS `removeThing`/`resetTileFlags`).
                        self.detach_item_from_tile(from_pos, item_id)?;
                        // 7.72 `Move`: `NotifyTrades(Obj)` after the removal is announced, before
                        // `MoveObject` (`operate.c:943-946`).
                        self.notify_trades(item_id);
                        self.internal_add_item_to_tile(to_pos, item_id, flags)
                    }
                }
                (Cylinder::Tile { pos: from_pos }, Cylinder::Container { .. }) => {
                    let Cylinder::Container {
                        item_id: dest_cid,
                        index: dest_idx,
                    } = to_work
                    else {
                        return Err(ReturnValue::NotPossible);
                    };
                    let from_pos = *from_pos;
                    if is_stackable && m_move < item_count {
                        if let Some(merge_id) = to_merge_item {
                            if merge_id == item_id {
                                return Ok(item_id);
                            }
                            self.merge_check(item_id, merge_id, m_move)?;
                            self.merge_partial_stack_counts(item_id, merge_id, m_move);
                            let (tvp_src_stack_pos, cip_src_stack_pos) =
                                self.item_stack_pos_pair(from_pos, item_id);
                            self.broadcast_tile_item_update(
                                from_pos,
                                item_id,
                                tvp_src_stack_pos,
                                cip_src_stack_pos,
                            );
                            self.notify_container_stack_merge(dest_cid, merge_id);
                            return Ok(merge_id);
                        }
                        return Err(ReturnValue::NotPossible);
                    }
                    let dest_has_room = self
                        .container_registry
                        .get(dest_cid)
                        .map(|c| !c.is_full())
                        .ok_or(ReturnValue::NotPossible)?;
                    if !dest_has_room {
                        return Err(ReturnValue::ContainerNotEnoughRoom);
                    }
                    self.detach_item_from_tile(from_pos, item_id)?;
                    // 7.72 `Move`: `NotifyTrades(Obj)` after the removal is announced, before
                    // `MoveObject` (`operate.c:943-946`).
                    self.notify_trades(item_id);
                    if let Some(merge_id) = to_merge_item {
                        self.merge_check(item_id, merge_id, m_move)?;
                        self.merge_detached_stack_counts(merge_id, m_move);
                        self.items.remove(item_id);
                        self.notify_container_stack_merge(dest_cid, merge_id);
                        return Ok(merge_id);
                    }
                    self.container_add_thing(dest_cid, dest_idx, item_id)?;
                    Ok(item_id)
                }
                (Cylinder::Container { .. }, Cylinder::Tile { pos: to_pos }) => {
                    let Cylinder::Container {
                        item_id: from_cid, ..
                    } = from_cylinder
                    else {
                        return Err(ReturnValue::NotPossible);
                    };
                    let to_pos = *to_pos;

                    if is_stackable && m_move < item_count {
                        self.container_query_remove(
                            from_cid,
                            item_id,
                            u32::from(m_move),
                            flags,
                            acting_player,
                        )?;
                        return self.move_stack_part_to_tile(item_id, m_move, to_pos, flags);
                    }
                    if is_stackable
                        && let Some(merge_id) =
                            self.stack_merge_target_on_tile(item_id, to_pos, m_move, flags)
                    {
                        self.container_query_remove(
                            from_cid,
                            item_id,
                            u32::from(m_move),
                            flags,
                            acting_player,
                        )?;
                        self.stack_merge_772(acting_player, item_id, merge_id, m_move, flags)?;
                        return Ok(merge_id);
                    }
                    let rv = self.container_query_remove(
                        from_cid,
                        item_id,
                        u32::from(m_move),
                        flags,
                        acting_player,
                    );
                    rv?;
                    self.container_detach_item(from_cid, item_id)?;
                    // 7.72 `Move`: `NotifyTrades(Obj)` after the removal is announced, before
                    // `MoveObject` (`operate.c:943-946`).
                    self.notify_trades(item_id);
                    self.internal_add_item_to_tile(to_pos, item_id, flags)
                }
                (Cylinder::Container { .. }, Cylinder::Container { .. }) => {
                    let Cylinder::Container {
                        item_id: from_cid, ..
                    } = from_cylinder
                    else {
                        return Err(ReturnValue::NotPossible);
                    };
                    let Cylinder::Container {
                        item_id: dest_cid,
                        index: dest_idx,
                    } = to_work
                    else {
                        return Err(ReturnValue::NotPossible);
                    };

                    if let Some(merge_id) = to_merge_item {
                        if merge_id == item_id {
                            return Ok(item_id);
                        }
                        self.merge_check(item_id, merge_id, m_move)?;
                        if m == item_count {
                            let rv = self.container_query_remove(
                                from_cid,
                                item_id,
                                u32::from(m),
                                flags,
                                acting_player,
                            );
                            rv?;
                            if m_move == m {
                                self.container_remove_thing(from_cid, item_id, u32::from(m))?;
                                self.merge_detached_stack_counts(merge_id, m);
                            } else {
                                self.merge_partial_stack_counts(item_id, merge_id, m_move);
                                self.container_detach_item(from_cid, item_id)?;
                                self.container_add_thing(dest_cid, 0, item_id)?;
                            }
                            self.notify_container_stack_merge(dest_cid, merge_id);
                            return Ok(merge_id);
                        }
                        // m < item_count: split the moved count off the source stack.
                        let rv = self.container_query_remove(
                            from_cid,
                            item_id,
                            u32::from(m),
                            flags,
                            acting_player,
                        );
                        rv?;
                        if m_move == m {
                            self.merge_partial_stack_counts(item_id, merge_id, m);
                        } else {
                            self.container_remove_thing(from_cid, item_id, u32::from(m))?;
                            let moved = self
                                .items
                                .get(item_id)
                                .ok_or(ReturnValue::NotPossible)?
                                .clone_for_split(m);
                            let moved = self.items.insert(moved);
                            self.merge_partial_stack_counts(moved, merge_id, m_move);
                            self.container_add_thing(dest_cid, dest_idx, moved)?;
                        }
                        self.notify_container_stack_merge(dest_cid, merge_id);
                        return Ok(merge_id);
                    }

                    if is_stackable && m < item_count {
                        let rv = self.container_query_remove(
                            from_cid,
                            item_id,
                            u32::from(m),
                            flags,
                            acting_player,
                        );
                        rv?;
                        self.container_remove_thing(from_cid, item_id, u32::from(m))?;
                        let new_item = self
                            .items
                            .get(item_id)
                            .ok_or(ReturnValue::NotPossible)?
                            .clone_for_split(m);
                        let new_id = self.items.insert(new_item);
                        self.container_add_thing(dest_cid, dest_idx, new_id)?;
                        return Ok(new_id);
                    }

                    let dest_has_room = self
                        .container_registry
                        .get(dest_cid)
                        .map(|c| !c.is_full() || self.container_is_chest(dest_cid))
                        .ok_or(ReturnValue::NotPossible)?;
                    if !dest_has_room {
                        return Err(ReturnValue::ContainerNotEnoughRoom);
                    }
                    let rv = self.container_query_remove(
                        from_cid,
                        item_id,
                        u32::from(m),
                        flags,
                        acting_player,
                    );
                    rv?;
                    self.container_detach_item(from_cid, item_id)?;
                    // 7.72 `Move`: `NotifyTrades(Obj)` after the removal is announced, before
                    // `MoveObject` (`operate.c:943-946`).
                    self.notify_trades(item_id);
                    self.container_add_thing(dest_cid, dest_idx, item_id)?;
                    Ok(item_id)
                }
                (
                    Cylinder::Container {
                        item_id: from_container,
                        ..
                    },
                    Cylinder::Inventory { player_id, slot },
                ) => {
                    let cid = *player_id;
                    let slot = *slot;
                    let from_container = *from_container;
                    if is_stackable && m_move < item_count {
                        let rv = self.container_query_remove(
                            from_container,
                            item_id,
                            u32::from(m_move),
                            flags,
                            acting_player,
                        );
                        rv?;
                        if self.get_player_inventory_item(cid, slot).is_some() {
                            return Err(ReturnValue::NeedExchange);
                        }
                        self.container_remove_thing(from_container, item_id, u32::from(m_move))?;
                        let new_item = self
                            .items
                            .get(item_id)
                            .ok_or(ReturnValue::NotPossible)?
                            .clone_for_split(m_move);
                        let new_id = self.items.insert(new_item);
                        self.equip_item_to_inventory_slot(
                            cid,
                            slot,
                            new_id,
                            NotificationParent::Container(from_container),
                        )?;
                        return Ok(new_id);
                    }
                    let rv = self.container_query_remove(
                        from_container,
                        item_id,
                        u32::from(m_move),
                        flags,
                        acting_player,
                    );
                    rv?;
                    if let Some(dest_id) = self.get_player_inventory_item(cid, slot) {
                        if dest_id == item_id {
                            return Ok(item_id);
                        }
                        self.container_detach_item(from_container, item_id)?;
                        self.unequip_item_from_inventory_slot(
                            cid,
                            slot,
                            dest_id,
                            NotificationParent::Container(from_container),
                        )?;
                        // 772 `Move` after `NOROOM`/`HANDSNOTFREE` pushes the swapped item to the
                        // front of the source container (`cract.cc:610` -> `PlaceObject(..., false)`).
                        self.container_add_thing(from_container, 0, dest_id)?;
                        self.equip_item_to_inventory_slot(
                            cid,
                            slot,
                            item_id,
                            NotificationParent::Container(from_container),
                        )?;
                        return Ok(item_id);
                    }
                    self.container_detach_item(from_container, item_id)?;
                    self.equip_item_to_inventory_slot(
                        cid,
                        slot,
                        item_id,
                        NotificationParent::Container(from_container),
                    )?;
                    Ok(item_id)
                }
                (
                    Cylinder::Inventory { player_id, slot },
                    Cylinder::Container {
                        item_id: to_container,
                        index: to_idx,
                    },
                ) => {
                    let cid = *player_id;
                    let slot = *slot;
                    let to_container = *to_container;
                    let to_idx = *to_idx;

                    if let Some(merge_id) = to_merge_item {
                        if merge_id == item_id {
                            return Ok(item_id);
                        }
                        self.merge_check(item_id, merge_id, m_move)?;
                        if m == item_count {
                            self.unequip_item_from_inventory_slot(
                                cid,
                                slot,
                                item_id,
                                NotificationParent::Container(to_container),
                            )?;
                            if m_move == m {
                                self.merge_detached_stack_counts(merge_id, m);
                                self.items.remove(item_id);
                            } else {
                                self.merge_partial_stack_counts(item_id, merge_id, m_move);
                                self.container_add_thing(to_container, to_idx, item_id)?;
                            }
                            self.notify_container_stack_merge(to_container, merge_id);
                            return Ok(merge_id);
                        }
                        // m < item_count: split the moved count off the hand stack.
                        if m_move == m {
                            self.merge_partial_stack_counts(item_id, merge_id, m);
                        } else {
                            if let Some(src) = self.items.get_mut(item_id) {
                                src.count = src.count.saturating_sub(m);
                            }
                            let moved = self
                                .items
                                .get(item_id)
                                .ok_or(ReturnValue::NotPossible)?
                                .clone_for_split(m);
                            let moved = self.items.insert(moved);
                            self.merge_partial_stack_counts(moved, merge_id, m_move);
                            self.container_add_thing(to_container, to_idx, moved)?;
                        }
                        self.notify_container_stack_merge(to_container, merge_id);
                        self.notify_player_container_tree_changed(
                            cid,
                            to_container,
                            merge_id,
                            false,
                            NotificationParent::Player,
                        );
                        self.broadcast_player_inventory_slot(cid, slot, Some(item_id));
                        return Ok(merge_id);
                    }

                    if is_stackable && m < item_count {
                        let new_item = self
                            .items
                            .get(item_id)
                            .ok_or(ReturnValue::NotPossible)?
                            .clone_for_split(m);
                        let new_id = self.items.insert(new_item);
                        if let Some(src) = self.items.get_mut(item_id) {
                            src.count = src.count.saturating_sub(m);
                        }
                        self.broadcast_player_inventory_slot(cid, slot, Some(item_id));
                        self.hydrate_container_if_needed(to_container);
                        self.container_add_thing(to_container, to_idx, new_id)?;
                        self.notify_player_container_tree_changed(
                            cid,
                            to_container,
                            new_id,
                            true,
                            NotificationParent::Player,
                        );
                        return Ok(new_id);
                    }
                    let dest_has_room = self
                        .container_registry
                        .get(to_container)
                        .map(|c| !c.is_full() || self.container_is_chest(to_container))
                        .ok_or(ReturnValue::NotPossible)?;
                    if !dest_has_room {
                        return Err(ReturnValue::ContainerNotEnoughRoom);
                    }
                    self.unequip_item_from_inventory_slot(
                        cid,
                        slot,
                        item_id,
                        NotificationParent::Container(to_container),
                    )?;
                    self.hydrate_container_if_needed(to_container);
                    self.container_add_thing(to_container, to_idx, item_id)?;
                    Ok(item_id)
                }
                (Cylinder::Tile { pos: from_pos }, Cylinder::Inventory { player_id, slot }) => {
                    let from_pos = *from_pos;
                    let cid = *player_id;
                    let slot = *slot;

                    if let Some(merge_id) = to_merge_item {
                        if merge_id == item_id {
                            return Ok(item_id);
                        }
                        self.merge_check(item_id, merge_id, m_move)?;
                        if is_stackable && m_move < item_count {
                            // Partial: source stack stays on tile; only counts change.
                            self.merge_partial_stack_counts(item_id, merge_id, m_move);
                            let (tvp_src_stack_pos, cip_src_stack_pos) =
                                self.item_stack_pos_pair(from_pos, item_id);
                            self.broadcast_tile_item_update(
                                from_pos,
                                item_id,
                                tvp_src_stack_pos,
                                cip_src_stack_pos,
                            );
                            self.player_post_add_notification(
                                cid,
                                merge_id,
                                slot,
                                CylinderLink::TopParent,
                                NotificationParent::Tile(from_pos),
                            );
                            self.broadcast_player_inventory_slot(cid, slot, Some(merge_id));
                            return Ok(merge_id);
                        }
                        self.detach_item_from_tile(from_pos, item_id)?;
                        // Full: source removed from tile above — only bump hand stack.
                        self.merge_detached_stack_counts(merge_id, m_move);
                        self.player_post_add_notification(
                            cid,
                            merge_id,
                            slot,
                            CylinderLink::TopParent,
                            NotificationParent::Tile(from_pos),
                        );
                        self.broadcast_player_inventory_slot(cid, slot, Some(merge_id));
                        return Ok(merge_id);
                    }

                    if is_stackable && m_move < item_count {
                        if self.get_player_inventory_item(cid, slot).is_some() {
                            return Err(ReturnValue::NeedExchange);
                        }
                        if let Some(src) = self.items.get_mut(item_id) {
                            src.count -= m_move;
                        }
                        let (tvp_src_stack_pos, cip_src_stack_pos) =
                            self.item_stack_pos_pair(from_pos, item_id);
                        self.broadcast_tile_item_update(
                            from_pos,
                            item_id,
                            tvp_src_stack_pos,
                            cip_src_stack_pos,
                        );
                        let new_item = self
                            .items
                            .get(item_id)
                            .ok_or(ReturnValue::NotPossible)?
                            .clone_for_split(m_move);
                        let new_id = self.items.insert(new_item);
                        self.equip_item_to_inventory_slot(
                            cid,
                            slot,
                            new_id,
                            NotificationParent::Tile(from_pos),
                        )?;
                        return Ok(new_id);
                    }
                    if let Some(dest_id) = self.get_player_inventory_item(cid, slot) {
                        if dest_id == item_id {
                            return Ok(item_id);
                        }
                        self.detach_item_from_tile(from_pos, item_id)?;
                        self.unequip_item_from_inventory_slot(
                            cid,
                            slot,
                            dest_id,
                            NotificationParent::Tile(from_pos),
                        )?;
                        self.internal_add_item_to_tile(from_pos, dest_id, flags)?;
                        self.equip_item_to_inventory_slot(
                            cid,
                            slot,
                            item_id,
                            NotificationParent::Tile(from_pos),
                        )?;
                        return Ok(item_id);
                    }
                    self.detach_item_from_tile(from_pos, item_id)?;
                    // 7.72 `Move`: `NotifyTrades(Obj)` after the removal is announced, before
                    // `MoveObject` (`operate.c:943-946`).
                    self.notify_trades(item_id);
                    self.equip_item_to_inventory_slot(
                        cid,
                        slot,
                        item_id,
                        NotificationParent::Tile(from_pos),
                    )?;
                    Ok(item_id)
                }
                (Cylinder::Inventory { player_id, slot }, Cylinder::Tile { pos: to_pos }) => {
                    let cid = *player_id;
                    let slot = *slot;
                    let to_pos = *to_pos;

                    if is_stackable && m_move < item_count {
                        return self.move_stack_part_to_tile(item_id, m_move, to_pos, flags);
                    }
                    // 7.72 `Move` (`operate.cc:1404-1458`): the emptied slot is announced,
                    // the object lands on the map, and only then does `NotifyCreature` send
                    // the player data with the new weight.
                    self.internal_remove_item_from_inventory_slot(cid, slot, item_id)?;
                    self.send_player_inventory_slot(cid, slot, None);
                    let added = self.internal_add_item_to_tile(to_pos, item_id, flags);
                    self.player_post_remove_notification(
                        cid,
                        item_id,
                        slot,
                        CylinderLink::Owner,
                        NotificationParent::Tile(to_pos),
                    );
                    added?;
                    Ok(item_id)
                }
                (
                    Cylinder::Inventory {
                        player_id: from_pid,
                        slot: from_slot,
                    },
                    Cylinder::Inventory {
                        player_id: to_pid,
                        slot: to_slot,
                    },
                ) => {
                    // `Game::internalMoveItem` inventory↔inventory — `game.cpp` ~1078 (Player cylinders).
                    if *from_pid != *to_pid {
                        return Err(ReturnValue::NotPossible);
                    }
                    let cid = *from_pid;
                    if *from_slot == *to_slot {
                        return Ok(item_id);
                    }
                    if is_stackable && m < item_count {
                        return Err(ReturnValue::NotPossible);
                    }
                    let dest_id = self.get_player_inventory_item(cid, *to_slot);
                    if let Some(did) = dest_id {
                        if did == item_id {
                            return Ok(item_id);
                        }
                        let dest_count = self.items.get(did).map_or(1, |i| u32::from(i.count));
                        let rv = self.player_query_add(cid, *from_slot, did, dest_count, flags);
                        rv?;
                        let idx_f = crate::inventory::slot_to_array_index(*from_slot)
                            .ok_or(ReturnValue::NotPossible)?;
                        let idx_t = crate::inventory::slot_to_array_index(*to_slot)
                            .ok_or(ReturnValue::NotPossible)?;
                        if let Some(p) = self.creatures.player_mut(cid) {
                            p.equipment_slots[idx_f] = Some(did);
                            p.equipment_slots[idx_t] = Some(item_id);
                        }
                        if let Some(item) = self.items.get_mut(item_id) {
                            item.parent = Some(crate::cylinder::Cylinder::Inventory {
                                player_id: cid,
                                slot: *to_slot,
                            });
                        }
                        if let Some(item) = self.items.get_mut(did) {
                            item.parent = Some(crate::cylinder::Cylinder::Inventory {
                                player_id: cid,
                                slot: *from_slot,
                            });
                        }
                        self.player_post_remove_notification(
                            cid,
                            item_id,
                            *from_slot,
                            CylinderLink::Owner,
                            NotificationParent::Player,
                        );
                        self.player_post_add_notification(
                            cid,
                            item_id,
                            *to_slot,
                            CylinderLink::Owner,
                            NotificationParent::Player,
                        );
                        self.player_post_remove_notification(
                            cid,
                            did,
                            *to_slot,
                            CylinderLink::Owner,
                            NotificationParent::Player,
                        );
                        self.player_post_add_notification(
                            cid,
                            did,
                            *from_slot,
                            CylinderLink::Owner,
                            NotificationParent::Player,
                        );
                        self.broadcast_player_inventory_slot(cid, *from_slot, Some(did));
                        self.broadcast_player_inventory_slot(cid, *to_slot, Some(item_id));
                        return Ok(item_id);
                    }
                    // 7.72 `Move` (`operate.cc:1404-1449`): both slots are announced, then
                    // `NotifyCreature` runs for the old and for the new body container.
                    self.internal_remove_item_from_inventory_slot(cid, *from_slot, item_id)?;
                    self.internal_add_item_to_inventory_slot(cid, *to_slot, item_id)?;
                    self.send_player_inventory_slot(cid, *from_slot, None);
                    self.send_player_inventory_slot(cid, *to_slot, Some(item_id));
                    self.player_post_remove_notification(
                        cid,
                        item_id,
                        *from_slot,
                        CylinderLink::Owner,
                        NotificationParent::Player,
                    );
                    self.player_post_add_notification(
                        cid,
                        item_id,
                        *to_slot,
                        CylinderLink::Owner,
                        NotificationParent::Player,
                    );
                    self.start_decay(item_id);
                    Ok(item_id)
                }
            }
        })()?;

        if let Some(actor) = acting_player
            && self.creatures.player(actor).is_some()
        {
            crate::lua::scope::fire_on_player_item_moved(
                self,
                actor,
                dest_id,
                m_move,
                from_cylinder,
                to_work,
            );
        }
        self.notify_trades(dest_id);
        // 772 `Move`: `if(ObjType.getFlag(CONTAINER)) CloseContainer(Obj, false)` before
        // `MovementEvent` (`operate.cc:1451-1453`).
        if acting_player.is_some() && self.container_registry.get(dest_id).is_some() {
            self.close_moved_container_772(dest_id);
        }
        self.fire_movement_event(dest_id);
        // 772 `Move` / `Merge`: `CollisionEvent` after `MovementEvent` and the remainder
        // update (`operate.cc:1455`, `:1541`).
        self.item_collision_772(dest_id);
        Ok(dest_id)
    }
}

#[cfg(test)]
#[path = "game_world_item_move_tests.rs"]
mod tests;
