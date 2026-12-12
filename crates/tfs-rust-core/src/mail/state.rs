//! Mail in flight: offline deliveries waiting for a DB ack or a login, and detached
//! mail waiting for its recipient lookup (`mail/delivery.rs`, `mail/mod.rs`).

use std::collections::{HashMap, HashSet};

use tfs_rust_common::Position;

use crate::ids::ItemId;
use tfs_rust_common::PlayerGuid;

/// Mail state owned by [`crate::game_world::GameWorld`]. Game-thread only.
#[derive(Default)]
pub struct MailState {
    /// Offline mailbox items waiting for DB ack / login splice (`mail/delivery.rs`).
    pub(crate) outbox: HashMap<PlayerGuid, crate::mail::delivery::MailOutbox>,
    /// Logins whose load finished while a mail write was in flight; loaded again on ack.
    pub(crate) deferred_login:
        HashMap<PlayerGuid, crate::persistence::player_save_queue::LoginReload>,
    /// Detached unstamped mail waiting for `MailLookupFinished` (item already off the tile).
    pub(crate) lookup_holds: HashMap<u64, Position>,
    /// Skip one mailbox specials pass after a failed lookup restore.
    pub(crate) skip_mailbox_specials: HashSet<ItemId>,
}
