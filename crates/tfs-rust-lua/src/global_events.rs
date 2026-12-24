//! Drain `_pending_global_events` and dispatch revscript GlobalEvents.
//!
//! Pack surface: TFS `GlobalEvents::registerLuaEvent` / `startup` / `execute(SHUTDOWN)`
//! / `Game::checkPlayersRecord` (`globalevent.cpp`, `game.cpp`).
//! Reload stance (a): the name map is replaced wholesale on each scripts-interface scan.
//!
//! Kinds: startup, shutdown, record, `onThink` with `:interval(ms)` and `onTime` with
//! `:time("HH:MM[:SS]")`. The server's own daily save is not a script.

use std::cell::Cell;
use std::collections::HashMap;

use mlua::{Function, Table, Value};

use crate::runtime::{CallbackRef, LuaError, LuaRuntime};

/// GlobalEvent kinds the server calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlobalEventKind {
    Startup,
    Shutdown,
    Record,
    /// `onThink`, every so many milliseconds.
    Think {
        interval_ms: u64,
    },
    /// `onTime`, every day this many seconds after midnight.
    Time {
        second_of_day: i64,
    },
}

const DAY_SECONDS: i64 = 24 * 60 * 60;

pub struct RegisteredGlobalEvent {
    pub kind: GlobalEventKind,
    /// `Think`: when it runs next. `Time`: the local time it was last looked at.
    clock: Cell<Option<i64>>,
    pub callback: CallbackRef,
}

impl LuaRuntime {
    pub fn has_global_event(&self, name: &str) -> bool {
        self.global_events.borrow().contains_key(name)
    }

    /// Drain `_pending_global_events` into a replaceable name map.
    ///
    /// C++: `GlobalEvents::registerLuaEvent` overwrites by name.
    pub fn install_pending_global_events(&self) -> Result<(), LuaError> {
        let pending: Table = self.lua.globals().get("_pending_global_events")?;
        let mut map = HashMap::new();
        let len = pending.len()?;
        for i in 1..=len {
            let table: Table = pending.get(i)?;
            let name: String = table.get("name")?;
            match classify_global_event(&table)? {
                Classify::Dispatch(kind, field) => {
                    let func: Function = table.get(field)?;
                    let key = self.lua.create_registry_value(func)?;
                    map.insert(
                        name,
                        RegisteredGlobalEvent {
                            kind,
                            clock: Cell::new(None),
                            callback: CallbackRef::from_registry_key(key),
                        },
                    );
                }
                Classify::BadTimer => {
                    tracing::warn!(
                        name = %name,
                        "GlobalEvent never runs: onThink needs :interval(milliseconds), \
                         onTime needs :time(\"HH:MM\") or :time(\"HH:MM:SS\")"
                    );
                }
                Classify::Unknown => {
                    tracing::warn!(
                        name = %name,
                        "GlobalEvent has no onStartup/onShutdown/onRecord/onThink/onTime"
                    );
                }
            }
        }

        *self.global_events.borrow_mut() = map;
        Ok(())
    }

    pub fn fire_global_startup(&self) -> Result<(), LuaError> {
        self.fire_global_kind(GlobalEventKind::Startup, None)
    }

    pub fn fire_global_shutdown(&self) -> Result<(), LuaError> {
        self.fire_global_kind(GlobalEventKind::Shutdown, None)
    }

    pub fn fire_global_record(&self, current: u32, old: u32) -> Result<(), LuaError> {
        self.fire_global_kind(GlobalEventKind::Record, Some((current, old)))
    }

    fn fire_global_kind(
        &self,
        kind: GlobalEventKind,
        record: Option<(u32, u32)>,
    ) -> Result<(), LuaError> {
        let names: Vec<String> = self
            .global_events
            .borrow()
            .iter()
            .filter(|(_, ev)| ev.kind == kind)
            .map(|(name, _)| name.clone())
            .collect();
        for name in names {
            let callback = {
                let map = self.global_events.borrow();
                let Some(ev) = map.get(&name) else {
                    continue;
                };
                // Registry key lives as long as the map; clone the Function first.
                let function: Function = self
                    .lua
                    .registry_value(ev.callback.registry_key())
                    .map_err(LuaError::Init)?;
                function
            };
            let value: Value = match record {
                Some((current, old)) => self.call_lua(&callback, (current, old))?,
                None => self.call_lua(&callback, ())?,
            };
            let _ = value;
        }
        Ok(())
    }

    /// Whether [`Self::due_global_events`] can ever return anything.
    pub fn has_timed_global_events(&self) -> bool {
        self.global_events.borrow().values().any(|ev| {
            matches!(
                ev.kind,
                GlobalEventKind::Think { .. } | GlobalEventKind::Time { .. }
            )
        })
    }

    /// The `onThink` and `onTime` events to run now, in the order of their names.
    ///
    /// `now_ms` only ever grows; `local_seconds` is the local wall clock (days included). An
    /// `onTime` runs when the clock passes its time, so once even when a second is missed. When
    /// the clock is set back (end of summer time) it does not run a second time.
    pub fn due_global_events(&self, now_ms: u64, local_seconds: i64) -> Vec<String> {
        let now_ms = now_ms.cast_signed();
        let mut due: Vec<String> = self
            .global_events
            .borrow()
            .iter()
            .filter(|(_, ev)| match ev.kind {
                GlobalEventKind::Think { interval_ms } => {
                    let next = now_ms.saturating_add_unsigned(interval_ms);
                    match ev.clock.get() {
                        Some(at) if now_ms < at => false,
                        before => {
                            ev.clock.set(Some(next));
                            before.is_some()
                        }
                    }
                }
                GlobalEventKind::Time { second_of_day } => {
                    let days = |clock: i64| (clock - second_of_day).div_euclid(DAY_SECONDS);
                    match ev.clock.get() {
                        Some(last) if (0..DAY_SECONDS).contains(&(last - local_seconds)) => false,
                        last => {
                            ev.clock.set(Some(local_seconds));
                            last.is_some_and(|last| days(last) < days(local_seconds))
                        }
                    }
                }
                _ => false,
            })
            .map(|(name, _)| name.clone())
            .collect();
        due.sort_unstable();
        due
    }

    /// Run one event [`Self::due_global_events`] named. As in TFS an `onTime` that returns
    /// `false` does not run again; here only an explicit `false` counts.
    pub fn fire_timed_global_event(&self, name: &str) -> Result<(), LuaError> {
        let (function, kind) = {
            let events = self.global_events.borrow();
            let Some(ev) = events.get(name) else {
                return Ok(());
            };
            let function: Function = self
                .lua
                .registry_value(ev.callback.registry_key())
                .map_err(LuaError::Init)?;
            (function, ev.kind)
        };
        let interval = match kind {
            GlobalEventKind::Think { interval_ms } => interval_ms as f64,
            // TFS packs the time of day into the argument (`globalevent.cpp` `configureEvent`).
            GlobalEventKind::Time { second_of_day: s } => {
                (((s / 3600) << 16) | ((s / 60 % 60) << 8) | (s % 60)) as f64
            }
            _ => return Ok(()),
        };
        let answer: Value = self.call_lua(&function, interval)?;
        if matches!(kind, GlobalEventKind::Time { .. }) && answer == Value::Boolean(false) {
            self.global_events.borrow_mut().remove(name);
        }
        Ok(())
    }
}

enum Classify {
    Dispatch(GlobalEventKind, &'static str),
    BadTimer,
    Unknown,
}

/// Seconds after midnight of `HH:MM` or `HH:MM:SS`.
fn second_of_day(text: &str) -> Option<i64> {
    let parts: Vec<i64> = text
        .split(':')
        .map(|part| part.trim().parse::<u8>().ok().map(i64::from))
        .collect::<Option<_>>()?;
    let (hour, minute, second) = match parts[..] {
        [hour, minute] => (hour, minute, 0),
        [hour, minute, second] => (hour, minute, second),
        _ => return None,
    };
    (hour < 24 && minute < 60 && second < 60).then_some(hour * 3600 + minute * 60 + second)
}

fn classify_global_event(table: &Table) -> Result<Classify, LuaError> {
    let has = |field: &str| -> Result<bool, LuaError> {
        Ok(matches!(table.get::<Value>(field)?, Value::Function(_)))
    };
    if has("onThink")? {
        let interval: Option<u32> = table.get("_interval")?;
        return Ok(match interval {
            Some(ms @ 1..) => Classify::Dispatch(
                GlobalEventKind::Think {
                    interval_ms: ms.into(),
                },
                "onThink",
            ),
            _ => Classify::BadTimer,
        });
    }
    if has("onTime")? {
        let time: Option<String> = table.get("_time")?;
        return Ok(match time.as_deref().and_then(second_of_day) {
            Some(second_of_day) => {
                Classify::Dispatch(GlobalEventKind::Time { second_of_day }, "onTime")
            }
            None => Classify::BadTimer,
        });
    }
    for (kind, field) in [
        (GlobalEventKind::Startup, "onStartup"),
        (GlobalEventKind::Shutdown, "onShutdown"),
        (GlobalEventKind::Record, "onRecord"),
    ] {
        if has(field)? {
            return Ok(Classify::Dispatch(kind, field));
        }
    }
    Ok(Classify::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime_with(src: &str) -> LuaRuntime {
        let runtime = LuaRuntime::new().expect("runtime");
        runtime.exec_chunk("ge_test", src).expect("exec");
        runtime.install_pending_global_events().expect("install");
        runtime
    }

    #[test]
    fn drain_registers_record_type() {
        let runtime = runtime_with(
            r#"
            local e = GlobalEvent("PlayerRecord")
            function e.onRecord(current, old) return true end
            e:type("record")
            e:register()
            "#,
        );
        assert!(runtime.has_global_event("PlayerRecord"));
    }

    const DAY: i64 = DAY_SECONDS;
    const AT_0430: i64 = 4 * 3600 + 30 * 60;

    #[test]
    fn on_think_runs_every_interval_after_the_first() {
        let runtime = runtime_with(
            r#"
            local e = GlobalEvent("Tick")
            function e.onThink(interval) SEEN = interval end
            e:interval(2000)
            e:register()
            "#,
        );
        assert!(runtime.has_timed_global_events());
        let runs: Vec<u64> = (0..=7)
            .map(|s| s * 1000)
            .filter(|&ms| !runtime.due_global_events(ms, 0).is_empty())
            .collect();
        assert_eq!(runs, [2000, 4000, 6000]);
        runtime.fire_timed_global_event("Tick").expect("fire");
        assert_eq!(
            runtime.lua.globals().get::<i64>("SEEN").expect("SEEN"),
            2000
        );
    }

    #[test]
    fn on_time_runs_once_a_day_when_the_clock_passes_it() {
        let runtime = runtime_with(
            r#"
            local e = GlobalEvent("Save")
            function e.onTime(interval) return true end
            e:time("04:30:00")
            e:register()
            "#,
        );
        let due = |clock: i64| !runtime.due_global_events(0, clock).is_empty();
        assert!(
            !due(DAY + AT_0430 - 5),
            "the first look only sets the clock"
        );
        assert!(
            due(DAY + AT_0430 + 1),
            "a missed second does not lose the event"
        );
        assert!(!due(DAY + AT_0430 + 2));
        assert!(!due(DAY + AT_0430 - 1800), "the clock was set back");
        assert!(!due(DAY + AT_0430 + 1));
        assert!(!due(2 * DAY + AT_0430 - 1));
        assert!(due(2 * DAY + AT_0430));
    }

    #[test]
    fn on_time_that_returns_false_does_not_run_again() {
        let runtime = runtime_with(
            r#"
            local once = GlobalEvent("Once")
            function once.onTime() return false end
            once:time("10:00")
            once:register()
            local daily = GlobalEvent("Daily")
            function daily.onTime() end
            daily:time("10:00")
            daily:register()
            "#,
        );
        for name in ["Once", "Daily"] {
            runtime.fire_timed_global_event(name).expect("fire");
        }
        assert!(!runtime.has_global_event("Once"));
        assert!(runtime.has_global_event("Daily"));
    }

    #[test]
    fn a_timer_without_a_usable_time_is_left_out() {
        let runtime = runtime_with(
            r#"
            for i, time in ipairs({"24:00", "4", "", "04:61", "a:b"}) do
                local e = GlobalEvent("Bad" .. i)
                function e.onTime() end
                e:time(time)
                e:register()
            end
            local e = GlobalEvent("NoInterval")
            function e.onThink() end
            e:register()
            local ok = GlobalEvent("Good")
            function ok.onTime() end
            ok:time("23:59:59")
            ok:register()
            "#,
        );
        assert_eq!(runtime.global_events.borrow().len(), 1);
        assert!(runtime.has_global_event("Good"));
    }

    #[test]
    fn drain_is_name_keyed_and_replaceable() {
        let runtime = runtime_with(
            r#"
            local e = GlobalEvent("Alpha")
            function e.onStartup() return true end
            e:type("startup")
            e:register()
            "#,
        );
        assert!(runtime.has_global_event("Alpha"));

        runtime.reset_pending_script_event_tables().expect("reset");
        runtime
            .exec_chunk(
                "ge_replace",
                r#"
                local e = GlobalEvent("Beta")
                function e.onStartup() return true end
                e:type("startup")
                e:register()
                "#,
            )
            .expect("exec");
        runtime.install_pending_global_events().expect("reinstall");
        assert!(!runtime.has_global_event("Alpha"));
        assert!(runtime.has_global_event("Beta"));
    }

    #[test]
    fn game_get_players_returns_online_ids() {
        use crate::context::with_lua_context;
        use tfs_rust_common::{
            ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptItemId, ScriptItemRef,
        };

        struct PlayersCtx;
        impl ScriptContext for PlayersCtx {
            fn get_creature(&self, _: ScriptCreatureId) -> Option<ScriptCreatureData> {
                Some(ScriptCreatureData {
                    name: "P".into(),
                    guid: 1,
                })
            }
            fn get_item(&self, _: ScriptItemId) -> Option<ScriptItemRef> {
                None
            }
            fn get_config_string(&self, _: &str) -> Option<String> {
                None
            }
            fn online_player_ids(&self) -> Vec<ScriptCreatureId> {
                vec![1, 2, 3]
            }
        }

        let runtime = LuaRuntime::new().expect("runtime");
        with_lua_context(&PlayersCtx, || {
            runtime
                .exec_chunk("get_players", "COUNT = #Game.getPlayers()")
                .expect("exec");
        });
        let count: i64 = runtime.lua.globals().get("COUNT").expect("COUNT");
        assert_eq!(count, 3);
    }
}
