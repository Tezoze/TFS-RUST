//! Mailbox delivery — 772 `SendMail` / `SendMails`.
//!
//! Corpus: `SendMail` / `SendMails` (`moveuse.cc:712-919`); Collision dat
//! `IsType(Obj1,3501|3508) -> SendMail(Obj2)`. 772 lands in the **locker**
//! (`Player->Depot` / `LoadDepotBox`) beside the chest, not inside it.
//! 1098 locker `queryAdd` blocks that; gated path still uses the town chest.

pub(crate) mod append_gate;
pub(crate) mod delivery;
pub(crate) mod state;

use slotmap::Key;
use tfs_rust_common::GameCommand;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;
use tfs_rust_db::player::PlayerStore;

use crate::container::ui::ContainerContentChange;
use crate::creature::CreatureKind;
use crate::cylinder::Cylinder;
use crate::formulas::DepotLockerStructure;
use crate::game_world::GameWorld;
use crate::ids::ItemId;
use crate::item::constants::{
    ITEM_LABEL, ITEM_LETTER, ITEM_LETTER_STAMPED, ITEM_PARCEL, ITEM_PARCEL_STAMPED,
};
use crate::mail::state::MailLookup;
use crate::refused::LogRefused;
use crate::tile::flags as tilestate;
use tfs_rust_common::PlayerGuid;

/// `strlen(Addressee) >= 30` (`moveuse.cc:761`).
const MAX_ADDRESSEE_BYTES: usize = 29;
const MESSAGE_INFO_DESCR: u8 = 0x16;
const NEW_MAIL: &str = "New mail has arrived.";

/// Parse line 1 (name) + line 2 (town) — `ReadLine` (`moveuse.cc:693-763`).
pub fn parse_mail_address(text: &str) -> Option<(String, String)> {
    let mut lines = text.split('\n').map(|l| l.trim().trim_end_matches('\r'));
    let addressee = lines.next().unwrap_or("").to_string();
    let town = lines.next().unwrap_or("").to_string();
    if addressee.is_empty() || town.is_empty() {
        return None;
    }
    if addressee.len() > MAX_ADDRESSEE_BYTES {
        return None;
    }
    Some((addressee, town))
}

fn is_new_letter(item_type: ItemTypeId) -> bool {
    item_type == ITEM_LETTER
}

fn is_new_parcel(item_type: ItemTypeId) -> bool {
    item_type == ITEM_PARCEL
}

impl GameWorld {
    /// Collision `SendMail(Obj2)` after an item lands on a mailbox tile.
    pub(crate) fn apply_mailbox_send(&mut self, pos: Position, item_id: ItemId) {
        let flags = self.map.get_tile(pos).map_or(0, |t| t.body().flags);
        if flags & tilestate::MAILBOX == 0 {
            return;
        }
        let Some(item) = self.items.get(item_id) else {
            return;
        };
        if self
            .items_db
            .items
            .get(&item.item_type)
            .is_some_and(|t| t.is_mailbox())
        {
            return;
        }
        // A lookup still running answers an earlier drop of this item.
        if let Some(running) = self.mail.lookups.get_mut(&item_id) {
            running.dropped_again = true;
        }
        let _ = self.send_mail(item_id);
    }

    /// `SendMail` (`moveuse.c:581-672`). Failures are silent — item stays.
    pub(crate) fn send_mail(&mut self, item_id: ItemId) -> bool {
        let Some((kind, text)) = self.mail_kind_and_text(item_id) else {
            return false;
        };
        let Some((addressee, town_name)) = parse_mail_address(&text) else {
            return false;
        };

        let Some(town_id) = self.depot_number_for_town(&town_name) else {
            return false;
        };
        if let Some(cid) = self.find_online_player_by_name(&addressee) {
            return self.deliver_mail_to_online(item_id, cid, town_id, kind);
        }
        if let Some(guid) = self.guid_from_name_cache(&addressee) {
            let to = MailRecipient::Offline(PlayerGuid::new(guid));
            return self.deliver_mail_to_saved_depot(item_id, to, town_id, kind);
        }
        self.start_mail_lookup(item_id, town_id, addressee);
        false
    }

    /// `GetCharacterID` result (`moveuse.c:620-623`): deliver the item if it still lies
    /// on the mailbox it was dropped on. An unknown name leaves it there untouched.
    pub(crate) fn apply_mail_lookup_finished(
        &mut self,
        item_ffi: u64,
        town_id: u32,
        guid: Option<PlayerGuid>,
    ) {
        let item_id = ItemId::from(slotmap::KeyData::from_ffi(item_ffi));
        let Some(lookup) = self.mail.lookups.remove(&item_id) else {
            return;
        };
        if lookup.dropped_again {
            // This result answers an earlier drop whose address may since have changed;
            // the latest drop's `SendMail` runs now instead.
            if self.item_still_on_mailbox(item_id) {
                let _ = self.send_mail(item_id);
            }
            return;
        }
        let Some(guid) = guid else {
            return;
        };
        // Taken off the box meanwhile: the drop it answered is over.
        if self.mail_tile_pos(item_id) != Some(lookup.pos) || !self.item_still_on_mailbox(item_id) {
            return;
        }
        let Some(kind) = self.mail_kind(item_id) else {
            return;
        };
        if let Some(&cid) = self.player_by_guid.get(&guid) {
            self.deliver_mail_to_online(item_id, cid, town_id, kind);
        } else {
            self.deliver_mail_to_saved_depot(item_id, MailRecipient::Offline(guid), town_id, kind);
        }
    }

    fn mail_kind(&self, item_id: ItemId) -> Option<MailKind> {
        let ty = self.items.get(item_id)?.item_type;
        if is_new_letter(ty) {
            Some(MailKind::Letter)
        } else if is_new_parcel(ty) {
            Some(MailKind::Parcel)
        } else {
            None
        }
    }

    fn mail_kind_and_text(&mut self, item_id: ItemId) -> Option<(MailKind, String)> {
        let ty = self.items.get(item_id)?.item_type;
        if is_new_letter(ty) {
            let text = self.items.get(item_id)?.text().to_string();
            return Some((MailKind::Letter, text));
        }
        if is_new_parcel(ty) {
            self.hydrate_container_if_needed(item_id);
            let label = self.parcel_label_text(item_id)?;
            return Some((MailKind::Parcel, label));
        }
        None
    }

    fn parcel_label_text(&self, parcel_id: ItemId) -> Option<String> {
        let children = self.container_registry.get(parcel_id)?.items.clone();
        for child in children {
            if self
                .items
                .get(child)
                .is_some_and(|i| i.item_type == ITEM_LABEL)
            {
                return Some(self.items.get(child)?.text().to_string());
            }
        }
        None
    }

    /// `GetDepotNumber` (`map.c:1052`): only the `map.dat` depot towns, compared
    /// case-insensitively; other map towns (Rookgaard, …) are not mail destinations.
    fn depot_number_for_town(&self, name: &str) -> Option<u32> {
        if !MAIL_DEPOT_TOWNS
            .iter()
            .any(|t| t.eq_ignore_ascii_case(name))
        {
            return None;
        }
        self.map
            .towns
            .iter()
            .find(|(_, t)| t.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| *id)
    }

    fn guid_from_name_cache(&self, name: &str) -> Option<u32> {
        if let Some(&g) = self.houses.name_to_guid.get(name) {
            return Some(g);
        }
        self.houses
            .name_to_guid
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, &g)| g)
    }

    fn item_still_on_mailbox(&self, item_id: ItemId) -> bool {
        self.mail_tile_pos(item_id).is_some_and(|pos| {
            self.map
                .get_tile(pos)
                .is_some_and(|t| t.body().flags & tilestate::MAILBOX != 0)
        })
    }

    /// `SendMail` (`moveuse.c:630-645`): "New mail has arrived." and a capacity-checked
    /// `Move` only when the player has this town's depot loaded
    /// (`Player->DepotNr == DepotNumber && Player->Depot != NONE`, i.e. standing on its
    /// depot switch), not when the locker window happens to be open.
    fn deliver_mail_to_online(
        &mut self,
        item_id: ItemId,
        cid: crate::ids::CreatureId,
        town_id: u32,
        kind: MailKind,
    ) -> bool {
        if let Some(pos) = self.mail_tile_pos(item_id) {
            let senders = self.unsaved_droppers_at(pos);
            if let Some(to) = self.player_guid_of(cid) {
                self.note_mail_delivery_for_save(&senders, to);
            }
        }
        if self.stepping_tiles.open_depot.get(&cid) == Some(&town_id) {
            self.deliver_mail_to_loaded_depot(item_id, cid, town_id, kind)
        } else {
            self.deliver_mail_to_saved_depot(item_id, MailRecipient::Online(cid), town_id, kind)
        }
    }

    /// Depot loaded (`moveuse.c:631-637`): `Move(0, Obj, Player->Depot)` then `Change` to
    /// the stamped type, so the locker window first gets the unstamped item, then its update.
    fn deliver_mail_to_loaded_depot(
        &mut self,
        item_id: ItemId,
        cid: crate::ids::CreatureId,
        town_id: u32,
        kind: MailKind,
    ) -> bool {
        // CONTAINERFULL keeps the mail on the box.
        if self.mail_destination_full(cid, town_id) {
            return false;
        }
        // `Move` announces the removal, then `CloseContainer(Obj, true)` (`operate.c:934`).
        if !self.take_mail_off_mailbox(item_id) {
            return false;
        }
        self.close_mail_windows(item_id);
        self.place_mail_in_depot(cid, town_id, item_id);
        self.stamp_mail(item_id, kind);
        self.send_text_message_to(cid, MESSAGE_INFO_DESCR, NEW_MAIL.to_string())
            .log_refused();
        true
    }

    /// Depot not loaded (`moveuse.c:647-671`): `Change` to the stamped type on the
    /// mailbox (its spectators see the update), `SaveObjects`, then `Delete`. The mail
    /// goes to the depot without a capacity check.
    fn deliver_mail_to_saved_depot(
        &mut self,
        item_id: ItemId,
        to: MailRecipient,
        town_id: u32,
        kind: MailKind,
    ) -> bool {
        let Some(pos) = self.mail_tile_pos(item_id) else {
            return false;
        };
        self.stamp_mail(item_id, kind);
        match to {
            MailRecipient::Online(cid) => {
                if !self.delete_mail_from_mailbox(item_id) {
                    return false;
                }
                self.place_mail_in_depot(cid, town_id, item_id);
            }
            MailRecipient::Offline(guid) => {
                // A parcel that cannot be written stays (stamped) on the box.
                let Some(records) = self.serialize_offline_mail(item_id, town_id) else {
                    return false;
                };
                let senders = self.unsaved_droppers_at(pos);
                if !self.delete_mail_from_mailbox(item_id) {
                    return false;
                }
                self.queue_offline_mail(item_id, guid, town_id, records, senders);
            }
        }
        true
    }

    /// `CloseContainer(Obj, true)` (`operate.c:711-738`): force-close every viewer's
    /// window on the parcel or on any container inside it (0x6F).
    fn close_mail_windows(&mut self, item_id: ItemId) {
        let mut stack = vec![item_id];
        while let Some(id) = stack.pop() {
            let Some(c) = self.container_registry.get(id) else {
                continue;
            };
            stack.extend(c.items.iter().copied());
            self.auto_close_all_containers_for_item(id);
        }
    }

    /// `Delete(Obj)` (`operate.c:1146`): `CloseContainer(Obj, true)` before the removal,
    /// so nothing can be taken out of the delivered parcel.
    fn delete_mail_from_mailbox(&mut self, item_id: ItemId) -> bool {
        self.close_mail_windows(item_id);
        self.take_mail_off_mailbox(item_id)
    }

    /// Take the item off its mailbox tile, keeping the instance (removal packet only).
    fn take_mail_off_mailbox(&mut self, item_id: ItemId) -> bool {
        self.mail_tile_pos(item_id)
            .is_some_and(|pos| self.detach_item_from_tile(pos, item_id).is_ok())
    }

    fn existing_depot_locker(&self, cid: crate::ids::CreatureId, town_id: u32) -> Option<ItemId> {
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => p.depot_lockers.get(&town_id).copied(),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    fn existing_depot_chest(&self, cid: crate::ids::CreatureId, town_id: u32) -> Option<ItemId> {
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => p.depot_chests.get(&town_id).copied(),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    fn mail_destination_full(&self, cid: crate::ids::CreatureId, town_id: u32) -> bool {
        match self.mechanics.profile.depot_locker_structure {
            DepotLockerStructure::ClassicDepotChest => self
                .existing_depot_locker(cid, town_id)
                .is_some_and(|id| self.container_is_slot_full(id)),
            DepotLockerStructure::TfsMarketInbox => self
                .existing_depot_chest(cid, town_id)
                .is_some_and(|id| self.container_is_slot_full(id)),
        }
    }

    /// 772: prepend into the locker. 1098: town chest (`queryAdd` rejects locker adds).
    pub(crate) fn place_mail_in_depot(
        &mut self,
        cid: crate::ids::CreatureId,
        town_id: u32,
        item_id: ItemId,
    ) {
        match self.mechanics.profile.depot_locker_structure {
            DepotLockerStructure::ClassicDepotChest => {
                let Some(locker) = self.player_get_depot_locker(cid, town_id) else {
                    return;
                };
                crate::house::add_to_container_front(self, locker, item_id);
                self.player_set_last_depot_id(cid, town_id);
                self.notify_container_content_changed(
                    locker,
                    ContainerContentChange::Add { slot: 0 },
                );
            }
            DepotLockerStructure::TfsMarketInbox => {
                self.house_add_item_to_town_depot(cid, town_id, item_id);
                self.player_set_last_depot_id(cid, town_id);
            }
        }
    }

    fn mail_tile_pos(&self, item_id: ItemId) -> Option<Position> {
        match self.items.get(item_id)?.parent {
            Some(Cylinder::Tile { pos }) => Some(pos),
            _ => None,
        }
    }

    /// `Change(Obj, LETTER_STAMPED | PARCEL_STAMPED, 0)` where the item lies now.
    fn stamp_mail(&mut self, item_id: ItemId, kind: MailKind) {
        let stamped = match kind {
            MailKind::Letter => ITEM_LETTER_STAMPED,
            MailKind::Parcel => ITEM_PARCEL_STAMPED,
        };
        self.change_item_type(item_id, stamped);
    }

    fn container_is_slot_full(&self, chest: ItemId) -> bool {
        self.container_registry
            .get(chest)
            .is_some_and(|c| c.items.len() as u32 >= c.capacity)
    }

    /// `GetCharacterID` (`moveuse.c:620-622`) off the game thread. The item stays on the
    /// mailbox meanwhile; [`Self::apply_mail_lookup_finished`] delivers it if it is still
    /// there.
    fn start_mail_lookup(&mut self, item_id: ItemId, town_id: u32, name: String) {
        let Some(pos) = self.mail_tile_pos(item_id) else {
            return;
        };
        let Some(tx) = self.scheduler.as_ref().map(|s| s.ctrl_sender()) else {
            return;
        };
        let Some(handle) = crate::io_runtime::io_handle() else {
            return;
        };
        // No window on the parcel may stay usable while it waits for delivery (the
        // delivery paths close them again).
        self.close_mail_windows(item_id);
        // One lookup per item: a running one sees the new drop and runs `SendMail` again.
        if self.mail.lookups.contains_key(&item_id) {
            return;
        }
        self.mail.lookups.insert(
            item_id,
            MailLookup {
                pos,
                dropped_again: false,
            },
        );
        let item_ffi = item_id.data().as_ffi();
        let db = self.db.clone();
        handle.spawn(async move {
            let found = PlayerStore::new(&db)
                .guid_and_name_by_name(&name)
                .await
                .ok()
                .flatten();
            let _ = tx.send(GameCommand::MailLookupFinished {
                item_id: item_ffi,
                town_id,
                guid: (found.map(|(g, _)| g)).map(PlayerGuid::new),
            });
        });
    }
}

/// `map.dat` `Depot = (N, "Town", …)` entries 0-8, the towns `GetDepotNumber` knows.
const MAIL_DEPOT_TOWNS: [&str; 9] = [
    "Thais",
    "Carlin",
    "Kazordoon",
    "Ab'Dendriel",
    "Edron",
    "Darashia",
    "Venore",
    "Ankrahmun",
    "Port Hope",
];

#[derive(Clone, Copy)]
enum MailKind {
    Letter,
    Parcel,
}

/// Addressee of mail going to the saved depot (`SendMails` / `LoadCharacterOrder`).
#[derive(Clone, Copy)]
enum MailRecipient {
    Online(crate::ids::CreatureId),
    Offline(PlayerGuid),
}

#[cfg(test)]
#[path = "mail_tests.rs"]
pub(crate) mod tests;
