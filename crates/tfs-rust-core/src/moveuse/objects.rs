//! Object helpers the moveuse ports share: event objects, the 7.72 tile object chain,
//! `GetFirstSpecObject`, `MoveAllObjects`, `MoveOneObject`, `CreateObject`, `ChangeObject`
//! and `Delete` (`moveuse.cc:374-617`, `operate.cc`).

use slotmap::{Key, KeyData};
use tfs_rust_common::Position;
use tfs_rust_lua::moveuse::{MoveUseObject, MoveUseObjects, MoveUseRef};

use crate::cylinder::{Cylinder, CylinderFlags};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};

/// An existing item or creature an event refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MoveUseThing {
    Item(ItemId),
    Creature(CreatureId),
}

impl MoveUseThing {
    pub(crate) fn to_object(self) -> MoveUseObject {
        match self {
            Self::Item(i) => MoveUseObject::Item(i.data().as_ffi()),
            Self::Creature(c) => MoveUseObject::Creature(c.data().as_ffi()),
        }
    }
}

/// `TYPEID_CREATURE_CONTAINER` (`objects.hh`): the type of every creature object.
pub(crate) const TYPEID_CREATURE: u16 = 99;

impl GameWorld {
    /// `GetEventObject`, `None` for `NONE` or an object that no longer exists.
    pub(crate) fn mu_object(
        &self,
        objects: &MoveUseObjects,
        r: MoveUseRef,
    ) -> Option<MoveUseThing> {
        self.mu_resolve(objects.get(r))
    }

    pub(crate) fn mu_resolve(&self, o: MoveUseObject) -> Option<MoveUseThing> {
        match o {
            MoveUseObject::None => None,
            MoveUseObject::Item(raw) => {
                let id = ItemId::from(KeyData::from_ffi(raw));
                self.items.get(id).map(|_| MoveUseThing::Item(id))
            }
            MoveUseObject::Creature(raw) => {
                let id = CreatureId::from(KeyData::from_ffi(raw));
                self.creatures.get(id).map(|_| MoveUseThing::Creature(id))
            }
        }
    }

    /// `getObjectType().TypeID`: an item's type, 99 for a creature.
    pub(crate) fn mu_type(&self, thing: MoveUseThing) -> u16 {
        match thing {
            MoveUseThing::Item(i) => self.items.get(i).map_or(0, |it| it.item_type),
            MoveUseThing::Creature(_) => TYPEID_CREATURE,
        }
    }

    /// `GetObjectCoordinates`: map position of the object, or of whoever carries it.
    pub(crate) fn mu_coordinates(&self, thing: MoveUseThing) -> Option<Position> {
        match thing {
            MoveUseThing::Item(i) => self.script_item_position(i),
            MoveUseThing::Creature(c) => self.creatures.get(c).map(|k| k.base().position),
        }
    }

    pub(crate) fn mu_player(&self, thing: Option<MoveUseThing>) -> Option<CreatureId> {
        match thing {
            Some(MoveUseThing::Creature(c)) if self.creatures.player(c).is_some() => Some(c),
            _ => None,
        }
    }

    /// The objects of the map container at `pos` in 7.72 chain order: ground, bottom
    /// items, top items, creatures, then low items newest first (`map.cc` `PlaceObject`;
    /// the same walk as [`GameWorld::top_move_object_772`]).
    pub(crate) fn mu_tile_chain(&self, pos: Position) -> Vec<MoveUseThing> {
        let Some(tile) = self.map.get_tile(pos) else {
            return Vec::new();
        };
        let body = tile.body();
        let mut out = Vec::new();
        if let Some(g) = body.ground_item {
            out.push(MoveUseThing::Item(g));
        }
        for &id in body.down_items().iter().rev() {
            if self.item_is_cip_priority_bottom(id) {
                out.push(MoveUseThing::Item(id));
            }
        }
        for &id in body.top_items() {
            out.push(MoveUseThing::Item(id));
        }
        for &c in body.creatures() {
            out.push(MoveUseThing::Creature(c));
        }
        for &id in body.down_items() {
            if !self.item_is_cip_priority_bottom(id) {
                out.push(MoveUseThing::Item(id));
            }
        }
        out
    }

    /// `GetFirstSpecObject(x,y,z,Type)` (`info.cc`): the first object of that type on the
    /// field, in chain order.
    pub(crate) fn mu_first_spec_object(&self, pos: Position, type_id: u16) -> Option<MoveUseThing> {
        self.mu_tile_chain(pos)
            .into_iter()
            .find(|&t| self.mu_type(t) == type_id)
    }

    /// The objects after `thing` in its field's chain (`Obj.getNextObject()` onwards). Empty
    /// when `thing` is not on the map.
    pub(crate) fn mu_objects_above(&self, thing: MoveUseThing) -> Vec<MoveUseThing> {
        let pos = match thing {
            MoveUseThing::Item(i) => match self.items.get(i).and_then(|it| it.parent) {
                Some(Cylinder::Tile { pos }) => pos,
                _ => return Vec::new(),
            },
            MoveUseThing::Creature(c) => match self.creatures.get(c) {
                Some(k) => k.base().position,
                None => return Vec::new(),
            },
        };
        let chain = self.mu_tile_chain(pos);
        match chain.iter().position(|&t| t == thing) {
            Some(i) => chain[i + 1..].to_vec(),
            None => Vec::new(),
        }
    }

    fn mu_item_flags(&self, item: ItemId) -> Option<(bool, bool, bool)> {
        let it = self.items_db.items.get(&self.items.get(item)?.item_type)?;
        // (LIQUIDPOOL, MAGICFIELD, UNMOVE)
        Some((it.is_splash(), it.is_magic_field(), !it.moveable()))
    }

    /// `MoveAllObjects(First, Dest, Exclude, MoveUnmovable)` (`moveuse.cc:505-535`) over
    /// `objects` in chain order: the last object moves first. Pools and fields are deleted.
    pub(crate) fn mu_move_all_objects(
        &mut self,
        objects: &[MoveUseThing],
        dest: Position,
        exclude: Option<MoveUseThing>,
        move_unmovable: bool,
    ) {
        if self.map.get_tile(dest).is_none() {
            tracing::warn!(?dest, "MoveAllObjects: destination is not a field");
            return;
        }
        for &thing in objects.iter().rev() {
            if Some(thing) == exclude || self.mu_resolve(thing.to_object()).is_none() {
                continue;
            }
            match thing {
                MoveUseThing::Creature(c) => {
                    self.mu_move_creature(c, dest);
                }
                MoveUseThing::Item(i) => {
                    let Some((pool, field, unmove)) = self.mu_item_flags(i) else {
                        continue;
                    };
                    if pool || field {
                        self.mu_delete(MoveUseThing::Item(i), -1);
                    } else if move_unmovable || !unmove {
                        self.mu_move_item(i, dest);
                    }
                }
            }
        }
    }

    /// `MoveOneObject(Obj, Con)` (`moveuse.cc:445-482`) to the field at `dest`.
    pub(crate) fn mu_move_one_object(&mut self, thing: MoveUseThing, dest: Position) {
        if self.map.get_tile(dest).is_none() {
            tracing::warn!(?dest, "MoveOneObject: destination is not a field");
            return;
        }
        match thing {
            MoveUseThing::Creature(c) => self.mu_move_creature(c, dest),
            MoveUseThing::Item(i) => {
                let Some((pool, field, _)) = self.mu_item_flags(i) else {
                    return;
                };
                if pool || field {
                    self.mu_delete(thing, -1);
                } else {
                    self.mu_move_item(i, dest);
                }
            }
        }
    }

    /// `Move(0, Creature, MapCon, -1, true, NONE)` (`operate.cc` Move): with no moving
    /// creature `CheckMapDestination` checks nothing, then `NotifyTurn`, `MoveObject`, the
    /// collision events and `NotifyGo`, the same tail as a push (`player_throw.rs`).
    pub(crate) fn mu_move_creature(&mut self, cid: CreatureId, dest: Position) {
        let Some(from) = self.creatures.get(cid).map(|k| k.position()) else {
            return;
        };
        if from == dest || self.map.get_tile(dest).is_none() {
            return;
        }
        let old_snap = crate::walk::capture_creature_stack_snapshot(self, from);
        let old_stack = self.creature_self_stack_at(cid, from);
        let dir = crate::walk::direction_from_positions(from, dest);
        if let Some(k) = self.creatures.get_mut(cid) {
            crate::walk::set_direction_from_step_for_kick(from, dest, k);
        }
        self.move_creature_on_map(cid, from, dest);
        let _ = self.apply_query_destination_chain(cid, dest);
        self.flush_pending_creature_step_events();
        let to = self
            .creatures
            .get(cid)
            .map(|k| k.position())
            .unwrap_or(dest);
        self.emit_player_relocate_self_packets(cid, from, to, old_stack);
        self.broadcast_spectator_move(cid, from, to, &old_snap);
        self.apply_notify_go_after_relocate(cid, from, to, dir, false);
    }

    /// `Move(0, Obj, MapCon, -1, true, NONE)` for an item, wherever it is.
    fn mu_move_item(&mut self, item: ItemId, dest: Position) {
        let Some(from) = self.resolve_or_repair_item_parent(item) else {
            return;
        };
        let count = self.items.get(item).map_or(1, |i| i.count.max(1));
        if let Err(rv) = self.internal_move_item(
            None,
            from,
            Cylinder::Tile { pos: dest },
            item,
            count,
            CylinderFlags::NO_LIMIT,
            None,
        ) {
            tracing::debug!(?rv, ?dest, "moveuse: move failed");
        }
    }

    /// `Delete(Obj, Count)` (`operate.cc:1696`): `-1` deletes the whole object, `1` one piece
    /// of a stack.
    pub(crate) fn mu_delete(&mut self, thing: MoveUseThing, count: i32) {
        match thing {
            MoveUseThing::Item(i) => {
                if let Err(e) = self.lua_script_item_remove(i.data().as_ffi(), count) {
                    tracing::debug!("moveuse: delete failed: {e}");
                }
            }
            MoveUseThing::Creature(_) => {
                tracing::warn!("moveuse: Delete on a creature");
            }
        }
    }

    /// `ChangeObject(Obj, NewType, Value)` (`moveuse.cc:401-443`) through `Change`
    /// (`operate.cc:1556-1660`): a stack is split first so one piece changes; type 0 deletes.
    pub(crate) fn mu_change(&mut self, thing: MoveUseThing, new_type: u16, value: i32) {
        let MoveUseThing::Item(item) = thing else {
            tracing::warn!("moveuse: Change on a creature");
            return;
        };
        if new_type == 0 {
            self.mu_delete(thing, -1);
            return;
        }
        let Some((old_type, count)) = self.items.get(item).map(|i| (i.item_type, i.count)) else {
            return;
        };
        let old_stack = self
            .items_db
            .items
            .get(&old_type)
            .is_some_and(|t| t.stackable());
        if old_stack && count > 1 && old_type != new_type {
            // Split: `Move(0, Obj, SplitDest, Amount - 1)` leaves one piece behind to change.
            if let Some(parent) = self.resolve_or_repair_item_parent(item) {
                let _ = self.internal_move_item(
                    None,
                    parent,
                    parent,
                    item,
                    count - 1,
                    CylinderFlags::NO_LIMIT,
                    Some(item),
                );
            }
        }
        let Some(new_it) = self.items_db.items.get(&new_type).cloned() else {
            return;
        };
        let old_it = self.items_db.items.get(&old_type).cloned();
        self.change_item_type(item, new_type);
        // `Change` stores `Value` in the attribute the new type gains (`operate.cc:1631-1653`).
        let gained = |f: fn(&tfs_rust_content::otb::ItemType) -> bool| {
            f(&new_it) && !old_it.as_ref().is_some_and(f)
        };
        if let Some(it) = self.items.get_mut(item) {
            let v = value.max(0) as u16;
            if gained(|t| t.stackable()) {
                it.count = v.max(1);
            } else if gained(|t| t.is_splash()) || gained(|t| t.is_fluid_container()) {
                it.set_fluid_type(v);
                it.count = v;
            } else if gained(|t| t.is_rune()) {
                it.set_charges(v);
                it.count = v.max(1);
            }
        }
    }

    /// `CreateObject(Con, Type, Value)` (`moveuse.cc:374-399`) in the container `near` is in:
    /// its field, its container, or its carrier's inventory; once more on the map if that
    /// container refuses.
    pub(crate) fn mu_create_near(
        &mut self,
        near: MoveUseThing,
        type_id: u16,
        value: i32,
    ) -> Option<MoveUseThing> {
        let parent = match near {
            MoveUseThing::Creature(c) => Cylinder::Tile {
                pos: self.creatures.get(c)?.base().position,
            },
            MoveUseThing::Item(i) => self.resolve_or_repair_item_parent(i)?,
        };
        let count = value.max(0) as u32;
        let created = match parent {
            Cylinder::Tile { pos } => return self.mu_create_on_map(pos, type_id, value),
            Cylinder::Container { item_id, .. } => self
                .lua_script_container_add_item(
                    item_id.data().as_ffi(),
                    type_id,
                    count.max(1),
                    -1,
                    0,
                )
                .ok()
                .flatten(),
            Cylinder::Inventory { player_id, .. } => self
                .lua_script_player_add_item_full(
                    player_id.data().as_ffi(),
                    type_id,
                    count.max(1),
                    value,
                    false,
                    0,
                )
                .ok()
                .flatten(),
        };
        if let Some(raw) = created {
            return self.mu_resolve(MoveUseObject::Item(raw));
        }
        let pos = self.mu_coordinates(near)?;
        self.mu_create_on_map(pos, type_id, value)
    }

    /// `CreateObject(GetMapContainer(x,y,z), Type, Value)`.
    pub(crate) fn mu_create_on_map(
        &mut self,
        pos: Position,
        type_id: u16,
        value: i32,
    ) -> Option<MoveUseThing> {
        let raw = self
            .lua_script_tile_add_item(
                pos.x,
                pos.y,
                pos.z,
                type_id,
                value.max(0) as u16,
                CylinderFlags::NO_LIMIT.bits,
            )
            .ok()
            .flatten()?;
        self.mu_resolve(MoveUseObject::Item(raw))
    }
}
