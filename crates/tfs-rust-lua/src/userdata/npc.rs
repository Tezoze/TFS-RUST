//! `Npc` userdata — typed creature id for NPC Lua callbacks (NPC-7).
//!
//! Domain: TFS-style `Npc` methods (`luascript.cpp` / `NpcScriptInterface`).
//! Callbacks receive [`NpcRef`]; no implicit global current-NPC state.

use mlua::{MetaMethod, ObjectLike, UserData, UserDataMethods};

use crate::context::{CreatureData, CreatureRef, LuaContext};
use crate::lua_mutation::{
    call_creature_move_to_tile, call_lua_npc_end_conversation, call_lua_npc_say,
    call_lua_npc_set_focus, call_lua_npc_set_speech_bubble, call_npc_set_master_pos,
};
use crate::userdata::position::PositionRef;

/// Typed NPC handle passed into custom / lifecycle callbacks.
#[derive(Clone, Copy, Debug)]
pub struct NpcRef(pub crate::context::CreatureId);

fn with_ctx<F, R>(f: F) -> Result<R, mlua::Error>
where
    F: FnOnce(&dyn LuaContext) -> Result<R, mlua::Error>,
{
    crate::context::current_ctx(|ctx| f(ctx))
        .ok_or_else(|| mlua::Error::runtime("LuaContext not set"))
        .and_then(|r| r)
}

/// Run a `Creature` method on this NPC, so `npc` shares the creature methods' code.
fn creature_method(
    lua: &mlua::Lua,
    id: crate::context::CreatureId,
    name: &str,
    args: mlua::MultiValue,
) -> mlua::Result<mlua::MultiValue> {
    lua.create_userdata(CreatureRef(id))?
        .call_method(name, args)
}

/// Register `NpcRef` userdata type (methods attached via `UserData`).
pub fn register_npc_metatable(lua: &mlua::Lua) -> Result<(), mlua::Error> {
    lua.register_userdata_type::<NpcRef>(|_registry| {})
}

impl UserData for NpcRef {
    fn register(registry: &mut mlua::UserDataRegistry<Self>) {
        crate::class_registry::register_with_recording(registry, "Npc");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("getId", |_, this, ()| {
            Ok(crate::lua_creature_id::to_lua(this.0))
        });

        methods.add_method("getName", |_, this, ()| {
            with_ctx(|ctx| {
                ctx.get_creature(this.0)
                    .map(|c: CreatureData| c.name)
                    .ok_or_else(|| mlua::Error::runtime("npc not found"))
            })
        });

        methods.add_method("getParameter", |_, this, key: String| {
            with_ctx(|ctx| Ok(ctx.get_npc_parameter(this.0, &key)))
        });

        methods.add_method("getPosition", |lua, this, ()| {
            with_ctx(|ctx| {
                let pos = ctx
                    .get_player_position(this.0)
                    .ok_or_else(|| mlua::Error::runtime("npc not found"))?;
                lua.create_userdata(PositionRef {
                    x: pos.x,
                    y: pos.y,
                    z: pos.z,
                })
            })
        });

        methods.add_method("isInTalkRange", |_, this, player: mlua::AnyUserData| {
            let player_id = if let Ok(p) = player.borrow::<CreatureRef>() {
                p.0
            } else {
                return Err(mlua::Error::runtime(
                    "isInTalkRange: expected Player/Creature userdata",
                ));
            };
            with_ctx(|ctx| Ok(ctx.npc_is_in_talk_range(this.0, player_id)))
        });

        methods.add_method_mut(
            "setMasterPos",
            |_, this, (pos, radius): (mlua::Value, Option<u16>)| {
                let (x, y, z) = match pos {
                    mlua::Value::UserData(ud) => {
                        let p = ud.borrow::<PositionRef>()?;
                        (p.x, p.y, p.z)
                    }
                    mlua::Value::Table(t) => {
                        let x: i64 = t.get("x").or_else(|_| t.get(1))?;
                        let y: i64 = t.get("y").or_else(|_| t.get(2))?;
                        let z: i64 = t.get("z").or_else(|_| t.get(3))?;
                        (x as u16, y as u16, z as u8)
                    }
                    _ => {
                        return Err(mlua::Error::runtime("setMasterPos: expected Position"));
                    }
                };
                call_npc_set_master_pos(this.0, x, y, z, radius).map_err(mlua::Error::runtime)
            },
        );

        methods.add_method_mut("say", |_, this, text: String| {
            call_lua_npc_say(this.0, &text).map_err(mlua::Error::runtime)?;
            Ok(())
        });

        methods.add_method_mut("setFocus", |_, this, player: Option<mlua::AnyUserData>| {
            let player_id = match player {
                None => None,
                Some(ud) => {
                    let cref = ud.borrow::<CreatureRef>().map_err(|_| {
                        mlua::Error::runtime("setFocus: expected Player userdata or nil")
                    })?;
                    Some(cref.0)
                }
            };
            call_lua_npc_set_focus(this.0, player_id).map_err(mlua::Error::runtime)?;
            Ok(())
        });

        // Creature methods TFS scripts expect on an NPC, shared with `Creature`.
        for name in [
            "getOutfit",
            "setOutfit",
            "getDirection",
            "setDirection",
            "teleportTo",
            "getMaxHealth",
            "getSpeed",
            "getBaseSpeed",
            "changeSpeed",
            "setHealth",
            "setMaxHealth",
            "isRemoved",
            "isDead",
            "canSee",
            "hasCondition",
        ] {
            methods.add_method(name, move |lua, this, args: mlua::MultiValue| {
                creature_method(lua, this.0, name, args)
            });
        }

        methods.add_method("getHealth", |_, this, ()| {
            with_ctx(|ctx| {
                ctx.get_creature_health(this.0)
                    .ok_or_else(|| mlua::Error::runtime("npc not found"))
            })
        });

        // `npc:move(direction)`: one step (0 north, 1 east, 2 south, 3 west, 4-7
        // diagonals). Returns whether the step was made.
        methods.add_method_mut("move", |_, this, dir: u8| {
            let (dx, dy): (i32, i32) = match dir {
                0 => (0, -1),
                1 => (1, 0),
                2 => (0, 1),
                3 => (-1, 0),
                4 => (-1, 1),
                5 => (1, 1),
                6 => (-1, -1),
                7 => (1, -1),
                _ => return Err(mlua::Error::runtime("move: direction must be 0-7")),
            };
            let pos = with_ctx(|ctx| {
                ctx.get_player_position(this.0)
                    .ok_or_else(|| mlua::Error::runtime("npc not found"))
            })?;
            let x = i32::from(pos.x) + dx;
            let y = i32::from(pos.y) + dy;
            let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) else {
                return Ok(false);
            };
            call_creature_move_to_tile(this.0, x, y, pos.z, 0).map_err(mlua::Error::runtime)
        });

        methods.add_method("getSpeechBubble", |_, this, ()| {
            with_ctx(|ctx| {
                ctx.get_npc_speech_bubble(this.0)
                    .ok_or_else(|| mlua::Error::runtime("npc not found"))
            })
        });

        methods.add_method_mut("setSpeechBubble", |_, this, bubble: u8| {
            call_lua_npc_set_speech_bubble(this.0, bubble).map_err(mlua::Error::runtime)
        });

        // `npc:endConversation([player])`: end it quietly, without a farewell.
        methods.add_method_mut(
            "endConversation",
            |_, this, player: Option<mlua::AnyUserData>| {
                let player_id = match player {
                    None => None,
                    Some(ud) => Some(
                        ud.borrow::<CreatureRef>()
                            .map_err(|_| {
                                mlua::Error::runtime("endConversation: expected Player or nil")
                            })?
                            .0,
                    ),
                };
                call_lua_npc_end_conversation(this.0, player_id).map_err(mlua::Error::runtime)
            },
        );

        methods.add_method("getFocus", |lua, this, ()| {
            with_ctx(|ctx| match ctx.get_npc_focus(this.0) {
                Some(id) => {
                    let ud = lua.create_userdata(CreatureRef(id))?;
                    Ok(mlua::Value::UserData(ud))
                }
                None => Ok(mlua::Value::Nil),
            })
        });

        methods.add_meta_method(MetaMethod::Index, |lua, _this, key: mlua::LuaString| {
            crate::class_registry::class_index_lookup(
                lua,
                crate::class_registry::NPC_INDEX_CHAIN,
                key,
            )
        });
    }
}
