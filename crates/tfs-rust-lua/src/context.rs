//! LuaContext trait and thread-local context passing.
//!
//! The read trait lives in `tfs-rust-common::ScriptContext` so `tfs-rust-core` never
//! depends on `tfs-rust-lua` for event dispatch. This module re-exports it and provides
//! the safe scoped-lending API (see [`crate::world_scope`]) for Lua userdata methods.

pub use tfs_rust_common::{
    ScriptContainerData, ScriptContext as LuaContext, ScriptCreatureData as CreatureData,
    ScriptCreatureId as CreatureId, ScriptCylinder, ScriptItemData as ItemData,
    ScriptItemId as ItemId,
};

/// ID handle wrapper for creatures passed to Lua userdata (local newtype for mlua `UserData`).
#[derive(Clone, Copy, Debug)]
pub struct CreatureRef(pub CreatureId);

/// ID handle wrapper for items passed to Lua userdata (local newtype for mlua `UserData`).
#[derive(Clone, Copy, Debug)]
pub struct ItemRef(pub ItemId);

pub use crate::world_scope::{current_ctx, with_ctx, with_lua_context};
