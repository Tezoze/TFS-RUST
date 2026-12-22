//! Persist player conditions to/from the TFS `players.conditions` PropStream blob.
//!
//! Domain: TFS `Condition::serialize` / `createCondition` / `IOLoginData::savePlayer`
//! (`condition.cpp`, `iologindata.cpp`). 772 keeps the same buffs via skill Cycle fields
//! (`crplayer.cc` skill Save/Load); we keep the TFS-shaped blob so the data pack stays intact.

use tfs_rust_common::enums::ConditionType;
use tfs_rust_common::{PropStream, PropWriteStream};

use crate::condition::{ActiveCondition, ConditionData, SpellBuff};
use crate::game_world::chat::condition_type_from_lua;

/// `ConditionAttr_t` — `condition.h`.
const CONDITIONATTR_TYPE: u8 = 1;
const CONDITIONATTR_ID: u8 = 2;
const CONDITIONATTR_TICKS: u8 = 3;
const CONDITIONATTR_HEALTHTICKS: u8 = 4;
const CONDITIONATTR_HEALTHGAIN: u8 = 5;
const CONDITIONATTR_MANATICKS: u8 = 6;
const CONDITIONATTR_MANAGAIN: u8 = 7;
const CONDITIONATTR_SPEEDDELTA: u8 = 25;
const CONDITIONATTR_FORMULA_MINA: u8 = 26;
const CONDITIONATTR_FORMULA_MINB: u8 = 27;
const CONDITIONATTR_FORMULA_MAXA: u8 = 28;
const CONDITIONATTR_FORMULA_MAXB: u8 = 29;
const CONDITIONATTR_LIGHTCOLOR: u8 = 30;
const CONDITIONATTR_LIGHTLEVEL: u8 = 31;
const CONDITIONATTR_LIGHTTICKS: u8 = 32;
const CONDITIONATTR_LIGHTINTERVAL: u8 = 33;
const CONDITIONATTR_OUTFIT: u8 = 38;
const CONDITIONATTR_ISBUFF: u8 = 40;
const CONDITIONATTR_SUBID: u8 = 41;
const CONDITIONATTR_ISAGGRESSIVE: u8 = 42;
/// Our own attributes (TFS has none for these): an 8.4 buff spell or 8.0 skill potion
/// ([`SpellBuff`]), and the 7.9 slime poison's `DAMAGE_NONLETHAL` mark.
const CONDITIONATTR_SPELLBUFF: u8 = 200;
const CONDITIONATTR_NONLETHAL: u8 = 201;
/// Shard-only: a damage-over-time condition's exact 772 skill timer (`i32 cycle; i32 count;
/// i32 maxCount; u8 fieldDot`) and damage (`i32 totalRank; i32 factorPercent`), so fire,
/// energy and the 8.1 freezing, dazzled and cursed resume with their own damage and events
/// left after a relog instead of a damage-less timer counted in seconds.
const CONDITIONATTR_DOT: u8 = 202;
const CONDITIONATTR_END: u8 = 254;

/// `SpellBuff::ends_ms` saved as "never" (skill potions).
const BUFF_ENDS_NEVER: u32 = u32::MAX;

/// `cycle` of a [`CONDITIONATTR_DOT`] saved for a condition without a `Cycle` timer (poison,
/// whose `Cycle` is its damage pool).
const DOT_NO_CYCLE: i32 = i32::MIN;

/// `totalRank` of a [`CONDITIONATTR_DOT`] saved for a timer-only condition
/// (`ConditionData::Generic`, as 7.72 fire and energy are).
const DOT_GENERIC: i32 = i32::MIN;

/// The damage-over-time skills whose timer is saved exactly.
fn is_dot_type(ctype: ConditionType) -> bool {
    matches!(
        ctype,
        ConditionType::Poison
            | ConditionType::Fire
            | ConditionType::Energy
            | ConditionType::Freezing
            | ConditionType::Dazzled
            | ConditionType::Cursed
    )
}

/// A poison with damage left. 7.72 saves every skill timer with the character, poison too
/// (`TPlayer::SaveData`, `crplayer.c:1249`; `TSkill::Save` keeps `Cycle`, `Count`,
/// `MaxCount` and `FactorPercent`) and `TSkill::Load` arms it again at login.
fn is_live_poison(cond: &ActiveCondition) -> bool {
    cond.ctype == ConditionType::Poison
        && matches!(cond.data, ConditionData::Damage { total_rank, .. } if total_rank > 0)
}

/// C++ `Condition::isPersistent` — `condition.cpp:301-312`.
fn is_persistent(cond: &ActiveCondition) -> bool {
    let ticks = remaining_ticks_ms(cond);
    if ticks <= 0 && !is_live_poison(cond) {
        return false;
    }
    // `CONDITIONID_DEFAULT` (-1 as u32) or `CONDITIONID_COMBAT` (0), or muted.
    cond.id == 0 || cond.id == u32::MAX || cond.ctype == ConditionType::Muted
}

fn remaining_ticks_ms(cond: &ActiveCondition) -> i32 {
    if cond.timer_rounds_left.is_some() || cond.skill_max_count > 0 {
        return cond
            .skill_timer()
            .remaining_process_ticks()
            .saturating_mul(1000)
            .max(0);
    }
    match &cond.data {
        ConditionData::Generic { ticks } => (*ticks).max(0),
        ConditionData::Regeneration {
            health_ticks_ms,
            mana_ticks_ms,
            ..
        } => {
            // Prefer an explicit timer; regen often has long ticks in Generic path.
            (*health_ticks_ms).max(*mana_ticks_ms) as i32
        }
        _ => 0,
    }
}

/// Map runtime enum → TFS `ConditionType_t` bit flag for the blob.
fn condition_type_to_tfs_flag(ctype: ConditionType) -> u32 {
    match ctype {
        ConditionType::None => 0,
        ConditionType::Poison => 1 << 0,
        ConditionType::Fire => 1 << 1,
        ConditionType::Energy => 1 << 2,
        ConditionType::Bleeding => 1 << 3,
        ConditionType::Haste => 1 << 4,
        ConditionType::Paralyze => 1 << 5,
        ConditionType::Outfit => 1 << 6,
        ConditionType::Invisible => 1 << 7,
        ConditionType::Light => 1 << 8,
        ConditionType::ManaShield => 1 << 9,
        ConditionType::Infight => 1 << 10,
        ConditionType::Drunk => 1 << 11,
        ConditionType::ExhaustWeapon => 1 << 12,
        ConditionType::Regeneration => 1 << 13,
        // Our runtime `Muted` maps from Lua `1<<14` historically; TFS `CONDITION_MUTED` is `1<<16`.
        // Persist with the flag our `condition_type_from_lua` understands so round-trips work.
        ConditionType::Muted => 1 << 14,
        ConditionType::ChannelMutedTicks => 1 << 15,
        ConditionType::YellTicks => 1 << 16,
        ConditionType::Attributes => 1 << 17,
        ConditionType::Freezing => 1 << 20,
        ConditionType::Dazzled => 1 << 21,
        ConditionType::Cursed => 1 << 22,
        ConditionType::ExhaustCombat => 1 << 23,
        ConditionType::ExhaustHeal => 1 << 24,
        ConditionType::ExhaustGroup | ConditionType::Pz => 0,
    }
}

fn write_base_header(w: &mut PropWriteStream, cond: &ActiveCondition, ticks: i32) {
    w.write_u8(CONDITIONATTR_TYPE);
    w.write_u32(condition_type_to_tfs_flag(cond.ctype));
    w.write_u8(CONDITIONATTR_ID);
    w.write_u32(cond.id);
    w.write_u8(CONDITIONATTR_TICKS);
    w.write_u32(ticks.max(0) as u32);
    w.write_u8(CONDITIONATTR_ISBUFF);
    w.write_u8(0);
    w.write_u8(CONDITIONATTR_SUBID);
    w.write_u32(cond.sub_id);
    w.write_u8(CONDITIONATTR_ISAGGRESSIVE);
    w.write_u8(0);
}

fn write_one(w: &mut PropWriteStream, cond: &ActiveCondition, now_ms: u64) {
    let mut ticks = remaining_ticks_ms(cond);
    if ticks <= 0 && is_live_poison(cond) {
        // The header needs time left to load; the pool itself is in `CONDITIONATTR_DOT`.
        ticks = 1000;
    }
    write_base_header(w, cond, ticks);
    if cond.non_lethal {
        w.write_u8(CONDITIONATTR_NONLETHAL);
        w.write_u8(1);
    }
    let dot_damage = match &cond.data {
        ConditionData::Damage {
            total_rank,
            factor_percent,
        } => Some((*total_rank, *factor_percent)),
        // 772 fire and energy keep their per-Event damage fixed: only the timer is saved.
        ConditionData::Generic { .. } if is_dot_type(cond.ctype) => Some((DOT_GENERIC, 0)),
        _ => None,
    };
    if let Some((total_rank, factor_percent)) = dot_damage {
        let t = cond.skill_timer();
        w.write_u8(CONDITIONATTR_DOT);
        w.write_i32(cond.timer_rounds_left.map_or(DOT_NO_CYCLE, |_| t.cycle));
        w.write_i32(t.count);
        w.write_i32(t.max_count);
        w.write_u8(0); // unused, see `read_dot`
        w.write_i32(total_rank);
        w.write_i32(factor_percent);
    }
    match &cond.data {
        ConditionData::SpellBuff(b) => {
            w.write_u8(CONDITIONATTR_SPELLBUFF);
            for v in b.skills {
                w.write_i32(v);
            }
            w.write_i32(b.magic);
            w.write_i32(b.speed);
            w.write_u8(b.flags);
            w.write_i32(b.regen_hp);
            w.write_i32(b.regen_interval);
            w.write_i32(b.regen_countdown);
            // Time left on the restrictions; the server clock restarts with the server.
            let left = if b.ends_ms == u64::MAX {
                BUFF_ENDS_NEVER
            } else {
                b.ends_ms
                    .saturating_sub(now_ms)
                    .min(u64::from(BUFF_ENDS_NEVER - 1)) as u32
            };
            w.write_u32(left);
        }
        ConditionData::Speed { flat_delta } => {
            w.write_u8(CONDITIONATTR_SPEEDDELTA);
            w.write_i32(*flat_delta);
            w.write_u8(CONDITIONATTR_FORMULA_MINA);
            w.write_f32(0.0);
            w.write_u8(CONDITIONATTR_FORMULA_MINB);
            w.write_f32(0.0);
            w.write_u8(CONDITIONATTR_FORMULA_MAXA);
            w.write_f32(0.0);
            w.write_u8(CONDITIONATTR_FORMULA_MAXB);
            w.write_f32(0.0);
        }
        ConditionData::Light { level, color } => {
            w.write_u8(CONDITIONATTR_LIGHTCOLOR);
            w.write_i32(i32::from(*color));
            w.write_u8(CONDITIONATTR_LIGHTLEVEL);
            w.write_i32(i32::from(*level));
            w.write_u8(CONDITIONATTR_LIGHTTICKS);
            w.write_i32(ticks);
            w.write_u8(CONDITIONATTR_LIGHTINTERVAL);
            w.write_i32(1000);
        }
        ConditionData::Outfit {
            look_type,
            look_type_ex,
        } => {
            w.write_u8(CONDITIONATTR_OUTFIT);
            // `Outfit_t` — `enums.h:500-509` (raw struct write).
            w.write_u16((*look_type).clamp(0, i32::from(u16::MAX)) as u16);
            w.write_u16(*look_type_ex);
            w.write_u16(0); // lookMount
            w.write_u8(0); // head
            w.write_u8(0);
            w.write_u8(0);
            w.write_u8(0);
            w.write_u8(0); // addons
            w.write_u8(0); // struct padding to sizeof(Outfit_t)==12
        }
        ConditionData::Regeneration {
            health_gain,
            health_ticks_ms,
            mana_gain,
            mana_ticks_ms,
            ..
        } => {
            w.write_u8(CONDITIONATTR_HEALTHTICKS);
            w.write_u32(*health_ticks_ms);
            w.write_u8(CONDITIONATTR_HEALTHGAIN);
            w.write_u32((*health_gain).max(0) as u32);
            w.write_u8(CONDITIONATTR_MANATICKS);
            w.write_u32(*mana_ticks_ms);
            w.write_u8(CONDITIONATTR_MANAGAIN);
            w.write_u32((*mana_gain).max(0) as u32);
        }
        _ => {}
    }
    w.write_u8(CONDITIONATTR_END);
}

/// Serialize persistent conditions — TFS `IOLoginData::savePlayer` conditions loop.
/// `now_ms` is the server clock, for the time left on a buff's restrictions.
pub fn serialize_conditions(conds: &[ActiveCondition], now_ms: u64) -> Vec<u8> {
    let mut w = PropWriteStream::new();
    for cond in conds {
        if is_persistent(cond) {
            write_one(&mut w, cond, now_ms);
        }
    }
    w.finish()
}

/// After login: loaded buffs hold the time left on their restrictions in `ends_ms`; make
/// it a time on this server's clock.
pub fn rebase_loaded_buffs(conds: &mut [ActiveCondition], now_ms: u64) {
    for cond in conds {
        if let ConditionData::SpellBuff(b) = &mut cond.data {
            b.ends_ms = now_ms.saturating_add(b.ends_ms);
        }
    }
}

fn read_spell_buff(stream: &mut PropStream) -> Option<SpellBuff> {
    let mut b = SpellBuff::default();
    for v in &mut b.skills {
        *v = stream.read_i32().ok()?;
    }
    b.magic = stream.read_i32().ok()?;
    b.speed = stream.read_i32().ok()?;
    b.flags = stream.read_u8().ok()?;
    b.regen_hp = stream.read_i32().ok()?;
    b.regen_interval = stream.read_i32().ok()?;
    b.regen_countdown = stream.read_i32().ok()?;
    let left = stream.read_u32().ok()?;
    b.ends_ms = if left == BUFF_ENDS_NEVER {
        u64::MAX
    } else {
        u64::from(left)
    };
    Some(b)
}

struct PartialCond {
    ctype: ConditionType,
    id: u32,
    ticks: i32,
    sub_id: u32,
    speed_delta: Option<i32>,
    light_level: Option<u8>,
    light_color: Option<u8>,
    look_type: Option<i32>,
    look_type_ex: Option<u16>,
    health_gain: Option<i32>,
    health_ticks_ms: Option<u32>,
    mana_gain: Option<i32>,
    mana_ticks_ms: Option<u32>,
    spell_buff: Option<SpellBuff>,
    non_lethal: bool,
    dot: Option<SavedDot>,
}

/// [`CONDITIONATTR_DOT`] payload.
struct SavedDot {
    cycle: i32,
    count: i32,
    max_count: i32,
    total_rank: i32,
    factor_percent: i32,
}

fn read_dot(stream: &mut PropStream) -> Option<SavedDot> {
    Some(SavedDot {
        cycle: stream.read_i32().ok()?,
        count: stream.read_i32().ok()?,
        max_count: stream.read_i32().ok()?,
        total_rank: {
            // Unused byte, kept so saved characters still load: it marked field damage
            // that skipped the PvP half.
            stream.read_u8().ok()?;
            stream.read_i32().ok()?
        },
        factor_percent: stream.read_i32().ok()?,
    })
}

impl PartialCond {
    fn into_active(self) -> Option<ActiveCondition> {
        if self.ctype == ConditionType::None || self.ticks <= 0 {
            return None;
        }
        if let Some(d) = self.dot {
            return Some(ActiveCondition {
                id: self.id,
                sub_id: self.sub_id,
                ctype: self.ctype,
                data: if d.total_rank == DOT_GENERIC {
                    ConditionData::Generic { ticks: 0 }
                } else {
                    ConditionData::Damage {
                        total_rank: d.total_rank,
                        factor_percent: d.factor_percent,
                    }
                },
                timer_rounds_left: (d.cycle != DOT_NO_CYCLE).then_some(d.cycle),
                skill_count: d.count,
                skill_max_count: d.max_count,
                non_lethal: self.non_lethal,
                full_player_damage: false,
            });
        }
        let rounds = Some((self.ticks.max(1) + 999) / 1000);
        let data = match self.ctype {
            _ if self.spell_buff.is_some() => {
                ConditionData::SpellBuff(Box::new(self.spell_buff.unwrap_or_default()))
            }
            ConditionType::Haste | ConditionType::Paralyze => ConditionData::Speed {
                flat_delta: self.speed_delta.unwrap_or(0),
            },
            ConditionType::Light => ConditionData::Light {
                level: self.light_level.unwrap_or(0),
                color: self.light_color.unwrap_or(0),
            },
            ConditionType::Outfit => ConditionData::Outfit {
                look_type: self.look_type.unwrap_or(0),
                look_type_ex: self.look_type_ex.unwrap_or(0),
            },
            ConditionType::Regeneration => ConditionData::Regeneration {
                health_gain: self.health_gain.unwrap_or(0),
                health_ticks_ms: self.health_ticks_ms.unwrap_or(0),
                mana_gain: self.mana_gain.unwrap_or(0),
                mana_ticks_ms: self.mana_ticks_ms.unwrap_or(0),
                health_elapsed_ms: 0,
                mana_elapsed_ms: 0,
            },
            ConditionType::Invisible
            | ConditionType::ManaShield
            | ConditionType::Infight
            | ConditionType::Drunk
            | ConditionType::Muted
            | ConditionType::ChannelMutedTicks
            | ConditionType::YellTicks
            | ConditionType::Pz => ConditionData::Generic { ticks: self.ticks },
            // DoTs / attributes: keep a timer so they expire; damage payload may be incomplete.
            _ => ConditionData::Generic { ticks: self.ticks },
        };
        Some(ActiveCondition {
            id: self.id,
            sub_id: self.sub_id,
            ctype: self.ctype,
            data,
            timer_rounds_left: rounds,
            skill_count: 0,
            skill_max_count: 0,
            non_lethal: self.non_lethal,
            full_player_damage: false,
        })
    }
}

fn rearm_loaded_skill_timer(cond: &mut ActiveCondition) {
    use crate::skill_timer::{
        STRONG_HASTE_SPEED_MIN, SkillTimerTriple, SkillTimers, light_timer,
        reconstruct_from_remaining,
    };
    let timers = SkillTimers::classic_772();
    let remaining = cond.skill_timer().remaining_process_ticks();
    let timer = match cond.ctype {
        ConditionType::Haste => {
            let speed = match cond.data {
                ConditionData::Speed { flat_delta } => flat_delta,
                _ => 0,
            };
            let triple = if speed >= STRONG_HASTE_SPEED_MIN {
                timers.strong_haste
            } else {
                timers.haste
            };
            reconstruct_from_remaining(remaining, triple)
        }
        ConditionType::Paralyze => reconstruct_from_remaining(remaining, timers.paralyze),
        ConditionType::ManaShield => reconstruct_from_remaining(remaining, timers.mana_shield),
        ConditionType::Invisible => reconstruct_from_remaining(remaining, timers.invisible),
        ConditionType::Light => {
            let level = match cond.data {
                ConditionData::Light { level, .. } => level,
                _ => 6,
            };
            let lit = light_timer(level, &timers);
            reconstruct_from_remaining(
                remaining,
                SkillTimerTriple::new(lit.cycle, lit.count, lit.max_count),
            )
        }
        _ => return,
    };
    cond.set_skill_timer(timer);
    if let ConditionData::Light { level, .. } = &mut cond.data {
        *level = timer.cycle.max(0) as u8;
    }
}

/// Deserialize — TFS `IOLoginData::loadPlayer` conditions PropStream loop.
#[allow(clippy::while_let_loop)] // PropStream: `break` on header/payload errors, not only `read_u8` EOF.
pub fn deserialize_conditions(blob: &[u8]) -> Vec<ActiveCondition> {
    if blob.is_empty() {
        return Vec::new();
    }
    let mut stream = PropStream::new(blob);
    let mut out = Vec::new();
    loop {
        // `Condition::createCondition(PropStream)` — header must start with TYPE.
        let Ok(attr) = stream.read_u8() else {
            break;
        };
        if attr != CONDITIONATTR_TYPE {
            break;
        }
        let Ok(type_flag) = stream.read_u32() else {
            break;
        };
        let Ok(attr) = stream.read_u8() else {
            break;
        };
        if attr != CONDITIONATTR_ID {
            break;
        }
        let Ok(id) = stream.read_u32() else {
            break;
        };
        let Ok(attr) = stream.read_u8() else {
            break;
        };
        if attr != CONDITIONATTR_TICKS {
            break;
        }
        let Ok(ticks_u) = stream.read_u32() else {
            break;
        };
        let Ok(attr) = stream.read_u8() else {
            break;
        };
        if attr != CONDITIONATTR_ISBUFF {
            break;
        }
        let Ok(_buff) = stream.read_u8() else {
            break;
        };
        let Ok(attr) = stream.read_u8() else {
            break;
        };
        if attr != CONDITIONATTR_SUBID {
            break;
        }
        let Ok(sub_id) = stream.read_u32() else {
            break;
        };
        let Ok(attr) = stream.read_u8() else {
            break;
        };
        if attr != CONDITIONATTR_ISAGGRESSIVE {
            break;
        }
        let Ok(_agg) = stream.read_u8() else {
            break;
        };

        let mut partial = PartialCond {
            ctype: condition_type_from_lua(type_flag as i32),
            id,
            ticks: ticks_u as i32,
            sub_id,
            speed_delta: None,
            light_level: None,
            light_color: None,
            look_type: None,
            look_type_ex: None,
            health_gain: None,
            health_ticks_ms: None,
            mana_gain: None,
            mana_ticks_ms: None,
            spell_buff: None,
            non_lethal: false,
            dot: None,
        };

        // `Condition::unserialize` until END — may re-read TYPE/ID/TICKS from serialize.
        loop {
            let Ok(a) = stream.read_u8() else {
                break;
            };
            if a == CONDITIONATTR_END {
                break;
            }
            match a {
                CONDITIONATTR_TYPE => {
                    if let Ok(v) = stream.read_u32() {
                        partial.ctype = condition_type_from_lua(v as i32);
                    } else {
                        break;
                    }
                }
                CONDITIONATTR_ID => {
                    if let Ok(v) = stream.read_u32() {
                        partial.id = v;
                    } else {
                        break;
                    }
                }
                CONDITIONATTR_TICKS => {
                    if let Ok(v) = stream.read_u32() {
                        partial.ticks = v as i32;
                    } else {
                        break;
                    }
                }
                CONDITIONATTR_ISBUFF | CONDITIONATTR_ISAGGRESSIVE => {
                    if stream.read_u8().is_err() {
                        break;
                    }
                }
                CONDITIONATTR_SUBID => {
                    if let Ok(v) = stream.read_u32() {
                        partial.sub_id = v;
                    } else {
                        break;
                    }
                }
                CONDITIONATTR_SPEEDDELTA => {
                    if let Ok(v) = stream.read_i32() {
                        partial.speed_delta = Some(v);
                    } else {
                        break;
                    }
                }
                CONDITIONATTR_FORMULA_MINA
                | CONDITIONATTR_FORMULA_MINB
                | CONDITIONATTR_FORMULA_MAXA
                | CONDITIONATTR_FORMULA_MAXB => {
                    if stream.read_f32().is_err() {
                        break;
                    }
                }
                CONDITIONATTR_LIGHTCOLOR => {
                    if let Ok(v) = stream.read_i32() {
                        partial.light_color = Some(v.clamp(0, 255) as u8);
                    } else {
                        break;
                    }
                }
                CONDITIONATTR_LIGHTLEVEL => {
                    if let Ok(v) = stream.read_i32() {
                        partial.light_level = Some(v.clamp(0, 255) as u8);
                    } else {
                        break;
                    }
                }
                CONDITIONATTR_LIGHTTICKS | CONDITIONATTR_LIGHTINTERVAL => {
                    if stream.read_i32().is_err() {
                        break;
                    }
                }
                CONDITIONATTR_OUTFIT => {
                    let Ok(look_type) = stream.read_u16() else {
                        break;
                    };
                    let Ok(look_type_ex) = stream.read_u16() else {
                        break;
                    };
                    let _ = stream.read_u16(); // mount
                    let _ = stream.read_u8();
                    let _ = stream.read_u8();
                    let _ = stream.read_u8();
                    let _ = stream.read_u8();
                    let _ = stream.read_u8();
                    let _ = stream.read_u8(); // struct padding
                    partial.look_type = Some(i32::from(look_type));
                    partial.look_type_ex = Some(look_type_ex);
                }
                CONDITIONATTR_SPELLBUFF => {
                    let Some(b) = read_spell_buff(&mut stream) else {
                        break;
                    };
                    partial.spell_buff = Some(b);
                }
                CONDITIONATTR_DOT => {
                    let Some(d) = read_dot(&mut stream) else {
                        break;
                    };
                    partial.dot = Some(d);
                }
                CONDITIONATTR_NONLETHAL => {
                    let Ok(v) = stream.read_u8() else {
                        break;
                    };
                    partial.non_lethal = v != 0;
                }
                CONDITIONATTR_HEALTHTICKS => {
                    if let Ok(v) = stream.read_u32() {
                        partial.health_ticks_ms = Some(v);
                    } else {
                        break;
                    }
                }
                CONDITIONATTR_HEALTHGAIN => {
                    if let Ok(v) = stream.read_u32() {
                        partial.health_gain = Some(v as i32);
                    } else {
                        break;
                    }
                }
                CONDITIONATTR_MANATICKS => {
                    if let Ok(v) = stream.read_u32() {
                        partial.mana_ticks_ms = Some(v);
                    } else {
                        break;
                    }
                }
                CONDITIONATTR_MANAGAIN => {
                    if let Ok(v) = stream.read_u32() {
                        partial.mana_gain = Some(v as i32);
                    } else {
                        break;
                    }
                }
                _ => {
                    // Unknown attr — abort this condition rather than desync the stream.
                    tracing::warn!(attr = a, "condition blob: skipping unknown attr");
                    break;
                }
            }
        }

        let exact_timer = partial.dot.is_some();
        if let Some(mut active) = partial.into_active() {
            if !exact_timer {
                rearm_loaded_skill_timer(&mut active);
            }
            out.push(active);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_mana_shield_haste_invis() {
        let conds = vec![
            ActiveCondition {
                id: 0,
                sub_id: 0,
                ctype: ConditionType::ManaShield,
                data: ConditionData::Generic { ticks: 200_000 },
                timer_rounds_left: Some(200),
                skill_count: 0,
                skill_max_count: 0,
                non_lethal: false,
                full_player_damage: false,
            },
            ActiveCondition {
                id: 0,
                sub_id: 0,
                ctype: ConditionType::Haste,
                data: ConditionData::Speed { flat_delta: 60 },
                timer_rounds_left: Some(30),
                skill_count: 0,
                skill_max_count: 0,
                non_lethal: false,
                full_player_damage: false,
            },
            ActiveCondition {
                id: 0,
                sub_id: 0,
                ctype: ConditionType::Invisible,
                data: ConditionData::Generic { ticks: 200_000 },
                timer_rounds_left: Some(200),
                skill_count: 0,
                skill_max_count: 0,
                non_lethal: false,
                full_player_damage: false,
            },
        ];
        let blob = serialize_conditions(&conds, 0);
        assert!(!blob.is_empty());
        let loaded = deserialize_conditions(&blob);
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[0].ctype, ConditionType::ManaShield);
        assert_eq!(loaded[0].timer_rounds_left, Some(1));
        assert_eq!(loaded[0].skill_max_count, 200);
        assert_eq!(loaded[1].ctype, ConditionType::Haste);
        assert_eq!(loaded[1].data, ConditionData::Speed { flat_delta: 60 });
        assert_eq!(loaded[1].timer_rounds_left, Some(2));
        assert_eq!(loaded[1].skill_max_count, 10);
        assert_eq!(loaded[2].ctype, ConditionType::Invisible);
        assert_eq!(loaded[2].timer_rounds_left, Some(1));
        assert_eq!(loaded[2].skill_max_count, 200);
    }

    #[test]
    fn spell_buffs_and_skill_potions_survive_a_relog() {
        let stance = SpellBuff {
            skills: [0, 0, 0, 0, 30, -40, 0],
            speed: -120,
            flags: crate::condition::BUFF_STRENGTHENED | crate::condition::BUFF_NO_SUPPORT_SPELLS,
            ..SpellBuff::default()
        }
        .condition(crate::spell::buff_840::SUB_PALADIN_STANCE, 10, 5_000);
        let mut potion = SpellBuff {
            skills: [0, 3, 3, 3, 0, 0, 0],
            regen_hp: 20,
            regen_interval: 2,
            regen_countdown: 1,
            ..SpellBuff::default()
        }
        .condition(crate::spell::buff_840::SUB_SKILL_BOOST, 600, 5_000);
        if let ConditionData::SpellBuff(b) = &mut potion.data {
            b.ends_ms = u64::MAX;
        }
        // Saved 4 s into the stance, at server time 9000.
        let mut saved_stance = stance;
        saved_stance.timer_rounds_left = Some(6);
        let blob = serialize_conditions(&[saved_stance.clone(), potion.clone()], 9_000);
        let mut loaded = deserialize_conditions(&blob);
        // A new server clock at 100.
        rebase_loaded_buffs(&mut loaded, 100);
        assert_eq!(loaded.len(), 2);
        let mut want_stance = saved_stance;
        if let ConditionData::SpellBuff(b) = &mut want_stance.data {
            b.ends_ms = 100 + 6_000;
        }
        assert_eq!(loaded[0], want_stance);
        assert_eq!(loaded[1], potion);
    }

    #[test]
    fn the_non_lethal_mark_is_saved_with_its_condition() {
        let mut fire = ActiveCondition::new(
            0,
            0,
            ConditionType::Fire,
            ConditionData::Generic { ticks: 0 },
            Some(5),
        );
        fire.non_lethal = true;
        let loaded = deserialize_conditions(&serialize_conditions(&[fire], 0));
        assert_eq!(loaded.len(), 1);
        assert!(loaded[0].non_lethal);
        // Unmarked conditions keep the TFS layout (no extra attribute).
        let plain = ActiveCondition::new(
            0,
            0,
            ConditionType::Fire,
            ConditionData::Generic { ticks: 0 },
            Some(5),
        );
        let blob = serialize_conditions(&[plain], 0);
        assert!(!deserialize_conditions(&blob)[0].non_lethal);
        assert!(!blob.contains(&CONDITIONATTR_NONLETHAL));
        let mut poison = ActiveCondition::new(
            0,
            0,
            ConditionType::Poison,
            ConditionData::Damage {
                total_rank: 40,
                factor_percent: 50,
            },
            None,
        )
        .with_skill_timer(3, 3);
        poison.non_lethal = true;
        // 7.72 saves the poison with the character (`TSkill::Save`, `crplayer.c:1249`):
        // its pool, countdown, interval and drain rate come back exactly.
        let loaded = deserialize_conditions(&serialize_conditions(&[poison.clone()], 0));
        assert_eq!(loaded, vec![poison]);
    }

    /// Fire and energy as combat arms them (`idle_stimulus/damage.rs`): a timer-only
    /// condition with `Cycle` Events left. A relog keeps the Events, not seconds of them.
    #[test]
    fn fire_and_energy_timers_resume_exactly_after_a_relog() {
        for ctype in [ConditionType::Fire, ConditionType::Energy] {
            let dot =
                ActiveCondition::new(0, 0, ctype, ConditionData::Generic { ticks: 0 }, Some(6))
                    .with_skill_timer(5, 8);
            let loaded =
                deserialize_conditions(&serialize_conditions(std::slice::from_ref(&dot), 0));
            assert_eq!(loaded, vec![dot], "{ctype:?}");
        }
    }

    #[test]
    fn damage_over_time_resumes_exactly_after_a_relog() {
        for ctype in [
            ConditionType::Fire,
            ConditionType::Energy,
            ConditionType::Freezing,
            ConditionType::Dazzled,
            ConditionType::Cursed,
        ] {
            let mut dot = ActiveCondition::new(
                0,
                0,
                ctype,
                ConditionData::Damage {
                    total_rank: 20,
                    factor_percent: 0,
                },
                Some(7),
            );
            dot.skill_count = 4;
            dot.skill_max_count = 8;
            let loaded = deserialize_conditions(&serialize_conditions(&[dot.clone()], 0));
            assert_eq!(loaded, vec![dot], "{ctype:?}");
        }
    }

    #[test]
    fn skips_zero_timer() {
        let conds = vec![ActiveCondition {
            id: 0,
            sub_id: 0,
            ctype: ConditionType::ManaShield,
            data: ConditionData::Generic { ticks: 0 },
            timer_rounds_left: Some(0),
            skill_count: 0,
            skill_max_count: 0,
            non_lethal: false,
            full_player_damage: false,
        }];
        assert!(serialize_conditions(&conds, 0).is_empty());
    }
}
