//! Item rows for `player_items`, `player_depotitems`, `player_inboxitems`, `player_storeinboxitems`.
// C++ reference: src/iologindata.cpp IOLoginData::loadItems / saveItems

use crate::error::Result;
use crate::pool::DbPool;
use sqlx::MySql;
use sqlx::Transaction;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ItemRecord {
    pub pid: i32,
    pub sid: i32,
    pub itemtype: u16,
    pub count: i16,
    pub attributes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemTable {
    /// Equipment and inventory (`player_items`).
    Inventory,
    /// Depot chests (`player_depotitems`).
    Depot,
    /// Inbox (`player_inboxitems`).
    Inbox,
    /// Store inbox (`player_storeinboxitems`).
    StoreInbox,
}

impl ItemTable {
    fn delete_sql(self) -> &'static str {
        match self {
            Self::Inventory => "DELETE FROM player_items WHERE player_id = ?",
            Self::Depot => "DELETE FROM player_depotitems WHERE player_id = ?",
            Self::Inbox => "DELETE FROM player_inboxitems WHERE player_id = ?",
            Self::StoreInbox => "DELETE FROM player_storeinboxitems WHERE player_id = ?",
        }
    }

    /// `INSERT … ` up to `VALUES`, for a multi-row insert built with bound values.
    fn insert_prefix(self) -> &'static str {
        match self {
            Self::Inventory => {
                "INSERT INTO player_items (player_id, pid, sid, itemtype, count, attributes) "
            }
            Self::Depot => {
                "INSERT INTO player_depotitems (player_id, pid, sid, itemtype, count, attributes) "
            }
            Self::Inbox => {
                "INSERT INTO player_inboxitems (player_id, pid, sid, itemtype, count, attributes) "
            }
            Self::StoreInbox => {
                "INSERT INTO player_storeinboxitems (player_id, pid, sid, itemtype, count, attributes) "
            }
        }
    }
}

/// One item table of a character who is not online, replaced as a whole.
#[derive(Debug, Clone)]
pub struct OfflineItems {
    pub player_id: i32,
    pub table: ItemTable,
    pub rows: Vec<ItemRecord>,
}

/// Replace one table of an offline character. A character deleted meanwhile is skipped:
/// refusing it would fail the other saves of the transaction for ever.
pub(crate) async fn replace_offline_items_tx(
    tx: &mut Transaction<'_, MySql>,
    items: &OfflineItems,
) -> Result<()> {
    let found = sqlx::query("SELECT id FROM players WHERE id = ? FOR UPDATE")
        .bind(items.player_id)
        .fetch_optional(&mut **tx)
        .await?;
    if found.is_none() {
        tracing::warn!(
            player_id = items.player_id,
            "items for a deleted character dropped"
        );
        return Ok(());
    }
    ItemStore::save_items_tx(tx, items.player_id, items.table, &items.rows).await
}

pub struct ItemStore<'a> {
    pool: &'a DbPool,
}

impl<'a> ItemStore<'a> {
    pub fn new(pool: &'a DbPool) -> Self {
        Self { pool }
    }

    /// TFS SQL is `ORDER BY sid DESC` (`iologindata.cpp`). Sibling order is restored in
    /// `hydrate_player_inventory_from_db` (sort DESC + `internalAddThing` push_front).
    pub async fn load_items(&self, player_id: i32, table: ItemTable) -> Result<Vec<ItemRecord>> {
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                async move { Self::load_items_on(&pool, player_id, table).await }
            })
            .await
    }

    /// `load_items` on a caller's connection or transaction (one snapshot for a whole
    /// character load, `PlayerStore::load_player_full`).
    pub async fn load_items_on<'e, E>(
        executor: E,
        player_id: i32,
        table: ItemTable,
    ) -> std::result::Result<Vec<ItemRecord>, sqlx::Error>
    where
        E: sqlx::Executor<'e, Database = MySql>,
    {
        const Q_INV: &str = "SELECT pid, sid, itemtype, count, attributes FROM player_items WHERE player_id = ? ORDER BY sid ASC";
        const Q_DEPOT: &str = "SELECT pid, sid, itemtype, count, attributes FROM player_depotitems WHERE player_id = ? ORDER BY sid ASC";
        const Q_INBOX: &str = "SELECT pid, sid, itemtype, count, attributes FROM player_inboxitems WHERE player_id = ? ORDER BY sid ASC";
        const Q_STORE: &str = "SELECT pid, sid, itemtype, count, attributes FROM player_storeinboxitems WHERE player_id = ? ORDER BY sid ASC";
        let sql = match table {
            ItemTable::Inventory => Q_INV,
            ItemTable::Depot => Q_DEPOT,
            ItemTable::Inbox => Q_INBOX,
            ItemTable::StoreInbox => Q_STORE,
        };
        sqlx::query_as::<_, ItemRecord>(sql)
            .bind(player_id)
            .fetch_all(executor)
            .await
    }

    /// How many of each item type all characters own, in every table.
    pub async fn count_by_type(&self) -> Result<Vec<(u16, i64)>> {
        self.pool
            .execute_with_retry(|| {
                let pool = self.pool.inner().clone();
                async move {
                    sqlx::query_as::<_, (u16, i64)>(
                        "SELECT itemtype, CAST(SUM(n) AS SIGNED) FROM ( \
                           SELECT itemtype, COUNT(*) n FROM player_items GROUP BY itemtype \
                           UNION ALL SELECT itemtype, COUNT(*) FROM player_depotitems GROUP BY itemtype \
                           UNION ALL SELECT itemtype, COUNT(*) FROM player_inboxitems GROUP BY itemtype \
                           UNION ALL SELECT itemtype, COUNT(*) FROM player_storeinboxitems GROUP BY itemtype \
                         ) all_items GROUP BY itemtype ORDER BY itemtype",
                    )
                    .fetch_all(&pool)
                    .await
                }
            })
            .await
    }

    pub async fn save_items(
        &self,
        player_id: i32,
        table: ItemTable,
        items: &[ItemRecord],
    ) -> Result<()> {
        let mut tx = self.pool.inner().begin().await?;
        Self::save_items_tx(&mut tx, player_id, table, items).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Save items inside an existing transaction (used by `PlayerStore::save_player`).
    pub async fn save_items_tx(
        tx: &mut Transaction<'_, MySql>,
        player_id: i32,
        table: ItemTable,
        items: &[ItemRecord],
    ) -> Result<()> {
        sqlx::query(table.delete_sql())
            .bind(player_id)
            .execute(&mut **tx)
            .await?;

        // Multi-row inserts, like TFS `DBInsert` (`database.cpp`): one round trip per
        // chunk instead of per item. 500 rows × 6 binds stays far below the 65535 limit.
        for chunk in items.chunks(INSERT_CHUNK_ROWS) {
            let mut qb = sqlx::QueryBuilder::<MySql>::new(table.insert_prefix());
            qb.push_values(chunk, |mut row, item| {
                row.push_bind(player_id)
                    .push_bind(item.pid)
                    .push_bind(item.sid)
                    .push_bind(item.itemtype)
                    .push_bind(item.count)
                    .push_bind(&item.attributes);
            });
            qb.build().execute(&mut **tx).await?;
        }
        Ok(())
    }
}

/// Rows per multi-row `INSERT` in [`ItemStore::save_items_tx`].
const INSERT_CHUNK_ROWS: usize = 500;
