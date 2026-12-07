//! Beat-mode scenario format, shared with the decompile oracle (`parity_oracle.cc`).
//!
//! One directive per line, `#` starts a comment. Coordinates are offsets from the arena
//! centre. Beats are numbered from 1; beat 0 is setup (logins and spawns, in file order).
//!
//! ```text
//! name walk_five_steps
//! seed 42                      # glibc srand() seed, applied before setup
//! beats 60                     # beats to run after setup
//! arena 7                      # walkable grass (type 102) square of this radius
//! hole 2 0                     # no ground on this tile (blocks walking)
//! player p1 0 0                # logs in through the real login path
//! monster m1 rat 3 0           # spawns a monster by race name
//! at 1 p1 go e                 # client packet sent before beat 1 advances
//! lag 40 1200                  # beat 40 advances by 1200 ms instead of one beat
//! item 1112 1 0                # lay an object (7.72 type id) on a tile at setup
//! watch 1 0                    # trace this tile's objects ("k":"tile")
//! at 5 world item 1112 0 1     # place an object before beat 5's packets
//! at 9 world clear 0 1         # remove the tile's top object
//! ```
//!
//! Commands after `at <beat> <player>`: `go <dir8>`, `turn <dir4>`, `path <dir8>...`,
//! `stop`, `cancel`, `attack <label>`, `follow <label>`, `tactics <fight> <chase> <secure>`,
//! `move <type> <dx> <dy> <tx> <ty> [count]` (drag a map object), `use <type> <dx> <dy>`, `say <word>`.
//! `at <beat> world ...` edits the map; world edits run before that beat's packets.

use anyhow::{Context, Result, bail};

/// Eight compass directions as used by client walk packets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    N,
    E,
    S,
    W,
    Ne,
    Se,
    Sw,
    Nw,
}

impl Dir {
    pub fn parse(word: &str) -> Result<Self> {
        Ok(match word {
            "n" => Self::N,
            "e" => Self::E,
            "s" => Self::S,
            "w" => Self::W,
            "ne" => Self::Ne,
            "se" => Self::Se,
            "sw" => Self::Sw,
            "nw" => Self::Nw,
            _ => bail!("unknown direction `{word}`"),
        })
    }

    pub fn is_cardinal(self) -> bool {
        matches!(self, Self::N | Self::E | Self::S | Self::W)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActorKind {
    Player,
    /// `home` is the label of the scenario `home` the monster belongs to, if any.
    Monster {
        race: String,
        home: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub label: String,
    pub kind: ActorKind,
    pub dx: i32,
    pub dy: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Go(Dir),
    Turn(Dir),
    Path(Vec<Dir>),
    Stop,
    Cancel,
    Attack(String),
    Follow(String),
    Tactics {
        fight: u8,
        chase: u8,
        secure: u8,
    },
    Move {
        item: u16,
        from: (i32, i32),
        to: (i32, i32),
        count: u8,
    },
    Use {
        item: u16,
        at: (i32, i32),
    },
    /// `say <word>`: talk in the default channel.
    Say(String),
    /// `world item`: place an object.
    PlaceItem {
        item: u16,
        at: (i32, i32),
    },
    /// `world clear`: remove a tile's top object.
    ClearTile {
        at: (i32, i32),
    },
}

/// Label of the pseudo-actor that runs map edits.
pub const WORLD: &str = "world";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub beat: u32,
    pub label: String,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scenario {
    pub name: String,
    pub seed: u32,
    pub beats: u32,
    pub radius: i32,
    pub holes: Vec<(i32, i32)>,
    pub actors: Vec<Actor>,
    pub commands: Vec<Command>,
    pub lags: Vec<(u32, u64)>,
    /// `item <type> dx dy`: objects laid at setup.
    pub items: Vec<(u16, i32, i32)>,
    /// `watch dx dy`: tiles whose object list is traced.
    pub watches: Vec<(i32, i32)>,
    /// `home <label> <regen_seconds> <max>`: a monster home centred on its first monster.
    pub homes: Vec<Home>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home {
    pub label: String,
    pub regen_seconds: u32,
    pub max: u32,
}

impl Scenario {
    pub fn parse(text: &str) -> Result<Self> {
        let mut s = Scenario {
            name: String::new(),
            seed: 42,
            beats: 0,
            radius: 7,
            holes: Vec::new(),
            actors: Vec::new(),
            commands: Vec::new(),
            lags: Vec::new(),
            items: Vec::new(),
            watches: Vec::new(),
            homes: Vec::new(),
        };
        for (nr, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("");
            let w: Vec<&str> = line.split_whitespace().collect();
            if w.is_empty() {
                continue;
            }
            s.parse_line(&w)
                .with_context(|| format!("line {}: `{}`", nr + 1, raw.trim()))?;
        }
        if s.name.is_empty() {
            bail!("scenario has no `name`");
        }
        for c in &s.commands {
            let world_edit = matches!(
                c.action,
                Action::PlaceItem { .. } | Action::ClearTile { .. }
            );
            if world_edit != (c.label == WORLD) {
                bail!(
                    "beat {}: map edits go on `world`, packets on a player",
                    c.beat
                );
            }
            match s.actor(&c.label) {
                _ if world_edit => {}
                Some(Actor {
                    kind: ActorKind::Player,
                    ..
                }) => {}
                _ => bail!(
                    "command at beat {} names `{}`, not a player",
                    c.beat,
                    c.label
                ),
            }
            if c.beat == 0 || c.beat > s.beats {
                bail!("command beat {} is outside 1..={}", c.beat, s.beats);
            }
            if let Action::Attack(t) | Action::Follow(t) = &c.action
                && s.actor(t).is_none()
            {
                bail!("unknown target `{t}`");
            }
        }
        Ok(s)
    }

    pub fn actor(&self, label: &str) -> Option<&Actor> {
        self.actors.iter().find(|a| a.label == label)
    }

    /// Advance for `beat`: a `lag` override or one normal beat.
    pub fn delay_for(&self, beat: u32, beat_ms: u64) -> u64 {
        self.lags
            .iter()
            .rev()
            .find(|(b, _)| *b == beat)
            .map_or(beat_ms, |(_, ms)| *ms)
    }

    fn parse_line(&mut self, w: &[&str]) -> Result<()> {
        let int = |i: usize| -> Result<i32> { Ok(w[i].parse::<i32>()?) };
        match (w[0], w.len()) {
            ("name", 2) => self.name = w[1].to_string(),
            ("seed", 2) => self.seed = w[1].parse()?,
            ("beats", 2) => self.beats = w[1].parse()?,
            ("arena", 2) => self.radius = int(1)?,
            ("hole", 3) => self.holes.push((int(1)?, int(2)?)),
            ("player", 4) => self.actors.push(Actor {
                label: w[1].to_string(),
                kind: ActorKind::Player,
                dx: int(2)?,
                dy: int(3)?,
            }),
            ("monster", 5 | 6) => self.actors.push(Actor {
                label: w[1].to_string(),
                kind: ActorKind::Monster {
                    race: w[2].to_string(),
                    home: w.get(5).map(|h| h.to_string()),
                },
                dx: int(3)?,
                dy: int(4)?,
            }),
            ("home", 4) => self.homes.push(Home {
                label: w[1].to_string(),
                regen_seconds: w[2].parse()?,
                max: w[3].parse()?,
            }),
            ("lag", 3) => self.lags.push((w[1].parse()?, w[2].parse()?)),
            ("item", 4) => self.items.push((w[1].parse()?, int(2)?, int(3)?)),
            ("watch", 3) => self.watches.push((int(1)?, int(2)?)),
            ("at", n) if n >= 4 => self.commands.push(Command {
                beat: w[1].parse()?,
                label: w[2].to_string(),
                action: parse_action(&w[3..])?,
            }),
            _ => bail!("cannot parse directive"),
        }
        Ok(())
    }
}

fn parse_action(w: &[&str]) -> Result<Action> {
    Ok(match (w[0], w.len()) {
        ("go", 2) => Action::Go(Dir::parse(w[1])?),
        ("turn", 2) => {
            let d = Dir::parse(w[1])?;
            if !d.is_cardinal() {
                bail!("turn needs n/e/s/w");
            }
            Action::Turn(d)
        }
        ("path", n) if n >= 2 => Action::Path(
            w[1..]
                .iter()
                .map(|d| Dir::parse(d))
                .collect::<Result<_>>()?,
        ),
        ("stop", 1) => Action::Stop,
        ("cancel", 1) => Action::Cancel,
        ("attack", 2) => Action::Attack(w[1].to_string()),
        ("follow", 2) => Action::Follow(w[1].to_string()),
        ("tactics", 4) => Action::Tactics {
            fight: w[1].parse()?,
            chase: w[2].parse()?,
            secure: w[3].parse()?,
        },
        ("move", 6 | 7) => {
            let n = |i: usize| -> Result<i32> { Ok(w[i].parse::<i32>()?) };
            Action::Move {
                item: w[1].parse()?,
                from: (n(2)?, n(3)?),
                to: (n(4)?, n(5)?),
                count: if w.len() == 7 { w[6].parse()? } else { 1 },
            }
        }
        ("use", 4) => Action::Use {
            item: w[1].parse()?,
            at: (w[2].parse()?, w[3].parse()?),
        },
        ("say", 2) => Action::Say(w[1].to_string()),
        ("item", 4) => Action::PlaceItem {
            item: w[1].parse()?,
            at: (w[2].parse()?, w[3].parse()?),
        },
        ("clear", 3) => Action::ClearTile {
            at: (w[1].parse()?, w[2].parse()?),
        },
        _ => bail!("unknown command `{}`", w.join(" ")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_directive() {
        let s = Scenario::parse(
            "name t\nseed 7\nbeats 10\narena 5\nhole 1 2\nplayer p1 0 0\n\
             monster m1 rat 3 -1 # trailing comment\nat 1 p1 go ne\nat 2 p1 path e e s\n\
             at 3 p1 attack m1\nat 4 p1 tactics 1 1 0\nlag 5 1200\n",
        )
        .unwrap();
        assert_eq!(s.seed, 7);
        assert_eq!(s.holes, vec![(1, 2)]);
        assert_eq!(s.actors.len(), 2);
        assert_eq!(
            s.commands[1].action,
            Action::Path(vec![Dir::E, Dir::E, Dir::S])
        );
        assert_eq!(s.delay_for(5, 50), 1200);
        assert_eq!(s.delay_for(6, 50), 50);
    }

    #[test]
    fn rejects_commands_for_monsters_and_unknown_targets() {
        assert!(Scenario::parse("name t\nbeats 3\nmonster m1 rat 0 0\nat 1 m1 stop\n").is_err());
        assert!(Scenario::parse("name t\nbeats 3\nplayer p1 0 0\nat 1 p1 attack x\n").is_err());
        assert!(Scenario::parse("name t\nbeats 3\nplayer p1 0 0\nat 4 p1 stop\n").is_err());
    }
}
