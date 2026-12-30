//! Doors of 8.0 and 8.60: closed ones are ordinary objects for the client, open ones lie on top. A client that keeps
//! its own stack of the field from our packets has the same one as the server after every step.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use tfs_rust_common::{ConnId, DataPaths, ItemTypeId, Position, ProtocolVersion};
use tfs_rust_content::items::ItemDatabase;

use crate::cylinder::CylinderFlags;
use crate::doors::{DoorIdTables, load_table};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::item::Item;
use crate::test_support::{insert_player, insert_spectator_player, minimal_world, test_player};
use crate::test_world::support::ensure_walkable_tile;

const CONN: ConnId = ConnId(7);
const FIELD: Position = Position {
    x: 100,
    y: 100,
    z: 7,
};
const GROUND: u16 = 102;
const BAG: u16 = 2853;
const STONE: u16 = 1856;

fn data() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn catalog(version: ProtocolVersion) -> Arc<ItemDatabase> {
    Arc::new(ItemDatabase::load_version(&data(), version).expect("catalog"))
}

fn world(version: ProtocolVersion, items: &Arc<ItemDatabase>) -> GameWorld {
    let mut world = minimal_world();
    world.mechanics = crate::formulas::Mechanics::for_version(version);
    world.codec = tfs_rust_net::Codec::from_version(version).expect("codec");
    world.items_db = Arc::clone(items);
    for x in 99..=101 {
        ensure_walkable_tile(&mut world.map, Position::new(x, 100, 7), ItemTypeId(GROUND));
    }
    let watcher = test_player("Watcher", Position::new(99, 100, 7));
    insert_spectator_player(&mut world, CONN, watcher);
    world
}

fn doors(version: ProtocolVersion) -> DoorIdTables {
    load_table(&DataPaths::for_version(data(), version).file("defs/doors.lua"))
}

/// (closed, open) of every door a player opens by hand, by quest or by level.
fn pairs(doors: &DoorIdTables) -> BTreeSet<(u16, u16)> {
    let closed = [
        &doors.closed,
        &doors.closed_extra,
        &doors.closed_quest,
        &doors.closed_level,
    ];
    let by_hand = closed.into_iter().flatten().map(|&id| {
        let open = doors.change_target.get(&id).copied();
        (id, open.unwrap_or(id + 1))
    });
    by_hand
        .chain(doors.name_door.iter().map(|(&from, &to)| (from, to)))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    Item(u16),
    Creature,
}

/// What the client has on `FIELD`, built from the packets alone.
struct Client {
    conn: ConnId,
    stack: Vec<Seen>,
    version: ProtocolVersion,
}

impl Client {
    /// The client sorts by its own class of the type; ordinary things go before the older ones.
    fn class(world: &GameWorld, thing: Seen) -> u8 {
        let Seen::Item(id) = thing else { return 4 };
        let it = &world.items_db.items[&ItemTypeId(world.items_db.client_to_server[&id])];
        match () {
            () if it.is_ground_tile() => 0,
            () if it.always_on_top() => it.always_on_top_order,
            () => 5,
        }
    }

    fn insert(&mut self, world: &GameWorld, thing: Seen) {
        let class = Self::class(world, thing);
        let at = self
            .stack
            .iter()
            .position(|&other| Self::class(world, other) >= class);
        self.stack.insert(at.unwrap_or(self.stack.len()), thing);
    }

    fn read(&mut self, world: &mut GameWorld) {
        for packet in world
            .sessions
            .outgoing
            .remove(&self.conn)
            .unwrap_or_default()
        {
            let p: &[u8] = &packet;
            if !matches!(p[0], 0x6A..=0x6D) || p[1..6] != [100, 0, 100, 0, 7] {
                continue;
            }
            let item = |at: usize| Seen::Item(u16::from_le_bytes([p[at], p[at + 1]]));
            match p[0] {
                0x6A if self.version == ProtocolVersion::V860 => {
                    self.stack.insert(usize::from(p[6]), item(7));
                }
                0x6A => self.insert(world, item(6)),
                0x6B => self.stack[usize::from(p[6])] = item(7),
                // The client takes the thing at this place and wants a creature there: else it crashes.
                0x6D => {
                    let thing = self.stack.remove(usize::from(p[6]));
                    assert_eq!(thing, Seen::Creature, "the client moves an item");
                }
                _ => {
                    self.stack.remove(usize::from(p[6]));
                }
            }
        }
    }
}

fn server(world: &GameWorld) -> Vec<Seen> {
    let tile = world.map.get_tile(FIELD).expect("field");
    let body = tile.body();
    let item = |&id: &ItemId| {
        let item_type = world.items.get(id).expect("item").item_type;
        Seen::Item(world.items_db.items[&item_type].client_id)
    };
    let ground = &world.items_db.items[&ItemTypeId(GROUND)];
    let mut stack = vec![Seen::Item(ground.client_id)];
    stack.extend(body.top_items().iter().map(item));
    stack.extend(body.creatures().iter().map(|_| Seen::Creature));
    stack.extend(body.down_items().iter().map(item));
    stack
}

fn put(world: &mut GameWorld, id: u16) -> ItemId {
    let item = world.items.insert(Item::new_single(ItemTypeId(id)));
    world
        .internal_add_item_to_tile(FIELD, item, CylinderFlags::NO_LIMIT)
        .expect("placed")
}

fn stand_on_the_field(world: &mut GameWorld) -> CreatureId {
    let walker = insert_player(world, test_player("Walker", FIELD));
    world.map.register_creature_at(FIELD, walker);
    walker
}

fn doors_keep_the_stack(version: ProtocolVersion) {
    let pairs = pairs(&doors(version));
    assert!(pairs.len() > 40, "{} doors", pairs.len());
    let items = catalog(version);
    let mut moved = 0;
    for (closed, open) in pairs {
        let mut world = world(version, &items);
        let mut client = Client {
            conn: CONN,
            stack: server(&world),
            version,
        };
        world.sessions.outgoing.clear();
        put(&mut world, BAG);
        let door = put(&mut world, closed);
        let step = |world: &mut GameWorld, client: &mut Client, what: &str| {
            client.read(world);
            assert_eq!(client.stack, server(world), "{closed} -> {open}: {what}");
        };
        step(&mut world, &mut client, "closed");
        let on_top = |world: &GameWorld| {
            let tile = world.map.get_tile(FIELD).expect("field");
            tile.body().top_items().contains(&door)
        };
        let was = on_top(&world);
        world.change_item_type(door, ItemTypeId(open));
        moved += usize::from(was != on_top(&world));
        step(&mut world, &mut client, "opened");

        let walker = stand_on_the_field(&mut world);
        client.insert(&world, Seen::Creature);
        put(&mut world, BAG);
        step(&mut world, &mut client, "a player stands in it");
        world.map.unregister_creature_at(FIELD, walker);
        client.stack.retain(|thing| *thing != Seen::Creature);
        world.change_item_type(door, ItemTypeId(closed));
        step(&mut world, &mut client, "closed again");
        assert_eq!(on_top(&world), was);
        world
            .internal_remove_item_from_tile(FIELD, door, u16::MAX)
            .expect("removed");
        step(&mut world, &mut client, "taken away");
    }
    assert!(moved > 30, "{moved} doors take a new place");
}

#[test]
fn doors_keep_the_stack_of_the_8_00_client() {
    doors_keep_the_stack(ProtocolVersion::V800);
}

#[test]
fn doors_keep_the_stack_of_the_8_60_client() {
    doors_keep_the_stack(ProtocolVersion::V860);
}

#[derive(Clone, Copy, Debug)]
enum Leave {
    Walk,
    Push,
    Teleport,
    Logout,
}

/// A level or quest door closes behind the player who stood in it, and takes its new place in the stack before the
/// player is gone. The player's own client and one that looks on are told the place that the player has then.
fn doors_close_behind_a_player(version: ProtocolVersion) {
    const OWN: ConnId = ConnId(8);
    let table = doors(version);
    let items = catalog(version);
    let open: BTreeSet<u16> = table.open_level.union(&table.open_quest).copied().collect();
    assert!(open.len() > 10, "{} doors", open.len());
    for id in open {
        for leave in [Leave::Walk, Leave::Push, Leave::Teleport, Leave::Logout] {
            let mut world = world(version, &items);
            world.door_ids = doors(version);
            put(&mut world, BAG);
            let door = put(&mut world, id);
            let walker = insert_spectator_player(&mut world, OWN, test_player("Walker", FIELD));
            world.broadcast_creature_appear(walker, FIELD);
            let to = Position::new(101, 100, 7);
            let mut clients = [CONN, OWN].map(|conn| Client {
                conn,
                stack: server(&world),
                version,
            });
            world.sessions.outgoing.clear();
            match leave {
                Leave::Walk => {
                    let base = world.creatures.get_mut(walker).expect("walker").base_mut();
                    base.walk_queue.push_back(tfs_rust_common::Direction::East);
                    let now = std::time::Instant::now();
                    world.on_walk(walker, false, now, None);
                }
                Leave::Push => world.move_creature_772(walker, to),
                Leave::Teleport => {
                    let gone = world.teleport_creature(walker, to.x, to.y, to.z, false);
                    assert_eq!(gone, Ok(true));
                }
                Leave::Logout => world.remove_creature(walker),
            }
            let closed = world.items.get(door).expect("door").item_type;
            assert_eq!(closed.get(), id - 1, "{leave:?}");
            for client in &mut clients {
                let own = client.conn == OWN;
                client.read(&mut world);
                // After a teleport the own client gets the whole map again, and after a logout nothing more.
                if !own || matches!(leave, Leave::Walk | Leave::Push) {
                    let what = format!("{version:?} door {id} {leave:?}, own client: {own}");
                    assert_eq!(client.stack, server(&world), "{what}");
                }
            }
        }
    }
}

#[test]
fn a_player_leaves_a_closing_door_on_the_7_72_client() {
    doors_close_behind_a_player(ProtocolVersion::V772);
}

#[test]
fn a_player_leaves_a_closing_door_on_the_8_00_client() {
    doors_close_behind_a_player(ProtocolVersion::V800);
}

#[test]
fn a_player_leaves_a_closing_door_on_the_8_60_client() {
    doors_close_behind_a_player(ProtocolVersion::V860);
}

/// The crash of the 8.00 client: a player on a small stone was the thing after the stone, not before it.
#[test]
fn a_player_on_a_small_stone_lies_under_it_since_8_0() {
    for (version, first) in [
        (ProtocolVersion::V772, Seen::Item(STONE)),
        (ProtocolVersion::V800, Seen::Creature),
        (ProtocolVersion::V860, Seen::Creature),
    ] {
        let mut world = world(version, &catalog(version));
        put(&mut world, STONE);
        stand_on_the_field(&mut world);
        assert_eq!(server(&world)[1], first, "{version:?}");
    }
}
