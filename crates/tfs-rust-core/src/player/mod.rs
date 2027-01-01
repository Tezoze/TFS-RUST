//! Player subsystem — inventory, stats, flags, depot, ping, and combat dispatch.
//!
//! New player code goes in this folder (combat in `player/combat/`), not in new
//! crate-root `player_*.rs` files. Crate-root `use player::… as <old_name>` aliases in
//! `lib.rs` keep older `crate::player_flags::…`-style paths working.

/// Account type from which a player counts as a gamemaster: `ACCOUNT_TYPE_GAMEMASTER` = 4
/// (`800src/enums.h`; 2 is tutor, 3 senior tutor). Holder of the pack's `NO_STATISTICS`.
pub(crate) const ACCOUNT_TYPE_GAMEMASTER: u8 = 4;

pub(crate) mod item_release;
pub(crate) mod list;
pub(crate) mod money_lib;
pub(crate) mod mounts;
pub(crate) mod move_policy;
pub(crate) mod outfit_check;
pub(crate) mod relog_carry;

pub(crate) mod active_vocation;
pub(crate) mod combat;
pub(crate) mod depot;
pub(crate) mod flags;
pub(crate) mod inventory;
pub(crate) mod ping;
pub(crate) mod progress;
pub(crate) mod stats;

// Re-exports so `crate::player::<item>` resolves for new code. Legacy
// `crate::player_<name>::<item>` paths are kept alive by aliases in `lib.rs`.
// `#[allow(unused_imports)]` — these are populated as later phases (PC-1+) add
// `crate::player::…` call sites; the pure-move phase (PM) keeps them unused.
#[allow(unused_imports)]
pub(crate) use combat::*;
#[allow(unused_imports)]
pub(crate) use flags::*;
#[allow(unused_imports)]
pub(crate) use inventory::*;
