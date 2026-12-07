//! I/O runtime handle for database and other async work started from the game thread.
//!
//! The game loop runs on a dedicated `current_thread` runtime inside a `LocalSet`
//! (`run_server.rs`). `tokio::spawn` or `Handle::try_current().spawn` from there lands on
//! that same single thread, so SQL encode/decode competes with beats and anything that
//! blocks the thread waiting for such a task deadlocks. Every spawn of DB work from
//! `GameWorld` goes through [`spawn_io`], which uses the multi-thread I/O runtime bound
//! at startup with [`bind_io_handle`].
//!
//! 772 reference: the decompile hands persistence to its writer thread (`writer.cc`),
//! never to the game thread.
//!
//! Tests that never call [`bind_io_handle`] fall back to the ambient runtime, which
//! keeps the old behaviour for unit tests.

use std::cell::RefCell;
use std::future::Future;

use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::task::JoinHandle;

thread_local! {
    static IO_HANDLE: RefCell<Option<Handle>> = const { RefCell::new(None) };
}

/// Bind the multi-thread I/O runtime for this thread (called once on the game thread).
pub fn bind_io_handle(handle: Handle) {
    IO_HANDLE.with(|slot| *slot.borrow_mut() = Some(handle));
}

/// Remove the binding (tests only).
#[cfg(test)]
pub fn unbind_io_handle() {
    IO_HANDLE.with(|slot| *slot.borrow_mut() = None);
}

/// The bound I/O handle, or the ambient runtime when none is bound.
pub fn io_handle() -> Option<Handle> {
    IO_HANDLE
        .with(|slot| slot.borrow().clone())
        .or_else(|| Handle::try_current().ok())
}

/// True when a task spawned with [`spawn_io`] can make progress while this thread blocks.
///
/// False on a `current_thread` runtime with nothing bound: blocking there would starve
/// the spawned task forever.
pub fn io_can_block_wait() -> bool {
    io_handle().is_some_and(|h| h.runtime_flavor() == RuntimeFlavor::MultiThread)
}

/// Spawn `fut` on the I/O runtime. Returns `None` (and drops the future) when no runtime
/// exists, which only happens in plain `#[test]` functions without Tokio.
pub fn spawn_io<F>(fut: F) -> Option<JoinHandle<F::Output>>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    match io_handle() {
        Some(h) => Some(h.spawn(fut)),
        None => {
            tracing::debug!("spawn_io: no tokio runtime; async work dropped");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_thread_without_binding_cannot_block_wait() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            unbind_io_handle();
            assert!(!io_can_block_wait());
        });
    }

    #[test]
    fn bound_multi_thread_handle_allows_block_wait_and_runs_elsewhere() {
        let io = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let game = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        bind_io_handle(io.handle().clone());
        let game_thread = std::thread::current().id();
        let ran_on = game.block_on(async {
            assert!(io_can_block_wait());
            spawn_io(async { std::thread::current().id() })
                .unwrap()
                .await
                .unwrap()
        });
        assert_ne!(ran_on, game_thread, "spawn_io must leave the game thread");
        unbind_io_handle();
    }
}
