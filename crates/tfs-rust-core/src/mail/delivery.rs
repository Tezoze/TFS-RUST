//! Offline mailbox delivery — serialize now, prepend DB through the save queue, splice on login.
//!
//! C++ reference: `moveuse.cc:712-919` `SendMail` / `SendMails` (offline blob prepend).
//! Does **not** use `houses.pending_depot_dumps` (that map is house eviction / welcome letters).
//!
//! One outbox *queue* per guid (multiple letters accumulate). Each write is a job of the
//! player save queue, which runs one at a time, so overlapping load-append-save cannot
//! last-writer-wins. The job saves the senders in the same transaction: a crash leaves
//! the mail with the sender or with the recipient, never with both.
//! Failed appends stay queued for retry / login splice.
//! A confirmed write leaves the outbox at once: from then on the DB is the only copy,
//! and a login load that started before the write is loaded again
//! (`PlayerSaveQueue::note_direct_write`), so each mail lands in the depot once
//! (`SendMails`, `moveuse.c:679-725`, consumes each delayed mail once).

use tfs_rust_db::items::{ItemRecord, ItemTable};
use tfs_rust_db::player::LoadedPlayerData;

use crate::game_world::GameWorld;
use crate::game_world::save::append_save_item_tree;
use crate::ids::ItemId;
use crate::mail::append_gate::MailWrite;
use crate::persistence::house_save_links::SaveNode;
use crate::persistence::player_save_queue::LoginReload;
use tfs_rust_common::PlayerGuid;

const MAX_APPEND_FAILS: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MailPersistState {
    Queued,
    /// In the save queue, as this write.
    InFlight(u64),
}

/// One serialized letter/parcel waiting for DB ack and/or login splice.
#[derive(Debug, Clone)]
pub struct PendingMail {
    pub town_id: u32,
    /// For the inbox (Market goods), not for the depot of `town_id`.
    pub to_inbox: bool,
    pub records: Vec<ItemRecord>,
    pub item_ids: Vec<ItemId>,
    pub delivered_live: bool,
    pub(crate) persist: MailPersistState,
    /// Who had the mail and may not be saved without it yet.
    pub(crate) senders: Vec<SaveNode>,
}

/// Per-guid offline-mail queue.
#[derive(Debug, Default)]
pub struct MailOutbox {
    /// Mail not yet confirmed in the DB (queued, or its write in flight).
    pub pending: Vec<PendingMail>,
    fail_count: u8,
}

impl MailOutbox {
    fn has_inflight(&self) -> bool {
        self.pending
            .iter()
            .any(|p| matches!(p.persist, MailPersistState::InFlight(_)))
    }
}

impl GameWorld {
    /// `SaveObjects(Obj, Buffer, true)` (`moveuse.c:650`): the stamped mail tree as depot
    /// rows of `town_id`. `None` when it cannot be written.
    pub(crate) fn serialize_offline_mail(
        &self,
        item_id: ItemId,
        town_id: u32,
    ) -> Option<Vec<ItemRecord>> {
        let pid = crate::depot_append::depot_table_root_pid(
            self.mechanics.profile.depot_locker_structure,
            town_id,
        );
        let mut records: Vec<ItemRecord> = Vec::new();
        append_save_item_tree(self, &[(pid, item_id)], &mut records).ok()?;
        Some(records)
    }

    /// Queue the serialized mail (already off the mailbox) and spawn its DB append
    /// (`moveuse.c:652-657` `DelayedMail`).
    pub(crate) fn queue_offline_mail(
        &mut self,
        item_id: ItemId,
        guid: PlayerGuid,
        town_id: u32,
        records: Vec<ItemRecord>,
        senders: Vec<SaveNode>,
    ) {
        self.mail
            .outbox
            .entry(guid)
            .or_default()
            .pending
            .push(PendingMail {
                town_id,
                to_inbox: false,
                records,
                item_ids: vec![item_id],
                delivered_live: false,
                persist: MailPersistState::Queued,
                senders,
            });
        self.spawn_mail_append(guid);
    }

    /// The same for new things that go into the inbox. They have no other place yet.
    pub(crate) fn queue_offline_inbox(&mut self, guid: PlayerGuid, items: Vec<ItemId>) {
        let roots: Vec<(i32, ItemId)> = items.iter().map(|&item| (0, item)).collect();
        let mut records: Vec<ItemRecord> = Vec::new();
        if let Err(e) = append_save_item_tree(self, &roots, &mut records) {
            tracing::error!(%guid, ?e, "things for the inbox of a character cannot be written");
            self.items_pending_release.extend(items);
            return;
        }
        self.mail
            .outbox
            .entry(guid)
            .or_default()
            .pending
            .push(PendingMail {
                town_id: 0,
                to_inbox: true,
                records,
                item_ids: items,
                delivered_live: false,
                persist: MailPersistState::Queued,
                senders: Vec::new(),
            });
        self.spawn_mail_append(guid);
    }

    /// Defer only while a DB append is in flight: the load may have read the depot
    /// before or after that write, so it is loaded again once the write is confirmed.
    pub(crate) fn mail_login_should_defer(&self, guid: PlayerGuid) -> bool {
        if self.player_by_guid.contains_key(&guid) {
            return false;
        }
        self.mail
            .outbox
            .get(&guid)
            .is_some_and(|b| b.has_inflight())
    }

    /// Fresh login with no write in flight: every mail still in the outbox is missing
    /// from the DB, so splice it into the loaded depot (newest in front, as the DB write
    /// would have) and drop the outbox. Confirmed mail is already gone from the outbox.
    pub(crate) fn apply_outbox_to_loaded(
        &mut self,
        guid: PlayerGuid,
        loaded: &mut LoadedPlayerData,
    ) {
        let Some(outbox) = self.mail.outbox.get(&guid) else {
            return;
        };
        let mut senders = Vec::new();
        for pending in outbox.pending.iter().filter(|p| !p.delivered_live) {
            senders.extend(pending.senders.iter().copied());
            let table = if pending.to_inbox {
                &mut loaded.items.inbox
            } else {
                &mut loaded.items.depot
            };
            crate::depot_append::prepend_offset_records(table, pending.records.clone());
        }
        self.note_mail_delivery_for_save(&senders, guid);
        self.consume_mail_outbox(guid);
    }

    fn consume_mail_outbox(&mut self, guid: PlayerGuid) {
        if let Some(outbox) = self.mail.outbox.remove(&guid) {
            self.release_mail_items(outbox.pending);
        }
    }

    /// Free the detached item trees of mail whose only copy is now its serialized rows.
    fn release_mail_items(&mut self, mails: Vec<PendingMail>) {
        for pending in mails {
            if !pending.delivered_live {
                self.items_pending_release.extend(pending.item_ids);
            }
        }
    }

    /// TakeOver: live town depot wins; mark so ack does not splice a duplicate.
    pub(crate) fn deliver_pending_mail_live(
        &mut self,
        cid: crate::ids::CreatureId,
        guid: PlayerGuid,
    ) {
        let Some(outbox) = self.mail.outbox.get_mut(&guid) else {
            return;
        };
        let jobs: Vec<(Option<u32>, Vec<ItemId>)> = outbox
            .pending
            .iter_mut()
            .filter(|p| !p.delivered_live)
            .map(|p| {
                p.delivered_live = true;
                ((!p.to_inbox).then_some(p.town_id), p.item_ids.clone())
            })
            .collect();
        let inflight = outbox.has_inflight();
        for (town_id, ids) in jobs {
            for item_id in ids {
                match town_id {
                    Some(town_id) => self.place_mail_in_depot(cid, town_id, item_id),
                    None => self.place_in_inbox(cid, item_id),
                }
            }
        }
        if !inflight {
            self.consume_mail_outbox(guid);
        }
    }

    /// Ack of write number `write`; one already handled is ignored. On success the written mail leaves the outbox (the DB holds it
    /// now) and any login load that started earlier is made to load again.
    pub(crate) fn apply_mail_delivery_finished(&mut self, guid: PlayerGuid, write: u64, ok: bool) {
        let this_write = MailPersistState::InFlight(write);
        let Some(outbox) = self.mail.outbox.get_mut(&guid) else {
            return;
        };
        if !outbox.pending.iter().any(|p| p.persist == this_write) {
            return;
        }
        let mut written = Vec::new();
        if ok {
            outbox.fail_count = 0;
            let (done, rest) = std::mem::take(&mut outbox.pending)
                .into_iter()
                .partition(|p| p.persist == this_write);
            outbox.pending = rest;
            written = done;
        } else {
            outbox.fail_count = outbox.fail_count.saturating_add(1);
            for p in &mut outbox.pending {
                if p.persist == this_write {
                    p.persist = MailPersistState::Queued;
                }
            }
            tracing::warn!(
                %guid,
                fails = outbox.fail_count,
                "offline mail DB append failed"
            );
        }
        // Mail already placed in a live depot (TakeOver) is never written.
        outbox.pending.retain(|p| !p.delivered_live);
        if outbox.pending.is_empty() {
            self.mail.outbox.remove(&guid);
        }
        if ok {
            self.release_mail_items(written);
            self.player_saves.note_direct_write(guid);
        }
        self.spawn_mail_append(guid);
    }

    /// Hold a finished login load until this character's mail is written. Returns the
    /// connection of an earlier held login of the same character, which this one
    /// replaces: the caller must close it, or it would wait for ever.
    pub(crate) fn defer_login_for_mail(
        &mut self,
        guid: PlayerGuid,
        login: LoginReload,
    ) -> Option<tfs_rust_common::ConnId> {
        let conn_id = login.conn_id;
        self.mail
            .deferred_login
            .insert(guid, login)
            .map(|old| old.conn_id)
            .filter(|&old| old != conn_id)
    }

    /// After an ack, hand back a held login to load again if nothing is still in flight.
    pub(crate) fn take_deferred_login_if_mail_ready(
        &mut self,
        guid: PlayerGuid,
    ) -> Option<LoginReload> {
        if self.mail_login_should_defer(guid) || self.bank_login_should_defer(guid) {
            return None;
        }
        self.mail.deferred_login.remove(&guid)
    }

    /// Hand the queued mail of `guid` to the save queue: one transaction writes it into
    /// the recipient's rows and saves the senders without it.
    pub(super) fn spawn_mail_append(&mut self, guid: PlayerGuid) {
        if self.scheduler.is_none()
            || self.save_capture.is_some()
            || crate::io_runtime::io_handle().is_none()
        {
            return;
        }
        let Some(outbox) = self.mail.outbox.get_mut(&guid) else {
            return;
        };
        if outbox.fail_count >= MAX_APPEND_FAILS {
            return;
        }
        let mut started = Vec::new();
        // One table at a time: its write works or fails as a whole.
        for to_inbox in [false, true] {
            let write = self.mail.last_write + 1;
            let mut batch = Vec::new();
            let mut senders = Vec::new();
            for p in &mut outbox.pending {
                if p.persist == MailPersistState::Queued
                    && !p.delivered_live
                    && p.to_inbox == to_inbox
                {
                    crate::depot_append::prepend_offset_records(&mut batch, p.records.clone());
                    senders.extend(p.senders.iter().copied());
                    p.persist = MailPersistState::InFlight(write);
                }
            }
            if batch.is_empty() {
                continue;
            }
            self.mail.last_write = write;
            let table = if to_inbox {
                ItemTable::Inbox
            } else {
                ItemTable::Depot
            };
            started.push((senders, MailWrite::new(guid, write, table, batch)));
        }
        for (senders, mail) in started {
            self.queue_mail_save(&senders, mail);
        }
    }
}
