//! Player load/save aligned with TFS `IOLoginData::loadPlayer` / `savePlayer`.
// C++ reference: src/iologindata.cpp IOLoginData::{loadPlayer, savePlayer}
//
// SQL types: `schema.sql` / `migrations/20240101000000_tfs_142_baseline.sql` (`players`, `guild_membership`, …).

use crate::items::{ItemRecord, ItemStore, ItemTable};
use crate::pool::DbPool;
use sqlx::FromRow;
use tfs_rust_common::error::{Result, TfsRustError};

/// Full `players` row — Rust types match TFS 1.4.2 MariaDB column signedness/size.
#[derive(Debug, Clone, FromRow)]
pub struct PlayerRecord {
    pub id: i32,
    pub name: String,
    pub account_id: i32,
    pub group_id: i32,
    pub sex: i32,
    pub vocation: i32,
    pub experience: u64,
    pub level: i32,
    pub maglevel: i32,
    pub health: i32,
    pub healthmax: i32,
    pub blessings: i8,
    pub mana: i32,
    pub manamax: i32,
    pub manaspent: u64,
    pub soul: u32,
    pub lookbody: i32,
    pub lookfeet: i32,
    pub lookhead: i32,
    pub looklegs: i32,
    pub looktype: i32,
    pub lookaddons: i32,
    pub posx: i32,
    pub posy: i32,
    pub posz: i32,
    pub cap: i32,
    pub lastlogin: u64,
    pub lastlogout: u64,
    pub lastip: u32,
    pub conditions: Option<Vec<u8>>,
    pub skulltime: i64,
    /// 772 `MurderTimestamps` CSV — unix seconds, ≤20 entries.
    pub murder_timestamps: String,
    pub skull: i8,
    pub town_id: i32,
    pub balance: u64,
    pub offlinetraining_time: u16,
    pub offlinetraining_skill: i32,
    pub stamina: u16,
    pub skill_fist: u32,
    pub skill_fist_tries: u64,
    pub skill_club: u32,
    pub skill_club_tries: u64,
    pub skill_sword: u32,
    pub skill_sword_tries: u64,
    pub skill_axe: u32,
    pub skill_axe_tries: u64,
    pub skill_dist: u32,
    pub skill_dist_tries: u64,
    pub skill_shielding: u32,
    pub skill_shielding_tries: u64,
    pub skill_fishing: u32,
    pub skill_fishing_tries: u64,
    pub direction: u8,
    pub save: i8,
    pub onlinetime: i64,
    pub deletion: i64,
    /// 772 `SKILL_FED` `Cycle` — food-remaining rounds (`crskill.cc:220` `TimerValue`).
    /// `0` ⇒ skill inactive ⇒ no regen. Persisted across relogs (`crplayer.cc:2496`).
    /// TVP/TFS-1.4.2 do not track food; column defaults to `0`.
    pub food_remaining: i32,
    /// 772 `TSkillSoulpoints` Cycle — `crskill.cc` Save; load `crplayer.cc`.
    pub soul_cycle: i32,
    /// 772 `TSkillSoulpoints` Count — not CONDITION_SOUL.
    pub soul_count: i32,
    /// 772 `TSkillSoulpoints` MaxCount.
    pub soul_max_count: i32,
}

#[derive(Debug, Clone, FromRow)]
pub struct GuildMembershipRow {
    pub guild_id: i32,
    pub rank_id: i32,
    pub nick: String,
    pub guild_name: String,
    pub rank_name: String,
}

#[derive(Debug, Clone, Default)]
pub struct PlayerItemPayload {
    pub inventory: Vec<ItemRecord>,
    pub depot: Vec<ItemRecord>,
    pub inbox: Vec<ItemRecord>,
    pub store_inbox: Vec<ItemRecord>,
}

/// One row from `account_viplist` + friend name (`IOLoginData::getVIPEntries`).
#[derive(Debug, Clone)]
pub struct VipEntry {
    pub player_id: u32,
    pub name: String,
    pub description: String,
    pub icon: u32,
    pub notify: bool,
}

/// Everything `IOLoginData::loadPlayer` pulls from SQL for one character.
#[derive(Debug, Clone)]
pub struct LoadedPlayerData {
    pub player: PlayerRecord,
    /// `accounts.premium_ends_at` (unix seconds); used for `0x9F` basic data / premium checks.
    pub premium_ends_at: u32,
    /// `accounts.type` — account-level access tier (`enums.h:80-85`
    /// `ACCOUNT_TYPE_NORMAL=1` … `ACCOUNT_TYPE_GOD=6`). Loaded alongside
    /// `premium_ends_at` from the same `accounts` row (C++ `iologindata.cpp`
    /// `gameworldAuthentication` `SELECT … type … FROM accounts`).
    /// Defaults to `ACCOUNT_TYPE_NORMAL` (1) when the column is absent/NULL.
    pub account_type: u8,
    pub spells: Vec<String>,
    pub storage: Vec<(u32, i32)>,
    /// VIP list for `sendVIPEntries` / opcode `0xD2`.
    pub vip_list: Vec<VipEntry>,
    pub guild: Option<GuildMembershipRow>,
    pub items: PlayerItemPayload,
}

/// Payload for `IOLoginData::savePlayer` (guild/VIP are not written here — same as C++).
#[derive(Debug, Clone)]
pub struct PlayerSaveData {
    pub player: PlayerRecord,
    pub spells: Vec<String>,
    pub items: PlayerItemPayload,
    pub storage: Vec<(u32, i32)>,
    /// When `true`, skip depot `DELETE`/`INSERT` like `lastDepotId == -1` in C++.
    pub skip_depot_save: bool,
}

pub struct PlayerStore<'a> {
    pool: &'a DbPool,
}

impl<'a> PlayerStore<'a> {
    pub fn new(pool: &'a DbPool) -> Self {
        Self { pool }
    }

    /// Full load — C++ `IOLoginData::loadPlayer` (DB segments only; no `Player` object).
    pub async fn load_player_full(&self, name: &str) -> Result<Option<LoadedPlayerData>> {
        const SQL: &str = r#"SELECT id, name, account_id, group_id, sex, vocation, experience, level, maglevel,
            health, healthmax, blessings, mana, manamax, manaspent, soul,
            lookbody, lookfeet, lookhead, looklegs, looktype, lookaddons,
            posx, posy, posz, cap, lastlogin, lastlogout, lastip, conditions,
            skulltime, COALESCE(murder_timestamps, '') AS murder_timestamps, skull, town_id, balance, offlinetraining_time, offlinetraining_skill, stamina,
            skill_fist, skill_fist_tries, skill_club, skill_club_tries, skill_sword, skill_sword_tries,
            skill_axe, skill_axe_tries, skill_dist, skill_dist_tries, skill_shielding, skill_shielding_tries,
            skill_fishing, skill_fishing_tries, direction, save, onlinetime, deletion,
            food_remaining, soul_cycle, soul_count, soul_max_count
            FROM players WHERE name = ? AND deletion = 0"#;

        let Some(player) = self
            .pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                let name = name.to_string();
                async move {
                    sqlx::query_as::<_, PlayerRecord>(SQL)
                        .bind(&name)
                        .fetch_optional(&pool)
                        .await
                }
            })
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?
        else {
            return Ok(None);
        };

        let pid = player.id;
        let account_id = player.account_id;

        let (premium_ends_at, account_type): (u32, u8) = self
            .pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                async move {
                    // `accounts.premium_ends_at` is `INT UNSIGNED` in TFS 1.4.2 — not `BIGINT`.
                    // `accounts.type` is the account-level access tier (`enums.h:80-85`).
                    // C++ `iologindata.cpp` `gameworldAuthentication` selects both from the
                    // same `accounts` row — fold into one query to avoid a second round-trip.
                    let row: (Option<u32>, Option<i32>) =
                        sqlx::query_as("SELECT premium_ends_at, type FROM accounts WHERE id = ?")
                            .bind(account_id)
                            .fetch_one(&pool)
                            .await?;
                    let prem = row.0.unwrap_or(0);
                    // `accounts.type` defaults to `ACCOUNT_TYPE_NORMAL` (1) when NULL/absent
                    // (matches C++ `account_type_t::ACCOUNT_TYPE_NORMAL` fallback).
                    let atype = row.1.unwrap_or(1).clamp(0, i32::from(u8::MAX)) as u8;
                    Ok((prem, atype))
                }
            })
            .await?;

        let spells = self.load_spells(pid).await?;
        let storage = self.load_storage(pid).await?;
        let vip_list = self.load_vip_entries(account_id).await?;
        let guild = self.load_guild(pid).await?;

        let items = PlayerItemPayload {
            inventory: ItemStore::new(self.pool)
                .load_items(pid, ItemTable::Inventory)
                .await?,
            depot: ItemStore::new(self.pool)
                .load_items(pid, ItemTable::Depot)
                .await?,
            inbox: ItemStore::new(self.pool)
                .load_items(pid, ItemTable::Inbox)
                .await?,
            store_inbox: ItemStore::new(self.pool)
                .load_items(pid, ItemTable::StoreInbox)
                .await?,
        };

        Ok(Some(LoadedPlayerData {
            player,
            premium_ends_at,
            account_type,
            spells,
            storage,
            vip_list,
            guild,
            items,
        }))
    }

    async fn load_spells(&self, player_id: i32) -> Result<Vec<String>> {
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                async move {
                    sqlx::query_scalar::<_, String>(
                        "SELECT name FROM player_spells WHERE player_id = ?",
                    )
                    .bind(player_id)
                    .fetch_all(&pool)
                    .await
                }
            })
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))
    }

    async fn load_storage(&self, player_id: i32) -> Result<Vec<(u32, i32)>> {
        #[derive(FromRow)]
        struct Row {
            key: u32,
            value: i32,
        }
        let rows = self
            .pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                async move {
                    sqlx::query_as::<_, Row>(
                        "SELECT `key`, `value` FROM player_storage WHERE player_id = ?",
                    )
                    .bind(player_id)
                    .fetch_all(&pool)
                    .await
                }
            })
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        Ok(rows.into_iter().map(|r| (r.key, r.value)).collect())
    }

    async fn load_vip_entries(&self, account_id: i32) -> Result<Vec<VipEntry>> {
        #[derive(FromRow)]
        struct Row {
            player_id: i32,
            name: Option<String>,
            description: String,
            /// `tinyint unsigned` — sqlx MySQL decode is `u8`, not `i32`.
            icon: u8,
            notify: i8,
        }
        let rows: Vec<Row> = self
            .pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                async move {
                    sqlx::query_as::<_, Row>(
                        r#"SELECT v.player_id, p.name, v.description, v.icon, v.notify
                           FROM account_viplist v
                           INNER JOIN players p ON p.id = v.player_id
                           WHERE v.account_id = ?"#,
                    )
                    .bind(account_id)
                    .fetch_all(&pool)
                    .await
                }
            })
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        Ok(rows
            .into_iter()
            .map(|r| VipEntry {
                player_id: r.player_id as u32,
                name: r.name.unwrap_or_default(),
                description: r.description,
                icon: u32::from(r.icon),
                notify: r.notify != 0,
            })
            .collect())
    }

    async fn load_guild(&self, player_id: i32) -> Result<Option<GuildMembershipRow>> {
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                async move {
                    sqlx::query_as::<_, GuildMembershipRow>(
                        "SELECT gm.guild_id, gm.rank_id, gm.nick, g.name AS guild_name, \
                         COALESCE(gr.name, '') AS rank_name \
                         FROM guild_membership gm \
                         INNER JOIN guilds g ON g.id = gm.guild_id \
                         LEFT JOIN guild_ranks gr ON gr.id = gm.rank_id \
                         WHERE gm.player_id = ?",
                    )
                    .bind(player_id)
                    .fetch_optional(&pool)
                    .await
                }
            })
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))
    }

    /// C++ `IOLoginData::savePlayer` — transactional; does not retry the whole transaction (retry outer caller if needed).
    pub async fn save_player(&self, data: &PlayerSaveData) -> Result<()> {
        if data.player.save == 0 {
            return self
                .save_login_only(data.player.id, data.player.lastlogin, data.player.lastip)
                .await;
        }

        let mut tx = self
            .pool
            .inner()
            .begin()
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        Self::write_player_tx(&mut tx, data).await?;
        tx.commit()
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        Ok(())
    }

    /// Several characters in one transaction: every row commits or none does. A crash then
    /// restores all of them to the same moment, so an item that changed hands between them
    /// cannot exist twice (or zero times) after a rollback.
    pub async fn save_players<D>(&self, datas: &[D]) -> Result<()>
    where
        D: std::borrow::Borrow<PlayerSaveData> + Sync,
    {
        self.save_players_and_houses(datas, &crate::house::HouseTilesSave::default())
            .await
    }

    /// `save_players` plus the tile rows of `houses`, all in one transaction.
    pub async fn save_players_and_houses<D>(
        &self,
        datas: &[D],
        houses: &crate::house::HouseTilesSave,
    ) -> Result<()>
    where
        D: std::borrow::Borrow<PlayerSaveData> + Sync,
    {
        let mut tx = self
            .pool
            .inner()
            .begin()
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        for data in datas {
            let data: &PlayerSaveData = data.borrow();
            if data.player.save == 0 {
                sqlx::query("UPDATE players SET lastlogin = ?, lastip = ? WHERE id = ?")
                    .bind(data.player.lastlogin)
                    .bind(data.player.lastip)
                    .bind(data.player.id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| TfsRustError::Database(e.to_string()))?;
            } else {
                Self::write_player_tx(&mut tx, data).await?;
            }
        }
        crate::house::replace_house_tiles_tx(&mut tx, houses).await?;
        tx.commit()
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        Ok(())
    }

    /// The row writes of one `savePlayer`, inside the caller's transaction.
    async fn write_player_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
        data: &PlayerSaveData,
    ) -> Result<()> {
        let p = &data.player;
        sqlx::query(
            r#"UPDATE players SET
            level = ?, group_id = ?, vocation = ?, health = ?, healthmax = ?, experience = ?,
            lookbody = ?, lookfeet = ?, lookhead = ?, looklegs = ?, looktype = ?, lookaddons = ?,
            maglevel = ?, mana = ?, manamax = ?, manaspent = ?, soul = ?, town_id = ?,
            posx = ?, posy = ?, posz = ?, cap = ?, sex = ?, lastlogin = ?, lastip = ?, conditions = ?,
            skulltime = ?, murder_timestamps = ?, skull = ?, lastlogout = ?, balance = ?, offlinetraining_time = ?, offlinetraining_skill = ?,
            stamina = ?, skill_fist = ?, skill_fist_tries = ?, skill_club = ?, skill_club_tries = ?,
            skill_sword = ?, skill_sword_tries = ?, skill_axe = ?, skill_axe_tries = ?,
            skill_dist = ?, skill_dist_tries = ?, skill_shielding = ?, skill_shielding_tries = ?,
            skill_fishing = ?, skill_fishing_tries = ?, direction = ?, onlinetime = ?, blessings = ?,
            food_remaining = ?,
            soul_cycle = ?, soul_count = ?, soul_max_count = ?
            WHERE id = ?"#,
        )
        .bind(p.level)
        .bind(p.group_id)
        .bind(p.vocation)
        .bind(p.health)
        .bind(p.healthmax)
        .bind(p.experience)
        .bind(p.lookbody)
        .bind(p.lookfeet)
        .bind(p.lookhead)
        .bind(p.looklegs)
        .bind(p.looktype)
        .bind(p.lookaddons)
        .bind(p.maglevel)
        .bind(p.mana)
        .bind(p.manamax)
        .bind(p.manaspent)
        .bind(p.soul)
        .bind(p.town_id)
        .bind(p.posx)
        .bind(p.posy)
        .bind(p.posz)
        .bind(p.cap)
        .bind(p.sex)
        .bind(p.lastlogin)
        .bind(p.lastip)
        .bind(p.conditions.as_deref())
        .bind(p.skulltime)
        .bind(&p.murder_timestamps)
        .bind(p.skull)
        .bind(p.lastlogout)
        .bind(p.balance)
        .bind(p.offlinetraining_time)
        .bind(p.offlinetraining_skill)
        .bind(p.stamina)
        .bind(p.skill_fist)
        .bind(p.skill_fist_tries)
        .bind(p.skill_club)
        .bind(p.skill_club_tries)
        .bind(p.skill_sword)
        .bind(p.skill_sword_tries)
        .bind(p.skill_axe)
        .bind(p.skill_axe_tries)
        .bind(p.skill_dist)
        .bind(p.skill_dist_tries)
        .bind(p.skill_shielding)
        .bind(p.skill_shielding_tries)
        .bind(p.skill_fishing)
        .bind(p.skill_fishing_tries)
        .bind(p.direction)
        .bind(p.onlinetime)
        .bind(p.blessings)
        .bind(p.food_remaining)
        .bind(p.soul_cycle)
        .bind(p.soul_count)
        .bind(p.soul_max_count)
        .bind(p.id)
        .execute(&mut **tx)
        .await
        .map_err(|e| TfsRustError::Database(e.to_string()))?;

        sqlx::query("DELETE FROM player_spells WHERE player_id = ?")
            .bind(p.id)
            .execute(&mut **tx)
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;

        for spell in &data.spells {
            sqlx::query("INSERT INTO player_spells (player_id, name) VALUES (?, ?)")
                .bind(p.id)
                .bind(spell)
                .execute(&mut **tx)
                .await
                .map_err(|e| TfsRustError::Database(e.to_string()))?;
        }

        ItemStore::save_items_tx(tx, p.id, ItemTable::Inventory, &data.items.inventory).await?;

        if !data.skip_depot_save {
            ItemStore::save_items_tx(tx, p.id, ItemTable::Depot, &data.items.depot).await?;
        }

        ItemStore::save_items_tx(tx, p.id, ItemTable::Inbox, &data.items.inbox).await?;
        ItemStore::save_items_tx(tx, p.id, ItemTable::StoreInbox, &data.items.store_inbox).await?;

        sqlx::query("DELETE FROM player_storage WHERE player_id = ?")
            .bind(p.id)
            .execute(&mut **tx)
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;

        for (k, v) in &data.storage {
            sqlx::query("INSERT INTO player_storage (player_id, `key`, `value`) VALUES (?, ?, ?)")
                .bind(p.id)
                .bind(k)
                .bind(v)
                .execute(&mut **tx)
                .await
                .map_err(|e| TfsRustError::Database(e.to_string()))?;
        }
        Ok(())
    }

    /// C++ branch when `save == 0`: only `lastlogin` + `lastip`.
    async fn save_login_only(&self, id: i32, lastlogin: u64, lastip: u32) -> Result<()> {
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                async move {
                    sqlx::query("UPDATE players SET lastlogin = ?, lastip = ? WHERE id = ?")
                        .bind(lastlogin)
                        .bind(lastip)
                        .bind(id)
                        .execute(&pool)
                        .await
                }
            })
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        Ok(())
    }

    /// Minimal account ban for excessive unjust kills — 772 `PunishmentOrder` (`crplayer.cc:1530`).
    pub async fn insert_account_ban(
        &self,
        account_id: i32,
        reason: &str,
        banned_at: i64,
        expires_at: i64,
        banned_by: i32,
    ) -> Result<()> {
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                let reason = reason.to_string();
                async move {
                    sqlx::query(
                        r#"INSERT INTO account_bans (account_id, reason, banned_at, expires_at, banned_by)
                           VALUES (?, ?, ?, ?, ?)
                           ON DUPLICATE KEY UPDATE
                             reason = VALUES(reason),
                             banned_at = VALUES(banned_at),
                             expires_at = VALUES(expires_at),
                             banned_by = VALUES(banned_by)"#,
                    )
                    .bind(account_id)
                    .bind(&reason)
                    .bind(banned_at)
                    .bind(expires_at)
                    .bind(banned_by)
                    .execute(&pool)
                    .await
                }
            })
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        Ok(())
    }

    /// C++ `IOLoginData::getGuidByNameEx` (name + id only; special-VIP flag is unused).
    pub async fn guid_and_name_by_name(&self, name: &str) -> Result<Option<(u32, String)>> {
        let name = name.to_ascii_lowercase();
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                let name = name.clone();
                async move {
                    let row: Option<(i32, String)> = sqlx::query_as(
                        "SELECT id, name FROM players WHERE LOWER(name) = ? AND deletion = 0 LIMIT 1",
                    )
                    .bind(&name)
                    .fetch_optional(&pool)
                    .await?;
                    Ok(row.map(|(id, n)| (u32::try_from(id).unwrap_or(0), n)))
                }
            })
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))
    }

    /// C++ `IOLoginData::addVIPEntry`.
    pub async fn add_vip_entry(
        &self,
        account_id: i32,
        player_id: i32,
        description: &str,
        icon: u32,
        notify: bool,
    ) -> Result<()> {
        let description = description.to_string();
        let icon = u8::try_from(icon.min(u32::from(u8::MAX))).unwrap_or(0);
        let notify = i8::from(notify);
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                let description = description.clone();
                async move {
                    sqlx::query(
                        r#"INSERT INTO account_viplist
                           (account_id, player_id, description, icon, notify)
                           VALUES (?, ?, ?, ?, ?)"#,
                    )
                    .bind(account_id)
                    .bind(player_id)
                    .bind(&description)
                    .bind(icon)
                    .bind(notify)
                    .execute(&pool)
                    .await
                }
            })
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        Ok(())
    }

    /// C++ `IOLoginData::removeVIPEntry`.
    pub async fn remove_vip_entry(&self, account_id: i32, player_id: i32) -> Result<()> {
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                async move {
                    sqlx::query(
                        "DELETE FROM account_viplist WHERE account_id = ? AND player_id = ?",
                    )
                    .bind(account_id)
                    .bind(player_id)
                    .execute(&pool)
                    .await
                }
            })
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        Ok(())
    }

    /// C++ `IOLoginData::editVIPEntry`.
    pub async fn edit_vip_entry(
        &self,
        account_id: i32,
        player_id: i32,
        description: &str,
        icon: u32,
        notify: bool,
    ) -> Result<()> {
        let description = description.to_string();
        let icon = u8::try_from(icon.min(u32::from(u8::MAX))).unwrap_or(0);
        let notify = i8::from(notify);
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                let description = description.clone();
                async move {
                    sqlx::query(
                        r#"UPDATE account_viplist
                           SET description = ?, icon = ?, notify = ?
                           WHERE account_id = ? AND player_id = ?"#,
                    )
                    .bind(&description)
                    .bind(icon)
                    .bind(notify)
                    .bind(account_id)
                    .bind(player_id)
                    .execute(&pool)
                    .await
                }
            })
            .await
            .map_err(|e| TfsRustError::Database(e.to_string()))?;
        Ok(())
    }
}
