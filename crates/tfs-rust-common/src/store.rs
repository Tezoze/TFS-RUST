//! What the database answers to the Store of 10.98 (`tfs-rust-core` `store`).

/// The coins of an account.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CoinBalance {
    /// All of them; the client counts the ones that can be given away in here too.
    pub total: u64,
    pub transferable: u64,
}

/// The kinds of entries in the history of the coins, as the client numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CoinEntryKind {
    None = 0,
    Gift = 1,
    Refund = 2,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoinEntry {
    /// Unix time.
    pub time: u64,
    pub kind: u8,
    /// Below zero for what was spent.
    pub amount: i64,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreReply {
    Opened {
        category: String,
        balance: CoinBalance,
    },
    /// An offer was paid, or `Err` says why not.
    Paid {
        offer: u64,
        price: u64,
        new_name: Option<String>,
        result: Result<CoinBalance, String>,
    },
    Gifted {
        to: Option<crate::PlayerGuid>,
        name: String,
        amount: u64,
        result: Result<CoinBalance, String>,
    },
    /// Coins came in without a request of the player.
    Balance(CoinBalance),
    History {
        page: u64,
        pages: u64,
        entries: Vec<CoinEntry>,
    },
    /// The database failed; `kind` is the client's number for what was asked.
    Failed { kind: u8 },
}
