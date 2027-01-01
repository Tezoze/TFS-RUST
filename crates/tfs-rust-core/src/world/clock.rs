//! The world's logical clocks: the beat clock, 772 `RoundNr` and the lag flag.
//!
//! C++ reference: `crmain.cc` `ServerMilliseconds`, `main.cc` `RoundNr` / `AdvanceGame`.

/// Logical clocks owned by [`crate::game_world::GameWorld`]. Game-thread only.
pub struct WorldClock {
    /// Logical game clock — advanced in `beat_ms` steps on the beat loop (`crmain.cc` `ServerMilliseconds`).
    pub(crate) server_ms: u64,
    /// 772 `RoundNr` — incremented each `Other` subsystem tick (`main.cc:350`).
    pub(crate) round_nr: u32,
    /// `NextMinute` — first minute jobs at round 60: the original binary's static starts at
    /// 60 (`AdvanceGame::NextMinute` in `.data` = 0x3c; fusion32 `main.cc` uses 30), then
    /// `GetRoundForNextMinute`.
    pub(crate) next_minute_round: u32,
    /// True when last beat advance skipped `MoveCreatures` due to lag (`main.cc:449`).
    pub(crate) lag: bool,
    /// The parity lab's wall clock: the Unix time at round 0, one second per round
    /// (the oracle pins `GetRealTime` the same way). `None` reads the host clock.
    pub(crate) lab_real_base_unix: Option<i64>,
}

impl WorldClock {
    /// `time(NULL)` for the minute arm.
    pub(crate) fn real_unix(&self) -> i64 {
        match self.lab_real_base_unix {
            Some(base) => base + i64::from(self.round_nr),
            None => chrono::Local::now().timestamp(),
        }
    }

    /// [`Self::real_unix`] as the Market and the Store write it.
    pub(crate) fn unix_seconds(&self) -> u64 {
        u64::try_from(self.real_unix()).unwrap_or(0)
    }

    /// The local wall clock as seconds, days included: `onTime` scripts compare with it.
    pub(crate) fn local_seconds(&self) -> i64 {
        match self.lab_real_base_unix {
            Some(_) => self.real_unix(),
            None => {
                let now = chrono::Local::now();
                now.timestamp() + i64::from(now.offset().local_minus_utc())
            }
        }
    }

    /// `GetRealTime`: the hour and minute of [`Self::real_unix`] (UTC in the lab, whose
    /// oracle runs with `TZ=UTC`).
    pub(crate) fn real_hour_minute(&self) -> (u32, u32) {
        use chrono::{TimeZone, Timelike};
        let unix = self.real_unix();
        match self.lab_real_base_unix {
            Some(_) => chrono::Utc
                .timestamp_opt(unix, 0)
                .single()
                .map_or((0, 0), |t| (t.hour(), t.minute())),
            None => chrono::Local
                .timestamp_opt(unix, 0)
                .single()
                .map_or((0, 0), |t| (t.hour(), t.minute())),
        }
    }
}

impl Default for WorldClock {
    fn default() -> Self {
        Self {
            server_ms: 0,
            round_nr: 0,
            next_minute_round: 60,
            lag: false,
            lab_real_base_unix: None,
        }
    }
}
