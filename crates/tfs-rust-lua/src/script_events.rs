//! Calls the scripts of the events in [`tfs_rust_common::script_event`]: `EventCallback` kinds
//! and the `CreatureEvent` kinds with their own arguments.
//!
//! C++ reference: `events.cpp`, `creatureevent.cpp`. One difference: only an explicit `false`
//! refuses. TFS also reads a missing `return` and a script error as `false`.

use mlua::{Lua, MultiValue, Value};
use tfs_rust_common::script_event::{
    CallbackKind, CreatureHook, EventArg, EventReply, ScriptDamage,
};

use crate::context::CreatureRef;
use crate::runtime::{LuaError, LuaRuntime};
use crate::userdata::item::push_item_userdata;
use crate::userdata::party::PartyRef;
use crate::userdata::position::PositionRef;
use crate::userdata::tile::TileRef;

/// `COMBAT_HEALING` (`combat_enums.rs`).
const COMBAT_HEALING: i32 = 1 << 7;

fn to_value(lua: &Lua, arg: &EventArg) -> mlua::Result<Value> {
    Ok(match arg {
        EventArg::Nil => Value::Nil,
        EventArg::Bool(b) => Value::Boolean(*b),
        EventArg::Number(n) => Value::Number(*n),
        EventArg::Text(s) => Value::String(lua.create_string(s)?),
        EventArg::Bytes(b) => Value::String(lua.create_string(b)?),
        EventArg::Creature(id) => Value::UserData(lua.create_userdata(CreatureRef(*id))?),
        EventArg::Item(id) => push_item_userdata(lua, *id)?,
        EventArg::Party(id) => Value::UserData(lua.create_userdata(PartyRef(*id))?),
        EventArg::Position(p) => Value::UserData(lua.create_userdata(PositionRef {
            x: p.x,
            y: p.y,
            z: p.z,
        })?),
        EventArg::Tile(p) => Value::UserData(lua.create_userdata(TileRef {
            x: p.x,
            y: p.y,
            z: p.z,
        })?),
        EventArg::Outfit(fields) => {
            let table = lua.create_table()?;
            for (name, value) in fields {
                table.set(*name, *value)?;
            }
            Value::Table(table)
        }
    })
}

fn to_reply(value: Option<&Value>) -> EventReply {
    match value {
        Some(Value::Boolean(b)) => EventReply::Bool(*b),
        Some(Value::Integer(n)) => EventReply::Number(*n as f64),
        Some(Value::Number(n)) => EventReply::Number(*n),
        Some(Value::String(s)) => EventReply::Text(s.to_string_lossy()),
        _ => EventReply::None,
    }
}

fn to_values(lua: &Lua, args: &[EventArg]) -> mlua::Result<MultiValue> {
    args.iter().map(|arg| to_value(lua, arg)).collect()
}

/// TFS `executeHealthChange`: what the script returned, the sign following the type. What it
/// left out stays as it was.
fn damage_from(ret: &MultiValue, before: ScriptDamage) -> ScriptDamage {
    let number = |i: usize| match to_reply(ret.get(i)) {
        EventReply::Number(n) if n.is_finite() => Some(n as i32),
        _ => None,
    };
    let Some(amount) = number(0) else {
        return before;
    };
    let kind = number(1).unwrap_or(before.primary.0);
    let signed = |amount: i32| {
        // Two of these and the hit points still fit.
        let amount = amount.saturating_abs().min(1_000_000_000);
        if kind == COMBAT_HEALING {
            amount
        } else {
            -amount
        }
    };
    ScriptDamage {
        primary: (kind, signed(amount)),
        secondary: (
            number(3).unwrap_or(before.secondary.0),
            signed(number(2).unwrap_or(before.secondary.1)),
        ),
    }
}

impl LuaRuntime {
    /// Run the `EventCallback`s of `kind`.
    pub fn call_callback(
        &self,
        kind: CallbackKind,
        args: &[EventArg],
    ) -> Result<EventReply, LuaError> {
        let ret = self
            .dispatch_event_callbacks(kind, |lua| to_values(lua, args).map_err(LuaError::Init))?;
        Ok(to_reply(ret.as_ref().and_then(|r| r.front())))
    }

    /// Run the `CreatureEvent`s of `hook`: those in `names`, in that order, or every one in the
    /// order of their names. The first `false` stops.
    pub fn call_creature_hook(
        &self,
        hook: CreatureHook,
        names: Option<&[String]>,
        args: &[EventArg],
    ) -> Result<EventReply, LuaError> {
        let mut reply = EventReply::None;
        for function in self.creature_hook_functions(hook, names)? {
            let args = to_values(&self.lua, args).map_err(LuaError::Init)?;
            // One failing script must not keep the others from running.
            let ret: MultiValue = self.call_lua(&function, args).unwrap_or_else(|e| {
                tracing::error!(hook = ?hook, error = %e, "CreatureEvent failed");
                MultiValue::new()
            });
            reply = to_reply(ret.front());
            if reply.refuses() {
                break;
            }
        }
        Ok(reply)
    }

    /// `onHealthChange(creature, attacker, primaryDamage, primaryType, secondaryDamage,
    /// secondaryType, origin)`: each script gets what the one before it returned.
    pub fn call_health_change(
        &self,
        names: &[String],
        creature: u64,
        attacker: Option<u64>,
        damage: ScriptDamage,
        origin: i32,
    ) -> Result<ScriptDamage, LuaError> {
        let mut damage = damage;
        for function in self.creature_hook_functions(CreatureHook::HealthChange, Some(names))? {
            let args = [
                EventArg::Creature(creature),
                attacker.map_or(EventArg::Nil, EventArg::Creature),
                EventArg::int(damage.primary.1),
                EventArg::int(damage.primary.0),
                EventArg::int(damage.secondary.1),
                EventArg::int(damage.secondary.0),
                EventArg::int(origin),
            ];
            let args = to_values(&self.lua, &args).map_err(LuaError::Init)?;
            match self.call_lua(&function, args) {
                Ok(ret) => damage = damage_from(&ret, damage),
                Err(e) => tracing::error!(error = %e, "onHealthChange failed"),
            }
        }
        Ok(damage)
    }
}

#[cfg(test)]
#[path = "script_events_tests.rs"]
mod tests;
