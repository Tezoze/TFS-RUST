//! Saves a house together with the players who moved items into or out of it.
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
//! Not covered, as in 772: an item thrown from a house onto open ground and picked up from
//! there (ground is never saved), and items that change without a move (decay, use).

use rustc_hash::{FxHashMap, FxHashSet};
use tfs_rust_common::Position;
use tfs_rust_db::{HouseTilesSave, PlayerSaveData};

use crate::creature::CreatureKind;
use crate::cylinder::Cylinder;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use tfs_rust_common::PlayerGuid;

/// Unsaved item exchanges between houses and players since their last save.
#[derive(Debug, Default)]
pub struct HouseSaveLinks {
    house_players: FxHashMap<u32, FxHashSet<PlayerGuid>>,
    player_houses: FxHashMap<PlayerGuid, FxHashSet<u32>>,
    house_houses: FxHashMap<u32, FxHashSet<u32>>,
}

impl HouseSaveLinks {
    fn link_house_player(&mut self, house: u32, guid: PlayerGuid) {
        self.house_players.entry(house).or_default().insert(guid);
        self.player_houses.entry(guid).or_default().insert(house);
    }

    fn link_houses(&mut self, a: u32, b: u32) {
        self.house_houses.entry(a).or_default().insert(b);
        self.house_houses.entry(b).or_default().insert(a);
    }

    /// Whether a house has unsaved exchanges with a player or another house.
    pub fn house_is_linked(&self, house: u32) -> bool {
        self.house_players.contains_key(&house) || self.house_houses.contains_key(&house)
    }

    /// Remove and return everything linked to `guids`, followed transitively:
    /// (houses, players). The seed players are not in the returned players.
    fn take_component(&mut self, guids: &[PlayerGuid]) -> (Vec<u32>, Vec<PlayerGuid>) {
        let seeds: FxHashSet<PlayerGuid> = guids.iter().copied().collect();
        let mut players: Vec<PlayerGuid> = guids.to_vec();
        let mut houses: Vec<u32> = Vec::new();
        let mut seen_players = seeds.clone();
        let mut seen_houses = FxHashSet::default();
        let mut pi = 0;
        let mut hi = 0;
        while pi < players.len() || hi < houses.len() {
            while pi < players.len() {
                let guid = players[pi];
                pi += 1;
                for h in self.player_houses.remove(&guid).unwrap_or_default() {
                    if seen_houses.insert(h) {
                        houses.push(h);
                    }
                }
            }
            while hi < houses.len() {
                let h = houses[hi];
                hi += 1;
                for g in self.house_players.remove(&h).unwrap_or_default() {
                    if seen_players.insert(g) {
                        players.push(g);
                    }
                }
                for other in self.house_houses.remove(&h).unwrap_or_default() {
                    if seen_houses.insert(other) {
                        houses.push(other);
                    }
                }
            }
        }
        players.retain(|g| !seeds.contains(g));
        houses.sort_unstable();
        (houses, players)
    }
}

/// Which save an item's holder belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SaveHolder {
    House(u32),
    Player(PlayerGuid),
    Other,
}

impl GameWorld {
    fn house_id_at_pos(&self, pos: Position) -> Option<u32> {
        match self.map.get_tile(pos)? {
            crate::tile::Tile::House(h) if h.house_id != 0 => Some(h.house_id),
            crate::tile::Tile::Normal(_) | crate::tile::Tile::House(_) => None,
        }
    }

    fn player_guid_of(&self, cid: CreatureId) -> Option<PlayerGuid> {
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => Some(p.guid),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    /// The house or player whose save holds whatever sits in `cyl`.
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
            Cylinder::Tile { pos } => self
                .house_id_at_pos(pos)
                .map_or(SaveHolder::Other, SaveHolder::House),
            Cylinder::Inventory { player_id, .. } => self
                .player_guid_of(player_id)
                .map_or(SaveHolder::Other, SaveHolder::Player),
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
        let sides = [self.save_holder_of(from), self.save_holder_of(to)];
        let houses: Vec<u32> = sides
            .iter()
            .filter_map(|s| match s {
                SaveHolder::House(h) => Some(*h),
                SaveHolder::Player(_) | SaveHolder::Other => None,
            })
            .collect();
        if houses.is_empty() {
            return;
        }
        let mut guids: Vec<PlayerGuid> = sides
            .iter()
            .filter_map(|s| match s {
                SaveHolder::Player(g) => Some(*g),
                SaveHolder::House(_) | SaveHolder::Other => None,
            })
            .collect();
        if let Some(g) = acting_player.and_then(|a| self.player_guid_of(a)) {
            guids.push(g);
        }
        let links = &mut self.houses.save_links;
        if let [a, b] = houses[..]
            && a != b
        {
            links.link_houses(a, b);
        }
        for &h in &houses {
            for &g in &guids {
                links.link_house_player(h, g);
            }
        }
    }

    /// For a save of `datas`: take the houses and other online players linked to them,
    /// add snapshots of those players to `datas`, and return the houses' tile rows.
    pub(crate) fn take_linked_house_saves(
        &mut self,
        datas: &mut Vec<PlayerSaveData>,
    ) -> HouseTilesSave {
        let guids: Vec<PlayerGuid> = datas
            .iter()
            .filter_map(|d| u32::try_from(d.player.id).ok())
            .map(PlayerGuid::new)
            .collect();
        let (house_ids, players) = self.houses.save_links.take_component(&guids);
        if house_ids.is_empty() {
            return HouseTilesSave::default();
        }
        for guid in players {
            let Some(&cid) = self.player_by_guid.get(&guid) else {
                // Logged out already: its logout save took the same houses with it.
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

    #[test]
    fn component_follows_houses_and_players_and_is_removed() {
        let mut links = HouseSaveLinks::default();
        // Player 1 took from house 10; player 2 put into house 10 and took from house 11;
        // house 11 and house 12 swapped an item; player 3 touched only house 13.
        links.link_house_player(10, PlayerGuid::new(1));
        links.link_house_player(10, PlayerGuid::new(2));
        links.link_house_player(11, PlayerGuid::new(2));
        links.link_houses(11, 12);
        links.link_house_player(13, PlayerGuid::new(3));

        let (houses, players) = links.take_component(&[PlayerGuid::new(1)]);
        assert_eq!(houses, vec![10, 11, 12]);
        assert_eq!(players, vec![PlayerGuid::new(2)]);
        assert!(!links.house_is_linked(10));
        assert!(!links.house_is_linked(12));
        assert!(links.house_is_linked(13));

        let (houses, players) = links.take_component(&[PlayerGuid::new(2)]);
        assert!(houses.is_empty() && players.is_empty());
        let (houses, players) = links.take_component(&[PlayerGuid::new(3)]);
        assert_eq!((houses, players), (vec![13], vec![]));
    }
}
