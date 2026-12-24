//! The rules a spell or rune file can name instead of writing `onCastSpell`:
//! `spell:rule("haste", { speed = 30, seconds = 33 })`.
//!
//! The server knows how each rule works (the order of the checks, the rolls and the effects of
//! 7.72); the file gives the numbers. `docs/SPELLS.md` lists the rules and their settings.

use std::collections::BTreeMap;

use tfs_rust_common::enums::CombatType;

/// A value of a rule's settings table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleValue {
    Int(i64),
    Bool(bool),
    Text(String),
}

/// One harmful hit (7.72 `Combat` and `MassCombat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamageRule {
    /// `ComputeDamage(Actor, SpellNr, Damage, Variation)`: `base` plus or minus `variation`,
    /// then scaled by level and magic level.
    pub base: i32,
    pub variation: i32,
    /// A low level never brings the damage below `base`.
    pub min_multiplier: bool,
    /// `None`: a creature must stand on the square. `Some(r)`: everything in the circle.
    pub radius: Option<usize>,
    /// `CONST_ME_*` (wire value).
    pub effect: u8,
    /// `CONST_ANI_*` (wire value).
    pub animation: u8,
    pub damage_type: CombatType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Fire,
    Poison,
    Energy,
    MagicWall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldRule {
    /// One field.
    Single(FieldKind),
    /// The target square and this many squares to each side of it.
    Wall(FieldKind, i32),
    /// A circle.
    Mass(FieldKind, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HasteRule {
    /// Percent of the caster's own speed.
    pub speed: i32,
    pub seconds: i32,
    /// Taken off the speed the client shows. `None`: `speed.hasteOffsets` of the formula file.
    pub offset: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParalyzeRule {
    /// Percent of its own speed the target loses.
    pub speed: i32,
    pub seconds: i32,
    pub soul: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealFriendRule {
    /// `heal` plus or minus `variation`, then scaled by level and magic level.
    Roll { heal: i32, variation: i32 },
    /// 8.1: a fifth of the level, and `min` to `max` hit points per magic level.
    PerMagicLevel { min: i32, max: i32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StanceSlot {
    Knight,
    Paladin,
}

/// The 8.4 buffs on the caster (Blood Rage, Protector, Sharpshooter, Swift Foot). A new one
/// takes the place of the running one of the same slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StanceRule {
    pub slot: StanceSlot,
    pub seconds: i32,
    /// Percent added to the melee skill of the weapon in hand.
    pub weapon_skill: i32,
    pub shielding: i32,
    pub distance: i32,
    /// Percent of the caster's own speed, more or less.
    pub speed: i32,
    pub no_attack: bool,
    pub no_spells: bool,
    pub no_support_spells: bool,
    pub no_block: bool,
}

/// The 8.4 party spells: every party member close by gets the bonus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartyRule {
    /// `ceil(X * 0.9^(X-1) * mana)` for X members.
    pub mana: u32,
    pub seconds: i32,
    /// Fist, club, sword and axe.
    pub melee: i32,
    pub distance: i32,
    pub shielding: i32,
    pub magic: i32,
    /// Hit points every `health_interval` seconds.
    pub health: i32,
    pub health_interval: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpellRule {
    Damage(DamageRule),
    Field(FieldRule),
    DestroyField,
    CurePoison,
    Chameleon {
        seconds: i32,
    },
    Paralyze(ParalyzeRule),
    Convince {
        max_summons: u32,
    },
    /// Runes: the corpse on the square used on. Spells: those in the circle.
    RaiseDead {
        monster: String,
        radius: Option<usize>,
    },
    Desintegrate,
    Haste(HasteRule),
    HealFriend(HealFriendRule),
    Challenge {
        radius: usize,
    },
    Summon {
        max_summons: u32,
    },
    Illusion {
        seconds: i32,
    },
    MagicRope,
    Levitate,
    CancelInvisibility {
        radius: usize,
    },
    Stance(StanceRule),
    Party(PartyRule),
    /// Only a check before the mana is spent; `onCastSpell` does the rest.
    FindPerson,
    EnchantStaff,
    WildGrowth,
}

/// The largest circle the server has the squares of.
const MAX_RADIUS: i64 = 7;
/// A day: longer than any spell, and short enough for the timers.
const MAX_SECONDS: i64 = 86_400;

struct Settings {
    rule: String,
    values: BTreeMap<String, RuleValue>,
}

impl Settings {
    fn int(
        &mut self,
        name: &str,
        range: std::ops::RangeInclusive<i64>,
    ) -> Result<Option<i32>, String> {
        let value = match self.values.remove(name) {
            None => return Ok(None),
            Some(RuleValue::Int(value)) => value,
            Some(_) => return Err(format!("{}: {name} must be a whole number", self.rule)),
        };
        if !range.contains(&value) {
            let (min, max) = range.into_inner();
            return Err(format!(
                "{}: {name} = {value} is not between {min} and {max}",
                self.rule
            ));
        }
        Ok(Some(value as i32))
    }

    fn need(&mut self, name: &str, range: std::ops::RangeInclusive<i64>) -> Result<i32, String> {
        self.int(name, range)?
            .ok_or_else(|| format!("{}: {name} is missing", self.rule))
    }

    fn seconds(&mut self) -> Result<i32, String> {
        self.need("seconds", 1..=MAX_SECONDS)
    }

    fn radius(&mut self) -> Result<Option<usize>, String> {
        Ok(self.int("radius", 0..=MAX_RADIUS)?.map(|r| r as usize))
    }

    fn need_radius(&mut self) -> Result<usize, String> {
        Ok(self.need("radius", 0..=MAX_RADIUS)? as usize)
    }

    fn flag(&mut self, name: &str) -> Result<bool, String> {
        match self.values.remove(name) {
            None => Ok(false),
            Some(RuleValue::Bool(value)) => Ok(value),
            Some(_) => Err(format!("{}: {name} must be true or false", self.rule)),
        }
    }

    fn text(&mut self, name: &str) -> Result<String, String> {
        match self.values.remove(name) {
            None => Err(format!("{}: {name} is missing", self.rule)),
            Some(RuleValue::Text(value)) => Ok(value),
            Some(_) => Err(format!("{}: {name} must be a text", self.rule)),
        }
    }

    fn damage(&mut self) -> Result<DamageRule, String> {
        let base = self.need("damage", 0..=1_000_000)?;
        let bits = self.need("type", 1..=i64::from(i32::MAX))?;
        let plain = u32::try_from(bits)
            .ok()
            .filter(|b| b.is_power_of_two())
            .and_then(|b| u8::try_from(b.trailing_zeros()).ok())
            .and_then(|v| CombatType::try_from(v).ok())
            .ok_or_else(|| format!("{}: type must be one of COMBAT_*", self.rule))?;
        let damage_type = match (plain, self.flag("overTime")?) {
            (CombatType::Healing | CombatType::Undefined, _) => {
                return Err(format!("{}: type must be a kind of damage", self.rule));
            }
            (plain, false) => plain,
            (CombatType::Fire, true) => CombatType::FirePeriodic,
            (CombatType::Earth, true) => CombatType::PoisonPeriodic,
            (CombatType::Energy, true) => CombatType::EnergyPeriodic,
            _ => {
                return Err(format!(
                    "{}: overTime is for fire, earth and energy damage",
                    self.rule
                ));
            }
        };
        Ok(DamageRule {
            base,
            variation: self.int("variation", 0..=1_000_000)?.unwrap_or(0),
            min_multiplier: self.flag("minMultiplier")?,
            radius: self.radius()?,
            effect: self.int("effect", 0..=255)?.unwrap_or(0) as u8,
            animation: self.int("shoot", 0..=255)?.unwrap_or(0) as u8,
            damage_type,
        })
    }

    fn field(&mut self) -> Result<FieldRule, String> {
        let kind = match self.text("field")?.as_str() {
            "fire" => FieldKind::Fire,
            "poison" => FieldKind::Poison,
            "energy" => FieldKind::Energy,
            "magicwall" => FieldKind::MagicWall,
            other => {
                return Err(format!(
                    "{}: field = \"{other}\" is not fire, poison, energy or magicwall",
                    self.rule
                ));
            }
        };
        match (self.int("wall", 1..=MAX_RADIUS)?, self.radius()?) {
            (None, None) => Ok(FieldRule::Single(kind)),
            (Some(width), None) => Ok(FieldRule::Wall(kind, width)),
            (None, Some(radius)) => Ok(FieldRule::Mass(kind, radius)),
            _ => Err(format!("{}: give wall or radius, not both", self.rule)),
        }
    }

    fn heal_friend(&mut self) -> Result<HealFriendRule, String> {
        if let Some(min) = self.int("magicMin", 0..=100_000)? {
            let max = self.need("magicMax", i64::from(min)..=100_000)?;
            return Ok(HealFriendRule::PerMagicLevel { min, max });
        }
        Ok(HealFriendRule::Roll {
            heal: self.need("heal", 0..=1_000_000)?,
            variation: self.int("variation", 0..=1_000_000)?.unwrap_or(0),
        })
    }

    fn stance(&mut self) -> Result<StanceRule, String> {
        let slot = match self.text("slot")?.as_str() {
            "knight" => StanceSlot::Knight,
            "paladin" => StanceSlot::Paladin,
            other => {
                return Err(format!(
                    "{}: slot = \"{other}\" is not knight or paladin",
                    self.rule
                ));
            }
        };
        let percent = -100..=1000;
        Ok(StanceRule {
            slot,
            seconds: self.seconds()?,
            weapon_skill: self.int("weaponSkill", percent.clone())?.unwrap_or(0),
            shielding: self.int("shielding", percent.clone())?.unwrap_or(0),
            distance: self.int("distance", percent.clone())?.unwrap_or(0),
            speed: self.int("speed", percent)?.unwrap_or(0),
            no_attack: self.flag("noAttack")?,
            no_spells: self.flag("noSpells")?,
            no_support_spells: self.flag("noSupportSpells")?,
            no_block: self.flag("noBlock")?,
        })
    }

    fn party(&mut self) -> Result<PartyRule, String> {
        let points = -100..=100;
        Ok(PartyRule {
            mana: self.need("mana", 0..=100_000)? as u32,
            seconds: self.seconds()?,
            melee: self.int("melee", points.clone())?.unwrap_or(0),
            distance: self.int("distance", points.clone())?.unwrap_or(0),
            shielding: self.int("shielding", points.clone())?.unwrap_or(0),
            magic: self.int("magic", points)?.unwrap_or(0),
            health: self.int("health", 0..=100_000)?.unwrap_or(0),
            health_interval: self.int("healthInterval", 1..=MAX_SECONDS)?.unwrap_or(1),
        })
    }
}

impl SpellRule {
    /// The rule `name` with the settings of the file. `Err` says what is wrong with them.
    pub fn parse(name: &str, values: BTreeMap<String, RuleValue>) -> Result<Self, String> {
        let mut s = Settings {
            rule: format!("rule \"{name}\""),
            values,
        };
        let rule = match name {
            "damage" => Self::Damage(s.damage()?),
            "field" => Self::Field(s.field()?),
            "destroyField" => Self::DestroyField,
            "curePoison" => Self::CurePoison,
            "chameleon" => Self::Chameleon {
                seconds: s.seconds()?,
            },
            "paralyze" => Self::Paralyze(ParalyzeRule {
                speed: s.need("speed", 1..=1000)?,
                seconds: s.seconds()?,
                soul: s.int("soul", 0..=1000)?.unwrap_or(0),
            }),
            "convince" => Self::Convince {
                max_summons: s.need("maxSummons", 0..=1000)? as u32,
            },
            "raiseDead" => Self::RaiseDead {
                monster: s.text("monster")?,
                radius: s.radius()?,
            },
            "desintegrate" => Self::Desintegrate,
            "haste" => Self::Haste(HasteRule {
                speed: s.need("speed", 0..=1000)?,
                seconds: s.seconds()?,
                offset: s.int("offset", 0..=1000)?,
            }),
            "healFriend" => Self::HealFriend(s.heal_friend()?),
            "challenge" => Self::Challenge {
                radius: s.need_radius()?,
            },
            "summon" => Self::Summon {
                max_summons: s.need("maxSummons", 0..=1000)? as u32,
            },
            "illusion" => Self::Illusion {
                seconds: s.seconds()?,
            },
            "magicRope" => Self::MagicRope,
            "levitate" => Self::Levitate,
            "cancelInvisibility" => Self::CancelInvisibility {
                radius: s.need_radius()?,
            },
            "stance" => Self::Stance(s.stance()?),
            "party" => Self::Party(s.party()?),
            "findPerson" => Self::FindPerson,
            "enchantStaff" => Self::EnchantStaff,
            "wildGrowth" => Self::WildGrowth,
            _ => return Err(format!("there is no {}", s.rule)),
        };
        if let Some(unknown) = s.values.keys().next() {
            return Err(format!("{} has no setting {unknown}", s.rule));
        }
        Ok(rule)
    }

    /// The rule only checks something first; the spell itself is the file's `onCastSpell`.
    pub fn only_checks(&self) -> bool {
        matches!(
            self,
            Self::FindPerson | Self::EnchantStaff | Self::WildGrowth
        )
    }

    /// Whether the rule can stand in this file: a rune (used on a square) or a spoken spell.
    pub fn check_place(&self, rune: bool) -> Result<(), &'static str> {
        match self {
            Self::Damage(d) if !rune && d.radius.is_none() => {
                Err("a spoken spell with the damage rule needs a radius")
            }
            Self::RaiseDead { radius, .. } if rune == radius.is_some() => {
                Err("the raiseDead rule has a radius in a spoken spell and none in a rune")
            }
            Self::Damage(_) | Self::RaiseDead { .. } => Ok(()),
            Self::Field(_)
            | Self::DestroyField
            | Self::CurePoison
            | Self::Chameleon { .. }
            | Self::Paralyze(_)
            | Self::Convince { .. }
            | Self::Desintegrate => rune.then_some(()).ok_or("this rule is for runes"),
            _ => (!rune)
                .then_some(())
                .ok_or("this rule is for spoken spells"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(name: &str, values: &[(&str, RuleValue)]) -> Result<SpellRule, String> {
        let values = values.iter().map(|(k, v)| ((*k).to_string(), v.clone()));
        SpellRule::parse(name, values.collect())
    }

    use RuleValue::{Bool, Int, Text};

    #[test]
    fn a_rule_takes_its_numbers_from_the_file() {
        assert_eq!(
            parse("haste", &[("speed", Int(30)), ("seconds", Int(33))]),
            Ok(SpellRule::Haste(HasteRule {
                speed: 30,
                seconds: 33,
                offset: None,
            }))
        );
        let soulfire = parse(
            "damage",
            &[
                ("damage", Int(120)),
                ("type", Int(8)),
                ("overTime", Bool(true)),
            ],
        );
        let Ok(SpellRule::Damage(soulfire)) = soulfire else {
            panic!("{soulfire:?}");
        };
        assert_eq!(soulfire.damage_type, CombatType::FirePeriodic);
        assert_eq!((soulfire.base, soulfire.variation), (120, 0));
        assert_eq!(
            parse("field", &[("field", Text("fire".into())), ("wall", Int(2))]),
            Ok(SpellRule::Field(FieldRule::Wall(FieldKind::Fire, 2)))
        );
    }

    #[test]
    fn a_mistake_in_a_rule_is_named() {
        for (rule, values, message) in [
            (
                "healFriend",
                vec![("magicMin", Int(14)), ("magicMax", Int(10))],
                "rule \"healFriend\": magicMax = 10 is not between 14 and 100000",
            ),
            (
                "healFriend",
                vec![("magicMin", Int(1)), ("magicMax", Int(2)), ("heal", Int(3))],
                "rule \"healFriend\" has no setting heal",
            ),
            ("hast", vec![], "there is no rule \"hast\""),
            (
                "haste",
                vec![("speed", Int(30))],
                "rule \"haste\": seconds is missing",
            ),
            (
                "illusion",
                vec![("seconds", Int(200)), ("second", Int(1))],
                "rule \"illusion\" has no setting second",
            ),
            (
                "challenge",
                vec![("radius", Text("two".into()))],
                "rule \"challenge\": radius must be a whole number",
            ),
            (
                "challenge",
                vec![("radius", Int(8))],
                "rule \"challenge\": radius = 8 is not between 0 and 7",
            ),
            (
                "damage",
                vec![
                    ("damage", Int(1)),
                    ("type", Int(1)),
                    ("overTime", Bool(true)),
                ],
                "rule \"damage\": overTime is for fire, earth and energy damage",
            ),
        ] {
            assert_eq!(parse(rule, &values), Err(message.to_string()));
        }
    }

    #[test]
    fn a_rule_knows_where_it_belongs() {
        assert!(SpellRule::MagicRope.check_place(false).is_ok());
        assert!(SpellRule::MagicRope.check_place(true).is_err());
        assert!(SpellRule::DestroyField.check_place(false).is_err());
        let raise = |radius| SpellRule::RaiseDead {
            monster: "skeleton".into(),
            radius,
        };
        assert!(raise(None).check_place(true).is_ok());
        assert!(raise(Some(4)).check_place(false).is_ok());
        assert!(raise(None).check_place(false).is_err());
    }
}
