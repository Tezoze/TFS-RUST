//! Lua pack `db` / `result` SQL wait-bridge (game thread waits; sqlx on IO workers).
//!
//! C++ reference: `luascript.cpp` `luaDatabaseStoreQuery` / `luaDatabaseExecute` /
//! `luaDatabaseAsyncExecute`; `database.cpp` `storeQuery` / `executeQuery`.
//!
//! Do not use `tokio::task::block_in_place` — the game loop runs on a `LocalSet`.
//! Queries run on the I/O runtime (`io_runtime`), never on the game thread's own runtime.

use std::cell::RefCell;
use std::time::Duration;

use tfs_rust_db::DbPool;
use tfs_rust_lua::{LuaDbOutcome, LuaDbRequest};

use crate::io_runtime::{io_can_block_wait, spawn_io};

thread_local! {
    static LUA_DB_POOL: RefCell<Option<DbPool>> = const { RefCell::new(None) };
}

/// Bind the sqlx pool for Lua pack SQL (game thread).
pub fn bind_lua_db_pool(pool: DbPool) {
    LUA_DB_POOL.with(|slot| {
        *slot.borrow_mut() = Some(pool);
    });
}

/// Longest the game thread waits for one pack SQL call before giving up (returns
/// false / no rows). TFS blocks without limit; the cap only guards a dead database.
const LUA_DB_WAIT: Duration = Duration::from_secs(5);

/// After a pack SQL call timed out, later waiting calls fail at once for this long.
/// One dead database then costs the game thread a single `LUA_DB_WAIT`, not one per
/// call of every script that runs meanwhile.
const LUA_DB_COOLDOWN: Duration = Duration::from_secs(30);

/// Fails waiting calls fast for a while after one of them timed out.
#[derive(Debug, Default)]
struct TimeoutBreaker {
    open_until: Option<std::time::Instant>,
}

impl TimeoutBreaker {
    fn is_open(&self, now: std::time::Instant) -> bool {
        self.open_until.is_some_and(|until| now < until)
    }

    fn note_timeout(&mut self, now: std::time::Instant) {
        self.open_until = Some(now + LUA_DB_COOLDOWN);
    }
}

thread_local! {
    static LUA_DB_BREAKER: std::cell::RefCell<TimeoutBreaker> =
        std::cell::RefCell::new(TimeoutBreaker::default());
}

fn empty_outcome(req: &LuaDbRequest) -> LuaDbOutcome {
    match req {
        LuaDbRequest::Execute(_) | LuaDbRequest::AsyncExecute(_) => LuaDbOutcome::Execute(false),
        LuaDbRequest::StoreQuery(_) => LuaDbOutcome::Rows(Vec::new()),
    }
}

/// Apply a Lua pack SQL request. Errors map to false / empty rows (TFS does not throw).
///
/// `db.query` / `db.storeQuery` are synchronous in TFS (`Database::executeQuery` /
/// `storeQuery` on the dispatcher thread). Here the query runs on the I/O runtime
/// (`io_runtime::spawn_io`) and the game thread waits on a std channel. Waiting is only
/// allowed when the query can run elsewhere: on a `current_thread` runtime with no I/O
/// handle bound the spawned task would never be polled (deadlock), so the call fails fast.
pub fn apply_lua_db(req: LuaDbRequest) -> LuaDbOutcome {
    let Some(pool) = LUA_DB_POOL.with(|slot| slot.borrow().clone()) else {
        return empty_outcome(&req);
    };

    if let LuaDbRequest::AsyncExecute(sql) = req {
        // C++ `luaDatabaseAsyncExecute` → `g_databaseTasks.addTask`: never waited on.
        let _ = spawn_io(async move {
            if let Err(e) = pool.lua_execute(&sql).await {
                tracing::warn!(error = %e, "lua db.asyncQuery failed");
            }
        });
        return LuaDbOutcome::Execute(true);
    }

    if !io_can_block_wait() {
        tracing::error!(
            "lua db call skipped: no multi-thread I/O runtime to run it (would deadlock the game thread)"
        );
        return empty_outcome(&req);
    }

    let fallback = empty_outcome(&req);
    if LUA_DB_BREAKER.with(|b| b.borrow().is_open(std::time::Instant::now())) {
        tracing::warn!("lua db call skipped: the database did not answer a moment ago");
        return fallback;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let spawned = match req {
        LuaDbRequest::Execute(sql) => spawn_io(async move {
            let outcome = match pool.lua_execute(&sql).await {
                Ok(()) => LuaDbOutcome::Execute(true),
                Err(e) => {
                    tracing::warn!(error = %e, "lua db.query failed");
                    LuaDbOutcome::Execute(false)
                }
            };
            let _ = tx.send(outcome);
        }),
        LuaDbRequest::StoreQuery(sql) => spawn_io(async move {
            let outcome = match pool.lua_store_query(&sql).await {
                Ok(rows) => LuaDbOutcome::Rows(rows),
                Err(e) => {
                    tracing::warn!(error = %e, "lua db.storeQuery failed");
                    LuaDbOutcome::Rows(Vec::new())
                }
            };
            let _ = tx.send(outcome);
        }),
        LuaDbRequest::AsyncExecute(_) => None,
    };
    if spawned.is_none() {
        return fallback;
    }

    match rx.recv_timeout(LUA_DB_WAIT) {
        Ok(outcome) => outcome,
        Err(e) => {
            tracing::error!(error = %e, "lua db call did not finish in time");
            LUA_DB_BREAKER.with(|b| b.borrow_mut().note_timeout(std::time::Instant::now()));
            fallback
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::io_runtime::{bind_io_handle, unbind_io_handle};

    /// Run `f` on a fresh thread shaped like the game thread (current-thread runtime +
    /// `LocalSet`) and fail if it does not finish within `limit` (audit C1 deadlock).
    fn on_game_thread_shape<T: Send + 'static>(
        bind_io: Option<tokio::runtime::Handle>,
        limit: Duration,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let local = tokio::task::LocalSet::new();
            let out = rt.block_on(local.run_until(async move {
                unbind_io_handle();
                if let Some(h) = bind_io {
                    bind_io_handle(h);
                }
                bind_lua_db_pool(DbPool::lazy_for_tests().unwrap());
                f()
            }));
            let _ = tx.send(out);
        });
        rx.recv_timeout(limit)
            .expect("lua db call blocked the game-thread-shaped runtime (deadlock)")
    }

    #[test]
    fn store_query_on_game_thread_without_io_runtime_fails_fast() {
        let start = Instant::now();
        let out = on_game_thread_shape(None, Duration::from_secs(3), || {
            apply_lua_db(LuaDbRequest::StoreQuery("SELECT 1".into()))
        });
        assert!(matches!(out, LuaDbOutcome::Rows(r) if r.is_empty()));
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn query_on_game_thread_with_io_runtime_returns() {
        let io = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let out = on_game_thread_shape(
            Some(io.handle().clone()),
            LUA_DB_WAIT + Duration::from_secs(3),
            || apply_lua_db(LuaDbRequest::Execute("DO 1".into())),
        );
        // The unit-test pool points at an unused database, so the query fails, but it
        // must come back instead of hanging the thread.
        assert!(matches!(out, LuaDbOutcome::Execute(_)));
        drop(io);
    }

    /// A timed-out call opens the breaker for the cooldown and no longer.
    #[test]
    fn a_timeout_makes_later_calls_fail_fast_for_the_cooldown() {
        let mut b = TimeoutBreaker::default();
        let t0 = Instant::now();
        assert!(!b.is_open(t0));
        b.note_timeout(t0);
        assert!(b.is_open(t0 + Duration::from_secs(1)));
        assert!(!b.is_open(t0 + LUA_DB_COOLDOWN));
    }

    #[test]
    fn async_query_returns_true_without_waiting() {
        let start = Instant::now();
        let out = on_game_thread_shape(None, Duration::from_secs(2), || {
            apply_lua_db(LuaDbRequest::AsyncExecute("DO 1".into()))
        });
        assert!(matches!(out, LuaDbOutcome::Execute(true)));
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
