//! House policy evictions — 772 `ProcessRent` Evict* (`houses.cc:1139-1236`).
//!
//! Pack schema is TFS `houses` / `players` / `accounts` / `guilds` (no `HouseTransfers`).
//! `TransferHouses` stays AAC/`!sellhouse` trade. `StartAuctions` stays MyAAC (lesson 802).
//! Cadence is once per start (`InitHouses`), boot or in-process reboot; never on saves.

use tfs_rust_db::house::HouseStore;

use crate::game_world::GameWorld;
use tfs_rust_common::PlayerGuid;

impl GameWorld {
    /// Apply eviction list — skip if owner already changed.
    pub(crate) fn apply_house_policy_scan(&mut self, evict: Vec<(u32, u32)>) {
        let now = super::persist::unix_now();
        for (house_id, owner_guid) in evict {
            let current = self
                .houses
                .houses
                .get(&house_id)
                .and_then(|a| a.owner_guid)
                .unwrap_or(PlayerGuid::new(0));
            if current != PlayerGuid::new(owner_guid) || owner_guid == 0 {
                continue;
            }
            self.house_set_owner(house_id, PlayerGuid::new(0), now);
        }
    }

    /// `EvictFreeAccounts` / `EvictDeletedCharacters` / `EvictExGuildLeaders`.
    /// Called from `settle_houses` (boot or reboot), once per start.
    pub(crate) async fn run_house_policy_scan(&mut self) {
        let guild_halls: Vec<(u32, u32)> = self
            .houses
            .records
            .iter()
            .filter(|(_, rec)| rec.is_guild_hall)
            .filter_map(|(&id, _)| {
                let owner = self
                    .houses
                    .houses
                    .get(&id)
                    .and_then(|a| a.owner_guid)
                    .map_or(0, PlayerGuid::get);
                (owner != 0).then_some((id, owner))
            })
            .collect();
        let free_premium = self.config.get_bool("freePremium").unwrap_or(false);
        let store = HouseStore::new(&self.db);
        let mut evict = store
            .policy_eviction_rows(free_premium)
            .await
            .unwrap_or_default();
        if !guild_halls.is_empty() {
            match store.guild_leader_guids().await {
                Ok(leaders) => evict.extend(
                    guild_halls
                        .into_iter()
                        .filter(|(_, owner)| !leaders.contains(owner)),
                ),
                // An unreadable list is not an empty one: nobody loses a guild hall over it.
                Err(e) => tracing::warn!(error = %e, "guild leaders load failed"),
            }
        }
        if !evict.is_empty() {
            self.apply_house_policy_scan(evict);
        }
    }
}
