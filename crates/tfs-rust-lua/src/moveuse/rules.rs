//! The registered `moveuse.dat` rules and the `HandleEvent` loop that runs them.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use mlua::{Function, Lua, Value};

use super::event::ItemRuleEvent;
use super::types::{MoveUseKind, MoveUseObjects};
use crate::runtime::{LuaError, LuaRuntime};

/// `HandleEvent` refuses to run when it is already nested this deep
/// (`moveuse.cc:1497`: `RecursionDepth > 10`).
pub const MOVEUSE_MAX_RECURSION: u32 = 10;

thread_local! {
    static RECURSION: Cell<u32> = const { Cell::new(0) };
}

struct RecursionGuard;

impl Drop for RecursionGuard {
    fn drop(&mut self) {
        RECURSION.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// One rule: its conditions (`None` when it has none but `IsType`) and its actions.
#[derive(Clone)]
struct Rule {
    conditions: Option<Function>,
    actions: Function,
}

/// Rules per event and `Obj1` type, in load order. Every 7.72 rule starts with
/// `IsType (Obj1,X)`, so keeping them per type and in file order tries them in the same
/// order as `HandleEvent`'s walk over the whole section.
#[derive(Default)]
pub struct MoveUseRules {
    by_type: HashMap<(MoveUseKind, u16), Vec<Rule>>,
}

impl MoveUseRules {
    /// How many rules are registered.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_type.values().map(Vec::len).sum()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_type.is_empty()
    }
}

/// `ItemRules` global: `ItemRules.use(type, conditions, actions)` and the other sections, and
/// the object constants `ItemRules.OBJ1` ... that `GetEventObject` numbers.
pub fn register_moveuse_globals(lua: &Lua) -> mlua::Result<()> {
    lua.set_app_data(MoveUseRules::default());
    let table = lua.create_table()?;
    for (name, kind) in [
        ("use", MoveUseKind::Use),
        ("multiUse", MoveUseKind::MultiUse),
        ("movement", MoveUseKind::Movement),
        ("collision", MoveUseKind::Collision),
        ("separation", MoveUseKind::Separation),
    ] {
        table.set(
            name,
            lua.create_function(
                move |lua, (type_id, conditions, actions): (u16, Value, Function)| {
                    let conditions = match conditions {
                        Value::Nil => None,
                        Value::Function(f) => Some(f),
                        _ => {
                            return Err(mlua::Error::runtime(
                                "ItemRules rule: conditions must be a function or nil",
                            ));
                        }
                    };
                    let mut rules = lua
                        .app_data_mut::<MoveUseRules>()
                        .ok_or_else(|| mlua::Error::runtime("ItemRules not registered"))?;
                    rules
                        .by_type
                        .entry((kind, type_id))
                        .or_default()
                        .push(Rule {
                            conditions,
                            actions,
                        });
                    Ok(())
                },
            )?,
        )?;
    }
    table.set("NONE", 0)?;
    table.set("OBJ1", 1)?;
    table.set("OBJ2", 2)?;
    table.set("USER", 3)?;
    table.set("TEMP", 4)?;
    lua.globals().set("ItemRules", table)?;
    Ok(())
}

/// Forget every registered rule (before a reload).
pub fn clear_moveuse_rules(lua: &Lua) {
    if let Some(mut rules) = lua.app_data_mut::<MoveUseRules>() {
        rules.by_type.clear();
    }
}

/// Whether any rule of `kind` starts with `IsType (Obj1,type_id)`.
#[must_use]
pub fn has_moveuse_rules(runtime: &LuaRuntime, kind: MoveUseKind, type_id: u16) -> bool {
    runtime
        .lua
        .app_data_ref::<MoveUseRules>()
        .is_some_and(|r| r.by_type.contains_key(&(kind, type_id)))
}

/// `HandleEvent` (`moveuse.cc:1494-1533`) for the rules of `kind` on `type_id`:
/// `None` when there are none, else whether a rule ran. Each rule starts with an empty
/// `Temp`; its conditions short-circuit; the first rule whose conditions hold runs its
/// actions and ends the event.
pub fn dispatch_moveuse(
    runtime: &LuaRuntime,
    kind: MoveUseKind,
    type_id: u16,
    objects: MoveUseObjects,
) -> Result<Option<bool>, LuaError> {
    let lua = &runtime.lua;
    let rules: Vec<Rule> = match lua.app_data_ref::<MoveUseRules>() {
        Some(r) => match r.by_type.get(&(kind, type_id)) {
            Some(list) => list.clone(),
            None => return Ok(None),
        },
        None => return Ok(None),
    };
    let depth = RECURSION.with(Cell::get);
    if depth > MOVEUSE_MAX_RECURSION {
        tracing::error!(
            ?kind,
            type_id,
            "HandleEvent: endless loop in the move/use system"
        );
        return Ok(Some(false));
    }
    RECURSION.with(|d| d.set(depth + 1));
    let _guard = RecursionGuard;

    let event = lua
        .create_userdata(ItemRuleEvent::new(kind, objects))
        .map_err(LuaError::Init)?;
    for rule in rules {
        if let Ok(mut e) = event.borrow_mut::<ItemRuleEvent>() {
            e.objects.temp = super::types::MoveUseObject::None;
        }
        let holds = match &rule.conditions {
            None => true,
            Some(f) => match runtime.call_lua::<bool>(f, event.clone()) {
                Ok(b) => b,
                Err(e) => {
                    tracing::error!(?kind, type_id, "moveuse rule conditions failed: {e}");
                    false
                }
            },
        };
        if holds {
            if let Err(e) = runtime.call_lua::<()>(&rule.actions, event.clone()) {
                tracing::error!(?kind, type_id, "moveuse rule actions failed: {e}");
            }
            return Ok(Some(true));
        }
    }
    Ok(Some(false))
}

/// Load `data/scripts/item_rules/**/*.lua` in path order, replacing earlier rules.
pub fn load_moveuse_scripts(runtime: &LuaRuntime, data_dir: &Path) -> usize {
    clear_moveuse_rules(&runtime.lua);
    let dir = data_dir.join("scripts/item_rules");
    if !dir.exists() {
        return 0;
    }
    let mut files: Vec<PathBuf> = Vec::new();
    crate::combat_scripts::collect_lua_files(&dir, &mut files);
    files.sort();
    for path in &files {
        let name = path.display().to_string();
        match std::fs::read_to_string(path) {
            Ok(src) => {
                if let Err(e) = runtime.exec_chunk(&name, &src) {
                    tracing::warn!("Failed to load item rule script {name}: {e}");
                }
            }
            Err(e) => tracing::warn!("Failed to read item rule script {name}: {e}"),
        }
    }
    let count = runtime
        .lua
        .app_data_ref::<MoveUseRules>()
        .map_or(0, |r| r.len());
    tracing::info!(rules = count, files = files.len(), "Loaded moveuse rules");
    count
}
