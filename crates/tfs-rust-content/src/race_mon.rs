//! Reader for the 7.72 monster race files (`runtime/mon/*.mon`).
//!
//! Domain: `crmain.cc` `LoadRace` / `ReadOutfit`. The server does not load these files: the
//! data pack (`data/monster/*.lua`) holds the races. This reader lets tests and tools check
//! the data pack against the original race files when `reference/` is present.

use std::path::Path;

use tfs_rust_common::error::{Result, TfsRustError};

/// `TOutfit`: `(OutfitID, Colors)` or `(0, ObjectType)` (`crmain.cc` `ReadOutfit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RaceOutfit {
    pub id: i32,
    /// Head, body, legs, feet. All 0 when `id == 0`.
    pub colors: [i32; 4],
    /// Item type shown when `id == 0`.
    pub object_type: i32,
}

/// One `Skills` row: `(Name, Actual, Minimum, Maximum, NextLevel, FactorPercent, AddLevel)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaceSkill {
    /// Lowercase skill name (`hitpoints`, `gostrength`, `fistfighting`, …).
    pub name: String,
    pub actual: i32,
    pub minimum: i32,
    pub maximum: i32,
    pub next_level: i32,
    pub factor_percent: i32,
    pub add_level: i32,
}

/// One `Inventory` row: `(Type, Maximum, Probability)`; probability is per mille.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RaceItem {
    pub type_id: i32,
    pub maximum: i32,
    pub probability: i32,
}

/// One `Spells` row: `Shape (…) -> Impact (…) : Delay`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaceSpell {
    /// Lowercase shape name: `actor`, `victim`, `origin`, `destination`, `angle`.
    pub shape: String,
    pub shape_params: Vec<i32>,
    /// Lowercase impact name: `damage`, `field`, `healing`, `speed`, `drunken`,
    /// `strength`, `outfit`, `summon`.
    pub impact: String,
    /// Impact parameters. An `outfit` impact stores `OutfitID, ObjectType, Duration`
    /// (the colors are not part of `TSpellData`, `crmain.cc` `LoadRace`).
    pub impact_params: Vec<i32>,
    pub delay: i32,
}

/// One race file (`TRaceData`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RaceMon {
    pub race_number: i32,
    pub name: String,
    pub article: String,
    pub outfit: RaceOutfit,
    pub male_corpse: i32,
    pub female_corpse: i32,
    /// Lowercase: `blood`, `slime`, `bones`, `fire`, `energy`.
    pub blood: String,
    pub experience: i32,
    pub summon_cost: i32,
    pub flee_threshold: i32,
    pub attack: i32,
    pub defend: i32,
    pub armor: i32,
    pub poison: i32,
    pub lose_target: i32,
    pub strategy: [i32; 4],
    /// Lowercase flag names (`kickboxes`, `unpushable`, …).
    pub flags: Vec<String>,
    pub skills: Vec<RaceSkill>,
    pub talk: Vec<String>,
    pub inventory: Vec<RaceItem>,
    pub spells: Vec<RaceSpell>,
}

impl RaceMon {
    pub fn has_flag(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f.eq_ignore_ascii_case(flag))
    }

    pub fn skill(&self, name: &str) -> Option<&RaceSkill> {
        self.skills
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Num(i32),
    Sym(char),
    Arrow,
}

fn tokenize(src: &str, file: &str) -> Result<Vec<Tok>> {
    let err = |message: String| TfsRustError::Content {
        file: file.to_string(),
        message,
    };
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c.is_whitespace() {
            i += 1;
        } else if c == '"' {
            let mut s = String::new();
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                }
                s.push(chars[i]);
                i += 1;
            }
            if i >= chars.len() {
                return Err(err("unterminated string".into()));
            }
            i += 1;
            out.push(Tok::Str(s));
        } else if c == '-' && chars.get(i + 1) == Some(&'>') {
            out.push(Tok::Arrow);
            i += 2;
        } else if c.is_ascii_digit()
            || (c == '-'
                && chars.get(i + 1).is_some_and(char::is_ascii_digit)
                && matches!(out.last(), Some(Tok::Sym('(' | ',' | '='))))
        {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            let n = text
                .parse()
                .map_err(|_| err(format!("bad number {text}")))?;
            out.push(Tok::Num(n));
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(
                chars[start..i].iter().collect::<String>().to_lowercase(),
            ));
        } else {
            out.push(Tok::Sym(c));
            i += 1;
        }
    }
    Ok(out)
}

struct Reader<'a> {
    toks: Vec<Tok>,
    pos: usize,
    file: &'a str,
}

impl Reader<'_> {
    fn err(&self, message: &str) -> TfsRustError {
        TfsRustError::Content {
            file: self.file.to_string(),
            message: format!(
                "{message} at token {} ({:?})",
                self.pos,
                self.toks.get(self.pos)
            ),
        }
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn sym(&mut self, c: char) -> Result<()> {
        match self.next() {
            Some(Tok::Sym(s)) if s == c => Ok(()),
            _ => Err(self.err(&format!("expected '{c}'"))),
        }
    }

    fn arrow(&mut self) -> Result<()> {
        match self.next() {
            Some(Tok::Arrow) => Ok(()),
            _ => Err(self.err("expected '->'")),
        }
    }

    fn num(&mut self) -> Result<i32> {
        match self.next() {
            Some(Tok::Num(n)) => Ok(n),
            _ => Err(self.err("expected number")),
        }
    }

    fn ident(&mut self) -> Result<String> {
        match self.next() {
            Some(Tok::Ident(s)) => Ok(s),
            _ => Err(self.err("expected identifier")),
        }
    }

    fn string(&mut self) -> Result<String> {
        match self.next() {
            Some(Tok::Str(s)) => Ok(s),
            _ => Err(self.err("expected string")),
        }
    }

    /// `readSpecial` after a list item: `,` continues, `}` ends.
    fn list_continues(&mut self) -> Result<bool> {
        match self.next() {
            Some(Tok::Sym(',')) => Ok(true),
            Some(Tok::Sym('}')) => Ok(false),
            _ => Err(self.err("expected ',' or '}'")),
        }
    }

    /// `ReadOutfit` (`crmain.cc`): `(id, h-b-l-f)` or `(0, ObjectType)`.
    fn outfit(&mut self) -> Result<RaceOutfit> {
        self.sym('(')?;
        let id = self.num()?;
        self.sym(',')?;
        let mut outfit = RaceOutfit {
            id,
            ..RaceOutfit::default()
        };
        if id == 0 {
            outfit.object_type = self.num()?;
        } else {
            for (n, color) in outfit.colors.iter_mut().enumerate() {
                if n > 0 {
                    self.sym('-')?;
                }
                *color = self.num()?;
            }
        }
        self.sym(')')?;
        Ok(outfit)
    }

    fn params(&mut self, count: usize) -> Result<Vec<i32>> {
        self.sym('(')?;
        let mut out = Vec::with_capacity(count);
        for n in 0..count {
            if n > 0 {
                self.sym(',')?;
            }
            out.push(self.num()?);
        }
        self.sym(')')?;
        Ok(out)
    }

    fn spell(&mut self) -> Result<RaceSpell> {
        let shape = self.ident()?;
        let shape_count = match shape.as_str() {
            "actor" => 1,
            "victim" | "angle" => 3,
            "origin" => 2,
            "destination" => 4,
            _ => return Err(self.err("unknown spell shape")),
        };
        let shape_params = self.params(shape_count)?;
        self.arrow()?;
        let impact = self.ident()?;
        let impact_params = match impact.as_str() {
            "damage" | "speed" | "drunken" => self.params(3)?,
            "field" => self.params(1)?,
            "healing" | "summon" => self.params(2)?,
            "strength" => self.params(4)?,
            "outfit" => {
                self.sym('(')?;
                let outfit = self.outfit()?;
                self.sym(',')?;
                let duration = self.num()?;
                self.sym(')')?;
                vec![outfit.id, outfit.object_type, duration]
            }
            _ => return Err(self.err("unknown spell impact")),
        };
        self.sym(':')?;
        let delay = self.num()?;
        Ok(RaceSpell {
            shape,
            shape_params,
            impact,
            impact_params,
            delay,
        })
    }
}

/// Parse one race file's text.
pub fn parse_race_mon(src: &str, file: &str) -> Result<RaceMon> {
    let mut r = Reader {
        toks: tokenize(src, file)?,
        pos: 0,
        file,
    };
    let mut race = RaceMon::default();
    while r.peek().is_some() {
        let key = r.ident()?;
        r.sym('=')?;
        match key.as_str() {
            "racenumber" => race.race_number = r.num()?,
            "name" => race.name = r.string()?,
            "article" => race.article = r.string()?,
            "outfit" => race.outfit = r.outfit()?,
            "corpse" => {
                let n = r.num()?;
                race.male_corpse = n;
                race.female_corpse = n;
            }
            "corpses" => {
                race.male_corpse = r.num()?;
                r.sym(',')?;
                race.female_corpse = r.num()?;
            }
            "blood" => race.blood = r.ident()?,
            "experience" => race.experience = r.num()?,
            "summoncost" => race.summon_cost = r.num()?,
            "fleethreshold" => race.flee_threshold = r.num()?,
            "attack" => race.attack = r.num()?,
            "defend" => race.defend = r.num()?,
            "armor" => race.armor = r.num()?,
            "poison" => race.poison = r.num()?,
            "losetarget" => race.lose_target = r.num()?,
            "strategy" => {
                let p = r.params(4)?;
                race.strategy = [p[0], p[1], p[2], p[3]];
            }
            "flags" => {
                r.sym('{')?;
                loop {
                    race.flags.push(r.ident()?);
                    if !r.list_continues()? {
                        break;
                    }
                }
            }
            "skills" => {
                r.sym('{')?;
                loop {
                    r.sym('(')?;
                    let name = r.ident()?;
                    let mut v = [0i32; 6];
                    for x in &mut v {
                        r.sym(',')?;
                        *x = r.num()?;
                    }
                    r.sym(')')?;
                    race.skills.push(RaceSkill {
                        name,
                        actual: v[0],
                        minimum: v[1],
                        maximum: v[2],
                        next_level: v[3],
                        factor_percent: v[4],
                        add_level: v[5],
                    });
                    if !r.list_continues()? {
                        break;
                    }
                }
            }
            "talk" => {
                r.sym('{')?;
                loop {
                    race.talk.push(r.string()?);
                    if !r.list_continues()? {
                        break;
                    }
                }
            }
            "inventory" => {
                r.sym('{')?;
                loop {
                    let p = r.params(3)?;
                    race.inventory.push(RaceItem {
                        type_id: p[0],
                        maximum: p[1],
                        probability: p[2],
                    });
                    if !r.list_continues()? {
                        break;
                    }
                }
            }
            "spells" => {
                r.sym('{')?;
                loop {
                    race.spells.push(r.spell()?);
                    if !r.list_continues()? {
                        break;
                    }
                }
            }
            _ => return Err(r.err("unknown race property")),
        }
    }
    Ok(race)
}

/// Read every `*.mon` file in `dir`, sorted by file name.
pub fn load_race_dir(dir: &Path) -> Result<Vec<RaceMon>> {
    let io = |e: std::io::Error| TfsRustError::Content {
        file: dir.display().to_string(),
        message: e.to_string(),
    };
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .map_err(io)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("mon"))
        .collect();
    paths.sort();
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        let bytes = std::fs::read(&path).map_err(io)?;
        // The race files are Latin-1.
        let src: String = bytes.iter().map(|&b| char::from(b)).collect();
        out.push(parse_race_mon(&src, &path.display().to_string())?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AMAZON: &str = r##"# MonsterRace File
RaceNumber    = 77
Name          = "amazon"
Article       = "an"
Outfit        = (137, 113-120-95-115)
Corpse        = 4247
Blood         = Blood
Experience    = 60
SummonCost    = 390
FleeThreshold = 10
Attack        = 16
Defend        = 11
Armor         = 11
Poison        = 0
LoseTarget    = 50
Strategy      = (100, 0, 0, 0)
Flags         = {KickBoxes,
                 Unpushable,
                 DistanceFighting}
Skills        = {(HitPoints, 110, 0, 110, 0, 0, 0),
                 (FistFighting, 24, 24, 24, 100, 1200, 1)}
Spells        = {Victim (7, 9, 0) -> Damage (1, 25, 5) : 10,
                 Victim (7, 0, 13) -> Outfit ((0, 3492), 4) : 120,
                 Angle (30, 8, 7) -> Damage (4, -130, 30) : 9}
Inventory     = {(3602, 1, 300),
                 (3008, 1, 2)}
Talk          = {"Yeeee ha!",
                 "#Y Your head will be mine!"}
"##;

    #[test]
    fn parses_a_race_file() {
        let r = parse_race_mon(AMAZON, "amazon.mon").expect("parse");
        assert_eq!(r.race_number, 77);
        assert_eq!(r.name, "amazon");
        assert_eq!(r.outfit.id, 137);
        assert_eq!(r.outfit.colors, [113, 120, 95, 115]);
        assert_eq!((r.male_corpse, r.female_corpse), (4247, 4247));
        assert_eq!(r.blood, "blood");
        assert!(r.has_flag("distancefighting"));
        assert_eq!(
            r.skill("fistfighting").map(|s| s.factor_percent),
            Some(1200)
        );
        assert_eq!(r.spells.len(), 3);
        assert_eq!(r.spells[0].shape_params, vec![7, 9, 0]);
        assert_eq!(r.spells[0].impact_params, vec![1, 25, 5]);
        assert_eq!(r.spells[1].impact_params, vec![0, 3492, 4]);
        assert_eq!(r.spells[2].impact_params, vec![4, -130, 30]);
        assert_eq!(r.spells[2].delay, 9);
        assert_eq!(r.inventory[1].probability, 2);
        assert_eq!(r.talk[1], "#Y Your head will be mine!");
    }
}
