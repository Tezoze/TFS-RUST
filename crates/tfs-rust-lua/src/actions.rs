//! Action registry and Lua loader (`data/scripts/actions/**`).
//!
//! C++ reference: `src/actions.cpp` `Actions::registerLuaEvent` / `Action::executeUse`.
//! Self-registering Lua mirrors TalkAction / Channel (plain table + `:register()`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tfs_rust_common::DataPaths;

use crate::runtime::{LuaError, LuaRuntime, PendingAction};

/// Action definition loaded from a revscript (`Action():id(…):register()`).
///
/// C++ reference: `actions.h` `Action` — item id / action id maps + `onUse` + `allowFarUse`.
#[derive(Debug)]
pub struct ActionDef {
    pub item_ids: Vec<u16>,
    pub action_ids: Vec<u16>,
    pub unique_ids: Vec<u16>,
    pub on_use: Option<Arc<mlua::RegistryKey>>,
    /// C++ `Action::allowFarUse` — `actions.h`. Default `false`.
    pub allow_far_use: bool,
    /// From the operator's own folder: it is asked before the server's native rules.
    pub own: bool,
}

impl From<PendingAction> for ActionDef {
    fn from(pending: PendingAction) -> Self {
        Self {
            item_ids: pending.item_ids,
            action_ids: pending.action_ids,
            unique_ids: pending.unique_ids,
            on_use: pending.on_use.map(Arc::new),
            allow_far_use: pending.allow_far_use,
            own: false,
        }
    }
}

/// Inject `actionIds` + tool ID tables from `data/defs/tools.lua`, plus
/// `table.contains` and `getPlayerFlagValue` from `data/global.lua` without
/// loading `lib.lua` or `compat.lua`.
///
/// `getFormattedWorldTime` is a native global (`LuaRuntime::new`).
/// Enables tools scripts that read `actionIds.*`, `Fields`, `ropeSpots`, and [`watch.lua`].
pub fn inject_door_tables_from_global(
    runtime: &LuaRuntime,
    data_dir: &Path,
) -> Result<(), LuaError> {
    let tools_path = runtime.data_file(data_dir, "defs/tools.lua");
    let tools_src = std::fs::read_to_string(&tools_path)
        .map_err(|e| LuaError::ScriptIo(tools_path.display().to_string(), e.to_string()))?;
    let tools_val: mlua::Value = runtime
        .lua
        .load(&tools_src)
        .set_name("defs/tools.lua")
        .eval()
        .map_err(LuaError::Init)?;
    let mlua::Value::Table(tools) = tools_val else {
        return Err(LuaError::ScriptIo(
            tools_path.display().to_string(),
            "tools.lua must return a table".into(),
        ));
    };
    let globals = runtime.lua.globals();
    for key in [
        "actionIds",
        "Fields",
        "ropeSpots",
        "jungleGrass",
        "pickGrounds",
        "sandIds",
        "holeId",
        "holes",
        "corpseIds",
    ] {
        let v: mlua::Value = tools.get(key).unwrap_or(mlua::Value::Nil);
        globals.set(key, v).map_err(LuaError::Init)?;
    }

    let path = data_dir.join("global.lua");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| LuaError::ScriptIo(path.display().to_string(), e.to_string()))?;
    // Windows Git (`core.autocrlf=true` with `* text=auto`) checks this file
    // out as CRLF. The closer search below is `\nend\n`, which does not match
    // `\r\nend\r\n`, so `table.contains` never lands and boot aborts.
    let text = normalize_lua_newlines(&text);

    let contains_start = text.find("table.contains = function").ok_or_else(|| {
        LuaError::ScriptIo(
            path.display().to_string(),
            "missing table.contains in global.lua".into(),
        )
    })?;
    let contains_rest = &text[contains_start..];
    let contains_end = contains_rest.find("\nend\n").ok_or_else(|| {
        LuaError::ScriptIo(
            path.display().to_string(),
            "unterminated table.contains in global.lua".into(),
        )
    })?;
    let contains = &contains_rest[..=contains_end + 3];

    let flag_helper = "function getPlayerFlagValue(cid, flag) local p = Player(cid) return p ~= nil and p:hasFlag(flag) or false end";

    let chunk = format!("{contains}\n\n{flag_helper}\n");
    runtime.exec_chunk("door_tables_from_global", &chunk)
}

/// LF-normalize Lua source so line-oriented slices match Windows checkouts.
fn normalize_lua_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Load `data/formulas/<mechanicsVersion>.lua` into the **game** Lua VM so scripts can read
/// the era's `formulas` and `rules` tables.
///
/// Same source file the core `load_mechanics` parser uses (separate VM for
/// Tier-1/Tier-2 hooks). Missing file is an error.
pub fn inject_era_formulas(
    runtime: &LuaRuntime,
    data_dir: &Path,
    version: u16,
) -> Result<(), LuaError> {
    let path = era_formulas_path(data_dir, version);
    if let Err(e) = std::fs::metadata(&path) {
        return Err(LuaError::ScriptIo(
            path.display().to_string(),
            e.to_string(),
        ));
    }
    runtime.sync_instruction_budget();
    crate::instruction_budget::with_lua_instruction_budget(&runtime.lua, || {
        exec_era_formulas(&runtime.lua, data_dir, version)?;
        lay_own_formulas(&runtime.lua, &runtime.own_folders(data_dir), version)
    })
    .map_err(LuaError::Init)
}

fn era_formulas_path(data_dir: &Path, version: u16) -> std::path::PathBuf {
    data_dir.join("formulas").join(format!("{version}.lua"))
}

/// Longest `formulas.base` chain [`exec_era_formulas`] follows.
const MAX_ERA_BASE_DEPTH: u8 = 8;

/// Lays a file's `formulas` and `rules` over those of its base. Tables merge key by key;
/// lists and every other value replace the base's.
const MERGE_ERA_TABLES: &str = r"
local baseFormulas, baseRules = ...
local function merge(base, over)
  for key, value in pairs(over) do
    local under = base[key]
    if type(value) == 'table' and type(under) == 'table' and value[1] == nil and under[1] == nil then
      merge(under, value)
    else
      base[key] = value
    end
  end
  return base
end
if type(baseFormulas) == 'table' and type(formulas) == 'table' then
  formulas = merge(baseFormulas, formulas)
elseif formulas == nil then
  formulas = baseFormulas
end
if type(baseRules) == 'table' and type(rules) == 'table' then
  rules = merge(baseRules, rules)
elseif rules == nil then
  rules = baseRules
end
if type(formulas) == 'table' then
  formulas.base = nil
end
";

/// Run `data/formulas/<version>.lua` in `lua`, leaving its `formulas` and `rules` globals set.
///
/// A file whose `formulas.base` names another version builds on that file: the base runs
/// first, then this file's tables are laid over the base's, so it only lists what it changes.
/// Global functions follow the same order, the later file winning.
pub fn exec_era_formulas(lua: &mlua::Lua, data_dir: &Path, version: u16) -> mlua::Result<()> {
    exec_era_layer(lua, data_dir, version, 0)
}

/// [`exec_era_formulas`] for a data folder with the operator's own folders on top: their
/// `formulas/<version>.lua` lists only what it changes and is laid over the shipped file.
pub fn exec_era_formulas_in(lua: &mlua::Lua, paths: &DataPaths) -> mlua::Result<()> {
    let version = paths.version().raw();
    exec_era_formulas(lua, paths.root(), version)?;
    lay_own_formulas(lua, paths.own_layers(), version)
}

fn lay_own_formulas(lua: &mlua::Lua, own: &[PathBuf], version: u16) -> mlua::Result<()> {
    for folder in own {
        let path = era_formulas_path(folder, version);
        if path.is_file() {
            let below = era_tables(lua)?;
            run_era_file(lua, &path)?;
            merge_era_tables(lua, below)?;
        }
    }
    Ok(())
}

/// The `formulas` and `rules` globals.
fn era_tables(lua: &mlua::Lua) -> mlua::Result<(mlua::Value, mlua::Value)> {
    Ok((lua.globals().get("formulas")?, lua.globals().get("rules")?))
}

fn merge_era_tables(lua: &mlua::Lua, below: (mlua::Value, mlua::Value)) -> mlua::Result<()> {
    lua.load(MERGE_ERA_TABLES)
        .set_name("merge era formulas")
        .call::<()>(below)
}

fn run_era_file(lua: &mlua::Lua, path: &Path) -> mlua::Result<()> {
    let name = path.display().to_string();
    let text =
        std::fs::read_to_string(path).map_err(|e| mlua::Error::runtime(format!("{name}: {e}")))?;
    // A file may set no `rules`; do not leave another file's behind.
    lua.globals().set("formulas", mlua::Value::Nil)?;
    lua.globals().set("rules", mlua::Value::Nil)?;
    lua.load(&text).set_name(name.as_str()).exec()
}

fn exec_era_layer(lua: &mlua::Lua, data_dir: &Path, version: u16, depth: u8) -> mlua::Result<()> {
    let path = era_formulas_path(data_dir, version);
    if depth > MAX_ERA_BASE_DEPTH {
        let name = path.display();
        return Err(mlua::Error::runtime(format!(
            "{name}: formulas.base chain is too long (does a file build on itself?)"
        )));
    }
    run_era_file(lua, &path)?;
    let base = match lua.globals().get::<mlua::Value>("formulas")? {
        mlua::Value::Table(formulas) => match formulas.get::<mlua::Value>("base")? {
            mlua::Value::Integer(v) => u16::try_from(v).ok(),
            mlua::Value::Number(v) if v.fract() == 0.0 && (0.0..=65535.0).contains(&v) => {
                Some(v as u16)
            }
            _ => None,
        },
        _ => None,
    };
    let Some(base) = base else {
        return Ok(());
    };

    // The base goes first so this file's global functions replace the base's; then this file
    // runs again and its tables are laid over the base's.
    exec_era_layer(lua, data_dir, base, depth + 1)?;
    let below = era_tables(lua)?;
    run_era_file(lua, &path)?;
    merge_era_tables(lua, below)
}

/// Load the data-pack lib stage into the runtime: `data/lib/core/**/*.lua`
/// (replicating TVP's `data/global.lua` → `dofile('data/lib/lib.lua')` →
/// `core.lua` dofile chain), then `data/scripts/lib/**/*.lua` (matching TVP's
/// `loadScripts("scripts/lib", true, false)`), then top-level
/// `data/scripts/*.lua` (part of TVP's `loadScripts("scripts", false, false)`
/// recursive scan — the per-subsystem loaders cover the subdirectories).
///
/// C++ reference: `scriptmanager.cpp` `ScriptingManager::loadScriptSystems`
/// (lib stage) + `script.cpp` `Scripts::loadScripts` (recursive sorted scan).
///
/// No file names are hardcoded — the scan picks up whatever the data pack
/// contains. `data/lib/compat/` and `data/lib/debugging/` are skipped (only
/// `data/lib/core/` is scanned; minimal blast radius per
/// `tasks/tools-actions/decisions.md` resolved decision #3). `core.lua` and
/// `lib.lua` are skipped as `dofile` dispatchers: they double-load every core
/// file under a recursive scan, and their CWD-relative `dofile` fails outside
/// the repo root. (Step 11 may replace this scan with the Lua `dofile` chain.)
///
/// Load order is alphabetical (sorted `PathBuf`), matching TVP's `sort(v.begin(),
/// v.end())`. No `data/lib/core/*.lua` file references another at load time
/// (the `storages.lua`-first convention in `core.lua` is for script consumers,
/// not core-file cross-deps), so alphabetical order is safe. The Gap 5
/// assertion ([`assert_required_data_globals`]) is a cheap extra guard on the
/// tools contract; the load itself is the primary defense.
///
/// Lib-stage errors are **fatal and aggregated** (Gap 5a): every IO/exec
/// failure is collected and returned as [`LuaError::LibStageFailures`]. A
/// broken lib file is a boot-blocking defect — the data pack ships with this
/// repo. Content-stage loaders (`load_action_scripts`, spell/weapon scans)
/// stay warn-and-continue so a broken shard script cannot brick the server.
///
/// Idempotent: a successful load sets a flag on [`LuaRuntime`]; later calls
/// return `Ok` without re-exec. `load_spell_scripts` also calls this so isolated
/// so isolated tests get native `Player:conjureItem` plus Lua pack helpers;
/// wipe the scripts-interface bus.
pub fn load_data_lib(runtime: &LuaRuntime, data_dir: &Path) -> Result<(), LuaError> {
    if runtime.is_data_lib_loaded() {
        return Ok(());
    }

    let mut failures: Vec<(String, String)> = Vec::new();

    // `data/lib/core/**/*.lua` — replicates `data/lib/lib.lua` → `core.lua`
    // dofile chain. Recursive scan, sorted (matches TVP's `sort`).
    let core_dir = data_dir.join("lib/core");
    if core_dir.exists() {
        let mut files = runtime.lua_files_in(&core_dir, true);
        files.retain(|p| !is_dofile_dispatcher(p));
        exec_lib_stage_files(runtime, &files, "lib_core", &mut failures);
    } else {
        tracing::warn!("data/lib/core not found: {}", core_dir.display());
    }

    // `data/scripts/lib/**/*.lua` — TVP's `loadScripts("scripts/lib", true,
    // false)`: revscript lib files (`create_functions.lua`,
    // `defaults_move_event.lua`, `event_callbacks.lua`,
    // `helper_constructors.lua`, `register_monster_type.lua`). Recursive scan,
    // sorted. No cross-file load-time deps.
    let scripts_lib_dir = data_dir.join("scripts/lib");
    if scripts_lib_dir.exists() {
        let files = runtime.lua_files_in(&scripts_lib_dir, true);
        exec_lib_stage_files(runtime, &files, "scripts_lib", &mut failures);
    } else {
        tracing::warn!("data/scripts/lib not found: {}", scripts_lib_dir.display());
    }

    // Top-level `data/scripts/*.lua` (non-recursive) — part of TVP's
    // `loadScripts("scripts", false, false)` recursive scan. The per-subsystem
    // loaders (`load_action_scripts`, `load_spell_scripts`, etc.) cover the
    // subdirectories; this picks up the top-level files (`functions.lua`)
    // that no subsystem loader scans. Cross-file calls are inside remaining
    // helper bodies (deferred to use-time), so alphabetical order is safe.
    let scripts_dir = data_dir.join("scripts");
    if scripts_dir.exists() {
        let top_level = runtime.lua_files_in(&scripts_dir, false);
        exec_lib_stage_files(runtime, &top_level, "data_scripts_top", &mut failures);
    }

    if failures.is_empty() {
        runtime.mark_data_lib_loaded();
        Ok(())
    } else {
        Err(LuaError::LibStageFailures(failures))
    }
}

/// `core.lua` / `lib.lua` are `dofile` dispatchers, redundant under a recursive
/// scan. Skip by filename so a copy in `data/lib/core` cannot sneak back in.
fn is_dofile_dispatcher(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|n| n.to_str()),
        Some("core.lua" | "lib.lua")
    )
}

/// Execute each lib-stage file, collecting IO and exec errors instead of
/// aborting at the first. Used by [`load_data_lib`] so boot lists every
/// broken file (Gap 5a). Content-stage loaders must **not** call this — they
/// warn-and-continue per file.
fn exec_lib_stage_files(
    runtime: &LuaRuntime,
    files: &[PathBuf],
    fallback_chunk_name: &str,
    failures: &mut Vec<(String, String)>,
) {
    for path in files {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(fallback_chunk_name);
        match std::fs::read_to_string(path) {
            Ok(src) => {
                if let Err(e) = runtime.exec_chunk(name, &src) {
                    failures.push((path.display().to_string(), e.to_string()));
                }
            }
            Err(e) => {
                failures.push((path.display().to_string(), e.to_string()));
            }
        }
    }
}

/// Expected kind of a required data-pack global, for [`assert_required_data_globals`].
#[derive(Copy, Clone)]
enum GlobalKind {
    Function,
    Table,
}

/// Globals that must exist after [`load_data_lib`] for the tools action scripts
/// (and `functions.lua`) to work at runtime. Asserted at boot so a regressed load
/// order or a missing data file aborts startup with a named list instead of
/// surfacing as a `nil` global inside a rope/shovel click hours later.
///
/// See `tasks/tools-actions/gaps-load.md` Gap 5. `table.contains` is dotted — it lives
/// on the standard `table` library, injected by `inject_door_tables_from_global`.
const REQUIRED_DATA_GLOBALS: &[(&str, GlobalKind)] = &[
    ("onUseRope", GlobalKind::Function),
    ("onUsePick", GlobalKind::Function),
    ("onUseShovel", GlobalKind::Function),
    ("onUseScythe", GlobalKind::Function),
    ("onUseMachete", GlobalKind::Function),
    ("onUseKnife", GlobalKind::Function),
    ("destroyItem", GlobalKind::Function),
    ("checkScarabTile", GlobalKind::Function),
    ("table.contains", GlobalKind::Function),
    ("actionIds", GlobalKind::Table),
    ("formulas", GlobalKind::Table),
];

/// Assert that every global in [`REQUIRED_DATA_GLOBALS`] is present and of the
/// right kind after [`load_data_lib`]. Returns `Err(MissingGlobals)` listing the
/// missing names so a regressed load contract fails fast at boot.
///
/// Cheap extra guard on the tools contract; Gap 5a made the load itself the
/// primary defense (`LuaError::LibStageFailures`). Call immediately after
/// `load_data_lib` (and `inject_door_tables_from_global`, which supplies
/// `table.contains`) — before any action/spell script load that depends on
/// these globals.
pub fn assert_required_data_globals(runtime: &LuaRuntime) -> Result<(), LuaError> {
    let globals = runtime.lua.globals();
    let mut missing: Vec<String> = Vec::new();

    for &(name, kind) in REQUIRED_DATA_GLOBALS {
        // Dotted names (e.g. `table.contains`) resolve through the parent table.
        let value = if let Some((tbl, field)) = name.split_once('.') {
            globals
                .get::<mlua::Table>(tbl)
                .ok()
                .and_then(|t| t.get::<mlua::Value>(field).ok())
                .unwrap_or(mlua::Value::Nil)
        } else {
            globals.get::<mlua::Value>(name).unwrap_or(mlua::Value::Nil)
        };

        let ok = matches!(
            (kind, value),
            (GlobalKind::Function, mlua::Value::Function(_))
                | (GlobalKind::Table, mlua::Value::Table(_))
        );
        if !ok {
            missing.push(name.to_string());
        }
    }

    if missing.is_empty() {
        Ok(())
    } else {
        Err(LuaError::MissingGlobals(missing))
    }
}

/// Load all action scripts from `data/scripts/actions/**/*.lua`.
///
/// C++ reference: `actions.cpp` `Actions::loadFromXml` (adapted to revscript scan).
pub fn load_action_scripts(
    runtime: &mut LuaRuntime,
    data_dir: &Path,
) -> Result<Vec<ActionDef>, LuaError> {
    let dir = data_dir.join("scripts/actions");
    if !dir.exists() {
        tracing::warn!("Actions directory not found: {}", dir.display());
        return Ok(Vec::new());
    }

    let mut lua_files: Vec<PathBuf> = runtime.files_in(&dir, true);
    lua_files.retain(|p| p.extension().is_some_and(|ext| ext == "lua"));

    let mut actions: Vec<ActionDef> = Vec::new();
    for path in &lua_files {
        let path_string = path.display().to_string();
        if let Err(e) = runtime.load_action_script(&path_string) {
            tracing::warn!("Failed to load action script {path_string}: {e}");
        }
        let own = runtime.own_level(path) > 0;
        let pending = runtime.drain_pending_actions().into_iter();
        actions.extend(pending.map(|action| ActionDef {
            own,
            ..action.into()
        }));
    }
    tracing::info!(
        count = actions.len(),
        files = lua_files.len(),
        "Loaded action scripts"
    );
    Ok(actions)
}

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
