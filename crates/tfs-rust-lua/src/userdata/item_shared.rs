//! Item methods that `Item` and `Container` userdata both have: attributes, teleport
//! destination, tile and names. A bag reaches Lua as `Container`, so a method registered on
//! `Item` alone would be missing on it.
//!
//! TFS `luascript.cpp` `luaItem*Attribute`, `luaItemGetTile`, `luaItemGetArticle`,
//! `luaItemGetPluralName`, `luaTeleport*Destination`.

use mlua::{Lua, UserDataMethods, Value};
use tfs_rust_common::{Position, ScriptAttrValue};

use crate::context::{ItemRef, LuaContext};
use crate::lua_mutation::{
    call_lua_remove_attribute, call_lua_remove_custom_attribute, call_lua_set_action_id,
    call_lua_set_custom_attribute, call_lua_set_custom_value, call_lua_set_destination,
    call_lua_set_int_attribute, call_lua_set_text_attribute, call_lua_set_unique_id,
};
use crate::userdata::container::ContainerRef;
use crate::userdata::position::{PositionRef, parse_position_arg};
use crate::userdata::tile::TileRef;

// `itemAttrTypes` bits (`enums.h`).
const ACTION_ID: u32 = 1 << 0;
const UNIQUE_ID: u32 = 1 << 1;
const DESCRIPTION: u32 = 1 << 2;
const ARTICLE: u32 = 1 << 7;
const PLURAL_NAME: u32 = 1 << 8;
/// Description, text, writer, name, article and plural name.
const TEXTS: u32 = DESCRIPTION | 1 << 3 | 1 << 5 | 1 << 6 | ARTICLE | PLURAL_NAME;

/// Lua userdata that stands for one item.
pub(super) trait ItemHandle {
    fn item_id(&self) -> u64;
}

impl ItemHandle for ItemRef {
    fn item_id(&self) -> u64 {
        self.0
    }
}

impl ItemHandle for ContainerRef {
    fn item_id(&self) -> u64 {
        self.0
    }
}

fn with_ctx<R>(f: impl FnOnce(&dyn LuaContext) -> R) -> mlua::Result<R> {
    crate::context::current_ctx(f).ok_or_else(|| mlua::Error::runtime("LuaContext not set"))
}

fn attr_bits(key: &Value) -> Option<u32> {
    match key {
        Value::Integer(i) => Some(*i as u32),
        Value::Number(f) => Some(*f as u32),
        _ => None,
    }
}

/// The name of a custom attribute: a text, or a whole number as TFS allows.
fn custom_key(key: &Value) -> Option<String> {
    match key {
        Value::String(s) => Some(s.to_string_lossy()),
        Value::Integer(i) => Some(i.to_string()),
        Value::Number(f) if f.fract() == 0.0 => Some((*f as i64).to_string()),
        _ => None,
    }
}

fn custom_value(value: &Value) -> Option<ScriptAttrValue> {
    match value {
        Value::Integer(i) => Some(ScriptAttrValue::Integer(*i)),
        Value::Number(f) if f.fract() == 0.0 => Some(ScriptAttrValue::Integer(*f as i64)),
        Value::Number(f) => Some(ScriptAttrValue::Float(*f)),
        Value::Boolean(b) => Some(ScriptAttrValue::Boolean(*b)),
        Value::String(s) => Some(ScriptAttrValue::String(s.to_string_lossy())),
        _ => None,
    }
}

fn get_custom(lua: &Lua, item_id: u64, key: &str) -> mlua::Result<Value> {
    Ok(
        match with_ctx(|ctx| ctx.item_get_custom_attribute(item_id, key))? {
            Some(ScriptAttrValue::Integer(i)) => Value::Integer(i),
            Some(ScriptAttrValue::Float(f)) => Value::Number(f),
            Some(ScriptAttrValue::Boolean(b)) => Value::Boolean(b),
            Some(ScriptAttrValue::String(s)) => Value::String(lua.create_string(&s)?),
            None => Value::Nil,
        },
    )
}

/// `item:setAttribute(key, value)`: a number key is one `ITEM_ATTRIBUTE_*` bit, a text key a
/// custom attribute.
fn set_attribute(lua: &Lua, item_id: u64, key: Value, value: Value) -> mlua::Result<bool> {
    if with_ctx(|ctx| ctx.get_item_data(item_id))?.is_none() {
        return Ok(false);
    }
    let bits = attr_bits(&key);
    if let Some(bits) = bits
        && bits & TEXTS != 0
        && bits.count_ones() == 1
    {
        let Some(text) = lua.coerce_string(value)? else {
            return Ok(false);
        };
        return call_lua_set_text_attribute(item_id, bits, text.to_string_lossy())
            .map_err(mlua::Error::runtime);
    }
    let int_val = match &value {
        Value::Integer(i) => Some(*i),
        Value::Number(f) => Some(*f as i64),
        Value::String(s) => s.to_str().ok().and_then(|t| t.parse::<i64>().ok()),
        _ => None,
    };
    if let (Some(bits), Some(int_val)) = (bits, int_val) {
        return match bits {
            ACTION_ID => call_lua_set_action_id(item_id, int_val as u16).map(|()| true),
            UNIQUE_ID => call_lua_set_unique_id(item_id, int_val as u16).map(|()| true),
            _ => call_lua_set_int_attribute(item_id, bits, int_val),
        }
        .map_err(mlua::Error::runtime);
    }
    let Value::String(key) = key else {
        return Ok(false);
    };
    let key = key.to_str()?.to_string();
    // A text of digits is stored as a number, for `/attr keynumber, 5`; `setCustomAttribute`
    // keeps the text.
    if let Some(int_val) = int_val {
        call_lua_set_custom_attribute(item_id, key, int_val).map_err(mlua::Error::runtime)?;
        return Ok(true);
    }
    match custom_value(&value) {
        Some(value) => call_lua_set_custom_value(item_id, key, value).map_err(mlua::Error::runtime),
        None => Ok(false),
    }
}

/// The item's own text, else its type's. `None` for a gone item.
fn own_or_type_text(
    item_id: u64,
    bits: u32,
    of_type: impl FnOnce(&dyn LuaContext, u16) -> String,
) -> mlua::Result<Option<String>> {
    with_ctx(|ctx| {
        let own = ctx.item_get_text_attribute(item_id, bits)?;
        if !own.is_empty() {
            return Some(own);
        }
        Some(of_type(ctx, ctx.get_item_data(item_id)?.item_type))
    })
}

pub(super) fn add_shared_item_methods<T, M>(methods: &mut M)
where
    T: ItemHandle,
    M: UserDataMethods<T>,
{
    // `item:hasAttribute(key)` — `luascript.cpp` `luaItemHasAttribute`.
    // Number = TFS bitflag; string = custom attribute (`keynumber`, …).
    methods.add_method("hasAttribute", |_, this, key: Value| {
        if let Value::String(s) = &key {
            let key = s.to_str()?.to_string();
            return with_ctx(|ctx| ctx.item_has_custom_attribute(this.item_id(), &key));
        }
        match attr_bits(&key) {
            None | Some(0) => Ok(false),
            Some(bits) => with_ctx(|ctx| ctx.item_has_attribute(this.item_id(), bits)),
        }
    });

    // `item:getAttribute(key)` — `luaItemGetAttribute`. An unset number is 0, an unset text "".
    methods.add_method("getAttribute", |lua, this, key: Value| {
        if let Value::String(s) = &key {
            return get_custom(lua, this.item_id(), &s.to_str()?);
        }
        let Some(bits) = attr_bits(&key) else {
            return Ok(Value::Nil);
        };
        if bits & TEXTS != 0 && bits.count_ones() == 1 {
            return match with_ctx(|ctx| ctx.item_get_text_attribute(this.item_id(), bits))? {
                Some(text) => Ok(Value::String(lua.create_string(&text)?)),
                None => Ok(Value::Nil),
            };
        }
        let v = with_ctx(|ctx| ctx.item_get_int_attribute(this.item_id(), bits))?;
        Ok(Value::Integer(v.unwrap_or(0)))
    });

    // `item:setAttribute(key, value)` — `luaItemSetAttribute`. A duration is not written here
    // (`item:setDecay`). Attack, defense and armor are saved and shown by look; player
    // combat reads the item type for them, but spells counting the weapon's attack do not.
    methods.add_method("setAttribute", |lua, this, (key, value): (Value, Value)| {
        set_attribute(lua, this.item_id(), key, value)
    });

    // `item:removeAttribute(key)` — `luaItemRemoveAttribute`. The unique id and the duration
    // cannot be removed. A text key removes a custom attribute.
    methods.add_method("removeAttribute", |_, this, key: Value| {
        if let Value::String(s) = &key {
            return call_lua_remove_custom_attribute(this.item_id(), &s.to_string_lossy())
                .map_err(mlua::Error::runtime);
        }
        match attr_bits(&key) {
            Some(bits) => {
                call_lua_remove_attribute(this.item_id(), bits).map_err(mlua::Error::runtime)
            }
            None => Ok(false),
        }
    });

    // `item:getCustomAttribute(key)`.
    methods.add_method(
        "getCustomAttribute",
        |lua, this, key: Value| match custom_key(&key) {
            Some(key) => get_custom(lua, this.item_id(), &key),
            None => Ok(Value::Nil),
        },
    );

    // `item:setCustomAttribute(key, value)`: number, text or boolean, kept as given.
    methods.add_method(
        "setCustomAttribute",
        |_, this, (key, value): (Value, Value)| match (custom_key(&key), custom_value(&value)) {
            (Some(key), Some(value)) => {
                call_lua_set_custom_value(this.item_id(), key, value).map_err(mlua::Error::runtime)
            }
            _ => Ok(false),
        },
    );

    // `item:removeCustomAttribute(key)`: whether the item had it.
    methods.add_method(
        "removeCustomAttribute",
        |_, this, key: Value| match custom_key(&key) {
            Some(key) => {
                call_lua_remove_custom_attribute(this.item_id(), &key).map_err(mlua::Error::runtime)
            }
            None => Ok(false),
        },
    );

    // `teleport:getDestination()`: nil when the item is no teleport.
    methods.add_method("getDestination", |_, this, ()| {
        let dest = with_ctx(|ctx| ctx.item_get_destination(this.item_id()))?;
        Ok(dest.map(|p| PositionRef {
            x: p.x,
            y: p.y,
            z: p.z,
        }))
    });

    // `teleport:setDestination(position)`: false when the item is no teleport.
    methods.add_method("setDestination", |_, this, dest: Value| {
        let (x, y, z) = parse_position_arg(&dest)?;
        call_lua_set_destination(this.item_id(), Position::new(x, y, z))
            .map_err(mlua::Error::runtime)
    });

    // `item:getTile()`: the tile it lies on, or the one of its holder.
    methods.add_method("getTile", |_, this, ()| {
        with_ctx(|ctx| {
            ctx.get_item_position(this.item_id())
                .filter(|p| ctx.tile_exists(p.x, p.y, p.z))
                .map(|p| TileRef {
                    x: p.x,
                    y: p.y,
                    z: p.z,
                })
        })
    });

    methods.add_method("getArticle", |_, this, ()| {
        own_or_type_text(this.item_id(), ARTICLE, |ctx, t| {
            ctx.get_item_type_article(t)
        })
    });

    methods.add_method("getPluralName", |_, this, ()| {
        own_or_type_text(this.item_id(), PLURAL_NAME, |ctx, t| {
            ctx.get_item_type_plural_name(t)
        })
    });
}
