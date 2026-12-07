//! Lend the `GameWorld` to Lua for one script call, without `unsafe`.
//!
//! Every script entry point in `lua_scope.rs` goes through here. The world is lent through
//! `tfs_rust_lua::with_lua_world` (a borrow-checked mlua scoped handle), and the event
//! dispatcher is cloned out of the world first so the script call never borrows the world twice.
//!
//! Three lending modes mirror the two thread-local slots the bridge used before (read context and
//! mutation world), so which scripts may read or mutate the world is unchanged:
//! - [`with_script_world`]: read + write (the old `with_lua_mutation_scope` + `with_lua_context`).
//! - [`with_script_context`]: read, plus write only if an enclosing script already allowed it
//!   (the old dispatcher-level `with_lua_context(world)`).
//! - [`with_enclosing_script_scope`]: whatever the enclosing script lent, or nothing at top level
//!   (native code that runs scripts without opening a scope of its own).
//!
//! C++ reference: `LuaScriptInterface::reserveScriptEnv` / `resetScriptEnv` (`luascript.cpp`) —
//! one env per nesting level on the single game thread.

use std::cell::RefCell;
use std::rc::Rc;

use crate::event_dispatcher::EventDispatcher;
use crate::game_world::GameWorld;

thread_local! {
    /// `Game.reload` requests made while a script is running. Applied when the outermost
    /// script call returns, so the runtime that is executing the script is never replaced
    /// under it.
    static PENDING_RELOADS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
}

fn lend<R>(
    world: &mut GameWorld,
    read: bool,
    write: bool,
    f: impl FnOnce(&dyn EventDispatcher) -> R,
) -> R {
    let events = Rc::clone(&world.events);
    let result = tfs_rust_lua::with_lua_world(world, read, write, || f(events.as_ref()));
    drop(events);
    apply_pending_reloads(world);
    result
}

/// Run `f` with `world` readable and writable by the scripts it calls.
pub(crate) fn with_script_world<R>(
    world: &mut GameWorld,
    f: impl FnOnce(&dyn EventDispatcher) -> R,
) -> R {
    lend(world, true, true, f)
}

/// Run `f` with `world` readable by the scripts it calls; writable only inside an enclosing
/// script that allowed writes.
pub(crate) fn with_script_context<R>(
    world: &mut GameWorld,
    f: impl FnOnce(&dyn EventDispatcher) -> R,
) -> R {
    let write = tfs_rust_lua::lua_mutation_scope_active();
    lend(world, true, write, f)
}

/// Run `f` with `world` lent the way the enclosing script lent it (nothing at top level).
///
/// For native code that fires script events (`onHear`, shop callbacks, `onWalkComplete`, …)
/// without a scope of its own: when it runs inside a script's mutation, the nested event keeps
/// the access the enclosing script had.
pub(crate) fn with_enclosing_script_scope<R>(
    world: &mut GameWorld,
    f: impl FnOnce(&dyn EventDispatcher) -> R,
) -> R {
    let read = tfs_rust_lua::lua_context_active();
    let write = tfs_rust_lua::lua_mutation_scope_active();
    lend(world, read, write, f)
}

/// Queue a `Game.reload(type)` until the running script returns.
pub(crate) fn request_script_reload(reload_type: i32) {
    PENDING_RELOADS.with(|p| p.borrow_mut().push(reload_type));
}

fn apply_pending_reloads(world: &mut GameWorld) {
    if tfs_rust_lua::lua_context_active() || tfs_rust_lua::lua_mutation_scope_active() {
        return;
    }
    let pending = PENDING_RELOADS.with(|p| std::mem::take(&mut *p.borrow_mut()));
    for reload_type in pending {
        match Rc::get_mut(&mut world.events) {
            Some(events) => events.reload_scripts(reload_type),
            None => tracing::warn!(
                reload_type,
                "Game.reload skipped: event dispatcher is still in use"
            ),
        }
    }
}
