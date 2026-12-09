//! Limit on how deeply scripts may nest (a script whose native call fires another script).
//!
//! C++ reference: `LuaScriptInterface::reserveScriptEnv` (`luascript.h`), which hands out one of
//! 16 `scriptEnv` slots per nesting level and refuses the call when all 16 are in use. Without the
//! limit, a script that re-triggers itself (an `onAddItem` that creates an item on its own tile,
//! two `onStepIn` teleports that point at each other) recurses until the game thread's stack
//! overflows, which aborts the whole process.

use std::cell::Cell;

/// TFS `scriptEnv[16]`: the most script calls that may be running at once on the game thread.
pub const MAX_SCRIPT_DEPTH: u32 = 16;

/// Error text when a call is refused for nesting too deeply. Kept stable for tests and logs.
pub const SCRIPT_DEPTH_EXCEEDED: &str = "script nesting too deep";

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

struct DepthGuard;

impl Drop for DepthGuard {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// Run one Rust→Lua call as a new nesting level, or refuse it if [`MAX_SCRIPT_DEPTH`] levels are
/// already running.
pub(crate) fn with_script_depth<T>(f: impl FnOnce() -> mlua::Result<T>) -> mlua::Result<T> {
    let depth = DEPTH.with(Cell::get);
    if depth >= MAX_SCRIPT_DEPTH {
        tracing::error!(
            depth,
            "Lua call refused: {SCRIPT_DEPTH_EXCEEDED} (a script keeps re-triggering itself)"
        );
        return Err(mlua::Error::runtime(SCRIPT_DEPTH_EXCEEDED));
    }
    DEPTH.with(|d| d.set(depth + 1));
    let _guard = DepthGuard;
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nest(level: u32, deepest: &Cell<u32>) -> mlua::Result<()> {
        with_script_depth(|| {
            deepest.set(deepest.get().max(level));
            nest(level + 1, deepest)
        })
    }

    #[test]
    fn seventeenth_nested_call_is_refused() {
        let deepest = Cell::new(0);
        let err = nest(1, &deepest).expect_err("unbounded nesting must stop");
        assert!(err.to_string().contains(SCRIPT_DEPTH_EXCEEDED));
        assert_eq!(deepest.get(), MAX_SCRIPT_DEPTH);
        assert_eq!(
            DEPTH.with(Cell::get),
            0,
            "every level is released on the way out"
        );
    }

    #[test]
    fn sequential_calls_do_not_accumulate_depth() {
        for _ in 0..100 {
            with_script_depth(|| Ok(())).expect("flat calls never hit the limit");
        }
    }
}
