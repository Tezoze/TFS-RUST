//! Player load/save aligned with TFS `IOLoginData::loadPlayer` / `savePlayer`.
// C++ reference: src/iologindata.cpp IOLoginData::{loadPlayer, savePlayer}
//
// SQL types: `schema.sql` / `migrations/20240101000000_tfs_142_baseline.sql` (`players`, `guild_membership`, …).

use crate::error::Result;
use crate::items::{ItemRecord, ItemStore, ItemTable};
use crate::pool::DbPool;
use sqlx::FromRow;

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
    /// `guild_ranks.level` (TFS 1 member, 2 vice-leader, 3 leader); 1 when the rank row is gone.
    pub rank_level: i64,
}

#[derive(Debug, Clone, Default)]
pub struct PlayerItemPayload {
    pub inventory: Vec<ItemRecord>,
    pub depot: Vec<ItemRecord>,
    pub inbox: Vec<ItemRecord>,
    pub store_inbox: Vec<ItemRecord>,
}

/// One row from `player_viplist` + friend name. 7.72 keeps the list per character
/// (`TPlayerData::Buddy[]`, `crplayer.cc:1266-1326` `TPlayer::AddBuddy`).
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
    ///
    /// Every segment is read inside one transaction, so the row, items, storage and
    /// spells come from the same snapshot (InnoDB `REPEATABLE READ`). Read one statement
    /// at a time, a write that committed between two of them (a depot rent payment, a
    /// balance update) gave a character that mixed old and new data (audit M3).
    /// 772 reads the whole character from one file (`crplayer.cc` `LoadData`).
    pub async fn load_player_full(&self, name: &str) -> Result<Option<LoadedPlayerData>> {
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                let name = name.to_string();
                async move { load_player_snapshot(&pool, &name).await }
            })
            .await
    }

    /// C++ `IOLoginData::savePlayer` — transactional; does not retry the whole transaction (retry outer caller if needed).
    pub async fn save_player(&self, data: &PlayerSaveData) -> Result<()> {
        if data.player.save == 0 {
            return self
                .save_login_only(data.player.id, data.player.lastlogin, data.player.lastip)
                .await;
        }

        let mut tx = self.pool.inner().begin().await?;
        Self::write_player_tx(&mut tx, data).await?;
        tx.commit().await?;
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
        self.save_players_and_world(datas, houses, None, None).await
    }

    /// `save_players_and_houses` plus, for a server save, every house of the world
    /// (`HouseWorldSave`), and for mail the recipient's depot, all in one transaction.
    pub async fn save_players_and_world<D>(
        &self,
        datas: &[D],
        houses: &crate::house::HouseTilesSave,
        world_houses: Option<&crate::house::HouseWorldSave>,
        offline_items: Option<&crate::items::OfflineItems>,
    ) -> Result<()>
    where
        D: std::borrow::Borrow<PlayerSaveData> + Sync,
    {
        let mut tx = self.pool.inner().begin().await?;
        for data in datas {
            let data: &PlayerSaveData = data.borrow();
            if data.player.save == 0 {
                sqlx::query("UPDATE players SET lastlogin = ?, lastip = ? WHERE id = ?")
                    .bind(data.player.lastlogin)
                    .bind(data.player.lastip)
                    .bind(data.player.id)
                    .execute(&mut *tx)
                    .await?;
            } else {
                Self::write_player_tx(&mut tx, data).await?;
            }
        }
        crate::house::replace_house_tiles_tx(&mut tx, houses).await?;
        if let Some(world_houses) = world_houses {
            crate::house::replace_world_houses_tx(&mut tx, world_houses).await?;
        }
        if let Some(items) = offline_items {
            crate::items::replace_offline_items_tx(&mut tx, items).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// The row writes of one `savePlayer`, inside the caller's transaction.
    async fn write_player_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
        data: &PlayerSaveData,
    ) -> Result<()> {
        let p = &data.player;
        sqlx::query(
            r"UPDATE players SET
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
            WHERE id = ?",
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
        .await?;

        sqlx::query("DELETE FROM player_spells WHERE player_id = ?")
            .bind(p.id)
            .execute(&mut **tx)
            .await?;

        // Multi-row inserts like the items (`ItemStore::save_items_tx`): one round trip
        // per chunk instead of one per row (audit M5).
        for chunk in data.spells.chunks(INSERT_CHUNK_ROWS) {
            let mut qb = sqlx::QueryBuilder::<sqlx::MySql>::new(
                "INSERT INTO player_spells (player_id, name) ",
            );
            qb.push_values(chunk, |mut row, spell| {
                row.push_bind(p.id).push_bind(spell);
            });
            qb.build().execute(&mut **tx).await?;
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
            .await?;

        for chunk in data.storage.chunks(INSERT_CHUNK_ROWS) {
            let mut qb = sqlx::QueryBuilder::<sqlx::MySql>::new(
                "INSERT INTO player_storage (player_id, `key`, `value`) ",
            );
            qb.push_values(chunk, |mut row, (k, v)| {
                row.push_bind(p.id).push_bind(*k).push_bind(*v);
            });
            qb.build().execute(&mut **tx).await?;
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
            .await?;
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
                        r"INSERT INTO account_bans (account_id, reason, banned_at, expires_at, banned_by)
                           VALUES (?, ?, ?, ?, ?)
                           ON DUPLICATE KEY UPDATE
                             reason = VALUES(reason),
                             banned_at = VALUES(banned_at),
                             expires_at = VALUES(expires_at),
                             banned_by = VALUES(banned_by)",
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
            .await?;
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
    }

    /// Bank transfer target: id, stored name and vocation of a living character.
    pub async fn bank_target_by_name(&self, name: &str) -> Result<Option<(u32, String, i32)>> {
        let name = name.to_ascii_lowercase();
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                let name = name.clone();
                async move {
                    let row: Option<(i32, String, i32)> = sqlx::query_as(
                        "SELECT id, name, vocation FROM players WHERE LOWER(name) = ? AND deletion = 0 LIMIT 1",
                    )
                    .bind(&name)
                    .fetch_optional(&pool)
                    .await?;
                    Ok(row.map(|(id, n, voc)| (u32::try_from(id).unwrap_or(0), n, voc)))
                }
            })
            .await
    }

    /// Add `amount` to an offline character's bank balance. Not retried: a retry after a
    /// write that did commit would pay the money twice.
    pub async fn add_bank_balance(&self, id: u32, amount: u64) -> Result<()> {
        const ADD_BALANCE_SQL: &str = "UPDATE players SET balance = balance + ? WHERE id = ?";
        sqlx::query(ADD_BALANCE_SQL)
            .bind(amount)
            .bind(id)
            .execute(self.pool.inner())
            .await?;
        Ok(())
    }

    /// `IOLoginData::addVIPEntry` shape, keyed by the owning character
    /// (`crplayer.cc:1266-1326` `TPlayer::AddBuddy`).
    pub async fn add_vip_entry(
        &self,
        owner_id: i32,
        vip_id: i32,
        description: &str,
        icon: u32,
        notify: bool,
    ) -> Result<()> {
        let description = description.to_string();
        let icon = u8::try_from(icon.min(u32::from(u8::MAX))).unwrap_or(0);
        let notify = i8::from(notify);
        self.pool
            .execute_unless_applied(|| {
                let pool = self.pool.inner().clone();
                let description = description.clone();
                async move {
                    sqlx::query(
                        r"INSERT INTO player_viplist
                           (player_id, vip_id, description, icon, notify)
                           VALUES (?, ?, ?, ?, ?)",
                    )
                    .bind(owner_id)
                    .bind(vip_id)
                    .bind(&description)
                    .bind(icon)
                    .bind(notify)
                    .execute(&pool)
                    .await
                }
            })
            .await?;
        Ok(())
    }

    /// `IOLoginData::removeVIPEntry` shape, keyed by the owning character
    /// (`crplayer.cc` `TPlayer::RemoveBuddy`).
    pub async fn remove_vip_entry(&self, owner_id: i32, vip_id: i32) -> Result<()> {
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                async move {
                    sqlx::query("DELETE FROM player_viplist WHERE player_id = ? AND vip_id = ?")
                        .bind(owner_id)
                        .bind(vip_id)
                        .execute(&pool)
                        .await
                }
            })
            .await?;
        Ok(())
    }

    /// `IOLoginData::editVIPEntry` shape, keyed by the owning character.
    pub async fn edit_vip_entry(
        &self,
        owner_id: i32,
        vip_id: i32,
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
                        r"UPDATE player_viplist
                           SET description = ?, icon = ?, notify = ?
                           WHERE player_id = ? AND vip_id = ?",
                    )
                    .bind(&description)
                    .bind(icon)
                    .bind(notify)
                    .bind(owner_id)
                    .bind(vip_id)
                    .execute(&pool)
                    .await
                }
            })
            .await?;
        Ok(())
    }
}

/// Rows per multi-row `INSERT` of spells and storage values.
const INSERT_CHUNK_ROWS: usize = 500;

const LOAD_PLAYER_SQL: &str = r"SELECT id, name, account_id, group_id, sex, vocation, experience, level, maglevel,
    health, healthmax, blessings, mana, manamax, manaspent, soul,
    lookbody, lookfeet, lookhead, looklegs, looktype, lookaddons,
    posx, posy, posz, cap, lastlogin, lastlogout, lastip, conditions,
    skulltime, COALESCE(murder_timestamps, '') AS murder_timestamps, skull, town_id, balance, offlinetraining_time, offlinetraining_skill, stamina,
    skill_fist, skill_fist_tries, skill_club, skill_club_tries, skill_sword, skill_sword_tries,
    skill_axe, skill_axe_tries, skill_dist, skill_dist_tries, skill_shielding, skill_shielding_tries,
    skill_fishing, skill_fishing_tries, direction, save, onlinetime, deletion,
    food_remaining, soul_cycle, soul_count, soul_max_count
    FROM players WHERE name = ? AND deletion = 0";

/// One character, read inside one read transaction.
async fn load_player_snapshot(
    pool: &sqlx::MySqlPool,
    name: &str,
) -> std::result::Result<Option<LoadedPlayerData>, sqlx::Error> {
    let mut tx = pool.begin().await?;

    let Some(player) = sqlx::query_as::<_, PlayerRecord>(LOAD_PLAYER_SQL)
        .bind(name)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(None);
    };
    let pid = player.id;
    let account_id = player.account_id;

    // `accounts.premium_ends_at` is `INT UNSIGNED` in TFS 1.4.2 — not `BIGINT`.
    // `accounts.type` is the account-level access tier (`enums.h:80-85`); it defaults to
    // `ACCOUNT_TYPE_NORMAL` (1) when NULL (C++ `iologindata.cpp` `gameworldAuthentication`).
    let account: (Option<u32>, Option<i32>) =
        sqlx::query_as("SELECT premium_ends_at, type FROM accounts WHERE id = ?")
            .bind(account_id)
            .fetch_one(&mut *tx)
            .await?;
    let premium_ends_at = account.0.unwrap_or(0);
    let account_type = account.1.unwrap_or(1).clamp(0, i32::from(u8::MAX)) as u8;

    let spells =
        sqlx::query_scalar::<_, String>("SELECT name FROM player_spells WHERE player_id = ?")
            .bind(pid)
            .fetch_all(&mut *tx)
            .await?;

    let storage: Vec<(u32, i32)> =
        sqlx::query_as("SELECT `key`, `value` FROM player_storage WHERE player_id = ?")
            .bind(pid)
            .fetch_all(&mut *tx)
            .await?;

    // `icon` is `tinyint unsigned` — sqlx MySQL decodes it as `u8`, not `i32`.
    // The list belongs to this character, not the account (`TPlayerData::Buddy[]`).
    let vip_rows: Vec<(i32, Option<String>, String, u8, i8)> = sqlx::query_as(
        r"SELECT v.vip_id, p.name, v.description, v.icon, v.notify
           FROM player_viplist v
           INNER JOIN players p ON p.id = v.vip_id
           WHERE v.player_id = ?",
    )
    .bind(pid)
    .fetch_all(&mut *tx)
    .await?;
    let vip_list = vip_rows
        .into_iter()
        .map(|(player_id, name, description, icon, notify)| VipEntry {
            player_id: player_id as u32,
            name: name.unwrap_or_default(),
            description,
            icon: u32::from(icon),
            notify: notify != 0,
        })
        .collect();

    let guild = sqlx::query_as::<_, GuildMembershipRow>(
        "SELECT gm.guild_id, gm.rank_id, gm.nick, g.name AS guild_name, \
         COALESCE(gr.name, '') AS rank_name, CAST(COALESCE(gr.level, 1) AS SIGNED) AS rank_level \
         FROM guild_membership gm \
         INNER JOIN guilds g ON g.id = gm.guild_id \
         LEFT JOIN guild_ranks gr ON gr.id = gm.rank_id \
         WHERE gm.player_id = ?",
    )
    .bind(pid)
    .fetch_optional(&mut *tx)
    .await?;

    let items = PlayerItemPayload {
        inventory: ItemStore::load_items_on(&mut *tx, pid, ItemTable::Inventory).await?,
        depot: ItemStore::load_items_on(&mut *tx, pid, ItemTable::Depot).await?,
        inbox: ItemStore::load_items_on(&mut *tx, pid, ItemTable::Inbox).await?,
        store_inbox: ItemStore::load_items_on(&mut *tx, pid, ItemTable::StoreInbox).await?,
    };
    tx.commit().await?;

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
