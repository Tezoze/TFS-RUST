//! Saves houses and players who exchanged items together, in one transaction.
//!
//! 772 reference: house items are map objects and reach disk only through `SaveMap`
//! (`map.cc:1279`), at the daily reboot (`main.cc:419-431`) or a clean exit. A logout
//! writes the character into the in-memory `PlayerDataPool`, and `SavePlayerPoolSlots`
//! (`crplayer.cc:2919`) flushes it only after 15 minutes offline. Rust writes a logout
//! straight to MariaDB, so without this module an item picked up from a house, then a
//! logout and a crash before the next server save, exists on the character and in the
//! house.
//!
//! Every item move (`internal_move_item`, which player moves, throws, trades and Lua
//! `item:moveTo` all go through) links the houses on either side to the players on the
//! other side and to the acting player. When a save is queued, the linked houses and
//! every online player linked to them, followed transitively, are written in the same
//! transaction, and their links are dropped. A house and the players who exchanged items
//! with it therefore always roll back to the same moment.
//!
//! Open ground is never saved, but it passes items on: A drops one, B picks it up and logs
//! out, the server crashes, and A's last save still holds it. So each open field remembers
//! who put items on it and was not saved since, and whoever picks something up there is
//! linked to them.
//!
//! Not covered: items that change without a move (decay, use).

use rustc_hash::{FxHashMap, FxHashSet};
use tfs_rust_db::{HouseTilesSave, PlayerSaveData};

use crate::creature::CreatureKind;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use tfs_rust_common::{PlayerGuid, Position};

/// Something whose items a save writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SaveNode {
    House(u32),
    Player(PlayerGuid),
}

/// Unsaved item exchanges between houses and players since their last save.
#[derive(Debug, Default)]
pub struct HouseSaveLinks {
    links: FxHashMap<SaveNode, FxHashSet<SaveNode>>,
    /// Who put items on an open field and was not saved since. Kept per field, not per
    /// item: stacks merge and split and bags are filled on the ground, so this may name
    /// too many droppers but never misses one.
    dropped_at: FxHashMap<Position, FxHashSet<SaveNode>>,
    /// The fields of `dropped_at` that name this node.
    drops_of: FxHashMap<SaveNode, FxHashSet<Position>>,
}

impl HouseSaveLinks {
    fn link(&mut self, a: SaveNode, b: SaveNode) {
        if a != b {
            self.links.entry(a).or_default().insert(b);
            self.links.entry(b).or_default().insert(a);
        }
    }

    fn note_dropped(&mut self, pos: Position, by: SaveNode) {
        self.dropped_at.entry(pos).or_default().insert(by);
        self.drops_of.entry(by).or_default().insert(pos);
    }

    fn droppers_at(&self, pos: Position) -> Vec<SaveNode> {
        self.dropped_at
            .get(&pos)
            .map_or_else(Vec::new, |nodes| nodes.iter().copied().collect())
    }

    /// Remove `node`'s links and return them. Its save no longer holds what it dropped,
    /// so its drops are forgotten as well.
    fn take_node(&mut self, node: SaveNode) -> FxHashSet<SaveNode> {
        for pos in self.drops_of.remove(&node).unwrap_or_default() {
            if let Some(nodes) = self.dropped_at.get_mut(&pos) {
                nodes.remove(&node);
                if nodes.is_empty() {
                    self.dropped_at.remove(&pos);
                }
            }
        }
        self.links.remove(&node).unwrap_or_default()
    }

    /// Whether a house has unsaved exchanges with a player or another house.
    pub fn house_is_linked(&self, house: u32) -> bool {
        self.links.contains_key(&SaveNode::House(house))
    }

    /// Remove and return `seeds` and everything linked to them, followed transitively:
    /// (houses, players).
    fn take_component(&mut self, seeds: &[SaveNode]) -> (Vec<u32>, Vec<PlayerGuid>) {
        let mut queue: Vec<SaveNode> = seeds.to_vec();
        let mut seen: FxHashSet<SaveNode> = queue.iter().copied().collect();
        let mut next = 0;
        while let Some(&node) = queue.get(next) {
            next += 1;
            for other in self.take_node(node) {
                if seen.insert(other) {
                    queue.push(other);
                }
            }
        }
        let mut houses = Vec::new();
        let mut players = Vec::new();
        for node in queue {
            match node {
                SaveNode::House(h) => houses.push(h),
                SaveNode::Player(g) => players.push(g),
            }
        }
        houses.sort_unstable();
        (houses, players)
    }
}

/// Which save an item's holder belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SaveHolder {
    Saved(SaveNode),
    /// An open field: never saved with a player.
    Ground(Position),
    Other,
}

impl GameWorld {
    pub(crate) fn player_guid_of(&self, cid: CreatureId) -> Option<PlayerGuid> {
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => Some(p.guid),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    /// The house or player whose save holds whatever sits in `cyl`, or the open field.
    fn save_holder_of(&self, cyl: &Cylinder) -> SaveHolder {
        let root_parent = match *cyl {
            Cylinder::Container { item_id, .. } => {
                let root = self.top_container_item_id(item_id);
                match self.items.get(root).and_then(|i| i.parent) {
                    Some(p) => p,
                    // Depot lockers, chests and the inbox have no parent; they are only
                    // ever open to their owner, who is the acting player.
                    None => return SaveHolder::Other,
                }
            }
            other @ (Cylinder::Tile { .. } | Cylinder::Inventory { .. }) => other,
        };
        match root_parent {
            // A hooked wall next to a house is saved with it (`houses.c` `CleanHouseField`).
            Cylinder::Tile { pos } => crate::house::house_field_owner(self, pos)
                .map_or(SaveHolder::Ground(pos), |h| {
                    SaveHolder::Saved(SaveNode::House(h))
                }),
            Cylinder::Inventory { player_id, .. } => self
                .player_guid_of(player_id)
                .map_or(SaveHolder::Other, |g| {
                    SaveHolder::Saved(SaveNode::Player(g))
                }),
            Cylinder::Container { .. } => SaveHolder::Other,
        }
    }

    /// Record a move from `from` to `to` for the house save links. Called before the move.
    pub(crate) fn note_item_move_for_house_save(
        &mut self,
        acting_player: Option<CreatureId>,
        from: &Cylinder,
        to: &Cylinder,
    ) {
        let actor = acting_player
            .and_then(|a| self.player_guid_of(a))
            .map(SaveNode::Player);
        // An item dropped on a hole or stairs lands on another field.
        let to = match *to {
            Cylinder::Tile { pos } => Cylinder::Tile {
                pos: self.floor_change_chain_item(pos).0,
            },
            other @ (Cylinder::Inventory { .. } | Cylinder::Container { .. }) => other,
        };
        let (from, to) = (self.save_holder_of(from), self.save_holder_of(&to));
        let links = &mut self.houses.save_links;
        // A depot has no holder of its own: it is the acting player's.
        let sources = match from {
            SaveHolder::Saved(node) => vec![node],
            SaveHolder::Ground(pos) => links.droppers_at(pos),
            SaveHolder::Other => actor.into_iter().collect(),
        };
        match to {
            SaveHolder::Saved(node) => sources.iter().for_each(|&s| links.link(s, node)),
            SaveHolder::Ground(pos) => sources.iter().for_each(|&s| links.note_dropped(pos, s)),
            SaveHolder::Other => {
                if let Some(actor) = actor {
                    sources.iter().for_each(|&s| links.link(s, actor));
                }
            }
        }
        for side in [from, to] {
            if let (SaveHolder::Saved(house @ SaveNode::House(_)), Some(actor)) = (side, actor) {
                links.link(house, actor);
            }
        }
    }

    /// Whose last save may still hold what lies on `pos`: the senders of mail there.
    pub(crate) fn unsaved_droppers_at(&self, pos: Position) -> Vec<SaveNode> {
        self.houses.save_links.droppers_at(pos)
    }

    /// Mail of `senders` went into the depot of `to`, who is online or logging in.
    pub(crate) fn note_mail_delivery_for_save(&mut self, senders: &[SaveNode], to: PlayerGuid) {
        for &sender in senders {
            self.houses.save_links.link(sender, SaveNode::Player(to));
        }
    }

    /// For a save of `datas`: take the houses and other online players linked to them,
    /// add snapshots of those players to `datas`, and return the houses' tile rows.
    pub(crate) fn take_linked_house_saves(
        &mut self,
        datas: &mut Vec<PlayerSaveData>,
    ) -> HouseTilesSave {
        let seeds: Vec<SaveNode> = datas
            .iter()
            .filter_map(|d| u32::try_from(d.player.id).ok())
            .map(|id| SaveNode::Player(PlayerGuid::new(id)))
            .collect();
        self.take_saves_of(&seeds, datas)
    }

    /// Add the online players among `seeds` and all they are linked to, unless `datas`
    /// has them already, and return the tile rows of the houses.
    pub(crate) fn take_saves_of(
        &mut self,
        seeds: &[SaveNode],
        datas: &mut Vec<PlayerSaveData>,
    ) -> HouseTilesSave {
        let held: FxHashSet<i32> = datas.iter().map(|d| d.player.id).collect();
        let (house_ids, players) = self.houses.save_links.take_component(seeds);
        for guid in players {
            if i32::try_from(guid.get()).is_ok_and(|id| held.contains(&id)) {
                continue;
            }
            let Some(&cid) = self.player_by_guid.get(&guid) else {
                // Logged out already: its logout save settled these links.
                continue;
            };
            match self.build_player_save_data(cid) {
                Ok(data) => datas.push(data),
                Err(e) => tracing::warn!(?e, %guid, "linked player save snapshot failed"),
            }
        }
        let rows = house_ids
            .iter()
            .flat_map(|&h| crate::house::encode_house_tiles(self, h))
            .collect();
        HouseTilesSave { house_ids, rows }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cylinder::CylinderFlags;
    use crate::ids::ItemId;
    use crate::inventory::InventorySlot;
    use crate::item::Item;
    use crate::test_support::{ensure_walkable_tile, insert_player, minimal_world, test_player};
    use crate::tile::{HouseTile, Tile, TileBody};
    use tfs_rust_common::ItemTypeId;
    use tfs_rust_common::enums::ZoneType;

    const HOUSE: u32 = 7;
    const SWORD: ItemTypeId = ItemTypeId(3264);

    fn world_with_house(house_pos: Position) -> GameWorld {
        let mut world = minimal_world();
        world.map.insert_tile(
            house_pos,
            Tile::House(HouseTile {
                inner: TileBody {
                    ground: Some(ItemTypeId(100)),
                    ground_item: None,
                    stacks: None,
                    flags: 0,
                    zone: ZoneType::Normal,
                },
                house_id: HOUSE,
            }),
        );
        world.houses.attach_tile(HOUSE, house_pos);
        let mut it = tfs_rust_content::otb::ItemType {
            id: SWORD.get(),
            server_id: SWORD.get(),
            client_id: SWORD.get(),
            flags: 1 << 5,
            slot_position: crate::inventory::SLOTP_AMMO,
            weight: 0,
            ..Default::default()
        };
        it.moveable_override = Some(true);
        std::sync::Arc::make_mut(&mut world.items_db)
            .items
            .insert(SWORD, it);
        world
    }

    fn online_player(
        world: &mut GameWorld,
        name: &str,
        guid: PlayerGuid,
        pos: Position,
    ) -> CreatureId {
        ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
        let mut p = test_player(name, pos);
        p.guid = guid;
        if let Some(b) = p.persist.as_mut() {
            b.player_row.id = guid.get() as i32;
        }
        let cid = insert_player(world, p);
        world.map.register_creature_at(pos, cid);
        world.player_by_guid.insert(guid, cid);
        cid
    }

    fn hand(cid: CreatureId) -> Cylinder {
        Cylinder::Inventory {
            player_id: cid,
            slot: InventorySlot::Ammo as u8,
        }
    }

    fn anywhere(cid: CreatureId) -> Cylinder {
        Cylinder::Inventory {
            player_id: cid,
            slot: InventorySlot::Wherever as u8,
        }
    }

    /// A drops a sword into the house and B picks it up. Saving B alone must carry the
    /// house and A in the same transaction; saving an unrelated player carries nothing.
    #[test]
    fn logout_save_carries_the_house_and_every_player_linked_to_it() {
        let house_pos = Position::new(100, 100, 7);
        let mut world = world_with_house(house_pos);
        let a = online_player(
            &mut world,
            "Dropper",
            PlayerGuid::new(1),
            Position::new(99, 100, 7),
        );
        let b = online_player(
            &mut world,
            "Taker",
            PlayerGuid::new(2),
            Position::new(101, 100, 7),
        );
        let c = online_player(
            &mut world,
            "Bystander",
            PlayerGuid::new(3),
            Position::new(110, 100, 7),
        );

        let sword = world.items.insert(Item::new_single(SWORD));
        world
            .internal_add_item_to_inventory_slot(a, InventorySlot::Ammo as u8, sword)
            .expect("equip sword");
        world
            .internal_move_item(
                Some(a),
                hand(a),
                Cylinder::Tile { pos: house_pos },
                sword,
                1,
                CylinderFlags::NONE,
                None,
            )
            .expect("drop into house");
        world
            .internal_move_item(
                Some(b),
                Cylinder::Tile { pos: house_pos },
                anywhere(b),
                sword,
                1,
                CylinderFlags::NONE,
                None,
            )
            .expect("pick up from house");

        let mut bystander = vec![world.build_player_save_data(c).expect("snapshot c")];
        assert!(world.take_linked_house_saves(&mut bystander).is_empty());
        assert_eq!(bystander.len(), 1);

        let mut datas = vec![world.build_player_save_data(b).expect("snapshot b")];
        let houses = world.take_linked_house_saves(&mut datas);
        assert_eq!(houses.house_ids, vec![HOUSE]);
        let guids: Vec<i32> = datas.iter().map(|d| d.player.id).collect();
        assert_eq!(guids, vec![2, 1], "the dropper joins the taker's save");
        assert!(
            houses.rows.iter().all(|r| r.data.is_empty()),
            "the house tile is empty again, so only the saved-house marker row is left"
        );
        assert!(!world.houses.save_links.house_is_linked(HOUSE));
    }

    /// An item taken out of a house is saved with the house rows still holding the rest.
    #[test]
    fn house_rows_are_the_tiles_current_items() {
        let house_pos = Position::new(100, 100, 7);
        let mut world = world_with_house(house_pos);
        let b = online_player(
            &mut world,
            "Taker",
            PlayerGuid::new(2),
            Position::new(101, 100, 7),
        );
        let kept = world.items.insert(Item::new_single(SWORD));
        let taken = world.items.insert(Item::new_single(SWORD));
        for id in [kept, taken] {
            world
                .internal_add_item_to_tile(house_pos, id, CylinderFlags::NONE)
                .expect("place in house");
        }
        world
            .internal_move_item(
                Some(b),
                Cylinder::Tile { pos: house_pos },
                anywhere(b),
                taken,
                1,
                CylinderFlags::NONE,
                None,
            )
            .expect("pick up from house");
        let mut datas = vec![world.build_player_save_data(b).expect("snapshot b")];
        let houses = world.take_linked_house_saves(&mut datas);
        assert_eq!(houses.house_ids, vec![HOUSE]);
        assert_eq!(
            houses.rows.len(),
            1,
            "one house tile still holds the kept sword"
        );
    }

    fn walk_item(
        world: &mut GameWorld,
        actor: Option<CreatureId>,
        from: Cylinder,
        to: Cylinder,
        item: ItemId,
    ) {
        world
            .internal_move_item(actor, from, to, item, 1, CylinderFlags::NONE, None)
            .expect("move item");
    }

    fn saved_with(world: &mut GameWorld, cid: CreatureId) -> (Vec<i32>, Vec<u32>) {
        let mut datas = vec![world.build_player_save_data(cid).expect("snapshot")];
        let houses = world.take_linked_house_saves(&mut datas);
        (
            datas.iter().map(|d| d.player.id).collect(),
            houses.house_ids,
        )
    }

    const HOUSE_POS: Position = Position {
        x: 100,
        y: 100,
        z: 7,
    };
    const GROUND: Position = Position {
        x: 100,
        y: 101,
        z: 7,
    };
    const GROUND_2: Position = Position {
        x: 101,
        y: 101,
        z: 7,
    };

    /// A house, two open fields, and players 1 and 2; player 1 holds the returned sword.
    fn ground_world() -> (GameWorld, CreatureId, CreatureId, ItemId) {
        let mut world = world_with_house(HOUSE_POS);
        for pos in [GROUND, GROUND_2] {
            ensure_walkable_tile(&mut world.map, pos, ItemTypeId(100));
        }
        let a = online_player(
            &mut world,
            "Dropper",
            PlayerGuid::new(1),
            Position::new(99, 100, 7),
        );
        let b = online_player(
            &mut world,
            "Taker",
            PlayerGuid::new(2),
            Position::new(101, 100, 7),
        );
        let sword = world.items.insert(Item::new_single(SWORD));
        world
            .internal_add_item_to_inventory_slot(a, InventorySlot::Ammo as u8, sword)
            .expect("equip sword");
        (world, a, b, sword)
    }

    /// A drops a sword on open ground, it is shoved to the next field, and B picks it up.
    /// B's save must carry A, or a crash gives A the sword back from the last save.
    #[test]
    fn a_pickup_from_open_ground_is_saved_with_the_dropper() {
        let (mut world, a, b, sword) = ground_world();
        let (here, there) = (
            Cylinder::Tile { pos: GROUND },
            Cylinder::Tile { pos: GROUND_2 },
        );
        walk_item(&mut world, Some(a), hand(a), here, sword);
        walk_item(&mut world, None, here, there, sword);
        walk_item(&mut world, Some(b), there, anywhere(b), sword);
        assert_eq!(saved_with(&mut world, b), (vec![2, 1], vec![]));
        assert_eq!(
            saved_with(&mut world, b),
            (vec![2], vec![]),
            "links are settled"
        );
    }

    /// A tile rule (teleporter, `doRelocate`) moves the item without `internal_move_item`.
    #[test]
    fn a_relocated_item_still_names_its_dropper() {
        let (mut world, a, b, sword) = ground_world();
        walk_item(
            &mut world,
            Some(a),
            hand(a),
            Cylinder::Tile { pos: GROUND },
            sword,
        );
        assert!(world.move_tile_item_or_restore(GROUND, GROUND_2, sword, CylinderFlags::NONE));
        walk_item(
            &mut world,
            Some(b),
            Cylinder::Tile { pos: GROUND_2 },
            anywhere(b),
            sword,
        );
        assert_eq!(saved_with(&mut world, b), (vec![2, 1], vec![]));
    }

    /// Once the dropper is saved without the item, a later pickup cannot duplicate it.
    #[test]
    fn a_dropper_saved_since_the_drop_is_not_linked() {
        let (mut world, a, b, sword) = ground_world();
        let here = Cylinder::Tile { pos: GROUND };
        walk_item(&mut world, Some(a), hand(a), here, sword);
        assert_eq!(saved_with(&mut world, a), (vec![1], vec![]));
        walk_item(&mut world, Some(b), here, anywhere(b), sword);
        assert_eq!(saved_with(&mut world, b), (vec![2], vec![]));
    }

    /// Thrown out of a house onto the street and picked up there: the house joins too.
    #[test]
    fn a_pickup_of_an_item_thrown_out_of_a_house_carries_the_house() {
        let (mut world, a, b, sword) = ground_world();
        let (house, here) = (
            Cylinder::Tile { pos: HOUSE_POS },
            Cylinder::Tile { pos: GROUND },
        );
        walk_item(&mut world, Some(a), hand(a), house, sword);
        walk_item(&mut world, Some(a), house, here, sword);
        walk_item(&mut world, Some(b), here, anywhere(b), sword);
        assert_eq!(saved_with(&mut world, b), (vec![2, 1], vec![HOUSE]));
    }

    #[test]
    fn component_follows_houses_and_players_and_is_removed() {
        use SaveNode::House;
        let player = |guid| SaveNode::Player(PlayerGuid::new(guid));
        let mut links = HouseSaveLinks::default();
        // Player 1 took from house 10; player 2 put into house 10 and took from house 11;
        // house 11 and house 12 swapped an item; player 3 touched only house 13.
        links.link(House(10), player(1));
        links.link(House(10), player(2));
        links.link(House(11), player(2));
        links.link(House(11), House(12));
        links.link(House(13), player(3));

        let (houses, players) = links.take_component(&[player(1)]);
        assert_eq!(houses, vec![10, 11, 12]);
        assert_eq!(players, vec![PlayerGuid::new(1), PlayerGuid::new(2)]);
        assert!(!links.house_is_linked(10));
        assert!(!links.house_is_linked(12));
        assert!(links.house_is_linked(13));

        let (houses, players) = links.take_component(&[player(2)]);
        assert_eq!((houses, players), (vec![], vec![PlayerGuid::new(2)]));
        let (houses, players) = links.take_component(&[player(3)]);
        assert_eq!((houses, players), (vec![13], vec![PlayerGuid::new(3)]));
    }
}
