//! Player methods the GM talkactions and `data/lib/core/player.lua` lean on:
//! experience, base skill levels, whole-level skill changes, account type
//! and private messages. TFS `luascript.cpp` names each one.

use mlua::{UserDataMethods, Value};

use crate::context::CreatureRef;
use crate::lua_mutation::{
    call_lua_add_skill_levels, call_lua_change_experience, call_lua_gm_spell,
    call_lua_send_private_message, call_lua_set_account_type,
};

/// 772 `SpeakClasses` private message (`const.h:65`): TFS's default
/// `TALKTYPE_PRIVATE_FROM` for `sendPrivateMessage`.
const TALKTYPE_PRIVATE: u8 = 4;
/// TFS `SKILL_MAGLEVEL` (`enums.h`), as `Player.addSkill` passes it.
const SKILL_MAGLEVEL: i32 = 7;

fn read<R>(f: impl FnOnce(&dyn crate::context::LuaContext) -> Option<R>) -> Option<R> {
    crate::context::current_ctx(f).flatten()
}

pub(super) fn add_progress_and_admin_methods<M: UserDataMethods<CreatureRef>>(methods: &mut M) {
    // `luaPlayerGetExperience`.
    methods.add_method("getExperience", |_, this, ()| {
        Ok(read(|ctx| ctx.get_player_experience(this.0)))
    });

    // `luaPlayerAddExperience(experience[, sendText = false])`.
    methods.add_method(
        "addExperience",
        |_, this, (amount, send_text): (i64, Option<bool>)| {
            change_experience(this.0, amount, false, send_text.unwrap_or(false))
        },
    );

    // `luaPlayerRemoveExperience(experience[, sendText = false])`.
    methods.add_method(
        "removeExperience",
        |_, this, (amount, send_text): (i64, Option<bool>)| {
            change_experience(this.0, amount, true, send_text.unwrap_or(false))
        },
    );

    // `luaPlayerGetSkillLevel(skillType)` — base level, no equipment.
    methods.add_method("getSkillLevel", |_, this, skill: i32| {
        Ok(read(|ctx| ctx.get_player_base_skill(this.0, skill)))
    });

    // `luaPlayerGetBaseMagicLevel`.
    methods.add_method("getBaseMagicLevel", |_, this, ()| {
        Ok(read(|ctx| ctx.get_player_magic_level(this.0)))
    });

    // `Player.addSkillLevel` / `Player.addMagicLevel` (`data/lib/core/player.lua`).
    // TFS sums `Vocation::getReqSkillTries` in Lua; here the server's own skill
    // curve (772 `TSkillProbe`) moves the skill by whole levels.
    methods.add_method("addSkillLevel", |_, this, (skill, levels): (i32, i32)| {
        call_lua_add_skill_levels(this.0, skill, levels).map_err(mlua::Error::runtime)
    });
    methods.add_method("addMagicLevel", |_, this, levels: i32| {
        call_lua_add_skill_levels(this.0, SKILL_MAGLEVEL, levels).map_err(mlua::Error::runtime)
    });

    // 7.72 gamemaster spells (`magic.cc` `CharacterRightSpell`), run natively so the
    // talkaction scripts only choose words and gating:
    // `player:gmTeleport(param[, markPosition])` = `al ani para` (`Teleport`),
    // `player:gmTeleportToPlayer(name)` = `al ani sio para` (`TeleportToCreature`),
    // `player:gmLevitate("up"|"down")` = `al ani hur para` (`MagicClimbing`).
    methods.add_method(
        "gmTeleport",
        |_, this, (param, mark): (String, Option<Value>)| {
            let mark = match mark {
                Some(Value::UserData(ud)) => {
                    let p = ud.borrow::<crate::userdata::position::PositionRef>()?;
                    Some((p.x, p.y, p.z))
                }
                Some(Value::Table(t)) => Some((t.get("x")?, t.get("y")?, t.get("z")?)),
                _ => None,
            };
            call_lua_gm_spell(this.0, 0, &param, mark).map_err(mlua::Error::runtime)
        },
    );
    methods.add_method("gmTeleportToPlayer", |_, this, name: String| {
        call_lua_gm_spell(this.0, 1, &name, None).map_err(mlua::Error::runtime)
    });
    methods.add_method("gmLevitate", |_, this, direction: String| {
        call_lua_gm_spell(this.0, 2, &direction, None).map_err(mlua::Error::runtime)
    });

    // `luaPlayerSetAccountType(accountType)`.
    methods.add_method("setAccountType", |_, this, account_type: u8| {
        call_lua_set_account_type(this.0, account_type).map_err(mlua::Error::runtime)
    });

    // `luaPlayerSendPrivateMessage(speaker, text[, type])`.
    methods.add_method(
        "sendPrivateMessage",
        |_, this, (speaker, text, talk_type): (Value, String, Option<u8>)| {
            let speaker = match speaker {
                Value::UserData(ud) => Some(ud.borrow::<CreatureRef>()?.0),
                _ => None,
            };
            call_lua_send_private_message(
                this.0,
                speaker,
                text,
                talk_type.unwrap_or(TALKTYPE_PRIVATE),
            )
            .map_err(mlua::Error::runtime)
        },
    );
}

fn change_experience(
    creature_id: u64,
    amount: i64,
    remove: bool,
    send_text: bool,
) -> mlua::Result<bool> {
    // TFS takes an `int64_t`; a negative amount flips the direction.
    let (amount, remove) = if amount < 0 {
        (amount.unsigned_abs(), !remove)
    } else {
        (amount as u64, remove)
    };
    call_lua_change_experience(creature_id, amount, remove, send_text).map_err(mlua::Error::runtime)
}
