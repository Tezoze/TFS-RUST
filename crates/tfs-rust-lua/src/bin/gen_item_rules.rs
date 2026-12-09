//! Generate the item rules, `data/scripts/item_rules/*.lua`, from the 7.72 `moveuse.dat`.
//!
//! Usage (from repo root):
//! ```text
//! cargo run -p tfs-rust-lua --bin gen-item-rules
//! cargo run -p tfs-rust-lua --bin gen-item-rules -- --root reference/cipsoft-772/runtime --out data/scripts/item_rules
//! cargo run -p tfs-rust-lua --bin gen-item-rules -- --list-lines   # moveuse.dat lines written
//! ```
//!
//! Reads `<root>/dat/moveuse.dat` (the rules), `<root>/dat/objects.srv` (which types carry
//! the event flags) and `<root>/mon/*.mon` (race numbers to monster names). Writes one Lua
//! file per `BEGIN "..." ... END` block, numbered in file order so the server loads the
//! rules in the order `HandleEvent` tries them (`moveuse.cc:1494-1533`).
//!
//! Each rule becomes one `ItemRules.<event>(type, conditions, actions)` call. A rule that
//! can never run in 7.72 (its type lacks the event flag, or an earlier `Use` arm takes the
//! type, `operate.cc:2537-2570`) is left out. Blocks the server runs natively are listed in
//! [`NATIVE_BLOCKS`]; a block left with no rule (native or never runs) gets no file. The output carries no
//! `moveuse.dat` comments; `--list-lines` prints which `moveuse.dat` lines were written.
//!
//! The output is plain Lua and can be edited; running the generator again overwrites
//! the whole output folder, so custom scripts belong elsewhere.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// `moveuse.dat` events the server takes from generated Lua. Rules of other events are
/// still handled by the older hand-written scripts and natives, and are left out.
/// `LoadDataBase` files a rule under its own event whatever block it sits in
/// (`moveuse.cc:2977-3060`), so this filters rules, not blocks.
const GENERATED_EVENTS: &[&str] = &["use", "collision", "separation"];

/// Blocks whose rules the server runs natively, with where.
const NATIVE_BLOCKS: &[(&str, &str, &str)] = &[
    (
        "Use",
        "Beds",
        "beds are native (`bed.rs`: UseBed sleep/wake, logout, house owner checks)",
    ),
    (
        "Collision",
        "Mailboxes",
        "mailboxes are native (`mail/mod.rs`: SendMail when an item lands on one)",
    ),
];

/// `Collision` rules of types the server handles natively by item kind (`items.ron`), with
/// where. Their rules are left out.
const NATIVE_KINDS: &[(&str, &str)] = &[
    (
        "floor_change:",
        "floor changes are native (walk `floor_rules.rs`)",
    ),
    ("field:", "field damage is native (`magic_field.rs`)"),
    (
        "type: Trashholder",
        "trash holders are native (`tile_specials.rs`)",
    ),
    ("type: Mailbox", "mailboxes are native (`mail/mod.rs`)"),
];

/// Flags of the `Use` arms that run before `USEEVENT` (`operate.cc:2537-2570`).
const USE_ARMS_BEFORE_EVENT: &[&str] = &[
    "container",
    "chest",
    "liquidcontainer",
    "food",
    "write",
    "writeonce",
    "information",
    "rune",
    "key",
    "namedoor",
    "leveldoor",
    "questdoor",
    "changeuse",
];

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("gen-item-rules: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<String, String> {
    let mut root = PathBuf::from("reference/cipsoft-772/runtime");
    let mut out = PathBuf::from("data/scripts/item_rules");
    let mut list_lines = false;
    let mut items = PathBuf::from("data/items/772/items.ron");
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--root" => root = it.next().ok_or("--root needs a path")?.into(),
            "--out" => out = it.next().ok_or("--out needs a path")?.into(),
            "--list-lines" => list_lines = true,
            "--items" => items = it.next().ok_or("--items needs a path")?.into(),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let dat = read_latin1(&root.join("dat/moveuse.dat"))?;
    let flags = parse_object_flags(&read_latin1(&root.join("dat/objects.srv"))?);
    let races = parse_races(&root.join("mon"))?;
    let blocks = parse_moveuse(&dat)?;
    let ron = std::fs::read_to_string(&items).map_err(|e| format!("{}: {e}", items.display()))?;
    let native = parse_native_types(&ron);
    let teleports = parse_teleport_types(&ron);
    let files = generate(&blocks, &flags, &races, &native, &teleports)?;
    if list_lines {
        let lines: Vec<String> = files
            .iter()
            .flat_map(|f| f.lines.iter().map(usize::to_string))
            .collect();
        return Ok(lines.join("\n"));
    }

    if out.exists() {
        std::fs::remove_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    // A block with no rule left (run natively, or never runs) gets no file.
    let mut rules = 0;
    let mut written = 0;
    for f in files.iter().filter(|f| f.rules > 0) {
        rules += f.rules;
        written += 1;
        std::fs::write(out.join(&f.name), &f.text).map_err(|e| format!("{}: {e}", f.name))?;
    }
    Ok(format!(
        "wrote {written} files, {rules} rules, to {}",
        out.display()
    ))
}

fn read_latin1(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(bytes.iter().map(|&b| b as char).collect())
}

// ---- objects.srv / *.mon --------------------------------------------------------------

/// `TypeID = n` ... `Flags = {A,B}` → lowercase flag names per type.
fn parse_object_flags(srv: &str) -> HashMap<u16, HashSet<String>> {
    let mut out = HashMap::new();
    let mut current: Option<u16> = None;
    for line in srv.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("TypeID") {
            current = v.trim().trim_start_matches('=').trim().parse().ok();
        } else if let (Some(t), Some(v)) = (current, line.strip_prefix("Flags")) {
            let v = v.trim().trim_start_matches('=').trim();
            let v = v.trim_start_matches('{').trim_end_matches('}');
            out.insert(
                t,
                v.split(',')
                    .map(|f| f.trim().to_ascii_lowercase())
                    .filter(|f| !f.is_empty())
                    .collect(),
            );
        }
    }
    out
}

/// Types whose kind in `items.ron` the server handles natively ([`NATIVE_KINDS`]).
fn parse_native_types(ron: &str) -> HashMap<u16, &'static str> {
    let mut out = HashMap::new();
    for chunk in ron.split("Item(id: ").skip(1) {
        let Some(id) = chunk
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .and_then(|n| n.parse::<u16>().ok())
        else {
            continue;
        };
        if let Some((_, why)) = NATIVE_KINDS.iter().find(|(k, _)| chunk.contains(k)) {
            out.insert(id, *why);
        }
    }
    out
}

/// Types `items.ron` marks `type: Teleport`: the map can give them a destination.
fn parse_teleport_types(ron: &str) -> HashSet<u16> {
    ron.split("Item(id: ")
        .skip(1)
        .filter(|chunk| chunk.contains("type: Teleport,"))
        .filter_map(|chunk| {
            chunk
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|n| n.parse::<u16>().ok())
        })
        .collect()
}

/// `RaceNumber = n` and `Name = "..."` from every `.mon` file.
fn parse_races(dir: &Path) -> Result<HashMap<i64, String>, String> {
    let mut out = HashMap::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "mon") {
            continue;
        }
        let text = read_latin1(&path)?;
        let mut race = None;
        let mut name = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some(v) = line.strip_prefix("RaceNumber") {
                race = v.trim().trim_start_matches('=').trim().parse::<i64>().ok();
            } else if let Some(v) = line.strip_prefix("Name") {
                name = Some(
                    v.trim()
                        .trim_start_matches('=')
                        .trim()
                        .trim_matches('"')
                        .to_string(),
                );
            }
        }
        if let (Some(r), Some(n)) = (race, name) {
            out.insert(r, n);
        }
    }
    Ok(out)
}

// ---- moveuse.dat ----------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Arg {
    Num(i64),
    Str(String),
    Ident(String),
    Coord(Vec<i64>),
    Op(String),
}

#[derive(Clone, Debug)]
struct Call {
    /// `!` invert, `~` always true (`moveuse.cc:3031-3040`).
    modifier: Option<char>,
    name: String,
    args: Vec<Arg>,
}

#[derive(Clone, Debug)]
struct Rule {
    line: usize,
    event: String,
    conditions: Vec<Call>,
    actions: Vec<Call>,
}

#[derive(Clone, Debug)]
struct Block {
    section: String,
    name: String,
    rules: Vec<Rule>,
}

fn parse_moveuse(dat: &str) -> Result<Vec<Block>, String> {
    let mut blocks = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut current: Option<Block> = None;
    for (i, raw) in dat.lines().enumerate() {
        let line_no = i + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("begin") {
            let name = line[5..].trim().trim_matches('"').to_string();
            if let Some(b) = current.take()
                && !b.rules.is_empty()
            {
                blocks.push(b);
            }
            stack.push(name.clone());
            if stack.len() >= 2 {
                current = Some(Block {
                    section: stack[0].clone(),
                    name,
                    rules: Vec::new(),
                });
            }
            continue;
        }
        if lower == "end" {
            if let Some(b) = current.take()
                && !b.rules.is_empty()
            {
                blocks.push(b);
            }
            stack.pop();
            if stack.len() >= 2 {
                current = Some(Block {
                    section: stack[0].clone(),
                    name: stack.last().cloned().unwrap_or_default(),
                    rules: Vec::new(),
                });
            }
            continue;
        }
        let rule = parse_rule(line, line_no).map_err(|e| format!("moveuse.dat:{line_no}: {e}"))?;
        match current.as_mut() {
            Some(b) => b.rules.push(rule),
            None => {
                let section = stack.first().cloned().unwrap_or_else(|| rule.event.clone());
                current = Some(Block {
                    section,
                    name: String::new(),
                    rules: vec![rule],
                });
            }
        }
    }
    if let Some(b) = current
        && !b.rules.is_empty()
    {
        blocks.push(b);
    }
    Ok(blocks)
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip_ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.s.get(self.i).copied()
    }
    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, c: u8) -> Result<(), String> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(format!("expected '{}' at column {}", c as char, self.i + 1))
        }
    }
    fn ident(&mut self) -> Result<String, String> {
        self.skip_ws();
        let start = self.i;
        while self.i < self.s.len()
            && (self.s[self.i].is_ascii_alphanumeric() || self.s[self.i] == b'_')
        {
            self.i += 1;
        }
        if start == self.i {
            return Err(format!("identifier expected at column {}", self.i + 1));
        }
        Ok(String::from_utf8_lossy(&self.s[start..self.i]).into_owned())
    }
    fn number(&mut self) -> Result<i64, String> {
        self.skip_ws();
        let start = self.i;
        if self.s.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        while self.i < self.s.len() && self.s[self.i].is_ascii_digit() {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i])
            .ok()
            .and_then(|t| t.parse().ok())
            .ok_or_else(|| format!("number expected at column {}", start + 1))
    }
    fn string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let start = self.i;
        while self.i < self.s.len() && self.s[self.i] != b'"' {
            self.i += 1;
        }
        let text: String = self.s[start..self.i].iter().map(|&b| b as char).collect();
        self.expect(b'"')?;
        Ok(text)
    }
    fn arg(&mut self) -> Result<Arg, String> {
        match self.peek() {
            Some(b'[') => {
                self.i += 1;
                let mut v = vec![self.number()?];
                while self.eat(b',') {
                    v.push(self.number()?);
                }
                self.expect(b']')?;
                Ok(Arg::Coord(v))
            }
            Some(b'"') => Ok(Arg::Str(self.string()?)),
            Some(c) if c == b'-' || c.is_ascii_digit() => Ok(Arg::Num(self.number()?)),
            Some(c) if c.is_ascii_alphabetic() => Ok(Arg::Ident(self.ident()?)),
            Some(_) => {
                let start = self.i;
                while self.i < self.s.len() && b"<>=!".contains(&self.s[self.i]) {
                    self.i += 1;
                }
                if start == self.i {
                    return Err(format!("argument expected at column {}", start + 1));
                }
                Ok(Arg::Op(
                    String::from_utf8_lossy(&self.s[start..self.i]).into_owned(),
                ))
            }
            None => Err("argument expected at end of line".into()),
        }
    }
    fn call(&mut self, allow_modifier: bool) -> Result<Call, String> {
        let mut modifier = None;
        if allow_modifier {
            if self.eat(b'!') {
                modifier = Some('!');
            } else if self.eat(b'~') {
                modifier = Some('~');
            }
        }
        let name = self.ident()?;
        let mut args = Vec::new();
        if self.eat(b'(') && !self.eat(b')') {
            args.push(self.arg()?);
            while self.eat(b',') {
                args.push(self.arg()?);
            }
            self.expect(b')')?;
        }
        Ok(Call {
            modifier,
            name,
            args,
        })
    }
}

fn parse_rule(line: &str, line_no: usize) -> Result<Rule, String> {
    let mut lx = Lexer {
        s: line.as_bytes(),
        i: 0,
    };
    let event = lx.ident()?;
    lx.expect(b',')?;
    let mut conditions = vec![lx.call(true)?];
    while lx.eat(b',') {
        conditions.push(lx.call(true)?);
    }
    lx.expect(b'-')?;
    lx.expect(b'>')?;
    let mut actions = vec![lx.call(false)?];
    while lx.eat(b',') {
        actions.push(lx.call(false)?);
    }
    // A trailing `"label"` names the rule in `moveuse.dat` only; it is not written out.
    if lx.peek() == Some(b'"') {
        lx.string()?;
    }
    if lx.peek().is_some() {
        return Err(format!("unexpected text at column {}", lx.i + 1));
    }
    Ok(Rule {
        line: line_no,
        event,
        conditions,
        actions,
    })
}

// ---- Lua output -----------------------------------------------------------------------

struct OutFile {
    name: String,
    text: String,
    rules: usize,
    /// `moveuse.dat` line of each rule written, for the per-rule parity scenarios.
    lines: Vec<usize>,
}

fn lua_event_fn(event: &str) -> Option<&'static str> {
    Some(match event.to_ascii_lowercase().as_str() {
        "use" => "use",
        "multiuse" => "multiUse",
        "movement" => "movement",
        "collision" => "collision",
        "separation" => "separation",
        _ => return None,
    })
}

fn lower_camel(name: &str) -> String {
    let mut c = name.chars();
    match c.next() {
        Some(f) => f.to_ascii_lowercase().to_string() + c.as_str(),
        None => String::new(),
    }
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

fn lua_string(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x80 => out.push(c),
            c => {
                let _ = write!(out, "\\{}", c as u32);
            }
        }
    }
    out.push('"');
    out
}

fn object_name(ident: &str) -> Option<&'static str> {
    Some(match ident.to_ascii_lowercase().as_str() {
        "obj1" => "OBJ1",
        "obj2" => "OBJ2",
        "user" => "USER",
        "temp" => "TEMP",
        "null" => "NONE",
        _ => return None,
    })
}

fn operator(op: &str) -> Result<&'static str, String> {
    Ok(match op {
        "<" => "<",
        ">" => ">",
        "=" | "==" => "=",
        "<>" | "!=" => "<>",
        "<=" => "<=",
        ">=" => ">=",
        _ => return Err(format!("unknown operator {op:?}")),
    })
}

fn lua_call(call: &Call, races: &HashMap<i64, String>) -> Result<String, String> {
    let monster = matches!(
        call.name.to_ascii_lowercase().as_str(),
        "monster" | "monsteronmap"
    );
    let mut args = Vec::new();
    let last = call.args.len().saturating_sub(1);
    for (i, a) in call.args.iter().enumerate() {
        match a {
            Arg::Num(n) if monster && i == last => {
                let name = races
                    .get(n)
                    .ok_or_else(|| format!("{}: unknown race {n}", call.name))?;
                args.push(lua_string(name));
            }
            Arg::Num(n) => args.push(n.to_string()),
            Arg::Str(s) => args.push(lua_string(s)),
            Arg::Ident(id) => match object_name(id) {
                Some(o) => args.push(o.to_string()),
                None => args.push(lua_string(id)),
            },
            Arg::Coord(v) => args.extend(v.iter().map(i64::to_string)),
            Arg::Op(op) => args.push(lua_string(operator(op)?)),
        }
    }
    Ok(format!(
        "e:{}({})",
        lower_camel(&call.name),
        args.join(", ")
    ))
}

/// `IsType (Obj1,X)` first condition → `X`.
fn first_type(rule: &Rule) -> Option<u16> {
    let c = rule.conditions.first()?;
    if c.modifier.is_some() || !c.name.eq_ignore_ascii_case("istype") {
        return None;
    }
    match c.args.as_slice() {
        [Arg::Ident(o), Arg::Num(t)] if o.eq_ignore_ascii_case("obj1") => u16::try_from(*t).ok(),
        _ => None,
    }
}

/// Why a rule can never run in 7.72, if it cannot.
fn dead_reason(event: &str, type_id: u16, flags: &HashMap<u16, HashSet<String>>) -> Option<String> {
    let empty = HashSet::new();
    let f = flags.get(&type_id).unwrap_or(&empty);
    let needed = match event.to_ascii_lowercase().as_str() {
        "use" | "multiuse" => "useevent",
        "movement" => "movementevent",
        "collision" => "collisionevent",
        "separation" => "separationevent",
        _ => return Some(format!("unknown event {event}")),
    };
    if !f.contains(needed) {
        return Some(format!(
            "type {type_id} has no {needed} flag in objects.srv"
        ));
    }
    // `CollisionEvent` moves objects onto a teleport field instead of running its rules
    // (`moveuse.cc:2373-2398`, `:2431-2458`).
    if needed == "collisionevent"
        && let Some(t) = ["teleportabsolute", "teleportrelative"]
            .iter()
            .find(|t| f.contains(**t))
    {
        return Some(format!("type {type_id} has the {t} flag (moveuse.cc:2373)"));
    }
    if needed == "useevent"
        && let Some(arm) = USE_ARMS_BEFORE_EVENT.iter().find(|a| f.contains(**a))
    {
        return Some(format!(
            "type {type_id} has the {arm} flag, whose Use arm runs first (operate.cc:2537-2570)"
        ));
    }
    None
}

/// Why a rule the server runs natively is left out, if it is.
fn native_rule(
    rule: &Rule,
    type_id: u16,
    flags: &HashMap<u16, HashSet<String>>,
    teleports: &HashSet<u16>,
    field_rules: &HashMap<(u16, Vec<i64>), usize>,
) -> Option<&'static str> {
    let named = |c: &Call, n: &str| c.name.eq_ignore_ascii_case(n);
    if rule
        .actions
        .iter()
        .any(|a| named(a, "LoadDepot") || named(a, "SaveDepot"))
    {
        return Some(
            "depot switch floors are native (`stepping_tiles.rs`: any switch next to a locker)",
        );
    }
    let empty = HashSet::new();
    let f = flags.get(&type_id).unwrap_or(&empty);
    // `SeparationEvent` closes a level/quest door for a leaving creature and stops before the
    // door's own rules (`moveuse.cc:2327-2341`); these rules all need a creature.
    if rule.event.eq_ignore_ascii_case("separation")
        && (f.contains("questdoor") || f.contains("leveldoor"))
        && rule.conditions.iter().any(|c| named(c, "IsCreature"))
    {
        return Some("level/quest doors close natively before their rules (`doors.rs`)");
    }
    // A plain teleporter: `MoveTop(Obj1,D), Effect(Obj1,11), EffectOnMap(D,11)` with no
    // condition but the field, and no other collision rule on that field (where there is
    // one, it is the fallback behind a check). The map's teleport destination does the same
    // natively (`tile_specials.rs`: move, then effect 11 on both fields).
    if rule.event.eq_ignore_ascii_case("collision")
        && teleports.contains(&type_id)
        && rule.conditions.len() == 2
        && named(&rule.conditions[1], "IsPosition")
        && let [_, Arg::Coord(field)] = rule.conditions[1].args.as_slice()
        && field_rules.get(&(type_id, field.clone())) == Some(&1)
        && let [mv, here, there] = rule.actions.as_slice()
        && named(mv, "MoveTop")
        && named(here, "Effect")
        && named(there, "EffectOnMap")
        && let [Arg::Ident(o1), Arg::Coord(dest)] = mv.args.as_slice()
        && o1.eq_ignore_ascii_case("Obj1")
        && let [Arg::Ident(o2), Arg::Num(11)] = here.args.as_slice()
        && o2.eq_ignore_ascii_case("Obj1")
        && let [Arg::Coord(at), Arg::Num(11)] = there.args.as_slice()
        && at == dest
    {
        return Some("plain teleporters use the map's teleport destination (`tile_specials.rs`)");
    }
    None
}

fn generate(
    blocks: &[Block],
    flags: &HashMap<u16, HashSet<String>>,
    races: &HashMap<i64, String>,
    native_types: &HashMap<u16, &'static str>,
    teleports: &HashSet<u16>,
) -> Result<Vec<OutFile>, String> {
    // Collision rules per (type, IsPosition field).
    let mut field_rules: HashMap<(u16, Vec<i64>), usize> = HashMap::new();
    for rule in blocks.iter().flat_map(|b| &b.rules) {
        if rule.event.eq_ignore_ascii_case("collision")
            && let Some(type_id) = first_type(rule)
            && let Some(pos) = rule
                .conditions
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case("IsPosition"))
            && let [_, Arg::Coord(field)] = pos.args.as_slice()
        {
            *field_rules.entry((type_id, field.clone())).or_default() += 1;
        }
    }
    let mut files = Vec::new();
    for (n, block) in blocks.iter().enumerate() {
        let generated = |r: &Rule| {
            GENERATED_EVENTS
                .iter()
                .any(|e| e.eq_ignore_ascii_case(&r.event))
        };
        if !block.rules.iter().any(generated) {
            continue;
        }
        let name = if block.name.is_empty() {
            format!("{:03}_{}.lua", n + 1, slug(&block.section))
        } else {
            format!(
                "{:03}_{}_{}.lua",
                n + 1,
                slug(&block.section),
                slug(&block.name)
            )
        };
        let native = NATIVE_BLOCKS.iter().find(|(s, b, _)| {
            s.eq_ignore_ascii_case(&block.section) && b.eq_ignore_ascii_case(&block.name)
        });
        let mut text = String::new();
        text.push_str(
            "-- Item rules, generated by `cargo run -p tfs-rust-lua --bin gen-item-rules`.\n\
             -- Plain Lua: edit freely, but running the generator again overwrites this folder.\n\
             -- Put custom scripts outside data/scripts/item_rules/.\n\n",
        );
        if let Some((_, _, why)) = native {
            let _ = writeln!(text, "-- Not generated: {why}.");
            files.push(OutFile {
                name,
                text,
                rules: 0,
                lines: Vec::new(),
            });
            continue;
        }
        text.push_str(
            "local OBJ1, OBJ2, USER, TEMP, NONE = ItemRules.OBJ1, ItemRules.OBJ2, ItemRules.USER, ItemRules.TEMP, ItemRules.NONE\n",
        );
        let mut count = 0;
        let mut lines = Vec::new();
        let mut native_why = None;
        for rule in block.rules.iter().filter(|r| generated(r)) {
            let event_fn = lua_event_fn(&rule.event).ok_or_else(|| {
                format!("moveuse.dat:{}: unknown event {}", rule.line, rule.event)
            })?;
            let Some(type_id) = first_type(rule) else {
                continue;
            };
            if dead_reason(&rule.event, type_id, flags).is_some() {
                continue;
            }
            if rule.event.eq_ignore_ascii_case("collision") && native_types.contains_key(&type_id) {
                continue;
            }
            if let Some(why) = native_rule(rule, type_id, flags, teleports, &field_rules) {
                native_why.get_or_insert(why);
                continue;
            }
            let conds: Vec<String> = rule.conditions[1..]
                .iter()
                .map(|c| {
                    let call = lua_call(c, races)?;
                    Ok(match c.modifier {
                        Some('!') => format!("not {call}"),
                        Some('~') => format!("({call} or true)"),
                        _ => call,
                    })
                })
                .collect::<Result<_, String>>()
                .map_err(|e: String| format!("moveuse.dat:{}: {e}", rule.line))?;
            let acts: Vec<String> = rule
                .actions
                .iter()
                .filter(|a| !a.name.eq_ignore_ascii_case("nop"))
                .map(|a| lua_call(a, races))
                .collect::<Result<_, String>>()
                .map_err(|e| format!("moveuse.dat:{}: {e}", rule.line))?;
            text.push('\n');
            if conds.is_empty() {
                let _ = writeln!(text, "ItemRules.{event_fn}({type_id}, nil, function(e)");
            } else {
                let _ = writeln!(text, "ItemRules.{event_fn}({type_id}, function(e)");
                let _ = writeln!(text, "\treturn {}", conds.join("\n\t\tand "));
                text.push_str("end, function(e)\n");
            }
            for a in &acts {
                let _ = writeln!(text, "\t{a}");
            }
            text.push_str("end)\n");
            count += 1;
            lines.push(rule.line);
        }
        if count == 0
            && let Some(why) = native_why
        {
            text.truncate(text.find("local OBJ1").unwrap_or(text.len()));
            let _ = writeln!(text, "-- Not generated: {why}.");
        }
        files.push(OutFile {
            name,
            text,
            rules: count,
            lines,
        });
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_rule_with_tag_invert_and_operators() {
        let r = parse_rule(
            r#"Use, IsType (Obj1,2772), !IsObjectThere ([33295,31677,15],1791), HasQuestValue (User,5,= ,1) -> Change(Obj1,2773,0), MoveRel(User,Obj1,[0,1,-1]) "Lever ON""#,
            7,
        )
        .expect("rule");
        assert_eq!(first_type(&r), Some(2772));
        assert_eq!(r.conditions[1].modifier, Some('!'));
        assert_eq!(r.conditions[2].args[2], Arg::Op("=".into()));
        assert_eq!(r.actions[1].args[2], Arg::Coord(vec![0, 1, -1]));
    }

    #[test]
    fn writes_conditions_and_actions_as_lua() {
        let dat = "BEGIN \"Use\"\nBEGIN \"Test\"\n\
            Use, IsType (Obj1,2772), IsPosition (Obj1,[100,200,7]), HasLevel (User,>=,2) -> Change(Obj1,2773,0), MonsterOnMap([1,2,3],35)\n\
            Use, IsType (Obj1,2773) -> Effect(Obj1,3)\n\
            Use, IsType (Obj1,1) -> Effect(Obj1,3)\nEND\nEND\n";
        let blocks = parse_moveuse(dat).expect("parse");
        let mut flags = HashMap::new();
        flags.insert(2772, HashSet::from(["useevent".to_string()]));
        flags.insert(2773, HashSet::from(["useevent".to_string()]));
        flags.insert(
            1,
            HashSet::from(["useevent".to_string(), "container".to_string()]),
        );
        let races = HashMap::from([(35, "demon".to_string())]);
        let files =
            generate(&blocks, &flags, &races, &HashMap::new(), &HashSet::new()).expect("gen");
        assert_eq!(files.len(), 1);
        let t = &files[0].text;
        assert!(t.contains("ItemRules.use(2772, function(e)\n\treturn e:isPosition(OBJ1, 100, 200, 7)\n\t\tand e:hasLevel(USER, \">=\", 2)\nend, function(e)\n\te:change(OBJ1, 2773, 0)\n\te:monsterOnMap(1, 2, 3, \"demon\")\nend)"), "{t}");
        assert!(t.contains("ItemRules.use(2773, nil, function(e)\n\te:effect(OBJ1, 3)\nend)"));
        assert!(!t.contains("moveuse"), "{t}");
        assert!(!t.contains("ItemRules.use(1,"), "{t}");
        assert_eq!(files[0].rules, 2);
        assert_eq!(files[0].lines, vec![3, 4]);
    }
}
