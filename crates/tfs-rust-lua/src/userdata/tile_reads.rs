//! Further `Tile` reads. TFS `luascript.cpp` `luaTileGetFieldItem`, `luaTileGetItemCount`,
//! `luaTileGetItemCountById`, `luaTileGetTopVisibleCreature`, `luaTileGetThingIndex`.

use mlua::{UserDataMethods, Value};
use tfs_rust_common::{Position, ScriptThing};

use crate::context::{CreatureRef, LuaContext, current_ctx};
use crate::userdata::item::{
    item_script_id_from_value, parse_lua_item_type_id, push_item_userdata,
};
use crate::userdata::tile::TileRef;

const ITEM_TYPE_MAGICFIELD: i32 = 6;

fn with_ctx<R>(f: impl FnOnce(&dyn LuaContext) -> R) -> mlua::Result<R> {
    current_ctx(f).ok_or_else(|| mlua::Error::runtime("LuaContext not set"))
}

fn creature_arg(value: &Value) -> Option<u64> {
    match value {
        Value::UserData(ud) => ud.borrow::<CreatureRef>().ok().map(|c| c.0),
        v => crate::lua_creature_id::from_lua_value(v),
    }
}

pub(super) fn add_tile_read_methods<M: UserDataMethods<TileRef>>(methods: &mut M) {
    methods.add_method("getFieldItem", |lua, this, ()| {
        match with_ctx(|ctx| {
            ctx.tile_get_item_by_type(this.x, this.y, this.z, ITEM_TYPE_MAGICFIELD)
        })? {
            Some(id) => push_item_userdata(lua, id),
            None => Ok(Value::Nil),
        }
    });

    // The length of `tile:getItems()`: the ground is not counted.
    methods.add_method("getItemCount", |_, this, ()| {
        with_ctx(|ctx| ctx.tile_get_items(this.x, this.y, this.z).len())
    });

    // `tile:getItemCountById(itemId or name[, subType = -1])`: stacks count their amount.
    methods.add_method(
        "getItemCountById",
        |_, this, (item, sub_type): (Value, Option<i32>)| {
            let Some(item_type) = parse_lua_item_type_id(item)? else {
                return Ok(None);
            };
            let pos = Position::new(this.x, this.y, this.z);
            with_ctx(|ctx| ctx.tile_get_item_count_by_id(pos, item_type, sub_type.unwrap_or(-1)))
                .map(Some)
        },
    );

    // `tile:getTopVisibleCreature([viewer])`: without a viewer, nobody invisible.
    methods.add_method("getTopVisibleCreature", |_, this, viewer: Option<Value>| {
        let viewer = viewer.as_ref().and_then(creature_arg);
        // A visible creature always comes before the items in this read.
        let thing = with_ctx(|ctx| ctx.tile_get_top_visible_thing(this.x, this.y, this.z, viewer))?;
        Ok(match thing {
            Some(ScriptThing::Creature(id)) => Some(CreatureRef(id)),
            _ => None,
        })
    });

    // `tile:getThingIndex(thing)`: the index `tile:getThing` takes, -1 when it is not here.
    methods.add_method("getThingIndex", |_, this, thing: Value| {
        let wanted = match item_script_id_from_value(&thing) {
            Some(id) => ScriptThing::Item(id),
            None => match creature_arg(&thing) {
                Some(id) => ScriptThing::Creature(id),
                None => return Ok(None),
            },
        };
        with_ctx(|ctx| {
            (0..ctx.tile_get_thing_count(this.x, this.y, this.z))
                .find(|i| ctx.tile_get_thing(this.x, this.y, this.z, *i) == Some(wanted))
                .map_or(-1, i64::from)
        })
        .map(Some)
    });
}
