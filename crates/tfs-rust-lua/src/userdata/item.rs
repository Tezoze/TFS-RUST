//! Item userdata for Lua (`Item` in TFS scripts).
//!
//! C++ reference: `src/luascript.cpp` — `LuaScriptInterface` item userdata (`Item::getID`, `getName`, …).

use mlua::{Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};

use crate::context::{CreatureRef, ItemData, ItemRef, LuaContext};
use crate::lua_mutation::{
    LuaMoveDestination, call_lua_item_decay, call_lua_item_move_to, call_lua_item_remove,
    call_lua_item_set_decay, call_lua_item_transform, call_lua_set_action_id,
    call_lua_set_custom_attribute, call_lua_set_description, call_lua_set_store_item,
    call_lua_set_unique_id,
};
use crate::userdata::container::ContainerRef;
use crate::userdata::position::PositionRef;
use crate::userdata::tile::TileRef;

/// Register the Item metatable in the Lua runtime.
pub fn register_item_metatable(lua: &mlua::Lua) -> Result<(), mlua::Error> {
    lua.register_userdata_type::<ItemRef>(|_registry| {})
}

/// TFS `LuaScriptInterface::setItemMetatable` (`luascript.cpp`).
///
/// `Game.createItem` / `Container:addItem` push `Item*` then set Container vs
/// Item metatable from the live object. mlua userdata types are distinct, so
/// container types must be `ContainerRef` or `reward:addItem(...)` is nil
/// (`onUseQuest` bag/backpack `content`).
pub(crate) fn push_item_userdata(lua: &Lua, item_id: u64) -> Result<Value, mlua::Error> {
    let is_container = crate::context::current_ctx(|ctx| {
        ctx.is_registered_container(item_id)
            || ctx
                .get_item_data(item_id)
                .is_some_and(|d| ctx.get_item_type_is_container(d.item_type))
    })
    .unwrap_or(false);
    if is_container {
        Ok(Value::UserData(lua.create_userdata(ContainerRef(item_id))?))
    } else {
        Ok(Value::UserData(lua.create_userdata(ItemRef(item_id))?))
    }
}

/// Resolve Item or Container userdata to a script item id.
pub(crate) fn item_script_id_from_value(value: &Value) -> Option<u64> {
    let Value::UserData(ud) = value else {
        return None;
    };
    if let Ok(item) = ud.borrow::<ItemRef>() {
        return Some(item.0);
    }
    if let Ok(cont) = ud.borrow::<ContainerRef>() {
        return Some(cont.0);
    }
    None
}

/// Resolve a Lua item-id argument — number or name (`luaGameCreateItem` / `luaTileAddItem`).
pub(crate) fn parse_lua_item_type_id(value: Value) -> Result<Option<u16>, mlua::Error> {
    match value {
        Value::Integer(n) if n > 0 && n <= i64::from(u16::MAX) => Ok(Some(n as u16)),
        Value::Number(n) if n > 0.0 && n <= f64::from(u16::MAX) => Ok(Some(n as u16)),
        Value::String(s) => {
            let name = s.to_str()?.to_owned();
            Ok(crate::context::current_ctx(|ctx| ctx.get_item_type_id_by_name(&name)).flatten())
        }
        _ => Ok(None),
    }
}

fn with_ctx<F, R>(f: F) -> Result<R, mlua::Error>
where
    F: FnOnce(&dyn LuaContext) -> Result<R, mlua::Error>,
{
    crate::context::current_ctx(|ctx| f(ctx))
        .ok_or_else(|| mlua::Error::runtime("LuaContext not set"))
        .and_then(|r| r)
}

fn push_cylinder(lua: &Lua, cyl: tfs_rust_common::ScriptCylinder) -> Result<Value, mlua::Error> {
    match cyl {
        tfs_rust_common::ScriptCylinder::Player(id) => {
            let ud = lua.create_userdata(CreatureRef(id))?;
            Ok(Value::UserData(ud))
        }
        tfs_rust_common::ScriptCylinder::Container(id) => {
            let ud = lua.create_userdata(ContainerRef(id))?;
            Ok(Value::UserData(ud))
        }
        tfs_rust_common::ScriptCylinder::Tile(pos) => {
            let ud = lua.create_userdata(TileRef {
                x: pos.x,
                y: pos.y,
                z: pos.z,
            })?;
            Ok(Value::UserData(ud))
        }
    }
}

fn parse_move_destination(_lua: &Lua, value: Value) -> Result<LuaMoveDestination, mlua::Error> {
    match value {
        Value::UserData(ud) => {
            // TFS `luaItemMoveTo`: Position userdata uses `getPosition` (`luascript.cpp`).
            if let Ok(pos) = ud.borrow::<PositionRef>() {
                return Ok(LuaMoveDestination::Tile {
                    x: pos.x,
                    y: pos.y,
                    z: pos.z,
                });
            }
            if let Ok(cref) = ud.borrow::<CreatureRef>() {
                return Ok(LuaMoveDestination::Player {
                    creature_id: cref.0,
                });
            }
            if let Ok(cont) = ud.borrow::<ContainerRef>() {
                return Ok(LuaMoveDestination::Container { item_id: cont.0 });
            }
            if let Ok(item) = ud.borrow::<ItemRef>() {
                return Ok(LuaMoveDestination::Container { item_id: item.0 });
            }
            Err(mlua::Error::runtime("invalid moveTo destination"))
        }
        Value::Table(t) => {
            let x: u16 = t.get("x")?;
            let y: u16 = t.get("y")?;
            let z: u8 = t.get("z")?;
            Ok(LuaMoveDestination::Tile { x, y, z })
        }
        _ => Err(mlua::Error::runtime("invalid moveTo destination")),
    }
}

impl UserData for ItemRef {
    fn register(registry: &mut mlua::UserDataRegistry<Self>) {
        crate::class_registry::register_with_recording(registry, "Item");
    }

    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        // TFS compat `item.itemid` → `Item:getId()` (`data/lib/compat/compat.lua`).
        // Required by `food.lua` / door key branches without loading full compat.
        fields.add_field_method_get("itemid", |_, this| {
            with_ctx(|ctx| {
                Ok(ctx
                    .get_item_data(this.0)
                    .map_or(0, |d: ItemData| d.item_type))
            })
        });
        // TFS compat `item.actionid` → `Item:getActionId()` (`compat.lua` ItemIndex).
        // Gap 3: `functions.lua` reads `ground.actionid` / `target.actionid`.
        fields.add_field_method_get("actionid", |_, this| {
            with_ctx(|ctx| Ok(ctx.get_item_data(this.0).map_or(0, |d| d.action_id)))
        });
        // TFS compat `item.uid` → `Item:getUniqueId()` (`compat.lua` ItemIndex).
        fields.add_field_method_get("uid", |_, this| {
            with_ctx(|ctx| Ok(ctx.get_item_data(this.0).map_or(0, |d| d.unique_id)))
        });
        // TFS compat `item.type` → `Item:getSubType()` (`compat.lua` ItemIndex).
        // Distinct from `getType()` which returns ItemType userdata.
        fields.add_field_method_get("type", |_, this| {
            with_ctx(|ctx| Ok(ctx.get_item_data(this.0).map_or(0, |d| d.sub_type)))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // C++ `Item::getID()` — server item type id (e.g. 2260 blank rune), not the
        // SlotMap instance key. `luascript.cpp` `luaItemGetId`. Required by
        // `Player:conjureItem` (`leftItem:getId() == reagentId`) and door/lever scripts.
        methods.add_method("getId", |_, this, ()| {
            with_ctx(|ctx| {
                Ok(ctx
                    .get_item_data(this.0)
                    .map_or(0, |d: ItemData| d.item_type))
            })
        });

        methods.add_method("getType", |lua, this, ()| {
            use crate::userdata::item_type::ItemTypeRef;
            let typ = with_ctx(|ctx| {
                Ok(ctx
                    .get_item_data(this.0)
                    .map_or(0, |d: ItemData| d.item_type))
            })?;
            let ud = lua.create_userdata(ItemTypeRef(typ))?;
            Ok(Value::UserData(ud))
        });

        methods.add_method("getCount", |_, this, ()| {
            with_ctx(|ctx| Ok(ctx.get_item_data(this.0).map_or(0, |d: ItemData| d.count)))
        });

        methods.add_method("getWeight", |_, this, ()| {
            with_ctx(|ctx| Ok(ctx.get_item_data(this.0).map_or(0, |d: ItemData| d.weight)))
        });

        methods.add_method("getName", |_, this, ()| {
            with_ctx(|ctx| {
                ctx.get_item_data(this.0)
                    .map(|d: ItemData| d.name)
                    .ok_or_else(|| mlua::Error::runtime("item not found"))
            })
        });

        // `Item:getDescription(lookDistance[, subType])` — native `item_get_description_cpp`.
        methods.add_method(
            "getDescription",
            |_, this, (look_distance, _sub_type): (Option<i32>, Option<i32>)| {
                let look_distance = look_distance.unwrap_or(1);
                with_ctx(|ctx| {
                    ctx.script_item_description(this.0, look_distance)
                        .ok_or_else(|| mlua::Error::runtime("item not found"))
                })
            },
        );

        // `Item:getNameDescription([subType], addArticle)` — `item.cpp` ~1582–1615.
        methods.add_method(
            "getNameDescription",
            |_, this, (_sub_type, add_article): (Option<i32>, Option<bool>)| {
                let add_article = add_article.unwrap_or(true);
                with_ctx(|ctx| {
                    ctx.script_item_name_description(this.0, add_article)
                        .ok_or_else(|| mlua::Error::runtime("item not found"))
                })
            },
        );

        methods.add_method("getActionId", |_, this, ()| {
            with_ctx(|ctx| Ok(ctx.get_item_data(this.0).map_or(0, |d| d.action_id)))
        });

        // `item:getFluidType()` — `luascript.cpp` `luaItemGetFluidType`.
        // `Tile.relocateTo` (`lib/core/tile.lua`) skips splash/fluid items via this.
        methods.add_method("getFluidType", |_, this, ()| {
            with_ctx(|ctx| Ok(ctx.get_item_data(this.0).map_or(0, |d| d.fluid_type)))
        });

        // `item:getSubType()` — `luascript.cpp` `luaItemGetSubType` (`gameserver` ~6008–6017).
        // Fluid/splash → fluid type, stackable → count, charges/rune → charges, else count.
        methods.add_method("getSubType", |_, this, ()| {
            with_ctx(|ctx| Ok(ctx.get_item_data(this.0).map_or(0, |d| d.sub_type)))
        });

        methods.add_method("setActionId", |_, this, action_id: u16| {
            call_lua_set_action_id(this.0, action_id).map_err(mlua::Error::runtime)
        });

        methods.add_method("getUniqueId", |_, this, ()| {
            // TFS `luaItemGetUniqueId` (`luascript.cpp:6495`): returns ATTR_UNIQUE_ID
            // if set, otherwise registers via `addThing` and returns a local UID > 65535.
            with_ctx(|ctx| {
                let uid = ctx.get_item_data(this.0).map_or(0, |d| d.unique_id);
                if uid != 0 {
                    return Ok(uid);
                }
                Ok(ctx.register_script_item_uid(this.0))
            })
        });

        methods.add_method("setUniqueId", |_, this, unique_id: u16| {
            call_lua_set_unique_id(this.0, unique_id).map_err(mlua::Error::runtime)
        });

        methods.add_method("isStoreItem", |_, this, ()| {
            with_ctx(|ctx| Ok(ctx.get_item_data(this.0).is_some_and(|d| d.is_store_item)))
        });

        methods.add_method("setStoreItem", |_, this, store: bool| {
            call_lua_set_store_item(this.0, store).map_err(mlua::Error::runtime)
        });

        methods.add_method("isContainer", |_, this, ()| {
            with_ctx(|ctx| Ok(ctx.is_registered_container(this.0)))
        });

        methods.add_method("getContainer", |lua, this, ()| {
            let is_cont = with_ctx(|ctx| Ok(ctx.is_registered_container(this.0)))?;
            if is_cont {
                let ud = lua.create_userdata(ContainerRef(this.0))?;
                Ok(Value::UserData(ud))
            } else {
                Ok(Value::Nil)
            }
        });

        methods.add_method("getParent", |lua, this, ()| {
            let parent = with_ctx(|ctx| Ok(ctx.get_item_parent(this.0)))?;
            match parent {
                Some(cyl) => push_cylinder(lua, cyl),
                None => Ok(Value::Nil),
            }
        });

        methods.add_method("getTopParent", |lua, this, ()| {
            let parent = with_ctx(|ctx| Ok(ctx.get_item_top_parent(this.0)))?;
            match parent {
                Some(cyl) => push_cylinder(lua, cyl),
                None => Ok(Value::Nil),
            }
        });

        methods.add_method("getPosition", |lua, this, ()| {
            let pos = with_ctx(|ctx| {
                ctx.get_item_position(this.0)
                    .ok_or_else(|| mlua::Error::runtime("item not found"))
            })?;
            let ud = lua.create_userdata(PositionRef {
                x: pos.x,
                y: pos.y,
                z: pos.z,
            })?;
            Ok(Value::UserData(ud))
        });

        methods.add_method(
            "moveTo",
            |lua, this, (dest, flags): (Value, Option<u32>)| {
                let dest = parse_move_destination(lua, dest)?;
                let flags = flags.unwrap_or(0);
                call_lua_item_move_to(this.0, dest, flags).map_err(mlua::Error::runtime)
            },
        );

        methods.add_method("remove", |_, this, count: Option<i32>| {
            let count = count.unwrap_or(-1);
            call_lua_item_remove(this.0, count).map_err(mlua::Error::runtime)
        });

        // `item:isItem()` — `luascript.cpp` `luaItemIsItem` (always true for Item userdata).
        methods.add_method("isItem", |_, _this, ()| Ok(true));

        // `item:isCreature()` — Thing discriminator used by doors.lua / talkactions scripts.
        methods.add_method("isCreature", |_, _this, ()| Ok(false));

        // `item:hasAttribute(key)` — `luascript.cpp` `luaItemHasAttribute`.
        // Number = TFS bitflag; string = Remere custom attr (`keynumber`, …).
        methods.add_method("hasAttribute", |_, this, key: Value| match key {
            Value::Nil => Ok(false),
            Value::Integer(n) => {
                let attr_bits = n as u32;
                if attr_bits == 0 {
                    return Ok(false);
                }
                with_ctx(|ctx| Ok(ctx.item_has_attribute(this.0, attr_bits)))
            }
            Value::Number(n) => {
                let attr_bits = n as u32;
                if attr_bits == 0 {
                    return Ok(false);
                }
                with_ctx(|ctx| Ok(ctx.item_has_attribute(this.0, attr_bits)))
            }
            Value::String(s) => {
                let key = s.to_str()?.to_string();
                with_ctx(|ctx| Ok(ctx.item_has_custom_attribute(this.0, &key)))
            }
            _ => Ok(false),
        });

        // `item:getAttribute(key)` — `luascript.cpp` `luaItemGetAttribute`.
        methods.add_method("getAttribute", |lua, this, key: Value| match key {
            Value::Integer(n) => {
                let attr_bits = n as u32;
                let v = with_ctx(|ctx| Ok(ctx.item_get_int_attribute(this.0, attr_bits)))?;
                Ok(match v {
                    Some(i) => Value::Integer(i),
                    None => Value::Integer(0),
                })
            }
            Value::Number(n) => {
                let attr_bits = n as u32;
                let v = with_ctx(|ctx| Ok(ctx.item_get_int_attribute(this.0, attr_bits)))?;
                Ok(match v {
                    Some(i) => Value::Integer(i),
                    None => Value::Integer(0),
                })
            }
            Value::String(s) => {
                let key = s.to_str()?.to_string();
                let v = with_ctx(|ctx| Ok(ctx.item_get_custom_attribute(this.0, &key)))?;
                Ok(match v {
                    Some(tfs_rust_common::ScriptAttrValue::Integer(i)) => Value::Integer(i),
                    Some(tfs_rust_common::ScriptAttrValue::Float(f)) => Value::Number(f),
                    Some(tfs_rust_common::ScriptAttrValue::Boolean(b)) => Value::Boolean(b),
                    Some(tfs_rust_common::ScriptAttrValue::String(s)) => {
                        Value::String(lua.create_string(&s)?)
                    }
                    None => Value::Nil,
                })
            }
            _ => Ok(Value::Nil),
        });

        // `item:setAttribute(key, value)` — bitflag ints + Remere string custom attrs.
        methods.add_method("setAttribute", |_, this, (key, value): (Value, Value)| {
            let bits = match &key {
                Value::Integer(i) => Some(*i as u32),
                Value::Number(f) => Some(*f as u32),
                _ => None,
            };
            // `ITEM_ATTRIBUTE_DESCRIPTION` with a text: the item's own look line (the 8.5
            // engraved wedding ring). An empty text drops it.
            const DESCRIPTION: u32 = 1 << 2;
            if bits == Some(DESCRIPTION)
                && let Value::String(s) = &value
            {
                call_lua_set_description(this.0, s.to_str()?.to_string())
                    .map_err(mlua::Error::runtime)?;
                return Ok(true);
            }
            let int_val = match &value {
                Value::Integer(i) => Some(*i),
                Value::Number(f) => Some(*f as i64),
                Value::String(s) => s.to_str().ok().and_then(|t| t.parse::<i64>().ok()),
                _ => None,
            };
            if let (Some(bits), Some(int_val)) = (bits, int_val) {
                const ACTION_ID: u32 = 1 << 0;
                const UNIQUE_ID: u32 = 1 << 1;
                if bits == ACTION_ID {
                    call_lua_set_action_id(this.0, int_val as u16).map_err(mlua::Error::runtime)?;
                    return Ok(true);
                }
                if bits == UNIQUE_ID {
                    call_lua_set_unique_id(this.0, int_val as u16).map_err(mlua::Error::runtime)?;
                    return Ok(true);
                }
                return Ok(false);
            }
            if let Value::String(s) = key {
                let key = s.to_str()?.to_string();
                let Some(int_val) = int_val else {
                    return Ok(false);
                };
                call_lua_set_custom_attribute(this.0, key, int_val)
                    .map_err(mlua::Error::runtime)?;
                return Ok(true);
            }
            Ok(false)
        });

        // `item:transform(itemId[, count/subType])` — `luascript.cpp`
        // `luaItemTransform` → `Game::transformItem`. PC-3a Phase 5.
        methods.add_method(
            "transform",
            |_, this, (item_id, sub_type): (mlua::Value, Option<i32>)| {
                let new_type: u16 = match item_id {
                    mlua::Value::Integer(n) => n as u16,
                    mlua::Value::Number(n) => n as u16,
                    mlua::Value::String(s) => {
                        let name = s.to_str()?.to_string();
                        with_ctx(|ctx| {
                            ctx.get_item_type_id_by_name(&name)
                                .ok_or_else(|| mlua::Error::runtime("unknown item name"))
                        })?
                    }
                    _ => return Err(mlua::Error::runtime("invalid item type")),
                };
                let sub_type = sub_type.unwrap_or(-1);
                call_lua_item_transform(this.0, new_type, sub_type).map_err(mlua::Error::runtime)
            },
        );

        // `item:decay()` — TFS `luaItemDecay` → `Item::startDecaying` → `Game::startDecay`.
        methods.add_method("decay", |_, this, ()| {
            call_lua_item_decay(this.0).map_err(mlua::Error::runtime)
        });

        // Instance decay when the type has no duration (puzzle lever on one id).
        methods.add_method("setDecay", |_, this, (seconds, decay_to): (u32, u16)| {
            call_lua_item_set_decay(this.0, seconds, decay_to).map_err(mlua::Error::runtime)
        });

        // Gap 7b — `__index` fallback so `item:getType()` / `item:isCreature()`
        // resolve methods defined as `function Item.getType(self, ...)` in
        // `data/lib/core/item.lua`. Native methods above keep priority.
        // C++ `LuaScriptInterface::registerClass`; shared helper in
        // `class_registry`.
        methods.add_meta_method(MetaMethod::Index, |lua, _this, key: mlua::LuaString| {
            crate::class_registry::class_index_lookup(
                lua,
                crate::class_registry::ITEM_INDEX_CHAIN,
                key,
            )
        });
    }
}

#[cfg(test)]
#[path = "item_tests.rs"]
mod tests;
