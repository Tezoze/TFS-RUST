//! What the Store asks of whoever counts the coins, and the answer.

use tfs_rust_common::PlayerGuid;
use tfs_rust_common::store::{CoinEntryKind, StoreReply};
use tfs_rust_db::store::{CoinOutcome, CoinStore};
use tfs_rust_db::{DbError, DbPool};
use tfs_rust_net::outgoing_store::StoreError;

pub(super) const TOO_FEW: &str = "You do not have enough Tibia Coins.";

/// `account` is the one that asks.
#[derive(Debug, Clone)]
pub(super) enum StoreRequest {
    Open {
        account: i32,
        category: String,
    },
    Balance {
        account: i32,
    },
    /// Pay an offer. With `new_name` the character is renamed in the same step.
    Pay {
        account: i32,
        offer: u64,
        price: u64,
        what: String,
        new_name: Option<String>,
    },
    Gift {
        account: i32,
        from: String,
        to: String,
        amount: u64,
    },
    Add {
        account: i32,
        amount: u64,
        transferable: bool,
        why: String,
    },
    /// What the character paid and did not get.
    Refund {
        price: u64,
        what: String,
    },
    History {
        account: i32,
        page: u64,
        per_page: u8,
    },
}

impl StoreRequest {
    /// As what the client is told of a failure.
    pub(super) fn kind(&self) -> StoreError {
        match self {
            Self::Gift { .. } => StoreError::Transfer,
            Self::History { .. } | Self::Balance { .. } => StoreError::History,
            Self::Open { .. } | Self::Pay { .. } | Self::Add { .. } | Self::Refund { .. } => {
                StoreError::Purchase
            }
        }
    }

    pub(super) async fn ask(
        self,
        db: &DbPool,
        guid: PlayerGuid,
        now: u64,
    ) -> Result<StoreReply, DbError> {
        let coins = CoinStore::new(db);
        Ok(match self {
            Self::Open { account, category } => StoreReply::Opened {
                category,
                balance: coins.balance(account).await?,
            },
            Self::Balance { account } => StoreReply::Balance(coins.balance(account).await?),
            Self::Pay {
                account,
                offer,
                price,
                what,
                new_name,
            } => {
                let rename = new_name.as_deref().map(|name| (guid.get(), name));
                let outcome = coins.pay(account, price, &what, rename, now).await?;
                paid(offer, price, new_name, outcome)
            }
            Self::Gift {
                account,
                from,
                to,
                amount,
            } => {
                let (outcome, receiver) = coins.gift(account, &from, &to, amount, now).await?;
                gifted(to, amount, outcome, receiver)
            }
            Self::Add {
                account,
                amount,
                transferable,
                why,
            } => {
                let kind = CoinEntryKind::None;
                let added = coins.add(account, amount, transferable, kind, &why, now);
                StoreReply::Balance(added.await?)
            }
            Self::Refund { price, what } => {
                StoreReply::Balance(coins.refund(guid.get(), price, &what, now).await?)
            }
            Self::History {
                account,
                page,
                per_page,
            } => {
                let (pages, entries) = coins.history(account, page, per_page).await?;
                StoreReply::History {
                    page,
                    pages,
                    entries,
                }
            }
        })
    }
}

pub(super) fn paid(
    offer: u64,
    price: u64,
    new_name: Option<String>,
    outcome: CoinOutcome,
) -> StoreReply {
    let result = match outcome {
        CoinOutcome::Done(balance) => Ok(balance),
        CoinOutcome::NameTaken => Err("This name is already in use.".to_string()),
        CoinOutcome::TooFew | CoinOutcome::NoReceiver => Err(TOO_FEW.to_string()),
    };
    StoreReply::Paid {
        offer,
        price,
        new_name,
        result,
    }
}

/// `receiver` is the id and the stored name of who got them.
pub(super) fn gifted(
    asked: String,
    amount: u64,
    outcome: CoinOutcome,
    receiver: Option<(u32, String)>,
) -> StoreReply {
    let result = match outcome {
        CoinOutcome::Done(balance) => Ok(balance),
        CoinOutcome::TooFew => Err("You do not have enough transferable Tibia Coins.".to_string()),
        CoinOutcome::NoReceiver | CoinOutcome::NameTaken => {
            Err("There is no character with this name on another account.".to_string())
        }
    };
    let (to, name) = match receiver {
        Some((to, name)) => (Some(PlayerGuid::new(to)), name),
        None => (None, asked),
    };
    StoreReply::Gifted {
        to,
        name,
        amount,
        result,
    }
}
