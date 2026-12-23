//! Player methods for mana, capacity, skills, money, spells, blessings, fight settings and
//! channels. TFS `luascript.cpp` names each one.
//!
//! For a creature that is gone or no player they return `nil` or `false`.

use mlua::UserDataMethods;
use tfs_rust_common::ScriptPlayerStat;

use super::creature_state::{read, saturating_i32};
use crate::context::{CreatureRef, current_ctx};
use crate::lua_mutation::{
    call_player_add_money, call_player_forget_spell, call_player_learn_spell,
    call_player_open_channel, call_player_save, call_player_set_blessing, call_player_set_capacity,
    call_player_set_max_mana,
};

pub(super) fn add_player_state_methods<M: UserDataMethods<CreatureRef>>(methods: &mut M) {
    for (name, stat) in [
        ("getMaxMana", ScriptPlayerStat::MaxMana),
        ("getManaSpent", ScriptPlayerStat::ManaSpent),
        ("getMaxSoul", ScriptPlayerStat::MaxSoul),
        ("getFightMode", ScriptPlayerStat::FightMode),
    ] {
        methods.add_method(name, move |_, this, ()| {
            Ok(read(|ctx| ctx.get_player_stat(this.0, stat)))
        });
    }
    for (name, stat) in [
        ("hasChaseMode", ScriptPlayerStat::ChaseMode),
        ("hasSecureMode", ScriptPlayerStat::SecureMode),
    ] {
        methods.add_method(name, move |_, this, ()| {
            Ok(read(|ctx| ctx.get_player_stat(this.0, stat)) == Some(1))
        });
    }

    methods.add_method("setMaxMana", |_, this, max_mana: i64| {
        call_player_set_max_mana(this.0, saturating_i32(max_mana)).map_err(mlua::Error::runtime)
    });
    // Hundredths of an ounce, like `getCapacity`.
    methods.add_method("setCapacity", |_, this, capacity: i64| {
        call_player_set_capacity(this.0, saturating_i32(capacity)).map_err(mlua::Error::runtime)
    });

    // Skills 0 to 6; 7 is the magic level.
    methods.add_method("getSkillTries", |_, this, skill: i32| {
        Ok(read(|ctx| ctx.get_player_skill_tries(this.0, skill)))
    });
    methods.add_method("getSkillPercent", |_, this, skill: i32| {
        Ok(read(|ctx| ctx.get_player_skill_percent(this.0, skill)))
    });

    methods.add_method("addMoney", |_, this, amount: i64| {
        let Ok(amount) = i32::try_from(amount) else {
            return Ok(false);
        };
        call_player_add_money(this.0, amount).map_err(mlua::Error::runtime)
    });
    methods.add_method("save", |_, this, ()| {
        call_player_save(this.0).map_err(mlua::Error::runtime)
    });

    methods.add_method("learnSpell", |_, this, name: String| {
        call_player_learn_spell(this.0, &name).map_err(mlua::Error::runtime)
    });
    methods.add_method("forgetSpell", |_, this, name: String| {
        call_player_forget_spell(this.0, &name).map_err(mlua::Error::runtime)
    });
    methods.add_method("canLearnSpell", |_, this, name: String| {
        Ok(current_ctx(|ctx| ctx.player_can_learn_spell(this.0, &name)).unwrap_or(false))
    });

    // 1 shielding, 2 embrace, 3 suns, 4 spark, 5 solitude, 6 twist of fate.
    methods.add_method("hasBlessing", |_, this, index: i32| {
        Ok(current_ctx(|ctx| ctx.player_has_blessing(this.0, index)).unwrap_or(false))
    });
    methods.add_method("addBlessing", |_, this, index: i32| {
        call_player_set_blessing(this.0, index, true).map_err(mlua::Error::runtime)
    });
    methods.add_method("removeBlessing", |_, this, index: i32| {
        call_player_set_blessing(this.0, index, false).map_err(mlua::Error::runtime)
    });

    // Runs the channel's `canJoin` and `onJoin`: do not call it from those for the same channel.
    methods.add_method("openChannel", |_, this, channel_id: i64| {
        let Ok(channel_id) = u16::try_from(channel_id) else {
            return Ok(false);
        };
        call_player_open_channel(this.0, channel_id).map_err(mlua::Error::runtime)
    });
}
