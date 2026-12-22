//! Monster behaviour: AI, targeting, casting, pushes, loot and visibility (7.72 `crnonpl.cc`).

pub(crate) mod ai;
pub(crate) mod appear;
pub(crate) mod cast;
pub(crate) mod distance_step;
pub(crate) mod events;
pub(crate) mod illusion;
pub(crate) mod loot_772;
pub(crate) mod push;
pub(crate) mod skill_772;
pub(crate) mod spawn_hook;
pub(crate) mod strength;
pub(crate) mod targets;
pub(crate) mod visibility;

#[cfg(test)]
mod demon_loot_740_tests;
#[cfg(test)]
mod race_mon_tests;
