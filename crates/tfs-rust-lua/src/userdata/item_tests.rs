use super::*;
use crate::context::with_lua_context;
use mlua::Lua;
use std::collections::HashMap;
use tfs_rust_common::{
    ScriptAttrValue, ScriptContext, ScriptCreatureData, ScriptCreatureId, ScriptItemData,
    ScriptItemId, ScriptItemRef, ScriptThing, remere_attr,
};

struct KeyAttrCtx {
    attrs: HashMap<String, i64>,
    top: Option<ScriptThing>,
}

impl ScriptContext for KeyAttrCtx {
    fn get_creature(&self, _: ScriptCreatureId) -> Option<ScriptCreatureData> {
        None
    }
    fn get_item(&self, id: ScriptItemId) -> Option<ScriptItemRef> {
        Some(ScriptItemRef(id))
    }
    fn get_config_string(&self, _: &str) -> Option<String> {
        None
    }
    fn get_item_data(&self, id: ScriptItemId) -> Option<ScriptItemData> {
        Some(ScriptItemData {
            item_type: if id == 1 { 1209 } else { 2088 },
            count: 1,
            weight: 0,
            name: "test".into(),
            action_id: if id == 1 { 4004 } else { 0 },
            unique_id: 0,
            is_store_item: false,
            fluid_type: if id == 1 { 5 } else { 0 },
            sub_type: if id == 1 { 5 } else { 0 },
        })
    }
    fn item_has_custom_attribute(&self, _: ScriptItemId, key: &str) -> bool {
        self.attrs.contains_key(key)
    }
    fn item_get_custom_attribute(&self, _: ScriptItemId, key: &str) -> Option<ScriptAttrValue> {
        self.attrs.get(key).copied().map(ScriptAttrValue::Integer)
    }
    fn tile_get_top_visible_thing(
        &self,
        _: u16,
        _: u16,
        _: u8,
        _: Option<ScriptCreatureId>,
    ) -> Option<ScriptThing> {
        self.top
    }
    fn tile_exists(&self, _: u16, _: u16, _: u8) -> bool {
        true
    }
}

#[test]
fn item_is_item_and_keyhole_attr_roundtrip_via_lua() {
    let lua = Lua::new();
    register_item_metatable(&lua).expect("item mt");
    crate::userdata::register_tile_constructor(&lua).expect("tile");
    crate::constants::register_constants(&lua).expect("constants");

    let mut attrs = HashMap::new();
    attrs.insert(remere_attr::KEYHOLENUMBER.to_string(), 42);
    attrs.insert(remere_attr::KEYNUMBER.to_string(), 42);
    let ctx = KeyAttrCtx {
        attrs,
        top: Some(ScriptThing::Item(1)),
    };

    with_lua_context(&ctx, || {
        let door = lua.create_userdata(ItemRef(1)).expect("door");
        let key = lua.create_userdata(ItemRef(2)).expect("key");
        lua.globals().set("door", door).unwrap();
        lua.globals().set("key", key).unwrap();

        let is_item: bool = lua.load("return door:isItem()").eval().unwrap();
        assert!(is_item);

        let has: bool = lua
            .load("return door:hasAttribute(ITEM_ATTRIBUTE_KEYHOLENUMBER)")
            .eval()
            .unwrap();
        assert!(has);

        let match_ok: bool = lua
                .load(
                    "return key:getAttribute(ITEM_ATTRIBUTE_KEYNUMBER) == door:getAttribute(ITEM_ATTRIBUTE_KEYHOLENUMBER)",
                )
                .eval()
                .unwrap();
        assert!(match_ok);

        let itemid: u16 = lua.load("return door.itemid").eval().unwrap();
        assert_eq!(itemid, 1209);

        let aid: u16 = lua.load("return door.actionid").eval().unwrap();
        assert_eq!(aid, 4004);

        let fluid: u16 = lua.load("return door:getFluidType()").eval().unwrap();
        assert_eq!(fluid, 5);

        let top_is_item: bool = lua
            .load("return Tile(100, 100, 7):getTopVisibleThing():isItem()")
            .eval()
            .unwrap();
        assert!(top_is_item);
    });
}

/// Rope `thing:moveTo(toPosition:moveUpstairs())` — TFS `luaItemMoveTo` accepts
/// Position userdata via `getPosition` (`luascript.cpp`).
#[test]
fn move_to_parses_position_userdata() {
    let lua = Lua::new();
    crate::userdata::register_position_metatable(&lua).expect("Position");
    let dest: Value = lua
        .load("return Position(32316, 32226, 6)")
        .eval()
        .expect("Position()");
    let parsed = parse_move_destination(&lua, dest).expect("parse");
    assert_eq!(
        parsed,
        LuaMoveDestination::Tile {
            x: 32316,
            y: 32226,
            z: 6
        }
    );
}

/// R2: `Game.createItem` returns Container userdata for bag 1987 so
/// `reward:addItem` works (`onUseQuest` content). Gold 2148 stays Item.
struct R2CreateItemCtx;

impl ScriptContext for R2CreateItemCtx {
    fn get_creature(&self, _: ScriptCreatureId) -> Option<ScriptCreatureData> {
        None
    }
    fn get_item(&self, id: ScriptItemId) -> Option<ScriptItemRef> {
        Some(ScriptItemRef(id))
    }
    fn get_config_string(&self, _: &str) -> Option<String> {
        None
    }
    fn get_item_data(&self, id: ScriptItemId) -> Option<ScriptItemData> {
        let item_type = match id {
            1 => 1987,
            2 => 2148,
            3 => 2148,
            _ => return None,
        };
        Some(ScriptItemData {
            item_type,
            count: 1,
            weight: if item_type == 1987 { 800 } else { 10 },
            name: if item_type == 1987 {
                "bag".into()
            } else {
                "gold coin".into()
            },
            action_id: 0,
            unique_id: 0,
            is_store_item: false,
            fluid_type: 0,
            sub_type: 1,
        })
    }
    fn get_item_type_is_container(&self, item_type: u16) -> bool {
        item_type == 1987
    }
    fn is_registered_container(&self, item_id: ScriptItemId) -> bool {
        item_id == 1
    }
    fn get_container_data(
        &self,
        item_id: ScriptItemId,
    ) -> Option<tfs_rust_common::ScriptContainerData> {
        if item_id != 1 {
            return None;
        }
        Some(tfs_rust_common::ScriptContainerData {
            size: 0,
            capacity: 20,
            empty_slots: 20,
            item_holding_count: 0,
            corpse_owner: 0,
        })
    }
}

fn r2_create_item_applier(
    _: &mut dyn std::any::Any,
    mutation: crate::lua_mutation::LuaMutation,
) -> crate::ScriptResult<()> {
    match mutation {
        crate::lua_mutation::LuaMutation::GameCreateItem { item_type, .. } => {
            let id = match item_type {
                1987 => 1,
                2148 => 2,
                _ => 99,
            };
            crate::lua_mutation::set_mutation_item_result(id);
        }
        crate::lua_mutation::LuaMutation::ContainerAddItem { .. } => {
            crate::lua_mutation::set_mutation_item_result(3);
        }
        crate::lua_mutation::LuaMutation::ItemRemove { .. } => {
            crate::lua_mutation::set_mutation_bool_result(true);
        }
        _ => {}
    }
    Ok(())
}

#[test]
fn r2_create_item_returns_container_userdata_for_container_type() {
    crate::lua_mutation::register_lua_mutation_applier(r2_create_item_applier);
    let runtime = crate::runtime::LuaRuntime::new().expect("runtime");
    let lua = &runtime.lua;
    crate::world_scope::with_lua_mutation_scope(&mut (), || {
        with_lua_context(&R2CreateItemCtx, || {
            let bag_size: u32 = lua
                .load("local bag = Game.createItem(1987); return bag:getSize()")
                .eval()
                .expect("bag:getSize");
            assert_eq!(bag_size, 0, "bag must be Container userdata");

            let added: bool = lua
                .load(
                    "local bag = Game.createItem(1987)
                         local gold = bag:addItem(2148, 40)
                         return gold ~= nil",
                )
                .eval()
                .expect("bag:addItem");
            assert!(added, "Container:addItem must succeed on createItem bag");

            let gold_has_size: bool = lua
                .load(
                    "local gold = Game.createItem(2148)
                         return pcall(function() return gold:getSize() end)",
                )
                .eval()
                .expect("gold:getSize pcall");
            assert!(
                !gold_has_size,
                "non-container createItem must stay Item userdata"
            );

            let removed: bool = lua
                .load("local bag = Game.createItem(1987); return bag:remove()")
                .eval()
                .expect("bag:remove");
            assert!(removed);
        });
    });
}

/// R3: `addItemEx` is bound on Player / Container / Tile and returns `RETURNVALUE_*`.
#[test]
fn r3_add_item_ex_returns_returnvalue() {
    crate::lua_mutation::register_lua_mutation_applier(|_, mutation| {
        if let crate::lua_mutation::LuaMutation::AddItemEx { .. } = mutation {
            crate::lua_mutation::set_mutation_i32_result(0);
        }
        Ok(())
    });
    let runtime = crate::runtime::LuaRuntime::new().expect("runtime");
    let lua = &runtime.lua;
    let player = lua
        .create_userdata(crate::context::CreatureRef(1))
        .expect("player");
    let gold = lua.create_userdata(ItemRef(2)).expect("gold");
    lua.globals().set("player", player).unwrap();
    lua.globals().set("gold", gold).unwrap();
    crate::world_scope::with_lua_mutation_scope(&mut (), || {
        with_lua_context(&R2CreateItemCtx, || {
            let rv: i32 = lua
                .load("return player:addItemEx(gold)")
                .eval()
                .expect("addItemEx");
            assert_eq!(rv, 0);
            let bag = lua
                .create_userdata(crate::userdata::container::ContainerRef(1))
                .expect("bag");
            lua.globals().set("bag", bag).unwrap();
            let crv: i32 = lua
                .load("return bag:addItemEx(gold)")
                .eval()
                .expect("container addItemEx");
            assert_eq!(crv, 0);
            let tile = lua
                .create_userdata(crate::userdata::tile::TileRef { x: 50, y: 50, z: 7 })
                .expect("tile");
            lua.globals().set("tile", tile).unwrap();
            let trv: i32 = lua
                .load("return tile:addItemEx(gold)")
                .eval()
                .expect("tile addItemEx");
            assert_eq!(trv, 0);
        });
    });
}

/// Floor `item:getParent()` is Tile userdata so `parent:isContainer()` can resolve.
#[test]
fn get_parent_tile_arm_pushes_tile_userdata() {
    use tfs_rust_common::{Position, ScriptCylinder};

    struct ParentCtx;
    impl ScriptContext for ParentCtx {
        fn get_creature(&self, _: ScriptCreatureId) -> Option<ScriptCreatureData> {
            None
        }
        fn get_item(&self, id: ScriptItemId) -> Option<ScriptItemRef> {
            Some(ScriptItemRef(id))
        }
        fn get_config_string(&self, _: &str) -> Option<String> {
            None
        }
        fn get_item_data(&self, _: ScriptItemId) -> Option<ScriptItemData> {
            Some(ScriptItemData {
                item_type: 2580,
                count: 1,
                weight: 0,
                name: "fishing rod".into(),
                action_id: 0,
                unique_id: 0,
                is_store_item: false,
                fluid_type: 0,
                sub_type: 1,
            })
        }
        fn get_item_parent(&self, _: ScriptItemId) -> Option<ScriptCylinder> {
            Some(ScriptCylinder::Tile(Position::new(100, 100, 7)))
        }
        fn tile_exists(&self, _: u16, _: u16, _: u8) -> bool {
            true
        }
    }

    let lua = Lua::new();
    register_item_metatable(&lua).expect("item");
    crate::userdata::register_tile_constructor(&lua).expect("tile");
    crate::userdata::register_position_metatable(&lua).expect("position");
    let item = lua.create_userdata(ItemRef(1)).expect("item");
    lua.globals().set("item", item).unwrap();
    with_lua_context(&ParentCtx, || {
        let z: u8 = lua
            .load("local p = item:getParent(); return p:getPosition().z")
            .eval()
            .expect("getParent Tile");
        assert_eq!(z, 7);
    });
}

/// TFS `item.type` / `Item:getSubType` — compat ItemIndex + `luaItemGetSubType`.
/// `.type` is subtype; `:getType()` remains ItemType userdata.
struct SubTypeCtx;

impl ScriptContext for SubTypeCtx {
    fn get_creature(&self, _: ScriptCreatureId) -> Option<ScriptCreatureData> {
        None
    }
    fn get_item(&self, id: ScriptItemId) -> Option<ScriptItemRef> {
        Some(ScriptItemRef(id))
    }
    fn get_config_string(&self, _: &str) -> Option<String> {
        None
    }
    fn get_item_data(&self, id: ScriptItemId) -> Option<ScriptItemData> {
        match id {
            // Water vial — fluid container subtype `FLUID_WATER` (1).
            1 => Some(ScriptItemData {
                item_type: 2006,
                count: 1,
                weight: 0,
                name: "vial".into(),
                action_id: 0,
                unique_id: 0,
                is_store_item: false,
                fluid_type: 1,
                sub_type: 1,
            }),
            // Gold stack — `change_gold.lua` `item.type == 100`.
            2 => Some(ScriptItemData {
                item_type: 2148,
                count: 100,
                weight: 10,
                name: "gold coin".into(),
                action_id: 0,
                unique_id: 0,
                is_store_item: false,
                fluid_type: 0,
                sub_type: 100,
            }),
            _ => None,
        }
    }
}

#[test]
fn item_type_field_and_get_sub_type() {
    let lua = Lua::new();
    register_item_metatable(&lua).expect("item mt");

    with_lua_context(&SubTypeCtx, || {
        let vial = lua.create_userdata(ItemRef(1)).expect("vial");
        lua.globals().set("item", vial).unwrap();
        let t: u16 = lua.load("return item.type").eval().unwrap();
        assert_eq!(t, 1);
        let sub: u16 = lua.load("return item:getSubType()").eval().unwrap();
        assert_eq!(sub, 1);

        let gold = lua.create_userdata(ItemRef(2)).expect("gold");
        lua.globals().set("item", gold).unwrap();
        let stack: u16 = lua.load("return item.type").eval().unwrap();
        assert_eq!(stack, 100);

        let missing = lua.create_userdata(ItemRef(99)).expect("missing");
        lua.globals().set("item", missing).unwrap();
        let zero: u16 = lua.load("return item.type").eval().unwrap();
        assert_eq!(zero, 0);
    });
}
