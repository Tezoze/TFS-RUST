//! Run a TFS NPC script against the recording shim and turn what it declared into a
//! native [`PendingNpcDefinition`] plus the parts that need porting by hand.

use mlua::{Function, Lua, Table, Value};

use tfs_rust_content::npc_import::XmlNpcMeta;
use tfs_rust_content::npcs::{
    DialogueAction, DialogueExpr, DialoguePolicy, DialoguePredicate, DialogueProgram,
    DialogueProperty, DialogueRule, DialogueSituation, ExprOp, NpcCallbackId, PendingNpcDefinition,
    ServiceKind, ServiceOffer, ServicePurse, SessionVar, SourceSpan,
};

const SHIM: &str = include_str!("shim.lua");

/// A Lua function in the TFS script, by its line range.
#[derive(Debug, Clone, Default)]
pub struct Lines {
    pub first: usize,
    pub last: usize,
}

/// One TFS-pack travel discount: `amount` off while quest value `quest` equals `value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discount {
    pub quest: u32,
    pub value: i32,
    pub amount: u32,
}

#[derive(Debug, Clone)]
pub enum KeyAction {
    Say {
        text: String,
        reset: bool,
        /// `cost` / `discount` of the keyword, for `|TRAVELCOST|` / `|BLESSCOST|`.
        cost: Option<i64>,
        discounts: Vec<Discount>,
    },
    Travel {
        pos: Option<(i32, i32, i32)>,
        cost: u32,
        premium: bool,
        level: u32,
        text: String,
        discounts: Vec<Discount>,
    },
    Bless {
        index: i32,
        cost: u32,
        premium: bool,
    },
    Promote {
        cost: u32,
        level: u32,
        premium: bool,
        text: String,
    },
    /// A Lua function or a StdModule handler the converter does not know.
    Manual { what: String, lines: Option<Lines> },
    /// No callback: only routes to its children.
    Route,
}

#[derive(Debug, Clone)]
pub struct KeyNode {
    pub words: Vec<String>,
    pub action: KeyAction,
    pub children: Vec<KeyNode>,
}

#[derive(Debug, Clone, Default)]
pub struct ShopRow {
    pub id: u32,
    pub buy: u32,
    pub sell: u32,
    pub sub_type: u32,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct Recorded {
    pub type_fields: std::collections::HashMap<String, RecValue>,
    pub messages: std::collections::HashMap<String, String>,
    pub greet_words: Option<Vec<String>>,
    pub farewell_words: Option<Vec<String>>,
    /// `FocusModule:addGreetMessage` / `addFarewellMessage` words, added to the defaults.
    pub extra_greet_words: Vec<String>,
    pub extra_farewell_words: Vec<String>,
    /// Keywords hung under the greet keyword: they answer right after the greeting.
    pub greet_children: Vec<KeyNode>,
    pub keywords: Vec<KeyNode>,
    pub shop: Vec<ShopRow>,
    pub voices: Vec<(String, u32, u32)>,
    pub callbacks: Vec<(String, Option<Lines>)>,
    pub notes: Vec<String>,
}

/// A recorded `npcType:field(...)` argument.
#[derive(Debug, Clone)]
pub enum RecValue {
    Int(i64),
    Text(String),
    Look(std::collections::HashMap<String, i64>),
    Other,
}

fn lines_of(f: &Function) -> Option<Lines> {
    let info = f.info();
    match (info.line_defined, info.last_line_defined) {
        (Some(first), Some(last)) if first > 0 => Some(Lines { first, last }),
        _ => None,
    }
}

/// Text form of a value; shim symbols (`Storage.X`) print their name.
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.to_string_lossy().to_string(),
        Value::Integer(n) => n.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Boolean(b) => b.to_string(),
        Value::Table(t) => t
            .raw_get::<String>("__symbol")
            .unwrap_or_else(|_| "<table>".into()),
        _ => String::new(),
    }
}

fn num_of(v: &Value) -> Option<i64> {
    match v {
        Value::Integer(n) => Some(*n),
        Value::Number(n) if n.is_finite() => Some(*n as i64),
        _ => None,
    }
}

fn words_of(t: &Table) -> Vec<String> {
    t.sequence_values::<Value>()
        .filter_map(Result::ok)
        .map(|v| text_of(&v))
        .collect()
}

/// The keyword's resolved `discount` (see `DISCOUNTS` in the shim).
fn read_discounts(
    params: &Table,
    words: &[String],
    notes: &mut Vec<String>,
) -> mlua::Result<Vec<Discount>> {
    let raw = match params.get::<Value>("discount")? {
        Value::Nil => return Ok(Vec::new()),
        v => v,
    };
    let Value::Table(list) = params.get::<Value>("__discounts")? else {
        notes.push(format!(
            "keyword {words:?}: discount {} is not one the converter knows; no discount applied",
            text_of(&raw)
        ));
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for row in list.sequence_values::<Table>() {
        let row = row?;
        let Some(quest) = num_of(&row.get::<Value>("quest")?) else {
            let name: String = row.get("name")?;
            notes.push(format!(
                "keyword {words:?}: {name} is not a number; pass --storages <data/lib/core/storages.lua> to apply the discount"
            ));
            return Ok(Vec::new());
        };
        out.push(Discount {
            quest: quest.max(0) as u32,
            value: num_of(&row.get::<Value>("value")?).unwrap_or(1) as i32,
            amount: num_of(&row.get::<Value>("amount")?).unwrap_or(0).max(0) as u32,
        });
    }
    Ok(out)
}

fn read_node(node: &Table, notes: &mut Vec<String>) -> mlua::Result<KeyNode> {
    let words = node
        .get::<Option<Table>>("words")?
        .map(|t| words_of(&t))
        .unwrap_or_default();
    let params: Table = node.get("params")?;
    let callback: Value = node.get("callback")?;
    let param = |k: &str| params.get::<Value>(k).unwrap_or(Value::Nil);
    let u32_param = |k: &str| num_of(&param(k)).unwrap_or(0).max(0) as u32;
    let bool_param = |k: &str| matches!(param(k), Value::Boolean(true));
    let action = match &callback {
        Value::Nil => KeyAction::Route,
        Value::String(s) => match s.to_string_lossy().as_str() {
            "say" => KeyAction::Say {
                text: match param("text") {
                    Value::Nil => text_of(&param("message")),
                    v => text_of(&v),
                },
                reset: bool_param("reset"),
                cost: num_of(&param("cost")),
                discounts: read_discounts(&params, &words, notes)?,
            },
            "travel" => {
                let pos = match param("destination") {
                    Value::Table(t) => match (
                        num_of(&t.get("x")?),
                        num_of(&t.get("y")?),
                        num_of(&t.get("z")?),
                    ) {
                        (Some(x), Some(y), Some(z)) => Some((x as i32, y as i32, z as i32)),
                        _ => None,
                    },
                    _ => None,
                };
                KeyAction::Travel {
                    pos,
                    cost: u32_param("cost"),
                    premium: bool_param("premium"),
                    level: u32_param("level"),
                    text: match param("msg") {
                        Value::Nil => text_of(&param("text")),
                        v => text_of(&v),
                    },
                    discounts: read_discounts(&params, &words, notes)?,
                }
            }
            "bless" => KeyAction::Bless {
                index: num_of(&param("bless")).unwrap_or(0) as i32,
                cost: u32_param("cost"),
                premium: bool_param("premium"),
            },
            "promote" => KeyAction::Promote {
                cost: u32_param("cost"),
                level: u32_param("level"),
                premium: bool_param("premium"),
                text: text_of(&param("text")),
            },
            other => {
                // Keep the parameters (spell name, price, level, ...) in the TODO.
                let mut keys: Vec<String> = params
                    .pairs::<String, Value>()
                    .filter_map(Result::ok)
                    .filter(|(k, _)| k != "npcHandler")
                    .map(|(k, v)| format!("{k}={}", text_of(&v)))
                    .collect();
                keys.sort();
                KeyAction::Manual {
                    what: format!("StdModule.{other} {{{}}}", keys.join(", ")),
                    lines: None,
                }
            }
        },
        Value::Function(f) => KeyAction::Manual {
            what: "Lua function".into(),
            lines: lines_of(f),
        },
        other => {
            notes.push(format!(
                "keyword {words:?}: unknown callback {}",
                text_of(other)
            ));
            KeyAction::Route
        }
    };
    let mut children = Vec::new();
    let kids: Table = node.get("children")?;
    for kid in kids.sequence_values::<Table>() {
        children.push(read_node(&kid?, notes)?);
    }
    Ok(KeyNode {
        words,
        action,
        children,
    })
}

/// Run `source` against the shim and read back what it declared.
#[cfg(test)]
pub fn record(source: &str, file_name: &str) -> Result<Recorded, String> {
    record_with(source, file_name, None)
}

/// Like [`record`], first running `storages` (a pack's `Storage = {...}` file) so storage
/// names resolve to numbers.
pub fn record_with(
    source: &str,
    file_name: &str,
    storages: Option<&str>,
) -> Result<Recorded, String> {
    let lua = Lua::new();
    lua.load(SHIM)
        .set_name("shim.lua")
        .exec()
        .map_err(|e| format!("shim: {e}"))?;
    if let Some(src) = storages {
        lua.load(src)
            .set_name("@storages.lua")
            .exec()
            .map_err(|e| format!("running the storages file: {e}"))?;
    }
    lua.load(source)
        .set_name(format!("@{file_name}"))
        .exec()
        .map_err(|e| format!("running {file_name}: {e}"))?;
    let read = || -> mlua::Result<Recorded> {
        let conv: Table = lua.globals().get("CONV")?;
        let mut rec = Recorded::default();
        let ty: Table = conv.get("npcType")?;
        for pair in ty.pairs::<String, Value>() {
            let (k, v) = pair?;
            let value = match &v {
                Value::Table(t) if t.raw_get::<Value>("__symbol")?.is_nil() => {
                    let mut look = std::collections::HashMap::new();
                    for p in t.pairs::<String, Value>() {
                        let (lk, lv) = p?;
                        if let Some(n) = num_of(&lv) {
                            look.insert(lk, n);
                        }
                    }
                    RecValue::Look(look)
                }
                other => match num_of(other) {
                    Some(n) => RecValue::Int(n),
                    None if matches!(other, Value::String(_)) => RecValue::Text(text_of(other)),
                    None => RecValue::Other,
                },
            };
            rec.type_fields.insert(k, value);
        }
        let messages: Table = conv.get("messages")?;
        for pair in messages.pairs::<String, Value>() {
            let (k, v) = pair?;
            rec.messages.insert(k, text_of(&v));
        }
        rec.greet_words = conv
            .get::<Option<Table>>("greetWords")?
            .map(|t| words_of(&t));
        rec.farewell_words = conv
            .get::<Option<Table>>("farewellWords")?
            .map(|t| words_of(&t));
        rec.extra_greet_words = words_of(&conv.get::<Table>("extraGreetWords")?);
        rec.extra_farewell_words = words_of(&conv.get::<Table>("extraFarewellWords")?);
        if let Some(greet) = conv.get::<Option<Table>>("greetNode")? {
            let kids: Table = greet.get("children")?;
            for kid in kids.sequence_values::<Table>() {
                rec.greet_children.push(read_node(&kid?, &mut rec.notes)?);
            }
        }
        if let Some(root) = conv.get::<Option<Table>>("root")? {
            let kids: Table = root.get("children")?;
            for kid in kids.sequence_values::<Table>() {
                rec.keywords.push(read_node(&kid?, &mut rec.notes)?);
            }
        }
        let shop: Table = conv.get("shop")?;
        for row in shop.sequence_values::<Table>() {
            let row = row?;
            let n = |k: &str| {
                row.get::<Value>(k)
                    .ok()
                    .and_then(|v| num_of(&v))
                    .unwrap_or(0)
            };
            rec.shop.push(ShopRow {
                id: n("id").max(0) as u32,
                buy: n("buy").max(0) as u32,
                sell: n("sell").max(0) as u32,
                sub_type: n("subType").max(0) as u32,
                name: row
                    .get::<Value>("name")
                    .map(|v| text_of(&v))
                    .unwrap_or_default(),
            });
        }
        let voices: Table = conv.get("voices")?;
        for row in voices.sequence_values::<Table>() {
            let row = row?;
            let text = row.get::<Value>("text").map(|v| text_of(&v))?;
            let interval = row
                .get::<Value>("interval")
                .ok()
                .and_then(|v| num_of(&v))
                .unwrap_or(10) as u32;
            let chance = row
                .get::<Value>("chance")
                .ok()
                .and_then(|v| num_of(&v))
                .unwrap_or(25) as u32;
            // TFS VoiceModule timeouts are seconds.
            rec.voices
                .push((text, interval.saturating_mul(1000), chance.clamp(1, 100)));
        }
        let callbacks: Table = conv.get("callbacks")?;
        for row in callbacks.sequence_values::<Table>() {
            let row = row?;
            let kind = row.get::<Value>("kind").map(|v| text_of(&v))?;
            let lines = match row.get::<Value>("fn")? {
                Value::Function(f) => lines_of(&f),
                _ => None,
            };
            rec.callbacks.push((kind, lines));
        }
        let notes: Table = conv.get("notes")?;
        for n in notes.sequence_values::<String>() {
            rec.notes.push(n?);
        }
        Ok(rec)
    };
    read().map_err(|e| format!("reading what {file_name} declared: {e}"))
}

/// A custom action stub for a keyword that has to be ported by hand.
#[derive(Debug, Clone)]
pub struct ManualKeyword {
    pub action: String,
    pub words: Vec<String>,
    pub what: String,
    pub lines: Option<Lines>,
}

#[derive(Debug, Default)]
pub struct Converted {
    pub def: PendingNpcDefinition,
    pub shop: Vec<ShopRow>,
    pub manual: Vec<ManualKeyword>,
    pub callbacks: Vec<(String, Option<Lines>)>,
    pub todos: Vec<String>,
    pub native_rules: usize,
}

impl Converted {
    pub fn report(&self) -> String {
        let mut out = format!(
            "{}: {} native rules, {} shop items, {} voices",
            self.def.name,
            self.native_rules,
            self.shop.len(),
            self.def.voices.len()
        );
        if !self.manual.is_empty() || !self.callbacks.is_empty() {
            out.push_str(&format!(
                "\nto port by hand: {} keyword callback(s), {} handler callback(s) (see TODO in the output)",
                self.manual.len(),
                self.callbacks.len()
            ));
        }
        for t in &self.todos {
            out.push_str(&format!("\nnote: {t}"));
        }
        out
    }
}

fn span(file: &str) -> SourceSpan {
    SourceSpan::lua(file, 0)
}

/// TFS message text → native reply text: `|PLAYERNAME|` → `%N`; `{keyword}` braces (a
/// client highlight the 7.72 client does not have) are dropped.
fn reply_text(text: &str, todos: &mut Vec<String>) -> String {
    // |TIME| is the game clock, which is the native %T (7.72 FormatNpcResponse).
    let mut out = text.replace("|PLAYERNAME|", "%N").replace("|TIME|", "%T");
    out = out.replace(['{', '}'], "");
    if out.contains('|') {
        todos.push(format!("reply still has a TFS placeholder: {out:?}"));
    }
    out
}

/// TFS keyword (whole words) → native word patterns (`$` = the word ends there).
fn word_patterns(words: &[String], todos: &mut Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for w in words {
        if w.chars().any(|c| "^$%[]().*+?".contains(c)) {
            todos.push(format!(
                "keyword {w:?} looks like a Lua pattern; check the conversion"
            ));
        }
        for part in w.split_whitespace() {
            out.push(format!("{}$", part.to_lowercase()));
        }
    }
    out
}

/// `cost - amount * (QuestValue(quest) = value) - ...`, the 7.72 way to work a price out.
fn discounted_price(cost: i32, discounts: &[Discount]) -> DialogueExpr {
    discounts
        .iter()
        .fold(DialogueExpr::Lit(cost), |acc, d| DialogueExpr::Binary {
            op: ExprOp::Sub,
            lhs: Box::new(acc),
            rhs: Box::new(DialogueExpr::Binary {
                op: ExprOp::Mul,
                lhs: Box::new(DialogueExpr::Lit(d.amount as i32)),
                rhs: Box::new(DialogueExpr::Binary {
                    op: ExprOp::Eq,
                    lhs: Box::new(DialogueExpr::QuestValue {
                        storage_id: d.quest,
                    }),
                    rhs: Box::new(DialogueExpr::Lit(d.value)),
                }),
            }),
        })
}

struct RuleBuilder<'a> {
    file: &'a str,
    rules: Vec<DialogueRule>,
    next_topic: i32,
    manual: Vec<ManualKeyword>,
    todos: Vec<String>,
}

impl RuleBuilder<'_> {
    fn topic_is(&self, topic: i32) -> DialoguePredicate {
        DialoguePredicate::Expression {
            expr: DialogueExpr::Session(SessionVar::Topic),
            op: ExprOp::Eq,
            rhs: DialogueExpr::Lit(topic),
            span: span(self.file),
        }
    }

    fn set_topic(&self, topic: i32) -> DialogueAction {
        DialogueAction::SetSession {
            var: SessionVar::Topic,
            expr: DialogueExpr::Lit(topic),
            span: span(self.file),
        }
    }

    /// A discounted trip in the 7.72 captain style (`captain1.npc`): a PZBlock refusal, then
    /// `CountMoney>=Price -> DeleteMoney, Idle, EffectOpp(11), Teleport, EffectOpp(11)`, with
    /// the price worked out from the quest values. The caller adds the "not enough money" rule.
    fn discounted_travel(
        &mut self,
        base: &[DialoguePredicate],
        (x, y, z): (i32, i32, i32),
        price: DialogueExpr,
        premium: bool,
        level: u32,
        text: String,
    ) {
        let sp = || span(self.file);
        let mut pz = base.to_vec();
        pz.push(DialoguePredicate::Property {
            name: DialogueProperty::PzBlock,
            span: sp(),
        });
        self.rules.push(DialogueRule {
            predicates: pz,
            actions: vec![DialogueAction::Say {
                text: "First get rid of those blood stains! You are not going to ruin my vehicle!"
                    .into(),
                span: sp(),
            }],
            span: sp(),
        });
        let mut pay = base.to_vec();
        if premium {
            pay.push(DialoguePredicate::Property {
                name: DialogueProperty::Premium,
                span: sp(),
            });
        }
        if level > 0 {
            pay.push(DialoguePredicate::Expression {
                expr: DialogueExpr::Level,
                op: ExprOp::Ge,
                rhs: DialogueExpr::Lit(level as i32),
                span: sp(),
            });
        }
        pay.push(DialoguePredicate::Expression {
            expr: DialogueExpr::CountMoney,
            op: ExprOp::Ge,
            rhs: price.clone(),
            span: sp(),
        });
        let text = if text.is_empty() {
            "Set the sails!".to_string()
        } else {
            text
        };
        self.rules.push(DialogueRule {
            predicates: pay,
            actions: vec![
                DialogueAction::Say { text, span: sp() },
                DialogueAction::DeleteMoney {
                    amount: price,
                    span: sp(),
                },
                DialogueAction::Idle { span: sp() },
                DialogueAction::EffectOpp {
                    effect_id: 11,
                    span: sp(),
                },
                DialogueAction::Teleport {
                    x,
                    y,
                    z,
                    span: sp(),
                },
                DialogueAction::EffectOpp {
                    effect_id: 11,
                    span: sp(),
                },
            ],
            span: sp(),
        });
    }

    fn service(
        &self,
        kind: ServiceKind,
        price: u32,
        premium: bool,
        level: u32,
        text: String,
    ) -> DialogueAction {
        DialogueAction::Service {
            offer: ServiceOffer {
                pz_clear: matches!(kind, ServiceKind::Travel { .. }),
                kind,
                price,
                premium,
                level,
                purse: ServicePurse::Inventory,
                text,
                span: span(self.file),
            },
        }
    }

    fn add_node(&mut self, node: &KeyNode, parent_topic: i32) {
        let topic = if node.children.is_empty() {
            0
        } else {
            self.next_topic += 1;
            self.next_topic
        };
        let mut predicates = vec![DialoguePredicate::Situation {
            kind: DialogueSituation::Default,
            span: span(self.file),
        }];
        let patterns = word_patterns(&node.words, &mut self.todos);
        if !patterns.is_empty() {
            predicates.push(DialoguePredicate::Words {
                patterns,
                span: span(self.file),
            });
        }
        if parent_topic > 0 {
            predicates.push(self.topic_is(parent_topic));
        }
        let mut actions = Vec::new();
        let mut leaf_resets = parent_topic > 0;
        match &node.action {
            KeyAction::Say {
                text,
                reset,
                cost,
                discounts,
            } => {
                // StdModule.say fills |TRAVELCOST| / |BLESSCOST| from the keyword's cost. With a
                // discount the rule works the price out first and says it as %P.
                let mut text = text.clone();
                if let Some(cost) = cost {
                    if discounts.is_empty() {
                        text = text
                            .replace("|TRAVELCOST|", &cost.to_string())
                            .replace("|BLESSCOST|", &cost.to_string());
                    } else {
                        text = text
                            .replace("|TRAVELCOST|", "%P")
                            .replace("|BLESSCOST|", "%P");
                        actions.push(DialogueAction::SetSession {
                            var: SessionVar::Price,
                            expr: discounted_price(*cost as i32, discounts),
                            span: span(self.file),
                        });
                    }
                }
                let text = reply_text(&text, &mut self.todos);
                if !text.is_empty() {
                    actions.push(DialogueAction::Say {
                        text,
                        span: span(self.file),
                    });
                }
                leaf_resets |= *reset;
            }
            KeyAction::Travel {
                pos,
                cost,
                premium,
                level,
                text,
                discounts,
            } => match pos {
                Some((x, y, z)) if !discounts.is_empty() => {
                    let text = reply_text(text, &mut self.todos);
                    if discounts.iter().map(|d| d.amount).sum::<u32>() > *cost {
                        self.todos.push(format!(
                            "travel keyword {:?}: the discounts can add up to more than the cost",
                            node.words
                        ));
                    }
                    self.discounted_travel(
                        &predicates,
                        (*x, *y, *z),
                        discounted_price(*cost as i32, discounts),
                        *premium,
                        *level,
                        text,
                    );
                    actions.push(DialogueAction::Say {
                        text: "You don't have enough money.".into(),
                        span: span(self.file),
                    });
                }
                Some((x, y, z)) => {
                    let text = reply_text(text, &mut self.todos);
                    actions.push(self.service(
                        ServiceKind::Travel {
                            x: *x,
                            y: *y,
                            z: *z,
                            destination: None,
                        },
                        *cost,
                        *premium,
                        *level,
                        text,
                    ))
                }
                None => self.todos.push(format!(
                    "travel keyword {:?} has no destination position",
                    node.words
                )),
            },
            KeyAction::Bless {
                index,
                cost,
                premium,
            } => actions.push(self.service(
                ServiceKind::Bless { index: *index },
                *cost,
                *premium,
                0,
                String::new(),
            )),
            KeyAction::Promote {
                cost,
                level,
                premium,
                text,
            } => {
                let text = reply_text(text, &mut self.todos);
                actions.push(self.service(ServiceKind::Promote, *cost, *premium, *level, text))
            }
            KeyAction::Manual { what, lines } => {
                let name = format!("port_{}", self.manual.len() + 1);
                actions.push(DialogueAction::Custom {
                    callback_id: NpcCallbackId(0),
                    name: name.clone(),
                    span: span(self.file),
                });
                self.manual.push(ManualKeyword {
                    action: name,
                    words: node.words.clone(),
                    what: what.clone(),
                    lines: lines.clone(),
                });
            }
            KeyAction::Route => {}
        }
        if topic > 0 {
            actions.push(self.set_topic(topic));
        } else if leaf_resets {
            actions.push(self.set_topic(0));
        }
        if !actions.is_empty() {
            self.rules.push(DialogueRule {
                predicates,
                actions,
                span: span(self.file),
            });
        }
        for child in &node.children {
            self.add_node(child, topic);
        }
    }
}

fn look_field(look: &std::collections::HashMap<String, i64>, k: &str) -> i64 {
    look.get(k).copied().unwrap_or(0)
}

/// Build the native definition from what the script declared (and its XML, if given).
pub fn convert(
    rec: &Recorded,
    xml: Option<&XmlNpcMeta>,
    name: Option<&str>,
    file: &str,
) -> Converted {
    let mut def = PendingNpcDefinition {
        health_max: 100,
        source_file: file.to_string(),
        ..Default::default()
    };
    let stem = file.trim_end_matches(".lua");
    def.name = name
        .map(str::to_string)
        .or_else(|| xml.map(|x| x.name.clone()))
        .or_else(|| match rec.type_fields.get("name") {
            Some(RecValue::Text(t)) => Some(t.clone()),
            _ => None,
        })
        .unwrap_or_else(|| {
            let mut c = stem.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        });
    if let Some(x) = xml {
        def.appearance = x.appearance.clone();
        def.movement = x.movement.clone();
        def.parameters = x.parameters.clone();
    }
    let int = |k: &str| match rec.type_fields.get(k) {
        Some(RecValue::Int(n)) => Some(*n),
        _ => None,
    };
    if let Some(RecValue::Look(look)) = rec.type_fields.get("outfit") {
        def.appearance.look_type = look_field(look, "lookType") as u16;
        def.appearance.look_head = look_field(look, "lookHead") as u8;
        def.appearance.look_body = look_field(look, "lookBody") as u8;
        def.appearance.look_legs = look_field(look, "lookLegs") as u8;
        def.appearance.look_feet = look_field(look, "lookFeet") as u8;
        def.appearance.look_addons = look_field(look, "lookAddons") as u8;
        def.appearance.look_type_ex = look_field(look, "lookTypeEx") as u16;
    }
    if let Some(r) = int("walkRadius") {
        def.movement.radius = r.max(0) as u16;
    }
    if let Some(s) = int("baseSpeed") {
        def.movement.speed = s.max(0) as u16;
    }
    if def.movement.speed == 0 {
        def.movement.speed = 100;
    }
    if let Some(h) = int("maxHealth").or(int("health")) {
        def.health_max = h.max(1) as u32;
    }

    let mut b = RuleBuilder {
        file,
        rules: Vec::new(),
        next_topic: 0,
        manual: Vec::new(),
        todos: rec.notes.clone(),
    };
    let msg = |k: &str, default: &str| {
        rec.messages
            .get(k)
            .cloned()
            .unwrap_or_else(|| default.to_string())
    };
    // TFS FocusModule: "hi"/"hello" greet, "bye"/"farewell" end; NpcHandler defaults.
    let mut greet_words = rec
        .greet_words
        .clone()
        .unwrap_or_else(|| vec!["hi".into(), "hello".into()]);
    greet_words.extend(rec.extra_greet_words.iter().cloned());
    let mut farewell_words = rec
        .farewell_words
        .clone()
        .unwrap_or_else(|| vec!["bye".into(), "farewell".into()]);
    farewell_words.extend(rec.extra_farewell_words.iter().cloned());
    let greet_topic = if rec.greet_children.is_empty() {
        0
    } else {
        b.next_topic += 1;
        b.next_topic
    };
    for w in &greet_words {
        let greet = reply_text(&msg("greet", "Greetings, |PLAYERNAME|."), &mut b.todos);
        b.rules.push(DialogueRule {
            predicates: vec![
                DialoguePredicate::Situation {
                    kind: DialogueSituation::Address,
                    span: span(file),
                },
                DialoguePredicate::Words {
                    patterns: word_patterns(std::slice::from_ref(w), &mut b.todos),
                    span: span(file),
                },
                DialoguePredicate::Select { span: span(file) },
            ],
            actions: {
                let mut actions = Vec::new();
                if !greet.is_empty() {
                    actions.push(DialogueAction::Say {
                        text: greet,
                        span: span(file),
                    });
                }
                if greet_topic > 0 {
                    actions.push(b.set_topic(greet_topic));
                }
                actions
            },
            span: span(file),
        });
    }
    for w in &farewell_words {
        let bye = reply_text(&msg("farewell", "Good bye, |PLAYERNAME|."), &mut b.todos);
        b.rules.push(DialogueRule {
            predicates: vec![
                DialoguePredicate::Situation {
                    kind: DialogueSituation::Default,
                    span: span(file),
                },
                DialoguePredicate::Words {
                    patterns: word_patterns(std::slice::from_ref(w), &mut b.todos),
                    span: span(file),
                },
                DialoguePredicate::Select { span: span(file) },
            ],
            actions: {
                let mut actions = Vec::new();
                if !bye.is_empty() {
                    actions.push(DialogueAction::Say {
                        text: bye,
                        span: span(file),
                    });
                }
                actions.push(DialogueAction::Idle { span: span(file) });
                actions
            },
            span: span(file),
        });
    }
    let walkaway = reply_text(&msg("walkaway", "Good bye."), &mut b.todos);
    // setMessage(MESSAGE_WALKAWAY, '') means the NPC says nothing.
    if !walkaway.is_empty() {
        b.rules.push(DialogueRule {
            predicates: vec![DialoguePredicate::Situation {
                kind: DialogueSituation::Vanish,
                span: span(file),
            }],
            actions: vec![DialogueAction::Say {
                text: walkaway,
                span: span(file),
            }],
            span: span(file),
        });
    }
    for node in &rec.greet_children {
        b.add_node(node, greet_topic);
    }
    for node in &rec.keywords {
        b.add_node(node, 0);
    }
    if !rec.shop.is_empty() {
        for w in ["trade", "offer"] {
            b.rules.push(DialogueRule {
                predicates: vec![
                    DialoguePredicate::Situation {
                        kind: DialogueSituation::Default,
                        span: span(file),
                    },
                    DialoguePredicate::Words {
                        patterns: vec![format!("{w}$")],
                        span: span(file),
                    },
                ],
                actions: vec![DialogueAction::OpenShop { span: span(file) }],
                span: span(file),
            });
        }
        b.todos.push(
            "the shop opens the trade window, which 7.72 clients do not have; add keyword sales if you need them there"
                .into(),
        );
    }
    def.voices = rec
        .voices
        .iter()
        .map(
            |(text, interval_ms, chance)| tfs_rust_content::npcs::NpcVoice {
                text: text.clone(),
                interval_ms: (*interval_ms).max(1),
                chance: *chance,
            },
        )
        .collect();
    let native_rules = b.rules.len() - b.manual.len();
    def.dialogue = Some(DialogueProgram {
        // TFS NpcHandler talks to several players at once, each with their own topic.
        policy: DialoguePolicy::PerPlayer,
        rules: b.rules,
    });
    Converted {
        def,
        shop: rec.shop.clone(),
        manual: b.manual,
        callbacks: rec.callbacks.clone(),
        todos: b.todos,
        native_rules,
    }
}
