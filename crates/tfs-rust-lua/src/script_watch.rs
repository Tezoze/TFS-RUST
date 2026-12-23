//! Finds scripts that load but do nothing. Each folder of `data/scripts/` is read for its own
//! types only, so an `Action` in `talkactions/` would be lost, as is an object on which
//! `register()` is never called. Both are logged with the file and the fix.

use std::cell::RefCell;

use mlua::Lua;

use crate::runtime::{LuaError, LuaRuntime};

/// The types a script can register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptType {
    Action,
    TalkAction,
    MoveEvent,
    CreatureEvent,
    GlobalEvent,
    EventCallback,
    Channel,
    Spell,
    Weapon,
    NpcType,
}

impl ScriptType {
    /// Its name in Lua.
    fn name(self) -> &'static str {
        match self {
            Self::Action => "Action",
            Self::TalkAction => "TalkAction",
            Self::MoveEvent => "MoveEvent",
            Self::CreatureEvent => "CreatureEvent",
            Self::GlobalEvent => "GlobalEvent",
            Self::EventCallback => "EventCallback",
            Self::Channel => "Channel",
            Self::Spell => "Spell",
            Self::Weapon => "Weapon",
            Self::NpcType => "NpcType",
        }
    }

    /// The folder that is read for it.
    fn folder(self) -> &'static str {
        match self {
            Self::Action => "data/scripts/actions/",
            Self::TalkAction => "data/scripts/talkactions/",
            Self::MoveEvent => "data/scripts/movements/",
            Self::CreatureEvent => "data/scripts/creaturescripts/",
            Self::GlobalEvent => "data/scripts/globalevents/",
            Self::EventCallback => "data/scripts/eventcallbacks/",
            Self::Channel => "data/scripts/chatchannels/",
            Self::Spell => "data/scripts/spells/",
            Self::Weapon => "data/scripts/weapons/",
            Self::NpcType => "data/npc/scripts/",
        }
    }
}

struct Seen {
    kind: ScriptType,
    /// Address of the Lua object. The memory of a dropped object can hold a later one, so the
    /// last entry of an address is the live one.
    address: usize,
    registered: bool,
}

/// The script file that is running and what it made.
struct Running {
    file: String,
    seen: Vec<Seen>,
}

/// `None` while no file is loading.
#[derive(Default)]
struct Watch(RefCell<Option<Running>>);

/// Call once per VM, before the constructors can run.
pub(crate) fn install(lua: &Lua) {
    lua.set_app_data(Watch::default());
}

fn with_seen(lua: &Lua, f: impl FnOnce(&mut Vec<Seen>)) {
    if let Some(watch) = lua.app_data_ref::<Watch>()
        && let Some(running) = watch.0.borrow_mut().as_mut()
    {
        f(&mut running.seen);
    }
}

/// The path of the script file that is loading, for messages.
pub(crate) fn file(lua: &Lua) -> String {
    let watch = lua.app_data_ref::<Watch>();
    let file = watch.and_then(|w| w.0.borrow().as_ref().map(|r| r.file.clone()));
    file.unwrap_or_else(|| "<lua>".into())
}

/// A script made an object with a `register()` method.
pub(crate) fn made(lua: &Lua, kind: ScriptType, address: usize) {
    with_seen(lua, |seen| {
        seen.push(Seen {
            kind,
            address,
            registered: false,
        });
    });
}

/// A script called `register()`.
pub(crate) fn registered(lua: &Lua, kind: ScriptType, address: usize) {
    with_seen(lua, |seen| {
        let object = seen
            .iter_mut()
            .rev()
            .find(|s| s.kind == kind && s.address == address);
        match object {
            Some(object) => object.registered = true,
            None => seen.push(Seen {
                kind,
                address,
                registered: true,
            }),
        }
    });
}

/// Give a script object its `register()`, which puts it in the global table `pending`.
pub(crate) fn add_register(
    lua: &Lua,
    object: &mlua::Table,
    kind: ScriptType,
    pending: &'static str,
) -> mlua::Result<()> {
    made(lua, kind, object.to_pointer() as usize);
    object.set(
        "register",
        lua.create_function(move |lua, this: mlua::Table| {
            registered(lua, kind, this.to_pointer() as usize);
            let pending: mlua::Table = lua.globals().get(pending)?;
            pending.set(pending.len()? + 1, this)
        })?,
    )
}

/// What is wrong with a file from a folder that is read for `own`.
fn problems(seen: &[Seen], own: &[ScriptType]) -> Vec<String> {
    let mut out = Vec::new();
    let mut done = Vec::new();
    for kind in seen.iter().map(|s| s.kind) {
        if done.contains(&kind) {
            continue;
        }
        done.push(kind);
        let name = kind.name();
        let count = |registered: bool| {
            seen.iter()
                .filter(|s| s.kind == kind && s.registered == registered)
                .count()
        };
        let (used, forgotten) = (count(true), count(false));
        if used > 0 && !own.contains(&kind) {
            out.push(format!(
                "its {name} is not used: this folder is not read for that type; move it to {}",
                kind.folder()
            ));
        }
        if forgotten > 0 {
            out.push(format!(
                "{forgotten} {name} made without a call of :register(), so nothing uses it; \
                 call :register() on it as the last step"
            ));
        }
    }
    out
}

impl LuaRuntime {
    /// Run a script file of a folder that is read for the types `own`, and log what it
    /// registers in vain. An error of the script itself is returned as before.
    pub(crate) fn exec_script_file(
        &self,
        file: &str,
        chunk_name: &str,
        chunk: &str,
        own: &[ScriptType],
    ) -> Result<(), LuaError> {
        self.set_watch(Some(Running {
            file: file.to_string(),
            seen: Vec::new(),
        }));
        let result = self.exec_chunk(chunk_name, chunk);
        self.note_unregistered_event_callback();
        let seen = self.set_watch(None).map_or_else(Vec::new, |r| r.seen);
        result?;
        for problem in problems(&seen, own) {
            tracing::warn!("{file}: {problem}");
        }
        Ok(())
    }

    fn set_watch(&self, running: Option<Running>) -> Option<Running> {
        self.lua
            .app_data_ref::<Watch>()
            .and_then(|watch| watch.0.replace(running))
    }

    /// `EventCallback` is one shared table (`data/scripts/lib/event_callbacks.lua`): a function
    /// put on it stays there until `register()`. Take a forgotten one off, or it would count
    /// for the next file.
    fn note_unregistered_event_callback(&self) {
        let Ok(shared) = self.lua.globals().get::<mlua::Table>("EventCallback") else {
            return;
        };
        if shared
            .raw_get("call")
            .is_ok_and(|v: mlua::Value| !v.is_nil())
        {
            made(&self.lua, ScriptType::EventCallback, 0);
            let _ = shared.raw_set("type", mlua::Value::Nil);
            let _ = shared.raw_set("call", mlua::Value::Nil);
        }
    }
}

/// The `EventCallback` of scripts that run before the library, and the functions the library
/// calls when a script uses its `EventCallback` outside the event folders or wrongly.
pub(crate) fn register_event_callback_stub(lua: &Lua) -> mlua::Result<()> {
    lua.globals().set(
        "_event_callback_not_used",
        lua.create_function(|lua, ()| {
            registered(lua, ScriptType::EventCallback, 0);
            Ok(())
        })?,
    )?;
    lua.globals().set(
        "_event_callback_problem",
        lua.create_function(|lua, problem: String| {
            tracing::warn!("{}: {problem}", file(lua));
            Ok(())
        })?,
    )?;
    lua.load(
        "EventCallback = setmetatable({}, {\n\
           __index = function() return function() return false end end,\n\
           __newindex = function() _event_callback_not_used() end,\n\
           __call = function() return false end,\n\
         })",
    )
    .set_name("event_callback_stub")
    .exec()
}
