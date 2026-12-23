//! Compile simple AID-keyed movement scripts into native relocate specs.
//!
//! Pack surface: TFS revscript `MoveEvent():aid(N)` under `data/scripts/movements/`.
//! C++ reference: `movement.cpp` `MoveEvents::registerLuaEvent`, `executeStep`.

use std::path::Path;

use tfs_rust_common::{DataPaths, ProtocolVersion};

use crate::move_events::MoveEventKind;
use crate::script_files::{ScriptFiles, without_comments};

const AID_MIN: u16 = 3000;
const AID_MAX: u16 = 3123;

/// One compiled handler for an action-id keyed move event in the 3000–3123 range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledAidMoveEntry {
    pub kind: MoveEventKind,
    pub aid: u16,
    pub gate: AidMoveGate,
    pub reloc: AidMoveRelocSpec,
    pub effect: Option<AidMoveEffectSpec>,
    pub set_town: Option<String>,
}

/// Optional player gate extracted from the callback body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AidMoveGate {
    /// No player predicate (typical unconditional `onAddItem` tile paths).
    None,
    /// `creature:isPlayer()` without further checks.
    IsPlayer,
    /// `creature:isPlayer()` and `getLevel() < N`.
    PlayerLevelBelow { level: u32 },
    /// `creature:isPlayer()` and `not isPremium()`.
    PlayerNotPremium,
    /// Vocation if/else with two destinations (optional leading `isPlayer`).
    VocationBranch {
        is_player: bool,
        vocation_ids: Vec<u8>,
    },
}

/// Relocate source position passed to `doRelocate(from, to)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelocFrom {
    ItemPosition,
    Absolute { x: u16, y: u16, z: u8 },
}

/// Destination position for `doRelocate`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelocTo {
    Absolute {
        x: u16,
        y: u16,
        z: u8,
    },
    /// `{x = item:getPosition().x +/- N, y = Y, z = Z}` (or `tileitem` variant).
    ItemXOffset {
        dx: i16,
        y: u16,
        z: u8,
    },
    /// `{x = item:getPosition().x +/- N, y = item:getPosition().y +/- M, z = Z}`.
    ItemRelative {
        dx: i16,
        dy: i16,
        z: u8,
    },
}

/// One or two `doRelocate` arms (vocation portals use if/else).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AidMoveRelocSpec {
    Single {
        from: RelocFrom,
        to: RelocTo,
    },
    VocationBranch {
        from: RelocFrom,
        then_to: RelocTo,
        else_to: RelocTo,
    },
}

/// Optional `Game.sendMagicEffect(pos, id)` side effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AidMoveEffectSpec {
    pub position: EffectPosition,
    pub effect_id: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectPosition {
    Absolute { x: u16, y: u16, z: u8 },
    ItemPosition,
    ItemXOffset { dx: i16, y: u16, z: u8 },
    ItemRelative { dx: i16, dy: i16, z: u8 },
}

/// Scan `data/scripts/movements/**/*.lua` and return compilable AID handlers.
pub fn compile_aid_move_handlers(data_dir: &Path) -> Vec<CompiledAidMoveEntry> {
    let base = DataPaths::base(data_dir, ProtocolVersion::V772);
    compile_aid_move_handlers_in(&base, &ScriptFiles::default())
}

/// As [`compile_aid_move_handlers`], through the overlays of `paths`. `scripts`: the loaded
/// scripts; an action id has the native version of the file that has it.
pub fn compile_aid_move_handlers_in(
    paths: &DataPaths,
    scripts: &ScriptFiles,
) -> Vec<CompiledAidMoveEntry> {
    let mut out = Vec::new();
    for path in paths.files("scripts/movements", true) {
        if path.extension().is_none_or(|e| e != "lua") {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let compiled = parse_movement_file(&content).into_iter();
        out.extend(compiled.filter(|c| scripts.has_move(c.kind, c.aid, &path)));
    }
    out
}

fn parse_movement_file(content: &str) -> Vec<CompiledAidMoveEntry> {
    split_move_event_blocks(&without_comments(content))
        .into_iter()
        .filter_map(|block| parse_move_event_block(&block))
        .collect()
}

fn split_move_event_blocks(content: &str) -> Vec<String> {
    const START: &str = "local moveevent = MoveEvent()";
    let mut blocks = Vec::new();
    let mut rest = content;
    while let Some(start_idx) = rest.find(START) {
        let after_start = start_idx + START.len();
        let tail = &rest[after_start..];
        let end_idx = tail.find(START).map_or(rest.len(), |i| after_start + i);
        blocks.push(rest[..end_idx].to_string());
        rest = &rest[end_idx..];
    }
    blocks
}

fn parse_move_event_block(block: &str) -> Option<CompiledAidMoveEntry> {
    if has_skip_complexity(block) {
        return None;
    }

    let aid = parse_aid(block)?;
    let (kind, callback_field) = parse_kind(block)?;
    let body = extract_callback_body(block, callback_field)?;

    let gate = parse_gate(&body, kind);
    if !has_only_what_compiles(&body, &gate) {
        return None;
    }
    let reloc = parse_reloc_spec(&body, &gate)?;
    let effect = parse_magic_effect(&body);
    let set_town = parse_set_town(&body);

    Some(CompiledAidMoveEntry {
        kind,
        aid,
        gate,
        reloc,
        effect,
        set_town,
    })
}

/// Whether the callback holds nothing but what this compiler reads: one `doRelocate`, or one in
/// each arm for a vocation, an effect and a new home town after it, and a condition [`AidMoveGate`]
/// can say. Anything else stays a Lua script, so the native handler never drops part of it.
fn has_only_what_compiles(body: &str, gate: &AidMoveGate) -> bool {
    let Some((_, code)) = body.split_once(')') else {
        return false;
    };
    let mut shape: String = code.split_whitespace().collect();
    for (call, short) in [("doRelocate(", "R;"), ("Game.sendMagicEffect(", "E;")] {
        while let Some(start) = shape.find(call) {
            let args = start + call.len();
            let Some(close) = find_matching_paren(&shape[args..]) else {
                return false;
            };
            if !split_args(&shape[args..args + close]).all(is_known_argument) {
                return false;
            }
            shape.replace_range(start..=args + close, short);
        }
    }
    if let Some(start) = shape.find("creature:getPlayer():setTown(Town(\"") {
        let Some(len) = shape[start..].find("\"))") else {
            return false;
        };
        shape.replace_range(start..start + len + "\"))".len(), "T;");
    }
    let inner = match gate {
        AidMoveGate::None => shape.strip_suffix("end"),
        _ => shape
            .strip_prefix("if")
            .and_then(|s| s.split_once("then"))
            .filter(|(cond, _)| is_known_condition(cond, gate))
            .and_then(|(_, rest)| rest.strip_suffix("endend")),
    };
    match gate {
        AidMoveGate::VocationBranch { .. } => inner == Some("R;elseR;"),
        _ => matches!(inner, Some("R;" | "R;E;" | "R;T;" | "R;T;E;")),
    }
}

/// The arguments of a call, whitespace taken out.
fn split_args(args: &str) -> impl Iterator<Item = &str> {
    let comma = find_top_level_comma(args).unwrap_or(args.len());
    [&args[..comma], args.get(comma + 1..).unwrap_or("")].into_iter()
}

/// A number, the place of the item, or `{x = , y = , z = }` of numbers and offsets to the item.
fn is_known_argument(arg: &str) -> bool {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let of_item = |s: &str| {
        ["item:getPosition()", "tileitem:getPosition()"]
            .iter()
            .find_map(|item| s.strip_prefix(item).map(str::to_string))
    };
    if number(arg) || of_item(arg).is_some_and(|rest| rest.is_empty()) {
        return true;
    }
    let Some(fields) = arg.strip_prefix('{').and_then(|a| a.strip_suffix('}')) else {
        return false;
    };
    let fields: Vec<&str> = fields.split(',').collect();
    fields.len() == 3
        && fields.iter().zip(["x", "y", "z"]).all(|(field, axis)| {
            let Some(value) = field.strip_prefix(axis).and_then(|f| f.strip_prefix('=')) else {
                return false;
            };
            let offset = |rest: &str| {
                rest.strip_prefix('.')
                    .and_then(|r| r.strip_prefix(axis))
                    .is_some_and(|r| r.is_empty() || r.strip_prefix(['+', '-']).is_some_and(number))
            };
            number(value) || axis != "z" && of_item(value).is_some_and(|rest| offset(&rest))
        })
}

/// Whether `cond`, whitespace taken out, says what `gate` does and no more.
fn is_known_condition(cond: &str, gate: &AidMoveGate) -> bool {
    const PLAYER: &str = "creature:isPlayer()";
    match gate {
        AidMoveGate::None => false,
        AidMoveGate::IsPlayer => cond == PLAYER,
        AidMoveGate::PlayerLevelBelow { level } => {
            cond == format!("{PLAYER}andcreature:getPlayer():getLevel()<{level}")
        }
        AidMoveGate::PlayerNotPremium => {
            cond == format!("{PLAYER}andnotcreature:getPlayer():isPremium()")
        }
        AidMoveGate::VocationBranch {
            is_player,
            vocation_ids,
        } => {
            let one = |id: &u8| format!("creature:getPlayer():getVocation():getId()=={id}");
            let any = vocation_ids.iter().map(one).collect::<Vec<_>>().join("or");
            match (is_player, vocation_ids.len()) {
                (true, 1) => cond == format!("{PLAYER}and{any}"),
                (true, _) => cond == format!("{PLAYER}and({any})"),
                (false, _) => cond == any,
            }
        }
    }
}

fn has_skip_complexity(block: &str) -> bool {
    const SKIP: &[&str] = &[
        "onStepOut",
        "getStorageValue",
        "setStorageValue",
        "getStorage",
        "setStorage",
        ":transform(",
        "createMonster",
        "doTargetCombat",
        ":addDamage",
        "clearField",
        "doCreateItem",
        "doRemoveItem",
        "doSetItemActionId",
    ];
    if SKIP.iter().any(|kw| block.contains(kw)) {
        return true;
    }
    // StepOut-only: has onStepOut but neither onStepIn nor onAddItem.
    block.contains("onStepOut") && !block.contains("onStepIn") && !block.contains("onAddItem")
}

fn parse_aid(block: &str) -> Option<u16> {
    let marker = ":aid(";
    let start = block.find(marker)? + marker.len();
    let tail = block[start..].trim_start();
    let end = tail.find(')')?;
    let raw = tail[..end].trim();
    let aid: u16 = raw.parse().ok()?;
    (AID_MIN..=AID_MAX).contains(&aid).then_some(aid)
}

fn parse_kind(block: &str) -> Option<(MoveEventKind, &'static str)> {
    let tile_item = block.contains(":tileItem(true)");
    if block.contains("function moveevent.onStepIn(") {
        Some((MoveEventKind::StepIn, "onStepIn"))
    } else if block.contains("function moveevent.onAddItem(") {
        let kind = MoveEventKind::AddItem.with_tile_item(tile_item);
        Some((kind, "onAddItem"))
    } else {
        None
    }
}

fn extract_callback_body(block: &str, field: &str) -> Option<String> {
    let head = format!("function moveevent.{field}(");
    let start = block.find(&head)?;
    let register_pos = block.find("moveevent:").unwrap_or(block.len());
    let chunk = &block[start..register_pos];
    let end_idx = chunk.rfind("\nend")?;
    Some(chunk[..end_idx + "\nend".len()].to_string())
}

fn parse_gate(body: &str, kind: MoveEventKind) -> AidMoveGate {
    if !matches!(kind, MoveEventKind::StepIn) {
        return AidMoveGate::None;
    }

    let cond = extract_top_if_condition(body);
    let Some(cond) = cond else {
        return AidMoveGate::None;
    };

    let is_player = cond.contains("creature:isPlayer()");
    let level_below = parse_level_below(&cond);
    let not_premium = cond.contains("isPremium()") && cond.contains("not ");
    let vocation_ids = parse_vocation_ids(&cond);

    if let Some(ids) = vocation_ids {
        return AidMoveGate::VocationBranch {
            is_player,
            vocation_ids: ids,
        };
    }
    if is_player && not_premium {
        return AidMoveGate::PlayerNotPremium;
    }
    if is_player {
        if let Some(level) = level_below {
            return AidMoveGate::PlayerLevelBelow { level };
        }
        return AidMoveGate::IsPlayer;
    }
    AidMoveGate::None
}

fn extract_top_if_condition(body: &str) -> Option<String> {
    let marker = "if ";
    let start = body.find(marker)? + marker.len();
    let tail = &body[start..];
    let then_idx = tail.find(" then")?;
    Some(normalize_ws(&tail[..then_idx]))
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_level_below(cond: &str) -> Option<u32> {
    let marker = "getLevel() < ";
    let idx = cond.find(marker)? + marker.len();
    let tail = cond[idx..].trim();
    let end = tail
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(tail.len());
    tail[..end].parse().ok()
}

fn parse_vocation_ids(cond: &str) -> Option<Vec<u8>> {
    if !cond.contains("getVocation():getId()") {
        return None;
    }
    let mut ids = Vec::new();
    let mut rest = cond;
    while let Some(idx) = rest.find("getId() ==") {
        let tail = &rest[idx + "getId() ==".len()..];
        let tail = tail.trim_start();
        let end = tail
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(tail.len());
        if end == 0 {
            break;
        }
        if let Ok(id) = tail[..end].parse::<u8>() {
            ids.push(id);
        }
        rest = &tail[end..];
    }
    (!ids.is_empty()).then_some(ids)
}

fn parse_reloc_spec(body: &str, gate: &AidMoveGate) -> Option<AidMoveRelocSpec> {
    let calls = extract_do_relocate_calls(body);
    match gate {
        AidMoveGate::VocationBranch { .. } => {
            if calls.len() < 2 {
                return None;
            }
            let (from0, then_to) = parse_do_relocate(&calls[0])?;
            let (from1, else_to) = parse_do_relocate(&calls[1])?;
            if from0 != from1 {
                return None;
            }
            Some(AidMoveRelocSpec::VocationBranch {
                from: from0,
                then_to,
                else_to,
            })
        }
        AidMoveGate::None
        | AidMoveGate::IsPlayer
        | AidMoveGate::PlayerLevelBelow { .. }
        | AidMoveGate::PlayerNotPremium => {
            let (from, to) = parse_do_relocate(calls.first()?)?;
            Some(AidMoveRelocSpec::Single { from, to })
        }
    }
}

fn extract_do_relocate_calls(body: &str) -> Vec<String> {
    let mut calls = Vec::new();
    let mut rest = body;
    while let Some(idx) = rest.find("doRelocate(") {
        let start = idx + "doRelocate(".len();
        let tail = &rest[start..];
        if let Some(close) = find_matching_paren(tail) {
            calls.push(tail[..close].to_string());
            rest = &tail[close + 1..];
        } else {
            break;
        }
    }
    calls
}

fn find_matching_paren(s: &str) -> Option<usize> {
    let mut depth = 1usize;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_do_relocate(args: &str) -> Option<(RelocFrom, RelocTo)> {
    let comma = find_top_level_comma(args)?;
    let from_raw = args[..comma].trim();
    let to_raw = args[comma + 1..].trim();
    let from = parse_reloc_from(from_raw)?;
    let to = parse_reloc_to(to_raw)?;
    Some((from, to))
}

fn find_top_level_comma(s: &str) -> Option<usize> {
    let mut depth_paren = 0i32;
    let mut depth_brace = 0i32;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth_paren += 1,
            ')' => depth_paren -= 1,
            '{' => depth_brace += 1,
            '}' => depth_brace -= 1,
            ',' if depth_paren == 0 && depth_brace == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

fn parse_reloc_from(raw: &str) -> Option<RelocFrom> {
    let raw = raw.trim();
    if raw.contains(":getPosition()") {
        return Some(RelocFrom::ItemPosition);
    }
    parse_position_table(raw).map(|(x, y, z)| RelocFrom::Absolute { x, y, z })
}

fn parse_reloc_to(raw: &str) -> Option<RelocTo> {
    let raw = raw.trim();
    if let Some((x, y, z)) = parse_position_table(raw) {
        return Some(RelocTo::Absolute { x, y, z });
    }
    parse_item_relative_dest(raw)
}

fn parse_position_table(raw: &str) -> Option<(u16, u16, u8)> {
    let raw = raw.trim();
    if !raw.starts_with('{') {
        return None;
    }
    let x = parse_table_field_u16(raw, 'x')?;
    let y = parse_table_field_u16(raw, 'y')?;
    let z = parse_table_field_u8(raw, 'z')?;
    Some((x, y, z))
}

fn parse_table_field_u16(table: &str, field: char) -> Option<u16> {
    let needle = format!("{field} = ");
    let idx = table.find(&needle)? + needle.len();
    let tail = table[idx..].trim_start();
    parse_lua_number_prefix(tail)
}

fn parse_table_field_u8(table: &str, field: char) -> Option<u8> {
    parse_table_field_u16(table, field).and_then(|n| u8::try_from(n).ok())
}

fn parse_lua_number_prefix(s: &str) -> Option<u16> {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    s[..end].parse().ok()
}

fn parse_item_relative_dest(raw: &str) -> Option<RelocTo> {
    let raw = raw.trim();
    if !raw.starts_with('{') {
        return None;
    }
    let x_expr = extract_table_expr(raw, 'x')?;
    let y_expr = extract_table_expr(raw, 'y')?;
    let z = parse_table_field_u8(raw, 'z')?;

    let (dx, _) = parse_item_axis_expr(&x_expr)?;
    if y_expr.contains(":getPosition().y") {
        let dy = parse_item_axis_expr(&y_expr).map_or(0, |(offset, _)| offset);
        return Some(RelocTo::ItemRelative { dx, dy, z });
    }
    if let Some(y) = parse_lua_number_prefix(y_expr.trim()) {
        return Some(RelocTo::ItemXOffset { dx, y, z });
    }
    None
}

fn extract_table_expr(table: &str, field: char) -> Option<String> {
    let needle = format!("{field} = ");
    let idx = table.find(&needle)? + needle.len();
    let tail = table[idx..].trim_start();
    let end = tail
        .find(',')
        .unwrap_or_else(|| tail.find('}').unwrap_or(tail.len()));
    Some(tail[..end].trim().to_string())
}

fn parse_item_axis_expr(expr: &str) -> Option<(i16, bool)> {
    let expr = expr.trim();
    if !expr.contains(":getPosition().") {
        return None;
    }
    if let Some(idx) = expr.find(".x ") {
        let tail = expr[idx + 3..].trim();
        return parse_axis_offset(tail);
    }
    if let Some(idx) = expr.find(".x") {
        let after_x = &expr[idx + 2..];
        if after_x.trim().is_empty() {
            return Some((0, true));
        }
        if let Some(rest) = after_x
            .strip_prefix('+')
            .or_else(|| after_x.strip_prefix('-'))
        {
            let sign = if after_x.starts_with('-') {
                -1i16
            } else {
                1i16
            };
            let num: i16 = rest
                .trim()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .ok()?;
            return Some((sign * num, true));
        }
    }
    if expr.contains(".y") {
        if !expr.contains('+') && !expr.contains('-') {
            return Some((0, true));
        }
        let plus = expr.find('+').or_else(|| expr.find('-'))?;
        let tail = &expr[plus..];
        let sign = if tail.starts_with('-') { -1i16 } else { 1i16 };
        let num: i16 = tail
            .trim_start_matches(['+', '-'])
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok()?;
        return Some((sign * num, true));
    }
    None
}

fn parse_axis_offset(tail: &str) -> Option<(i16, bool)> {
    let tail = tail.trim();
    if let Some(rest) = tail.strip_prefix('+') {
        let n: i16 = rest.trim().parse().ok()?;
        Some((n, true))
    } else if let Some(rest) = tail.strip_prefix('-') {
        let n: i16 = rest.trim().parse().ok()?;
        Some((-n, true))
    } else {
        None
    }
}

fn parse_magic_effect(body: &str) -> Option<AidMoveEffectSpec> {
    let marker = "Game.sendMagicEffect(";
    let start = body.find(marker)? + marker.len();
    let tail = &body[start..];
    let close = find_matching_paren(tail)?;
    let args = &tail[..close];
    let comma = find_top_level_comma(args)?;
    let pos_raw = args[..comma].trim();
    let id_raw = args[comma + 1..].trim();
    let effect_id: u8 = id_raw.trim().parse().ok()?;
    let position = parse_effect_position(pos_raw)?;
    Some(AidMoveEffectSpec {
        position,
        effect_id,
    })
}

fn parse_effect_position(raw: &str) -> Option<EffectPosition> {
    let raw = raw.trim();
    if raw.contains(":getPosition()") && !raw.starts_with('{') {
        return Some(EffectPosition::ItemPosition);
    }
    if let Some((x, y, z)) = parse_position_table(raw) {
        return Some(EffectPosition::Absolute { x, y, z });
    }
    let reloc_to = parse_item_relative_dest(raw)?;
    Some(match reloc_to {
        RelocTo::Absolute { x, y, z } => EffectPosition::Absolute { x, y, z },
        RelocTo::ItemXOffset { dx, y, z } => EffectPosition::ItemXOffset { dx, y, z },
        RelocTo::ItemRelative { dx, dy, z } => EffectPosition::ItemRelative { dx, dy, z },
    })
}

fn parse_set_town(body: &str) -> Option<String> {
    let marker = "setTown(Town(\"";
    let start = body.find(marker)? + marker.len();
    let tail = &body[start..];
    let end = tail.find("\")")?;
    Some(tail[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const LEVEL_2_BRIDGE: &str = r"local moveevent = MoveEvent()

function moveevent.onStepIn(creature, item, position, fromPosition)
	if creature:isPlayer() and creature:getPlayer():getLevel() < 2 then
		doRelocate(item:getPosition(),{x = item:getPosition().x - 1, y = 32176, z = 07})
		Game.sendMagicEffect({x = item:getPosition().x - 1, y = 32176, z = 07}, 13)
	end
end

moveevent:aid(3051)
moveevent:register()

local moveevent = MoveEvent()

function moveevent.onAddItem(item, tileitem, position)
	doRelocate(tileitem:getPosition(),{x = tileitem:getPosition().x - 1, y = 32176, z = 07})
	Game.sendMagicEffect({x = tileitem:getPosition().x - 1, y = 32176, z = 07}, 13)
end

moveevent:aid(3051)
moveevent:tileItem(true)
moveevent:register()
";

    const PREMIUM_BRIDGE: &str = r"local moveevent = MoveEvent()

function moveevent.onStepIn(creature, item, position, fromPosition)
	if creature:isPlayer() and not creature:getPlayer():isPremium() then
		doRelocate(item:getPosition(),{x = item:getPosition().x + 3, y = item:getPosition().y, z = 07})
		Game.sendMagicEffect(item:getPosition(), 13)
	end
end

moveevent:aid(3052)
moveevent:register()

local moveevent = MoveEvent()

function moveevent.onAddItem(item, tileitem, position)
	doRelocate(tileitem:getPosition(),{x = tileitem:getPosition().x + 3, y = tileitem:getPosition().y, z = 07})
	Game.sendMagicEffect(item:getPosition(), 13)
end

moveevent:aid(3052)
moveevent:tileItem(true)
moveevent:register()
";

    const DRUID_PORTAL: &str = r"local moveevent = MoveEvent()

function moveevent.onStepIn(creature, item, position, fromPosition)
	if creature:isPlayer() and (creature:getPlayer():getVocation():getId() == 2 or creature:getPlayer():getVocation():getId() == 6) then
		doRelocate(item:getPosition(),{x = 32851, y = 32339, z = 06})
	else
		doRelocate(item:getPosition(),{x = 32836, y = 32294, z = 07})
	end
end

moveevent:aid(3116)
moveevent:register()
";

    #[test]
    fn level_2_bridge_compiles_step_in_and_add_item() {
        let entries = parse_movement_file(LEVEL_2_BRIDGE);
        assert_eq!(entries.len(), 2);

        let step_in = entries
            .iter()
            .find(|e| e.kind == MoveEventKind::StepIn)
            .expect("step in");
        assert_eq!(step_in.aid, 3051);
        assert_eq!(step_in.gate, AidMoveGate::PlayerLevelBelow { level: 2 });
        assert_eq!(
            step_in.reloc,
            AidMoveRelocSpec::Single {
                from: RelocFrom::ItemPosition,
                to: RelocTo::ItemXOffset {
                    dx: -1,
                    y: 32176,
                    z: 7
                }
            }
        );
        let effect = step_in.effect.as_ref().expect("effect");
        assert_eq!(effect.effect_id, 13);
        assert_eq!(
            effect.position,
            EffectPosition::ItemXOffset {
                dx: -1,
                y: 32176,
                z: 7
            }
        );

        let add_item = entries
            .iter()
            .find(|e| e.kind == MoveEventKind::AddItemItemTile)
            .expect("tile add item");
        assert_eq!(add_item.aid, 3051);
        assert_eq!(add_item.gate, AidMoveGate::None);
    }

    #[test]
    fn premium_bridge_compiles_not_premium_gate_and_relative_dest() {
        let entries = parse_movement_file(PREMIUM_BRIDGE);
        assert_eq!(entries.len(), 2);

        let step_in = entries
            .iter()
            .find(|e| e.kind == MoveEventKind::StepIn)
            .expect("step in");
        assert_eq!(step_in.aid, 3052);
        assert_eq!(step_in.gate, AidMoveGate::PlayerNotPremium);
        assert_eq!(
            step_in.reloc,
            AidMoveRelocSpec::Single {
                from: RelocFrom::ItemPosition,
                to: RelocTo::ItemRelative { dx: 3, dy: 0, z: 7 }
            }
        );
        let effect = step_in.effect.as_ref().expect("effect");
        assert_eq!(effect.effect_id, 13);
        assert_eq!(effect.position, EffectPosition::ItemPosition);
    }

    #[test]
    fn vocation_portal_compiles_two_arm_reloc() {
        let entries = parse_movement_file(DRUID_PORTAL);
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.aid, 3116);
        assert_eq!(
            entry.gate,
            AidMoveGate::VocationBranch {
                is_player: true,
                vocation_ids: vec![2, 6]
            }
        );
        assert_eq!(
            entry.reloc,
            AidMoveRelocSpec::VocationBranch {
                from: RelocFrom::ItemPosition,
                then_to: RelocTo::Absolute {
                    x: 32851,
                    y: 32339,
                    z: 6
                },
                else_to: RelocTo::Absolute {
                    x: 32836,
                    y: 32294,
                    z: 7
                }
            }
        );
    }

    /// An edited script that says more than the native version can runs as Lua.
    #[test]
    fn a_script_that_says_more_stays_lua() {
        let edit = |script: &str, from: &str, to: &str| {
            assert!(script.contains(from), "{from}");
            parse_movement_file(&script.replacen(from, to, 1)).len()
        };
        let all = parse_movement_file(LEVEL_2_BRIDGE).len();
        for (from, to) in [
            ("getLevel() < 2", "getLevel() > 50"),
            ("getLevel() < 2", "getLevel() < 2 or true"),
            ("item:getPosition(),", "creature:getPosition(),"),
            ("y = 32176", "y = 32176 + 1"),
            ("\t\tGame.", "\t\tlocal there = 5\n\t\tGame."),
            (
                "\t\tGame.",
                "\t\tGame.sendMagicEffect(position, 3)\n\t\tGame.",
            ),
            ("\tend\nend", "\tend\n\treturn false\nend"),
        ] {
            assert_eq!(edit(LEVEL_2_BRIDGE, from, to), all - 1, "{to}");
        }
        // A comment is not a change.
        assert_eq!(
            edit(LEVEL_2_BRIDGE, "\t\tGame.", "\t\t-- back\n\t\tGame."),
            all
        );
        assert_eq!(edit(DRUID_PORTAL, "getId() == 6", "getId() ~= 6"), 0);
        assert_eq!(edit(DRUID_PORTAL, "\telse\n", "\telseif x then\n"), 0);
    }

    /// The shipped scripts that have a native version. A script edited here on purpose may leave.
    #[test]
    fn the_shipped_teleports_compile() {
        let data_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        assert_eq!(compile_aid_move_handlers(&data_dir).len(), 39);
    }

    #[test]
    fn skips_transform_and_storage_scripts() {
        let block = r"local moveevent = MoveEvent()
function moveevent.onStepIn(creature, item, position, fromPosition)
	setStorageValue(creature, 1, 1)
end
moveevent:aid(3001)
moveevent:register()
";
        assert!(parse_movement_file(block).is_empty());

        let block2 = r"local moveevent = MoveEvent()
function moveevent.onStepIn(creature, item, position, fromPosition)
	doRelocate(item:getPosition(), {x=1,y=2,z=3})
	item:transform(1234)
end
moveevent:aid(3001)
moveevent:register()
";
        assert!(parse_movement_file(block2).is_empty());
    }

    #[test]
    fn compile_data_pack_rookgaard_bridges() {
        let data_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let entries = compile_aid_move_handlers(&data_dir);
        assert!(
            entries
                .iter()
                .any(|e| e.aid == 3051 && e.kind == MoveEventKind::StepIn),
            "level_2_bridge step in"
        );
        assert!(
            entries
                .iter()
                .any(|e| e.aid == 3052 && e.kind == MoveEventKind::StepIn),
            "premium_bridge step in"
        );
    }
}
