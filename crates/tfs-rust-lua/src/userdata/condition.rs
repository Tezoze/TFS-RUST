//! `Condition` userdata for Lua — replaces the no-op soul stub.
//!
//! C++ reference: `luascript.cpp` `luaCreateCondition` / `Condition::setParameter`
//! / `Condition::setTicks` — `condition.cpp` / `condition.h`.
//!
//! LUA-4 §1.6: a `ConditionBuilder` accumulates condition fields and is
//! consumed by `player:addCondition(condition)` / `combat:addCondition` into
//! [`crate::lua_mutation::ConditionApplySpec`]. The `setTicks` / `setParameter`
//! methods keep `data/events/scripts/player.lua`'s `soulCondition` loading
//! unchanged (regression guard — §4.1).

use mlua::{Lua, UserData, UserDataMethods, Value};

use crate::lua_mutation::ConditionApplySpec;

/// Condition parameter constants — mirrors `enums.h:135-195`.
/// Kept here (not in `constants.rs`) because they're only used by the
/// `setParameter` dispatch in this file.
const CONDITION_PARAM_TICKS: i32 = 2; // enums.h:136
const CONDITION_PARAM_HEALTHGAIN: i32 = 4; // enums.h:138
const CONDITION_PARAM_HEALTHTICKS: i32 = 5; // enums.h:139
const CONDITION_PARAM_MANAGAIN: i32 = 6; // enums.h:140
const CONDITION_PARAM_MANATICKS: i32 = 7; // enums.h:141
const CONDITION_PARAM_DELAYED: i32 = 8; // enums.h:142
const CONDITION_PARAM_SPEED: i32 = 9; // enums.h:143
const CONDITION_PARAM_LIGHT_LEVEL: i32 = 10; // enums.h:144
const CONDITION_PARAM_LIGHT_COLOR: i32 = 11; // enums.h:145
const CONDITION_PARAM_SOULGAIN: i32 = 12; // enums.h:146
const CONDITION_PARAM_SOULTICKS: i32 = 13; // enums.h:147
const CONDITION_PARAM_MINVALUE: i32 = 14; // enums.h:148
const CONDITION_PARAM_MAXVALUE: i32 = 15; // enums.h:149
const CONDITION_PARAM_STARTVALUE: i32 = 16; // enums.h:150
const CONDITION_PARAM_TICKINTERVAL: i32 = 17; // enums.h:151
const CONDITION_PARAM_FORCEUPDATE: i32 = 18; // enums.h:152
const CONDITION_PARAM_SKILL_MELEE: i32 = 19; // enums.h:153
const CONDITION_PARAM_SKILL_FIST: i32 = 20; // enums.h:154
const CONDITION_PARAM_SKILL_CLUB: i32 = 21; // enums.h:155
const CONDITION_PARAM_SKILL_SWORD: i32 = 22; // enums.h:156
const CONDITION_PARAM_SKILL_AXE: i32 = 23; // enums.h:157
const CONDITION_PARAM_SKILL_DISTANCE: i32 = 24; // enums.h:158
const CONDITION_PARAM_SKILL_SHIELD: i32 = 25; // enums.h:159
const CONDITION_PARAM_SKILL_FISHING: i32 = 26; // enums.h:160
const CONDITION_PARAM_STAT_MAGICPOINTS: i32 = 30; // enums.h:164
const CONDITION_PARAM_PERIODICDAMAGE: i32 = 35; // enums.h:169
const CONDITION_PARAM_BUFF_SPELL: i32 = 44; // enums.h:178
const CONDITION_PARAM_SUBID: i32 = 45; // enums.h:179
const CONDITION_PARAM_CYCLE: i32 = 56; // enums.h:190
const CONDITION_PARAM_COUNT: i32 = 58; // enums.h:192
const CONDITION_PARAM_MAX_COUNT: i32 = 59; // enums.h:193
const CONDITION_PARAM_OWNERGUID: i32 = 60; // enums.h:194

/// Lua-facing `Condition(type, id)` builder — accumulates condition fields
/// before `player:addCondition(condition)` consumes them.
///
/// `ctype` is the 772 bit-flag value (e.g. `CONDITION_CHANNELMUTEDTICKS = 1<<15`);
/// the core applier maps it to the Rust `ConditionType` enum. `cond_id` is
/// `CONDITIONID_DEFAULT` (-1) for non-equipment conditions.
#[derive(Clone, Debug, Default)]
pub struct ConditionBuilder {
    pub ctype: i32,
    pub cond_id: i32,
    pub sub_id: u32,
    pub ticks: i32,
    /// `CONDITION_PARAM_SPEED` — speed modifier (paralyze/haste).
    pub speed: i32,
    /// `CONDITION_PARAM_LIGHT_LEVEL` / `LIGHT_COLOR` — light condition params.
    pub light_level: i32,
    pub light_color: i32,
    /// `CONDITION_PARAM_PERIODICDAMAGE` — damage per tick (fire/poison/energy DoT).
    pub periodic_damage: i32,
    /// `CONDITION_PARAM_STARTVALUE` / `MINVALUE` / `MAXVALUE` — damage list bounds.
    pub start_value: i32,
    pub min_value: i32,
    pub max_value: i32,
    /// `CONDITION_PARAM_TICKINTERVAL` — delay between damage ticks (ms).
    pub tick_interval: i32,
    /// `CONDITION_PARAM_DELAYED` — whether damage is delayed (fire/poison).
    pub delayed: bool,
    /// `CONDITION_PARAM_FORCEUPDATE` — force condition refresh on re-apply.
    pub force_update: bool,
    /// `CONDITION_PARAM_HEALTHGAIN` / `HEALTHTICKS` — regen condition params.
    pub health_gain: i32,
    pub health_ticks: i32,
    /// `CONDITION_PARAM_MANAGAIN` / `MANATICKS` — mana regen condition params.
    pub mana_gain: i32,
    pub mana_ticks: i32,
    /// 772-specific DoT cycle params (soulfire_rune.lua, poison_storm.lua).
    pub cycle: i32,
    pub count: i32,
    pub max_count: i32,
    pub owner_guid: i32,
    /// `condition:setOutfit` — lookType from the outfit table (illusion/chameleon).
    pub look_type: i32,
    /// `condition:setOutfit` — item look (`lookTypeEx`).
    pub look_type_ex: i32,
    /// `CONDITION_PARAM_SKILL_*` — flat change per combat skill (fist, club, sword, axe,
    /// distance, shielding, fishing), for `CONDITION_ATTRIBUTES`.
    pub skills: [i32; 7],
    /// `CONDITION_PARAM_STAT_MAGICPOINTS` — magic levels added.
    pub magic_points: i32,
    /// `CONDITION_PARAM_BUFF_SPELL` — shows the "strengthened" icon.
    pub buff: bool,
}

impl ConditionBuilder {
    pub fn new(ctype: i32, cond_id: i32) -> Self {
        Self {
            ctype,
            cond_id,
            ..Default::default()
        }
    }

    /// Snapshot builder fields for the Lua→core mutation / combat-execute seam.
    /// PC-3a Phases 2–3: core maps this to `ActiveCondition`.
    pub fn to_apply_spec(&self) -> ConditionApplySpec {
        ConditionApplySpec {
            ctype: self.ctype,
            cond_id: self.cond_id,
            sub_id: self.sub_id,
            ticks: self.ticks,
            speed: self.speed,
            light_level: self.light_level,
            light_color: self.light_color,
            cycle: self.cycle,
            count: self.count,
            max_count: self.max_count,
            look_type: self.look_type,
            look_type_ex: self.look_type_ex,
            health_gain: self.health_gain,
            health_ticks: self.health_ticks,
            mana_gain: self.mana_gain,
            mana_ticks: self.mana_ticks,
            owner_guid: self.owner_guid,
            skills: self.skills,
            magic_points: self.magic_points,
            buff: self.buff,
        }
    }

    /// `Condition::setTicks` — `condition.h`. Sets the condition duration in ms.
    pub fn set_ticks(&mut self, ticks: i32) {
        self.ticks = ticks;
    }

    /// `Condition::setParameter` — `condition.cpp`. Dispatches on the
    /// `CONDITION_PARAM_*` constant. Unknown params are silently ignored
    /// (matching C++ `default: break`).
    pub fn set_parameter(&mut self, param: i32, value: i32) {
        match param {
            CONDITION_PARAM_TICKS => self.ticks = value,
            CONDITION_PARAM_SUBID => self.sub_id = value as u32,
            CONDITION_PARAM_SPEED => self.speed = value,
            CONDITION_PARAM_LIGHT_LEVEL => self.light_level = value,
            CONDITION_PARAM_LIGHT_COLOR => self.light_color = value,
            CONDITION_PARAM_PERIODICDAMAGE => self.periodic_damage = value,
            CONDITION_PARAM_MINVALUE => self.min_value = value,
            CONDITION_PARAM_MAXVALUE => self.max_value = value,
            CONDITION_PARAM_STARTVALUE => self.start_value = value,
            CONDITION_PARAM_TICKINTERVAL => self.tick_interval = value,
            CONDITION_PARAM_DELAYED => self.delayed = value != 0,
            CONDITION_PARAM_FORCEUPDATE => self.force_update = value != 0,
            CONDITION_PARAM_HEALTHGAIN => self.health_gain = value,
            CONDITION_PARAM_HEALTHTICKS => self.health_ticks = value,
            CONDITION_PARAM_MANAGAIN => self.mana_gain = value,
            CONDITION_PARAM_MANATICKS => self.mana_ticks = value,
            CONDITION_PARAM_CYCLE => self.cycle = value,
            CONDITION_PARAM_COUNT => self.count = value,
            CONDITION_PARAM_MAX_COUNT => self.max_count = value,
            CONDITION_PARAM_OWNERGUID => self.owner_guid = value,
            // TFS `ConditionAttributes::setParam`: melee is club, sword and axe.
            CONDITION_PARAM_SKILL_MELEE => {
                self.skills[1] = value;
                self.skills[2] = value;
                self.skills[3] = value;
            }
            CONDITION_PARAM_SKILL_FIST => self.skills[0] = value,
            CONDITION_PARAM_SKILL_CLUB => self.skills[1] = value,
            CONDITION_PARAM_SKILL_SWORD => self.skills[2] = value,
            CONDITION_PARAM_SKILL_AXE => self.skills[3] = value,
            CONDITION_PARAM_SKILL_DISTANCE => self.skills[4] = value,
            CONDITION_PARAM_SKILL_SHIELD => self.skills[5] = value,
            CONDITION_PARAM_SKILL_FISHING => self.skills[6] = value,
            CONDITION_PARAM_STAT_MAGICPOINTS => self.magic_points = value,
            CONDITION_PARAM_BUFF_SPELL => self.buff = value != 0,
            // Soul params are accepted but not consumed by the channel-mute
            // path — they exist so `player.lua`'s `soulCondition` loads.
            CONDITION_PARAM_SOULGAIN | CONDITION_PARAM_SOULTICKS => {}
            _ => {}
        }
    }
}

pub fn register_condition_metatable(lua: &Lua) -> Result<(), mlua::Error> {
    lua.register_userdata_type::<ConditionBuilder>(|_registry| {})
}

impl UserData for ConditionBuilder {
    fn register(registry: &mut mlua::UserDataRegistry<Self>) {
        crate::class_registry::register_with_recording(registry, "Condition");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // `condition:setTicks(ticks)` — `Condition::setTicks` (`condition.h`).
        // Used by `player.lua`'s `soulCondition` build.
        methods.add_method_mut("setTicks", |_, this, ticks: i32| {
            this.set_ticks(ticks);
            Ok(())
        });

        // `condition:setParameter(param, value)` — `Condition::setParameter`
        // (`condition.cpp`). Delegates to `ConditionBuilder::set_parameter`
        // which dispatches on the `CONDITION_PARAM_*` constant.
        // C++ `luaConditionSetParameter` (`luascript.cpp:12107-12111`) accepts
        // both boolean and integer values — booleans are coerced to 0/1.
        methods.add_method_mut("setParameter", |_, this, (param, value): (i32, Value)| {
            let v = match value {
                Value::Boolean(b) => {
                    if b {
                        1
                    } else {
                        0
                    }
                }
                Value::Integer(n) => n as i32,
                Value::Number(n) => n as i32,
                _ => {
                    return Err(mlua::Error::runtime(
                        "condition:setParameter: value must be boolean or integer",
                    ));
                }
            };
            this.set_parameter(param, v);
            Ok(true)
        });

        // `condition:setOutfit(outfitTable)` — `Condition::setOutfit`
        // (`condition.cpp`). Used by chameleon_rune.lua and creature_illusion.lua.
        // Stores `lookType` (or `lookTypeEx` as fallback) for `ConditionData::Outfit`.
        // TFS `luaConditionSetOutfit`: an outfit table, or `(lookTypeEx, lookType, ...)`.
        methods.add_method_mut(
            "setOutfit",
            |_, this, (outfit, look_type): (mlua::Value, Option<i32>)| {
                match outfit {
                    mlua::Value::Table(t) => {
                        this.look_type = t.get::<Option<i32>>("lookType")?.unwrap_or(0);
                        this.look_type_ex = t.get::<Option<i32>>("lookTypeEx")?.unwrap_or(0);
                    }
                    other => {
                        this.look_type_ex = match other {
                            mlua::Value::Integer(n) => n as i32,
                            mlua::Value::Number(n) => n as i32,
                            _ => 0,
                        };
                        this.look_type = look_type.unwrap_or(0);
                    }
                }
                Ok(true)
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_apply_spec_preserves_light_and_speed() {
        let mut b = ConditionBuilder::new(256, -1); // CONDITION_LIGHT
        b.set_parameter(CONDITION_PARAM_LIGHT_LEVEL, 6);
        b.set_parameter(CONDITION_PARAM_TICKS, 370_000);
        let spec = b.to_apply_spec();
        assert_eq!(spec.light_level, 6);
        assert_eq!(spec.ticks, 370_000);

        let mut haste = ConditionBuilder::new(16, -1); // CONDITION_HASTE
        haste.set_parameter(CONDITION_PARAM_SPEED, 30);
        haste.set_parameter(CONDITION_PARAM_TICKS, 30_000);
        let hs = haste.to_apply_spec();
        assert_eq!(hs.speed, 30);
        assert_eq!(hs.ticks, 30_000);
    }

    #[test]
    fn every_skill_parameter_raises_its_skill() {
        let mut b = ConditionBuilder::new(1024, -1); // CONDITION_ATTRIBUTES
        for (n, param) in (CONDITION_PARAM_SKILL_FIST..=CONDITION_PARAM_SKILL_FISHING).enumerate() {
            if param != CONDITION_PARAM_SKILL_MELEE {
                b.set_parameter(param, 10 + n as i32);
            }
        }
        assert_eq!(b.to_apply_spec().skills[6], b.skills[6]);
        assert!(b.skills.iter().all(|&skill| skill >= 10), "{:?}", b.skills);
    }

    #[test]
    fn to_apply_spec_preserves_poison_cycle() {
        let mut b = ConditionBuilder::new(1, -1); // CONDITION_POISON
        b.set_parameter(CONDITION_PARAM_CYCLE, 40);
        b.set_parameter(CONDITION_PARAM_COUNT, 3);
        b.set_parameter(CONDITION_PARAM_MAX_COUNT, 3);
        let spec = b.to_apply_spec();
        assert_eq!(spec.cycle, 40);
        assert_eq!(spec.count, 3);
        assert_eq!(spec.max_count, 3);
    }
}
