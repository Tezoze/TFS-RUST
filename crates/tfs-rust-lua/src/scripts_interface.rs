//! Scripts-interface loader: allowlisted EventCallback, CreatureEvent, and
//! GlobalEvent revscripts.
//!
//! Pack surface: TFS `LuaScriptInterface::loadScripts(..., isScriptsInterface)`.
//! `EventCallback:register` / `__newindex` in `data/scripts/lib/event_callbacks.lua`
//! require `isScriptsInterface()`. `CreatureEvent:register` is *not* gated — the
//! allowlist is the only control for which creaturescripts execute.
//!
//! Reload stance (a): each pass clears `EventCallback` data and replaces the
//! pending CreatureEvent / GlobalEvent tables. No `/reload` talkaction yet.

use std::path::{Path, PathBuf};

use crate::runtime::{LuaError, LuaRuntime};

/// Relative to `data/scripts/`. Fail closed: unlisted files are skipped. The list is for the
/// shipped folders, against upstream scripts coming back; an operator's own folder
/// (`dataLayers`) needs no entry here.
const SCRIPTS_INTERFACE_ALLOWLIST: &[&str] = &[
    "creaturescripts/login.lua",
    "creaturescripts/firstlogin.lua",
    "creaturescripts/playerdeath.lua",
    "creaturescripts/extendedopcode.lua",
    "creaturescripts/killstatistics.lua",
    "eventcallbacks/player/default_onReportBug.lua",
    "eventcallbacks/player/moveitem.lua",
    "eventcallbacks/monster/rarity.lua", // Phase 4; missing file is not an error
    "globalevents/record.lua",
];

/// Stock TFS scripts whose work the server does itself. A second run would settle auctions
/// twice or roll loot twice, so they stay out of the operator's own folders too.
const NATIVE_WORK: &[(&str, &str)] = &[
    (
        "globalevents/startup.lua",
        "the server does the start-up work itself, house auctions included",
    ),
    (
        "globalevents/serversave.lua",
        "the server saves itself (config.lua serverSaveTime)",
    ),
    (
        "globalevents/server_save.lua",
        "the server saves itself (config.lua serverSaveTime)",
    ),
    (
        "creaturescripts/droploot.lua",
        "the server moves what a dead player loses",
    ),
    (
        "eventcallbacks/monster/default_onDropLoot.lua",
        "the server rolls a monster's loot when it spawns",
    ),
];

/// Load-test scripts, loaded only when `loadTestScripts = true` in config.lua.
/// `hunt_pressure` kills random wild monsters every second to simulate hunting load;
/// 7.72 has nothing like it, so a normal server must never run it.
const LOAD_TEST_SCRIPTS: &[&str] = &[
    "eventcallbacks/monster/hunt_pressure.lua",
    "globalevents/hunt_pressure.lua",
];

/// Load allowlisted `data/scripts/eventcallbacks/**`,
/// `data/scripts/globalevents/**`, and `data/scripts/creaturescripts/*.lua`
/// with `isScriptsInterface` true.
///
/// Call after [`crate::actions::load_data_lib`] so `EventCallback` is the real
/// table, not the bootstrap stub. Does not scan `data/creaturescripts/**`.
///
/// Allowlisted exec failures are aggregated (boot-blocking). Unlisted files
/// are skipped with a warning. Missing allowlisted files (`rarity.lua`) are
/// silent. The scripts-interface guard resets on `Drop` even if this returns
/// `Err`.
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
    // Shipped files of all three folders first, then the operator's, folder by folder.
    files.sort_by_key(|p| runtime.own_level(p));

    let mut failures: Vec<(String, String)> = Vec::new();
    for path in &files {
        let own = runtime.own_level(path) > 0;
        let rel = match runtime.relative_path(path) {
            Some(rel) => relative_scripts_path(&rel, Path::new("scripts")),
            None => relative_scripts_path(path, &scripts_root),
        };
        let Some(rel) = rel else {
            tracing::warn!(
                file = %path.display(),
                "scripts-interface: skipped (path not under data/scripts)"
            );
            continue;
        };
        if LOAD_TEST_SCRIPTS.iter().any(|t| *t == rel) {
            if !runtime.load_test_scripts() {
                tracing::debug!(file = %rel, "scripts-interface: load-test script skipped");
                continue;
            }
            tracing::warn!(file = %rel, "scripts-interface: loading LOAD-TEST script");
        } else if own {
            if let Some((_, why)) = NATIVE_WORK.iter().find(|(script, _)| *script == rel) {
                tracing::warn!(file = %path.display(), "own script skipped: {why}");
                continue;
            }
            tracing::info!(file = %path.display(), "own event script");
        } else if !SCRIPTS_INTERFACE_ALLOWLIST
            .iter()
            .any(|allowed| *allowed == rel)
        {
            tracing::warn!(file = %rel, "scripts-interface: skipped (not on allowlist)");
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("scripts_interface");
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

fn relative_scripts_path(path: &Path, scripts_root: &Path) -> Option<String> {
    path.strip_prefix(scripts_root).ok().map(|rel| {
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    })
}

#[cfg(test)]
#[path = "scripts_interface_tests.rs"]
mod tests;
