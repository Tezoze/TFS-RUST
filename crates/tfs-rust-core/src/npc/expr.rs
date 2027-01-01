//! Dialogue expression evaluation against a read-only player / session snapshot.

use tfs_rust_content::npcs::{DialogueExpr, ExprOp, SessionVar};

use crate::formulas::NpcTuning;
use crate::player::inventory::money::{ITEM_CRYSTAL_COIN, ITEM_GOLD_COIN, ITEM_PLATINUM_COIN};

/// Read-only values needed to evaluate predicates / reply substitutions.
pub struct EvalContext<'a> {
    pub topic: i32,
    pub price: i32,
    pub amount: i32,
    pub item_type: i32,
    pub data: i32,
    pub captures: [i32; 2],
    pub player_name: &'a str,
    pub player_hp: i32,
    pub player_level: i32,
    pub player_magic_level: i32,
    pub player_sex: u8,
    pub player_vocation: PlayerVocationKind,
    pub player_premium: bool,
    pub player_promoted: bool,
    pub player_pz_block: bool,
    pub burning: i32,
    pub poison: i32,
    pub inventory_count: &'a dyn Fn(i32) -> i32,
    pub quest_value: &'a dyn Fn(u32) -> i32,
    pub spell_known: &'a dyn Fn(i32) -> i32,
    /// The number of the spell with this name, 0 if there is none.
    pub spell_nr: &'a dyn Fn(&str) -> i32,
    pub spell_level: &'a dyn Fn(i32) -> i32,
    pub rng: &'a mut dyn FnMut(i32, i32) -> i32,
    pub game_hour: u8,
    pub game_minute: u8,
    pub world_pvp_enforced: bool,
    pub world_non_pvp: bool,
    pub tuning: NpcTuning,
    /// TVP session string register (`String="…"` / `TeachSpell(String)`).
    pub session_string: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerVocationKind {
    None,
    Knight,
    Paladin,
    Sorcerer,
    Druid,
}

/// Worth of the coins the player carries now, so an action sees what an earlier action,
/// quest step or script of the same rule paid or took.
fn count_money(ctx: &EvalContext<'_>) -> i32 {
    let worth: i64 = [
        (ITEM_GOLD_COIN, 1),
        (ITEM_PLATINUM_COIN, 100),
        (ITEM_CRYSTAL_COIN, 10_000),
    ]
    .iter()
    .map(|&(coin, worth)| i64::from((ctx.inventory_count)(i32::from(coin.get()))) * worth)
    .sum();
    i32::try_from(worth).unwrap_or(i32::MAX)
}

pub fn eval_expr(expr: &DialogueExpr, ctx: &mut EvalContext<'_>) -> i32 {
    match expr {
        DialogueExpr::Lit(n) => *n,
        DialogueExpr::Session(v) => session_value(*v, ctx),
        DialogueExpr::SessionString => 0,
        DialogueExpr::Capture { slot } => {
            let idx = (*slot as usize).saturating_sub(1);
            ctx.captures.get(idx).copied().unwrap_or(-1)
        }
        DialogueExpr::Hp => ctx.player_hp,
        DialogueExpr::Burning => ctx.burning,
        DialogueExpr::Poison => ctx.poison,
        DialogueExpr::Count { item } => {
            let id = eval_expr(item, ctx);
            (ctx.inventory_count)(id)
        }
        DialogueExpr::CountMoney => count_money(ctx),
        DialogueExpr::Level => ctx.player_level,
        DialogueExpr::MagicLevel => ctx.player_magic_level,
        DialogueExpr::QuestValue { storage_id } => (ctx.quest_value)(*storage_id),
        DialogueExpr::Random { lo, hi } => (ctx.rng)(*lo, *hi),
        DialogueExpr::SpellKnown { spell } => {
            let id = spell_id(spell, ctx);
            (ctx.spell_known)(id)
        }
        DialogueExpr::SpellLevel { spell } => {
            let id = spell_id(spell, ctx);
            (ctx.spell_level)(id)
        }
        DialogueExpr::Binary { op, lhs, rhs } => {
            let l = eval_expr(lhs, ctx);
            let r = eval_expr(rhs, ctx);
            apply_op(*op, l, r)
        }
        DialogueExpr::Discounted { price, discounts } => discounts
            .iter()
            .filter(|d| (ctx.quest_value)(d.quest) == d.value)
            .fold(*price, |p, d| {
                p.saturating_sub(i32::try_from(d.amount).unwrap_or(i32::MAX))
            })
            .max(0),
    }
}

/// SpellNr from a literal, session `Type`, or session string (`TeachSpell(String)`).
pub fn spell_id(expr: &DialogueExpr, ctx: &mut EvalContext<'_>) -> i32 {
    match expr {
        DialogueExpr::SessionString => (ctx.spell_nr)(&ctx.session_string),
        other => eval_expr(other, ctx),
    }
}

pub fn eval_compare(
    lhs: &DialogueExpr,
    op: ExprOp,
    rhs: &DialogueExpr,
    ctx: &mut EvalContext<'_>,
) -> bool {
    let l = eval_expr(lhs, ctx);
    let r = eval_expr(rhs, ctx);
    apply_op(op, l, r) != 0
}

fn session_value(v: SessionVar, ctx: &EvalContext<'_>) -> i32 {
    match v {
        SessionVar::Topic => ctx.topic,
        SessionVar::Price => ctx.price,
        SessionVar::Amount => ctx.amount,
        SessionVar::Type => ctx.item_type,
        SessionVar::Data => ctx.data,
    }
}

fn apply_op(op: ExprOp, l: i32, r: i32) -> i32 {
    match op {
        ExprOp::Add => l.saturating_add(r),
        ExprOp::Sub => l.saturating_sub(r),
        ExprOp::Mul => l.saturating_mul(r),
        ExprOp::Eq => i32::from(l == r),
        ExprOp::Ne => i32::from(l != r),
        ExprOp::Lt => i32::from(l < r),
        ExprOp::Le => i32::from(l <= r),
        ExprOp::Gt => i32::from(l > r),
        ExprOp::Ge => i32::from(l >= r),
    }
}

/// Substitute `%N` / `%A` / `%P` / `%T` in reply templates (`FormatNpcResponse`).
///
/// C++ `crnonpl.cc:899-974` recognizes **uppercase** escapes only; any other `%X`
/// (including lowercase `%n/%a/%p/%t` and unknown letters) consumes both characters
/// and emits nothing. Works per character: each one is one Latin-1 byte on the wire.
pub fn format_npc_response(template: &str, ctx: &EvalContext<'_>) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        // A trailing `%` is copied; otherwise `%X` is consumed, emitting only known escapes.
        let Some(esc) = chars.next() else {
            out.push(c);
            break;
        };
        if let Some(s) = format_escape(esc, ctx) {
            out.push_str(&s);
        }
    }
    out
}

/// Latin-1 byte length of an NPC reply (`strlen` in `crnonpl.cc:1108-1119`).
pub fn latin1_len(text: &str) -> usize {
    text.chars().count()
}

fn format_escape(esc: char, ctx: &EvalContext<'_>) -> Option<String> {
    match esc {
        'N' => Some(ctx.player_name.to_string()),
        'A' => Some(ctx.amount.to_string()),
        'P' => Some(ctx.price.to_string()),
        'T' => Some(format_game_time(ctx.game_hour, ctx.game_minute)),
        _ => None,
    }
}

fn format_game_time(hour: u8, minute: u8) -> String {
    // 772 `FormatNpcResponse` `%T` arm (`crnonpl.cc:930-937`). The original binary prints a
    // 12-hour clock, `(Hour + 11) % 12 + 1` (0 and 12 print as 12); fusion32 prints `Hour`
    // and `Hour - 12`.
    let shown = (u32::from(hour) + 11) % 12 + 1;
    let half = if hour < 12 { "am" } else { "pm" };
    format!("{shown}:{minute:02} {half}")
}
