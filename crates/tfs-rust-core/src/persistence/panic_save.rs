//! What the game thread writes when the simulation panics, before the panic continues.
//!
//! The loop runs each dispatch and beat step through [`guard`]. A step that panics can
//! leave the world half-updated: an item added to its destination but not yet removed
//! from its source, or a stack count raised on one side but not lowered on the other.
//! A snapshot of that world could write the same item to two characters, and no
//! structural check can tell a half-done stack merge from a finished one.
//!
//! So the panic path takes no new snapshot. It writes only the saves that were queued
//! before the failing step began (logouts, trades, server saves), each a snapshot taken
//! between steps, and drops anything the failing step queued. Online characters lose
//! what they did since their last save, which is what a 772 crash loses as well
//! (online characters live only in RAM until logout, `crplayer.cc` `SaveData`), and a
//! crash can never duplicate an item.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use crate::game_world::GameWorld;

/// Longest the panic path waits for the emergency writes.
const PANIC_SAVE_WAIT: Duration = Duration::from_secs(30);

/// Run one simulation step, catching a panic so the caller can save first.
/// Call `world.player_saves.begin_step()` just before, so the panic path knows which
/// queued saves the step made.
pub(crate) fn guard<T>(f: impl FnOnce() -> T) -> Result<T, Box<dyn Any + Send>> {
    catch_unwind(AssertUnwindSafe(f))
}

/// Write the saves queued before the failing step, then re-panic.
pub(crate) async fn save_after_panic(world: &mut GameWorld, payload: Box<dyn Any + Send>) -> ! {
    tracing::error!("game thread panicked; writing saves queued before the failing step");
    write_saves_queued_before_step(world).await;
    std::panic::resume_unwind(payload)
}

async fn write_saves_queued_before_step(world: &mut GameWorld) -> usize {
    let online = world.player_by_guid.len();
    let drain = crate::persistence::player_save_queue::drain_player_save_queue_before_step(world);
    match tokio::time::timeout(PANIC_SAVE_WAIT, drain).await {
        Ok(dropped) => {
            tracing::error!(
                online,
                dropped_jobs = dropped,
                "panic: wrote saves queued before the failing step; online characters keep their last save"
            );
        }
        Err(_) => tracing::error!("emergency save timed out"),
    }
    online
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_returns_value_or_payload() {
        assert_eq!(guard(|| 5).ok(), Some(5));
        let err = guard(|| -> u8 { panic!("boom") });
        let payload = err.expect_err("panic must be caught");
        assert_eq!(payload.downcast_ref::<&str>(), Some(&"boom"));
    }
}
