//! Random scenarios against the live decompile oracle.
//!
//! Each case is either built from scratch or mutated from a committed scenario that
//! already matches. Both sides run it; a case that differs is shrunk to the fewest lines
//! that still differ in the same stream, and written with its diff report. A case depends
//! only on its number, so a run can be repeated.
//!
//! The oracle must have the `parity-batch` mode (`game parity-batch`): it loads the data
//! once, then runs each `<scenario>\t<trace>` line from stdin in a forked child and
//! answers `@done <exit code>`.

mod throws;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::diff::{self, Report, StreamResult};
use crate::runner::{self, Content};
use crate::scenario::Scenario;
use crate::trace;

/// SplitMix64: small, and the same case number gives the same case on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// `lo..=hi`.
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        let span = u64::from(hi.abs_diff(lo)) + 1;
        lo + i32::try_from(self.next() % span).unwrap_or(0)
    }

    fn index(&mut self, len: usize) -> usize {
        usize::try_from(self.next() % (len.max(1) as u64)).unwrap_or(0)
    }

    fn pick<'a, T: ?Sized>(&mut self, from: &[&'a T]) -> &'a T {
        from[self.index(from.len())]
    }

    fn chance(&mut self, percent: i32) -> bool {
        self.range(1, 100) <= percent
    }
}

/// The oracle process in batch mode.
pub struct Oracle {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    dir: PathBuf,
}

impl Oracle {
    /// `game`: the oracle binary. `runtime`: the directory holding `.tibia`. `dir`: a
    /// scratch directory of this process alone.
    pub fn start(game: &Path, runtime: &Path, dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut child = Command::new(game)
            .arg("parity-batch")
            .current_dir(runtime)
            .env("HOME", runtime)
            // The golden traces hold "Your last visit ... UTC".
            .env("TZ", "UTC")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("start {}", game.display()))?;
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().context("oracle stdout")?);
        let mut oracle = Self {
            child,
            stdin,
            stdout,
            dir: dir.canonicalize()?,
        };
        oracle.wait_for("@ready")?;
        Ok(oracle)
    }

    /// Next line starting with `tag`, without it. The server prints Latin-1 to stdout.
    fn wait_for(&mut self, tag: &str) -> Result<String> {
        let mut line = Vec::new();
        loop {
            line.clear();
            if self.stdout.read_until(b'\n', &mut line)? == 0 {
                bail!("the oracle ended before `{tag}` (does it have parity-batch?)");
            }
            if let Some(rest) = line.strip_prefix(tag.as_bytes()) {
                return Ok(String::from_utf8_lossy(rest).trim().to_string());
            }
        }
    }

    /// The oracle's trace of `scenario`, or its exit code when it refused or crashed.
    fn run(&mut self, scenario: &str) -> Result<std::result::Result<String, i32>> {
        let input = self.dir.join("case.scenario");
        let output = self.dir.join("case.jsonl");
        std::fs::write(&input, scenario)?;
        let stdin = self.stdin.as_mut().context("oracle stdin")?;
        writeln!(stdin, "{}\t{}", input.display(), output.display())?;
        stdin.flush()?;
        let code: i32 = self.wait_for("@done")?.parse()?;
        if code != 0 {
            return Ok(Err(code));
        }
        let bytes = std::fs::read(&output)?;
        Ok(Ok(String::from_utf8_lossy(&bytes).into_owned()))
    }
}

impl Drop for Oracle {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.wait();
    }
}

/// What the two sides did with one scenario.
pub enum Verdict {
    Match,
    Differs(Report),
    /// The Rust side panicked.
    Panic(String),
    /// One side cannot run it (exit code of the oracle, or a Rust setup error).
    Refused(String),
}

impl Verdict {
    /// What a shrink must keep.
    fn difference(&self) -> Option<Difference> {
        match self {
            Self::Differs(report) => first_difference(report),
            Self::Panic(_) => Some(Difference::Panic),
            Self::Match | Self::Refused(_) => None,
        }
    }

    pub fn render(&self) -> String {
        match self {
            Self::Match => "match\n".to_string(),
            Self::Differs(report) => report.render(),
            Self::Panic(message) => format!("the Rust side panicked: {message}\n"),
            Self::Refused(why) => format!("refused: {why}\n"),
        }
    }
}

/// The first difference without its numbers, so that a smaller case can show the same one.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Difference {
    Panic,
    Trace {
        stream: &'static str,
        /// Beat 0 holds the lab's setup: a difference there is another one than in play.
        in_setup: bool,
        decompile: String,
        rust: String,
    },
}

impl Difference {
    fn name(&self) -> &'static str {
        match self {
            Self::Panic => "panic",
            Self::Trace { stream, .. } => stream,
        }
    }
}

fn first_difference(report: &Report) -> Option<Difference> {
    report
        .streams
        .iter()
        .filter_map(|(stream, result)| match result {
            StreamResult::Diverged {
                beat,
                decompile,
                rust,
                ..
            } => Some((*beat, stream.name(), decompile, rust)),
            StreamResult::Match { .. } => None,
        })
        .min_by_key(|(beat, stream, ..)| (*beat, *stream))
        .map(|(beat, stream, decompile, rust)| Difference::Trace {
            stream,
            in_setup: beat == 0,
            decompile: shape(decompile.as_deref()),
            rust: shape(rust.as_deref()),
        })
}

/// The kind of a trace line and of the creature it is about: `ins p` for any wakeup of any
/// player. A wire line only says that there is one, `-` that there is none.
fn shape(line: Option<&str>) -> String {
    let Some(line) = line else {
        return "-".to_string();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
        return "wire".to_string();
    };
    let word = |key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .to_string()
    };
    format!("{} {}", word("k"), word("c"))
}

/// Run `text` on both sides.
pub fn versus(content: &Content, oracle: &mut Oracle, text: &str) -> Result<Verdict> {
    let scenario = match Scenario::parse(text) {
        Ok(s) => s,
        Err(e) => return Ok(Verdict::Refused(format!("{e:#}"))),
    };
    let decompile = match oracle.run(text)? {
        Ok(t) => t,
        Err(code) => return Ok(Verdict::Refused(format!("oracle exit code {code}"))),
    };
    let rust = match catch_unwind(AssertUnwindSafe(|| runner::run(content, &scenario))) {
        Ok(Ok(t)) => t,
        Ok(Err(e)) => return Ok(Verdict::Refused(format!("rust: {e:#}"))),
        Err(payload) => {
            let message = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(ToString::to_string))
                .unwrap_or_default();
            return Ok(Verdict::Panic(message));
        }
    };
    let report = diff::diff(
        &scenario.name,
        &trace::parse(&decompile)?,
        &trace::parse(&rust)?,
    );
    Ok(if report.all_match() {
        Verdict::Match
    } else {
        Verdict::Differs(report)
    })
}

const DIRS: &[&str] = &["n", "e", "s", "w", "ne", "se", "sw", "nw"];
const RACES: &[&str] = &[
    "rat",
    "troll",
    "orc",
    "cyclops",
    "wolf",
    "bear",
    "rotworm",
    "deer",
    "rabbit",
    "chicken",
    "hunter",
    "amazon",
    "valkyrie",
    "orc_spearman",
    "orc_shaman",
    "orc_berserker",
    "bandit",
    "minotaur_guard",
    "minotaur_archer",
    "minotaur_mage",
    "poison_spider",
    "giant_spider",
    "dragon",
    "dragon_lord",
    "fire_elemental",
    "beholder",
    "ghoul",
    "skeleton",
    "slime",
    "witch",
    "warlock",
    "necromancer",
    "priestess",
    "vampire",
    "lich",
    "demon",
    "hero",
    "black_knight",
    "scorpion",
    "snake",
    "stalker",
    "monk",
    "crypt_shambler",
    "dworc_voodoomaster",
];
/// Loose objects: coins, tools, weapons, containers, armor, food, blockers.
const LOOSE: &[&str] = &[
    "3031", "3003", "3264", "3267", "3270", "2853", "2854", "3357", "3577", "3578", "2469", "2874",
    "3277", "3457", "3456", "2472", "3447", "3035",
];
const FIELDS: &[&str] = &["2123", "2126", "2127", "2121", "2130"];
const BLOCKERS: &[&str] = &["1112", "1949", "2472", "2469"];
/// Every rune the 7.72 spell list makes; other rune types have no spell there.
const RUNES: &[&str] = &[
    "3147", "3148", "3149", "3152", "3155", "3160", "3164", "3165", "3166", "3172", "3173", "3174",
    "3176", "3177", "3178", "3179", "3180", "3188", "3189", "3190", "3191", "3192", "3195", "3197",
    "3198", "3200", "3203",
];
const WEAPONS: &[&str] = &[
    "3264", "3267", "3270", "3277", "3281", "3300", "3327", "3336",
];
/// Those of [`WEAPONS`] that take both hands.
const TWO_HANDED: &[&str] = &["3281"];
/// The words of every 7.72 spell a player can learn; `"x` stands for what the player adds.
const SPELLS: &[&str] = &[
    "adana ani",
    "adana mort",
    "adana pox",
    "adeta sio",
    "adevo grav flam",
    "adevo grav pox",
    "adevo grav tera",
    "adevo grav vis",
    "adevo ina",
    "adevo mas flam",
    "adevo mas grav flam",
    "adevo mas grav pox",
    "adevo mas grav vis",
    "adevo mas hur",
    "adevo mas pox",
    "adevo mas vis",
    "adevo res flam",
    "adevo res pox",
    "adito grav",
    "adito tera",
    "adori",
    "adori flam",
    "adori gran",
    "adori gran flam",
    "adori vita vis",
    "adura gran",
    "adura vita",
    "exana ina",
    "exana mas mort",
    "exana pox",
    r#"exani hur "x"#,
    "exani tera",
    "exeta res",
    "exeta vis",
    "exevo con",
    "exevo con flam",
    "exevo con mort",
    "exevo con pox",
    "exevo con vis",
    "exevo flam hur",
    "exevo gran mas pox",
    "exevo gran mas vis",
    "exevo gran vis lux",
    "exevo grav vita",
    "exevo mort hur",
    "exevo pan",
    "exevo vis lux",
    r#"exiva "x"#,
    "exori",
    "exori flam",
    "exori mort",
    "exori vis",
    "exura",
    "exura gran",
    "exura gran mas res",
    r#"exura sio "x"#,
    "exura vita",
    "utamo vita",
    "utana vid",
    "utani gran hur",
    "utani hur",
    "utevo gran lux",
    "utevo lux",
    r#"utevo res "x"#,
    r#"utevo res ina "x"#,
    "utevo vis lux",
];

/// The spell of [`SPELLS`] that `said` casts, whatever name or direction it ends in.
fn spell_said(said: &str) -> Option<&'static str> {
    SPELLS
        .iter()
        .copied()
        .filter(|spell| match spell.strip_suffix("\"x") {
            Some(words) => said.starts_with(words),
            None => said == *spell,
        })
        .max_by_key(|spell| spell.len())
}

/// Objects that shine when worn, each in its own colour: a lit torch, frozen starlight, a
/// fire sword, a wand of vortex and an orb.
const LIGHTS: &[&str] = &["2921", "3249", "3280", "3074", "3060"];
const HANDS_AND_AMMO: &[&str] = &["right", "left", "ammo"];
const LIGHT_SPELLS: &[&str] = &["utevo lux", "utevo gran lux", "utevo vis lux"];

/// Monsters a strong player kills in a hit or two, so their home soon makes new ones.
const WEAK_RACES: &[&str] = &["rat", "rabbit", "deer", "chicken", "snake", "wolf", "troll"];

/// Where a case's monster home lies. It makes no monster while a player is within 8 squares
/// east or west and 6 north or south of it (`ProcessMonsterhomes`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum HomeSite {
    /// By the players, the first of which kills its monsters.
    Near,
    /// Mostly out of the players' way: its monsters come after them, stray and vanish.
    Far,
}

/// Writes one case's lines.
struct Gen {
    rng: Rng,
    players: Vec<String>,
    monsters: Vec<String>,
    /// Where creatures start.
    taken: BTreeSet<(i32, i32)>,
    beats: i32,
}

impl Gen {
    fn new(case: u64) -> Self {
        Self {
            rng: Rng(case),
            players: Vec::new(),
            monsters: Vec::new(),
            taken: BTreeSet::new(),
            beats: 100,
        }
    }

    fn near(&mut self, r: i32) -> (i32, i32) {
        (self.rng.range(-r, r), self.rng.range(-r, r))
    }

    /// A creature other than `player`: a client cannot attack, follow or shoot itself.
    fn other(&mut self, player: &str) -> Option<String> {
        let all: Vec<&String> = self
            .players
            .iter()
            .chain(&self.monsters)
            .filter(|l| *l != player)
            .collect();
        (!all.is_empty()).then(|| all[self.rng.index(all.len())].clone())
    }

    /// A random scenario from scratch. The first four lines are never shrunk away.
    fn fresh(&mut self, case: u64) -> Vec<String> {
        let site = self.rng.chance(25).then(|| {
            if self.rng.chance(40) {
                HomeSite::Near
            } else {
                HomeSite::Far
            }
        });
        self.beats = match site {
            Some(_) => self.rng.range(150, 500),
            None => self.rng.range(60, 300),
        };
        let mut out = header(case, self.beats, &mut self.rng);
        if site.is_some() {
            // Room for a home the players do not block.
            out[3] = "arena 14".to_string();
        }
        if self.rng.chance(20) {
            out.push(format!("world {}", self.rng.pick(&["nonpvp", "enforced"])));
        }
        out.push("wire".to_string());
        let taken = &mut BTreeSet::new();
        for i in 1..=self.rng.range(1, 3) {
            let label = format!("p{i}");
            let Some((dx, dy)) = self.free(taken, 3) else {
                continue;
            };
            out.push(format!("player {label} {dx} {dy}"));
            if i == 1 && site == Some(HomeSite::Near) {
                out.push(format!("vocation {label} knight"));
                out.push(format!("level {label} 60"));
                out.push(format!("skill {label} sword 80"));
                out.push(format!("equip {label} right 3264"));
            } else {
                self.player_setup(&label, &mut out);
            }
            self.players.push(label);
        }
        if let Some(site) = site {
            self.home(site, taken, &mut out);
        }
        for i in 1..=self.rng.range(0, 5) {
            let Some((dx, dy)) = self.free(taken, 6) else {
                continue;
            };
            let race = self.rng.pick(RACES);
            out.push(format!("monster m{i} {race} {dx} {dy}"));
            self.monsters.push(format!("m{i}"));
        }
        for _ in 0..self.rng.range(0, 14) {
            if let Some((dx, dy)) = self.free(taken, 6) {
                out.push(match self.rng.range(0, 9) {
                    0..=2 => format!("hole {dx} {dy}"),
                    3..=4 => format!("item {} {dx} {dy}", self.rng.pick(BLOCKERS)),
                    5..=6 => format!("item {} {dx} {dy}", self.rng.pick(FIELDS)),
                    7 => format!("item {} {dx} {dy}", self.rng.pick(LIGHTS)),
                    _ => format!("item {} {dx} {dy}", self.rng.pick(LOOSE)),
                });
                if self.rng.chance(50) {
                    out.push(format!("watch {dx} {dy}"));
                }
            }
        }
        for _ in 0..self.rng.range(2, 24) {
            let line = self.command(&out);
            out.push(line);
        }
        self.teach(0, &mut out);
        out
    }

    fn free(&mut self, taken: &mut BTreeSet<(i32, i32)>, r: i32) -> Option<(i32, i32)> {
        (0..20).map(|_| self.near(r)).find(|&at| taken.insert(at))
    }

    /// A monster home with its first monsters, all of one race and side by side. It starts
    /// full, as `LoadMonsterhomes` leaves one: the Rust side of the lab refills the places
    /// of the first monsters only. It never has a 1-second timer: there the original can
    /// draw 0 and stop for good.
    fn home(&mut self, site: HomeSite, taken: &mut BTreeSet<(i32, i32)>, out: &mut Vec<String>) {
        let at = match site {
            HomeSite::Near => self.free(taken, 4),
            HomeSite::Far => {
                let away = self.rng.range(9, 12) * if self.rng.chance(50) { 1 } else { -1 };
                let aside = self.rng.range(-4, 4);
                let at = if self.rng.chance(50) {
                    (away, aside)
                } else {
                    (aside, away)
                };
                taken.insert(at).then_some(at)
            }
        };
        let Some((x, y)) = at else {
            return;
        };
        let race = match site {
            HomeSite::Near => self.rng.pick(WEAK_RACES),
            HomeSite::Far => self.rng.pick(RACES),
        };
        let mut places = vec![(x, y)];
        for _ in 0..self.rng.range(0, 2) {
            let at = (x + self.rng.range(-1, 1), y + self.rng.range(-1, 1));
            if taken.insert(at) {
                places.push(at);
            }
        }
        let regen = self.rng.range(2, 8);
        out.push(format!("home h1 {regen} {}", places.len()));
        for (i, (x, y)) in places.into_iter().enumerate() {
            let label = format!("h{}", i + 1);
            out.push(format!("monster {label} {race} {x} {y} h1"));
            self.monsters.push(label);
        }
        if site == HomeSite::Near {
            let monster = self.monsters[self.rng.index(self.monsters.len())].clone();
            out.push(format!("at {} p1 attack {monster}", self.rng.range(2, 20)));
        }
    }

    /// Lights in the free hands and the ammo slot of a player who knows the light spells, and
    /// one cast. The colours of them all are mixed (`GetCreatureLight`).
    fn lights(&mut self, label: &str, out: &mut Vec<String>) {
        let worn = carried_objects(out, label);
        for slot in ["right", "left", "ammo"] {
            if worn.iter().all(|(_, s)| s != slot) && self.rng.chance(75) {
                out.push(format!("equip {label} {slot} {}", self.rng.pick(LIGHTS)));
            }
        }
        for spell in LIGHT_SPELLS {
            out.push(format!("learn {label} {spell}"));
        }
        let beat = self.rng.range(2, self.beats / 2);
        let spell = self.rng.pick(LIGHT_SPELLS);
        out.push(format!("at {beat} {label} say {spell}"));
    }

    fn player_setup(&mut self, label: &str, out: &mut Vec<String>) {
        let lit = self.rng.chance(25);
        if !lit && self.rng.chance(20) {
            return;
        }
        let vocation = self.rng.pick(&["knight", "paladin", "sorcerer", "druid"]);
        out.push(format!("vocation {label} {vocation}"));
        out.push(format!("level {label} {}", self.rng.range(1, 100)));
        let hp = self.rng.range(50, 1500);
        out.push(format!("hp {label} {} {hp}", self.rng.range(20, hp)));
        let mana = self.rng.range(50, 2000);
        out.push(format!("mana {label} {} {mana}", self.rng.range(0, mana)));
        // A skill far beyond the vocation overflows `GetExpForLevel` in 7.72.
        let (magic, melee, distance) = match vocation {
            "knight" => (6, 80, 20),
            "paladin" => (15, 30, 80),
            _ => (60, 20, 20),
        };
        out.push(format!("skill {label} magic {}", self.rng.range(0, magic)));
        if self.rng.chance(60) {
            out.push(format!("premium {label}"));
        }
        for (skill, max) in [
            ("sword", melee),
            ("distance", distance),
            ("shielding", melee),
        ] {
            if self.rng.chance(40) {
                out.push(format!("skill {label} {skill} {}", self.rng.range(10, max)));
            }
        }
        if self.rng.chance(40) {
            out.push(format!("equip {label} bag 2854"));
        }
        for slot in ["right", "left"] {
            match self.rng.range(0, 9) {
                0..=3 => out.push(format!(
                    "equip {label} {slot} {} {}",
                    self.rng.pick(RUNES),
                    self.rng.range(1, 5)
                )),
                4..=6 => out.push(format!("equip {label} {slot} {}", self.rng.pick(WEAPONS))),
                7 => out.push(format!(
                    "equip {label} {slot} 3031 {}",
                    self.rng.range(1, 100)
                )),
                _ => {}
            }
        }
        if lit {
            self.lights(label, out);
        }
        clear_other_hand(label, out);
    }

    /// The words of a random spell, with something to add where it takes a name.
    fn spell(&mut self) -> String {
        let spell = self.rng.pick(SPELLS);
        let Some(words) = spell.strip_suffix("\"x") else {
            return spell.to_string();
        };
        match words.trim_end() {
            "exani hur" => format!("{words}{}", self.rng.pick(&["up", "down"])),
            "utevo res" | "utevo res ina" => format!("{words}\"{}", self.rng.pick(RACES)),
            _ => {
                let player = self.rng.index(self.players.len());
                format!("{words}\"Parity {}", self.players[player])
            }
        }
    }

    /// Lets the players know most of the spells that the `at` lines after the first `from`
    /// lines of `out` say. An unknown spell only gets "You must learn this spell first".
    fn teach(&mut self, from: usize, out: &mut Vec<String>) {
        let mut said: Vec<String> = out[from..]
            .iter()
            .filter_map(|line| {
                let (_, rest) = line.strip_prefix("at ")?.split_once(' ')?;
                let (player, words) = rest.split_once(" say ")?;
                Some(format!("learn {player} {}", spell_said(words)?))
            })
            .collect();
        said.sort_unstable();
        said.dedup();
        for learn in said {
            if !out.contains(&learn) && self.rng.chance(85) {
                out.push(learn);
            }
        }
    }

    /// One `at` line. Half of the object commands name something the scenario laid.
    fn command(&mut self, lines: &[String]) -> String {
        let beat = self.rng.range(1, (self.beats - 5).max(1));
        let p = self.players[self.rng.index(self.players.len())].clone();
        let mut laid = laid_objects(lines);
        // A client can only click what its screen shows (15 by 11 squares).
        if let Some((px, py)) = start_of(lines, &p) {
            laid.retain(|(_, x, y)| px.abs_diff(*x) <= 7 && py.abs_diff(*y) <= 5);
        }
        let carried = carried_objects(lines, &p);
        let (tx, ty) = self.near(5);
        let other = self.other(&p);
        let action = match self.rng.range(0, 99) {
            0..=14 => format!("go {}", self.rng.pick(DIRS)),
            15..=26 => {
                let steps: Vec<&str> = (0..self.rng.range(1, 10))
                    .map(|_| self.rng.pick(DIRS))
                    .collect();
                format!("path {}", steps.join(" "))
            }
            27..=29 => format!("turn {}", self.rng.pick(&["n", "e", "s", "w"])),
            30..=32 => "stop".to_string(),
            33..=34 => "cancel".to_string(),
            35..=47 if other.is_some() => format!("attack {}", other.unwrap_or_default()),
            48..=50 if other.is_some() => format!("follow {}", other.unwrap_or_default()),
            51..=54 => format!(
                "tactics {} {} {}",
                self.rng.range(1, 3),
                self.rng.range(0, 1),
                self.rng.range(0, 1)
            ),
            55..=66 => format!("say {}", self.spell()),
            67..=80 if !laid.is_empty() => {
                let (item, x, y) = laid[self.rng.index(laid.len())].clone();
                match self.rng.range(0, 5) {
                    0 => format!("use {item} {x} {y}"),
                    1 => format!("look {item} {x} {y} 1"),
                    2 => format!("take {item} {x} {y} {}", self.rng.pick(HANDS_AND_AMMO)),
                    _ => format!("move {item} {x} {y} {tx} {ty}"),
                }
            }
            81..=92 if !carried.is_empty() => {
                let (item, slot) = carried[self.rng.index(carried.len())].clone();
                match self.rng.range(0, 5) {
                    5 => format!("shift {item} {slot} {}", self.rng.pick(HANDS_AND_AMMO)),
                    0 => format!("drop {item} {slot} {tx} {ty}"),
                    1 => format!("usewith {item} {slot} 102 {tx} {ty}"),
                    _ => format!("useon {item} {slot} {}", other.unwrap_or_else(|| p.clone())),
                }
            }
            // The original counts round 0 as lag, which lifts the logout block.
            93 if beat > 40 => "logout".to_string(),
            _ => {
                // Drag a creature from where it started.
                let (x, y) = self.near(3);
                format!(
                    "move 99 {x} {y} {} {}",
                    x + self.rng.range(-1, 1),
                    y + self.rng.range(-1, 1)
                )
            }
        };
        format!("at {beat} {p} {action}")
    }

    /// A committed scenario with a new seed and a few edited commands.
    fn mutate(&mut self, base: &[String]) -> Vec<String> {
        let mut out = base.to_vec();
        for line in &mut out {
            if line.starts_with("seed ") && self.rng.chance(70) {
                *line = format!("seed {}", self.rng.range(1, 1_000_000));
            }
            if let Some(beats) = line.strip_prefix("beats ") {
                self.beats = beats.trim().parse().unwrap_or(100);
            }
            let mut words = line.split_whitespace();
            match (words.next(), words.next()) {
                (Some("player"), Some(l)) => self.players.push(l.to_string()),
                (Some("monster"), Some(l)) => self.monsters.push(l.to_string()),
                _ => {}
            }
            self.taken.extend(creature_start(line));
        }
        let spawns = !base.iter().any(|l| bars_new_monsters(l));
        if self.players.is_empty() {
            return out;
        }
        let at_origin = base.iter().any(|l| l.starts_with("origin "));
        for _ in 0..self.rng.range(1, 6) {
            let commands: Vec<usize> = (0..out.len())
                .filter(|&i| out[i].starts_with("at ") && !(at_origin && changes_map(&out[i])))
                .collect();
            match self.rng.range(0, 9) {
                // Another beat for a command.
                0..=2 if !commands.is_empty() => {
                    let i = commands[self.rng.index(commands.len())];
                    let words: Vec<&str> = out[i].split_whitespace().collect();
                    let beat: i32 = words[1].parse().unwrap_or(1);
                    let beat = (beat + self.rng.range(-12, 12)).clamp(1, self.beats.max(1));
                    out[i] = format!("at {beat} {}", words[2..].join(" "));
                }
                // The same command again, soon after.
                3 if !commands.is_empty() => {
                    let i = commands[self.rng.index(commands.len())];
                    let words: Vec<&str> = out[i].split_whitespace().collect();
                    let beat: i32 = words[1].parse().unwrap_or(1);
                    let beat = (beat + self.rng.range(0, 25)).min(self.beats.max(1));
                    let again = format!("at {beat} {}", words[2..].join(" "));
                    out.push(again);
                }
                4 if commands.len() > 1 => {
                    out.remove(commands[self.rng.index(commands.len())]);
                }
                5 if spawns && self.monsters.len() < 6 => {
                    let label = format!("f{}", self.monsters.len() + 1);
                    let mut taken = std::mem::take(&mut self.taken);
                    let at = self.free(&mut taken, 4);
                    self.taken = taken;
                    if let Some((dx, dy)) = at {
                        let race = self.rng.pick(RACES);
                        out.push(format!("monster {label} {race} {dx} {dy}"));
                        self.monsters.push(label);
                    }
                }
                _ => {
                    let line = self.command(&out);
                    out.push(line);
                }
            }
        }
        let old = base.len().min(out.len());
        self.teach(old, &mut out);
        out
    }
}

fn header(case: u64, beats: i32, rng: &mut Rng) -> Vec<String> {
    vec![
        format!("name fuzz_{case}"),
        format!("seed {}", rng.range(1, 1_000_000)),
        format!("beats {beats}"),
        "arena 7".to_string(),
    ]
}

/// `item` lines on the arena: type, dx, dy.
fn laid_objects(lines: &[String]) -> Vec<(String, i32, i32)> {
    lines
        .iter()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            match w.as_slice() {
                ["item", item, x, y, ..] => {
                    Some(((*item).to_string(), x.parse().ok()?, y.parse().ok()?))
                }
                _ => None,
            }
        })
        .collect()
}

/// Takes away what `player` holds beside a two-handed weapon.
fn clear_other_hand(player: &str, lines: &mut Vec<String>) {
    for (hand, other) in [("right", "left"), ("left", "right")] {
        let two_handed = |l: &String| {
            TWO_HANDED
                .iter()
                .any(|item| *l == format!("equip {player} {hand} {item}"))
        };
        if lines.iter().any(two_handed) {
            let beside = format!("equip {player} {other} ");
            lines.retain(|l| !l.starts_with(&beside));
        }
    }
}

/// Where a player starts.
fn start_of(lines: &[String], player: &str) -> Option<(i32, i32)> {
    lines.iter().find_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w.as_slice() {
            ["player", p, x, y, ..] if *p == player => Some((x.parse().ok()?, y.parse().ok()?)),
            _ => None,
        }
    })
}

/// Where the creature of a `player`, `monster` or `npc` line starts.
fn creature_start(line: &str) -> Option<(i32, i32)> {
    let w: Vec<&str> = line.split_whitespace().collect();
    match w.as_slice() {
        ["player", _, x, y, ..] | ["monster" | "npc", _, _, x, y, ..] => {
            Some((x.parse().ok()?, y.parse().ok()?))
        }
        _ => None,
    }
}

/// A map where the game would not spawn a monster. At an `origin` the decompile keeps the
/// real map's protection zones and houses, which the arena of the Rust side does not have.
fn bars_new_monsters(line: &str) -> bool {
    ["origin ", "pz ", "house "]
        .iter()
        .any(|h| line.starts_with(h))
}

/// `equip` lines of one player: type, slot.
fn carried_objects(lines: &[String], player: &str) -> Vec<(String, String)> {
    lines
        .iter()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            match w.as_slice() {
                ["equip", p, slot, item, ..] if *p == player => {
                    Some(((*item).to_string(), (*slot).to_string()))
                }
                _ => None,
            }
        })
        .collect()
}

/// Case `case`: from scratch, or from one of `corpus`.
pub fn case_lines(case: u64, corpus: &[Vec<String>]) -> Vec<String> {
    let mut generator = Gen::new(case);
    if corpus.is_empty() || generator.rng.chance(50) {
        generator.fresh(case)
    } else {
        let base = generator.rng.index(corpus.len());
        generator.mutate(&corpus[base])
    }
}

/// Whether a shrink of a case may drop `line`. At an `origin` every setup line belongs to
/// a rule of the real map (a teleporter, its landing pad, the hole under the player), so
/// only what creatures do goes.
fn may_drop(line: &str, at_origin: bool) -> bool {
    if at_origin {
        line.starts_with("at ") && !changes_map(line)
    } else {
        !is_kept(line)
    }
}

/// `at <beat> world ...`: the lab itself lays or clears objects.
fn changes_map(line: &str) -> bool {
    line.split(' ').nth(2) == Some("world")
}

/// Lines a shrink keeps: the header, and the map, rights and vocation setup, without which
/// the two sides differ for reasons of the lab (a player placed elsewhere, a missing floor,
/// a skill out of the vocation's reach).
fn is_kept(line: &str) -> bool {
    // A home keeps its first monsters: with fewer than its maximum the two sides differ.
    let home_monster = line.starts_with("monster ") && line.split_whitespace().count() == 6;
    home_monster
        || [
            "name ",
            "seed ",
            "beats ",
            "arena ",
            "origin ",
            "floor ",
            "itemz ",
            "on ",
            "pad ",
            "teledest ",
            "group ",
            "right ",
            "account ",
            "vocation ",
            "wire",
        ]
        .iter()
        .any(|h| line.starts_with(h))
}

fn text_of(lines: &[String]) -> String {
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// Drop lines, in halves first and one by one last, while the first difference stays the
/// same. Then cut the beats after it.
fn shrink(
    content: &Content,
    oracle: &mut Oracle,
    lines: Vec<String>,
    difference: &Difference,
) -> Result<Vec<String>> {
    let mut lines = lines;
    let at_origin = lines.iter().any(|l| l.starts_with("origin "));
    let mut budget = 400;
    let mut size = lines.len().div_ceil(2);
    while size > 0 && budget > 0 {
        let mut at = 0;
        let mut removed = false;
        while at < lines.len() && budget > 0 {
            let end = (at + size).min(lines.len());
            let kept: Vec<String> = lines
                .iter()
                .enumerate()
                .filter(|(i, l)| !(at..end).contains(i) || !may_drop(l, at_origin))
                .map(|(_, l)| l.clone())
                .collect();
            budget -= 1;
            if kept.len() < lines.len()
                && versus(content, oracle, &text_of(&kept))?
                    .difference()
                    .as_ref()
                    == Some(difference)
            {
                lines = kept;
                removed = true;
            } else {
                at = end;
            }
        }
        if size > 1 || !removed {
            size /= 2;
        }
    }
    if let Verdict::Differs(report) = versus(content, oracle, &text_of(&lines))?
        && let Some(beat) = report.first_divergent_beat()
    {
        let mut cut = lines.clone();
        for line in &mut cut {
            if line.starts_with("beats ") {
                *line = format!("beats {}", beat.max(1) + 2);
            }
        }
        if versus(content, oracle, &text_of(&cut))?
            .difference()
            .as_ref()
            == Some(difference)
        {
            lines = cut;
        }
    }
    Ok(lines)
}

/// Groups findings: the stream and the kinds of lines the smallest case still needs.
fn signature(kind: &str, lines: &[String]) -> String {
    let verbs: BTreeSet<String> = lines
        .iter()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            match w.as_slice() {
                ["at", _, _, "send", "u8:0x78", from, _, _, to, ..] => {
                    let place = |token: &str| token.split(':').next().unwrap_or("").to_string();
                    let to = if from == to {
                        "itself".to_string()
                    } else {
                        place(to)
                    };
                    Some(format!("throw_{}_{to}", place(from)))
                }
                ["at", _, _, verb, ..] => Some((*verb).to_string()),
                [first, ..] if matches!(*first, "monster" | "npc" | "hole" | "floor" | "home") => {
                    Some((*first).to_string())
                }
                _ => None,
            }
        })
        .collect();
    let verbs: Vec<String> = verbs.into_iter().collect();
    format!("{kind}-{}", verbs.join("-"))
}

/// Committed scenarios that match on both sides, as lines without comments.
fn corpus(dir: &Path) -> Result<Vec<Vec<String>>> {
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(dir.join("scenarios"))? {
        let path = entry?.path();
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let report = std::fs::read_to_string(dir.join("expected").join(format!("{name}.txt")));
        if !report.is_ok_and(|r| !r.contains("diverges")) {
            continue;
        }
        // These start the player on a depot switch that is lit already, which the game never
        // does: leaving it saves a depot that was not loaded, and coming back finds it empty.
        if name.starts_with("depot_sep_") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let lines: Vec<String> = text
            .lines()
            .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        // Half of the corpus is one-line `mu_*` rules; keep one in ten of them.
        if !name.starts_with("mu_") || found.len() % 10 == 0 {
            found.insert(name.into_owned(), lines);
        } else {
            found.insert(format!("~{name}"), Vec::new());
        }
    }
    Ok(found.into_values().filter(|l| !l.is_empty()).collect())
}

pub struct Options {
    /// Only object moves (`fuzz/throws.rs`), not the mixed cases.
    pub throws: bool,
    pub game: PathBuf,
    pub runtime: PathBuf,
    pub out: PathBuf,
    pub first: u64,
    pub time: Duration,
    pub jobs: usize,
}

/// Findings kept per signature; more of the same say nothing new.
const PER_SIGNATURE: usize = 3;

pub fn run(content: &Content, crate_dir: &Path, options: &Options) -> Result<()> {
    std::fs::create_dir_all(&options.out)?;
    let corpus = corpus(crate_dir)?;
    let next = AtomicU64::new(options.first);
    let refused = AtomicU64::new(0);
    let differ = AtomicU64::new(0);
    let seen: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());
    let start = Instant::now();
    let worker = |job: usize| -> Result<()> {
        let dir = options.out.join(format!("tmp-{job}"));
        let mut oracle = Oracle::start(&options.game, &options.runtime, &dir)?;
        while start.elapsed() < options.time {
            let case = next.fetch_add(1, Ordering::Relaxed);
            let lines = if options.throws {
                Gen::new(case).throws(case)
            } else {
                case_lines(case, &corpus)
            };
            let verdict = versus(content, &mut oracle, &text_of(&lines))?;
            if matches!(verdict, Verdict::Refused(_)) {
                refused.fetch_add(1, Ordering::Relaxed);
            }
            let Some(difference) = verdict.difference() else {
                continue;
            };
            differ.fetch_add(1, Ordering::Relaxed);
            let small = shrink(content, &mut oracle, lines, &difference)?;
            let signature = signature(difference.name(), &small);
            {
                let mut seen = seen
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let count = seen.entry(signature.clone()).or_default();
                *count += 1;
                if *count > PER_SIGNATURE {
                    continue;
                }
            }
            let report = versus(content, &mut oracle, &text_of(&small))?.render();
            let stem = options.out.join(format!("{signature}-{case}"));
            std::fs::write(stem.with_extension("scenario"), text_of(&small))?;
            std::fs::write(stem.with_extension("txt"), &report)?;
            println!("case {case}: {signature}");
        }
        drop(oracle);
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    };
    std::thread::scope(|scope| -> Result<()> {
        let workers: Vec<_> = (0..options.jobs)
            .map(|job| {
                let worker = &worker;
                scope.spawn(move || worker(job))
            })
            .collect();
        for w in workers {
            match w.join() {
                Ok(result) => result?,
                Err(_) => bail!("a fuzz worker panicked"),
            }
        }
        Ok(())
    })?;
    let last = next.load(Ordering::Relaxed);
    println!(
        "{} cases ({}..{last}), {} refused, {} differ",
        last - options.first,
        options.first,
        refused.load(Ordering::Relaxed),
        differ.load(Ordering::Relaxed),
    );
    for (signature, count) in seen
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
    {
        println!("{count:6} {signature}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_case_depends_only_on_its_number_and_parses() {
        let corpus = corpus(&crate::crate_dir()).unwrap();
        assert!(corpus.len() > 500);
        for case in 0..500 {
            let lines = case_lines(case, &corpus);
            assert_eq!(lines, case_lines(case, &corpus));
            Scenario::parse(&text_of(&lines))
                .unwrap_or_else(|e| panic!("case {case}: {e:#}\n{}", lines.join("\n")));
        }
    }

    #[test]
    fn a_throw_case_parses_and_moves_between_all_kinds_of_places() {
        let mut ways = BTreeSet::new();
        for case in 0..500 {
            let lines = Gen::new(case).throws(case);
            assert_eq!(lines, Gen::new(case).throws(case));
            Scenario::parse(&text_of(&lines))
                .unwrap_or_else(|e| panic!("case {case}: {e:#}\n{}", lines.join("\n")));
            for line in &lines {
                ways.insert(signature("wire", std::slice::from_ref(line)));
            }
        }
        let throws: Vec<&String> = ways.iter().filter(|w| w.contains("throw")).collect();
        assert_eq!(throws.len(), 12, "{throws:?}");
    }

    #[test]
    fn a_mutated_case_adds_monsters_only_where_the_game_would() {
        let corpus = corpus(&crate::crate_dir()).unwrap();
        for case in 0..3000 {
            let lines = case_lines(case, &corpus);
            let added: Vec<&String> = lines
                .iter()
                .filter(|l| l.starts_with("monster f"))
                .collect();
            if added.is_empty() {
                continue;
            }
            assert!(
                !lines.iter().any(|l| bars_new_monsters(l)),
                "case {case}:\n{}",
                lines.join("\n")
            );
            for line in added {
                let at = creature_start(line);
                let there = lines.iter().filter(|l| creature_start(l) == at).count();
                assert_eq!(there, 1, "case {case}: {line}");
            }
        }
    }

    /// Homes whose monsters can come back: never of 1 second (the original may stop for
    /// good there), some with every player too far off to block the spawn, some with a
    /// player next to it.
    #[test]
    fn fresh_cases_have_homes_near_and_far() {
        let (mut near, mut far) = (0, 0);
        for case in 0..2000 {
            let lines = case_lines(case, &[]);
            let words: Vec<Vec<&str>> = lines
                .iter()
                .map(|l| l.split_whitespace().collect())
                .collect();
            for home in words.iter().filter(|w| w[0] == "home") {
                assert!(home[2].parse::<i32>().unwrap() >= 2, "case {case}");
                let members = words.iter().filter(|w| w.get(5) == Some(&home[1])).count();
                assert_eq!(home[3], members.to_string(), "case {case}: not full");
                let member = words
                    .iter()
                    .find(|w| w[0] == "monster" && w.get(5) == Some(&home[1]));
                let member = member.unwrap_or_else(|| panic!("case {case}: an empty home"));
                let (x, y) = creature_start(&member.join(" ")).unwrap();
                let blocked = lines
                    .iter()
                    .filter(|l| l.starts_with("player "))
                    .filter_map(|l| creature_start(l))
                    .any(|(px, py)| px.abs_diff(x) < 9 && py.abs_diff(y) < 7);
                *(if blocked { &mut near } else { &mut far }) += 1;
            }
        }
        assert!(near > 100 && far > 100, "near {near}, far {far}");
    }

    /// Most casts are of a spell the player knows, and every spell comes up.
    #[test]
    fn fresh_cases_cast_every_spell_and_know_most() {
        let (mut known, mut unknown) = (BTreeSet::new(), 0);
        let mut casts = 0;
        for case in 0..6000 {
            let lines = case_lines(case, &[]);
            for line in &lines {
                let Some((head, words)) = line.split_once(" say ") else {
                    continue;
                };
                let spell = spell_said(words).unwrap_or_else(|| panic!("case {case}: {words}"));
                let player = head.split(' ').nth(2).unwrap();
                casts += 1;
                if lines.contains(&format!("learn {player} {spell}")) {
                    known.insert(spell);
                } else {
                    unknown += 1;
                }
            }
        }
        assert_eq!(known.len(), SPELLS.len());
        assert!(unknown > 0 && unknown * 4 < casts, "{unknown} of {casts}");
    }

    /// 7.72 never lets a two-handed weapon share the hands with another object.
    #[test]
    fn fresh_cases_hold_nothing_beside_a_two_handed_weapon() {
        let mut held = 0;
        for case in 0..2000 {
            let lines = case_lines(case, &[]);
            for line in &lines {
                let words: Vec<&str> = line.split_whitespace().collect();
                let ["equip", player, hand @ ("right" | "left"), item, ..] = words.as_slice()
                else {
                    continue;
                };
                if !TWO_HANDED.contains(item) {
                    continue;
                }
                held += 1;
                let other = if *hand == "right" { "left" } else { "right" };
                let beside = format!("equip {player} {other} ");
                assert!(!lines.iter().any(|l| l.starts_with(&beside)), "case {case}");
            }
        }
        assert!(held > 50, "{held}");
    }

    /// The counter under a lever is part of the real map: no change of a case moves it.
    #[test]
    fn a_changed_case_keeps_the_map_commands_at_an_origin() {
        let base: Vec<String> = [
            "beats 60",
            "origin 33118 32761 14",
            "player p1 1 0",
            "at 2 p1 go w",
            "at 20 world clear -1 0",
            "at 21 world item 2321 -1 0",
        ]
        .map(String::from)
        .to_vec();
        let map = |lines: &[String]| -> Vec<String> {
            let of_map = lines.iter().filter(|l| l.contains(" world "));
            of_map.cloned().collect()
        };
        let corpus = [base.clone()];
        let cases = (0..1000).map(|case| case_lines(case, &corpus));
        let mut changed = cases.filter(|l| l.contains(&base[1])).peekable();
        assert!(changed.peek().is_some());
        assert!(changed.all(|l| map(&l) == map(&base)));
    }

    #[test]
    fn fresh_cases_mix_coloured_lights_and_the_light_spell() {
        let mut both = 0;
        for case in 0..2000 {
            let lines = case_lines(case, &[]);
            let lights = lines
                .iter()
                .filter(|l| l.starts_with("equip "))
                .filter(|l| {
                    LIGHTS
                        .iter()
                        .any(|i| l.split_whitespace().nth(3) == Some(i))
                })
                .count();
            let casts = lines
                .iter()
                .any(|l| l.starts_with("at ") && LIGHT_SPELLS.iter().any(|w| l.ends_with(w)));
            let learnt = lines.iter().any(|l| l.starts_with("learn "));
            both += usize::from(lights >= 2 && casts && learnt);
        }
        assert!(both > 50, "{both}");
    }

    #[test]
    fn a_shrink_drops_only_commands_at_an_origin() {
        assert!(!may_drop("hole 0 0", true));
        assert!(!may_drop("item 1949 0 0", true));
        assert!(may_drop("at 2 p1 go w", true));
        assert!(!may_drop("at 20 world clear -1 0", true));
        assert!(may_drop("at 20 world clear -1 0", false));
        assert!(may_drop("item 1949 0 0", false));
        assert!(may_drop("monster m1 rat 0 0", false));
        assert!(!may_drop("monster h1 rat 0 0 h1", false));
        assert!(!may_drop("teledest 0 0 33158 32771 15", false));
    }

    #[test]
    fn a_difference_has_no_numbers_but_tells_the_setup_apart() {
        let report = |beat, line: &str| Report {
            scenario: "t".to_string(),
            streams: vec![(
                trace::Stream::Heap,
                StreamResult::Diverged {
                    index: 0,
                    beat,
                    decompile: Some(line.to_string()),
                    rust: None,
                    decompile_lines: 1,
                    rust_lines: 0,
                },
            )],
        };
        let a = first_difference(&report(3, r#"{"b":3,"k":"ins","t":51,"c":"p1"}"#));
        let b = first_difference(&report(9, r#"{"b":9,"k":"ins","t":77,"c":"p2"}"#));
        let monster = first_difference(&report(9, r#"{"b":9,"k":"ins","t":77,"c":"m2"}"#));
        let setup = first_difference(&report(0, r#"{"b":0,"k":"ins","t":51,"c":"p1"}"#));
        assert_eq!(a, b);
        assert_ne!(a, monster);
        assert_ne!(a, setup);
    }
}
