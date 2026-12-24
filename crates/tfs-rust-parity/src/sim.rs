//! Simulation expectations: `expect` lines checked against the world after a beat.
//!
//! 8.0 and 8.60 have no decompile oracle, so a simulation scenario says what it expects
//! instead of diffing a golden trace. The runner ([`crate::runner::run_sim`]) checks each
//! line after its beat and reports every line that failed.
//!
//! ```text
//! expect <beat>[..<beat>] [not] <subject> <check>
//! ```
//!
//! `<subject>` is an actor label or `tile <dx> <dy> [<dz>]`. A range `3..6` checks the
//! state after beat 6 and looks for packets and texts in beats 3 to 6; a numeric `delta`
//! compares the value after the last beat with the value before the first one. Beat 0
//! is the end of setup (the login burst). `not` inverts the check. `<op>` is one of
//! `= != < <= > >=`; a bare number means `=`.
//!
//! | check | meaning |
//! |---|---|
//! | `<stat> [delta] [<op>] <n>` | `hp maxhp mana maxmana level exp soul stamina speed balance cap freecap maglevel fist club sword axe distance shielding fishing`, and `<skill>tries` / `manaspent` (progress past the level) |
//! | `pos <dx> <dy> [<dz>]` | position relative to the arena centre |
//! | `condition <type>` | a condition of that type is active (`poison fire energy bleeding haste paralyze outfit invisible light manashield infight drunk exhaust_weapon exhaust_combat exhaust_heal muted freezing dazzled cursed regeneration pz` ...) |
//! | `skull <none yellow green white red black orange>` | the creature's skull |
//! | `slot <slot> <type> [[<op>] <n>]`, `slot <slot> empty` | the object in an inventory slot |
//! | `carries <type> [[<op>] <n>]` | that many objects of the type in the slots and the containers in them (default `>= 1`) |
//! | `stacks <type> [[<op>] <n>]` | how many separate objects (stacks) of the type are carried |
//! | `storage <key> [<op>] <n>` | a player storage value (-1 when unset) |
//! | `alive`, `dead` | the creature is on the map / gone or dead |
//! | `hears [<filter>] <text...>` | a text message (`0xB4`) or speech (`0xAA`) containing the text; filter `msg`, `msg:<class>`, `talk`, `talk:<mode>` (wire numbers of the scenario's version) or an actor label (that creature said it) |
//! | `channel <id>` | the player is in that chat channel |
//! | `got <opcode>` | a packet with that opcode (`0x7a`) was sent to the player |
//! | `has <type> [[<op>] <n>]` | (tile subject) objects of the type on the tile, default `>= 1` |
//! | `around <r> <race> [[<op>] <n>]` | (tile subject) living monsters of the race within `r` squares, same floor (default `>= 1`) |
//! | `holds <type> [[<op>] <n>]` | (tile subject) the same, counting inside the containers on the tile too (a corpse's loot) |

use anyhow::{Result, anyhow, bail};
use tfs_rust_common::enums::{ConditionType, SkullType};

/// A comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Op {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "=" | "==" => Self::Eq,
            "!=" => Self::Ne,
            "<" => Self::Lt,
            "<=" => Self::Le,
            ">" => Self::Gt,
            ">=" => Self::Ge,
            _ => return None,
        })
    }

    pub fn holds(self, got: i64, want: i64) -> bool {
        match self {
            Self::Eq => got == want,
            Self::Ne => got != want,
            Self::Lt => got < want,
            Self::Le => got <= want,
            Self::Gt => got > want,
            Self::Ge => got >= want,
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Self::Eq => "=",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
        }
    }
}

/// `<op> <n>` or `<n>` (meaning `=`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cmp {
    pub op: Op,
    pub value: i64,
}

impl Cmp {
    fn parse(w: &[&str], default: Option<Self>) -> Result<Self> {
        match w {
            [] => default.ok_or_else(|| anyhow!("missing a number")),
            [n] => Ok(Self {
                op: Op::Eq,
                value: n.parse()?,
            }),
            [op, n] => Ok(Self {
                op: Op::parse(op).ok_or_else(|| anyhow!("unknown operator `{op}`"))?,
                value: n.parse()?,
            }),
            _ => bail!("expected `[<op>] <n>`, got `{}`", w.join(" ")),
        }
    }

    pub fn holds(self, got: i64) -> bool {
        self.op.holds(got, self.value)
    }

    pub fn describe(self) -> String {
        format!("{} {}", self.op.symbol(), self.value)
    }
}

const AT_LEAST_ONE: Cmp = Cmp {
    op: Op::Ge,
    value: 1,
};

/// A number the runner reads off a creature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stat {
    Hp,
    MaxHp,
    Mana,
    MaxMana,
    Level,
    Exp,
    Soul,
    Stamina,
    Speed,
    Balance,
    Cap,
    FreeCap,
    MagLevel,
    Fist,
    Club,
    Sword,
    Axe,
    Distance,
    Shielding,
    Fishing,
    /// Skill tries past the level (`<skill>tries`) and mana spent (`manaspent`).
    Tries(TriesOf),
    /// The level the client is shown (`shown<skill>`, `shownmagic`): the saved one plus
    /// equipment, the 8.4 buffs and the skill potions.
    Shown(TriesOf),
    /// The magic level progress in percent, as the player data shows it.
    MagPercent,
    /// The blessings bit mask.
    Blessings,
}

/// Which skill's progress a `<skill>tries` stat reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriesOf {
    Fist,
    Club,
    Sword,
    Axe,
    Distance,
    Shielding,
    Fishing,
    Magic,
}

impl Stat {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "hp" => Self::Hp,
            "maxhp" => Self::MaxHp,
            "mana" => Self::Mana,
            "maxmana" => Self::MaxMana,
            "level" => Self::Level,
            "exp" => Self::Exp,
            "soul" => Self::Soul,
            "stamina" => Self::Stamina,
            "speed" => Self::Speed,
            "balance" => Self::Balance,
            "cap" => Self::Cap,
            "freecap" => Self::FreeCap,
            "maglevel" | "magic" => Self::MagLevel,
            "fist" => Self::Fist,
            "club" => Self::Club,
            "sword" => Self::Sword,
            "axe" => Self::Axe,
            "distance" => Self::Distance,
            "shielding" => Self::Shielding,
            "fishing" => Self::Fishing,
            "fisttries" => Self::Tries(TriesOf::Fist),
            "clubtries" => Self::Tries(TriesOf::Club),
            "swordtries" => Self::Tries(TriesOf::Sword),
            "axetries" => Self::Tries(TriesOf::Axe),
            "distancetries" => Self::Tries(TriesOf::Distance),
            "shieldingtries" => Self::Tries(TriesOf::Shielding),
            "fishingtries" => Self::Tries(TriesOf::Fishing),
            "manaspent" => Self::Tries(TriesOf::Magic),
            "shownfist" => Self::Shown(TriesOf::Fist),
            "shownclub" => Self::Shown(TriesOf::Club),
            "shownsword" => Self::Shown(TriesOf::Sword),
            "shownaxe" => Self::Shown(TriesOf::Axe),
            "showndistance" => Self::Shown(TriesOf::Distance),
            "shownshielding" => Self::Shown(TriesOf::Shielding),
            "shownfishing" => Self::Shown(TriesOf::Fishing),
            "shownmagic" => Self::Shown(TriesOf::Magic),
            "magpercent" => Self::MagPercent,
            "blessings" => Self::Blessings,
            _ => return None,
        })
    }
}

/// Which received texts a `hears` check looks at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HearFilter {
    Any,
    /// `0xB4`, optionally of that wire class.
    Message(Option<u8>),
    /// `0xAA`, optionally of that wire mode.
    Talk(Option<u8>),
    /// `0xAA` spoken by this actor.
    From(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Stat {
        stat: Stat,
        delta: bool,
        cmp: Cmp,
    },
    Pos(i32, i32, i32),
    Condition(ConditionType),
    Skull(SkullType),
    /// `None` item: the slot is empty.
    Slot {
        slot: u8,
        item: Option<u16>,
        count: Option<Cmp>,
    },
    Carries {
        item: u16,
        count: Cmp,
    },
    /// `stacks`: how many separate objects of the type are carried (a merged stack is one).
    Stacks {
        item: u16,
        count: Cmp,
    },
    Storage {
        key: u32,
        cmp: Cmp,
    },
    Alive,
    Dead,
    Hears {
        filter: HearFilter,
        text: String,
    },
    Channel(u16),
    Got(u8),
    /// `got <opcode> <bytes...>`: a packet with that opcode whose bytes after the opcode
    /// contain the sequence.
    GotBytes(u8, Vec<ByteTok>),
    TileHas {
        item: u16,
        count: Cmp,
    },
    /// `holds`: like `has`, counting what lies inside containers on the tile too (a corpse).
    TileHolds {
        item: u16,
        count: Cmp,
    },
    /// `around <r> <race>`: living monsters of the race within `r` squares of the tile,
    /// on its floor (a respawn).
    TileAround {
        radius: i32,
        race: String,
        count: Cmp,
    },
}

/// One element of a `got` byte sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ByteTok {
    /// A hex byte (`05`, `0x05`).
    Byte(u8),
    /// `@<label>`: the actor's creature id as the client sees it (`u32`, little endian).
    Id(String),
    /// `'<text>'`: the text's bytes (`_` is a space), without a length.
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Actor(String),
    Tile(i32, i32, i32),
}

/// One `expect` line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expect {
    /// Line number in the scenario file.
    pub line: usize,
    /// The line as written (without its comment).
    pub text: String,
    pub from: u32,
    pub to: u32,
    pub negate: bool,
    pub subject: Subject,
    pub check: Check,
}

/// Outcome of one `expect` line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub line: usize,
    pub text: String,
    pub passed: bool,
    /// What the runner saw.
    pub detail: String,
}

/// Every expectation of one run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SimReport {
    pub scenario: String,
    pub outcomes: Vec<Outcome>,
}

impl SimReport {
    pub fn passed(&self) -> bool {
        self.outcomes.iter().all(|o| o.passed)
    }

    pub fn failures(&self) -> impl Iterator<Item = &Outcome> {
        self.outcomes.iter().filter(|o| !o.passed)
    }

    /// One line per expectation: `ok` or `FAIL`, the line, and what was seen.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for o in &self.outcomes {
            out.push_str(&format!(
                "{} {}:{} `{}`: {}\n",
                if o.passed { "ok  " } else { "FAIL" },
                self.scenario,
                o.line,
                o.text,
                o.detail
            ));
        }
        let failed = self.failures().count();
        out.push_str(&format!(
            "{}: {} expectations, {} failed\n",
            self.scenario,
            self.outcomes.len(),
            failed
        ));
        out
    }
}

fn parse_condition(s: &str) -> Result<ConditionType> {
    Ok(match s {
        "poison" => ConditionType::Poison,
        "fire" => ConditionType::Fire,
        "energy" => ConditionType::Energy,
        "bleeding" => ConditionType::Bleeding,
        "haste" => ConditionType::Haste,
        "paralyze" => ConditionType::Paralyze,
        "outfit" => ConditionType::Outfit,
        "invisible" => ConditionType::Invisible,
        "light" => ConditionType::Light,
        "manashield" => ConditionType::ManaShield,
        "infight" => ConditionType::Infight,
        "drunk" => ConditionType::Drunk,
        "exhaust_weapon" => ConditionType::ExhaustWeapon,
        "exhaust_combat" => ConditionType::ExhaustCombat,
        "exhaust_heal" => ConditionType::ExhaustHeal,
        "muted" => ConditionType::Muted,
        "channel_muted" => ConditionType::ChannelMutedTicks,
        "yell_ticks" => ConditionType::YellTicks,
        "attributes" => ConditionType::Attributes,
        "freezing" => ConditionType::Freezing,
        "dazzled" => ConditionType::Dazzled,
        "cursed" => ConditionType::Cursed,
        "exhaust_group" => ConditionType::ExhaustGroup,
        "pz" => ConditionType::Pz,
        "regeneration" => ConditionType::Regeneration,
        other => bail!("unknown condition `{other}`"),
    })
}

fn parse_skull(s: &str) -> Result<SkullType> {
    Ok(match s {
        "none" => SkullType::None,
        "yellow" => SkullType::Yellow,
        "green" => SkullType::Green,
        "white" => SkullType::White,
        "red" => SkullType::Red,
        "black" => SkullType::Black,
        "orange" => SkullType::Orange,
        other => bail!("unknown skull `{other}`"),
    })
}

fn parse_num_u8(s: &str) -> Result<u8> {
    Ok(match s.strip_prefix("0x") {
        Some(h) => u8::from_str_radix(h, 16)?,
        None => s.parse()?,
    })
}

impl Expect {
    /// The actor the line is about, if any.
    pub fn actor_label(&self) -> Option<&str> {
        let from = match &self.check {
            Check::Hears {
                filter: HearFilter::From(l),
                ..
            } => Some(l.as_str()),
            _ => None,
        };
        match &self.subject {
            Subject::Actor(l) => from.or(Some(l.as_str())),
            Subject::Tile(..) => from,
        }
    }

    /// Parse the words after `expect`.
    pub fn parse(line: usize, text: &str, w: &[&str]) -> Result<Self> {
        let Some((&beats, mut w)) = w.split_first() else {
            bail!("expect <beat> [not] <subject> <check>");
        };
        let (from, to) = match beats.split_once("..") {
            Some((a, b)) => (a.parse()?, b.parse()?),
            None => {
                let b: u32 = beats.parse()?;
                (b, b)
            }
        };
        if from > to {
            bail!("expect beat range {from}..{to} runs backwards");
        }
        if from == 0 && w.contains(&"delta") {
            bail!(
                "a `delta` compares with the state before its first beat, which must be 1 or later"
            );
        }
        let mut negate = false;
        if w.first() == Some(&"not") {
            negate = true;
            w = &w[1..];
        }
        let subject = match w {
            ["tile", rest @ ..] => {
                let n = rest.iter().take_while(|t| t.parse::<i32>().is_ok()).count();
                let ints: Vec<i32> = rest[..n].iter().map(|t| t.parse().unwrap()).collect();
                let (dx, dy, dz) = match ints.as_slice() {
                    [x, y] => (*x, *y, 0),
                    [x, y, z] => (*x, *y, *z),
                    _ => bail!("tile <dx> <dy> [<dz>]"),
                };
                w = &rest[n..];
                Subject::Tile(dx, dy, dz)
            }
            [label, rest @ ..] => {
                w = rest;
                Subject::Actor((*label).to_string())
            }
            [] => bail!("expect needs a subject"),
        };
        // `<subject> not <check>` reads naturally too.
        if w.first() == Some(&"not") {
            negate = !negate;
            w = &w[1..];
        }
        let Some((&what, args)) = w.split_first() else {
            bail!("expect needs a check");
        };
        let check = match (&subject, what) {
            (Subject::Tile(..), "has") => {
                let (item, rest) = args
                    .split_first()
                    .ok_or_else(|| anyhow!("has <type> [[<op>] <n>]"))?;
                Check::TileHas {
                    item: item.parse()?,
                    count: Cmp::parse(rest, Some(AT_LEAST_ONE))?,
                }
            }
            (Subject::Tile(..), "holds") => {
                let (item, rest) = args
                    .split_first()
                    .ok_or_else(|| anyhow!("holds <type> [[<op>] <n>]"))?;
                Check::TileHolds {
                    item: item.parse()?,
                    count: Cmp::parse(rest, Some(AT_LEAST_ONE))?,
                }
            }
            (Subject::Tile(..), "around") => match args {
                [r, race, rest @ ..] => Check::TileAround {
                    radius: r.parse()?,
                    race: race.replace('_', " "),
                    count: Cmp::parse(rest, Some(AT_LEAST_ONE))?,
                },
                _ => bail!("around <r> <race> [[<op>] <n>]"),
            },
            (Subject::Tile(..), other) => {
                bail!("a tile only takes `has`, `holds` or `around`, not `{other}`")
            }
            (_, "pos") => match args {
                [x, y] => Check::Pos(x.parse()?, y.parse()?, 0),
                [x, y, z] => Check::Pos(x.parse()?, y.parse()?, z.parse()?),
                _ => bail!("pos <dx> <dy> [<dz>]"),
            },
            (_, "condition") => match args {
                [c] => Check::Condition(parse_condition(c)?),
                _ => bail!("condition <type>"),
            },
            (_, "skull") => match args {
                [c] => Check::Skull(parse_skull(c)?),
                _ => bail!("skull <colour>"),
            },
            (_, "slot") => match args {
                [slot, "empty"] => Check::Slot {
                    slot: slot_nr(slot)?,
                    item: None,
                    count: None,
                },
                [slot, item, rest @ ..] => Check::Slot {
                    slot: slot_nr(slot)?,
                    item: Some(item.parse()?),
                    count: if rest.is_empty() {
                        None
                    } else {
                        Some(Cmp::parse(rest, None)?)
                    },
                },
                _ => bail!("slot <slot> <type> [[<op>] <n>] | slot <slot> empty"),
            },
            (_, "carries") => {
                let (item, rest) = args
                    .split_first()
                    .ok_or_else(|| anyhow!("carries <type> [[<op>] <n>]"))?;
                Check::Carries {
                    item: item.parse()?,
                    count: Cmp::parse(rest, Some(AT_LEAST_ONE))?,
                }
            }
            (_, "stacks") => {
                let (item, rest) = args
                    .split_first()
                    .ok_or_else(|| anyhow!("stacks <type> [[<op>] <n>]"))?;
                Check::Stacks {
                    item: item.parse()?,
                    count: Cmp::parse(rest, Some(AT_LEAST_ONE))?,
                }
            }
            (_, "storage") => {
                let (key, rest) = args
                    .split_first()
                    .ok_or_else(|| anyhow!("storage <key> [<op>] <n>"))?;
                Check::Storage {
                    key: key.parse()?,
                    cmp: Cmp::parse(rest, None)?,
                }
            }
            (_, "alive") if args.is_empty() => Check::Alive,
            (_, "dead") if args.is_empty() => Check::Dead,
            (_, "channel") => match args {
                [id] => Check::Channel(id.parse()?),
                _ => bail!("channel <id>"),
            },
            (_, "got") => match args {
                [op] => Check::Got(parse_num_u8(op)?),
                [op, bytes @ ..] => Check::GotBytes(
                    parse_num_u8(op)?,
                    bytes
                        .iter()
                        .map(|b| match b.strip_prefix('@') {
                            Some(l) => Ok(ByteTok::Id(l.to_string())),
                            None if b.starts_with('\'') => {
                                Ok(ByteTok::Text(b.trim_matches('\'').replace('_', " ")))
                            }
                            None => Ok(ByteTok::Byte(u8::from_str_radix(
                                b.strip_prefix("0x").unwrap_or(b),
                                16,
                            )?)),
                        })
                        .collect::<Result<_>>()?,
                ),
                _ => bail!("got <opcode> [<hex bytes or @label>...]"),
            },
            (_, "hears") => {
                let (filter, rest) = match args.split_first() {
                    Some((&"msg", rest)) => (HearFilter::Message(None), rest),
                    Some((&"talk", rest)) => (HearFilter::Talk(None), rest),
                    Some((f, rest)) if f.starts_with("msg:") => {
                        (HearFilter::Message(Some(parse_num_u8(&f[4..])?)), rest)
                    }
                    Some((f, rest)) if f.starts_with("talk:") => {
                        (HearFilter::Talk(Some(parse_num_u8(&f[5..])?)), rest)
                    }
                    Some((f, rest)) if f.starts_with("from:") => {
                        (HearFilter::From(f[5..].to_string()), rest)
                    }
                    _ => (HearFilter::Any, args),
                };
                if rest.is_empty() {
                    bail!("hears [<filter>] <text...>");
                }
                Check::Hears {
                    filter,
                    text: rest.join(" "),
                }
            }
            (_, stat) => {
                let stat_kind =
                    Stat::parse(stat).ok_or_else(|| anyhow!("unknown check `{stat}`"))?;
                let (delta, rest) = match args.split_first() {
                    Some((&"delta", rest)) => (true, rest),
                    _ => (false, args),
                };
                Check::Stat {
                    stat: stat_kind,
                    delta,
                    cmp: Cmp::parse(rest, None)?,
                }
            }
        };
        Ok(Self {
            line,
            text: text.to_string(),
            from,
            to,
            negate,
            subject,
            check,
        })
    }
}

fn slot_nr(name: &str) -> Result<u8> {
    Ok(match name {
        "head" => 1,
        "neck" => 2,
        "bag" => 3,
        "torso" => 4,
        "right" => 5,
        "left" => 6,
        "legs" => 7,
        "feet" => 8,
        "finger" => 9,
        "ammo" => 10,
        other => bail!("unknown slot `{other}`"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Expect {
        let w: Vec<&str> = line.split_whitespace().collect();
        Expect::parse(1, line, &w[1..]).unwrap()
    }

    #[test]
    fn parses_the_documented_forms() {
        let e = parse("expect 3 p1 mana delta = -20");
        assert_eq!(
            e.check,
            Check::Stat {
                stat: Stat::Mana,
                delta: true,
                cmp: Cmp {
                    op: Op::Eq,
                    value: -20
                }
            }
        );
        let e = parse("expect 2..5 not p1 condition poison");
        assert!(e.negate && e.from == 2 && e.to == 5);
        let e = parse("expect 4 tile 1 -1 has 3031 >= 10");
        assert_eq!(e.subject, Subject::Tile(1, -1, 0));
        let e = parse("expect 4 tile 1 0 holds 2853 0");
        assert!(matches!(e.check, Check::TileHolds { item: 2853, .. }));
        let e = parse("expect 4 p1 hears from:n1 Welcome");
        assert_eq!(e.actor_label(), Some("n1"));
        let e = parse("expect 4 p1 got 0x7a");
        assert_eq!(e.check, Check::Got(0x7a));
        let e = parse("expect 4 p1 got 0xf2 'Your_report'");
        assert_eq!(
            e.check,
            Check::GotBytes(0xf2, vec![ByteTok::Text("Your report".into())])
        );
        let e = parse("expect 4 p1 got 0x91 @p2 05");
        assert_eq!(
            e.check,
            Check::GotBytes(0x91, vec![ByteTok::Id("p2".into()), ByteTok::Byte(5)])
        );
        let e = parse("expect 4 p1 slot left empty");
        assert!(matches!(e.check, Check::Slot { item: None, .. }));
        let e = parse("expect 4 p1 hears msg:22 You see");
        assert_eq!(
            e.check,
            Check::Hears {
                filter: HearFilter::Message(Some(22)),
                text: "You see".into()
            }
        );
        let e = parse("expect 4 m1 not alive");
        assert!(e.negate && e.check == Check::Alive);
    }

    #[test]
    fn rejects_bad_lines() {
        for line in [
            "expect 5..3 p1 hp 1",
            "expect 1 p1 hp",
            "expect 1 p1 frobs 3",
            "expect 1 tile 0 0 hp 3",
            "expect 1 p1 hp ~ 3",
        ] {
            let w: Vec<&str> = line.split_whitespace().collect();
            assert!(Expect::parse(1, line, &w[1..]).is_err(), "{line}");
        }
    }
}
