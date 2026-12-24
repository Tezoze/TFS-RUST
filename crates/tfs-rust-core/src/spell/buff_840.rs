//! 8.4 buff spells (Christmas Update 2008): the `stance` and `party` rules of a spell file.
//!
//! The files' values are TibiaWiki as it was during 8.60 (the last revision before 2010-08-23):
//!
//! - Blood Rage (`utito tempo`, rev 263001): the melee skill of the weapon in hand (fist
//!   without one) +35 % for 10 seconds.
//! - Protector (`utamo tempo`, rev 264550): shielding to 220 % for 10 seconds; no attacks and
//!   no spells meanwhile.
//! - Sharpshooter (`utito tempo san`, rev 298512): distance x 1.5 for 10 seconds; speed -70 %,
//!   no healing, support or supply spells and no blocking meanwhile.
//! - Swift Foot (`utamo tempo san`, rev 277916): speed +80 % for 10 seconds; no attacks and
//!   no attack spells meanwhile.
//! - Blood Rage / Protector and Sharpshooter / Swift Foot cannot be active together: each
//!   pair shares one slot, the newer cast replaces the other.
//! - Train Party (`utito mas sio`, rev 277942): fist, club, sword, axe and distance +3;
//!   Protect Party (`utamo mas sio`, rev 257717): shielding +3; Enchant Party
//!   (`utori mas sio`, rev 257721): magic level +1; Heal Party (`utura mas sio`, rev 317222):
//!   20 hit points every 2 seconds. Each lasts 2 minutes on every party member (caster
//!   included) on the 37 squares around the caster and needs one other member there.
//!   Mana: `ceil(X * 0.9^(X-1) * base)` for X members; Heal Party's base 120 is on its page,
//!   the other three pages only say "varies" (TFS bases 60, 90 and 120).
//!
//! The skill potions (8.0) add their buffs through Lua `Condition(CONDITION_ATTRIBUTES)`,
//! which shares the party buffs' slot ([`SUB_SKILL_BOOST`]).

use tfs_rust_common::Position;
use tfs_rust_common::enums::ConditionType;
use tfs_rust_content::spell_rule::{PartyRule, StanceRule, StanceSlot};

use crate::condition::{
    BUFF_NO_ATTACK, BUFF_NO_SPELLS, BUFF_NO_SUPPORT_SPELLS, BUFF_STRENGTHENED, ConditionData,
    SpellBuff,
};
use crate::creature::{CreatureKind, speed_mdact};
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player::combat::SkillNr;
use crate::return_value::ReturnValue;

/// Party buffs and skill potions: one slot, the newest replaces the others.
pub(crate) const SUB_SKILL_BOOST: u32 = 0x0840_0001;
/// Knight stances: Blood Rage / Protector.
pub(crate) const SUB_KNIGHT_STANCE: u32 = 0x0840_0002;
/// Paladin stances: Sharpshooter / Swift Foot.
pub(crate) const SUB_PALADIN_STANCE: u32 = 0x0840_0003;
/// Heal Party.
pub(crate) const SUB_HEAL_PARTY: u32 = 0x0840_0004;

const EFFECT_MAGIC_BLUE: u8 = 13;
const EFFECT_MAGIC_GREEN: u8 = 15;

/// Party spell mana for `members` affected players, the caster included: `ceil(X *
/// 0.9^(X-1) * base)` (TibiaWiki "Heal Party" rev 317222: 216 for 2, 350 for 4, 465 for 10).
pub(crate) fn party_spell_mana(base: u32, members: usize) -> u32 {
    let x = members.max(1) as f64;
    (x * 0.9f64.powf(x - 1.0) * f64::from(base)).ceil() as u32
}

/// The 37 squares of a party spell: up to 3 away, without the corners of the 7x7 square.
fn in_party_area(center: Position, pos: Position) -> bool {
    if center.z != pos.z {
        return false;
    }
    let dx = (i32::from(center.x) - i32::from(pos.x)).abs();
    let dy = (i32::from(center.y) - i32::from(pos.y)).abs();
    dx <= 3 && dy <= 3 && dx + dy <= 4
}

impl GameWorld {
    /// The caster's party members (the caster first) standing in the party spell area.
    fn party_buff_targets(&self, cid: CreatureId) -> Vec<CreatureId> {
        let Some(center) = self.creatures.get(cid).map(|k| k.position()) else {
            return Vec::new();
        };
        let Some(party) = self
            .player_party_id(cid)
            .and_then(|id| self.parties.get(&id))
        else {
            return Vec::new();
        };
        let mut out = vec![cid];
        for &member in &party.members {
            if member == cid {
                continue;
            }
            let near = self.creatures.get(member).is_some_and(|k| {
                matches!(k, CreatureKind::Player(_))
                    && k.base().health > 0
                    && in_party_area(center, k.position())
            });
            if near {
                out.push(member);
            }
        }
        out
    }

    /// Before the mana is spent: a party spell needs another member in range, and costs by the
    /// number of members.
    pub(crate) fn party_precheck(&self, cid: CreatureId, base: u32) -> Result<u32, ReturnValue> {
        let members = self.party_buff_targets(cid).len();
        if members < 2 {
            return Err(ReturnValue::NoPartyMembersInRange);
        }
        Ok(party_spell_mana(base, members))
    }

    /// Whether a running buff forbids this spell or rune: Protector all of them, Swift Foot
    /// the aggressive ones, Sharpshooter the others.
    pub(crate) fn spell_buff_blocks(&self, cid: CreatureId, aggressive: bool) -> bool {
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        let flags = p.buff_flags(self.clock.server_ms);
        if flags & BUFF_NO_SPELLS != 0 {
            return true;
        }
        if aggressive {
            flags & BUFF_NO_ATTACK != 0
        } else {
            flags & BUFF_NO_SUPPORT_SPELLS != 0
        }
    }

    /// A buff on the caster: percentages of the caster's own skills and speed.
    pub(crate) fn cast_stance(&mut self, cid: CreatureId, stance: &StanceRule) -> bool {
        let now = self.clock.server_ms;
        let Some((pos, go_act)) = self
            .creatures
            .get(cid)
            .map(|k| (k.position(), k.base().base_speed))
        else {
            return false;
        };
        let weapon = match SkillNr::from_weapon_type(self.player_get_weapon_type(cid)) {
            s @ (SkillNr::Club | SkillNr::Sword | SkillNr::Axe) => s,
            _ => SkillNr::Fist,
        };
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        // More speed is a haste like any other; less is part of the buff.
        let hastes = stance.speed > 0;
        let mut b = SpellBuff::default();
        for (skill, percent) in [
            (weapon, stance.weapon_skill),
            (SkillNr::Shielding, stance.shielding),
            (SkillNr::Distance, stance.distance),
        ] {
            if percent != 0 {
                b.skills[skill.try_index()] = p.skill_act(skill) * percent / 100;
            }
        }
        if stance.no_block {
            // "They cannot block attacks": no shielding while it lasts.
            let own = p.buff_skill(SkillNr::Shielding.try_index());
            b.skills[SkillNr::Shielding.try_index()] = -(p.skill_level(SkillNr::Shielding) - own);
        }
        if stance.speed < 0 {
            b.speed = -speed_mdact(go_act, -stance.speed);
        }
        let strengthens = stance.weapon_skill > 0 || stance.shielding > 0 || stance.distance > 0;
        for (on, flag) in [
            (strengthens, BUFF_STRENGTHENED),
            (stance.no_attack, BUFF_NO_ATTACK),
            (stance.no_spells, BUFF_NO_SPELLS),
            (stance.no_support_spells, BUFF_NO_SUPPORT_SPELLS),
        ] {
            if on {
                b.flags |= flag;
            }
        }
        let sub = match stance.slot {
            StanceSlot::Knight => SUB_KNIGHT_STANCE,
            StanceSlot::Paladin => SUB_PALADIN_STANCE,
        };
        // Sharpshooter ends a running Swift Foot, haste included.
        let ends_haste = !hastes && sub == SUB_PALADIN_STANCE && self.swift_foot_running(cid);
        crate::combat::apply_condition(
            &mut self.creatures,
            cid,
            b.condition(sub, stance.seconds, now),
        );
        if ends_haste && let Some(kind) = self.creatures.get_mut(cid) {
            kind.base_mut()
                .active_conditions
                .retain(|c| c.ctype != ConditionType::Haste);
        }
        self.spell_buff_changed(cid);
        if hastes {
            let timer = crate::skill_timer::speed_timer(stance.seconds);
            self.apply_go_strength(
                cid,
                speed_mdact(go_act, stance.speed),
                timer.cycle,
                timer.count,
            );
        } else {
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_GREEN);
        }
        true
    }

    /// A buff on every party member in range.
    pub(crate) fn cast_party_buff(&mut self, cid: CreatureId, party: &PartyRule) -> bool {
        let now = self.clock.server_ms;
        let Some(pos) = self.creatures.get(cid).map(|k| k.position()) else {
            return false;
        };
        let targets = self.party_buff_targets(cid);
        if targets.len() < 2 {
            return false;
        }
        let mut b = SpellBuff {
            flags: BUFF_STRENGTHENED,
            magic: party.magic,
            ..SpellBuff::default()
        };
        for (skill, points) in [
            (SkillNr::Fist, party.melee),
            (SkillNr::Club, party.melee),
            (SkillNr::Sword, party.melee),
            (SkillNr::Axe, party.melee),
            (SkillNr::Distance, party.distance),
            (SkillNr::Shielding, party.shielding),
        ] {
            b.skills[skill.try_index()] = points;
        }
        let sub = if party.health > 0 {
            b.regen_hp = party.health;
            b.regen_interval = party.health_interval;
            b.regen_countdown = party.health_interval;
            SUB_HEAL_PARTY
        } else {
            SUB_SKILL_BOOST
        };
        for target in targets {
            crate::combat::apply_condition(
                &mut self.creatures,
                target,
                b.clone().condition(sub, party.seconds, now),
            );
            self.spell_buff_changed(target);
        }
        for dy in -3i32..=3 {
            for dx in -3i32..=3 {
                let (Ok(x), Ok(y)) = (
                    u16::try_from(i32::from(pos.x) + dx),
                    u16::try_from(i32::from(pos.y) + dy),
                ) else {
                    continue;
                };
                let square = Position::new(x, y, pos.z);
                if in_party_area(pos, square) {
                    self.broadcast_magic_effect(square, EFFECT_MAGIC_BLUE);
                }
            }
        }
        true
    }

    fn swift_foot_running(&self, cid: CreatureId) -> bool {
        self.creatures.get(cid).is_some_and(|k| {
            k.base().active_conditions.iter().any(|c| {
                c.sub_id == SUB_PALADIN_STANCE
                    && c.skill_effect_active()
                    && matches!(&c.data, ConditionData::SpellBuff(b) if b.flags & BUFF_NO_ATTACK != 0)
            })
        })
    }

    /// Heal Party's tick: the hit points come only while the player is fed.
    pub(crate) fn spell_buff_regen(&mut self, cid: CreatureId, hp: i32) {
        let fed = self
            .creatures
            .player(cid)
            .is_some_and(|p| p.food_remaining > 0 && p.base.health > 0);
        if fed {
            let _ = self.add_health(cid, hp);
        }
    }

    /// A buff started or ended: skills, stats, icons and speed go out again.
    pub(crate) fn spell_buff_changed(&mut self, cid: CreatureId) {
        if let Some(kind) = self.creatures.get_mut(cid) {
            Self::recompute_speed_from_conditions(kind.base_mut());
        }
        if self.creatures.player(cid).is_some() {
            self.send_player_skills(cid);
            self.send_player_stats(cid);
            self.send_player_icons(cid);
        }
        self.announce_creature_speed(cid);
    }
}

#[cfg(test)]
#[path = "buff_840_tests.rs"]
mod tests;
