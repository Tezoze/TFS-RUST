//! The Lua bridge on the core side: lending the world to scripts, the `ScriptHost`
//! writes, event dispatch, database calls and talkaction scripts.

pub mod command;
#[cfg(test)]
mod creature_event_tests;
pub(crate) mod database;
pub mod event_dispatcher;
mod handle_entry;
pub(crate) mod lend;
#[cfg(test)]
pub(crate) mod lend_tests;
#[cfg(test)]
mod marriage_860_tests;
#[cfg(test)]
mod nesting_tests;
pub(crate) mod player_context;
pub mod scope;
mod script_creature;
#[cfg(test)]
mod script_creature_tests;
pub(crate) mod script_host;
pub(crate) mod script_item_attributes;
#[cfg(test)]
mod script_item_attributes_tests;
mod script_player_admin;
#[cfg(test)]
mod script_player_admin_tests;
mod script_player_state;
#[cfg(test)]
mod script_player_state_tests;
mod script_reads;
#[cfg(test)]
mod script_reads_tests;
pub(crate) mod script_talkaction;
mod script_type_info;
#[cfg(test)]
mod script_type_reads_tests;
