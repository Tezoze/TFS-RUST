//! `Guild` userdata and the player guild reads (`!buyhouse` guild-hall gate).
//!
//! C++ reference: `luascript.cpp` `luaPlayerGetGuild` / `luaPlayerGetGuildLevel` /
//! `luaGuildGetId` / `luaGuildGetName`. Guild data is the login snapshot
//! (`guild_membership` + `guilds` + `guild_ranks`).

use mlua::{MetaMethod, UserData, UserDataMethods, Value};

use crate::context::{CreatureRef, current_ctx};

/// The guild a player belonged to at login.
#[derive(Clone, Debug)]
pub struct GuildRef {
    pub id: u32,
    pub name: String,
}

pub fn register_guild_metatable(lua: &mlua::Lua) -> Result<(), mlua::Error> {
    lua.register_userdata_type::<GuildRef>(|_registry| {})
}

impl UserData for GuildRef {
    fn register(registry: &mut mlua::UserDataRegistry<Self>) {
        crate::class_registry::register_with_recording(registry, "Guild");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("getId", |_, this, ()| Ok(this.id));
        methods.add_method("getName", |_, this, ()| Ok(this.name.clone()));

        // Players in the game who had this guild at their login.
        methods.add_method("getMembersOnline", |_, this, ()| {
            let ids = current_ctx(|ctx| ctx.get_guild_members_online(this.id)).unwrap_or_default();
            Ok(ids.into_iter().map(CreatureRef).collect::<Vec<_>>())
        });

        methods.add_meta_method(MetaMethod::Index, |lua, _this, key: mlua::LuaString| {
            crate::class_registry::class_index_lookup(
                lua,
                crate::class_registry::GUILD_INDEX_CHAIN,
                key,
            )
        });
    }
}

/// `player:getGuild()` (nil when guildless) and `player:getGuildLevel()` (nil when guildless).
pub(super) fn add_player_guild_methods<M: UserDataMethods<CreatureRef>>(methods: &mut M) {
    methods.add_method("getGuild", |lua, this, ()| {
        match current_ctx(|ctx| ctx.get_player_guild(this.0)).flatten() {
            Some(guild) => Ok(Value::UserData(lua.create_userdata(GuildRef {
                id: guild.id,
                name: guild.name,
            })?)),
            None => Ok(Value::Nil),
        }
    });

    methods.add_method("getGuildLevel", |_, this, ()| {
        Ok(current_ctx(|ctx| ctx.get_player_guild(this.0).map(|g| g.level)).flatten())
    });
}

#[cfg(test)]
mod tests {
    use crate::context::{CreatureRef, with_lua_context};
    use mlua::Lua;
    use tfs_rust_common::{
        ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptItemId, ScriptItemRef,
        ScriptPlayerGuild,
    };

    const MEMBER: ScriptCreatureId = 1;
    const LONER: ScriptCreatureId = 2;

    struct GuildCtx;

    impl ScriptContext for GuildCtx {
        fn get_creature(&self, id: ScriptCreatureId) -> Option<ScriptCreatureData> {
            (id == MEMBER || id == LONER).then(|| ScriptCreatureData {
                name: "P".into(),
                guid: id as u32,
            })
        }

        fn get_item(&self, _id: ScriptItemId) -> Option<ScriptItemRef> {
            None
        }

        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }

        fn get_player_guild(&self, id: ScriptCreatureId) -> Option<ScriptPlayerGuild> {
            (id == MEMBER).then(|| ScriptPlayerGuild {
                id: 7,
                name: "Red Rose".into(),
                level: 3,
            })
        }
    }

    fn eval<T: mlua::FromLuaMulti>(cid: ScriptCreatureId, src: &str) -> T {
        let lua = Lua::new();
        super::register_guild_metatable(&lua).expect("guild metatable");
        let ctx = GuildCtx;
        with_lua_context(&ctx, || {
            lua.globals()
                .set("p", CreatureRef(cid))
                .expect("set player");
            lua.load(src).eval().expect("eval")
        })
    }

    #[test]
    fn guildless_player_has_no_guild_or_level() {
        let (guild, level): (Option<mlua::AnyUserData>, Option<u8>) =
            eval(LONER, "return p:getGuild(), p:getGuildLevel()");
        assert!(guild.is_none());
        assert!(level.is_none());
    }

    #[test]
    fn member_sees_guild_name_id_and_rank_level() {
        let (name, id, level): (String, u32, u8) = eval(
            MEMBER,
            "local g = p:getGuild() return g:getName(), g:getId(), p:getGuildLevel()",
        );
        assert_eq!(name, "Red Rose");
        assert_eq!(id, 7);
        assert_eq!(level, 3);
    }
}
