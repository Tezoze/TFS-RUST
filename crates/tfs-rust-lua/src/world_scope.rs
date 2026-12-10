//! Safe lending of the game world to Lua callbacks.
//!
//! Lua callbacks are `'static` closures, so they cannot hold a Rust borrow of the world. Native
//! code lends the world for the length of one script call instead: the borrow is wrapped in an
//! mlua scoped userdata (`Lua::scope`), whose borrow flag mlua checks at run time, and the handle
//! is pushed on a thread-local stack that callbacks read from. When the scope ends mlua destroys
//! the handle, so a late use is a Lua error, never a dangling read.
//!
//! Reads ([`current_ctx`]) and writes ([`with_script_host`]) have separate stacks, as the
//! old raw-pointer slots did: a scope may lend the world for reads only, for writes only, or both.
//!
//! Nested scripts (a mutation whose native code fires another script) reborrow: the mutation runs
//! inside `borrow_mut_scoped` on the outer handle, and the nested `fire_*` lends that reborrow as
//! a new handle on top of the stack. Callbacks always use the top handle.
//!
//! C++ reference: `LuaScriptInterface::getScriptEnv` / `ScriptEnvironment` — TFS keeps one env
//! per nesting level on a fixed stack (`luascript.cpp` `scriptEnv[16]`), same single game thread.

use std::cell::RefCell;

use mlua::{AnyUserData, Lua};

use crate::context::LuaContext;
use crate::script_error::ScriptResult;
use crate::script_host::ScriptHost;

type ReadFn = fn(&AnyUserData, &mut dyn FnMut(&dyn LuaContext)) -> mlua::Result<()>;
type WriteFn = fn(&AnyUserData, &mut dyn FnMut(&mut dyn ScriptHost)) -> mlua::Result<()>;

enum Lent<'a, T> {
    Shared(&'a T),
    Mut(&'a mut T),
}

thread_local! {
    /// Hosts the scoped userdata handles. Any `Lua` state can host them; a private one keeps the
    /// lending independent of which runtime (or test) is running the script.
    static HOST: Lua = Lua::new();
    static READ_STACK: RefCell<Vec<(AnyUserData, ReadFn)>> = const { RefCell::new(Vec::new()) };
    static WRITE_STACK: RefCell<Vec<(AnyUserData, WriteFn)>> = const { RefCell::new(Vec::new()) };
}

fn read_shared<C: LuaContext + 'static>(
    handle: &AnyUserData,
    f: &mut dyn FnMut(&dyn LuaContext),
) -> mlua::Result<()> {
    handle.borrow_scoped::<C, _>(|ctx| f(ctx))
}

fn write_world<W: ScriptHost + 'static>(
    handle: &AnyUserData,
    f: &mut dyn FnMut(&mut dyn ScriptHost),
) -> mlua::Result<()> {
    handle.borrow_mut_scoped::<W, _>(|world| f(world))
}

/// Pops the pushed handles even if `f` unwinds, so a panicking script call cannot leave a
/// destroyed handle on the stack.
struct PopGuard {
    read: bool,
    write: bool,
    #[cfg(test)]
    saved_results: Option<crate::lua_mutation::SavedMutationResults>,
}

impl Drop for PopGuard {
    fn drop(&mut self) {
        if self.read {
            READ_STACK.with(|s| s.borrow_mut().pop());
        }
        if self.write {
            WRITE_STACK.with(|s| s.borrow_mut().pop());
        }
        #[cfg(test)]
        if let Some(saved) = self.saved_results.take() {
            crate::lua_mutation::restore_mutation_results(saved);
        }
    }
}

fn lend<T: 'static, R>(
    lent: Lent<'_, T>,
    read: Option<ReadFn>,
    write: Option<WriteFn>,
    f: impl FnOnce() -> R,
) -> R {
    let mut f = Some(f);
    let mut out = None;
    let result = HOST.with(|host| {
        host.scope(|scope| {
            let handle = match lent {
                Lent::Shared(r) => scope.create_any_userdata_ref(r)?,
                Lent::Mut(m) => scope.create_any_userdata_ref_mut(m)?,
            };
            let guard = PopGuard {
                read: read.is_some(),
                write: write.is_some(),
                #[cfg(test)]
                saved_results: write
                    .is_some()
                    .then(crate::lua_mutation::enter_mutation_results),
            };
            if let Some(read) = read {
                READ_STACK.with(|s| s.borrow_mut().push((handle.clone(), read)));
            }
            if let Some(write) = write {
                WRITE_STACK.with(|s| s.borrow_mut().push((handle, write)));
            }
            if let Some(f) = f.take() {
                out = Some(f());
            }
            drop(guard);
            Ok(())
        })
    });
    if let Err(e) = result {
        tracing::error!(error = %e, "could not lend the world to Lua; running without it");
    }
    match (out, f) {
        (Some(out), _) => out,
        (None, Some(f)) => f(),
        // `f` was taken but did not return, so it unwound and the unwind has already
        // propagated out of `scope`; this arm cannot run.
        (None, None) => unreachable!("lent closure neither returned nor unwound"),
    }
}

/// Run `f` with `ctx` readable from Lua callbacks through [`current_ctx`].
pub fn with_lua_context<C, F, R>(ctx: &C, f: F) -> R
where
    C: LuaContext + 'static,
    F: FnOnce() -> R,
{
    lend(Lent::Shared(ctx), Some(read_shared::<C>), None, f)
}

/// Run `f` with `world` writable by Lua scripts (see [`with_script_host`]).
///
/// Nesting is supported: inventory equip/deequip hooks may enter a new scope while an outer
/// `onCastSpell` / talkaction scope is still active; the outer scope is restored on exit.
pub fn with_lua_mutation_scope<W, F, R>(world: &mut W, f: F) -> R
where
    W: ScriptHost + 'static,
    F: FnOnce() -> R,
{
    lend(Lent::Mut(world), None, Some(write_world::<W>), f)
}

/// Run `f` with `world` lent for reads (if `read`) and writes (if `write`) through one handle.
///
/// Reads and writes share the handle's borrow flag, so a callback can never read the world while
/// a mutation of it is in progress.
pub fn with_lua_world<W, F, R>(world: &mut W, read: bool, write: bool, f: F) -> R
where
    W: LuaContext + ScriptHost + 'static,
    F: FnOnce() -> R,
{
    if !read && !write {
        return f();
    }
    lend(
        Lent::Mut(world),
        read.then_some(read_shared::<W> as ReadFn),
        write.then_some(write_world::<W> as WriteFn),
        f,
    )
}

/// Whether a read context is lent on this thread.
pub fn lua_context_active() -> bool {
    READ_STACK.with(|s| !s.borrow().is_empty())
}

/// Whether a mutation scope is lent on this thread.
pub fn lua_mutation_scope_active() -> bool {
    WRITE_STACK.with(|s| !s.borrow().is_empty())
}

/// Access the currently lent [`LuaContext`] from a Lua callback. Returns `None` if no context is
/// lent, or if the world is being mutated right now (a bridge bug, logged).
pub fn current_ctx<R>(f: impl FnOnce(&dyn LuaContext) -> R) -> Option<R> {
    let (handle, read) = READ_STACK.with(|s| s.borrow().last().cloned())?;
    let mut f = Some(f);
    let mut out = None;
    let mut call = |ctx: &dyn LuaContext| {
        if let Some(f) = f.take() {
            out = Some(f(ctx));
        }
    };
    if let Err(e) = read(&handle, &mut call) {
        tracing::error!(error = %e, "Lua read context is not readable");
        debug_assert!(false, "Lua read context is not readable: {e}");
        return None;
    }
    out
}

/// Like [`current_ctx`], but a missing context is a Lua runtime error.
pub fn with_ctx<R>(f: impl FnOnce(&dyn LuaContext) -> mlua::Result<R>) -> mlua::Result<R> {
    current_ctx(f).unwrap_or_else(|| Err(mlua::Error::runtime("LuaContext not set")))
}

/// Run `f` on the world lent by the innermost mutation scope.
pub(crate) fn with_script_host<R>(
    f: impl FnOnce(&mut dyn ScriptHost) -> ScriptResult<R>,
) -> ScriptResult<R> {
    let Some((handle, write)) = WRITE_STACK.with(|s| s.borrow().last().cloned()) else {
        return Err("Lua mutation scope not active".into());
    };
    let mut f = Some(f);
    let mut out = None;
    let mut call = |host: &mut dyn ScriptHost| {
        if let Some(f) = f.take() {
            out = Some(f(host));
        }
    };
    match write(&handle, &mut call) {
        Ok(()) => out.unwrap_or_else(|| Err("Lua mutation scope did not run the write".into())),
        Err(e) => {
            tracing::error!(error = %e, "Lua mutation scope is not writable");
            debug_assert!(false, "Lua mutation scope is not writable: {e}");
            Err(format!("Lua mutation scope is not writable: {e}").into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Ctx(u32);
    impl LuaContext for Ctx {
        fn get_creature(
            &self,
            _id: crate::context::CreatureId,
        ) -> Option<crate::context::CreatureData> {
            None
        }
        fn get_item(&self, _id: crate::context::ItemId) -> Option<tfs_rust_common::ScriptItemRef> {
            None
        }
        fn get_config_string(&self, _key: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn nested_mutation_scope_restores_outer_world() {
        // Inventory hooks nest a mutation scope inside `onCastSpell`; the outer one must be
        // active again afterwards.
        let mut outer = ();
        assert!(!lua_mutation_scope_active());
        with_lua_mutation_scope(&mut outer, || {
            assert_eq!(WRITE_STACK.with(|s| s.borrow().len()), 1);
            let mut inner = ();
            with_lua_mutation_scope(&mut inner, || {
                assert_eq!(WRITE_STACK.with(|s| s.borrow().len()), 2);
            });
            assert_eq!(WRITE_STACK.with(|s| s.borrow().len()), 1);
        });
        assert!(!lua_mutation_scope_active());
    }

    #[test]
    fn current_ctx_reads_the_innermost_context() {
        assert!(current_ctx(|_| ()).is_none());
        let outer = Ctx(1);
        with_lua_context(&outer, || {
            let inner = Ctx(2);
            with_lua_context(&inner, || {
                assert!(current_ctx(|_| ()).is_some());
            });
            assert!(current_ctx(|_| ()).is_some());
        });
        assert!(current_ctx(|_| ()).is_none());
        let _ = (outer.0, Ctx(0).0);
    }

    #[test]
    fn stack_is_popped_when_the_lent_call_panics() {
        let ctx = Ctx(3);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_lua_context(&ctx, || panic!("script host panic"));
        }));
        assert!(r.is_err());
        assert!(!lua_context_active());
    }
}
