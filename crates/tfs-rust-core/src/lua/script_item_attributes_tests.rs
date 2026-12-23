//! Item attributes, teleport destinations and item reads, run as Lua against a lent world
//! with the real item catalog.

use std::path::Path;
use std::sync::Arc;

use tfs_rust_common::{ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_lua::LuaRuntime;
use tfs_rust_lua::actions::load_data_lib;

use crate::CylinderFlags;
use crate::game_world::GameWorld;
use crate::ids::ItemId;
use crate::item::Item;
use crate::item::blob::{parse_item_blob, write_item_blob};
use crate::test_support::{lay_arena_tiles, minimal_world};

const SWORD: u16 = 3264;
const BAG: u16 = 2853;
const TELEPORT: u16 = 1949;
const SPOT: Position = Position { x: 50, y: 50, z: 7 };

/// `sword`, `bag` and `portal` as the scripts below see them.
const PRELUDE: &str = r"
local tile = Tile(Position(50, 50, 7))
local sword, bag = tile:getItemById(3264), tile:getItemById(2853):getContainer()
local portal = Tile(Position(51, 50, 7)):getItemById(1949)
";

struct Bench {
    runtime: LuaRuntime,
    world: GameWorld,
    sword: ItemId,
    bag: ItemId,
    portal: ItemId,
}

impl Bench {
    fn new() -> Self {
        crate::lua::scope::register_lua_mutation_hooks();
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let runtime = LuaRuntime::new().expect("runtime");
        load_data_lib(&runtime, &data).expect("data lib");
        runtime.register_data_lib_native().expect("native lib");
        let mut world = minimal_world();
        world.items_db =
            Arc::new(ItemDatabase::load_version(&data, ProtocolVersion::V772).expect("catalog"));
        lay_arena_tiles(&mut world.map, 50, 50, 3, 7, ItemTypeId(100));
        let sword = put(&mut world, SWORD, SPOT);
        let bag = put(&mut world, BAG, SPOT);
        // A registered bag reaches Lua as `Container`.
        world.hydrate_container_if_needed(bag);
        assert!(world.container_registry.get(bag).is_some());
        let portal = put(&mut world, TELEPORT, Position::new(51, 50, 7));
        Self {
            runtime,
            world,
            sword,
            bag,
            portal,
        }
    }

    fn run(&mut self, script: &str) {
        let script = format!("{PRELUDE}{script}");
        let runtime = &self.runtime;
        tfs_rust_lua::with_lua_world(&mut self.world, true, true, || {
            runtime.exec_chunk("item_script", &script)
        })
        .expect("script runs");
    }

    fn item(&self, id: ItemId) -> &Item {
        self.world.items.get(id).expect("item")
    }
}

fn put(world: &mut GameWorld, item_type: u16, pos: Position) -> ItemId {
    let id = world.items.insert(Item::new_single(ItemTypeId(item_type)));
    world
        .internal_add_item_to_tile(pos, id, CylinderFlags::NO_LIMIT)
        .expect("placed")
}

#[test]
fn a_bag_and_an_item_take_the_same_attributes_and_they_are_saved() {
    let mut b = Bench::new();
    b.run(
        r#"
        for _, item in ipairs({ sword, bag }) do
            assert(item:getAttribute(ITEM_ATTRIBUTE_NAME) == "")
            assert(item:setAttribute(ITEM_ATTRIBUTE_NAME, "fang"))
            assert(item:setAttribute(ITEM_ATTRIBUTE_TEXT, "hello"))
            assert(item:setAttribute(ITEM_ATTRIBUTE_WRITER, "Bob"))
            assert(item:setAttribute(ITEM_ATTRIBUTE_DATE, 1234567))
            assert(item:setAttribute(ITEM_ATTRIBUTE_DESCRIPTION, "It hums."))
            assert(item:setAttribute(ITEM_ATTRIBUTE_ATTACK, 44))
            assert(item:setAttribute(ITEM_ATTRIBUTE_DEFENSE, 33))
            assert(item:setAttribute(ITEM_ATTRIBUTE_ARMOR, 2^40))
            assert(item:setAttribute("clan", "Red Rose"))
            assert(item:setCustomAttribute("code", "007"))

            assert(item:getAttribute(ITEM_ATTRIBUTE_NAME) == "fang")
            assert(item:getAttribute(ITEM_ATTRIBUTE_DATE) == 1234567)
            assert(item:getAttribute(ITEM_ATTRIBUTE_ATTACK) == 44)
            assert(item:getAttribute("clan") == "Red Rose")
            assert(item:getCustomAttribute("code") == "007")
            assert(item:hasAttribute(ITEM_ATTRIBUTE_NAME))
        end
        "#,
    );
    for id in [b.sword, b.bag] {
        let item = b.item(id);
        let attrs = item.attributes.as_deref().expect("attributes");
        assert_eq!(attrs.get_text(), "hello");
        assert_eq!(attrs.get_writer(), "Bob");
        assert_eq!(attrs.get_defense(), Some(33));
        assert_eq!(attrs.get_armor(), Some(10_000), "clamped");

        let blob = write_item_blob(item, &b.world.items_db);
        let saved = parse_item_blob(&blob, id == b.bag).expect("blob").attrs;
        assert_eq!(saved.get_name_str(), Some("fang"));
        assert_eq!(saved.get_description(), "It hums.");
        assert_eq!(saved.get_date(), 1_234_567);
        assert_eq!(saved.get_attack(), Some(44));
        assert_eq!(
            saved.get_custom_attribute("clan"),
            attrs.get_custom_attribute("clan")
        );
        assert!(saved.get_custom_attribute("clan").is_some());
    }
}

#[test]
fn removed_attributes_leave_a_plain_item() {
    let mut b = Bench::new();
    b.run(
        r#"
        assert(sword:setAttribute(ITEM_ATTRIBUTE_NAME, "fang"))
        assert(sword:setAttribute(ITEM_ATTRIBUTE_ATTACK, 44))
        assert(sword:setCustomAttribute("clan", "Red Rose"))
        assert(sword:removeAttribute(ITEM_ATTRIBUTE_NAME))
        assert(sword:removeAttribute(ITEM_ATTRIBUTE_ATTACK))
        assert(sword:removeCustomAttribute("clan"))
        assert(not sword:removeCustomAttribute("clan"))
        assert(sword:getAttribute(ITEM_ATTRIBUTE_NAME) == "")
        assert(sword:getAttribute("clan") == nil)

        -- Not writable: no change and no error.
        assert(not sword:setAttribute(ITEM_ATTRIBUTE_DURATION, 5))
        assert(not sword:removeAttribute(ITEM_ATTRIBUTE_UNIQUEID))
        assert(not sword:setAttribute(2^31, 5))
        assert(not sword:setAttribute(ITEM_ATTRIBUTE_NAME + ITEM_ATTRIBUTE_TEXT, "x"))
        assert(sword:getAttribute(ITEM_ATTRIBUTE_DURATION) == 0)
        "#,
    );
    assert!(b.item(b.sword).attributes.is_none());
}

#[test]
fn charges_change_the_item_and_come_back_from_the_type() {
    let mut b = Bench::new();
    let (type_id, full) = b
        .world
        .items_db
        .items
        .values()
        .filter(|t| t.charges > 1 && !t.stackable())
        .map(|t| (t.server_id, t.charges))
        .min()
        .expect("a type with charges");
    let ring = put(&mut b.world, type_id, SPOT);
    let get = format!("local ring = tile:getItemById({type_id})\n");
    b.run(&format!(
        "{get} assert(ring:setAttribute(ITEM_ATTRIBUTE_CHARGES, 1))
        assert(ring:getAttribute(ITEM_ATTRIBUTE_CHARGES) == 1)"
    ));
    let of = |b: &Bench| b.item(ring).attributes.as_deref().map(|a| a.get_charges());
    assert_eq!(of(&b), Some(1));
    b.run(&format!(
        "{get} assert(ring:removeAttribute(ITEM_ATTRIBUTE_CHARGES))"
    ));
    assert_eq!(of(&b).map(u32::from), Some(full));
    b.run(&format!(
        "{get} assert(ring:setAttribute(ITEM_ATTRIBUTE_CHARGES, 0))
        assert(ring:getAttribute(ITEM_ATTRIBUTE_CHARGES) == 1)
        assert(ring:setAttribute(ITEM_ATTRIBUTE_CHARGES, 5))"
    ));
    let rune = b.world.items_db.items[&b.item(ring).item_type].is_rune();
    assert_eq!(b.item(ring).count, if rune { 5 } else { 1 });
}

#[test]
fn a_teleport_gets_a_new_destination() {
    let mut b = Bench::new();
    b.run(
        r"
        assert(portal:isTeleport() and not sword:isTeleport() and not bag:isTeleport())
        assert(portal:getDestination() == nil)
        assert(portal:setDestination(Position(49, 49, 7)))
        local to = portal:getDestination()
        assert(to.x == 49 and to.y == 49 and to.z == 7)
        assert(not sword:setDestination(Position(49, 49, 7)))
        assert(sword:getDestination() == nil)
        ",
    );
    assert_eq!(b.item(b.portal).tele_dest(), Some(Position::new(49, 49, 7)));
    assert_eq!(b.item(b.sword).tele_dest(), None);
}

/// Two portals that lead to each other: what is put on one stays there.
#[test]
fn an_item_does_not_circle_between_portals() {
    let mut b = Bench::new();
    let (here, there) = (Position::new(49, 49, 7), Position::new(51, 51, 7));
    let portal = b.item(b.portal).item_type;
    for (from, to) in [(here, there), (there, here)] {
        crate::test_support::ensure_walkable_tile(
            &mut b.world.map,
            from,
            tfs_rust_common::ItemTypeId(100),
        );
        let id = put(&mut b.world, portal.get(), from);
        b.world.items.get_mut(id).unwrap().set_tele_dest(to);
    }
    let coin = put(&mut b.world, 3031, here);
    assert!(b.world.items.contains_key(coin));
    let on = |pos| {
        b.world
            .map
            .get_tile(pos)
            .unwrap()
            .body()
            .down_items()
            .contains(&coin)
    };
    assert!(on(here) && !on(there));
}

#[test]
fn tile_article_and_plural_of_items_and_gone_items() {
    let mut b = Bench::new();
    b.run(
        r#"
        for _, item in ipairs({ sword, bag }) do
            local at = item:getTile():getPosition()
            assert(at.x == 50 and at.y == 50 and at.z == 7)
            assert(item:getArticle() == "a")
        end
        assert(bag:getPluralName() == ItemType(2853):getPluralName())
        sword:setAttribute(ITEM_ATTRIBUTE_ARTICLE, "the")
        sword:setAttribute(ITEM_ATTRIBUTE_PLURALNAME, "fangs")
        assert(sword:getArticle() == "the" and sword:getPluralName() == "fangs")

        sword:remove()
        assert(sword:getTile() == nil and sword:getArticle() == nil)
        assert(sword:getAttribute(ITEM_ATTRIBUTE_NAME) == nil)
        assert(not sword:setAttribute(ITEM_ATTRIBUTE_NAME, "x"))
        assert(not sword:setAttribute(ITEM_ATTRIBUTE_DESCRIPTION, "x"))
        assert(not sword:setAttribute(ITEM_ATTRIBUTE_ACTIONID, 5))
        assert(not sword:setAttribute("key", 5))
        assert(not sword:setAttribute(ITEM_ATTRIBUTE_ATTACK, 1))
        assert(not sword:removeAttribute(ITEM_ATTRIBUTE_ATTACK))
        assert(not sword:setCustomAttribute("a", "b"))
        assert(not sword:setDestination(Position(50, 50, 7)))
        "#,
    );
    assert!(b.world.items.get(b.sword).is_none());
}
