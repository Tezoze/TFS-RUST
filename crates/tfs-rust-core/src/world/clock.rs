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
}

impl Default for WorldClock {
    fn default() -> Self {
        Self {
            server_ms: 0,
            round_nr: 0,
            next_minute_round: 60,
            lag: false,
        }
    }
}
