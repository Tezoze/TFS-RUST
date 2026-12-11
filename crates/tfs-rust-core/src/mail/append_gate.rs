//! When the database write of offline mail may run, and what it writes.
//!
//! No 7.72 counterpart: `SendMails` (`moveuse.cc:712-919`) prepends to the character file
//! on the game thread. Here the depot rows are loaded, extended and written back on the
//! I/O pool, so that write must not overlap the recipient's own save, and must never
//! start from rows it failed to read.

use tfs_rust_common::PlayerGuid;
use tfs_rust_db::items::ItemRecord;

use crate::game_world::GameWorld;

/// `(pid, sid, itemtype)` of each mail row as written.
pub(crate) type AppendedRows = Vec<(i32, i32, u16)>;

impl GameWorld {
    /// Whether the depot append for `guid` may start now.
    ///
    /// Not while a save of that character is queued or being written (a logout save, a
    /// retry after a database error): the append reads the depot rows first, so it would
    /// put back the rows from before that save. [`Self::resume_mail_appends`] starts it
    /// once the save is done.
    pub(crate) fn mail_append_may_start(&self, guid: PlayerGuid) -> bool {
        !self.player_saves.has_pending_save(guid)
    }

    /// Start the appends that were waiting for a character save. Called on every save ack.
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

/// The recipient's depot rows with `batch` in front, and the rows `batch` became.
pub(crate) fn rows_with_mail<E>(
    loaded: Result<Vec<ItemRecord>, E>,
    batch: Vec<ItemRecord>,
) -> Option<(Vec<ItemRecord>, AppendedRows)> {
    let mut rows = loaded.ok()?;
    let added = batch.len();
    crate::depot_append::prepend_offset_records(&mut rows, batch);
    let appended = rows[..added]
        .iter()
        .map(|r| (r.pid, r.sid, r.itemtype))
        .collect();
    Some((rows, appended))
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
    fn mail_waits_while_the_recipients_save_is_not_written_yet() {
        let _rt = test_runtime().enter();
        let mut world = minimal_world();
        let (tx, _game_rx, _ctrl_rx) = tfs_rust_net::open_game_command_channels();
        world.scheduler = Some(std::rc::Rc::new(crate::scheduler::Scheduler::new(
            tx,
            tokio::runtime::Handle::current(),
        )));
        let guid = PlayerGuid::new(99);
        assert!(world.mail_append_may_start(guid));
        world.queue_player_save(save_of(99), "logout");
        assert!(!world.mail_append_may_start(guid));
        assert!(world.mail_append_may_start(PlayerGuid::new(98)));
    }

    #[test]
    fn mail_goes_in_front_of_the_rows_already_in_the_depot() {
        let (rows, appended) =
            rows_with_mail(Ok::<_, ()>(vec![row(101)]), vec![row(101)]).expect("rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(appended.len(), 1);
    }

    /// A depot that could not be read is not an empty depot: writing the mail alone
    /// would delete everything the recipient had stored.
    #[test]
    fn a_depot_that_could_not_be_read_is_not_written() {
        assert!(rows_with_mail(Err::<Vec<ItemRecord>, _>("db down"), vec![row(101)]).is_none());
    }
}
