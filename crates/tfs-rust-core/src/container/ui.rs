//! Container UI protocol (`0x6E`–`0x72`) — TFS-style domain, idiomatic Rust.
//! Domain: `src/protocolgame.cpp` `sendContainer` / `sendAddContainerItem` / `sendUpdateContainerItem`
//!         / `sendRemoveContainerItem` / `sendCloseContainer`.
//! 772 outcomes: `sending.cc:696-798` `SendContainer` / `SendChangeInContainer` / `SendDeleteInContainer`,
//!              `moveuse.cc:1536` `UseContainer`, `receiving.cc:609` `CUpContainer`,
//!              `operate.cc:128` `AnnounceChangedContainer` / `:1060` `CloseContainer`.

use std::collections::VecDeque;
use tfs_rust_common::ItemTypeId;

use tfs_rust_common::ConnId;
use tfs_rust_common::Position;
use tfs_rust_content::spell_rule::SpellRule;
use tfs_rust_net::codec::{ContainerOpenWire, ItemTemplateArgs, TextWindowWire};
use tfs_rust_net::outgoing_extra::send_close_container;

use crate::creature::CreatureKind;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::refused::LogRefused;
use crate::return_value::ReturnValue;
use crate::script_env::WriteWindow;
use crate::script_events::{creature_arg, item_arg};
use crate::walk::are_in_range_1_1_0;
use tfs_rust_common::script_event::{CreatureHook, EventArg};

/// One step of `CheckTopMultiuseObject` (`operate.cc:380`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum MultiuseHit {
    Ground(ItemTypeId),
    Item(ItemId),
    Creature(CreatureId),
}

struct MultiuseItemFlags {
    splash: bool,
    priority_low: bool,
    force_use: bool,
}

/// How to sync the client container window — `Player::onAddContainerItem` / full refresh (`player.cpp`).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum ContainerContentChange {
    /// Full `sendContainer` (0x6E) — open, seek, up, or unknown bulk change.
    #[default]
    FullRefresh,
    /// `sendAddContainerItem` (0x70) — new item at `slot` (visible index).
    Add { slot: u16 },
    /// `sendUpdateContainerItem` (0x71).
    Update { slot: u16 },
    /// `sendRemoveContainerItem` (0x72).
    Remove { slot: u16 },
}

impl GameWorld {
    /// Enqueue full `sendContainer` (0x6E) for one connection.
    // C++ ref: `protocolgame.cpp` `ProtocolGame::sendContainer`
    pub(crate) fn send_container_open_to_player(
        &mut self,
        conn_id: ConnId,
        viewer: CreatureId,
        client_cid: u8,
        container_item_id: ItemId,
        first_index: u16,
    ) {
        self.forget_browse_window(viewer, client_cid);
        let Some(bytes) =
            self.build_container_open_packet(viewer, client_cid, container_item_id, first_index)
        else {
            return;
        };
        self.enqueue_outgoing(conn_id, bytes);
    }

    /// Push 0x6E to every player that has `container_item_id` open (each with their own client cid).
    // C++ ref: `Player::onSendContainer` — refresh all viewers (`player.cpp`).
    pub(crate) fn refresh_container_ui_for_all_viewers(&mut self, container_item_id: ItemId) {
        let Some(cont) = self.container_registry.get(container_item_id) else {
            return;
        };
        let triples: Vec<(CreatureId, u8, u16)> = cont
            .open_by
            .iter()
            .filter_map(|&pl| {
                let client_cid = self
                    .container_registry
                    .get_cid_for_container(pl, container_item_id)?;
                let fi = self
                    .container_registry
                    .get_container_first_index(pl, client_cid)
                    .unwrap_or(0);
                Some((pl, client_cid, fi))
            })
            .collect();
        for (pl, client_cid, fi) in triples {
            let Some(conn) = self.conn_id_for_creature(pl) else {
                continue;
            };
            self.send_container_open_to_player(conn, pl, client_cid, container_item_id, fi);
        }
    }

    pub(crate) fn item_with_description_flag(&self, viewer: CreatureId) -> bool {
        self.creatures
            .get(viewer)
            .and_then(|k| match k {
                CreatureKind::Player(p) => Some(p.item_with_description()),
                CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
            })
            .unwrap_or(false)
    }

    /// Per-slot delta to one viewer (`0x70`/`0x71`/`0x72`).
    fn enqueue_container_slot_delta(
        &mut self,
        viewer: CreatureId,
        conn_id: ConnId,
        client_cid: u8,
        change: ContainerContentChange,
        container_item_id: ItemId,
    ) {
        if self.resend_paged_container(conn_id, viewer, client_cid, container_item_id) {
            return;
        }
        let with_desc = self.item_with_description_flag(viewer);
        match change {
            ContainerContentChange::FullRefresh => {}
            ContainerContentChange::Remove { slot } => {
                let pkt = self
                    .codec
                    .encode_remove_container_item(client_cid, slot)
                    .into_bytes();
                self.enqueue_outgoing(conn_id, pkt);
            }
            ContainerContentChange::Add { slot } => {
                self.enqueue_container_add_or_update_slot(
                    conn_id,
                    client_cid,
                    slot,
                    container_item_id,
                    with_desc,
                    true,
                );
            }
            ContainerContentChange::Update { slot } => {
                self.enqueue_container_add_or_update_slot(
                    conn_id,
                    client_cid,
                    slot,
                    container_item_id,
                    with_desc,
                    false,
                );
            }
        }
    }

    /// A window with pages is sent whole on a change: an object can move onto the page or off
    /// it. The page before is shown when the last object of the last one is gone.
    fn resend_paged_container(
        &mut self,
        conn_id: ConnId,
        viewer: CreatureId,
        client_cid: u8,
        container_item_id: ItemId,
    ) -> bool {
        let Some(c) = self.container_registry.get(container_item_id) else {
            return false;
        };
        if !c.pagination {
            return false;
        }
        let page = usize::try_from(c.capacity).unwrap_or(usize::MAX).max(1);
        let last_page = c.items.len().saturating_sub(1) / page * page;
        let first = self
            .container_registry
            .get_container_first_index(viewer, client_cid)
            .unwrap_or(0)
            .min(u16::try_from(last_page).unwrap_or(u16::MAX));
        let _ = self
            .container_registry
            .set_container_index(viewer, client_cid, first);
        self.send_container_open_to_player(conn_id, viewer, client_cid, container_item_id, first);
        true
    }

    fn enqueue_container_add_or_update_slot(
        &mut self,
        conn_id: ConnId,
        client_cid: u8,
        slot: u16,
        container_item_id: ItemId,
        with_desc: bool,
        is_add: bool,
    ) {
        let Some(iid) = self
            .container_registry
            .get(container_item_id)
            .and_then(|c| c.get_item(slot as usize))
        else {
            self.refresh_container_ui_for_all_viewers(container_item_id);
            return;
        };
        let Some(ch) = self.items.get(iid) else {
            self.refresh_container_ui_for_all_viewers(container_item_id);
            return;
        };
        let ch_sid = ch.item_type;
        if !self.items_db.items.contains_key(&ch_sid) {
            self.refresh_container_ui_for_all_viewers(container_item_id);
            return;
        }
        let ccid = self.items_db.wire_id_for_server(ch_sid);
        if ccid == 0 {
            self.refresh_container_ui_for_all_viewers(container_item_id);
            return;
        }
        let ccnt = self.item_wire_count(ch);
        let cstack = self.item_wire_has_count(ch_sid);
        let csplash = self.items_db.is_splash_or_fluid_for_server(ch_sid);
        let canim = self.items_db.is_animation_for_server(ch_sid);
        let args = ItemTemplateArgs {
            client_id: ccid,
            count: ccnt,
            stackable: cstack,
            is_splash_or_fluid: csplash,
            is_animation: canim,
            with_description: with_desc,
        };
        let pkt = if is_add {
            self.codec.encode_add_container_item(client_cid, slot, args)
        } else {
            self.codec
                .encode_update_container_item(client_cid, slot, args)
        };
        self.enqueue_outgoing(conn_id, pkt.into_bytes());
    }

    /// TFS `Player::autoCloseContainers` / visibility — close windows the player can no longer interact with.
    pub(crate) fn auto_close_containers_for_player(&mut self, viewer: CreatureId) {
        let entries = self.container_registry.open_container_entries(viewer);
        let to_close: Vec<u8> = entries
            .into_iter()
            .filter(|(_, root_id)| !self.player_may_view_open_container_window(viewer, *root_id))
            .map(|(ccid, _)| ccid)
            .collect();
        let Some(conn) = self.conn_id_for_creature(viewer) else {
            return;
        };
        for client_cid in to_close {
            let _ = self
                .container_registry
                .close_container_for_player(viewer, client_cid);
            self.send_close_container_packet(conn, client_cid);
        }
    }

    /// Close open windows whose chain includes `container_item_id` — `Player::autoCloseContainers` (`player.cpp`).
    pub(crate) fn auto_close_containers_for_container_item(
        &mut self,
        viewer: CreatureId,
        container_item_id: ItemId,
    ) {
        let entries = self.container_registry.open_container_entries(viewer);
        let to_close: Vec<u8> = entries
            .into_iter()
            .filter(|(_, root_id)| {
                *root_id == container_item_id
                    || self.container_registry.get(*root_id).is_some_and(|c| {
                        c.is_holding_item(&self.container_registry, container_item_id)
                    })
            })
            .map(|(ccid, _)| ccid)
            .collect();
        let Some(conn) = self.conn_id_for_creature(viewer) else {
            return;
        };
        for client_cid in to_close {
            let _ = self
                .container_registry
                .close_container_for_player(viewer, client_cid);
            self.send_close_container_packet(conn, client_cid);
        }
    }

    /// Whether `viewer` may keep a window open on `container_root` (held in inventory or adjacent map tile).
    // C++ ref: `Player::postAddNotification` walk check — `Position::areInRange<1,1,0>`
    // (`player.cpp` ~3117-3127). Depot lockers are per-player virtual containers with no
    // tile, so `getPosition()` returns nullptr_tile (0xFFFF,0xFFFF,0xFF) — always out of
    // range, so they close on walk (matches TFS).
    fn player_may_view_open_container_window(
        &self,
        viewer: CreatureId,
        container_root: ItemId,
    ) -> bool {
        let top = self.top_container_item_id(container_root);
        if self.player_holds_container_tree(viewer, top) {
            return true;
        }
        let Some(viewer_pos) = self.creatures.get(viewer).map(|k| k.position()) else {
            return false;
        };
        // O(1) via `Item.parent` — C++ `Thing::getPosition` / parent cylinder walk.
        // Never `map.find_item_position` here: that is a full-world tile scan and runs on
        // every player step while a ground corpse/container window is open (`walk/mod.rs`
        // → `auto_close_containers_for_player`).
        // Depot containers have no tile parent → `script_item_position` returns None → closed.
        if let Some(pos) = self.script_item_position(top) {
            return are_in_range_1_1_0(viewer_pos, pos);
        }
        false
    }

    /// If the open container chain is carried by a player, refresh weight/light/stats via TopParent notify.
    pub(crate) fn notify_container_owner_carry_weight(&mut self, container_item_id: ItemId) {
        let top = self.top_container_item_id(container_item_id);
        // The top container's parent link names its carrier. Only a top container with no
        // link at all is looked for, and then among the players, not every creature
        // in the world: this runs on each item put into or taken out of a container.
        let holders: Vec<(CreatureId, ItemId)> = match self.items.get(top).and_then(|i| i.parent) {
            Some(Cylinder::Inventory { player_id, .. }) => {
                if self.player_holds_container_tree(player_id, top) {
                    vec![(player_id, top)]
                } else {
                    Vec::new()
                }
            }
            Some(_) => Vec::new(),
            None => self
                .creatures
                .player_ids()
                .iter()
                .filter(|&&cid| self.player_holds_container_tree(cid, top))
                .map(|&cid| (cid, top))
                .collect(),
        };
        for (cid, root) in holders {
            self.notify_player_container_tree_changed(
                cid,
                root,
                container_item_id,
                true,
                crate::player_inventory_notifications::NotificationParent::Player,
            );
        }
    }

    /// An object as a container window lists it; `None` when the client has no such object.
    pub(crate) fn container_child_args(
        &self,
        item_id: ItemId,
        with_description: bool,
    ) -> Option<ItemTemplateArgs> {
        let item = self.items.get(item_id)?;
        let kind = item.item_type;
        self.items_db.items.get(&kind)?;
        let client_id = self.items_db.wire_id_for_server(kind);
        if client_id == 0 {
            return None;
        }
        let stackable = self.item_wire_has_count(kind);
        Some(ItemTemplateArgs {
            client_id,
            count: self.item_wire_count(item),
            stackable,
            is_splash_or_fluid: !stackable && self.items_db.is_splash_or_fluid_for_server(kind),
            is_animation: self.items_db.is_animation_for_server(kind),
            with_description,
        })
    }

    fn build_container_open_packet(
        &self,
        viewer: CreatureId,
        client_cid: u8,
        container_item_id: ItemId,
        first_index: u16,
    ) -> Option<Vec<u8>> {
        let cont = self.container_registry.get(container_item_id)?;
        let container_wrapped = self.items.get(container_item_id)?;
        let sid = container_wrapped.item_type;
        let it = self.items_db.items.get(&sid)?;
        let name = it.name.clone();
        if !self.items_db.items.contains_key(&sid) {
            return None;
        }
        let client_id_hdr = self.items_db.wire_id_for_server(sid);
        if client_id_hdr == 0 {
            return None;
        }
        let cnt = self.item_wire_count(container_wrapped);
        let stackable = self.item_wire_has_count(sid);
        let splash = self.items_db.is_splash_or_fluid_for_server(sid);
        let anim = self.items_db.is_animation_for_server(sid);
        let with_desc = self
            .creatures
            .get(viewer)
            .and_then(|k| match k {
                CreatureKind::Player(p) => Some(p.item_with_description()),
                CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
            })
            .unwrap_or(false);

        let capacity = cont.capacity.min(255) as u8;
        // 7.72 `SendContainer` (`sending.c`) sends the up arrow only when the container's parent
        // is neither a map container (tile) nor a body container (inventory slot):
        // `!Obj.getContainer().isMapContainer() && !Obj.getContainer().isBodyContainer()`.
        // So a bag on the ground or in a hand has no up arrow; only a bag inside a bag has one.
        let parent_cyl = self.resolve_item_parent_cylinder(container_item_id);
        // 10.98 goes up from a container on a field to the field (`browse_field.rs`).
        let has_parent = parent_cyl.is_some_and(|c| match c {
            Cylinder::Container { .. } => true,
            Cylinder::Tile { .. } => self.codec.caps().browse_field,
            Cylinder::Inventory { .. } => false,
        });
        let unlocked = cont.unlocked;
        let total_items = cont.items.len() as u16;
        let pagination = cont.pagination;
        let first = first_index.min(total_items);
        let remain = total_items.saturating_sub(first);
        let n_show = remain.min(u16::from(capacity)) as u8;

        let child_items: Vec<ItemId> = cont
            .items
            .iter()
            .skip(first as usize)
            .take(n_show as usize)
            .copied()
            .collect();

        let items: Vec<ItemTemplateArgs> = child_items
            .iter()
            .filter_map(|&iid| self.container_child_args(iid, with_desc))
            .collect();

        let wire = ContainerOpenWire {
            cid: client_cid,
            header_item: ItemTemplateArgs {
                client_id: client_id_hdr,
                count: cnt,
                stackable,
                is_splash_or_fluid: splash && !stackable,
                is_animation: anim,
                with_description: with_desc,
            },
            name,
            capacity,
            has_parent,
            unlocked,
            pagination,
            total_size: total_items,
            first_index: first,
            items,
        };
        Some(self.codec.encode_container_open(&wire).into_bytes())
    }

    /// After any change to container contents, sync clients (`0x6E` or per-slot `0x70`–`0x72`).
    pub(crate) fn notify_container_content_changed(
        &mut self,
        container_item_id: ItemId,
        change: ContainerContentChange,
    ) {
        self.announce_container_content_changed(container_item_id, change);
        self.notify_container_owner_carry_weight(container_item_id);
    }

    /// The container packets and the trade check of
    /// [`Self::notify_container_content_changed`], without the carrier's player data.
    /// For a caller that sends the player data itself, after its other announcements
    /// (7.72 `NotifyCreature` runs at the end of `Move` and `Merge`).
    pub(crate) fn announce_container_content_changed(
        &mut self,
        container_item_id: ItemId,
        change: ContainerContentChange,
    ) {
        match change {
            ContainerContentChange::FullRefresh => {
                self.refresh_container_ui_for_all_viewers(container_item_id);
            }
            ContainerContentChange::Add { .. }
            | ContainerContentChange::Update { .. }
            | ContainerContentChange::Remove { .. } => {
                let Some(cont) = self.container_registry.get(container_item_id) else {
                    return;
                };
                let viewers: Vec<CreatureId> = cont.open_by.clone();
                for pl in viewers {
                    let Some(client_cid) = self
                        .container_registry
                        .get_cid_for_container(pl, container_item_id)
                    else {
                        continue;
                    };
                    let Some(conn) = self.conn_id_for_creature(pl) else {
                        continue;
                    };
                    self.enqueue_container_slot_delta(
                        pl,
                        conn,
                        client_cid,
                        change,
                        container_item_id,
                    );
                }
            }
        }
        self.notify_trades_container_changed(container_item_id, change);
    }

    /// Batch front-slot removals for expiry `Empty` — one viewer clone, one carry-weight notify.
    ///
    /// Outcomes: decompile `Empty(Con, Remainder)` walks from front (`operate.cc`).
    pub(crate) fn notify_container_front_removals(
        &mut self,
        container_item_id: ItemId,
        remove_count: usize,
    ) {
        if remove_count == 0 {
            return;
        }
        let Some(cont) = self.container_registry.get(container_item_id) else {
            return;
        };
        let viewers: Vec<CreatureId> = cont.open_by.clone();
        let change = ContainerContentChange::Remove { slot: 0 };
        for pl in viewers {
            let Some(client_cid) = self
                .container_registry
                .get_cid_for_container(pl, container_item_id)
            else {
                continue;
            };
            let Some(conn) = self.conn_id_for_creature(pl) else {
                continue;
            };
            for _ in 0..remove_count {
                self.enqueue_container_slot_delta(pl, conn, client_cid, change, container_item_id);
            }
        }
        self.notify_container_owner_carry_weight(container_item_id);
    }

    /// Enqueue `sendCloseContainer` (0x6F) for one player.
    pub(crate) fn send_close_container_packet(&mut self, conn_id: ConnId, client_cid: u8) {
        self.enqueue_outgoing(conn_id, send_close_container(client_cid).into_bytes());
    }

    /// Resolve `UseItem` / look-ups: inventory slot (`0xFFFF` + slot in `y`).
    // C++ ref: `Game::internalGetCylinder` inventory branch (`game.cpp`).
    pub(crate) fn item_id_for_inventory_use(&self, cid: CreatureId, slot: u8) -> Option<ItemId> {
        self.get_player_inventory_item(cid, slot)
    }

    /// Resolve item on map tile for `UseItem` (`STACKPOS_USEITEM` / `Tile::getUseItem`).
    ///
    /// `stack_pos` is an index into the tile as *that viewer* was told it, so the walk has to
    /// use the same order the tile description and `0x6A` / `0x6C` used for them.
    // C++ ref: `Game::internalGetThing` + `Tile::getUseItem` (`game.cpp`, `tile.cpp`).
    pub(crate) fn item_id_for_tile_use(
        &self,
        cid: CreatureId,
        pos: Position,
        stack_pos: u8,
    ) -> Option<ItemId> {
        let tile = self.map.get_tile(pos)?;
        tile.item_id_for_use(
            stack_pos,
            self.uses_cip_map_order(cid),
            |item_id| self.item_is_cip_priority_bottom(item_id),
            |item_id| {
                self.items
                    .get(item_id)
                    .is_some_and(|i| self.items_db.is_container(i.item_type))
            },
        )
    }

    /// Items on `pos` in map-container chain order — the order 772 `GetObject` walks
    /// (`info.cc:412-419`) and the order the client stores the tile in.
    ///
    /// `PRIORITY_BOTTOM` downs (fields, pools) precede the always-on-top group; ordinary
    /// `PRIORITY_LOW` downs come last, newest first (`map.cc` `GetObjectPriority` /
    /// `PlaceObject`). Creatures are skipped — this yields items only.
    fn tile_items_in_chain_order(
        &self,
        pos: Position,
    ) -> Option<impl Iterator<Item = ItemId> + '_> {
        let body = self.map.get_tile(pos)?.body();
        let bottoms = body
            .down_items()
            .iter()
            .rev()
            .copied()
            .filter(|&id| self.item_is_cip_priority_bottom(id));
        let lows = body
            .down_items()
            .iter()
            .copied()
            .filter(|&id| !self.item_is_cip_priority_bottom(id));
        // 772 `GetFirstObject` walk starts at ground/bank (`info.cc:412-419`).
        // Water fishing is a ground-only tile; skipping `ground_item` left Lua `target` nil.
        Some(
            body.ground_item
                .into_iter()
                .chain(bottoms)
                .chain(body.top_items().iter().copied())
                .chain(lows),
        )
    }

    /// 772 `GetObject` map branch (`info.cc:412-419`): the client's `RNum` is never an index
    /// into the tile — the chain is walked from the head and matched on the client `TypeID`.
    /// Also the fallback when a `stack_pos` walk misses.
    pub(crate) fn find_tile_item_by_client_sprite(
        &self,
        pos: Position,
        sprite_id: u16,
    ) -> Option<ItemId> {
        self.tile_items_in_chain_order(pos)?
            .find(|&item_id| self.validate_item_sprite(item_id, sprite_id))
    }

    /// Match client sprite id to `ItemId` when multiple items could match (validates `sprite_id`).
    /// 7.72 `GetObject` compares the client's type with `getDisguise()` (`info.cc:412-427`).
    pub(crate) fn validate_item_sprite(&self, item_id: ItemId, sprite_id: u16) -> bool {
        let Some(item) = self.items.get(item_id) else {
            return false;
        };
        self.items_db.wire_id_for_server(item.item_type) == sprite_id
    }

    /// Resolve `Position` + stack to an item instance for `UseItem` / `UseItemEx`.
    // C++ ref: `Game::internalGetThing` (`game.cpp`).
    pub(crate) fn resolve_item_at_position(
        &self,
        cid: CreatureId,
        pos: Position,
        stack_pos: u8,
    ) -> Option<ItemId> {
        if pos.x != 0xFFFF {
            return self.item_id_for_tile_use(cid, pos, stack_pos);
        }
        if pos.y & 0x40 != 0 {
            let client_cid = (pos.y & 0x0F) as u8;
            if let Some(item) = self.browsed_item(cid, client_cid, pos.z) {
                return Some(item);
            }
            let slot = self
                .container_registry
                .place_of_window_slot(cid, client_cid, pos.z);
            let container_id = self
                .container_registry
                .get_container_by_cid(cid, client_cid)?;
            let co = self.container_registry.get(container_id)?;
            return co.items.get(slot).copied();
        }
        self.item_id_for_inventory_use(cid, pos.y as u8)
    }

    /// 772 `GetObject` (`info.cc:398-431`) — resolve a Use / Turn / MultiUse object reference
    /// from the wire triple (position, stackpos, client `TypeID`).
    ///
    /// On a map tile 772 matches the `TypeID` along the object chain and never treats `RNum`
    /// as an index (`info.cc:412-419`), so a real 7.72 client needs no stackpos agreement at
    /// all. TVP / OTClient / 1098 do send a meaningful stackpos, so they keep the TFS
    /// `Tile::getUseItem` walk and use the sprite scan only as a fallback.
    ///
    /// Does **not** resolve bare ground — ground has no SlotMap [`ItemId`]. Use
    /// [`Self::resolve_ground_use_type`] for `UseItem` on the bank / rope-hole floor.
    pub(crate) fn resolve_use_object(
        &self,
        cid: CreatureId,
        pos: Position,
        stack_pos: u8,
        sprite_id: u16,
    ) -> Option<ItemId> {
        if pos.x == 0xFFFF {
            if crate::lua::scope::is_hotkey_use_position(pos) {
                return self.resolve_hotkey_use_item(cid, sprite_id, stack_pos);
            }
            return self.resolve_item_at_position(cid, pos, stack_pos);
        }
        let resolved = if self.uses_cip_map_order(cid) {
            // The ground was named: what lies on it is not meant.
            let names_ground = self
                .resolve_ground_use_type(pos, stack_pos, sprite_id)
                .is_some();
            self.find_tile_item_by_client_sprite(pos, sprite_id)
                .or_else(|| {
                    (!names_ground)
                        .then(|| self.item_id_for_tile_use(cid, pos, stack_pos))
                        .flatten()
                })
        } else {
            self.item_id_for_tile_use(cid, pos, stack_pos)
                .or_else(|| self.find_tile_item_by_client_sprite(pos, sprite_id))
        };
        // 772 `CheckTopUseObject` (`operate.cc:344-377`): map Use Best stops on FORCEUSE.
        // Rewrite (don't reject) so OTC/1098 stackpos on a corpse still hits the ladder.
        if let Some(best) = self.tile_top_use_item(pos)
            && self.item_force_use(best)
            && resolved != Some(best)
        {
            return Some(best);
        }
        resolved
    }

    /// 772 `CheckTopMultiuseObject` (`operate.cc:380`).
    ///
    /// Use-with is refused unless the clicked object is the best object on that
    /// tile. A creature or a normal item stops the walk, so the ground under it
    /// cannot be used, except a rope spot. An unidentified click (rune floor aim) is allowed.
    pub(crate) fn multiuse_target_is_best(
        &self,
        target: crate::creature::todo::ActionObjectRef,
    ) -> bool {
        if target.pos.x == 0xFFFF {
            return true;
        }
        match (
            self.multiuse_clicked_hit(target),
            self.multiuse_best_hit(target.pos),
        ) {
            (Some(clicked), Some(best)) => clicked == best,
            _ => true,
        }
    }

    fn multiuse_clicked_hit(
        &self,
        target: crate::creature::todo::ActionObjectRef,
    ) -> Option<MultiuseHit> {
        if let Some(id) = target.creature_id {
            return Some(MultiuseHit::Creature(id));
        }
        if let Some(gt) =
            self.resolve_ground_use_type(target.pos, target.stack_pos, target.sprite_id)
        {
            return Some(MultiuseHit::Ground(ItemTypeId(gt)));
        }
        let id = self.find_tile_item_by_client_sprite(target.pos, target.sprite_id)?;
        let body = self.map.get_tile(target.pos)?.body();
        if body.ground_item == Some(id)
            && let Some(gt) = body.ground
        {
            return Some(MultiuseHit::Ground(gt));
        }
        Some(MultiuseHit::Item(id))
    }

    /// Ground, then bottoms and tops, then the first creature, else the first low item.
    /// A splash does not replace an earlier best. `FORCEUSE` or `PRIORITY_LOW` stops.
    fn multiuse_best_hit(&self, pos: Position) -> Option<MultiuseHit> {
        let (ground, ground_item, top_creature) = {
            let tile = self.map.get_tile(pos)?;
            let body = tile.body();
            (
                body.ground,
                body.ground_item,
                body.creatures().first().copied(),
            )
        };
        let mut best = ground.map(MultiuseHit::Ground);
        // Rope spots are the only grounds with `ForceUse` (`objects.srv` 386 and 421): the walk
        // stops there, so nothing on top blocks them. 7.4 differs (`rope_spot_740`).
        if self.is_rope_spot(pos) {
            return best;
        }
        let items: Vec<ItemId> = self.tile_items_in_chain_order(pos)?.collect();
        let mut low_at = None;
        for (idx, id) in items.iter().copied().enumerate() {
            if Some(id) == ground_item {
                continue;
            }
            let Some(flags) = self.multiuse_item_flags(id) else {
                continue;
            };
            if flags.priority_low {
                low_at = Some(idx);
                break;
            }
            if best.is_none() || !flags.splash {
                best = Some(MultiuseHit::Item(id));
            }
            if flags.force_use {
                return best;
            }
        }
        if let Some(cid) = top_creature {
            return Some(MultiuseHit::Creature(cid));
        }
        if let Some(start) = low_at {
            for id in items.into_iter().skip(start) {
                if Some(id) == ground_item {
                    continue;
                }
                let Some(flags) = self.multiuse_item_flags(id) else {
                    continue;
                };
                if best.is_none() || !flags.splash {
                    best = Some(MultiuseHit::Item(id));
                }
                if flags.force_use || flags.priority_low {
                    break;
                }
            }
        }
        best
    }

    fn multiuse_item_flags(&self, id: ItemId) -> Option<MultiuseItemFlags> {
        let it = self
            .items
            .get(id)
            .and_then(|i| self.items_db.items.get(&i.item_type))?;
        let splash = it.is_splash();
        Some(MultiuseItemFlags {
            splash,
            priority_low: !it.is_ground_tile() && !it.always_on_top() && !splash,
            force_use: it.force_use(),
        })
    }

    /// 772 `CheckTopUseObject` Best (`operate.cc:360-373`) — items only.
    fn tile_top_use_item(&self, pos: Position) -> Option<ItemId> {
        let mut best = None;
        for id in self.tile_items_in_chain_order(pos)? {
            let Some(it) = self
                .items
                .get(id)
                .and_then(|i| self.items_db.items.get(&i.item_type))
            else {
                continue;
            };
            if best.is_none() || !it.is_splash() {
                best = Some(id);
            }
            let priority_low = !it.is_ground_tile() && !it.always_on_top() && !it.is_splash();
            if it.force_use() || priority_low {
                break;
            }
        }
        best
    }

    /// 772 `CheckTopUseObject`: whether another loose object lies on `item_id`, which must be
    /// moved away first. 7.4 has no such rule, as for moves (`onlyTopItemMoves`).
    pub(crate) fn use_object_is_covered(&self, pos: Position, item_id: ItemId) -> bool {
        let loose = |id: ItemId| {
            self.items
                .get(id)
                .and_then(|i| self.items_db.items.get(&i.item_type))
                .is_some_and(|it| !it.is_ground_tile() && !it.always_on_top() && !it.is_splash())
        };
        self.mechanics.profile.only_top_item_moves
            && loose(item_id)
            && self
                .tile_top_use_item(pos)
                .is_some_and(|best| best != item_id && loose(best))
    }

    /// Whether `obj` names the ground of a field whose top use object is something else.
    pub(crate) fn ground_use_is_covered(
        &self,
        obj: crate::creature::todo::ActionObjectRef,
    ) -> bool {
        if self
            .resolve_ground_use_type(obj.pos, obj.stack_pos, obj.sprite_id)
            .is_none()
        {
            return false;
        }
        let ground_item = self
            .map
            .get_tile(obj.pos)
            .and_then(|t| t.body().ground_item);
        // With a ground that is no item, a splash can come out as the best.
        self.tile_top_use_item(obj.pos).is_some_and(|best| {
            Some(best) != ground_item
                && !self
                    .items
                    .get(best)
                    .and_then(|i| self.items_db.items.get(&i.item_type))
                    .is_some_and(|t| t.is_splash())
        })
    }

    fn item_force_use(&self, item_id: ItemId) -> bool {
        self.items
            .get(item_id)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            .is_some_and(|t| t.force_use())
    }

    /// Resolve bare **ground** for single-object Use (`CUseObject`).
    ///
    /// Ground type lives in `body.ground`; SlotMap id is `body.ground_item` when hydrated.
    /// Match is **TypeID-only** like 772
    /// `GetObject` (`info.cc:412–419`): walk would find the bank by `getDisguise() == Type`;
    /// `RNum` / stackpos is not an index. Wrong TypeID → `None` → enqueue `NotPossible`
    /// (no walk).
    pub(crate) fn resolve_ground_use_type(
        &self,
        pos: Position,
        _stack_pos: u8,
        sprite_id: u16,
    ) -> Option<u16> {
        if pos.x == 0xFFFF {
            return None;
        }
        let ground = self.map.get_tile(pos)?.body().ground?;
        if sprite_id == self.items_db.wire_id_for_server(ground) {
            return Some(ground.get());
        }
        None
    }

    /// C++ `Actions::internalUseItem` house door pre-check — `Door::canUse` (`actions.cpp` ~304,
    /// `house.cpp` ~535). Non-house tiles and non-door items pass. Deny → `NOTPOSSIBLE`
    /// ("Sorry, not possible.").
    pub(crate) fn house_door_can_use_or_deny(
        &self,
        cid: CreatureId,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        let item = self.items.get(item_id).ok_or(ReturnValue::NotPossible)?;
        let is_door = self
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(|t| t.is_door());
        if !is_door {
            return Ok(());
        }
        let Some(Cylinder::Tile { pos }) = item.parent else {
            return Ok(());
        };
        let house_id = match self.map.get_tile(pos) {
            Some(crate::tile::Tile::House(h)) => h.house_id,
            _ => return Ok(()), // Door without house → canUse true
        };
        let item_type = item.item_type;
        let door_id = item.attributes.as_ref().map_or(0, |a| a.get_door_id());
        if self.door_ids.is_name_door(item_type.get()) {
            return if crate::doors::name_door_allowed(self, cid, item_id) {
                Ok(())
            } else {
                Err(ReturnValue::NotPossible)
            };
        }
        let Some(CreatureKind::Player(p)) = self.creatures.get(cid) else {
            return Err(ReturnValue::NotPossible);
        };
        let can_edit = self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_CAN_EDIT_HOUSES);
        let visitor = crate::house::HouseVisitor::of(p);
        if self
            .houses
            .door_can_use(house_id, door_id, &visitor, can_edit)
        {
            Ok(())
        } else {
            Err(ReturnValue::NotPossible)
        }
    }

    /// F8 S5 — core use-item logic for the ToDo execute arm ([`execute_player_use`]).
    /// Skips the ready check + walk-to-reach (the ToDo arm handles adjacency via
    /// `Go`-prepend and timing via `Wait{100}` + `CalculateDelay`). C++ ref:
    /// `actions.cpp` container branch + `game.cpp` teleport-floor-use (`~2227`).
    pub(crate) fn player_use_item_core(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        item_id: ItemId,
        is_map_tile: bool,
        pos: Position,
        preferred_cid: Option<u8>,
    ) -> Result<(), ReturnValue> {
        // Native house door gate before Lua (`actions.cpp` `internalUseItem` → `Door::canUse`).
        self.house_door_can_use_or_deny(cid, item_id)?;

        // A script for this item goes first. What it returns false on is left to the rules below.
        let from = if is_map_tile {
            pos
        } else {
            self.script_item_position(item_id).unwrap_or(pos)
        };
        if crate::lua::scope::fire_on_use_action(
            self,
            cid,
            item_id,
            from,
            Some(item_id),
            None,
            from,
            crate::lua::scope::is_hotkey_use_position(pos),
        ) {
            return Ok(());
        }
        self.use_by_item_kind(conn_id, cid, item_id, preferred_cid)
    }

    /// The arms of 772 `Use` (`operate.c`) that go by the item itself: food, texts and
    /// containers. They take the item whether or not it was used on something.
    fn use_by_item_kind(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        item_id: ItemId,
        preferred_cid: Option<u8>,
    ) -> Result<(), ReturnValue> {
        // 772 `UseFood` (`moveuse.cc:1815-1848`) throws `FEDUP` into the use's `RESULT` catch.
        if let Some(nutrition) = self
            .items
            .get(item_id)
            .and_then(|i| self.tool_ids.foods.get(&i.item_type.get()).copied())
        {
            return self.use_food_772(cid, item_id, nutrition);
        }

        let item_type = self
            .items
            .get(item_id)
            .map_or(ItemTypeId(0), |i| i.item_type);
        if item_type.get() == crate::item::constants::ITEM_MARKET
            && self.codec.caps().market
            && self.is_market_of(cid, item_id)
        {
            self.player_enter_market(cid);
            return Ok(());
        }
        if self
            .items_db
            .items
            .get(&item_type)
            .is_some_and(|t| t.is_bed())
        {
            return self.player_use_bed_772(conn_id, cid, item_id);
        }
        if self
            .items_db
            .items
            .get(&item_type)
            .is_some_and(|t| t.can_read_text())
        {
            return self.player_open_text_window(conn_id, cid, item_id);
        }
        // 772 `Use` (`operate.cc:2520-2570`): an object no arm takes, a `USEEVENT` object no
        // moveuse rule takes (`UseObject`, `moveuse.cc:2229-2230`) included, throws
        // `NOTUSABLE` -> "You cannot use this object." through the ToDo catch.
        if !self.items_db.is_depot(item_type) && !self.items_db.is_openable_container(item_type) {
            return Err(ReturnValue::CannotUseThisObject);
        }
        self.try_open_container_for_item(conn_id, cid, item_id, preferred_cid);
        Ok(())
    }

    /// C++ `Actions::internalUseItem` readable arm — `actions.cpp` ~376–386.
    fn player_open_text_window(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        item_id: ItemId,
    ) -> Result<(), ReturnValue> {
        let (item_type, text, writer, written_unix, can_write, max_len) = {
            let item = self.items.get(item_id).ok_or(ReturnValue::NotPossible)?;
            let it = self
                .items_db
                .items
                .get(&item.item_type)
                .ok_or(ReturnValue::NotPossible)?;
            (
                item.item_type,
                item.text().to_string(),
                item.writer().to_string(),
                item.written_date(),
                // 7.72 `SendEditText`: a `WRITEONCE` object opens as writable even when
                // written; `EditText` refuses the second text.
                it.can_write_text || it.write_once,
                it.max_text_len,
            )
        };
        let writer = if self.mechanics.profile.hide_last_editor {
            String::new()
        } else {
            writer
        };
        // `800src/protocolgame.cpp` `sendTextWindow`: date string when client >= 790.
        let written_date = if self.codec.version().raw() >= 790 {
            crate::item::format_written_date(written_unix)
        } else {
            None
        };
        self.script_env.next_window_text_id = self.script_env.next_window_text_id.wrapping_add(1);
        let window_text_id = self.script_env.next_window_text_id;
        if can_write {
            self.script_env.write_windows.insert(
                cid,
                crate::script_env::WriteWindow {
                    window_id: window_text_id,
                    item_id,
                    max_len,
                },
            );
        } else {
            self.script_env.write_windows.remove(&cid);
        }
        let client_id = ItemTypeId(self.items_db.wire_id_for_server(item_type));
        let stackable = self.items_db.stackable_for_server(item_type);
        let splash = self.items_db.is_splash_or_fluid_for_server(item_type);
        let anim = self.items_db.is_animation_for_server(item_type);
        let msg = self.codec.encode_text_window(&TextWindowWire {
            window_text_id,
            item: ItemTemplateArgs {
                client_id: client_id.get(),
                count: 1,
                stackable,
                is_splash_or_fluid: splash && !stackable,
                is_animation: anim,
                with_description: false,
            },
            text,
            writer,
            written_date,
            can_write,
            max_text_len: max_len,
        });
        self.enqueue_encoded(conn_id, msg);
        Ok(())
    }

    /// 7.72 `CEditText` (`receiving.c`) and `EditText` (`operate.c`). The client names the
    /// object by the id its text window carried; an unknown id, a written `WRITEONCE`
    /// object or one out of reach is NOTACCESSIBLE ("Sorry, not possible."), a text of
    /// `MaxLength` or more is NOROOM. A changed text sets `TEXTSTRING` then `EDITOR`;
    /// each `Change` notifies a carrying player (`NotifyCreature`, player data).
    pub(crate) fn player_write_item(
        &mut self,
        cid: CreatureId,
        window_text_id: u32,
        new_text: String,
    ) -> Result<(), ReturnValue> {
        let (mut win, mut old_text, mut owner) =
            self.check_write_item(cid, window_text_id, &new_text)?;
        if self.has_creature_hook(CreatureHook::TextEdit, cid) {
            let args = [
                creature_arg(cid),
                item_arg(win.item_id),
                EventArg::Text(new_text.clone()),
            ];
            let refused = self
                .run_creature_hook(CreatureHook::TextEdit, cid, &args)
                .refuses();
            if refused {
                // TFS `setWriteItem(nullptr)`: nothing more is written through this window.
                if let Some(w) = self.script_env.write_windows.get(&cid)
                    && w.window_id == window_text_id
                {
                    self.script_env.write_windows.remove(&cid);
                }
                return Ok(());
            }
            (win, old_text, owner) = self.check_write_item(cid, window_text_id, &new_text)?;
        }
        if new_text == old_text {
            return Ok(());
        }
        let writer_name = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.base.name.clone(),
            _ => return Err(ReturnValue::NotPossible),
        };
        // 7.9: the text window shows the day of the last writing (TFS `Game::playerWriteItem`
        // `setDate(time(nullptr))`); 7.72 keeps only the editor.
        let written_at = (self.codec.version().raw() >= 790).then(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
        });
        if let Some(item) = self.items.get_mut(win.item_id) {
            item.set_text(new_text);
            item.set_writer(writer_name);
            if let Some(at) = written_at {
                item.set_written_date(at);
            }
        }
        if let Some(owner) = owner {
            self.send_player_stats(owner);
            self.send_player_stats(owner);
        }
        Ok(())
    }

    /// The checks of [`Self::player_write_item`]: the window, the text now on the item, and
    /// the player who carries it.
    fn check_write_item(
        &mut self,
        cid: CreatureId,
        window_text_id: u32,
        new_text: &str,
    ) -> Result<(WriteWindow, String, Option<CreatureId>), ReturnValue> {
        let Some(win) = self.script_env.write_windows.get(&cid).copied() else {
            return Err(ReturnValue::NotPossible);
        };
        if win.window_id != window_text_id {
            return Err(ReturnValue::NotPossible);
        }
        let Some(item) = self.items.get(win.item_id) else {
            self.script_env.write_windows.remove(&cid);
            return Err(ReturnValue::NotPossible);
        };
        let (write, write_once) = self
            .items_db
            .items
            .get(&item.item_type)
            .map_or((false, false), |t| (t.can_write_text, t.write_once));
        let old_text = item.text().to_string();
        if !write && !(write_once && old_text.is_empty()) {
            return Err(ReturnValue::NotPossible);
        }
        if new_text.len() >= usize::from(win.max_len) {
            return Err(ReturnValue::NotEnoughRoom);
        }
        // `ObjectAccessible(CreatureID, Obj, 1)`: carried by this player or within 1 field.
        let owner = self.item_owner(win.item_id);
        if owner.is_some_and(|o| o != cid) {
            return Err(ReturnValue::NotPossible);
        }
        if owner.is_none() {
            let (Some(item_pos), Some(player_pos)) = (
                self.script_item_position(win.item_id),
                self.creatures.get(cid).map(|k| k.position()),
            ) else {
                return Err(ReturnValue::NotPossible);
            };
            if !are_in_range_1_1_0(player_pos, item_pos) {
                return Err(ReturnValue::NotPossible);
            }
        }
        Ok((win, old_text, owner))
    }

    /// F8 S5 — core two-object use logic for the ToDo execute arm ([`execute_player_use`]).
    /// Skips the ready check + walk-to-reach (ToDo arm handles those). On success,
    /// sets multiuse exhaustion via `player_apply_multiuse_exhaust` (`cract.cc:765`).
    ///
    /// PC-3a Gap 6: if `item_id` is a registered rune, dispatch `onCastSpell` instead
    /// of container open (`spells.cpp` `RuneSpell::playerCastRune`).
    pub(crate) fn player_use_item_ex_core(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        item_id: ItemId,
        target: crate::creature::todo::ActionObjectRef,
        source_pos: Position,
        preferred_cid: Option<u8>,
    ) -> Result<(), ReturnValue> {
        let item_type = self
            .items
            .get(item_id)
            .map_or(ItemTypeId(0), |i| i.item_type);
        // Action `onUse` (`actions.cpp` `useItemEx` -> `executeUse`): a script for this item goes
        // first. What it returns false on is left to the rules below.
        let from = self
            .script_item_position(item_id)
            .unwrap_or_else(|| Position::new(0, 0, 0));
        let to = target.pos;
        let target_item =
            self.resolve_use_object(cid, target.pos, target.stack_pos, target.sprite_id);
        let target_creature = if target_item.is_none() {
            self.resolve_creature_at_action_target(cid, target)
        } else {
            None
        };
        if crate::lua::scope::fire_on_use_action(
            self,
            cid,
            item_id,
            from,
            target_item,
            target_creature,
            to,
            crate::lua::scope::is_hotkey_use_position(source_pos),
        ) {
            return Ok(());
        }
        if let Some(rune) = self.spells.runes_by_id.get(&item_type.get()).cloned() {
            return self.player_cast_rune(conn_id, cid, item_id, &rune, target);
        }
        // 7.72 `Use` key arm (`operate.cc:1709` `UseKeyDoor`): a key that does not match throws
        // into the use's `RESULT` catch.
        if let Some(result) = crate::doors::use_key_772(self, item_id, target_item, to) {
            return result;
        }
        // 7.72 tool `MultiUse` rules (`moveuse.cc:2234` `UseObjects`), for a tool whose script did
        // not call them.
        if self.tool_multiuse_772(cid, item_id, target_item) {
            return Ok(());
        }

        // `UseObjects` throws `NOTUSABLE` for a pair without a rule (`moveuse.c:1670`), but
        // food is eaten and a letter opened whatever it is used on.
        self.use_by_item_kind(conn_id, cid, item_id, preferred_cid)
    }

    /// Rune use-with → the rule its file names, else Lua `onCastSpell`.
    /// Pack: `RuneSpell::castSpell` / `playerCastRune` — `spells.cpp`.
    /// Corpus: `UseMagicItem` — `magic.cc:4059-4089` (target walk, `CheckRuneLevel`,
    /// `EarliestSpellTime`, aggressive PZ) then impact; no charge on pre-try fail.
    fn player_cast_rune(
        &mut self,
        _conn_id: ConnId,
        cid: CreatureId,
        item_id: ItemId,
        rune: &tfs_rust_content::spells::RuneSpellDef,
        target: crate::creature::todo::ActionObjectRef,
    ) -> Result<(), ReturnValue> {
        // `needTarget` → creature variant; else position (AoE / floor runes like GFB).
        // C++ `Spell::playerRuneCheck` — `spells.cpp:743-746`: miss → cancel + CONST_ME_POFF.
        // Cancel text is sent by `apply_todo_result_catch` on the ToDo path.
        let target_creature = if rune.need_target {
            self.resolve_rune_creature_at_action_target(cid, target, rune.is_aggressive)
        } else {
            None
        };
        // C++ `Spell::playerRuneSpellCheck` range arm (`spells.cpp:719–722`):
        // `range != -1 && !canThrowObjectTo(..., range, range)` → DESTINATIONOUTOFREACH.
        // `range > 0` only — Default/`-1` skip; Chebyshev ≤ range (LOS left for throw path).
        if rune.range > 0 {
            let Some(caster_pos) = self.creatures.get(cid).map(|k| k.position()) else {
                return Err(ReturnValue::NotPossible);
            };
            let to = target.pos;
            if to.x != 0xFFFF {
                let dx = (i32::from(caster_pos.x) - i32::from(to.x)).unsigned_abs();
                let dy = (i32::from(caster_pos.y) - i32::from(to.y)).unsigned_abs();
                if dx > rune.range as u32 || dy > rune.range as u32 {
                    if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
                        self.broadcast_magic_effect(pos, 3u8);
                    }
                    return Err(ReturnValue::DestinationOutOfReach);
                }
            }
        }

        // Pre-try gates — `UseMagicItem` `magic.cc:4085-4089`. No POFF / no consume.
        let flags = self.player_group_flags(cid);
        let ignore_spell_check = crate::player_flags::has_player_flag(
            flags,
            crate::player_flags::PLAYER_FLAG_IGNORE_SPELL_CHECK,
        );
        let no_exhaustion = crate::player_flags::has_player_flag(
            flags,
            crate::player_flags::PLAYER_FLAG_HAS_NO_EXHAUSTION,
        );
        let maglevel = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.skills.maglevel,
            _ => 0,
        };
        let required =
            crate::spell::required_rune_magic_level(rune.rune_magic_level, rune.magic_level);
        if !crate::spell::rune_magic_level_ok(maglevel, required, ignore_spell_check) {
            return Err(ReturnValue::NotRequiredLevelToUseRune);
        }
        // 8.x runes also name a level (`rune:level`); 7.72 runes leave it at 0.
        let level = self.creatures.player(cid).map_or(0, |p| p.level);
        if !ignore_spell_check && rune.level > 0 && level < rune.level as i32 {
            return Err(ReturnValue::NotEnoughLevel);
        }
        if !no_exhaustion {
            let server_ms = self.clock.server_ms;
            let spell_ready = if let Some(cooldown) = self.spell_cooldowns.of_rune(rune.rune_id) {
                self.spell_cooldown_over(cid, cooldown)
            } else if self.mechanics.profile.spell_groups {
                let group =
                    crate::game_world::chat::spell_exhaust_group(rune.group, rune.is_aggressive);
                self.spell_group_ready(cid, group, server_ms)
            } else {
                self.creatures
                    .get(cid)
                    .is_none_or(|k| k.base().spell_ready_at(server_ms))
            };
            if !spell_ready {
                return Err(ReturnValue::YouAreExhausted);
            }
        }
        // 8.4 Protector, Swift Foot and Sharpshooter forbid some runes while they last.
        if self.spell_buff_blocks(cid, rune.is_aggressive) {
            return Err(ReturnValue::NotPossible);
        }
        if rune.is_aggressive {
            let caster_pos = self.creatures.get(cid).map(|k| k.position());
            let dest_pos = target_creature
                .and_then(|tid| self.creatures.get(tid).map(|k| k.position()))
                .or_else(|| (target.pos.x != 0xFFFF).then_some(target.pos));
            let caster_pz = caster_pos
                .and_then(|p| self.map.get_tile(p))
                .is_some_and(|t| t.body().zone == tfs_rust_common::enums::ZoneType::Protection);
            let dest_pz = dest_pos
                .and_then(|p| self.map.get_tile(p))
                .is_some_and(|t| t.body().zone == tfs_rust_common::enums::ZoneType::Protection);
            if caster_pz || dest_pz {
                return Err(ReturnValue::ActionNotPermittedInProtectionZone);
            }
            // `magic.cc:4099-4101`: aggressive rune aimed at an inventory/container
            // object → NOROOM, outside the try (no POFF).
            if target.pos.x == 0xFFFF {
                return Err(ReturnValue::NotEnoughRoom);
            }
        }
        // 8.41 attack delay, 8.5 black skull, 8.53 stacking (`pvp_rules.rs`).
        if let Some(rv) = self.pvp_cast_refusal(
            cid,
            rune.is_aggressive,
            !rune.need_target,
            target_creature,
            &rune.name,
        ) {
            return Err(rv);
        }
        // NOCREATURE is thrown only after the pre-try gates (`magic.cc:4085-4107`).
        if rune.need_target && target_creature.is_none() {
            // The arm of a single-target damage rune rolls `ComputeDamage` (`magic.cc:776`)
            // before `Combat` finds there is no creature (`magic.cc:872`).
            if let Some(SpellRule::Damage(damage)) = &rune.rule
                && damage.radius.is_none()
            {
                let _ = self.parity_random(-damage.variation, damage.variation);
            }
            // `NOCREATURE` is thrown inside `UseMagicItem`'s own `try` (`magic.cc:4142`),
            // which answers with POFF and the result and returns: the use itself
            // succeeded, so the ToDo does not yield.
            self.rune_use_failed(cid, ReturnValue::CanOnlyUseThisRuneOnCreatures);
            return Ok(());
        }

        let target_pos = if target_creature.is_none() {
            Some((target.pos.x, target.pos.y, target.pos.z))
        } else {
            None
        };
        let ok = if let Some(rule) = &rune.rule {
            let dest_item =
                self.resolve_use_object(cid, target.pos, target.stack_pos, target.sprite_id);
            match self.cast_rune_rule_772(cid, rune, rule, target.pos, dest_item, target_creature) {
                Ok(()) => true,
                Err(rv) => {
                    self.rune_use_failed(cid, rv);
                    return Ok(());
                }
            }
        } else {
            self.script_env.rune_effect_exhaust = true;
            // `Heal(dest, ...)` heals this one creature, not everybody on its tile.
            self.script_env.combat_only_target = target_creature.filter(|_| !rune.is_aggressive);
            let ok = crate::lua::scope::fire_on_cast_rune(
                self,
                ItemTypeId(rune.rune_id),
                cid,
                target_creature,
                target_pos,
            );
            self.script_env.rune_effect_exhaust = false;
            self.script_env.combat_only_target = None;
            if std::mem::take(&mut self.script_env.heal_refused) {
                self.rune_use_failed(cid, ReturnValue::NotPossible);
                return Ok(());
            }
            ok
        };
        if !ok {
            if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
                self.broadcast_magic_effect(pos, 3u8);
            }
            return Err(ReturnValue::NotPossible);
        }
        // Consume one visible charge. 8.0 `multiCharge` is `item.count`.
        // TFS `transformItem` count-1, then the parent slot is resent.
        let spent = if let Some(item) = self.items.get_mut(item_id) {
            if item.count > 1 {
                item.count -= 1;
                // `Change(Obj, CHARGES, n - 1)` (`magic.cc:4057`): keep the charges
                // attribute in step with the count it mirrors.
                if item.charges() != 0 {
                    let left = item.count;
                    item.set_charges(left);
                }
                false
            } else {
                true
            }
        } else {
            false
        };
        if spent {
            self.remove_item_count(item_id, 1).log_refused();
        } else {
            self.rune_charges_changed(cid, item_id);
        }
        // 772 `UseMagicItem` — `BlockLogout(60, false)` when Aggressive, after
        // `DeleteRune` (`magic.cc:4340-4344`). PZ-entry lock only if combat damage hits
        // a player (`combat_execute_with_stimulus`).
        if rune.is_aggressive {
            self.player_block_logout_infight(cid, false);
        }
        self.player_apply_rune_exhaust(cid, rune);
        Ok(())
    }

    /// 7.72 `UseMagicItem` catch (`magic.cc:4329-4337`): POFF on the caster unless the
    /// result is `ERROR`, then the result text. `TCreature::Use` already set the multiuse
    /// time (`cract.cc:765`).
    fn rune_use_failed(&mut self, cid: CreatureId, result: ReturnValue) {
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, 3u8); // CONST_ME_POFF
        }
        if let Some(conn) = self.conn_for_creature(cid) {
            self.send_cancel_message(conn, result);
        }
    }

    /// 7.72 `DeleteRune` → `Change(Obj, CHARGES, n - 1)` (`magic.cc:4057`,
    /// `operate.cc:1660-1683`): charges are not an announced attribute, so the 772 client
    /// gets no object update; the owner gets `NotifyCreature` (`operate.cc:880`), which
    /// announces the light of a light-giving body object and sends player data. Newer
    /// clients show charges as a count, so they still get the slot.
    fn rune_charges_changed(&mut self, cid: CreatureId, item_id: ItemId) {
        if !matches!(self.codec, tfs_rust_net::Codec::V772(_)) {
            self.refresh_item_count_for_viewers(item_id);
        }
        let parent = self.resolve_item_parent_cylinder(item_id);
        let in_body = matches!(parent, Some(crate::cylinder::Cylinder::Inventory { .. }));
        let owned = in_body || self.item_owner(item_id).is_some_and(|owner| owner == cid);
        if !owned {
            return;
        }
        let item_type = self
            .items
            .get(item_id)
            .map_or(ItemTypeId(0), |i| i.item_type);
        let gives_light = self
            .items_db
            .items
            .get(&item_type)
            .is_some_and(|t| t.light_level > 0);
        if in_body && gives_light {
            self.change_creature_light(cid);
        }
        // 8.60 stackable runes weigh per rune, so the spent one leaves the load.
        if self
            .items_db
            .items
            .get(&item_type)
            .is_some_and(tfs_rust_content::otb::ItemType::stackable)
        {
            self.recompute_player_inventory_weight(cid);
        }
        self.send_player_stats(cid);
    }

    /// Resend the rune’s count byte after a charge is spent (`0x78` inventory,
    /// `0x71` container slot, or `0x6B` on a tile).
    pub(crate) fn refresh_item_count_for_viewers(&mut self, item_id: ItemId) {
        let Some(parent) = self.resolve_item_parent_cylinder(item_id) else {
            return;
        };
        match parent {
            crate::cylinder::Cylinder::Inventory { player_id, slot } => {
                self.broadcast_player_inventory_slot(player_id, slot, Some(item_id));
            }
            crate::cylinder::Cylinder::Container {
                item_id: container_id,
                ..
            } => {
                if let Some(slot) = self.get_thing_index_in_container(container_id, item_id) {
                    self.notify_container_content_changed(
                        container_id,
                        ContainerContentChange::Update { slot: slot as u16 },
                    );
                } else {
                    self.notify_container_content_changed(
                        container_id,
                        ContainerContentChange::FullRefresh,
                    );
                }
            }
            crate::cylinder::Cylinder::Tile { pos } => {
                let (tvp_stack_pos, cip_stack_pos) = self.item_stack_pos_pair(pos, item_id);
                if self
                    .map
                    .get_tile(pos)
                    .and_then(|t| t.get_item_stack_pos(item_id))
                    .is_some()
                {
                    self.broadcast_tile_item_update(pos, item_id, tvp_stack_pos, cip_stack_pos);
                }
            }
        }
    }

    /// 772 Use multiuse (+1000) always. `cooldownSpellTime` also bumps the spell clock.
    /// Damage and field effects bump it from `Combat` / `MassCombat` / `CreateField`.
    pub(crate) fn player_apply_rune_exhaust(
        &mut self,
        cid: CreatureId,
        rune: &tfs_rust_content::spells::RuneSpellDef,
    ) {
        self.player_apply_multiuse_exhaust(cid);
        if let Some(cooldown) = self.spell_cooldowns.of_rune(rune.rune_id).cloned() {
            self.start_spell_cooldown(cid, &cooldown);
        } else if self.mechanics.profile.spell_groups {
            // 8.1: a rune exhausts its group like a spell of the same kind.
            let group =
                crate::game_world::chat::spell_exhaust_group(rune.group, rune.is_aggressive);
            let ms = crate::game_world::chat::spell_group_exhaust_ms(
                rune.group,
                rune.group_cooldown,
                rune.is_aggressive,
            );
            self.player_apply_spell_group_exhaust(cid, group, ms);
            self.attack_spell_delays_swing(cid, group, ms);
        } else if rune.cooldown_spell_time {
            let delay = self.spell_exhaust_delay_ms(rune.cooldown);
            self.player_apply_spell_exhaust_ms(cid, delay);
        }
    }

    /// Resolve a creature at a use-with target (map tile stack or inventory skip).
    fn resolve_creature_at_action_target(
        &self,
        _caster: CreatureId,
        target: crate::creature::todo::ActionObjectRef,
    ) -> Option<CreatureId> {
        if target.pos.x == 0xFFFF {
            return None;
        }
        let tile = self.map.get_tile(target.pos)?;
        let body = tile.body();
        if body.creatures().is_empty() {
            return None;
        }
        body.creatures().first().copied()
    }

    /// Rune dest walk — `UseMagicItem` (`magic.cc:4059-4081`). Generic use-with stays `first()`.
    fn resolve_rune_creature_at_action_target(
        &self,
        caster: CreatureId,
        target: crate::creature::todo::ActionObjectRef,
        aggressive: bool,
    ) -> Option<CreatureId> {
        if target.pos.x == 0xFFFF {
            return None;
        }
        let tile = self.map.get_tile(target.pos)?;
        let creatures = tile.body().creatures();
        if aggressive {
            crate::spell::attack_rune_tile_target(caster, creatures)
        } else {
            crate::spell::healing_rune_tile_target(
                caster,
                creatures,
                target.creature_id,
                self.mechanics.profile.healing_runes_prefer_caster,
            )
        }
    }

    /// C++ `Actions::internalUseItem` container branch — toggle if already open; else `addContainer(index, ...)`.
    fn try_open_container_for_item(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        item_id: ItemId,
        preferred_cid: Option<u8>,
    ) {
        let item_type = self
            .items
            .get(item_id)
            .map_or(ItemTypeId(0), |i| i.item_type);
        if self.items_db.is_depot(item_type) {
            let fallback_town = self
                .creatures
                .get(cid)
                .and_then(|k| match k {
                    CreatureKind::Player(p) => Some(p.town_id),
                    CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
                })
                .unwrap_or(0);
            let depot_id = self.depot_id_from_locker_item(item_id, fallback_town);
            let Some(locker_id) = self.player_get_depot_locker(cid, depot_id) else {
                self.send_cancel_message(conn_id, ReturnValue::NotPossible);
                return;
            };
            // 7.72 loads the depot into the map's own locker (`LoadDepotBox(Con)`,
            // `moveuse.cc:509-534`), so the window shows the type that was used (3497-3500
            // face different ways; all hold 30).
            if let Some(locker) = self.items.get_mut(locker_id) {
                locker.item_type = item_type;
            }
            self.player_set_last_depot_id(cid, depot_id);
            if let Some(open_cid) = self
                .container_registry
                .get_cid_for_container(cid, locker_id)
            {
                let _ = self
                    .container_registry
                    .close_container_for_player(cid, open_cid);
                self.send_close_container_packet(conn_id, open_cid);
                return;
            }
            let mut reg = std::mem::take(&mut self.container_registry);
            self.ensure_container_registered_simple(&mut reg, locker_id, cid);
            self.container_registry = reg;
            let Some(client_cid) =
                self.container_registry
                    .add_container(cid, locker_id, preferred_cid, 0)
            else {
                self.send_cancel_message(conn_id, ReturnValue::NotPossible);
                return;
            };
            self.send_container_open_to_player(conn_id, cid, client_cid, locker_id, 0);
            return;
        }

        let Some(item) = self.items.get(item_id) else {
            self.send_cancel_message(conn_id, ReturnValue::NotPossible);
            return;
        };
        if !self.items_db.is_openable_container(item.item_type) {
            self.send_cancel_message(conn_id, ReturnValue::NotPossible);
            return;
        }

        if let Some(open_cid) = self.container_registry.get_cid_for_container(cid, item_id) {
            let _ = self
                .container_registry
                .close_container_for_player(cid, open_cid);
            self.send_close_container_packet(conn_id, open_cid);
            return;
        }

        // 7.8 loot protection and 8.53 stacking (`pvp_rules.rs`).
        if self.loot_protection_denies(cid, item_id) {
            self.send_cancel_message(conn_id, ReturnValue::YouAreNotTheOwner);
            return;
        }
        if self.player_too_crowded(cid) && self.item_is_corpse(item_id) {
            self.send_cancel_message(conn_id, ReturnValue::TooCrowded);
            return;
        }

        let mut reg = std::mem::take(&mut self.container_registry);
        self.ensure_container_registered_simple(&mut reg, item_id, cid);
        self.container_registry = reg;

        let Some(client_cid) =
            self.container_registry
                .add_container(cid, item_id, preferred_cid, 0)
        else {
            self.send_cancel_message(conn_id, ReturnValue::NotPossible);
            return;
        };
        self.send_container_open_to_player(conn_id, cid, client_cid, item_id, 0);
    }

    /// 7.72 `CCloseContainer` (`receiving.c`): any window up to 15 is cleared and its
    /// close packet sent, open or not.
    pub fn player_close_container(&mut self, conn_id: ConnId, cid: CreatureId, client_cid: u8) {
        if client_cid > 15 {
            return;
        }
        self.forget_browse_window(cid, client_cid);
        let _ = self
            .container_registry
            .close_container_for_player(cid, client_cid);
        self.send_close_container_packet(conn_id, client_cid);
    }

    /// `Game::playerMoveUpContainer` / up arrow — show parent bag or close when at the root.
    pub fn player_up_container(&mut self, conn_id: ConnId, cid: CreatureId, client_cid: u8) {
        let Some(current_id) = self
            .container_registry
            .get_container_by_cid(cid, client_cid)
        else {
            return;
        };
        // 772 `CUpContainer` (`receiving.cc:609`) walks up one cylinder. If the resolved parent is a
        // map tile or inventory slot (the root), the window is closed instead of opened.
        let parent_cyl = self.resolve_item_parent_cylinder(current_id);
        if self.codec.caps().browse_field
            && let Some(Cylinder::Tile { pos }) = parent_cyl
        {
            self.open_browse_window(cid, client_cid, pos);
            return;
        }
        let Some(Cylinder::Container {
            item_id: parent_id, ..
        }) = parent_cyl
        else {
            // `SetOpenContainer(Window, NONE)` then `SendCloseContainer`.
            let _ = self
                .container_registry
                .close_container_for_player(cid, client_cid);
            self.send_close_container_packet(conn_id, client_cid);
            return;
        };
        let mut reg = std::mem::take(&mut self.container_registry);
        self.ensure_container_registered_simple(&mut reg, parent_id, cid);
        self.container_registry = reg;

        let Some(_) = self
            .container_registry
            .add_container(cid, parent_id, Some(client_cid), 0)
        else {
            self.send_cancel_message(conn_id, ReturnValue::NotPossible);
            return;
        };
        self.send_container_open_to_player(conn_id, cid, client_cid, parent_id, 0);
    }

    /// `Game::playerUpdateContainer` — full refresh (`game.cpp`).
    pub fn player_update_container(&mut self, conn_id: ConnId, cid: CreatureId, client_cid: u8) {
        if self.seek_browse_window(cid, client_cid, None) {
            return;
        }
        let Some(root) = self
            .container_registry
            .get_container_by_cid(cid, client_cid)
        else {
            return;
        };
        let fi = self
            .container_registry
            .get_container_first_index(cid, client_cid)
            .unwrap_or(0);
        self.send_container_open_to_player(conn_id, cid, client_cid, root, fi);
    }

    /// `Game::playerSeekInContainer` — pagination (`game.cpp`).
    pub fn player_seek_in_container(
        &mut self,
        conn_id: ConnId,
        cid: CreatureId,
        client_cid: u8,
        first_index: u16,
    ) {
        if self.seek_browse_window(cid, client_cid, Some(first_index)) {
            return;
        }
        let Some(root) = self
            .container_registry
            .get_container_by_cid(cid, client_cid)
        else {
            return;
        };
        // Only the start of a page the container has.
        let is_page = self.container_registry.get(root).is_some_and(|c| {
            c.pagination
                && c.capacity != 0
                && u32::from(first_index).is_multiple_of(c.capacity)
                && usize::from(first_index) < c.items.len().max(1)
        });
        if !is_page {
            return;
        }
        let _ = self
            .container_registry
            .set_container_index(cid, client_cid, first_index);
        self.send_container_open_to_player(conn_id, cid, client_cid, root, first_index);
    }

    /// TFS `Player::autoOpenContainers` — after inventory loaded (`player.cpp`).
    pub(crate) fn auto_open_containers_on_login(&mut self, conn_id: ConnId, cid: CreatureId) {
        let equipment_roots: Vec<ItemId> = {
            let Some(p) = self.creatures.player(cid) else {
                return;
            };
            p.equipment_slots.iter().flatten().copied().collect()
        };
        let mut queue: VecDeque<ItemId> = VecDeque::new();
        for r in equipment_roots {
            if self
                .items_db
                .is_container(self.items.get(r).map_or(ItemTypeId(0), |i| i.item_type))
            {
                queue.push_back(r);
            }
        }
        while let Some(slot_item) = queue.pop_front() {
            let Some(item) = self.items.get(slot_item) else {
                continue;
            };
            if !self.items_db.is_container(item.item_type) {
                continue;
            }
            if let Some(c) = self.container_registry.get(slot_item) {
                for &ch in &c.items {
                    if self
                        .items_db
                        .is_container(self.items.get(ch).map_or(ItemTypeId(0), |i| i.item_type))
                    {
                        queue.push_back(ch);
                    }
                }
            }
            if !item
                .attributes
                .as_deref()
                .is_some_and(|a| a.has_auto_open())
            {
                continue;
            }
            let saved_cid = item.attributes.as_deref().map_or(0, |a| a.get_auto_open());
            if saved_cid >= crate::container::MAX_CONTAINER_WINDOWS {
                continue;
            }
            let mut reg = std::mem::take(&mut self.container_registry);
            self.ensure_container_registered_simple(&mut reg, slot_item, cid);
            self.container_registry = reg;
            let Some(ccid) =
                self.container_registry
                    .add_container(cid, slot_item, Some(saved_cid), 0)
            else {
                continue;
            };
            self.send_container_open_to_player(conn_id, cid, ccid, slot_item, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::container::Container;
    use crate::cylinder::Cylinder;
    use crate::item::Item;
    use crate::test_support::{insert_player, minimal_world, test_player};
    use crate::tile::{Tile, TileBody};
    use tfs_rust_common::ItemTypeId;
    use tfs_rust_common::{ConnId, Position};

    /// 772/TVP `operate.cc` and TFS 1.4.2 `player.cpp` ~3119 close a ground container when the
    /// viewer is no longer adjacent (`Position::areInRange<1,1,0>`). The viewport visibility
    /// check (`can_see_position`) was too permissive and kept windows open across the map.
    #[test]
    fn ground_container_closes_when_player_moves_away() {
        let mut world = minimal_world();
        let container_pos = Position::new(100, 100, 7);
        let adjacent_pos = Position::new(101, 100, 7);
        let far_pos = Position::new(103, 100, 7);

        // Place a walkable tile with a ground container.
        let container_item_id = world.items.insert(Item::new(1987, 1));
        world.items.get_mut(container_item_id).unwrap().parent =
            Some(Cylinder::Tile { pos: container_pos });
        world
            .container_registry
            .register(Container::new(container_item_id, 20));
        world.map.insert_tile(
            container_pos,
            Tile::Normal(TileBody {
                ground: Some(ItemTypeId(100)),

                ground_item: None,
                stacks: TileBody::stacks_from(vec![container_item_id], Vec::new(), Vec::new()),
                ..TileBody::new()
            }),
        );

        // Insert a player next to the container and open it.
        let cid = insert_player(&mut world, test_player("Hero", adjacent_pos));
        let conn = ConnId(0);
        world.register_conn_mapping(conn, cid);
        let ccid = world
            .container_registry
            .add_container(cid, container_item_id, Some(0), 0)
            .expect("open container");
        assert!(
            world
                .container_registry
                .open_container_entries(cid)
                .iter()
                .any(|(open_cid, root)| *open_cid == ccid && *root == container_item_id)
        );

        // Move two tiles away and run the auto-close sweep.
        world.creatures.get_mut(cid).unwrap().set_position(far_pos);
        world.auto_close_containers_for_player(cid);

        // The window should be closed.
        assert!(
            world
                .container_registry
                .open_container_entries(cid)
                .is_empty(),
            "ground container must close when player leaves adjacency"
        );
    }

    /// A ground container that is right under the player stays open.
    #[test]
    fn ground_container_stays_open_when_player_adjacent() {
        let mut world = minimal_world();
        let container_pos = Position::new(100, 100, 7);
        let adjacent_pos = Position::new(101, 100, 7);

        let container_item_id = world.items.insert(Item::new(1987, 1));
        world.items.get_mut(container_item_id).unwrap().parent =
            Some(Cylinder::Tile { pos: container_pos });
        world
            .container_registry
            .register(Container::new(container_item_id, 20));
        world.map.insert_tile(
            container_pos,
            Tile::Normal(TileBody {
                ground: Some(ItemTypeId(100)),

                ground_item: None,
                stacks: TileBody::stacks_from(vec![container_item_id], Vec::new(), Vec::new()),
                ..TileBody::new()
            }),
        );

        let cid = insert_player(&mut world, test_player("Hero", adjacent_pos));
        let conn = ConnId(0);
        world.register_conn_mapping(conn, cid);
        let ccid = world
            .container_registry
            .add_container(cid, container_item_id, Some(0), 0)
            .expect("open container");

        world.auto_close_containers_for_player(cid);

        assert!(
            world
                .container_registry
                .open_container_entries(cid)
                .iter()
                .any(|(open_cid, root)| *open_cid == ccid && *root == container_item_id),
            "ground container must stay open while player is adjacent"
        );
    }

    /// OTC/1098 stackpos on a corpse still Uses the FORCEUSE ladder (`operate.cc:344`).
    #[test]
    fn forceuse_ladder_wins_over_corpse_on_tile() {
        use std::sync::Arc;
        use tfs_rust_content::otb::ItemType;

        let mut world = crate::test_support::beat_driven_test_world();
        let mut db = (*world.items_db).clone();
        db.items.insert(
            ItemTypeId(1386),
            ItemType {
                id: 1386,
                server_id: 1386,
                client_id: 1386,
                flags: 1 << 13, // FLAG_ALWAYSONTOP
                force_use_override: Some(true),
                ..ItemType::default()
            },
        );
        db.items.insert(
            ItemTypeId(3128),
            ItemType {
                id: 3128,
                server_id: 3128,
                client_id: 3128,
                ..ItemType::default()
            },
        );
        world.items_db = Arc::new(db);

        let pos = Position::new(90, 90, 7);
        crate::test_support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
        let ladder = world.items.insert(Item::new_single(1386));
        world
            .internal_add_item_to_tile(pos, ladder, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("ladder");
        let corpse = world.items.insert(Item::new_single(3128));
        world
            .internal_add_item_to_tile(pos, corpse, crate::cylinder::CylinderFlags::NONE)
            .expect("corpse");

        let cid = insert_player(&mut world, test_player("Hero", pos));
        let resolved = world.resolve_use_object(cid, pos, 1, 3128);
        assert_eq!(resolved, Some(ladder));
    }

    #[test]
    /// 7.72 `CEditText` stores the text and the editor; it changes no object type.
    fn edit_text_keeps_the_object_type() {
        use std::sync::Arc;
        use tfs_rust_content::otb::ItemType;

        let mut world = crate::test_support::beat_driven_test_world();
        let mut db = (*world.items_db).clone();
        db.items.insert(
            ItemTypeId(1947),
            ItemType {
                id: 1947,
                server_id: 1947,
                client_id: 1947,
                can_write_text: true,
                can_read_text_override: Some(true),
                max_text_len: 512,
                write_once_item_id: 1954,
                ..ItemType::default()
            },
        );
        db.items.insert(
            ItemTypeId(1954),
            ItemType {
                id: 1954,
                server_id: 1954,
                client_id: 1954,
                ..ItemType::default()
            },
        );
        world.items_db = Arc::new(db);

        let pos = Position::new(91, 91, 7);
        crate::test_support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
        let paper = world.items.insert(Item::new_single(1947));
        world
            .internal_add_item_to_tile(pos, paper, crate::cylinder::CylinderFlags::NONE)
            .expect("paper");
        let cid = insert_player(&mut world, test_player("Hero", pos));
        world.script_env.write_windows.insert(
            cid,
            crate::script_env::WriteWindow {
                window_id: 1,
                item_id: paper,
                max_len: 512,
            },
        );
        world
            .player_write_item(cid, 1, "hello".into())
            .expect("write");
        assert_eq!(
            world.items.get(paper).map(|i| i.item_type),
            Some(ItemTypeId(1947))
        );
        assert_eq!(
            world.items.get(paper).map(|i| i.text().to_string()),
            Some("hello".into())
        );
    }

    /// The text window names the last editor (7.72 `SendEditText`, the last string); before 7.6
    /// it did not. The item keeps the name either way.
    #[test]
    fn the_text_window_names_the_last_editor_only_since_7_6() {
        use std::sync::Arc;
        use tfs_rust_content::otb::ItemType;

        for (hide, end) in [(true, &b"hello\0\0"[..]), (false, &b"hello\x03\0Bob"[..])] {
            let mut world = crate::test_support::beat_driven_test_world();
            world.mechanics.profile.hide_last_editor = hide;
            Arc::make_mut(&mut world.items_db).items.insert(
                ItemTypeId(2814),
                ItemType {
                    id: 2814,
                    server_id: 2814,
                    client_id: 2814,
                    can_write_text: true,
                    can_read_text_override: Some(true),
                    max_text_len: 1024,
                    ..ItemType::default()
                },
            );
            let pos = Position::new(91, 91, 7);
            crate::test_support::ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
            let mut paper = Item::new_single(2814);
            paper.set_text("hello");
            paper.set_writer("Bob");
            let paper = world.items.insert(paper);
            world
                .internal_add_item_to_tile(pos, paper, crate::cylinder::CylinderFlags::NONE)
                .expect("paper");
            let cid = insert_player(&mut world, test_player("Hero", pos));
            world.register_conn_mapping(ConnId(1), cid);
            world.sessions.outgoing.clear();
            world
                .player_open_text_window(ConnId(1), cid, paper)
                .expect("window");
            let window = world.sessions.outgoing[&ConnId(1)]
                .iter()
                .find(|p| p[0] == 0x96)
                .expect("text window");
            assert!(window.ends_with(end), "{window:?}");
            assert_eq!(world.items.get(paper).unwrap().writer(), "Bob");
        }
    }

    /// 772 type 1369 is "an archway" (`objects.srv`), no floor change: with no use rule
    /// `Use` throws `NOTUSABLE` (`operate.cc:2520-2570`) and the player stays put.
    #[test]
    fn using_an_archway_does_not_change_floor() {
        let mut world = crate::test_support::beat_driven_test_world();
        let pos = Position::new(90, 90, 7);
        let arch_pos = Position::new(91, 90, 7);
        for p in [
            pos,
            arch_pos,
            Position::new(91, 90, 8),
            Position::new(91, 91, 6),
        ] {
            crate::test_support::ensure_walkable_tile(&mut world.map, p, ItemTypeId(100));
        }
        let arch = world.items.insert(Item::new_single(1369));
        world
            .internal_add_item_to_tile(arch_pos, arch, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("archway");
        let cid = insert_player(&mut world, test_player("Hero", pos));
        world.map.register_creature_at(pos, cid);
        world.register_conn_mapping(ConnId(0), cid);

        assert_eq!(
            world.player_use_item_core(ConnId(0), cid, arch, true, arch_pos, None),
            Err(crate::return_value::ReturnValue::CannotUseThisObject)
        );
        assert_eq!(world.creatures.get(cid).map(|k| k.position()), Some(pos));
    }
}
