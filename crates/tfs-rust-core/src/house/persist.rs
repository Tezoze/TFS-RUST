//! House DB persist + offline rent/auction (boot and daily save).
//! C++ reference: `iomapserialize.cpp` `saveHouseInfo` / `saveHouseItems`;
//! corpus `ProcessHouses` (`houses.cc` ~1943).

use std::time::{SystemTime, UNIX_EPOCH};

use tfs_rust_common::error::Result;
use tfs_rust_db::{
    HouseInfoUpsert, HouseListRow, HouseOwnerRow, HouseStore, HouseWorldSave, ItemRecord,
    ItemStore, ItemTable,
};

use crate::game_world::GameWorld;
use crate::game_world::save::append_save_item_tree;
use crate::ids::ItemId;

use super::HouseManager;
use super::access::{GUEST_LIST, SUBOWNER_LIST};
use super::auction::{AuctionOutcome, decide_auction};
use super::depot_cash::{deduct_depot_records, depot_records_money};
use super::rent::{RentAction, decide_rent};
use tfs_rust_common::PlayerGuid;

pub(crate) fn unix_now() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs().min(u64::from(u32::MAX)) as u32)
}

impl HouseManager {
    pub fn apply_owner_row(&mut self, row: &HouseOwnerRow) {
        let id = row.id_u32();
        self.set_owner(id, PlayerGuid::new(row.owner_u32()));
        let rec = self
            .records
            .entry(id)
            .or_insert_with(|| super::House::new(id));
        rec.paid_until = row.paid;
        rec.warnings = row.warnings.max(0) as u32;
        rec.bid = row.bid.max(0) as u32;
        rec.bid_end = row.bid_end.max(0) as u32;
        rec.last_bid = row.last_bid.max(0) as u32;
        rec.highest_bidder = row.highest_bidder.max(0) as u32;
        if rec.name.is_empty() && !row.name.is_empty() {
            rec.name.clone_from(&row.name);
        }
        if rec.rent == 0 && row.rent > 0 {
            rec.rent = row.rent as u32;
        }
        if rec.town_id == 0 && row.town_id > 0 {
            rec.town_id = row.town_id as u32;
        }
        if rec.size == 0 && row.size > 0 {
            rec.size = row.size as u32;
        }
    }

    pub fn house_list_rows(&self) -> Vec<HouseListRow> {
        let mut rows = Vec::new();
        for (&id, access) in &self.houses {
            if !access.guest_list_raw.is_empty() {
                rows.push(HouseListRow::new(
                    id,
                    GUEST_LIST,
                    access.guest_list_raw.clone(),
                ));
            }
            if !access.subowner_list_raw.is_empty() {
                rows.push(HouseListRow::new(
                    id,
                    SUBOWNER_LIST,
                    access.subowner_list_raw.clone(),
                ));
            }
        }
        for (&(house_id, door_id), list) in &self.door_lists {
            if list.raw.is_empty() {
                continue;
            }
            rows.push(HouseListRow::new(
                house_id,
                u32::from(door_id),
                list.raw.clone(),
            ));
        }
        rows
    }

    pub fn house_info_upserts(&self) -> Vec<HouseInfoUpsert> {
        self.records
            .keys()
            .filter_map(|&id| self.house_info_upsert(id))
            .collect()
    }

    /// The `houses` row of one house as the world holds it now.
    pub(crate) fn house_info_upsert(&self, id: u32) -> Option<HouseInfoUpsert> {
        let rec = self.records.get(&id)?;
        let owner = self
            .houses
            .get(&id)
            .and_then(|a| a.owner_guid)
            .unwrap_or(PlayerGuid::new(0));
        Some(HouseInfoUpsert {
            id,
            owner: owner.get(),
            paid: rec.paid_until,
            warnings: rec.warnings as i32,
            name: rec.name.clone(),
            rent: rec.rent as i32,
            town_id: rec.town_id as i32,
            bid: rec.bid as i32,
            bid_end: rec.bid_end as i32,
            last_bid: rec.last_bid as i32,
            highest_bidder: rec.highest_bidder as i32,
            size: rec.size as i32,
            beds: rec.beds.len() as i32,
        })
    }
}

/// The items of a lost house on their way to the depot of an offline former owner.
struct OfflineDepotDump {
    guid: u32,
    town_id: u32,
    items: Vec<ItemId>,
    /// The depot's rows with the items added.
    rows: Vec<ItemRecord>,
}

impl GameWorld {
    /// Every house as of this game round (`IOMapSerialize::saveHouseItems` +
    /// `saveHouseInfo`), for one transaction.
    pub(crate) fn house_world_save(&self) -> HouseWorldSave {
        HouseWorldSave {
            tiles: self.encode_house_tile_store(),
            info: self.houses.house_info_upserts(),
            lists: self.houses.house_list_rows(),
        }
    }

    /// `IOMapSerialize::saveHouseItems` + `saveHouseInfo`, as one transaction.
    pub async fn save_houses(&self) -> Result<()> {
        self.save_houses_with_depots(&[]).await
    }

    /// `save_houses` plus the depots that took the items of lost houses, all in one
    /// transaction: an evicted item is never in the house rows and the depot rows at once.
    async fn save_houses_with_depots(&self, dumps: &[OfflineDepotDump]) -> Result<()> {
        let save = self.house_world_save();
        let depots: Vec<(u32, Vec<ItemRecord>)> =
            dumps.iter().map(|d| (d.guid, d.rows.clone())).collect();
        HouseStore::new(&self.save_db)
            .save_world(&save, &depots)
            .await?;
        Ok(())
    }

    /// Corpus `ProcessHouses`: online first, then offline depot rows, then persist.
    /// Daily / SIGINT always rewrite `tile_store` (furniture may have moved).
    pub async fn process_and_persist_houses(&mut self) -> Result<()> {
        self.process_and_persist_houses_inner(true).await
    }

    /// Boot: rent/auction only; skip `tile_store` rewrite unless a house mutated.
    pub async fn process_houses_at_boot(&mut self) -> Result<()> {
        self.process_and_persist_houses_inner(false).await
    }

    async fn process_and_persist_houses_inner(&mut self, force_save: bool) -> Result<()> {
        let now = unix_now();
        let period = self.house_rent_period_from_config();
        let grace = self.house_grace_secs_from_config();
        // 7.72 `ProcessHouses` (`houses.c:1584-1586`): `FinishAuctions`, then
        // `CollectRents`, which evicts (free accounts, deleted characters, ex-guild
        // leaders) before it collects any rent (`houses.c:973-1045`).
        //
        // The offline steps read and rewrite depots of characters that are not online.
        // Let every queued save land first, so they read the current rows and no queued
        // snapshot can overwrite a payment afterwards (audit M2).
        crate::persistence::player_save_queue::drain_player_save_queue(self).await;
        self.process_house_auctions_online(now, period);
        self.settle_offline_auctions(now).await?;
        self.run_house_policy_scan().await;
        self.process_house_rents_online(now, period, grace);
        self.collect_offline_rents(now, grace).await?;
        let dumps = self.prepare_offline_depot_dumps().await;
        if force_save || self.houses.persist_needed || !dumps.is_empty() {
            // Linked houses ride in queued player saves; let those land first so an
            // older house snapshot cannot overwrite this one.
            crate::persistence::player_save_queue::drain_player_save_queue(self).await;
            if let Err(e) = self.save_houses_with_depots(&dumps).await {
                // Nothing was written: keep the items for the next run.
                for d in dumps {
                    self.houses.pending_depot_dumps.insert(d.guid, d.items);
                    self.houses.pending_depot_town.insert(d.guid, d.town_id);
                }
                return Err(e);
            }
            for d in dumps {
                self.player_saves.note_direct_write(PlayerGuid::new(d.guid));
                self.items_pending_release.extend(d.items);
            }
            self.houses.persist_needed = false;
        }
        Ok(())
    }

    async fn settle_offline_auctions(&mut self, now: u32) -> Result<()> {
        for id in self.houses.list_ids() {
            self.settle_one_offline_auction(id, now).await?;
        }
        Ok(())
    }

    async fn collect_offline_rents(&mut self, now: u32, grace_secs: u32) -> Result<()> {
        for id in self.houses.list_ids() {
            self.collect_one_offline_rent(id, now, grace_secs).await?;
        }
        Ok(())
    }

    async fn settle_one_offline_auction(&mut self, id: u32, now: u32) -> Result<()> {
        let (owner, bid_end, bidder, bid, rent, town_id) = {
            let Some(rec) = self.houses.records.get(&id) else {
                return Ok(());
            };
            let owner = self
                .houses
                .houses
                .get(&id)
                .and_then(|a| a.owner_guid)
                .unwrap_or(PlayerGuid::new(0));
            (
                owner,
                rec.bid_end,
                rec.highest_bidder,
                rec.bid,
                rec.rent,
                rec.town_id,
            )
        };
        if self.player_by_guid.contains_key(&PlayerGuid::new(bidder)) {
            return Ok(());
        }
        match decide_auction(now, owner.get(), bid_end, bidder, bid, rent, 0) {
            AuctionOutcome::Skip => return Ok(()),
            AuctionOutcome::InsufficientFunds | AuctionOutcome::Award { .. } => {}
        }
        let db = self.save_db.clone();
        let mut rows = match ItemStore::new(&db)
            .load_items(bidder as i32, ItemTable::Depot)
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                // An unreadable depot is not an empty one: leave the auction for the
                // next run instead of failing the bid.
                tracing::warn!(house = id, bidder, error = %e, "auction depot load failed");
                return Ok(());
            }
        };
        let structure = self.mechanics.profile.depot_locker_structure;
        let cash = depot_records_money(&rows, structure, town_id);
        match decide_auction(now, owner.get(), bid_end, bidder, bid, rent, cash) {
            AuctionOutcome::Skip => Ok(()),
            AuctionOutcome::Award { cost } => {
                let winner = PlayerGuid::new(bidder);
                if deduct_depot_records(&mut rows, structure, town_id, cost)
                    && let Some(row) = self.houses.auction_award_row(id, winner, now)
                {
                    HouseStore::new(&db)
                        .pay_from_depot(bidder, &rows, &row)
                        .await?;
                    self.player_saves.note_direct_write(winner);
                    self.house_set_owner(id, winner, now);
                } else if let Some(rec) = self.houses.records.get_mut(&id) {
                    rec.clear_bid();
                    self.houses.mark_persist();
                }
                Ok(())
            }
            AuctionOutcome::InsufficientFunds => {
                if let Some(rec) = self.houses.records.get_mut(&id) {
                    rec.clear_bid();
                }
                self.houses.mark_persist();
                Ok(())
            }
        }
    }

    async fn collect_one_offline_rent(&mut self, id: u32, now: u32, grace_secs: u32) -> Result<()> {
        let (owner, paid, warnings, rent, town_id, name) = {
            let Some(rec) = self.houses.records.get(&id) else {
                return Ok(());
            };
            let owner = self
                .houses
                .houses
                .get(&id)
                .and_then(|a| a.owner_guid)
                .unwrap_or(PlayerGuid::new(0));
            if owner == PlayerGuid::new(0) {
                return Ok(());
            }
            (
                owner,
                rec.paid_until,
                rec.warnings,
                rec.rent,
                rec.town_id,
                rec.name.clone(),
            )
        };
        if self.player_by_guid.contains_key(&owner) {
            return Ok(());
        }
        match decide_rent(now, paid, warnings, rent, 0, grace_secs) {
            RentAction::Skip => return Ok(()),
            RentAction::Paid { .. } | RentAction::Warn { .. } | RentAction::Evict => {}
        }
        let db = self.save_db.clone();
        let mut rows = match ItemStore::new(&db)
            .load_items(owner.get() as i32, ItemTable::Depot)
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                // An unreadable depot is not an empty one: skip this house until the
                // next run instead of warning or evicting its owner.
                tracing::warn!(house = id, %owner, error = %e, "rent depot load failed");
                return Ok(());
            }
        };
        let structure = self.mechanics.profile.depot_locker_structure;
        let cash = depot_records_money(&rows, structure, town_id);
        match decide_rent(now, paid, warnings, rent, cash, grace_secs) {
            RentAction::Skip => Ok(()),
            RentAction::Paid { new_paid_until } => {
                if deduct_depot_records(&mut rows, structure, town_id, u64::from(rent))
                    && let Some(row) = self.houses.rent_paid_row(id, new_paid_until)
                {
                    HouseStore::new(&db)
                        .pay_from_depot(owner.get(), &rows, &row)
                        .await?;
                    self.player_saves.note_direct_write(owner);
                    if let Some(rec) = self.houses.records.get_mut(&id) {
                        rec.paid_until = new_paid_until;
                        rec.warnings = 0;
                    }
                    self.houses.mark_persist();
                }
                Ok(())
            }
            RentAction::Warn { days_left } => {
                self.house_deliver_letter(
                    owner,
                    town_id,
                    super::rent::rent_warning_letter(rent, &name, days_left),
                );
                if let Some(rec) = self.houses.records.get_mut(&id) {
                    rec.warnings = rec.warnings.saturating_add(1);
                }
                self.houses.mark_persist();
                Ok(())
            }
            RentAction::Evict => {
                self.house_set_owner(id, PlayerGuid::new(0), now);
                Ok(())
            }
        }
    }

    /// Hand the items of lost houses to their former owners: straight into the depot
    /// of an online one, and for an offline one the depot rows to write with the house
    /// save (`save_houses_with_depots`). Nothing is written here.
    async fn prepare_offline_depot_dumps(&mut self) -> Vec<OfflineDepotDump> {
        let dumps = std::mem::take(&mut self.houses.pending_depot_dumps);
        let towns = std::mem::take(&mut self.houses.pending_depot_town);
        let db = self.save_db.clone();
        let store = ItemStore::new(&db);
        let mut out = Vec::new();
        for (guid, items) in dumps {
            if items.is_empty() {
                continue;
            }
            let town_id = towns.get(&guid).copied().unwrap_or(1);
            if self.player_by_guid.contains_key(&PlayerGuid::new(guid)) {
                let _ =
                    self.apply_house_depot_dump_if_online(PlayerGuid::new(guid), items, town_id);
                continue;
            }
            let keep = |world: &mut Self, items: Vec<ItemId>| {
                world.houses.pending_depot_dumps.insert(guid, items);
                world.houses.pending_depot_town.insert(guid, town_id);
            };
            let mut rows = match store.load_items(guid as i32, ItemTable::Depot).await {
                Ok(rows) => rows,
                Err(e) => {
                    // Saving over a depot that could not be read would wipe it. Keep
                    // the dump for the next run.
                    tracing::warn!(guid, error = %e, "house depot dump: depot load failed");
                    keep(self, items);
                    continue;
                }
            };
            // 772 `SaveDepot` serializes locker children (`CleanHouse`); pid matches mail.
            let pid = crate::depot_append::depot_table_root_pid(
                self.mechanics.profile.depot_locker_structure,
                town_id,
            );
            let roots: Vec<(i32, ItemId)> = items.iter().copied().map(|id| (pid, id)).collect();
            let mut extra: Vec<ItemRecord> = Vec::new();
            if let Err(e) = append_save_item_tree(self, &roots, &mut extra) {
                tracing::warn!(guid, error = %e, "house depot dump serialize failed");
                keep(self, items);
                continue;
            }
            crate::depot_append::prepend_offset_records(&mut rows, extra);
            out.push(OfflineDepotDump {
                guid,
                town_id,
                items,
                rows,
            });
        }
        out
    }

    /// Live depot wins — skip the DB dump for an online guid (`player_by_guid`).
    pub(crate) fn apply_house_depot_dump_if_online(
        &mut self,
        guid: PlayerGuid,
        items: Vec<ItemId>,
        town_id: u32,
    ) -> bool {
        let Some(&cid) = self.player_by_guid.get(&guid) else {
            return false;
        };
        tracing::info!(%guid, "skipping house depot dump to DB — player online");
        for id in items {
            self.house_add_item_to_town_depot(cid, town_id, id);
        }
        true
    }
}
