//! Items and rope spots with something on top of them, from the packets on: 7.4 lets go of an
//! item another one has just covered, and its rope spots can be blocked. GIFs and sources are in
//! docs/740.md.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;

use tfs_rust_common::game_packet::{ThrowPayload, UseItemExPayload};
use tfs_rust_common::{
    ConnId, DataPaths, GamePacket, ItemTypeId, MechanicsVersion, Position, ProtocolVersion,
};
use tfs_rust_lua::{LuaRuntime, MoveEventsRegistry, load_action_scripts, load_data_lib};

use crate::cylinder::{Cylinder, CylinderFlags};
use crate::formulas::MechanicsProfile;
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::lua::event_dispatcher::LuaEventDispatcher;
use crate::lua::scope::register_lua_mutation_hooks;
use crate::receiving::handle_game_packet;
use crate::test_support::{
    TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile,
    insert_spectator_player, load_sim_content_dbs, test_player,
};

const BEAT_MS: u64 = 50;
const KAY: ConnId = ConnId(1);
const OTHER: ConnId = ConnId(2);
const BAG: ItemTypeId = ItemTypeId(2853);
const STAFF: ItemTypeId = ItemTypeId(3289);
const ROPE: ItemTypeId = ItemTypeId(3003);
const ROPE_SPOT: ItemTypeId = ItemTypeId(386);
const HAND: u8 = 6;

const SPOT: Position = at(100, 100);
const BESIDE: Position = at(101, 100);
const FAR: Position = at(102, 101);
const UPSTAIRS: Position = Position {
    x: 100,
    y: 101,
    z: 6,
};

const V740: MechanicsVersion = MechanicsVersion::V740;

const fn at(x: u16, y: u16) -> Position {
    Position { x, y, z: 7 }
}

fn later_versions() -> [MechanicsVersion; 2] {
    [ProtocolVersion::V772.into(), ProtocolVersion::V860.into()]
}

struct Scene {
    world: GameWorld,
    kay: CreatureId,
}

/// Kay stands next to a rope spot with a rope in hand.
fn scene(version: MechanicsVersion) -> Scene {
    register_lua_mutation_hooks();
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let mut world = beat_driven_test_world();
    world.mechanics.profile = MechanicsProfile::for_version(version);
    let (items_db, _) =
        load_sim_content_dbs(&data, Some(TEST_SYNTHETIC_GROUND_WP.get())).expect("items");
    world.items_db = items_db;
    world.tool_ids = crate::tool_use::load_from_data_dir(&data);
    let mut runtime = LuaRuntime::new().expect("runtime");
    runtime
        .set_data_paths(DataPaths::for_version(&data, version))
        .expect("data paths");
    load_data_lib(&runtime, &data).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");
    let defs = load_action_scripts(&mut runtime, &data).expect("actions");
    let mut dispatcher = LuaEventDispatcher::new(runtime, MoveEventsRegistry::default());
    dispatcher.set_actions(crate::actions::ActionRegistry::from_defs(defs));
    world.events = Rc::new(dispatcher);

    for x in 97..=105 {
        for y in 97..=105 {
            ensure_walkable_tile(&mut world.map, at(x, y), TEST_SYNTHETIC_GROUND_WP);
        }
    }
    ensure_walkable_tile(&mut world.map, SPOT, ROPE_SPOT);
    let mut ground = Item::new_single(ROPE_SPOT);
    ground.parent = Some(Cylinder::Tile { pos: SPOT });
    let ground = world.items.insert(ground);
    let spot = world.map.get_tile_mut(SPOT).expect("rope spot");
    spot.body_mut().ground_item = Some(ground);
    ensure_walkable_tile(&mut world.map, UPSTAIRS, TEST_SYNTHETIC_GROUND_WP);
    let kay = insert_spectator_player(&mut world, KAY, test_player("Kay", BESIDE));
    if let Some(p) = world.creatures.player_mut(kay) {
        p.base.max_health = 150;
        p.capacity = 100_000;
    }
    let rope = world.items.insert(Item::new_single(ROPE));
    world
        .internal_add_item_to_inventory_slot(kay, HAND, rope)
        .expect("rope in hand");
    Scene { world, kay }
}

impl Scene {
    fn put(&mut self, pos: Position, item_type: ItemTypeId) -> ItemId {
        let id = self.world.items.insert(Item::new_single(item_type));
        self.world
            .internal_add_item_to_tile(pos, id, CylinderFlags::NO_LIMIT)
            .expect("item on tile")
    }

    fn send(&mut self, packet: GamePacket) {
        let (tx, mut rx, _ctrl) = tfs_rust_net::open_game_command_channels();
        handle_game_packet(
            &mut self.world,
            KAY,
            packet,
            &mut rx,
            &tx,
            &mut VecDeque::new(),
            &mut None,
        );
    }

    fn drag(&mut self, item_type: ItemTypeId, from: Position, to: Position) {
        self.send(GamePacket::Throw(ThrowPayload {
            from_pos: from,
            sprite_id: item_type.get(),
            from_stack_pos: 1,
            to_pos: to,
            count: 1,
        }));
    }

    /// The rope on the spot. The 7.72 client names the ground whatever lies on it.
    fn rope(&mut self) {
        self.send(GamePacket::UseItemEx(UseItemExPayload {
            from_pos: Position::new(0xFFFF, u16::from(HAND), 0),
            from_sprite_id: ROPE.get(),
            from_stack_pos: 0,
            to_pos: SPOT,
            to_sprite_id: ROPE_SPOT.get(),
            to_stack_pos: 0,
        }));
    }

    fn run(&mut self, ms: u64) {
        for _ in 0..ms / BEAT_MS {
            self.world.advance_beat(BEAT_MS);
        }
    }

    fn kay_is_up(&self) -> bool {
        self.world.creatures.get(self.kay).expect("kay").position() == UPSTAIRS
    }

    fn lies_on(&self, pos: Position, item: ItemId) -> bool {
        let tile = self.world.map.get_tile(pos).expect("tile");
        tile.body().down_items().contains(&item)
    }
}

/// <https://i.imgur.com/1mdxYWK.gif> and <https://i.imgur.com/Kkw5wM4.gif>.
#[test]
fn an_item_covered_after_the_drag_still_moves_in_740() {
    let mut s = scene(V740);
    let staff = s.put(BESIDE, STAFF);
    s.drag(STAFF, BESIDE, FAR);
    s.put(BESIDE, BAG);
    s.run(300);
    assert!(s.lies_on(FAR, staff));

    for version in later_versions() {
        let mut s = scene(version);
        let staff = s.put(BESIDE, STAFF);
        s.drag(STAFF, BESIDE, FAR);
        s.put(BESIDE, BAG);
        s.run(300);
        assert!(s.lies_on(BESIDE, staff), "{version:?}");
    }
}

#[test]
fn the_dragged_item_moves_and_not_one_like_it_that_covers_it() {
    let mut s = scene(V740);
    let dragged = s.put(BESIDE, BAG);
    s.drag(BAG, BESIDE, FAR);
    let cover = s.put(BESIDE, BAG);
    s.run(300);
    assert!(s.lies_on(FAR, dragged) && s.lies_on(BESIDE, cover));
}

#[test]
fn an_empty_rope_spot_works() {
    for version in [V740].into_iter().chain(later_versions()) {
        let mut s = scene(version);
        s.rope();
        s.run(300);
        assert!(s.kay_is_up(), "{version:?}");
    }
}

#[test]
fn an_item_on_a_rope_spot_blocks_it_in_740_only() {
    for (version, up) in [(V740, false)]
        .into_iter()
        .chain(later_versions().map(|v| (v, true)))
    {
        let mut s = scene(version);
        s.put(SPOT, BAG);
        s.run(1000);
        s.rope();
        s.run(300);
        assert_eq!(s.kay_is_up(), up, "{version:?}");
    }
}

#[test]
fn a_creature_on_a_rope_spot_blocks_it_in_740_only() {
    for (version, up) in [(V740, false)]
        .into_iter()
        .chain(later_versions().map(|v| (v, true)))
    {
        let mut s = scene(version);
        insert_spectator_player(&mut s.world, OTHER, test_player("Other", SPOT));
        s.rope();
        s.run(300);
        assert_eq!(s.kay_is_up(), up, "{version:?}");
    }
}

/// <https://i.imgur.com/oqHffcd.gif>: Kay ropes in the moment the bag they threw reaches the spot.
#[test]
fn a_rope_used_as_the_thrown_bag_lands_works_in_740() {
    // Packet delays after the bag has landed on the server.
    for (late_ms, up) in [(0, true), (100, true), (200, true), (400, false)] {
        let mut s = scene(V740);
        let bag = s.put(FAR, BAG);
        s.drag(BAG, FAR, SPOT);
        while !s.lies_on(SPOT, bag) {
            s.run(BEAT_MS);
        }
        s.run(late_ms);
        s.rope();
        s.run(400);
        assert_eq!(s.kay_is_up(), up, "{late_ms} ms after the bag");
        assert!(s.lies_on(SPOT, bag));
    }
}

/// Too early: the rope cancels the throw, and the bag stays.
#[test]
fn a_rope_used_before_the_bag_is_thrown_leaves_the_bag() {
    let mut s = scene(V740);
    let bag = s.put(FAR, BAG);
    s.drag(BAG, FAR, SPOT);
    s.rope();
    s.run(400);
    assert!(s.kay_is_up() && s.lies_on(FAR, bag));
}

/// A second item thrown on a blocked spot does not free it.
#[test]
fn a_new_item_on_a_covered_rope_spot_keeps_it_blocked_in_740() {
    let mut s = scene(V740);
    s.put(SPOT, BAG);
    s.run(1000);
    let staff = s.put(FAR, STAFF);
    s.drag(STAFF, FAR, SPOT);
    while !s.lies_on(SPOT, staff) {
        s.run(BEAT_MS);
    }
    s.rope();
    s.run(400);
    assert!(!s.kay_is_up());
}
