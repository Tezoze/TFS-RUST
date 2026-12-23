//! Wall-clock daily save — 772 `RebootTime` minute arm (`main.cc:397-433`).
//!
//! Config keys, all optional:
//! - `serverSaveTime` `"04:30:00"`
//! - `serverSaveNotifyDuration` (default 5) — minutes before the save of the first warning.
//! - `serverSaveClose` (default true) — `CloseGame` 5 minutes before, or at a later first warning.
//! - `serverSaveShutdown` (default true) — going-down wording + no `RefreshMap`.
//!   `false` is reboot wording + `RefreshMap` (`main.cc:399-429`).
//!
//! After the first warning come those at 5, 3 and 1 minutes.
//!
//! Game thread only. [`GameWorld::tick_server_save`] applies the poll result.
// C++ reference: `main.cc` `AdvanceGame` reboot block; pack `serversave.lua` is not the cadence.

use chrono::{Local, NaiveTime, TimeZone, Timelike};

use crate::config::{ConfigManager, get_bool_or, get_i64_or, get_string_or};
use crate::game_state::GameState;
use crate::game_world::GameWorld;
use tfs_rust_common::error::{Result, TfsRustError};
use tfs_rust_common::saturate;
use tfs_rust_net::outgoing_extra::send_text_message_simple;

/// `MESSAGE_STATUS_WARNING` (`const.h` / Lua `MESSAGE_STATUS_WARNING` = 0x12).
const MESSAGE_STATUS_WARNING: u8 = 0x12;

/// The first warning of 7.72, which also closes the game.
const CLOSE_MINUTES: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerSaveConfig {
    pub time: NaiveTime,
    /// The first warning, in minutes before the save. 0 = no warnings.
    pub notify: u32,
    pub close: bool,
    pub shutdown: bool,
}

impl ServerSaveConfig {
    pub fn from_config(cfg: &ConfigManager) -> Result<Self> {
        let raw = get_string_or(cfg, "serverSaveTime", "04:30:00")?;
        Ok(Self {
            time: parse_clock(&raw)
                .map_err(|e| TfsRustError::Config(format!("`serverSaveTime`: {e}")))?,
            notify: saturate(get_i64_or(
                cfg,
                "serverSaveNotifyDuration",
                i64::from(CLOSE_MINUTES),
            )?),
            close: get_bool_or(cfg, "serverSaveClose", true)?,
            shutdown: get_bool_or(cfg, "serverSaveShutdown", true)?,
        })
    }
}

/// `4:30`, `04:30`, `4:30:00` or `04:30:00`. The error says what to write.
pub(crate) fn parse_clock(raw: &str) -> std::result::Result<NaiveTime, String> {
    let number = |s: &str| -> Option<u32> {
        let digits = (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| s.parse().ok()).flatten()
    };
    let parts: Vec<&str> = raw.trim().split(':').collect();
    let two = |s: &str| if s.len() == 2 { number(s) } else { None };
    let time = match parts[..] {
        [hour, minute] => number(hour).zip(two(minute)).map(|(h, m)| (h, m, 0)),
        [hour, minute, second] => number(hour)
            .zip(two(minute))
            .zip(two(second))
            .map(|((h, m), s)| (h, m, s)),
        _ => None,
    };
    time.and_then(|(h, m, s)| NaiveTime::from_hms_opt(h, m, s))
        .ok_or_else(|| {
            "write a time from \"00:00\" to \"23:59\", like \"04:30\" or \"04:30:00\"".into()
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerSavePoll {
    Idle,
    /// Corpus +5 / +3 / +1 broadcasts (`main.cc:399-422`) and an earlier first one. `close` only
    /// on the 5-minute arm, or on the first warning when that is later.
    Warning {
        minutes: u32,
        close: bool,
        /// `serverSaveShutdown == false` → "saving game" / `RefreshMap`.
        reboot: bool,
    },
    Fire {
        shutdown: bool,
    },
}

/// Result of [`GameWorld::tick_server_save`] for the game loop to apply (flush / exit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServerSaveTick {
    #[default]
    None,
    /// Persist the live map, houses, and online players. Players stay in the world
    /// (`saveServer()` / `/save`).
    FlushStay,
    /// Daily save with `serverSaveShutdown = false`: `LogoutAllPlayers` + `RefreshMap`.
    FlushReboot,
    /// Persist online players, then exit (`serverSaveShutdown = true`).
    FlushShutdown,
}

/// Next-fire math and the reboot compares. Lives on [`GameWorld`].
#[derive(Debug, Clone)]
pub struct ServerSaveController {
    cfg: ServerSaveConfig,
    next_save_unix: i64,
    pending: ServerSaveTick,
}

impl ServerSaveController {
    pub fn new(cfg: ServerSaveConfig, now_unix: i64) -> Self {
        Self {
            cfg,
            next_save_unix: next_save_unix(cfg, now_unix),
            pending: ServerSaveTick::None,
        }
    }

    /// The parity lab's controller: fires at `reboot_minute` past midnight UTC, closes
    /// on the 5-minute warning and shuts down (`Reboot` false).
    pub(crate) fn for_lab(reboot_minute: u32, now_unix: i64) -> Self {
        let cfg = ServerSaveConfig {
            time: NaiveTime::MIN + chrono::TimeDelta::minutes(i64::from(reboot_minute)),
            notify: CLOSE_MINUTES,
            close: true,
            shutdown: true,
        };
        let day = now_unix - now_unix.rem_euclid(86_400);
        let mut next = day + i64::from(reboot_minute) * 60;
        if next <= now_unix {
            next += 86_400;
        }
        Self {
            cfg,
            next_save_unix: next,
            pending: ServerSaveTick::None,
        }
    }

    fn take_pending(&mut self) -> ServerSaveTick {
        std::mem::replace(&mut self.pending, ServerSaveTick::None)
    }

    pub(crate) fn request_flush_stay(&mut self) {
        self.pending = ServerSaveTick::FlushStay;
    }

    pub(crate) fn request_flush_shutdown(&mut self) {
        self.pending = ServerSaveTick::FlushShutdown;
    }

    pub fn from_world_config(cfg: &ConfigManager) -> Result<Self> {
        let save_cfg = ServerSaveConfig::from_config(cfg)?;
        Ok(Self::new(save_cfg, Local::now().timestamp()))
    }

    /// The reboot compares of the minute arm (`main.c:132-154`): each warning goes out
    /// only in the minute that is exactly 5, 3 or 1 minutes before `RebootTime` (or
    /// `serverSaveNotifyDuration`, and none before that), so a
    /// server started inside the window skips the warnings (and the 5-minute
    /// `CloseGame`) it has already passed.
    pub fn poll(&mut self, now_unix: i64) -> ServerSavePoll {
        if now_unix >= self.next_save_unix {
            return self.take_fire(now_unix);
        }
        let minutes_left = (self.next_save_unix - now_unix + 59) / 60;
        let minutes: u32 = saturate(minutes_left);
        let first = self.cfg.notify;
        if minutes != first && !(minutes < first && matches!(minutes, 5 | 3 | 1)) {
            return ServerSavePoll::Idle;
        }
        ServerSavePoll::Warning {
            minutes,
            close: self.cfg.close && minutes == first.min(CLOSE_MINUTES),
            reboot: !self.cfg.shutdown,
        }
    }

    /// SIGTERM: `RebootTime = now+6`, `CloseGame`, going-down (`main.cc:90-99`).
    /// `RebootTime` counts whole minutes, so the fire lands on a minute boundary.
    pub fn schedule_in(&mut self, minutes: u32, now_unix: i64) {
        let minute_start = now_unix - now_unix.rem_euclid(60);
        self.next_save_unix = minute_start.saturating_add(i64::from(minutes) * 60);
        self.cfg.notify = CLOSE_MINUTES;
        self.cfg.close = true;
        self.cfg.shutdown = true;
    }

    fn take_fire(&mut self, now_unix: i64) -> ServerSavePoll {
        self.next_save_unix = next_save_unix(self.cfg, now_unix + 1);
        ServerSavePoll::Fire {
            shutdown: self.cfg.shutdown,
        }
    }

    /// Seconds until `RebootTime` (`crmain.cc:1953-1956`). Never negative — `next_save_unix`
    /// is always the next future fire.
    pub fn seconds_until_fire(&self, now_unix: i64) -> u32 {
        self.next_save_unix
            .saturating_sub(now_unix)
            .clamp(0, i64::from(u32::MAX)) as u32
    }

    #[cfg(test)]
    pub fn set_next_save_unix(&mut self, unix: i64) {
        self.next_save_unix = unix;
    }
}

impl GameWorld {
    /// Apply the daily-save clock. Stores a pending flush/exit for [`Self::take_save_tick`].
    pub fn tick_server_save(&mut self, now_unix: i64) -> ServerSaveTick {
        let tick = match self.server_save.poll(now_unix) {
            ServerSavePoll::Idle => ServerSaveTick::None,
            ServerSavePoll::Warning {
                minutes,
                close,
                reboot,
            } => {
                broadcast_status(self, &warning_text(minutes, reboot));
                if close {
                    self.game_state = GameState::Closed;
                }
                ServerSaveTick::None
            }
            ServerSavePoll::Fire { shutdown } => {
                if shutdown {
                    self.game_state = GameState::Shutdown;
                    ServerSaveTick::FlushShutdown
                } else {
                    // Stay Closed until `shutdown::run` finishes logout (`main.cc:424-426`).
                    ServerSaveTick::FlushReboot
                }
            }
        };
        self.server_save.pending = tick;
        tick
    }

    pub fn take_save_tick(&mut self) -> ServerSaveTick {
        self.server_save.take_pending()
    }

    /// SIGTERM — `RebootTime = now+6` + `CloseGame` (`main.cc:90-94`).
    pub fn schedule_close_in(&mut self, minutes: u32, now_unix: i64) {
        self.server_save.schedule_in(minutes, now_unix);
        self.game_state = GameState::Closed;
    }

    /// `/save` / `saveServer()` — TFS `luaSaveServer` queues `Game::saveGameState`
    /// without the daily-save close/shutdown side effects.
    pub fn lua_script_save_server(&mut self) {
        self.server_save.request_flush_stay();
    }
}

fn warning_text(minutes: u32, reboot: bool) -> String {
    match (minutes, reboot) {
        (5, true) => "Server is saving game in 5 minutes.\nPlease come back in 10 minutes.".into(),
        (5, false) => "Server is going down in 5 minutes.\nPlease log out.".into(),
        (3, true) => "Server is saving game in 3 minutes.\nPlease come back in 10 minutes.".into(),
        (3, false) => "Server is going down in 3 minutes.\nPlease log out.".into(),
        (1, true) => "Server is saving game in one minute.\nPlease log out.".into(),
        (1, false) => "Server is going down in one minute.\nPlease log out.".into(),
        (n, true) => {
            format!("Server is saving game in {n} minutes.\nPlease come back in 10 minutes.")
        }
        (n, false) => format!("Server is going down in {n} minutes.\nPlease log out."),
    }
}

pub fn next_save_unix(cfg: ServerSaveConfig, now_unix: i64) -> i64 {
    let tz = Local::now().timezone();
    let now = tz
        .timestamp_opt(now_unix, 0)
        .single()
        .unwrap_or_else(Local::now);
    let today = now.date_naive();
    let candidate = today.and_time(cfg.time);
    let candidate_dt = candidate
        .and_local_timezone(tz)
        .earliest()
        .or_else(|| candidate.and_local_timezone(tz).latest())
        .unwrap_or(now);
    if candidate_dt.timestamp() > now_unix {
        candidate_dt.timestamp()
    } else {
        let tomorrow = today.succ_opt().unwrap_or(today);
        let next = tomorrow.and_time(cfg.time);
        next.and_local_timezone(tz)
            .earliest()
            .or_else(|| next.and_local_timezone(tz).latest())
            .map_or(now_unix + 86_400, |d| d.timestamp())
    }
}

fn broadcast_status(world: &mut GameWorld, text: &str) {
    let packet = send_text_message_simple(MESSAGE_STATUS_WARNING, text).into_bytes();
    let cids: Vec<_> = world.player_by_guid.values().copied().collect();
    for cid in cids {
        if let Some(conn) = world.sessions.creature_to_conn.get(&cid).copied() {
            world.enqueue_outgoing(conn, packet.clone());
        }
    }
}

#[allow(dead_code)]
pub fn seconds_since_midnight_local(now_unix: i64) -> u32 {
    let tz = Local::now().timezone();
    let dt = tz
        .timestamp_opt(now_unix, 0)
        .single()
        .unwrap_or_else(Local::now);
    dt.hour() * 3600 + dt.minute() * 60 + dt.second()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WARN_5_SECS: i64 = 5 * 60;
    const WARN_3_SECS: i64 = 3 * 60;
    const WARN_1_SECS: i64 = 60;

    #[test]
    fn only_the_exact_warning_minutes_broadcast() {
        let save_at = 2_000_000_000;
        let mut ctl = ServerSaveController {
            cfg: cfg_at(4, 30),
            next_save_unix: save_at,
            pending: ServerSaveTick::None,
        };
        // Minute arm samples land about 30 s into a minute.
        for (minutes, expect) in [
            (6, false),
            (5, true),
            (4, false),
            (3, true),
            (2, false),
            (1, true),
        ] {
            let poll = ctl.poll(save_at - minutes * 60 + 30);
            assert_eq!(
                poll != ServerSavePoll::Idle,
                expect,
                "{minutes} minutes before"
            );
        }
    }

    /// `serverSaveNotifyDuration`: when the first warning comes, and when logins stop.
    #[test]
    fn the_first_warning_comes_when_the_config_says() {
        for (notify, warned, closes) in [
            (30, &[30, 5, 3, 1][..], Some(5)),
            (5, &[5, 3, 1], Some(5)),
            (4, &[4, 3, 1], Some(4)),
            (1, &[1], Some(1)),
            (0, &[], None),
        ] {
            let source = format!("serverSaveNotifyDuration = {notify}");
            let config = ConfigManager::from_source(&source, "test").expect("config");
            let mut ctl = ServerSaveController::from_world_config(&config).expect("clock");
            let save_at = ctl.next_save_unix;
            let mut got = Vec::new();
            let mut closed = None;
            for left in (1..=60).rev() {
                if let ServerSavePoll::Warning { minutes, close, .. } =
                    ctl.poll(save_at - left * 60 + 30)
                {
                    assert_eq!(i64::from(minutes), left);
                    got.push(minutes);
                    if close {
                        assert_eq!(closed.replace(minutes), None, "{notify}: closed twice");
                    }
                }
            }
            assert_eq!((&got[..], closed), (warned, closes), "{notify}");
        }
    }

    fn cfg_at(hour: u32, minute: u32) -> ServerSaveConfig {
        ServerSaveConfig {
            time: clock(hour, minute, 0),
            notify: CLOSE_MINUTES,
            close: true,
            shutdown: true,
        }
    }

    fn clock(hour: u32, minute: u32, second: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(hour, minute, second).expect("time")
    }

    #[test]
    fn save_times_are_read_or_refused() {
        for (raw, want) in [
            ("4:30", clock(4, 30, 0)),
            ("04:30", clock(4, 30, 0)),
            ("0:00", clock(0, 0, 0)),
            ("04:30:00", clock(4, 30, 0)),
            ("4:30:00", clock(4, 30, 0)),
            ("23:59:59", clock(23, 59, 59)),
        ] {
            assert_eq!(parse_clock(raw), Ok(want), "{raw}");
        }
        for raw in [
            "", "4", "430", "4.30", "4:3", "24:00", "4:60", "04:30:60", "004:30", "+4:30", "-4:30",
            "4:30 pm", "04:30:", ":30", "1:2:3:4",
        ] {
            assert!(parse_clock(raw).is_err(), "{raw}");
        }
    }

    /// `serverSaveTime = "4:30"` once saved and stopped the server right after each start.
    #[test]
    fn a_world_with_a_short_save_time_does_not_save_at_once() {
        let config = ConfigManager::from_source("serverSaveTime = \"4:30\"", "test").expect("time");
        let mut world = crate::test_support::minimal_world_with(config);
        let now = Local::now().timestamp();
        assert!(!matches!(
            world.server_save.poll(now),
            ServerSavePoll::Fire { .. }
        ));
        assert_eq!(world.server_save.cfg.time, clock(4, 30, 0));
    }

    #[test]
    fn next_save_is_in_the_future() {
        let cfg = cfg_at(4, 30);
        let now = 1_777_000_000;
        let next = next_save_unix(cfg, now);
        let delta = next - now;
        assert!(delta > 0, "next must be after now, got {delta}");
        assert!(delta <= 86_400, "next must be within a day, got {delta}");
    }

    #[test]
    fn warnings_at_5_3_1_with_reboot_wording() {
        let mut cfg = cfg_at(4, 30);
        cfg.shutdown = false;
        let save_at = 2_000_000_000;
        let mut ctl = ServerSaveController {
            cfg,
            next_save_unix: save_at,
            pending: ServerSaveTick::None,
        };
        assert_eq!(
            ctl.poll(save_at - WARN_5_SECS),
            ServerSavePoll::Warning {
                minutes: 5,
                close: true,
                reboot: true,
            }
        );
        assert_eq!(
            warning_text(5, true),
            "Server is saving game in 5 minutes.\nPlease come back in 10 minutes."
        );
        assert_eq!(
            ctl.poll(save_at - WARN_3_SECS),
            ServerSavePoll::Warning {
                minutes: 3,
                close: false,
                reboot: true,
            }
        );
        assert_eq!(
            ctl.poll(save_at - WARN_1_SECS),
            ServerSavePoll::Warning {
                minutes: 1,
                close: false,
                reboot: true,
            }
        );
        assert_eq!(
            warning_text(1, true),
            "Server is saving game in one minute.\nPlease log out."
        );
        let poll = ctl.poll(save_at);
        assert_eq!(poll, ServerSavePoll::Fire { shutdown: false });
    }

    #[test]
    fn poll_fires_at_save_instant() {
        let cfg = cfg_at(4, 30);
        let save_at = 2_000_000_000;
        let mut ctl = ServerSaveController {
            cfg,
            next_save_unix: save_at,
            pending: ServerSaveTick::None,
        };
        let poll = ctl.poll(save_at);
        assert_eq!(poll, ServerSavePoll::Fire { shutdown: true });
        assert!(ctl.next_save_unix > save_at);
    }

    #[test]
    fn sigterm_schedules_close_in_6_minutes() {
        let cfg = cfg_at(4, 30);
        let now = 2_000_000_000;
        let mut ctl = ServerSaveController {
            cfg,
            next_save_unix: now + 50_000,
            pending: ServerSaveTick::None,
        };
        ctl.schedule_in(6, now);
        let minute_start = now - now.rem_euclid(60);
        assert_eq!(ctl.next_save_unix, minute_start + 6 * 60);
        assert!(ctl.cfg.shutdown);
        assert_eq!(ctl.seconds_until_fire(minute_start), 6 * 60);
        // The next minute arm, about 30 s into the next minute.
        assert_eq!(
            ctl.poll(minute_start + 90),
            ServerSavePoll::Warning {
                minutes: 5,
                close: true,
                reboot: false,
            }
        );
        assert_eq!(
            warning_text(5, false),
            "Server is going down in 5 minutes.\nPlease log out."
        );
    }
}
