//! One ordered writer for the small database writes the game thread does not wait for
//! (online list, players record, deaths, kill statistics, VIP list, premium, bans).
//!
//! Each write used to be its own task on the I/O runtime, so two writes queued in one
//! order could commit in the other (a logout's `players_online` delete before the login's
//! insert, a VIP remove before its add). [`submit`] queues them on one task that runs them
//! one after another, in the order the game thread queued them. [`flush`] waits until
//! everything queued so far has run; the shutdown and server-save flush call it before
//! the player save.
//!
//! Character saves keep their own ordered queue (`persistence/player_save_queue.rs`). Reads that send
//! an answer back to the game thread (VIP name lookup, house list names) stay on
//! [`crate::io_runtime::spawn_io`]: their order does not matter.
//!
//! 772 reference: persistence runs on one writer thread fed by an order queue
//! (`writer.cc`), never on the game thread.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio::sync::{mpsc, oneshot};

type Job = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Writes queued and not yet finished. The queue has no upper bound, so a database that
/// stops answering shows up here first.
static PENDING: AtomicUsize = AtomicUsize::new(0);
/// Queue length at which the next warning is logged; doubles each time, resets when empty.
static WARN_AT: AtomicUsize = AtomicUsize::new(BACKLOG_WARN_FLOOR);
const BACKLOG_WARN_FLOOR: usize = 1024;

/// Count one more queued write; `Some(n)` when the backlog `n` has just passed a warning step.
fn note_queued() -> Option<usize> {
    let pending = PENDING.fetch_add(1, Ordering::Relaxed) + 1;
    let warn_at = WARN_AT.load(Ordering::Relaxed);
    if pending >= warn_at {
        WARN_AT.store(warn_at.saturating_mul(2), Ordering::Relaxed);
        return Some(pending);
    }
    None
}

fn note_finished() {
    if PENDING.fetch_sub(1, Ordering::Relaxed) == 1 {
        WARN_AT.store(BACKLOG_WARN_FLOOR, Ordering::Relaxed);
    }
}

thread_local! {
    static WRITER: RefCell<Option<mpsc::UnboundedSender<Job>>> = const { RefCell::new(None) };
}

fn start_writer() -> Option<mpsc::UnboundedSender<Job>> {
    let (tx, mut rx) = mpsc::unbounded_channel::<Job>();
    crate::io_runtime::spawn_io(async move {
        while let Some(job) = rx.recv().await {
            job.await;
            note_finished();
        }
    })?;
    Some(tx)
}

/// Queue `job` behind every write queued before it on this thread.
///
/// Dropped (as before, with a spawned task) only when no Tokio runtime exists, which
/// happens in plain `#[test]` functions.
pub(crate) fn submit<F>(job: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let mut job: Job = Box::pin(job);
    WRITER.with(|slot| {
        let mut slot = slot.borrow_mut();
        // A writer whose runtime has gone (a finished test runtime) is replaced.
        for _ in 0..2 {
            if slot.is_none() {
                *slot = start_writer();
            }
            let Some(tx) = slot.as_ref() else {
                return;
            };
            // Counted before the send: the writer may finish the job before `send` returns.
            let backlog = note_queued();
            match tx.send(job) {
                Ok(()) => {
                    if let Some(backlog) = backlog {
                        tracing::warn!(
                            backlog,
                            "database write queue is backing up; is the database answering?"
                        );
                    }
                    return;
                }
                Err(mpsc::error::SendError(back)) => {
                    note_finished();
                    job = back;
                    *slot = None;
                }
            }
        }
    });
}

/// Wait until every write queued on this thread before the call has finished.
pub(crate) async fn flush() {
    let (done_tx, done_rx) = oneshot::channel();
    submit(async move {
        let _ = done_tx.send(());
    });
    // The sender is dropped without a send when no runtime could take the job.
    let _ = done_rx.await;
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn writes_run_in_queue_order() {
        let log = Arc::new(Mutex::new(Vec::new()));
        for i in 0..50u32 {
            let log = Arc::clone(&log);
            submit(async move {
                // Earlier jobs sleep longer, so separate tasks would finish out of order.
                tokio::time::sleep(Duration::from_micros(u64::from(50 - i) * 20)).await;
                log.lock().unwrap().push(i);
            });
        }
        flush().await;
        assert_eq!(*log.lock().unwrap(), (0..50).collect::<Vec<_>>());
    }
}
