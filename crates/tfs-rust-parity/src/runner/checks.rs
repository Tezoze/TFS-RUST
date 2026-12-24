//! Checks `expect` lines ([`crate::sim`]) against the world after their beat.

use std::collections::HashMap;
use std::sync::Arc;

use slotmap::Key;
use tfs_rust_common::{ConnId, ProtocolVersion};
use tfs_rust_core::creature::CreatureKind;
use tfs_rust_core::game_world::GameWorld;
use tfs_rust_core::ids::{CreatureId, ItemId};
use tfs_rust_core::parity_trace;

use super::{Actor, loose_items, offset_z};
use crate::sim::{ByteTok, Check, Expect, HearFilter, Outcome, Stat, Subject, TriesOf};

/// Packets one player got in one beat (each starts with its opcode).
type Received = Vec<(u32, Arc<[u8]>)>;

pub(super) struct Checker<'a> {
    expects: &'a [Expect],
    version: ProtocolVersion,
    /// Value before the first beat of each `delta` line, by its index.
    baselines: HashMap<usize, i64>,
    received: HashMap<String, Received>,
    pub(super) outcomes: Vec<Outcome>,
}

fn actor_cid(actors: &[Actor], label: &str) -> Option<CreatureId> {
    actors.iter().find(|a| a.label == label).and_then(|a| a.cid)
}

fn stat_value(world: &GameWorld, cid: CreatureId, stat: Stat) -> Option<i64> {
    let kind = world.creatures.get(cid)?;
    let base = kind.base();
    let common = match stat {
        Stat::Hp => Some(i64::from(base.health)),
        Stat::MaxHp => Some(i64::from(base.max_health)),
        Stat::Speed => parity_trace::wire_speed(world, cid).map(i64::from),
        _ => None,
    };
    if common.is_some() {
        return common;
    }
    let CreatureKind::Player(p) = kind else {
        return None;
    };
    Some(match stat {
        Stat::Hp | Stat::MaxHp | Stat::Speed => unreachable!("handled above"),
        Stat::Mana => i64::from(p.mana),
        Stat::MaxMana => i64::from(p.max_mana),
        Stat::Level => i64::from(p.level),
        Stat::Exp => i64::try_from(p.experience).unwrap_or(i64::MAX),
        Stat::Soul => i64::from(p.economy.soul),
        Stat::Stamina => i64::from(p.stamina_minutes),
        Stat::Balance => i64::try_from(p.economy.balance).unwrap_or(i64::MAX),
        Stat::Cap => i64::from(world.player_capacity_u32(cid)?),
        Stat::FreeCap => i64::from(world.player_free_capacity_u32(cid)?),
        Stat::MagLevel => i64::from(p.skills.maglevel),
        Stat::Fist => i64::from(p.skills.fist),
        Stat::Club => i64::from(p.skills.club),
        Stat::Sword => i64::from(p.skills.sword),
        Stat::Axe => i64::from(p.skills.axe),
        Stat::Distance => i64::from(p.skills.dist),
        Stat::Shielding => i64::from(p.skills.shielding),
        Stat::Fishing => i64::from(p.skills.fishing),
        Stat::Tries(of) => {
            let t = &p.skills;
            let v = match of {
                TriesOf::Fist => t.fist_tries,
                TriesOf::Club => t.club_tries,
                TriesOf::Sword => t.sword_tries,
                TriesOf::Axe => t.axe_tries,
                TriesOf::Distance => t.dist_tries,
                TriesOf::Shielding => t.shielding_tries,
                TriesOf::Fishing => t.fishing_tries,
                TriesOf::Magic => t.manaspent,
            };
            i64::try_from(v).unwrap_or(i64::MAX)
        }
        Stat::MagPercent => {
            i64::from(p.magic_percent(&world.mechanics.profile, &world.mechanics.hooks))
        }
        Stat::Blessings => i64::from(p.blessings),
        // What `send_player_skills` and the player data tell the client.
        Stat::Shown(TriesOf::Magic) => i64::from(p.magic_level() + p.buff_magic()),
        Stat::Shown(of) => {
            // `Player::skill_level`: `max(Act, Min) + MDAct + DAct` plus the buffs.
            let (act, idx) = match of {
                TriesOf::Fist => (p.skills.fist, 0),
                TriesOf::Club => (p.skills.club, 1),
                TriesOf::Sword => (p.skills.sword, 2),
                TriesOf::Axe => (p.skills.axe, 3),
                TriesOf::Distance => (p.skills.dist, 4),
                TriesOf::Shielding => (p.skills.shielding, 5),
                TriesOf::Fishing | TriesOf::Magic => (p.skills.fishing, 6),
            };
            let min = tfs_rust_core::formulas::SkillTriesTuning::classic().min_level[idx];
            i64::from(
                (act.max(min) + p.mdact_skills[idx] + p.dact_skills[idx] + p.buff_skill(idx))
                    .max(0),
            )
        }
    })
}

/// Objects counted as the client shows them: a stack's amount, else one.
fn item_count(world: &GameWorld, iid: ItemId) -> i64 {
    let Some(item) = world.items.get(iid) else {
        return 0;
    };
    let stackable = world
        .items_db
        .items
        .get(&item.item_type)
        .is_some_and(tfs_rust_content::otb::ItemType::stackable);
    if stackable { i64::from(item.count) } else { 1 }
}

/// Objects of `want` in `iid` and everything inside it.
fn count_in(world: &GameWorld, iid: ItemId, want: u16, depth: u32) -> i64 {
    let mut n = 0;
    if world
        .items
        .get(iid)
        .is_some_and(|i| i.item_type.get() == want)
    {
        n += item_count(world, iid);
    }
    if depth < 32
        && let Some(cont) = world.container_registry.get(iid)
    {
        for &child in &cont.items {
            n += count_in(world, child, want, depth + 1);
        }
    }
    n
}

/// Separate objects of `want` in `iid` and everything inside it (a stack counts once).
fn objects_in(world: &GameWorld, iid: ItemId, want: u16, depth: u32) -> i64 {
    let mut n = i64::from(
        world
            .items
            .get(iid)
            .is_some_and(|i| i.item_type.get() == want),
    );
    if depth < 32
        && let Some(cont) = world.container_registry.get(iid)
    {
        for &child in &cont.items {
            n += objects_in(world, child, want, depth + 1);
        }
    }
    n
}

/// Printable rendering of a packet's bytes after the opcode, for failure details.
fn printable(p: &[u8]) -> String {
    let text: String = p
        .iter()
        .skip(1)
        .map(|&b| {
            if (0x20..0x7f).contains(&b) {
                b as char
            } else {
                '.'
            }
        })
        .collect();
    let text = text.trim_matches('.').to_string();
    if text.len() > 90 {
        format!("{}...", &text[..90])
    } else {
        text
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || hay.windows(needle.len()).any(|w| w == needle)
}

impl<'a> Checker<'a> {
    pub(super) fn new(expects: &'a [Expect], version: ProtocolVersion) -> Self {
        Self {
            expects,
            version,
            baselines: HashMap::new(),
            received: HashMap::new(),
            outcomes: Vec::new(),
        }
    }

    /// Before beat `beat` runs: remember the values `delta` lines starting there compare to.
    pub(super) fn before_beat(&mut self, beat: u32, world: &GameWorld, actors: &[Actor]) {
        for (i, e) in self.expects.iter().enumerate() {
            if e.from != beat {
                continue;
            }
            if let (
                Subject::Actor(label),
                Check::Stat {
                    stat, delta: true, ..
                },
            ) = (&e.subject, &e.check)
                && let Some(v) =
                    actor_cid(actors, label).and_then(|cid| stat_value(world, cid, *stat))
            {
                self.baselines.insert(i, v);
            }
        }
    }

    /// After beat `beat` (0 = setup): keep what each player got, then check the lines
    /// that end there.
    pub(super) fn after_beat(
        &mut self,
        beat: u32,
        world: &GameWorld,
        actors: &[Actor],
        out: &HashMap<ConnId, Vec<Arc<[u8]>>>,
    ) {
        for a in actors {
            let Some(packets) = a.conn.and_then(|c| out.get(&c)) else {
                continue;
            };
            let log = self.received.entry(a.label.clone()).or_default();
            for p in packets {
                let mut p = p.to_vec();
                // The connection writer renumbers talk modes for 8.40+ clients; check
                // what the client gets.
                if self.version.caps().talk_modes_840 {
                    tfs_rust_net::talk_modes::to_840_in_place(&mut p);
                }
                log.push((beat, Arc::from(p)));
            }
        }
        for (i, e) in self.expects.iter().enumerate() {
            if e.to != beat {
                continue;
            }
            let (result, detail) = match self.evaluate(i, e, world, actors) {
                Ok((ok, detail)) => (ok != e.negate, detail),
                Err(why) => (false, why),
            };
            self.outcomes.push(Outcome {
                line: e.line,
                text: e.text.clone(),
                passed: result,
                detail,
            });
        }
    }

    /// `Ok((holds, what was seen))`, or `Err` when the line cannot be checked (a
    /// creature that is gone, a stat a monster does not have).
    fn evaluate(
        &self,
        index: usize,
        e: &Expect,
        world: &GameWorld,
        actors: &[Actor],
    ) -> std::result::Result<(bool, String), String> {
        if let (
            Subject::Tile(dx, dy, dz),
            Check::TileAround {
                radius,
                race,
                count,
            },
        ) = (&e.subject, &e.check)
        {
            let at = offset_z(*dx, *dy, *dz);
            let n = world
                .creatures
                .list_order()
                .iter()
                .filter_map(|&c| world.creatures.get(c))
                .filter(|k| {
                    let b = k.base();
                    let p = b.position;
                    matches!(k, CreatureKind::Monster(_))
                        && !b.is_dead
                        && b.health > 0
                        && b.name.eq_ignore_ascii_case(race)
                        && p.z == at.z
                        && (i32::from(p.x) - i32::from(at.x)).abs() <= *radius
                        && (i32::from(p.y) - i32::from(at.y)).abs() <= *radius
                })
                .count();
            let n = i64::try_from(n).unwrap_or(i64::MAX);
            return Ok((
                count.holds(n),
                format!("{n} {race} within {radius} of the tile"),
            ));
        }
        if let Subject::Tile(dx, dy, dz) = e.subject {
            let (item, count, deep) = match e.check {
                Check::TileHas { item, count } => (item, count, false),
                Check::TileHolds { item, count } => (item, count, true),
                _ => return Err("a tile only takes `has`, `holds` or `around`".into()),
            };
            let pos = offset_z(dx, dy, dz);
            let objects = loose_items(world, pos);
            let n: i64 = if deep {
                objects
                    .iter()
                    .map(|(iid, _)| count_in(world, *iid, item, 0))
                    .sum()
            } else {
                objects
                    .iter()
                    .filter(|(_, t)| *t == item)
                    .map(|(iid, _)| item_count(world, *iid))
                    .sum()
            };
            let all: Vec<String> = objects.iter().map(|(_, t)| t.to_string()).collect();
            return Ok((
                count.holds(n),
                format!("{n} of {item} on the tile (objects: [{}])", all.join(",")),
            ));
        }
        let Subject::Actor(label) = &e.subject else {
            unreachable!("tile handled above");
        };
        let cid = actor_cid(actors, label);
        let kind = cid.and_then(|c| world.creatures.get(c));
        let alive = kind.is_some_and(|k| !k.base().is_dead && k.base().health > 0);
        match &e.check {
            Check::Alive => return Ok((alive, format!("alive: {alive}"))),
            Check::Dead => return Ok((!alive, format!("alive: {alive}"))),
            Check::Hears { filter, text } => {
                return self.hears(label, e, filter, text, world, actors);
            }
            Check::Got(op) => {
                let got: Vec<String> = self
                    .packets(label, e)
                    .map(|p| format!("{:02x}", p[0]))
                    .collect();
                let hit = got.iter().any(|o| *o == format!("{op:02x}"));
                return Ok((hit, format!("opcodes received: [{}]", got.join(" "))));
            }
            Check::GotBytes(op, toks) => {
                let mut want = Vec::new();
                for t in toks {
                    match t {
                        ByteTok::Byte(b) => want.push(*b),
                        ByteTok::Text(t) => want.extend_from_slice(t.as_bytes()),
                        ByteTok::Id(l) => {
                            let id = actors
                                .iter()
                                .find(|a| a.label == *l)
                                .ok_or_else(|| format!("unknown actor `{l}`"))?
                                .wire;
                            want.extend_from_slice(&id.to_le_bytes());
                        }
                    }
                }
                let seen: Vec<String> = self
                    .packets(label, e)
                    .filter(|p| p[0] == *op)
                    .map(|p| p.iter().map(|b| format!("{b:02x}")).collect::<String>())
                    .collect();
                let hit = self
                    .packets(label, e)
                    .any(|p| p[0] == *op && contains(&p[1..], &want));
                return Ok((hit, format!("{op:02x} packets: [{}]", seen.join(" "))));
            }
            _ => {}
        }
        let (Some(cid), Some(kind)) = (cid, kind) else {
            return Err(format!("`{label}` is not on the map"));
        };
        let base = kind.base();
        let c = super::center();
        Ok(match &e.check {
            Check::Stat { stat, delta, cmp } => {
                let now = stat_value(world, cid, *stat)
                    .ok_or_else(|| format!("`{label}` has no {stat:?}"))?;
                if *delta {
                    let before = self.baselines.get(&index).copied().ok_or_else(|| {
                        format!("no {stat:?} of `{label}` before beat {}", e.from)
                    })?;
                    let d = now - before;
                    (
                        cmp.holds(d),
                        format!("{stat:?} {before} -> {now} (delta {d})"),
                    )
                } else {
                    (cmp.holds(now), format!("{stat:?} = {now}"))
                }
            }
            Check::Pos(dx, dy, dz) => {
                let got = (
                    i32::from(base.position.x) - i32::from(c.x),
                    i32::from(base.position.y) - i32::from(c.y),
                    i32::from(base.position.z) - i32::from(c.z),
                );
                (
                    got == (*dx, *dy, *dz),
                    format!("pos {} {} {}", got.0, got.1, got.2),
                )
            }
            Check::Condition(t) => {
                let active: Vec<String> = base
                    .active_conditions
                    .iter()
                    .map(|c| format!("{:?}", c.ctype))
                    .collect();
                (
                    base.active_conditions.iter().any(|c| c.ctype == *t),
                    format!("conditions: [{}]", active.join(", ")),
                )
            }
            Check::Skull(s) => {
                let got =
                    tfs_rust_common::ScriptContext::get_creature_skull(world, cid.data().as_ffi());
                (got == *s as i32, format!("skull {got}"))
            }
            Check::Slot { slot, item, count } => {
                let CreatureKind::Player(p) = kind else {
                    return Err(format!("`{label}` is not a player"));
                };
                let held = p.equipment_slots[usize::from(slot - 1)];
                match (held, item) {
                    (None, None) => (true, "empty".into()),
                    (None, Some(_)) => (false, "empty".into()),
                    (Some(iid), want) => {
                        let t = world.items.get(iid).map_or(0, |i| i.item_type.get());
                        let n = item_count(world, iid);
                        let seen = format!("{t} x{n}");
                        match want {
                            None => (false, seen),
                            Some(w) => (*w == t && count.is_none_or(|c| c.holds(n)), seen),
                        }
                    }
                }
            }
            Check::Carries { item, count } => {
                let CreatureKind::Player(p) = kind else {
                    return Err(format!("`{label}` is not a player"));
                };
                let n: i64 = p.equipment_slots[..10]
                    .iter()
                    .flatten()
                    .map(|&iid| count_in(world, iid, *item, 0))
                    .sum();
                (count.holds(n), format!("carries {n} of {item}"))
            }
            Check::Stacks { item, count } => {
                let CreatureKind::Player(p) = kind else {
                    return Err(format!("`{label}` is not a player"));
                };
                let n: i64 = p.equipment_slots[..10]
                    .iter()
                    .flatten()
                    .map(|&iid| objects_in(world, iid, *item, 0))
                    .sum();
                (count.holds(n), format!("{n} separate objects of {item}"))
            }
            Check::Storage { key, cmp } => {
                let v = i64::from(world.player_get_storage(cid, *key));
                (cmp.holds(v), format!("storage {key} = {v}"))
            }
            Check::Channel(id) => {
                let normal = world
                    .chat
                    .get_channel(*id)
                    .is_some_and(|ch| ch.users.contains(&cid));
                let private = world
                    .chat
                    .get_private_channel(*id)
                    .is_some_and(|ch| ch.base.users.contains(&cid));
                (
                    normal || private,
                    format!("in channel {id}: {}", normal || private),
                )
            }
            Check::TileHas { .. } | Check::TileHolds { .. } | Check::TileAround { .. } => {
                return Err("`has`, `holds` and `around` need a tile".into());
            }
            Check::Alive
            | Check::Dead
            | Check::Hears { .. }
            | Check::Got(_)
            | Check::GotBytes(..) => {
                unreachable!("handled above")
            }
        })
    }

    /// The packets `label` got in the line's beats.
    fn packets<'s>(&'s self, label: &str, e: &'s Expect) -> impl Iterator<Item = &'s [u8]> + 's {
        self.received
            .get(label)
            .into_iter()
            .flatten()
            .filter(move |(b, p)| (e.from..=e.to).contains(b) && !p.is_empty())
            .map(|(_, p)| p.as_ref())
    }

    fn hears(
        &self,
        label: &str,
        e: &Expect,
        filter: &HearFilter,
        text: &str,
        world: &GameWorld,
        actors: &[Actor],
    ) -> std::result::Result<(bool, String), String> {
        // `0xAA`: u32 statement, str name, [u16 level on 8.0+], u8 mode, ...
        let level_len = if self.version.raw() == 772 { 0 } else { 2 };
        let speaker = |p: &[u8]| -> Option<(Vec<u8>, u8)> {
            let len = usize::from(u16::from_le_bytes([*p.get(5)?, *p.get(6)?]));
            let name = p.get(7..7 + len)?.to_vec();
            Some((name, *p.get(7 + len + level_len)?))
        };
        let from_name = match filter {
            HearFilter::From(l) => Some(
                actor_cid(actors, l)
                    .and_then(|c| world.creatures.get(c))
                    .map(|k| k.base().name.clone())
                    .ok_or_else(|| format!("`{l}` is not on the map"))?,
            ),
            _ => None,
        };
        let mut seen = Vec::new();
        let mut hit = false;
        for p in self.packets(label, e) {
            let ok = match (p[0], filter) {
                (0xB4, HearFilter::Any | HearFilter::Message(None)) => true,
                (0xB4, HearFilter::Message(Some(class))) => p.get(1) == Some(class),
                (0xAA, HearFilter::Any | HearFilter::Talk(None)) => true,
                (0xAA, HearFilter::Talk(Some(mode))) => speaker(p).is_some_and(|(_, m)| m == *mode),
                (0xAA, HearFilter::From(_)) => speaker(p)
                    .is_some_and(|(n, _)| from_name.as_ref().is_some_and(|f| n == f.as_bytes())),
                _ => false,
            };
            if !ok {
                continue;
            }
            seen.push(printable(p));
            if contains(p, text.as_bytes()) {
                hit = true;
            }
        }
        let detail = if seen.is_empty() {
            "no matching message or speech".to_string()
        } else {
            format!("heard: {}", seen.join(" | "))
        };
        Ok((hit, detail))
    }
}
