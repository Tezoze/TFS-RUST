//! Drain `_pending_creature_events` and dispatch revscript CreatureEvents by name.
//!
//! Pack surface: TFS `CreatureEvents::registerLuaEvent` / `playerLogin` / `playerLogout`
//! / `Creature::onDeath` / `Creature::onKill` (`creatureevent.cpp`, `creature.cpp`).
//! Reload stance (a): the name map is replaced wholesale on each scripts-interface scan.

use std::collections::HashMap;

use mlua::{Function, Table, Value};
use tfs_rust_common::script_event::CreatureHook;

use crate::context::CreatureRef;
use crate::runtime::{CallbackRef, LuaError, LuaRuntime};

/// Event kinds the server calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureEventKind {
    Login,
    Logout,
    Death,
    Kill,
    Hook(CreatureHook),
}

/// The function a script writes for each kind. It decides the kind; `:type("..")` is not needed.
const KINDS: &[(CreatureEventKind, &str)] = &[
    (CreatureEventKind::Login, "onLogin"),
    (CreatureEventKind::Logout, "onLogout"),
    (CreatureEventKind::Death, "onDeath"),
    (CreatureEventKind::Kill, "onKill"),
    (CreatureEventKind::Hook(CreatureHook::Advance), "onAdvance"),
    (CreatureEventKind::Hook(CreatureHook::Think), "onThink"),
    (
        CreatureEventKind::Hook(CreatureHook::PrepareDeath),
        "onPrepareDeath",
    ),
    (
        CreatureEventKind::Hook(CreatureHook::TextEdit),
        "onTextEdit",
    ),
    (
        CreatureEventKind::Hook(CreatureHook::HealthChange),
        "onHealthChange",
    ),
    (
        CreatureEventKind::Hook(CreatureHook::ExtendedOpcode),
        "onExtendedOpcode",
    ),
    (
        CreatureEventKind::Hook(CreatureHook::ModalWindow),
        "onModalWindow",
    ),
];

/// Names that must never enter the registry (Phase 2.4).
/// Old scripts may call `registerEvent("DropLoot")`: warned about and ignored.
const BLOCKED_CREATURE_EVENT_NAMES: &[&str] = &["DropLoot", "RegenerateStamina"];

pub fn is_blocked_creature_event_name(name: &str) -> bool {
    BLOCKED_CREATURE_EVENT_NAMES.contains(&name)
}

/// The extra `onDeath` arguments: TFS `CreatureEvent::executeOnDeath(creature, corpse,
/// killer, mostDamageKiller, lastHitUnjustified, mostDamageUnjustified)` (`creatureevent.cpp`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeathEventArgs {
    /// The corpse item on the death tile, when one was laid.
    pub corpse: Option<crate::context::ItemId>,
    /// The creature that did the most damage.
    pub most_damage_killer: Option<crate::context::CreatureId>,
    pub last_hit_unjustified: bool,
    pub most_damage_unjustified: bool,
}

pub struct RegisteredCreatureEvent {
    pub kind: CreatureEventKind,
    pub callback: CallbackRef,
}

impl LuaRuntime {
    pub fn has_creature_event(&self, name: &str) -> bool {
        self.creature_events.borrow().contains_key(name)
    }

    /// Drain `_pending_creature_events` into a replaceable name map.
    ///
    /// C++: `CreatureEvents::registerLuaEvent` overwrites by name.
    pub fn install_pending_creature_events(&self) -> Result<(), LuaError> {
        let pending: Table = self.lua.globals().get("_pending_creature_events")?;
        let mut map = HashMap::new();
        let len = pending.len()?;
        for i in 1..=len {
            let table: Table = pending.get(i)?;
            let name: String = table.get("name")?;
            if is_blocked_creature_event_name(&name) {
                tracing::warn!(
                    name = %name,
                    "CreatureEvent not registrable (native death/loot owns this hook)"
                );
                continue;
            }
            let Some(kind) = infer_creature_event_kind(&table)? else {
                tracing::warn!(
                    name = %name,
                    "CreatureEvent has none of the functions the server calls (docs/OWN_CONTENT.md)"
                );
                continue;
            };
            let field = kind.lua_field();
            let func: Function = table.get(field)?;
            let key = self.lua.create_registry_value(func)?;
            map.insert(
                name,
                RegisteredCreatureEvent {
                    kind,
                    callback: CallbackRef::from_registry_key(key),
                },
            );
        }

        let names = self.lua.create_table()?;
        for name in map.keys() {
            names.set(name.as_str(), true)?;
        }
        self.lua.globals().set("_creature_event_registry", names)?;
        self.creature_hooks.set(
            map.values()
                .filter_map(|ev| match ev.kind {
                    CreatureEventKind::Hook(hook) => Some(1 << hook as u8),
                    _ => None,
                })
                .fold(0, |all, bit| all | bit),
        );
        *self.creature_events.borrow_mut() = map;
        Ok(())
    }

    /// Whether any script has a `hook` event: the cheap question to ask before a call.
    pub fn has_creature_hook(&self, hook: CreatureHook) -> bool {
        self.creature_hooks.get() & (1 << hook as u8) != 0
    }

    /// The scripts of `hook`: those in `names`, in that order, or all in the order of names.
    pub(crate) fn creature_hook_functions(
        &self,
        hook: CreatureHook,
        names: Option<&[String]>,
    ) -> Result<Vec<Function>, LuaError> {
        if !self.has_creature_hook(hook) {
            return Ok(Vec::new());
        }
        let events = self.creature_events.borrow();
        let kind = CreatureEventKind::Hook(hook);
        let mut found: Vec<(&String, &RegisteredCreatureEvent)> = match names {
            Some(names) => names
                .iter()
                .filter_map(|n| events.get_key_value(n))
                .collect(),
            None => events.iter().collect(),
        };
        found.retain(|(_, ev)| ev.kind == kind);
        if names.is_none() {
            found.sort_unstable_by_key(|(name, _)| *name);
        }
        found
            .into_iter()
            .map(|(_, ev)| {
                self.lua
                    .registry_value(ev.callback.registry_key())
                    .map_err(LuaError::Init)
            })
            .collect()
    }

    /// Every registered event of `kind` — TFS `CreatureEvents::playerLogin` / `playerLogout`
    /// (`creatureevent.cpp`) walk the name-sorted map and stop at the first `false`.
    pub fn fire_creature_events_of_kind(
        &self,
        kind: CreatureEventKind,
        creature: crate::context::CreatureId,
    ) -> Result<bool, LuaError> {
        let mut names: Vec<String> = self
            .creature_events
            .borrow()
            .iter()
            .filter(|(_, ev)| ev.kind == kind)
            .map(|(name, _)| name.clone())
            .collect();
        names.sort_unstable();
        for name in names {
            if !self.invoke_creature_event(&name, kind, creature, None, None)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Fire named events of `kind` that the player registered (`Player:registerEvent`).
    pub fn fire_registered_creature_events(
        &self,
        kind: CreatureEventKind,
        creature: crate::context::CreatureId,
        other: Option<crate::context::CreatureId>,
        names: &[String],
        death: Option<DeathEventArgs>,
    ) -> Result<(), LuaError> {
        for name in names {
            let matches = self
                .creature_events
                .borrow()
                .get(name)
                .is_some_and(|ev| ev.kind == kind);
            if !matches {
                continue;
            }
            let _ = self.invoke_creature_event(name, kind, creature, other, death)?;
        }
        Ok(())
    }

    fn invoke_creature_event(
        &self,
        name: &str,
        kind: CreatureEventKind,
        creature: crate::context::CreatureId,
        other: Option<crate::context::CreatureId>,
        death: Option<DeathEventArgs>,
    ) -> Result<bool, LuaError> {
        // The borrow ends before the call: a script may ask for a reload.
        let function: Function = {
            let map = self.creature_events.borrow();
            let Some(ev) = map.get(name).filter(|ev| ev.kind == kind) else {
                return Ok(true);
            };
            self.lua
                .registry_value(ev.callback.registry_key())
                .map_err(LuaError::Init)?
        };
        let actor = self
            .lua
            .create_userdata(CreatureRef(creature))
            .map_err(LuaError::Init)?;
        let value: Value = match kind {
            CreatureEventKind::Login | CreatureEventKind::Logout => {
                self.call_lua(&function, actor)?
            }
            CreatureEventKind::Kill => {
                let target = match other {
                    Some(id) => Value::UserData(
                        self.lua
                            .create_userdata(CreatureRef(id))
                            .map_err(LuaError::Init)?,
                    ),
                    None => Value::Nil,
                };
                self.call_lua(&function, (actor, target))?
            }
            CreatureEventKind::Death => {
                let killer = match other {
                    Some(id) => Value::UserData(
                        self.lua
                            .create_userdata(CreatureRef(id))
                            .map_err(LuaError::Init)?,
                    ),
                    None => Value::Nil,
                };
                // TFS `executeOnDeath(creature, corpse, killer, mostDamage, unjust, mostUnjust)`.
                let death = death.unwrap_or_default();
                // TFS pushes the corpse with `setItemMetatable`: a corpse is a Container.
                let corpse = match death.corpse {
                    Some(id) => crate::userdata::item::push_item_userdata(&self.lua, id)
                        .map_err(LuaError::Init)?,
                    None => Value::Nil,
                };
                let most_damage_killer = match death.most_damage_killer {
                    Some(id) => Value::UserData(
                        self.lua
                            .create_userdata(CreatureRef(id))
                            .map_err(LuaError::Init)?,
                    ),
                    None => Value::Nil,
                };
                self.call_lua(
                    &function,
                    (
                        actor,
                        corpse,
                        killer,
                        most_damage_killer,
                        death.last_hit_unjustified,
                        death.most_damage_unjustified,
                    ),
                )?
            }
            // `call_creature_hook` runs these.
            CreatureEventKind::Hook(_) => return Ok(true),
        };
        Ok(lua_truthy(value))
    }
}

/// TFS `LuaScriptInterface::callFunction` reads the result with `getBoolean`
/// (`lua_toboolean`): `nil` / no return value / `false` are false, anything else true.
fn lua_truthy(value: Value) -> bool {
    !matches!(value, Value::Nil | Value::Boolean(false))
}

fn infer_creature_event_kind(table: &Table) -> Result<Option<CreatureEventKind>, LuaError> {
    for (kind, field) in KINDS {
        if has_function(table, field)? {
            return Ok(Some(*kind));
        }
    }
    Ok(None)
}

fn has_function(table: &Table, key: &str) -> Result<bool, LuaError> {
    match table.get::<Value>(key)? {
        Value::Function(_) => Ok(true),
        _ => Ok(false),
    }
}

impl CreatureEventKind {
    fn lua_field(self) -> &'static str {
        KINDS
            .iter()
            .find(|(kind, _)| *kind == self)
            .map_or("", |(_, field)| field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime_with_event(src: &str) -> LuaRuntime {
        let runtime = LuaRuntime::new().expect("runtime");
        runtime.exec_chunk("ce_test", src).expect("exec");
        runtime.install_pending_creature_events().expect("install");
        runtime
    }

    #[test]
    fn drain_is_name_keyed_and_replaceable() {
        let runtime = runtime_with_event(
            r#"
            local e = CreatureEvent("Alpha")
            function e.onLogin(player) return true end
            e:register()
            "#,
        );
        assert!(runtime.has_creature_event("Alpha"));

        runtime
            .reset_pending_script_event_tables()
            .expect("reset pending");
        runtime
            .exec_chunk(
                "ce_replace",
                r#"
                local e = CreatureEvent("Beta")
                function e.onLogin(player) return true end
                e:register()
                "#,
            )
            .expect("exec replace");
        runtime
            .install_pending_creature_events()
            .expect("install replace");
        assert!(!runtime.has_creature_event("Alpha"));
        assert!(runtime.has_creature_event("Beta"));
    }

    #[test]
    fn droploot_and_regeneratestamina_are_not_registered() {
        let runtime = runtime_with_event(
            r#"
            local drop = CreatureEvent("DropLoot")
            function drop.onDeath(player) return true end
            drop:register()
            local stam = CreatureEvent("RegenerateStamina")
            function stam.onLogin(player) return true end
            stam:register()
            local ok = CreatureEvent("PlayerDeath")
            function ok.onDeath(player) return true end
            ok:register()
            "#,
        );
        assert!(!runtime.has_creature_event("DropLoot"));
        assert!(!runtime.has_creature_event("RegenerateStamina"));
        assert!(runtime.has_creature_event("PlayerDeath"));
    }

    #[test]
    fn login_kind_invokes_callback() {
        let runtime = runtime_with_event(
            r#"
            LOGIN_FIRED = 0
            local e = CreatureEvent("PlayerLogin")
            function e.onLogin(player)
                LOGIN_FIRED = LOGIN_FIRED + 1
                return true
            end
            e:register()
            "#,
        );
        runtime
            .fire_creature_events_of_kind(CreatureEventKind::Login, 1)
            .expect("fire login");
        let fired: i32 = runtime
            .lua
            .globals()
            .get("LOGIN_FIRED")
            .expect("LOGIN_FIRED");
        assert_eq!(fired, 1);
    }

    #[test]
    fn logout_false_propagates() {
        let runtime = runtime_with_event(
            r#"
            local e = CreatureEvent("PlayerLogout")
            function e.onLogout(player) return false end
            e:register()
            "#,
        );
        let allow = runtime
            .fire_creature_events_of_kind(CreatureEventKind::Logout, 1)
            .expect("fire logout");
        assert!(!allow);
    }

    #[test]
    fn death_only_fires_registered_names() {
        let runtime = runtime_with_event(
            r#"
            DEATH_FIRED = 0
            local e = CreatureEvent("PlayerDeath")
            function e.onDeath(player)
                DEATH_FIRED = DEATH_FIRED + 1
            end
            e:register()
            "#,
        );
        runtime
            .fire_registered_creature_events(
                CreatureEventKind::Death,
                1,
                None,
                &["NotRegistered".into()],
                None,
            )
            .expect("fire none");
        let fired: i32 = runtime.lua.globals().get("DEATH_FIRED").expect("counter");
        assert_eq!(fired, 0);
        runtime
            .fire_registered_creature_events(
                CreatureEventKind::Death,
                1,
                None,
                &["PlayerDeath".into()],
                None,
            )
            .expect("fire death");
        let fired: i32 = runtime.lua.globals().get("DEATH_FIRED").expect("counter");
        assert_eq!(fired, 1);
    }

    #[test]
    fn login_false_or_nil_refuses_and_stops_in_name_order() {
        // TFS `playerLogin` walks the name-sorted map and stops at the first false;
        // `callFunction` reads a missing return value as false.
        let runtime = runtime_with_event(
            r#"
            ORDER = ""
            local b = CreatureEvent("B_Refuse")
            function b.onLogin(player) ORDER = ORDER .. "B" end
            b:register()
            local a = CreatureEvent("A_Allow")
            function a.onLogin(player) ORDER = ORDER .. "A" return true end
            a:register()
            local c = CreatureEvent("C_Never")
            function c.onLogin(player) ORDER = ORDER .. "C" return true end
            c:register()
            "#,
        );
        let allow = runtime
            .fire_creature_events_of_kind(CreatureEventKind::Login, 1)
            .expect("fire login");
        assert!(!allow);
        let order: String = runtime.lua.globals().get("ORDER").expect("ORDER");
        assert_eq!(order, "AB");
    }

    #[test]
    fn death_passes_corpse_and_unjustified_flags() {
        let runtime = runtime_with_event(
            r#"
            local e = CreatureEvent("PlayerDeath")
            function e.onDeath(creature, corpse, killer, mostDamage, unjust, mostUnjust)
                CORPSE_SEEN = corpse ~= nil
                UNJUST = unjust
                MOST_UNJUST = mostUnjust
            end
            e:register()
            "#,
        );
        runtime
            .fire_registered_creature_events(
                CreatureEventKind::Death,
                1,
                None,
                &["PlayerDeath".into()],
                Some(DeathEventArgs {
                    corpse: Some(9),
                    most_damage_killer: None,
                    last_hit_unjustified: true,
                    most_damage_unjustified: false,
                }),
            )
            .expect("fire death");
        let g = runtime.lua.globals();
        assert!(g.get::<bool>("CORPSE_SEEN").expect("corpse"));
        assert!(g.get::<bool>("UNJUST").expect("unjust"));
        assert!(!g.get::<bool>("MOST_UNJUST").expect("most unjust"));
    }

    #[test]
    fn extendedopcode_registers() {
        let runtime = runtime_with_event(
            r#"
            local e = CreatureEvent("ExtendedOpcode")
            function e.onExtendedOpcode(player, opcode, buffer)
            end
            e:register()
            "#,
        );
        assert!(runtime.has_creature_event("ExtendedOpcode"));
    }
}
