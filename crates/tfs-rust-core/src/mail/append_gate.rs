//! What the database write of offline mail writes, and when a failed one runs again.
//!
//! No 7.72 counterpart: `SendMails` (`moveuse.cc:712-919`) prepends to the character file
//! on the game thread. Here the write is a job of the player save queue, behind any save
//! of the recipient still on its way, and never starts from rows it failed to read.

use tfs_rust_common::PlayerGuid;
use tfs_rust_db::items::{ItemRecord, ItemStore, ItemTable};
use tfs_rust_db::{DbError, DbPool, OfflineItems};
use tokio::sync::OnceCell;

use crate::game_world::GameWorld;

/// Mail on its way into one table of an offline character.
pub(crate) struct MailWrite {
    pub(crate) guid: PlayerGuid,
    /// `MailPersistState::InFlight` number, for the ack.
    pub(crate) write: u64,
    table: ItemTable,
    batch: Vec<ItemRecord>,
    /// The table's rows with the mail in front. Read once: a retry after a commit whose
    /// answer was lost writes the same rows, not the mail a second time.
    rows: OnceCell<OfflineItems>,
}

impl MailWrite {
    pub(crate) fn new(
        guid: PlayerGuid,
        write: u64,
        table: ItemTable,
        batch: Vec<ItemRecord>,
    ) -> Self {
        Self {
            guid,
            write,
            table,
            batch,
            rows: OnceCell::new(),
        }
    }

    /// Call only when this job's turn has come, so the rows are the current ones.
    pub(crate) async fn rows(&self, db: &DbPool) -> Result<&OfflineItems, DbError> {
        self.rows
            .get_or_try_init(|| async {
                let player_id = self.guid.get() as i32;
                let loaded = ItemStore::new(db).load_items(player_id, self.table).await;
                Ok(OfflineItems {
                    player_id,
                    table: self.table,
                    rows: rows_with_mail(loaded, self.batch.clone())?,
                })
            })
            .await
    }
}

impl GameWorld {
    /// Start the writes that failed before. Called on every save ack.
    pub(crate) fn resume_mail_appends(&mut self) {
        if self.mail.outbox.is_empty() {
            return;
        }
        let guids: Vec<PlayerGuid> = self.mail.outbox.keys().copied().collect();
        for guid in guids {
            self.spawn_mail_append(guid);
        }
    }
}

/// The recipient's depot rows with `batch` in front.
pub(crate) fn rows_with_mail<E>(
    loaded: Result<Vec<ItemRecord>, E>,
    batch: Vec<ItemRecord>,
) -> Result<Vec<ItemRecord>, E> {
    let mut rows = loaded?;
    crate::depot_append::prepend_offset_records(&mut rows, batch);
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{minimal_world, test_runtime};
    use tfs_rust_db::player::PlayerSaveData;

    fn row(sid: i32) -> ItemRecord {
        ItemRecord {
            pid: 1,
            sid,
            itemtype: 2595,
            count: 1,
            attributes: Vec::new(),
        }
    }

    fn save_of(guid: i32) -> PlayerSaveData {
        PlayerSaveData {
            player: crate::mail::tests::stub_loaded(guid).player,
            spells: Vec::new(),
            items: Default::default(),
            storage: Vec::new(),
            skip_depot_save: false,
        }
    }

    /// A logout save still on its way would otherwise be overwritten by depot rows the
    /// mail write read before it: everything the recipient took out of the depot that
    /// session would be back in it.
    #[test]
    fn mail_is_written_behind_the_recipients_save() {
        let _rt = test_runtime().enter();
        let mut world = minimal_world();
        let (tx, _game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
        world.scheduler = Some(std::rc::Rc::new(crate::scheduler::Scheduler::new(
            tx,
            tokio::runtime::Handle::current(),
        )));
        let mail = MailWrite::new(PlayerGuid::new(99), 1, ItemTable::Depot, vec![row(101)]);
        world.queue_player_save(save_of(99), "logout");
        world.queue_mail_save(&[], mail);
        let (running, waiting) = world.player_saves.take_for_flush();
        assert!(running.is_some(), "the logout save goes first");
        assert_eq!(waiting.len(), 1);
        assert!(waiting[0].mail.is_some());
    }

    #[test]
    fn mail_goes_in_front_of_the_rows_already_in_the_depot() {
        let rows = rows_with_mail(Ok::<_, ()>(vec![row(101)]), vec![row(101)]).expect("rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].sid, 101, "mail takes the front sid");
        assert_eq!(rows[1].sid, 102, "existing row shifts behind it");
    }

    /// A depot that could not be read is not an empty depot: writing the mail alone
    /// would delete everything the recipient had stored.
    #[test]
    fn a_depot_that_could_not_be_read_is_not_written() {
        assert!(rows_with_mail(Err::<Vec<ItemRecord>, _>("db down"), vec![row(101)]).is_err());
    }
}
