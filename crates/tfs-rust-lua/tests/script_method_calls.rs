//! Every `obj:method(...)` call in the data pack must name a method that
//! exists: a native userdata method, a function the data lib adds to a class
//! table, or a method some Lua file defines itself. A missing one only
//! fails when the line runs in game (`attempt to call method 'x' (a nil
//! value)`), which is how `/addtutor`, `/B` and `exura sio` broke unnoticed.
//! Upper-case constants get the same check: an undefined one is a silent
//! `nil` (`COMBAT_POISONDAMAGE` lives only in the unloaded compat lib).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use tfs_rust_lua::LuaRuntime;
use tfs_rust_lua::actions::load_data_lib;
use tfs_rust_lua::lua_defs::snapshot_lua_defs;

/// Script folders whose files the server loads (`load_data_lib` and the
/// revscript loader).
const SCANNED: &[&str] = &["lib/core", "scripts"];

/// Lua's own `string` methods (`("x"):lower()`, `text:sub(1, 2)`), plus the
/// TFS `split` / `splitTrimmed` / `trim` the runtime bootstrap adds.
const STRING_METHODS: &[&str] = &[
    "byte",
    "find",
    "format",
    "gmatch",
    "gsub",
    "len",
    "lower",
    "match",
    "rep",
    "reverse",
    "sub",
    "upper",
    "split",
    "splitTrimmed",
    "trim",
];

/// Calls that are known not to resolve, and why that is harmless.
const ALLOWED_MISSING: &[(&str, &str)] = &[
    // TFS revscript monster registration. Monsters load natively from
    // data/monster XML; no script calls `MonsterType:register`.
    ("scripts/lib/register_monster_type.lua", "*"),
    // OTClient extended opcodes need `NetworkMessage`, which is not bound,
    // and no script calls `Player:sendExtendedOpcode`.
    ("lib/core/player.lua", "getClient"),
    ("lib/core/player.lua", "CLIENTOS_OTCLIENT_LINUX"),
    ("lib/core/player.lua", "addByte"),
    ("lib/core/player.lua", "addString"),
    ("lib/core/player.lua", "sendToPlayer"),
    ("lib/core/player.lua", "delete"),
    // Guild halls only: 7.72 has no guilds and its houses are never guild
    // halls, so `house:isGuildHall()` is false before these run.
    ("scripts/talkactions/players/buyhouse.lua", "getGuild"),
    ("scripts/talkactions/players/buyhouse.lua", "getGuildLevel"),
];

fn allowed(file: &str, name: &str) -> bool {
    ALLOWED_MISSING
        .iter()
        .any(|(f, n)| *f == file && (*n == "*" || *n == name))
}

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn lua_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            lua_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "lua") {
            out.push(path);
        }
    }
}

/// The line with `--` comments and string literals blanked out.
fn code_only(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == '\\' {
                    chars.next();
                } else if c == q {
                    quote = None;
                    out.push(c);
                }
            }
            None => {
                if c == '-' && chars.peek() == Some(&'-') {
                    break;
                }
                if c == '"' || c == '\'' {
                    quote = Some(c);
                }
                out.push(c);
            }
        }
    }
    out
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Names after `:` that are followed by a call (`(`, `"`, `'` or `{`).
fn method_calls(code: &str) -> Vec<String> {
    let bytes: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == ':' && i + 1 < bytes.len() && bytes[i + 1] != ':' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && is_ident(bytes[end]) {
                end += 1;
            }
            let mut next = end;
            while next < bytes.len() && bytes[next] == ' ' {
                next += 1;
            }
            if end > start
                && !bytes[start].is_ascii_digit()
                && next < bytes.len()
                && matches!(bytes[next], '(' | '"' | '\'' | '{')
            {
                out.push(bytes[start..end].iter().collect());
            }
            i = end.max(i + 1);
        } else {
            i += 1;
        }
    }
    out
}

/// Names a Lua file defines: `function A:b(`, `function A.b(`, `b = function`.
fn defined_names(code: &str, out: &mut BTreeSet<String>) {
    let trimmed = code.trim_start();
    let after_function = trimmed
        .strip_prefix("local function ")
        .or_else(|| trimmed.strip_prefix("function "));
    if let Some(rest) = after_function {
        let head: String = rest
            .chars()
            .take_while(|&c| is_ident(c) || c == '.' || c == ':')
            .collect();
        if let Some(name) = head.rsplit([':', '.']).next() {
            out.insert(name.to_string());
        }
    }
    if let Some(eq) = code.find("= function") {
        let name: String = code[..eq]
            .trim_end()
            .chars()
            .rev()
            .take_while(|&c| is_ident(c))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if !name.is_empty() {
            out.insert(name);
        }
    }
}

#[test]
fn scripts_only_call_methods_that_exist() {
    let data = data_dir();
    let runtime = LuaRuntime::new().expect("runtime");
    load_data_lib(&runtime, &data).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    let snapshot = snapshot_lua_defs(&runtime).expect("snapshot");

    let mut known: BTreeSet<String> = STRING_METHODS
        .iter()
        .map(std::string::ToString::to_string)
        .collect();
    for class in snapshot.classes.values() {
        known.extend(class.methods.iter().cloned());
        known.extend(class.table_functions.iter().cloned());
    }

    let mut files = Vec::new();
    for dir in SCANNED {
        lua_files(&data.join(dir), &mut files);
    }
    files.sort();

    let mut calls: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let rel = file
            .strip_prefix(&data)
            .unwrap_or(file)
            .display()
            .to_string();
        for (n, line) in text.lines().enumerate() {
            let code = code_only(line);
            defined_names(&code, &mut known);
            for name in method_calls(&code) {
                if allowed(&rel, &name) {
                    continue;
                }
                calls
                    .entry(name)
                    .or_default()
                    .insert(format!("{rel}:{}", n + 1));
            }
        }
    }

    let missing: Vec<String> = calls
        .iter()
        .filter(|(name, _)| !known.contains(*name))
        .map(|(name, sites)| {
            let sites: Vec<&str> = sites.iter().map(String::as_str).collect();
            format!("{name}: {}", sites.join(", "))
        })
        .collect();
    assert!(
        missing.is_empty(),
        "scripts call methods nothing defines:\n{}",
        missing.join("\n")
    );
}

/// Upper-case identifiers in `code` (`TALKTYPE_BROADCAST`, `CONST_ME_POFF`),
/// skipping `.FIELD` accesses.
fn constant_uses(code: &str) -> Vec<String> {
    let chars: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if is_ident(chars[i]) {
            let start = i;
            while i < chars.len() && is_ident(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let after_dot = start > 0 && chars[start - 1] == '.';
            let is_constant = word.len() > 2
                && word.starts_with(|c: char| c.is_ascii_uppercase())
                && word.contains('_')
                && word
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
            if is_constant && !after_dot {
                out.push(word);
            }
        } else {
            i += 1;
        }
    }
    out
}

/// `NAME =` assignments (global or local) in `code`.
fn assigned_names(code: &str, out: &mut BTreeSet<String>) {
    let trimmed = code.trim_start();
    let trimmed = trimmed.strip_prefix("local ").unwrap_or(trimmed);
    if let Some(eq) = trimmed.find('=')
        && !trimmed[eq..].starts_with("==")
    {
        for name in trimmed[..eq].split(',') {
            let name = name.trim();
            if !name.is_empty() && name.chars().all(is_ident) {
                out.insert(name.to_string());
            }
        }
    }
}

#[test]
fn scripts_only_use_constants_that_exist() {
    let data = data_dir();
    let runtime = LuaRuntime::new().expect("runtime");
    load_data_lib(&runtime, &data).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    let snapshot = snapshot_lua_defs(&runtime).expect("snapshot");

    let mut known: BTreeSet<String> = snapshot.constants.keys().cloned().collect();
    known.extend(snapshot.nested_tables.keys().cloned());
    known.extend(snapshot.functions.iter().cloned());
    known.extend(snapshot.classes.keys().cloned());

    let mut files = Vec::new();
    for dir in SCANNED {
        lua_files(&data.join(dir), &mut files);
    }
    files.sort();

    let mut uses: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let rel = file
            .strip_prefix(&data)
            .unwrap_or(file)
            .display()
            .to_string();
        for (n, line) in text.lines().enumerate() {
            let code = code_only(line);
            assigned_names(&code, &mut known);
            for name in constant_uses(&code) {
                if allowed(&rel, &name) {
                    continue;
                }
                uses.entry(name)
                    .or_default()
                    .insert(format!("{rel}:{}", n + 1));
            }
        }
    }

    let missing: Vec<String> = uses
        .iter()
        .filter(|(name, _)| !known.contains(*name))
        .map(|(name, sites)| {
            let sites: Vec<&str> = sites.iter().map(String::as_str).collect();
            format!("{name}: {}", sites.join(", "))
        })
        .collect();
    assert!(
        missing.is_empty(),
        "scripts use constants nothing defines:\n{}",
        missing.join("\n")
    );
}

/// `Class.name(` calls in `code` as `(Class, name)`.
fn table_calls(code: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !is_ident(chars[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && is_ident(chars[i]) {
            i += 1;
        }
        let preceded = start > 0 && matches!(chars[start - 1], '.' | ':');
        if preceded || i >= chars.len() || chars[i] != '.' {
            continue;
        }
        let name_start = i + 1;
        let mut end = name_start;
        while end < chars.len() && is_ident(chars[end]) {
            end += 1;
        }
        if end > name_start && end < chars.len() && chars[end] == '(' {
            out.push((
                chars[start..i].iter().collect(),
                chars[name_start..end].iter().collect(),
            ));
        }
    }
    out
}

#[test]
fn scripts_only_call_class_functions_that_exist() {
    let data = data_dir();
    let runtime = LuaRuntime::new().expect("runtime");
    load_data_lib(&runtime, &data).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    let snapshot = snapshot_lua_defs(&runtime).expect("snapshot");

    let mut defined: BTreeSet<String> = BTreeSet::new();
    let mut files = Vec::new();
    for dir in SCANNED {
        lua_files(&data.join(dir), &mut files);
    }
    files.sort();

    let mut calls: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let rel = file
            .strip_prefix(&data)
            .unwrap_or(file)
            .display()
            .to_string();
        for (n, line) in text.lines().enumerate() {
            let code = code_only(line);
            defined_names(&code, &mut defined);
            for (class, name) in table_calls(&code) {
                let Some(def) = snapshot.classes.get(&class) else {
                    continue;
                };
                if def.table_functions.contains(&name)
                    || def.methods.contains(&name)
                    || allowed(&rel, &name)
                {
                    continue;
                }
                calls
                    .entry(format!("{class}.{name}"))
                    .or_default()
                    .insert(format!("{rel}:{}", n + 1));
            }
        }
    }

    let missing: Vec<String> = calls
        .iter()
        .filter(|(call, _)| {
            let name = call.rsplit('.').next().unwrap_or(call);
            !defined.contains(name)
        })
        .map(|(call, sites)| {
            let sites: Vec<&str> = sites.iter().map(String::as_str).collect();
            format!("{call}: {}", sites.join(", "))
        })
        .collect();
    assert!(
        missing.is_empty(),
        "scripts call class functions nothing defines:\n{}",
        missing.join("\n")
    );
}
