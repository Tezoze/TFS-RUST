//! Scripts-interface loader: EventCallback, CreatureEvent, and GlobalEvent revscripts.
//!
//! Pack surface: TFS `LuaScriptInterface::loadScripts(..., isScriptsInterface)`.
//! `EventCallback:register` / `__newindex` in `data/scripts/lib/event_callbacks.lua`
//! require `isScriptsInterface()`. `CreatureEvent:register` is *not* gated.
//!
//! Reload stance (a): each pass clears `EventCallback` data and replaces the
//! pending CreatureEvent / GlobalEvent tables. No `/reload` talkaction yet.

use std::path::{Path, PathBuf};

use crate::runtime::{LuaError, LuaRuntime};
use crate::script_watch::ScriptType;

/// The types these folders are read for, whichever of them the file is in.
const OWN_TYPES: &[ScriptType] = &[
    ScriptType::CreatureEvent,
    ScriptType::GlobalEvent,
    ScriptType::EventCallback,
];

/// Load-test scripts, loaded only when `loadTestScripts = true` in config.lua.
/// `hunt_pressure` kills random wild monsters every second to simulate hunting load;
/// 7.72 has nothing like it, so a normal server must never run it.
const LOAD_TEST_SCRIPTS: &[&str] = &[
    "eventcallbacks/monster/hunt_pressure.lua",
    "globalevents/hunt_pressure.lua",
];

/// Load `data/scripts/eventcallbacks/**`,
/// `data/scripts/globalevents/**`, and `data/scripts/creaturescripts/*.lua`
/// with `isScriptsInterface` true.
///
/// Call after [`crate::actions::load_data_lib`] so `EventCallback` is the real
/// table, not the bootstrap stub. Does not scan `data/creaturescripts/**`.
///
/// Files that fail to run are aggregated (boot-blocking). The scripts-interface guard resets on
/// `Drop` even if this returns `Err`.
pub fn load_scripts_interface(runtime: &LuaRuntime, data_dir: &Path) -> Result<(), LuaError> {
    let _guard = runtime.enter_scripts_interface();
    runtime.reset_pending_script_event_tables()?;
    // `EventCallback:clear` is not gated on `isScriptsInterface`.
    runtime.exec_chunk(
        "scripts_interface_clear",
        "_event_callbacks_before = EventCallbackData; EventCallback:clear()",
    )?;

    let scripts_root = data_dir.join("scripts");
    let mut files: Vec<PathBuf> = Vec::new();
    for (dir, recursive) in [
        ("creaturescripts", false),
        ("eventcallbacks", true),
        ("globalevents", true),
    ] {
        files.extend(runtime.lua_files_in(&scripts_root.join(dir), recursive));
    }

    let mut failures: Vec<(String, String)> = Vec::new();
    for path in &files {
        // Not by the whole path: a version folder has the same folders.
        let is = |script: &str| path.ends_with(Path::new("scripts").join(script));
        if LOAD_TEST_SCRIPTS.iter().any(|t| is(t)) {
            if !runtime.load_test_scripts() {
                tracing::debug!(file = %path.display(), "scripts-interface: load-test script skipped");
                continue;
            }
            tracing::warn!(file = %path.display(), "scripts-interface: loading LOAD-TEST script");
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("scripts_interface");
        match std::fs::read_to_string(path) {
            Ok(src) => {
                let file = path.display().to_string();
                if let Err(e) = runtime.exec_script_file(&file, name, &src, OWN_TYPES) {
                    failures.push((file, e.to_string()));
                }
            }
            Err(e) => {
                failures.push((path.display().to_string(), e.to_string()));
            }
        }
    }

    if !failures.is_empty() {
        // A typo on `/reload scripts` keeps what ran before, as an NPC reload does.
        runtime.exec_chunk(
            "scripts_interface_restore",
            "EventCallbackData = _event_callbacks_before; _event_callbacks_before = nil",
        )?;
        return Err(LuaError::LibStageFailures(failures));
    }
    runtime.exec_chunk("scripts_interface_done", "_event_callbacks_before = nil")?;
    runtime.install_pending_creature_events()?;
    runtime.install_pending_global_events()?;
    runtime.sync_event_callbacks_from_lua()?;
    runtime.warn_undispatched_event_callbacks();
    Ok(())
}

#[cfg(test)]
#[path = "scripts_interface_tests.rs"]
mod tests;
