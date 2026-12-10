//! Offline converter: a TFS NPC script (NpcHandler / KeywordHandler / StdModule /
//! ShopModule / VoiceModule, optionally with an NPC XML or a `Game.createNpcType`
//! header) → a native `NpcType` / `NpcDialogue` script.
//!
//! Usage (from repo root):
//! ```text
//! cargo run -p tfs-rust-lua --bin convert-tfs-npc -- \
//!   --script path/to/npc/scripts/henricus.lua [--xml path/to/npc/Henricus.xml] \
//!   [--name Henricus] [--out data/npc/scripts/henricus.lua] [--validate-data-dir data]
//! ```
//!
//! The script runs once against recording stand-ins for the TFS NPC system
//! (`shim.lua`), so everything it declares at load time is converted: greeting,
//! farewell and walk-away messages, keyword trees (with `addChildKeyword` and aliases),
//! `StdModule.say/travel/bless/promotePlayer`, shop items and voices. Code that only
//! runs while talking (a `creatureSayCallback`, a keyword with a Lua function) cannot be
//! converted: it becomes a commented TODO with the original source, and a keyword
//! callback becomes a custom action stub that raises an error until it is ported.

mod convert;
mod emit;

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(report) => {
            eprintln!("{report}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("convert-tfs-npc: {e}");
            ExitCode::FAILURE
        }
    }
}

#[derive(Default)]
struct Opts {
    script: Option<PathBuf>,
    xml: Option<PathBuf>,
    name: Option<String>,
    out: Option<PathBuf>,
    validate_data_dir: Option<PathBuf>,
    storages: Option<PathBuf>,
}

fn parse_args(args: &[String]) -> Result<Opts, String> {
    let mut opts = Opts::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match arg.as_str() {
            "--script" => opts.script = Some(PathBuf::from(value("--script")?)),
            "--xml" => opts.xml = Some(PathBuf::from(value("--xml")?)),
            "--name" => opts.name = Some(value("--name")?),
            "--out" => opts.out = Some(PathBuf::from(value("--out")?)),
            "--storages" => opts.storages = Some(PathBuf::from(value("--storages")?)),
            "--validate-data-dir" => {
                opts.validate_data_dir = Some(PathBuf::from(value("--validate-data-dir")?));
            }
            "-h" | "--help" => {
                return Err(
                    "usage: convert-tfs-npc --script <file.lua> [--xml <file.xml>] \
                            [--name <name>] [--out <file.lua>] [--storages <storages.lua>] \
                            [--validate-data-dir <data>]"
                        .into(),
                );
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(opts)
}

fn run(args: Vec<String>) -> Result<String, String> {
    let opts = parse_args(&args)?;
    let script = opts.script.ok_or("missing --script <file.lua>")?;
    let bytes = std::fs::read(&script).map_err(|e| format!("read {}: {e}", script.display()))?;
    // Old TFS packs are often Latin-1; read those bytes as Latin-1 characters.
    let source = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => e.into_bytes().iter().map(|&b| char::from(b)).collect(),
    };
    let xml = match &opts.xml {
        Some(path) => {
            Some(tfs_rust_content::npc_import::parse_npc_xml(path).map_err(|e| e.to_string())?)
        }
        None => None,
    };
    let file_name = script
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("npc.lua")
        .to_string();
    let storages = match &opts.storages {
        Some(path) => Some(
            std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?,
        ),
        None => None,
    };
    let recorded = convert::record_with(&source, &file_name, storages.as_deref())?;
    let converted = convert::convert(&recorded, xml.as_ref(), opts.name.as_deref(), &file_name);
    let lua = emit::emit(&converted, &source, &file_name);

    let mut report = converted.report();
    if let Some(data) = &opts.validate_data_dir {
        report.push_str(&validate(&lua, data, &converted.def.name));
    }
    match &opts.out {
        Some(out) => {
            std::fs::write(out, &lua).map_err(|e| format!("write {}: {e}", out.display()))?;
            report.push_str(&format!("\nwrote {}", out.display()));
        }
        None => print!("{lua}"),
    }
    Ok(report)
}

/// Load the converted script through the real NPC loader against `data`'s items.
fn validate(lua: &str, data: &std::path::Path, name: &str) -> String {
    let result = (|| -> Result<(), String> {
        let ron = tfs_rust_content::items::ItemDatabase::ron_path(
            data,
            tfs_rust_common::ProtocolVersion::V772,
        );
        let items =
            tfs_rust_content::items::ItemDatabase::load_ron(&ron).map_err(|e| e.to_string())?;
        let dir = std::env::temp_dir().join(format!("convert-tfs-npc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("npc.lua"), lua).map_err(|e| e.to_string())?;
        let mut runtime = tfs_rust_lua::LuaRuntime::new().map_err(|e| e.to_string())?;
        let loaded =
            runtime.load_npc_definitions_dir(&dir, Some(&data.join("npc/catalogs")), &items);
        let _ = std::fs::remove_dir_all(&dir);
        let db = loaded?;
        db.get_by_name(name)
            .map(|_| ())
            .ok_or_else(|| format!("{name} did not register"))
    })();
    match result {
        Ok(()) => "\nvalidation: loads with the native NPC loader".into(),
        Err(e) => format!("\nvalidation FAILED: {e}"),
    }
}

#[cfg(test)]
mod tests;
