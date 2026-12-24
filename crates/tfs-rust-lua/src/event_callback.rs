//! EventCallback bus — Rust-side registry synced from `EventCallbackData`.
//!
//! Pack: `data/scripts/lib/event_callbacks.lua`. The kinds the server calls are
//! [`CallbackKind`]; `script_events` and `monster_spawn` call them.

use mlua::{Function, Lua, MultiValue, Table, Value};
use rustc_hash::FxHashSet;
use std::collections::HashMap;
use tfs_rust_common::script_event::CallbackKind;

use crate::runtime::{CallbackRef, LuaError, LuaRuntime};

/// `EVENT_CALLBACK_LAST` in `event_callbacks.lua`.
pub const EVENT_CALLBACK_LAST: i32 = 25;

/// Rust-side mirror of `EventCallbackData` — `(priority, RegistryKey)` per type.
#[derive(Default)]
pub(crate) struct EventCallbackRegistry {
    registered_types: FxHashSet<i32>,
    by_type: HashMap<i32, Vec<(i32, CallbackRef)>>,
}

impl EventCallbackRegistry {
    fn clear(&mut self) {
        self.registered_types.clear();
        self.by_type.clear();
    }

    fn set_type(&mut self, callback_type: i32, entries: Vec<(i32, CallbackRef)>) {
        if entries.is_empty() {
            self.registered_types.remove(&callback_type);
            self.by_type.remove(&callback_type);
        } else {
            self.registered_types.insert(callback_type);
            self.by_type.insert(callback_type, entries);
        }
    }

    fn has(&self, callback_type: i32) -> bool {
        self.registered_types.contains(&callback_type)
    }

    fn registered_type_count(&self) -> usize {
        self.registered_types.len()
    }

    fn callback_count(&self, callback_type: i32) -> usize {
        self.by_type
            .get(&callback_type)
            .map_or(0, std::vec::Vec::len)
    }

    fn callback_at(&self, callback_type: i32, index: usize) -> Option<&CallbackRef> {
        self.by_type
            .get(&callback_type)
            .and_then(|v| v.get(index))
            .map(|(_, cb)| cb)
    }
}

impl LuaRuntime {
    /// Drain `EventCallbackData` into the Rust registry after scripts-interface load.
    ///
    /// Pack: `EventCallback:register` populates Lua; Rust mirrors for direct dispatch.
    pub fn sync_event_callbacks_from_lua(&self) -> Result<(), LuaError> {
        let globals = self.lua.globals();
        let Ok(data): Result<Table, _> = globals.get("EventCallbackData") else {
            self.event_callbacks.borrow_mut().clear();
            return Ok(());
        };

        let mut registry = self.event_callbacks.borrow_mut();
        registry.clear();

        for callback_type in 1..=EVENT_CALLBACK_LAST {
            let Ok(event_table): Result<Table, _> = data.get(callback_type) else {
                continue;
            };
            let len = event_table.len().unwrap_or(0);
            let mut entries = Vec::with_capacity(len as usize);
            for i in 1..=len {
                let Ok(entry): Result<Table, _> = event_table.get(i) else {
                    continue;
                };
                let Ok(func): Result<Function, _> = entry.get(1) else {
                    continue;
                };
                let priority: i32 = entry.get(2).unwrap_or(0);
                let key = self.lua.create_registry_value(func)?;
                entries.push((priority, CallbackRef::from_registry_key(key)));
            }
            entries.sort_by_key(|(p, _)| *p);
            registry.set_type(callback_type, entries);
        }
        Ok(())
    }

    /// True when the Rust registry has at least one callback for `callback_type`.
    pub fn has_event_callback(&self, callback_type: i32) -> bool {
        self.event_callbacks.borrow().has(callback_type)
    }

    /// Count of EventCallback types with at least one registered handler (boot metrics).
    pub fn event_callback_registered_type_count(&self) -> usize {
        self.event_callbacks.borrow().registered_type_count()
    }

    /// Registered callback types that have no Rust call site (boot warn / tests).
    pub fn undispatched_event_callbacks(&self) -> Vec<i32> {
        (1..=EVENT_CALLBACK_LAST)
            .filter(|&ty| {
                self.has_event_callback(ty) && !CallbackKind::ALL.iter().any(|k| k.id() == ty)
            })
            .collect()
    }

    /// Warn when a callback is registered for a type with no dispatcher.
    pub fn warn_undispatched_event_callbacks(&self) {
        for ty in self.undispatched_event_callbacks() {
            tracing::warn!(
                callback_type = ty,
                "this EventCallback never runs: the server does not have the event"
            );
        }
    }

    /// Invoke the registered callbacks in order, until one refuses.
    ///
    /// Returns `None` when nothing is registered; otherwise the last callback's return pack.
    pub(crate) fn dispatch_event_callbacks<F>(
        &self,
        kind: CallbackKind,
        build_args: F,
    ) -> Result<Option<MultiValue>, LuaError>
    where
        F: FnOnce(&Lua) -> Result<MultiValue, LuaError>,
    {
        let callback_type = kind.id();
        let events = self.event_callbacks.borrow().callback_count(callback_type);
        if events == 0 {
            return Ok(None);
        }

        self.sync_instruction_budget();
        let mut args = build_args(&self.lua)?;
        let mut last_ret = MultiValue::new();

        for idx in 0..events {
            let func: Function = {
                let reg = self.event_callbacks.borrow();
                let cb = reg
                    .callback_at(callback_type, idx)
                    .expect("callback index in range");
                self.lua.registry_value(cb.registry_key())?
            };
            // Same per-call instruction budget and nesting limit as every other script entry.
            let ret = crate::instruction_budget::with_lua_instruction_budget(&self.lua, || {
                func.call(args.clone())
            });
            // A script that fails has no say; those before and after it do.
            last_ret = ret.unwrap_or_else(|error| {
                tracing::error!(?kind, %error, "EventCallback failed");
                MultiValue::new()
            });

            let first = last_ret.front().cloned();
            let refused = refuses(kind, first.as_ref());
            // The amount or text a callback decided on, for the next one and as the answer.
            if let Some(slot) = kind.chained_arg()
                && !refused
                && let Some(value) = args.get_mut(slot)
            {
                if let Some(Value::Integer(_) | Value::Number(_) | Value::String(_)) = first {
                    *value = first.unwrap_or(Value::Nil);
                } else {
                    last_ret = MultiValue::from_iter([value.clone()]);
                }
            }
            if refused {
                break;
            }
        }
        Ok(Some(last_ret))
    }
}

/// An answer that ends the round: `false`, except from an event that asks for an amount, or a
/// reason not to move an item.
fn refuses(kind: CallbackKind, answer: Option<&Value>) -> bool {
    let amount = matches!(
        kind,
        CallbackKind::GainExperience
            | CallbackKind::LoseExperience
            | CallbackKind::GainSkillTries
            | CallbackKind::ShareExperience
    );
    match answer {
        Some(Value::Boolean(false)) => !amount,
        Some(Value::Integer(n)) => kind == CallbackKind::MoveItem && *n != 0,
        Some(Value::Number(n)) => kind == CallbackKind::MoveItem && *n != 0.0,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::load_data_lib;
    use std::path::PathBuf;
    use tfs_rust_common::script_event::EventReply;

    const ON_MOVE_ITEM: i32 = CallbackKind::MoveItem as i32;
    const ON_SPAWN: i32 = CallbackKind::Spawn as i32;

    fn workspace_data_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    #[test]
    fn runaway_event_callback_is_stopped_by_the_instruction_budget() {
        let data_root = workspace_data_root();
        if !data_root.join("scripts/lib/event_callbacks.lua").exists() {
            eprintln!("data pack not present — skipping");
            return;
        }
        let runtime = LuaRuntime::new().expect("runtime");
        load_data_lib(&runtime, &data_root).expect("data lib");
        let previous = runtime.set_instruction_budget(100_000);
        runtime
            .exec_chunk(
                "inject_runaway_onmoveitem",
                &format!(
                    "EventCallbackData[{ON_MOVE_ITEM}][#EventCallbackData[{ON_MOVE_ITEM}] + 1] = \
                     {{function() while true do end end, 0}}"
                ),
            )
            .expect("inject onMoveItem");
        runtime.sync_event_callbacks_from_lua().expect("sync");
        // It returns at all: the script was stopped, and counts as having no answer.
        let reply = runtime.call_callback(CallbackKind::MoveItem, &[]);
        assert_eq!(reply.expect("call"), EventReply::None);
        runtime.set_instruction_budget(previous);
    }

    #[test]
    fn a_callback_the_server_never_calls_is_listed() {
        let data_root = workspace_data_root();
        if !data_root.join("scripts/lib/event_callbacks.lua").exists() {
            eprintln!("data pack not present — skipping");
            return;
        }

        let runtime = LuaRuntime::new().expect("runtime");
        load_data_lib(&runtime, &data_root).expect("data lib");
        runtime
            .exec_chunk(
                "inject_onuseitem",
                "EventCallbackData[15][#EventCallbackData[15] + 1] = {function() end, 0}",
            )
            .expect("inject onUseItem");
        runtime
            .sync_event_callbacks_from_lua()
            .expect("sync after inject");
        let undispatched = runtime.undispatched_event_callbacks();
        assert!(
            undispatched.contains(&15),
            "onUseItem has no call site: {undispatched:?}"
        );
        assert!(
            !undispatched.contains(&ON_SPAWN),
            "unregistered spawn must not warn"
        );
    }

    #[test]
    fn has_event_callback_uses_rust_registry_only() {
        let data_root = workspace_data_root();
        if !data_root.join("scripts/lib/event_callbacks.lua").exists() {
            eprintln!("data pack not present — skipping");
            return;
        }

        let runtime = LuaRuntime::new().expect("runtime");
        load_data_lib(&runtime, &data_root).expect("data lib");
        assert!(!runtime.has_event_callback(ON_SPAWN));

        runtime
            .exec_chunk(
                "inject_spawn_lua_only",
                "EventCallbackData[25][#EventCallbackData[25] + 1] = {function() end, 0}",
            )
            .expect("inject onSpawn into Lua only");
        assert!(
            !runtime.has_event_callback(ON_SPAWN),
            "has_event_callback must not consult Lua EventCallbackData"
        );

        runtime.sync_event_callbacks_from_lua().expect("sync");
        assert!(runtime.has_event_callback(ON_SPAWN));
    }
}
