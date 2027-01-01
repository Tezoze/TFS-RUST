//! Mail in flight: offline deliveries waiting for a DB ack or a login, and mail on a
//! mailbox waiting for its recipient lookup (`mail/delivery.rs`, `mail/mod.rs`).

use std::collections::HashMap;

use tfs_rust_common::Position;

use crate::ids::ItemId;
use tfs_rust_common::PlayerGuid;

/// Mail state owned by [`crate::game_world::GameWorld`]. Game-thread only.
#[derive(Default)]
pub struct MailState {
    /// Offline mailbox items waiting for DB ack / login splice (`mail/delivery.rs`).
    pub(crate) outbox: HashMap<PlayerGuid, crate::mail::delivery::MailOutbox>,
    /// Number of the last mail write started (`MailPersistState::InFlight`).
    pub(crate) last_write: u64,
    /// Logins whose load finished while a mail write was in flight; loaded again on ack.
    pub(crate) deferred_login:
        HashMap<PlayerGuid, crate::persistence::player_save_queue::LoginReload>,
    /// Letters and parcels waiting for `MailLookupFinished`; they stay on their mailbox.
    pub(crate) lookups: HashMap<ItemId, MailLookup>,
}

/// One recipient lookup running for a letter or parcel left on a mailbox.
pub(crate) struct MailLookup {
    /// The mailbox tile it lay on when the lookup started.
    pub(crate) pos: Position,
    /// Dropped on a mailbox again while the lookup ran, maybe with another address:
    /// the result answers the earlier drop and is not used.
    pub(crate) dropped_again: bool,
}
