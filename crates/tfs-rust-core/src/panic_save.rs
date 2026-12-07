//! Save online characters when the simulation panics, then let the panic continue.
//!
//! Without this a panic on the game thread unwinds `run_game_loop`, drops the
//! `GameWorld`, and the process exits having saved nobody since their login (audit H2).
//! The loop runs each dispatch and beat step through [`guard`]; on a panic the world is
//! still owned by the loop, so [`save_after_panic`] snapshots every online character
//! (each snapshot itself guarded, since the world may be half-updated), writes them on
//! the I/O pool with a time cap, and resumes the unwind.
//!
//! 772 has no equivalent: a crash there loses online characters too. This changes no
//! game rule; it only limits what a crash loses.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use tfs_rust_db::player::PlayerStore;

use crate::game_world::GameWorld;

/// Longest the panic path waits for the emergency writes.
const PANIC_SAVE_WAIT: Duration = Duration::from_secs(30);

/// Run one simulation step, catching a panic so the caller can save first.
pub(crate) fn guard<T>(f: impl FnOnce() -> T) -> Result<T, Box<dyn Any + Send>> {
    catch_unwind(AssertUnwindSafe(f))
}

/// Best-effort save of every online character after a caught panic, then re-panic.
pub(crate) async fn save_after_panic(world: &mut GameWorld, payload: Box<dyn Any + Send>) -> ! {
    tracing::error!("game thread panicked; saving online characters before exit");
    let saved = emergency_save(world).await;
    tracing::error!(saved, "emergency save finished; resuming panic");
    std::panic::resume_unwind(payload)
}

async fn emergency_save(world: &mut GameWorld) -> usize {
    let cids: Vec<_> = world.player_by_guid.values().copied().collect();
    let mut datas = Vec::with_capacity(cids.len());
    for cid in cids {
        match guard(|| world.build_player_save_data(cid)) {
            Ok(Ok(d)) => datas.push(d),
            Ok(Err(e)) => tracing::warn!(?e, ?cid, "emergency save snapshot failed"),
            Err(_) => tracing::warn!(?cid, "emergency save snapshot panicked; skipped"),
        }
    }
    // Houses linked to these characters go in the same transaction (`house_save_links`).
    let houses = match guard(|| world.take_linked_house_saves(&mut datas)) {
        Ok(h) => h,
        Err(_) => {
            tracing::warn!("emergency house snapshot panicked; saving characters alone");
            tfs_rust_db::HouseTilesSave::default()
        }
    };
    let n = datas.len();
    let db = world.db.clone();
    let write = async move {
        if let Err(e) = PlayerStore::new(&db)
            .save_players_and_houses(&datas, &houses)
            .await
        {
            tracing::error!(?e, "emergency player save failed");
        }
    };
    let drain = crate::player_save_queue::drain_player_save_queue(world);
    let all = async move {
        drain.await;
        if let Some(h) = crate::io_runtime::spawn_io(write) {
            let _ = h.await;
        }
    };
    if tokio::time::timeout(PANIC_SAVE_WAIT, all).await.is_err() {
        tracing::error!("emergency save timed out");
    }
    n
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
