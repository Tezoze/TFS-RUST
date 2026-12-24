//! Boot-time compile of simple spell/rune scripts into native combat specs.
//!
//! Pack surface: TFS revscript `Spell` / `Combat` under `data/scripts/spells/`.
//! C++ reference: `spells.cpp` `Spell::castSpell` / `CombatSpell`; `combat.cpp`
//! `Combat::doCombat` / `doAreaCombat`.

use std::collections::HashMap;
use std::path::Path;

use crate::lua_mutation::ConditionApplySpec;
use crate::script_files::{ScriptFiles, without_comments};
use crate::userdata::combat::AreaCombat;

/// One compiled spell or rune whose `onCastSpell` is pure `combat:execute`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledNativeSpellCombat {
    pub key: String,
    pub need_direction: bool,
    pub combat_type: i32,
    pub effect: i32,
    pub distance_effect: i32,
    pub block_shield: bool,
    pub block_armor: bool,
    pub aggressive: bool,
    pub dispel_type: i32,
    pub create_item: i32,
    pub no_damage: bool,
    pub target_caster_or_topmost: bool,
    pub area: Option<AreaCombat>,
    pub damage: CompiledSpellDamage,
    pub conditions: Vec<ConditionApplySpec>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompiledSpellDamage {
    None,
    LevelMagic {
        base: i32,
        variation: i32,
        /// 3rd arg of `computeDamage`, or the bool after the additive coeffs.
        limit_min: bool,
        /// 4th arg of `computeDamage`, or the second bool after the additive coeffs.
        limit_max: bool,
        /// `computeHealing` / `computeHealSpell` — positive magnitudes.
        healing: bool,
        /// Post-8.0 `(magicMin, baseMin, magicMax, baseMax)` in thousandths.
        /// `None` keeps the 772 scale even when the profile mode is additive.
        additive: Option<AdditiveSpell>,
    },
    Skill {
        base: i32,
        variation: i32,
        limit_min: bool,
        limit_max: bool,
    },
}

/// Per-spell additive coefficients, stored as thousandths so the compile result stays `Eq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdditiveSpell {
    pub magic_min_milli: i32,
    pub base_min_milli: i32,
    pub magic_max_milli: i32,
    pub base_max_milli: i32,
}

impl AdditiveSpell {
    pub fn to_f64(self) -> (f64, f64, f64, f64) {
        (
            f64::from(self.magic_min_milli) / 1000.0,
            f64::from(self.base_min_milli) / 1000.0,
            f64::from(self.magic_max_milli) / 1000.0,
            f64::from(self.base_max_milli) / 1000.0,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandlerKind {
    Instant,
    Rune,
}

/// Scan `data/scripts/spells/**/*.lua` and return compilable combat handlers.
pub fn compile_native_spell_combats(data_dir: &Path) -> Vec<CompiledNativeSpellCombat> {
    let base = tfs_rust_common::DataPaths::base(data_dir, tfs_rust_common::ProtocolVersion::V772);
    compile_native_spell_combats_in(&base, &ScriptFiles::default())
}

/// [`compile_native_spell_combats`] over a version's overlays: an overlay script
/// replaces the base one with the same path, and `removed.txt` drops base scripts.
///
/// `scripts`: the loaded scripts; a spell has the native version of the file that has it.
pub fn compile_native_spell_combats_in(
    paths: &tfs_rust_common::DataPaths,
    scripts: &ScriptFiles,
) -> Vec<CompiledNativeSpellCombat> {
    let files = paths.files("scripts/spells", true);
    let areas = files
        .iter()
        .find(|p| p.file_name().is_some_and(|n| n == "areas.lua"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map_or_default(|content| parse_areas_lua(&content));

    let mut out = Vec::new();
    for path in files {
        if path.extension().is_none_or(|e| e != "lua") || should_skip_spell_file(&path) {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let compiled = parse_spell_file(&content, &areas).into_iter();
        out.extend(compiled.filter(|c| scripts.has_spell(&c.key, &path)));
    }
    out
}

fn should_skip_spell_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return true;
    };
    name == "areas.lua" || name.starts_with('#')
}

fn parse_areas_lua(content: &str) -> HashMap<String, AreaCombat> {
    let mut out = HashMap::new();
    let mut rest = content;
    while let Some(eq_idx) = rest.find('=') {
        let head = rest[..eq_idx].trim();
        let Some(name) = head
            .split_whitespace()
            .last()
            .filter(|n| n.starts_with("AREA"))
        else {
            rest = &rest[eq_idx + 1..];
            continue;
        };
        let after_eq = rest[eq_idx + 1..].trim_start();
        let Some(table) = extract_braced_table(after_eq) else {
            rest = &rest[eq_idx + 1..];
            continue;
        };
        if let Some(matrix) = parse_matrix_table(table) {
            out.insert(name.to_string(), AreaCombat::from_matrix(matrix));
        }
        rest = &after_eq[table.len()..];
    }
    out
}

fn extract_braced_table(s: &str) -> Option<&str> {
    let s = s.trim_start();
    if !s.starts_with('{') {
        return None;
    }
    let mut depth = 0i32;
    for (i, ch) in s.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&s[..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_matrix_table(table: &str) -> Option<Vec<Vec<u8>>> {
    let inner = table.trim().trim_start_matches('{').trim_end_matches('}');
    let mut rows = Vec::new();
    let mut rest = inner;
    while let Some(row_start) = rest.find('{') {
        let row_slice = &rest[row_start..];
        let row_table = extract_braced_table(row_slice)?;
        let row_inner = row_table
            .trim()
            .trim_start_matches('{')
            .trim_end_matches('}');
        let row: Vec<u8> = row_inner
            .split(',')
            .filter_map(|cell| cell.trim().parse().ok())
            .collect();
        if row.is_empty() {
            return None;
        }
        rows.push(row);
        rest = &row_slice[row_table.len()..];
    }
    (!rows.is_empty()).then_some(rows)
}

fn parse_spell_file(
    content: &str,
    areas: &HashMap<String, AreaCombat>,
) -> Vec<CompiledNativeSpellCombat> {
    let content = without_comments(content);
    if !has_only_what_compiles(&content) {
        return Vec::new();
    }
    split_handler_blocks(&content)
        .into_iter()
        .filter_map(|(kind, block)| parse_handler_block(&content, kind, &block, areas))
        .collect()
}

/// Whether the file holds nothing beside functions, spells, and combats and conditions this
/// compiler reads. A line more (a formula, a second value, an `if`) keeps the file in Lua, so the
/// native version never leaves part of a script out.
fn has_only_what_compiles(content: &str) -> bool {
    let mut in_function = false;
    let mut parts: Vec<&str> = vec!["spell", "rune"];
    content.lines().map(str::trim_end).all(|line| {
        if in_function {
            in_function = line != "end";
            return true;
        }
        if line.starts_with("function ") {
            in_function = !line.ends_with(" end");
            return true;
        }
        let line = line.trim_end_matches(';');
        if let Some((name, value)) = line
            .strip_prefix("local ")
            .and_then(|l| l.split_once(" = "))
        {
            let known = ["Combat()", "Condition(", "Spell("];
            parts.push(name);
            return known.iter().any(|k| value.starts_with(k)) && value.ends_with(')');
        }
        line.is_empty()
            || line.ends_with(')')
                && line.split_once(':').is_some_and(|(name, call)| {
                    parts.contains(&name)
                        && (matches!(name, "spell" | "rune")
                            || parse_set_parameter_line(line).is_some()
                            || ["setArea(", "setCallback(", "addCondition("]
                                .iter()
                                .any(|known| call.starts_with(known)))
                })
    })
}

fn split_handler_blocks(content: &str) -> Vec<(HandlerKind, String)> {
    const INSTANT: &str = "local spell = Spell(";
    const RUNE: &str = "local rune = Spell(";
    let mut blocks = Vec::new();
    let mut rest = content;
    loop {
        let instant_idx = rest.find(INSTANT);
        let rune_idx = rest.find(RUNE);
        let (kind, marker, start_idx) = match (instant_idx, rune_idx) {
            (Some(i), Some(j)) if i <= j => (HandlerKind::Instant, INSTANT, i),
            (Some(_), Some(j)) => (HandlerKind::Rune, RUNE, j),
            (Some(i), None) => (HandlerKind::Instant, INSTANT, i),
            (None, Some(j)) => (HandlerKind::Rune, RUNE, j),
            (None, None) => break,
        };
        let after = start_idx + marker.len();
        let tail = &rest[after..];
        let end_rel = next_handler_start(tail).unwrap_or(tail.len());
        let block = rest[..start_idx + marker.len() + end_rel].to_string();
        blocks.push((kind, block));
        rest = &rest[start_idx + marker.len() + end_rel..];
    }
    blocks
}

fn next_handler_start(s: &str) -> Option<usize> {
    let instant = s.find("local spell = Spell(");
    let rune = s.find("local rune = Spell(");
    match (instant, rune) {
        (Some(i), Some(j)) => Some(i.min(j)),
        (Some(i), None) => Some(i),
        (None, Some(j)) => Some(j),
        (None, None) => None,
    }
}

fn parse_handler_block(
    file_content: &str,
    kind: HandlerKind,
    block: &str,
    areas: &HashMap<String, AreaCombat>,
) -> Option<CompiledNativeSpellCombat> {
    let cast_body = extract_on_cast_body(block, kind)?;
    let combat_var = extract_execute_combat_var(&cast_body)?;
    if !is_pure_execute(&cast_body, &combat_var) {
        return None;
    }

    if !file_content.contains(&format!("local {combat_var} = Combat()")) {
        return None;
    }
    if has_target_callback(file_content, &combat_var) {
        return None;
    }

    let key = match kind {
        HandlerKind::Instant => parse_instant_key(block)?,
        HandlerKind::Rune => parse_rune_key(block)?,
    };

    let need_direction =
        matches!(kind, HandlerKind::Instant) && block.contains("spell:needDirection(true)");

    let mut compiled = ParsedCombatBlock {
        combat_type: 0,
        effect: 0,
        distance_effect: 0,
        block_shield: false,
        block_armor: false,
        aggressive: false,
        dispel_type: 0,
        create_item: 0,
        no_damage: false,
        target_caster_or_topmost: false,
        area: None,
        damage: CompiledSpellDamage::None,
        conditions: Vec::new(),
    };

    parse_combat_setup(file_content, &combat_var, areas, &mut compiled)?;

    Some(CompiledNativeSpellCombat {
        key,
        need_direction,
        combat_type: compiled.combat_type,
        effect: compiled.effect,
        distance_effect: compiled.distance_effect,
        block_shield: compiled.block_shield,
        block_armor: compiled.block_armor,
        aggressive: compiled.aggressive,
        dispel_type: compiled.dispel_type,
        create_item: compiled.create_item,
        no_damage: compiled.no_damage,
        target_caster_or_topmost: compiled.target_caster_or_topmost,
        area: compiled.area,
        damage: compiled.damage,
        conditions: compiled.conditions,
    })
}

struct ParsedCombatBlock {
    combat_type: i32,
    effect: i32,
    distance_effect: i32,
    block_shield: bool,
    block_armor: bool,
    aggressive: bool,
    dispel_type: i32,
    create_item: i32,
    no_damage: bool,
    target_caster_or_topmost: bool,
    area: Option<AreaCombat>,
    damage: CompiledSpellDamage,
    conditions: Vec<ConditionApplySpec>,
}

fn extract_on_cast_body(block: &str, kind: HandlerKind) -> Option<String> {
    let field = match kind {
        HandlerKind::Instant => "spell.onCastSpell",
        HandlerKind::Rune => "rune.onCastSpell",
    };
    let head = format!("function {field}(");
    let start = block.find(&head)?;
    let register_pos = block.find(":register()").unwrap_or(block.len());
    let chunk = &block[start..register_pos];
    let end_idx = chunk.rfind("\nend")?;
    Some(chunk[..end_idx + "\nend".len()].to_string())
}

fn extract_execute_combat_var(cast_body: &str) -> Option<String> {
    let marker = ":execute(";
    let idx = cast_body.find("return ")?;
    let tail = &cast_body[idx..];
    let var_end = tail.find(marker)?;
    let var_part = tail[..var_end].trim();
    let var = var_part.strip_prefix("return")?.trim();
    (!var.is_empty() && var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .then(|| var.to_string())
}

fn normalize_lua_stmt(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase()
}

fn is_pure_execute(cast_body: &str, combat_var: &str) -> bool {
    let inner = cast_body
        .strip_prefix("function spell.onCastSpell(creature, variant)")
        .or_else(|| cast_body.strip_prefix("function rune.onCastSpell(creature, variant)"))
        .and_then(|s| s.strip_suffix("end"))
        .unwrap_or(cast_body);
    let norm = normalize_lua_stmt(inner);
    let a = format!("return{combat_var}:execute(creature,variant)");
    let b = format!("return{combat_var}:execute(creature,variant,false)");
    norm == a || norm == b
}

fn has_target_callback(content: &str, var: &str) -> bool {
    content.contains(&format!("{var}:setCallback(CALLBACK_PARAM_TARGETTILE"))
        || content.contains(&format!("{var}:setCallback(CALLBACK_PARAM_TARGETCREATURE"))
}

fn combat_var_line(content: &str, var: &str, suffix: &str) -> bool {
    content
        .lines()
        .any(|line| line.trim().starts_with(&format!("{var}:{suffix}")))
}

fn parse_combat_setup(
    file_content: &str,
    var: &str,
    areas: &HashMap<String, AreaCombat>,
    out: &mut ParsedCombatBlock,
) -> Option<()> {
    for line in file_content.lines() {
        let line = line.trim();
        if !line.starts_with(&format!("{var}:")) {
            continue;
        }
        if line.contains(":setParameter(") {
            let (key, value) = parse_set_parameter_line(line)?;
            apply_combat_param(out, key, value)?;
        }
    }

    if combat_var_line(file_content, var, "setArea(") {
        out.area = Some(parse_set_area_from_file(file_content, var, areas)?);
    }

    out.conditions = parse_conditions_from_file(file_content, var)?;
    out.damage = parse_damage_from_file(file_content, var)?;
    Some(())
}

/// Split `:setParameter(key, value)` on the first comma at paren depth 0.
fn parse_set_parameter_args(line: &str) -> Option<(String, String)> {
    let marker = ":setParameter(";
    let start = line.find(marker)? + marker.len();
    let mut depth = 1i32;
    let mut comma: Option<usize> = None;
    for (idx, ch) in line[start..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    let inner = &line[start..start + idx];
                    let key = comma
                        .map_or_else(|| inner.trim(), |c| inner[..c].trim())
                        .to_string();
                    let value = comma.map_or("", |c| inner[c + 1..].trim()).to_string();
                    return Some((key, value));
                }
            }
            ',' if depth == 1 && comma.is_none() => comma = Some(idx),
            _ => {}
        }
    }
    None
}

fn parse_set_parameter_line(line: &str) -> Option<(i32, i32)> {
    let (key, value) = parse_set_parameter_args(line)?;
    Some((resolve_lua_i32(&key)?, resolve_lua_i32(&value)?))
}

fn parse_set_area_from_file(
    content: &str,
    var: &str,
    areas: &HashMap<String, AreaCombat>,
) -> Option<AreaCombat> {
    let marker = format!("{var}:setArea(createCombatArea(");
    let start = content.find(&marker)? + marker.len();
    let tail = &content[start..];
    let end = tail.find("))")?;
    let args = tail[..end].split(',').map(str::trim).collect::<Vec<_>>();
    let primary = areas.get(*args.first()?)?.clone();
    if args.len() >= 2 {
        let ext = areas.get(args[1])?;
        Some(primary.with_ext_area(ext.matrix.clone()))
    } else {
        Some(primary)
    }
}

fn parse_conditions_from_file(content: &str, combat_var: &str) -> Option<Vec<ConditionApplySpec>> {
    let mut specs = Vec::new();
    let mut cond_vars: HashMap<String, ConditionApplySpec> = HashMap::new();

    for line in content.lines() {
        let line = line.trim();
        if line.contains(" = Condition(") {
            let (var, spec) = parse_condition_decl(line)?;
            cond_vars.insert(var, spec);
        } else if let Some((var, _)) = line.split_once(":setParameter(")
            && let Some(spec) = cond_vars.get_mut(var.trim())
        {
            let (key, value) = parse_set_parameter_line(line)?;
            apply_condition_param(spec, key, value)?;
        } else if line.starts_with(&format!("{combat_var}:addCondition(")) {
            let var = parse_combat_add_condition(line)?;
            specs.push(cond_vars.remove(&var)?);
        }
    }
    Some(specs)
}

fn parse_damage_from_file(content: &str, var: &str) -> Option<CompiledSpellDamage> {
    if !content.contains(&format!("{var}:setCallback(")) {
        return Some(CompiledSpellDamage::None);
    }
    for line in content.lines() {
        let line = line.trim();
        if !line.starts_with(&format!("{var}:setCallback(")) {
            continue;
        }
        let start = line.find("setCallback(")? + "setCallback(".len();
        let tail = &line[start..];
        let end = tail.find(')')?;
        let args = tail[..end].split(',').map(str::trim).collect::<Vec<_>>();
        if args.len() != 2 {
            return None;
        }
        let cb_kind = args[0];
        let func_name = args[1].trim_matches('"').trim_matches('\'');
        let body = extract_function_body(content, func_name)?;
        if !is_pure_value(&body) {
            return None;
        }
        if cb_kind.contains("LEVELMAGICVALUE") {
            return parse_level_magic_damage(&body);
        }
        if cb_kind.contains("SKILLVALUE") {
            return parse_skill_damage(&body);
        }
        return None;
    }
    Some(CompiledSpellDamage::None)
}

fn parse_instant_key(block: &str) -> Option<String> {
    let words = extract_quoted_arg(block, "spell:words(")?;
    Some(words.to_ascii_lowercase())
}

fn parse_rune_key(block: &str) -> Option<String> {
    let marker = "rune:runeId(";
    let start = block.find(marker)? + marker.len();
    let tail = block[start..].trim_start();
    let end = tail.find(')')?;
    let id = tail[..end].trim();
    Some(format!("rune:{id}"))
}

fn extract_quoted_arg(s: &str, prefix: &str) -> Option<String> {
    let start = s.find(prefix)? + prefix.len();
    let tail = s[start..].trim_start();
    let quote = tail.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &tail[1..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

fn apply_combat_param(out: &mut ParsedCombatBlock, key: i32, value: i32) -> Option<()> {
    match key {
        0 => out.combat_type = value,
        1 => out.effect = value,
        2 => out.distance_effect = value,
        3 => out.block_shield = value != 0,
        4 => out.block_armor = value != 0,
        5 => out.target_caster_or_topmost = value != 0,
        6 => out.create_item = value,
        7 => out.aggressive = value != 0,
        8 => out.dispel_type = value,
        10 => out.no_damage = value != 0,
        _ => return None,
    }
    Some(())
}

fn parse_condition_decl(line: &str) -> Option<(String, ConditionApplySpec)> {
    let marker = "local ";
    let cond_marker = " = Condition(";
    if !line.starts_with(marker) || !line.contains(cond_marker) {
        return None;
    }
    let after_local = line.strip_prefix(marker)?;
    let name_end = after_local.find(cond_marker)?;
    let var = after_local[..name_end].trim().to_string();
    let cond_open = after_local.find("Condition(")? + "Condition".len();
    let args_inner = extract_balanced_paren_content(&after_local[cond_open..])?;
    let args = split_top_level_csv(args_inner);
    let ctype = resolve_lua_i32(args.first()?)?;
    let cond_id = args.get(1).and_then(|a| resolve_lua_i32(a)).unwrap_or(-1);
    Some((
        var,
        ConditionApplySpec {
            ctype,
            cond_id,
            ..Default::default()
        },
    ))
}

fn apply_condition_param(spec: &mut ConditionApplySpec, key: i32, value: i32) -> Option<()> {
    match key {
        2 => spec.ticks = value,
        4 => spec.health_gain = value,
        5 => spec.health_ticks = value,
        6 => spec.mana_gain = value,
        7 => spec.mana_ticks = value,
        9 => spec.speed = value,
        10 => spec.light_level = value,
        11 => spec.light_color = value,
        45 => spec.sub_id = value as u32,
        56 => spec.cycle = value,
        58 => spec.count = value,
        59 => spec.max_count = value,
        60 => spec.owner_guid = value,
        _ => return None,
    }
    Some(())
}

fn parse_combat_add_condition(line: &str) -> Option<String> {
    extract_method_call_arg(line, "addCondition").filter(|v| !v.is_empty())
}

/// Content inside the first `(...)` group — `s` must start with `(`.
fn extract_balanced_paren_content(s: &str) -> Option<&str> {
    if !s.starts_with('(') {
        return None;
    }
    let mut depth = 0i32;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(s[1..i].trim());
                }
            }
            _ => {}
        }
    }
    None
}

/// Split on commas at paren depth 0 (for `Condition(a, b)` arg lists).
fn split_top_level_csv(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(s[start..].trim());
    parts.retain(|p| !p.is_empty());
    parts
}

/// Argument of `:method(...)` with nested paren support.
fn extract_method_call_arg(line: &str, method: &str) -> Option<String> {
    let needle = format!(":{method}(");
    let open = line.find(&needle)? + needle.len() - 1;
    extract_balanced_paren_content(&line[open..])
        .map(str::trim)
        .map(str::to_string)
}

fn extract_function_body(content: &str, name: &str) -> Option<String> {
    let head = format!("function {name}(");
    let start = content.find(&head)?;
    let tail = &content[start..];
    // The first line that starts with `end`: the blocks inside are indented.
    let end_idx = tail.find("\nend")?;
    Some(tail[..end_idx + "\nend".len()].to_string())
}

/// Whether a value function only returns one `player:compute...(numbers and true or false)`.
fn is_pure_value(body: &str) -> bool {
    let Some((_, code)) = body.split_once(')') else {
        return false;
    };
    let code: String = code.split_whitespace().collect();
    let Some((call, args)) = code
        .strip_prefix("return")
        .and_then(|c| c.strip_suffix(")end"))
        .and_then(|c| c.split_once('('))
    else {
        return false;
    };
    let known = |a: &str| {
        matches!(a, "true" | "false" | "skill" | "attack" | "factor") || a.parse::<f64>().is_ok()
    };
    call.starts_with("player:compute") && args.split(',').all(known)
}

fn parse_level_magic_damage(body: &str) -> Option<CompiledSpellDamage> {
    if let Some(parsed) = parse_compute_spell_call(body, "computeHealSpell(", true) {
        return Some(parsed);
    }
    if let Some(parsed) = parse_compute_spell_call(body, "computeSpell(", false) {
        return Some(parsed);
    }
    let healing = body.contains("computeHealing(");
    let marker = if healing {
        "computeHealing("
    } else {
        "computeDamage("
    };
    let idx = body.find(marker)? + marker.len();
    let tail = &body[idx..];
    let end = tail.find(')')?;
    let args: Vec<&str> = tail[..end].split(',').map(str::trim).collect();
    if args.len() < 2 {
        return None;
    }
    let base: i32 = args[0].parse().ok()?;
    let variation: i32 = args[1].parse().ok()?;
    let limit_min = args.get(2).is_some_and(|a| *a == "true");
    let limit_max = args.get(3).is_some_and(|a| *a == "true");
    Some(CompiledSpellDamage::LevelMagic {
        base,
        variation,
        limit_min,
        limit_max,
        healing,
        additive: None,
    })
}

/// `computeSpell(strength, variation, magicMin, baseMin, magicMax, baseMax[, limitMin[, limitMax]])`.
fn parse_compute_spell_call(
    body: &str,
    marker: &str,
    healing: bool,
) -> Option<CompiledSpellDamage> {
    let idx = body.find(marker)? + marker.len();
    let tail = &body[idx..];
    let end = tail.find(')')?;
    let args: Vec<&str> = tail[..end].split(',').map(str::trim).collect();
    if args.len() < 6 {
        return None;
    }
    let base: i32 = args[0].parse().ok()?;
    let variation: i32 = args[1].parse().ok()?;
    let additive = AdditiveSpell {
        magic_min_milli: parse_milli(args[2])?,
        base_min_milli: parse_milli(args[3])?,
        magic_max_milli: parse_milli(args[4])?,
        base_max_milli: parse_milli(args[5])?,
    };
    let limit_min = args.get(6).is_some_and(|a| *a == "true");
    let limit_max = args.get(7).is_some_and(|a| *a == "true");
    Some(CompiledSpellDamage::LevelMagic {
        base,
        variation,
        limit_min,
        limit_max,
        healing,
        additive: Some(additive),
    })
}

fn parse_milli(token: &str) -> Option<i32> {
    let value: f64 = token.parse().ok()?;
    Some((value * 1000.0).round() as i32)
}

fn parse_skill_damage(body: &str) -> Option<CompiledSpellDamage> {
    let marker = "computeSkillDamage(";
    let idx = body.find(marker)? + marker.len();
    let tail = &body[idx..];
    let end = tail.find(')')?;
    let args: Vec<&str> = tail[..end].split(',').map(str::trim).collect();
    if args.len() < 3 {
        return None;
    }
    let base: i32 = args[0].parse().ok()?;
    let variation: i32 = args[1].parse().ok()?;
    let limit_min = args.get(3).is_some_and(|a| *a == "true");
    let limit_max = args.get(4).is_some_and(|a| *a == "true");
    Some(CompiledSpellDamage::Skill {
        base,
        variation,
        limit_min,
        limit_max,
    })
}

fn resolve_lua_i32(token: &str) -> Option<i32> {
    let token = token.trim();
    match token {
        "true" => Some(1),
        "false" => Some(0),
        _ if token.chars().all(|c| c.is_ascii_digit() || c == '-') => token.parse().ok(),
        _ => enum_name_to_i32(token).or_else(|| eval_lua_int_expr(token)),
    }
}

/// Minimal integer math for spell `:setParameter` literals like `(6 * 60 + 10) * 1000`.
fn eval_lua_int_expr(expr: &str) -> Option<i32> {
    let expr = expr.trim();
    if expr.is_empty() {
        return None;
    }
    if expr.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return expr.parse().ok();
    }
    if expr.starts_with('(') {
        let mut depth = 0i32;
        for (i, ch) in expr.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && i == expr.len() - 1 {
                        return eval_lua_int_expr(&expr[1..expr.len() - 1]);
                    }
                }
                _ => {}
            }
        }
    }
    for op in ['+', '-'] {
        if let Some(idx) = find_top_level_binary_op(expr, op) {
            let left = eval_lua_int_expr(expr[..idx].trim())?;
            let right = eval_lua_int_expr(expr[idx + op.len_utf8()..].trim())?;
            return Some(match op {
                '+' => left.checked_add(right)?,
                '-' => left.checked_sub(right)?,
                _ => unreachable!(),
            });
        }
    }
    for op in ['*', '/'] {
        if let Some(idx) = find_top_level_binary_op(expr, op) {
            let left = eval_lua_int_expr(expr[..idx].trim())?;
            let right = eval_lua_int_expr(expr[idx + op.len_utf8()..].trim())?;
            return Some(match op {
                '*' => left.checked_mul(right)?,
                // Lua keeps the fraction.
                '/' if left.checked_rem(right)? == 0 => left.checked_div(right)?,
                '/' => return None,
                _ => unreachable!(),
            });
        }
    }
    None
}

fn find_top_level_binary_op(expr: &str, op: char) -> Option<usize> {
    let mut depth = 0i32;
    let bytes = expr.as_bytes();
    let mut i = expr.len();
    while i > 0 {
        i -= 1;
        match bytes[i] as char {
            ')' => depth += 1,
            '(' => depth -= 1,
            c if c == op && depth == 0 && i > 0 => {
                // Unary minus on a negative literal, e.g. `-1` — not used in spell pack.
                if op == '-' && i == 0 {
                    continue;
                }
                return Some(i);
            }
            _ => {}
        }
    }
    None
}

fn enum_name_to_i32(name: &str) -> Option<i32> {
    Some(match name {
        // COMBAT_PARAM_* keys handled via numeric path; COMBAT types:
        "COMBAT_NONE" => 0,
        "COMBAT_PHYSICALDAMAGE" => 1 << 0,
        "COMBAT_ENERGYDAMAGE" => 1 << 1,
        "COMBAT_EARTHDAMAGE" => 1 << 2,
        "COMBAT_FIREDAMAGE" => 1 << 3,
        "COMBAT_UNDEFINEDDAMAGE" => 1 << 4,
        "COMBAT_LIFEDRAIN" => 1 << 5,
        "COMBAT_MANADRAIN" => 1 << 6,
        "COMBAT_HEALING" => 1 << 7,
        "COMBAT_DROWNDAMAGE" => 1 << 8,
        "COMBAT_ICEDAMAGE" => 1 << 9,
        "COMBAT_HOLYDAMAGE" => 1 << 10,
        "COMBAT_DEATHDAMAGE" => 1 << 11,
        // CONST_ME_*
        "CONST_ME_NONE" => 0,
        "CONST_ME_DRAWBLOOD" => 1,
        "CONST_ME_LOSEENERGY" => 2,
        "CONST_ME_POFF" => 3,
        "CONST_ME_BLOCKHIT" => 4,
        "CONST_ME_EXPLOSIONAREA" => 5,
        "CONST_ME_EXPLOSIONHIT" => 6,
        "CONST_ME_FIREAREA" => 7,
        "CONST_ME_YELLOW_RINGS" => 8,
        "CONST_ME_GREEN_RINGS" => 9,
        "CONST_ME_HITAREA" => 10,
        "CONST_ME_TELEPORT" => 11,
        "CONST_ME_ENERGYHIT" => 12,
        "CONST_ME_MAGIC_BLUE" => 13,
        "CONST_ME_MAGIC_RED" => 14,
        "CONST_ME_MAGIC_GREEN" => 15,
        "CONST_ME_HITBYFIRE" => 16,
        "CONST_ME_HITBYPOISON" => 17,
        "CONST_ME_MORTAREA" => 18,
        "CONST_ME_SOUND_GREEN" => 19,
        "CONST_ME_SOUND_RED" => 20,
        "CONST_ME_POISONAREA" => 21,
        "CONST_ME_SOUND_YELLOW" => 22,
        "CONST_ME_SOUND_PURPLE" => 23,
        "CONST_ME_SOUND_BLUE" => 24,
        "CONST_ME_SOUND_WHITE" => 25,
        "CONST_ME_BUBBLES" => 26,
        "CONST_ME_CRAPS" => 27,
        "CONST_ME_GIFT_WRAPS" => 28,
        "CONST_ME_FIREWORK_YELLOW" => 29,
        "CONST_ME_FIREWORK_RED" => 30,
        "CONST_ME_FIREWORK_BLUE" => 31,
        "CONST_ME_STUN" => 32,
        "CONST_ME_SLEEP" => 33,
        "CONST_ME_WATERCREATURE" => 34,
        "CONST_ME_GROUNDSHAKER" => 35,
        "CONST_ME_HEARTS" => 36,
        "CONST_ME_FIREATTACK" => 37,
        "CONST_ME_ENERGYAREA" => 38,
        "CONST_ME_SMALLCLOUDS" => 39,
        "CONST_ME_HOLYDAMAGE" => 40,
        "CONST_ME_BIGCLOUDS" => 41,
        "CONST_ME_ICEAREA" => 42,
        "CONST_ME_ICETORNADO" => 43,
        "CONST_ME_ICEATTACK" => 44,
        "CONST_ME_STONES" => 45,
        "CONST_ME_SMALLPLANTS" => 46,
        "CONST_ME_CARNIPHILA" => 47,
        "CONST_ME_PURPLEENERGY" => 48,
        "CONST_ME_YELLOWENERGY" => 49,
        "CONST_ME_HOLYAREA" => 50,
        "CONST_ME_BIGPLANTS" => 51,
        "CONST_ME_CAKE" => 52,
        "CONST_ME_GIANTICE" => 53,
        "CONST_ME_WATERSPLASH" => 54,
        "CONST_ME_PLANTATTACK" => 55,
        "CONST_ME_TUTORIALARROW" => 56,
        "CONST_ME_TUTORIALSQUARE" => 57,
        "CONST_ME_MIRRORHORIZONTAL" => 58,
        "CONST_ME_MIRRORVERTICAL" => 59,
        "CONST_ME_SKULLHORIZONTAL" => 60,
        "CONST_ME_SKULLVERTICAL" => 61,
        "CONST_ME_ASSASSIN" => 62,
        "CONST_ME_STEPSHORIZONTAL" => 63,
        "CONST_ME_BLOODYSTEPS" => 64,
        "CONST_ME_STEPSVERTICAL" => 65,
        "CONST_ME_YALAHARIGHOST" => 66,
        "CONST_ME_BATS" => 67,
        "CONST_ME_SMOKE" => 68,
        "CONST_ME_INSECTS" => 69,
        "CONST_ME_DRAGONHEAD" => 70,
        // CONST_ANI_* — 772 `AnimationType` (`enums.hh`). An unknown name is
        // skipped, so the native cast keeps `distance_effect == 0` and never
        // calls `Missile`. Values match `ShootEffect` / TFS `ShootType_t`.
        "CONST_ANI_NONE" => 0,
        "CONST_ANI_SPEAR" => 1,
        "CONST_ANI_BOLT" => 2,
        "CONST_ANI_ARROW" => 3,
        "CONST_ANI_FIRE" => 4,
        "CONST_ANI_ENERGY" => 5,
        "CONST_ANI_POISONARROW" => 6,
        "CONST_ANI_BURSTARROW" => 7,
        "CONST_ANI_THROWINGSTAR" => 8,
        "CONST_ANI_THROWINGKNIFE" => 9,
        "CONST_ANI_SMALLSTONE" => 10,
        "CONST_ANI_DEATH" => 11,
        "CONST_ANI_LARGEROCK" => 12,
        "CONST_ANI_SNOWBALL" => 13,
        "CONST_ANI_POWERBOLT" => 14,
        "CONST_ANI_POISON" => 15,
        // 8.0 `ShootType_t` (`const.h` 16–28). The 772 codec omits these.
        "CONST_ANI_INFERNALBOLT" => 16,
        "CONST_ANI_HUNTINGSPEAR" => 17,
        "CONST_ANI_ENCHANTEDSPEAR" => 18,
        "CONST_ANI_REDSTAR" => 19,
        "CONST_ANI_GREENSTAR" => 20,
        "CONST_ANI_ROYALSPEAR" => 21,
        "CONST_ANI_SNIPERARROW" => 22,
        "CONST_ANI_ONYXARROW" => 23,
        "CONST_ANI_PIERCINGBOLT" => 24,
        "CONST_ANI_WHIRLWINDSWORD" => 25,
        "CONST_ANI_WHIRLWINDAXE" => 26,
        "CONST_ANI_WHIRLWINDCLUB" => 27,
        "CONST_ANI_ETHEREALSPEAR" => 28,
        // 8.1-8.60 `ShootType_t` 29-42.
        "CONST_ANI_ICE" => 29,
        "CONST_ANI_EARTH" => 30,
        "CONST_ANI_HOLY" => 31,
        "CONST_ANI_SUDDENDEATH" => 32,
        "CONST_ANI_FLASHARROW" => 33,
        "CONST_ANI_FLAMMINGARROW" => 34,
        "CONST_ANI_SHIVERARROW" => 35,
        "CONST_ANI_ENERGYBALL" => 36,
        "CONST_ANI_SMALLICE" => 37,
        "CONST_ANI_SMALLHOLY" => 38,
        "CONST_ANI_SMALLEARTH" => 39,
        "CONST_ANI_EARTHARROW" => 40,
        "CONST_ANI_EXPLOSION" => 41,
        "CONST_ANI_CAKE" => 42,
        // CONDITION_*
        "CONDITION_NONE" => 0,
        "CONDITION_POISON" => 1 << 0,
        "CONDITION_FIRE" => 1 << 1,
        "CONDITION_ENERGY" => 1 << 2,
        "CONDITION_BLEEDING" => 1 << 3,
        "CONDITION_HASTE" => 1 << 4,
        "CONDITION_PARALYZE" => 1 << 5,
        "CONDITION_OUTFIT" => 1 << 6,
        "CONDITION_INVISIBLE" => 1 << 7,
        "CONDITION_LIGHT" => 1 << 8,
        "CONDITION_MANASHIELD" => 1 << 9,
        "CONDITION_INFIGHT" => 1 << 10,
        "CONDITION_DRUNK" => 1 << 11,
        "CONDITION_MUTED" => 1 << 14,
        "CONDITION_CHANNELMUTEDTICKS" => 1 << 15,
        "CONDITION_YELLTICKS" => 1 << 16,
        "CONDITION_ATTRIBUTES" => 1 << 17,
        "CONDITION_FREEZING" => 1 << 20,
        "CONDITION_DAZZLED" => 1 << 21,
        "CONDITION_CURSED" => 1 << 22,
        // CONDITION_PARAM_* / CONDITIONID_*
        "CONDITION_PARAM_OWNER" => 1,
        "CONDITION_PARAM_TICKS" => 2,
        "CONDITION_PARAM_HEALTHGAIN" => 4,
        "CONDITION_PARAM_HEALTHTICKS" => 5,
        "CONDITION_PARAM_MANAGAIN" => 6,
        "CONDITION_PARAM_MANATICKS" => 7,
        "CONDITION_PARAM_LIGHT_LEVEL" => 10,
        "CONDITION_PARAM_LIGHT_COLOR" => 11,
        "CONDITION_PARAM_SPEED" => 9,
        "CONDITION_PARAM_SUBID" => 45,
        "CONDITION_PARAM_CYCLE" => 56,
        "CONDITION_PARAM_COUNT" => 58,
        "CONDITION_PARAM_MAX_COUNT" => 59,
        "CONDITION_PARAM_OWNERGUID" => 60,
        "CONDITIONID_DEFAULT" => -1,
        "CONDITIONID_COMBAT" => 0,
        "CONDITIONID_HEAD" => 1,
        "CONDITIONID_NECKLACE" => 2,
        "CONDITIONID_BACKPACK" => 3,
        "CONDITIONID_ARMOR" => 4,
        "CONDITIONID_RIGHT" => 5,
        "CONDITIONID_LEFT" => 6,
        "CONDITIONID_LEGS" => 7,
        "CONDITIONID_FEET" => 8,
        "CONDITIONID_RING" => 9,
        "CONDITIONID_AMMO" => 10,
        // ITEM_* (CREATEITEM)
        "ITEM_POISONFIELD_PVP" => 2121,
        "ITEM_FIREFIELD_PVP_FULL" => 2118,
        "ITEM_ENERGYFIELD_PVP" => 2122,
        "ITEM_MAGICWALL" => 2128,
        "ITEM_WILDGROWTH" => 2130,
        // COMBAT_PARAM_* (when used as values — rare)
        "COMBAT_PARAM_TYPE" => 0,
        "COMBAT_PARAM_EFFECT" => 1,
        "COMBAT_PARAM_DISTANCEEFFECT" => 2,
        "COMBAT_PARAM_BLOCKSHIELD" => 3,
        "COMBAT_PARAM_BLOCKARMOR" => 4,
        "COMBAT_PARAM_TARGETCASTERORTOPMOST" => 5,
        "COMBAT_PARAM_CREATEITEM" => 6,
        "COMBAT_PARAM_AGGRESSIVE" => 7,
        "COMBAT_PARAM_DISPEL" => 8,
        "COMBAT_PARAM_NODAMAGE" => 10,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn data_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data")
    }

    /// The 8.60 overlay compiles over the base: its own scripts, not the removed or
    /// replaced 7.72 ones. Weapon spells with a Lua formula stay on the Lua path.
    #[test]
    fn version_860_compiles_from_the_overlay() {
        let paths = tfs_rust_common::DataPaths::for_version(
            data_dir(),
            tfs_rust_common::ProtocolVersion::V860,
        );
        let compiled = compile_native_spell_combats_in(&paths, &ScriptFiles::default());
        let get = |key: &str| compiled.iter().find(|e| e.key == key);
        let ice = get("ex,ori, frigo").expect("ice strike");
        assert_eq!(ice.combat_type, 1 << 9);
        assert_eq!(ice.distance_effect, 37); // CONST_ANI_SMALLICE
        let stalagmite = get("rune:3179").expect("stalagmite");
        assert_eq!(stalagmite.combat_type, 1 << 2);
        assert!(stalagmite.conditions.is_empty(), "not the 7.72 envenom");
        let sd = get("rune:3155").expect("sudden death");
        assert_eq!(sd.combat_type, 1 << 11);
        assert!(
            get("ex,evo, gran, mas, pox").is_none(),
            "poison storm removed"
        );
        for words in ["ex,ori", "ex,ori, hur", "ex,ori, con", "ex,ori, gran"] {
            assert!(get(words).is_none(), "{words} has a Lua weapon formula");
        }
        // The base compile is unchanged.
        let base = compile_native_spell_combats(&data_dir());
        assert!(!base.iter().any(|e| e.key == "ex,ori, frigo"));
    }

    #[test]
    fn energy_strike_compiles_level_magic() {
        let compiled = compile_native_spell_combats(&data_dir());
        let entry = compiled
            .iter()
            .find(|e| e.key == "ex,ori, vis")
            .expect("energy strike");
        assert!(entry.need_direction);
        assert_eq!(entry.combat_type, 1 << 1);
        assert_eq!(entry.effect, 11);
        assert!(entry.aggressive);
        assert_eq!(
            entry.damage,
            CompiledSpellDamage::LevelMagic {
                base: 45,
                variation: 10,
                limit_min: false,
                limit_max: false,
                healing: false,
                additive: Some(AdditiveSpell {
                    magic_min_milli: 1403,
                    base_min_milli: 8000,
                    magic_max_milli: 2203,
                    base_max_milli: 13000,
                }),
            }
        );
    }

    #[test]
    fn berserk_compiles_skill_and_area() {
        let compiled = compile_native_spell_combats(&data_dir());
        let entry = compiled
            .iter()
            .find(|e| e.key == "ex,ori")
            .expect("berserk");
        assert!(entry.area.is_some());
        assert_eq!(
            entry.damage,
            CompiledSpellDamage::Skill {
                base: 80,
                variation: 20,
                limit_min: false,
                limit_max: true,
            }
        );
        assert!(entry.block_armor);
        assert!(!entry.block_shield);
    }

    #[test]
    fn eval_lua_int_expr_parses_light_ticks() {
        assert_eq!(eval_lua_int_expr("(6 * 60 + 10) * 1000"), Some(370_000));
        assert_eq!(eval_lua_int_expr("(11 * 60 + 35) * 1000"), Some(695_000));
        assert_eq!(eval_lua_int_expr("(60 * 33 + 10) * 1000"), Some(1_990_000));
    }

    #[test]
    fn light_spells_compile_condition_level_and_ticks() {
        let compiled = compile_native_spell_combats(&data_dir());
        let light = compiled
            .iter()
            .find(|e| e.key == "ut,evo, lux")
            .expect("utevo lux");
        assert_eq!(light.conditions.len(), 1);
        assert_eq!(light.conditions[0].ctype, 1 << 8);
        assert_eq!(light.conditions[0].light_level, 6);
        assert_eq!(light.conditions[0].ticks, 500_000);

        let gran = compiled
            .iter()
            .find(|e| e.key == "ut,evo, gran, lux")
            .expect("utevo gran lux");
        assert_eq!(gran.conditions[0].light_level, 8);

        let ult = compiled
            .iter()
            .find(|e| e.key == "ut,evo, vis, lux")
            .expect("utevo vis lux");
        assert_eq!(ult.conditions[0].light_level, 9);
    }

    #[test]
    fn antidote_compiles_dispel_no_damage() {
        let compiled = compile_native_spell_combats(&data_dir());
        let entry = compiled
            .iter()
            .find(|e| e.key == "ex,ana, pox")
            .expect("antidote");
        assert_eq!(entry.dispel_type, 1);
        assert!(!entry.aggressive);
        assert_eq!(entry.damage, CompiledSpellDamage::None);
        assert!(!entry.no_damage);
    }

    #[test]
    fn cancel_invisibility_skipped() {
        let compiled = compile_native_spell_combats(&data_dir());
        assert!(
            !compiled.iter().any(|e| e.key == "ex,ana, ina"),
            "cancel invisibility uses TARGETCREATURE callback"
        );
    }

    #[test]
    fn runes_compile_under_their_item_id() {
        let paths = tfs_rust_common::DataPaths::for_version(
            data_dir(),
            tfs_rust_common::ProtocolVersion::V860,
        );
        let compiled = compile_native_spell_combats_in(&paths, &ScriptFiles::default());
        let get = |key: &str| compiled.iter().find(|e| e.key == key).expect("rune");
        let fireball = get("rune:3189");
        assert!(!fireball.need_direction);
        assert_eq!((fireball.distance_effect, fireball.effect), (4, 37));
        let sudden_death = get("rune:3155");
        assert_eq!(
            (sudden_death.distance_effect, sudden_death.effect),
            (32, 18)
        );
    }

    #[test]
    fn eight_zero_missile_names_resolve() {
        assert_eq!(enum_name_to_i32("CONST_ANI_INFERNALBOLT"), Some(16));
        assert_eq!(enum_name_to_i32("CONST_ANI_ETHEREALSPEAR"), Some(28));
        assert_eq!(enum_name_to_i32("CONST_ANI_WHIRLWINDCLUB"), Some(27));
    }

    #[test]
    fn areas_lua_parses_matrix() {
        let path = data_dir().join("scripts/spells/areas.lua");
        let content = std::fs::read_to_string(path).expect("areas.lua");
        let areas = parse_areas_lua(&content);
        assert!(areas.contains_key("AREA_SQUARE1X1"));
        assert!(areas.contains_key("AREA_CIRCLE2X2"));
    }

    #[test]
    fn ultimate_healing_rune_compiles_limit_min() {
        let compiled = compile_native_spell_combats(&data_dir());
        let entry = compiled
            .iter()
            .find(|e| e.key == "rune:3160")
            .expect("ultimate healing rune");
        assert_eq!(
            entry.damage,
            CompiledSpellDamage::LevelMagic {
                base: 250,
                variation: 0,
                limit_min: true,
                limit_max: false,
                healing: true,
                additive: Some(AdditiveSpell {
                    magic_min_milli: 7220,
                    base_min_milli: 44000,
                    magic_max_milli: 12790,
                    base_max_milli: 79000,
                }),
            }
        );
    }

    /// How many shipped spells and runes with an `onCastSpell` have a native version; those with a
    /// rule need none. A script edited here on purpose may leave.
    #[test]
    fn the_shipped_spells_compile() {
        use tfs_rust_common::{MechanicsVersion, ProtocolVersion};
        let count = |version: MechanicsVersion| {
            let paths = tfs_rust_common::DataPaths::for_version(data_dir(), version);
            compile_native_spell_combats_in(&paths, &ScriptFiles::default()).len()
        };
        let counts = [
            MechanicsVersion::V740,
            ProtocolVersion::V772.into(),
            ProtocolVersion::V800.into(),
            ProtocolVersion::V860.into(),
        ]
        .map(count);
        assert_eq!(counts, [21, 21, 20, 43]);
    }

    /// An edited script that says more than the native version can runs as Lua.
    #[test]
    fn a_script_that_says_more_stays_lua() {
        const SCRIPT: &str = r#"
function onGetFormulaValues(player, level, maglevel)
	return player:computeDamage(45, 10)
end

local combat = Combat()
combat:setParameter(COMBAT_PARAM_TYPE, COMBAT_ENERGYDAMAGE)
combat:setCallback(CALLBACK_PARAM_LEVELMAGICVALUE, "onGetFormulaValues")

local condition = Condition(CONDITION_ENERGY)
condition:setParameter(CONDITION_PARAM_TICKS, 5000)
combat:addCondition(condition)

local spell = Spell(SPELL_INSTANT)

function spell.onCastSpell(creature, variant)
	return combat:execute(creature, variant)
end

spell:name("Test")
spell:words("te,st")
spell:register()
"#;
        let count = |script: &str| parse_spell_file(script, &HashMap::new()).len();
        assert_eq!(count(SCRIPT), 1);
        assert_eq!(count(&SCRIPT.replace("(45, 10)", "(60, 10) -- more")), 1);
        for (from, to) in [
            ("return player:computeDamage(45, 10)", "return -5, -9"),
            (
                "return player:computeDamage(45, 10)",
                "return player:computeDamage(level, 10)",
            ),
            (
                "return player:computeDamage(45, 10)",
                "return player:computeDamage(45, 10) * 2",
            ),
            ("\treturn player:", "\tplayer:say(\"hi\")\n\treturn player:"),
            ("COMBAT_ENERGYDAMAGE", "MY_DAMAGE"),
            ("COMBAT_PARAM_TYPE", "COMBAT_PARAM_USECHARGES"),
            ("CONDITION_PARAM_TICKS", "CONDITION_PARAM_STAT_MAGICPOINTS"),
            ("Condition(CONDITION_ENERGY)", "Condition(MY_CONDITION)"),
            (
                "local spell =",
                "combat:setArea(createCombatArea(MY_AREA))\nlocal spell =",
            ),
            (
                "local spell =",
                "combat:setFormula(COMBAT_FORMULA_LEVELMAGIC, 0, 1, 0, 2)\nlocal spell =",
            ),
            (
                "local spell =",
                "if x then\n\tcombat:setParameter(1, 2)\nend\nlocal spell =",
            ),
            (
                "local spell =",
                "for i = 1, 3 do combat:setParameter(1, i) end\nlocal spell =",
            ),
            ("return combat:", "creature:say(\"hi\")\n\treturn combat:"),
        ] {
            assert!(SCRIPT.contains(from), "{from}");
            assert_eq!(count(&SCRIPT.replacen(from, to, 1)), 0, "{to}");
        }
    }

    #[test]
    fn healing_spells_compile_target_caster_or_topmost() {
        let compiled = compile_native_spell_combats(&data_dir());
        for key in [
            "ex,ura",
            "ex,ura, gran",
            "ex,ura, vita",
            "ut,amo, vita",
            "rune:3152",
            "rune:3160",
        ] {
            let entry = compiled.iter().find(|e| e.key == key).expect(key);
            assert!(
                entry.target_caster_or_topmost,
                "{key} must compile TARGETCASTERORTOPMOST"
            );
        }
    }

    #[test]
    fn parse_add_condition_nested_parens() {
        let line = "combat:addCondition(getCondition())";
        assert_eq!(
            parse_combat_add_condition(line).as_deref(),
            Some("getCondition()")
        );
    }

    #[test]
    fn parse_condition_decl_two_args() {
        let line = "local cond = Condition(CONDITION_POISON, CONDITIONID_COMBAT)";
        let (var, spec) = parse_condition_decl(line).expect("decl");
        assert_eq!(var, "cond");
        assert_eq!(spec.ctype, 1);
        assert_eq!(spec.cond_id, 0);
    }
}
