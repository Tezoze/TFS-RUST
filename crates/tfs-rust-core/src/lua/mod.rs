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
pub(crate) mod script_host;
mod script_player_admin;
#[cfg(test)]
mod script_player_admin_tests;
pub(crate) mod script_talkaction;
