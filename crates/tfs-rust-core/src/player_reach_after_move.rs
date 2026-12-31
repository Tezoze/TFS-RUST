//! What a player loses when they move: windows on containers out of reach, a trade they can
//! no longer hold and, in a protection zone, their mount. Runs after every relocation (walk, push, teleport, server move).
//!
//! Corpus: `cract.cc:1528-1572` `TCreature::NotifyGo` (open containers, then the trade).

use crate::game_world::GameWorld;
use crate::ids::CreatureId;

impl GameWorld {
    /// `NotifyGo` player tail (`cract.cc:1528-1572`): close every open container that is no
    /// longer `ObjectAccessible`, then re-check the trade (reach, distance <= 2, `ThrowPossible`).
    pub(crate) fn check_player_reach_after_move(&mut self, cid: CreatureId) {
        if self.creatures.player(cid).is_none() {
            return;
        }
        self.auto_close_containers_for_player(cid);
        self.player_check_trade_walk(cid);
        self.mount_after_move(cid);
    }
}

#[cfg(test)]
mod tests {
    use crate::container::Container;
    use crate::creature::CreatureKind;
    use crate::game_world::GameWorld;
    use crate::ids::CreatureId;
    use crate::item::Item;
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, test_player,
    };
    use crate::trade::TradeSide;
    use tfs_rust_common::{ConnId, ItemTypeId, Position};

    const START: Position = Position {
        x: 100,
        y: 100,
        z: 7,
    };
    const FAR: Position = Position {
        x: 110,
        y: 100,
        z: 7,
    };

    fn player_at(world: &mut GameWorld, name: &str, pos: Position, conn: u32) -> CreatureId {
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let cid = world
            .creatures
            .insert(CreatureKind::Player(test_player(name, pos)));
        world.map.register_creature_at(pos, cid);
        world.register_conn_mapping(ConnId(conn), cid);
        cid
    }

    /// A chest on the tile next to `START`, opened by `cid` as window 0.
    fn open_ground_chest(world: &mut GameWorld, cid: CreatureId) {
        let pos = Position::new(START.x - 1, START.y, START.z);
        ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
        let chest = world.items.insert(Item::new(1987, 1));
        world
            .internal_add_item_to_tile(pos, chest, crate::cylinder::CylinderFlags::NO_LIMIT)
            .expect("chest on tile");
        world.container_registry.register(Container::new(chest, 20));
        world
            .container_registry
            .add_container(cid, chest, Some(0), 0)
            .expect("open chest");
    }

    fn has_open_window(world: &GameWorld, cid: CreatureId) -> bool {
        !world
            .container_registry
            .open_container_entries(cid)
            .is_empty()
    }

    #[test]
    fn teleport_closes_container_out_of_reach() {
        let mut world = beat_driven_test_world();
        let cid = player_at(&mut world, "Hero", START, 1);
        ensure_walkable_tile(&mut world.map, FAR, TEST_SYNTHETIC_GROUND_WP);
        open_ground_chest(&mut world, cid);
        assert!(has_open_window(&world, cid));

        crate::walk::internal_teleport_player(&mut world, ConnId(1), cid, FAR, false)
            .expect("teleport");
        assert_eq!(world.creatures.get(cid).map(|k| k.position()), Some(FAR));
        assert!(!has_open_window(&world, cid), "NotifyGo closes the chest");
    }

    #[test]
    fn server_move_closes_container_out_of_reach() {
        let mut world = beat_driven_test_world();
        let cid = player_at(&mut world, "Hero", START, 1);
        ensure_walkable_tile(&mut world.map, FAR, TEST_SYNTHETIC_GROUND_WP);
        open_ground_chest(&mut world, cid);

        world.move_creature_772(cid, FAR);
        assert_eq!(world.creatures.get(cid).map(|k| k.position()), Some(FAR));
        assert!(!has_open_window(&world, cid), "NotifyGo closes the chest");
    }

    #[test]
    fn teleported_trader_loses_the_trade() {
        let mut world = beat_driven_test_world();
        let trader = player_at(&mut world, "Trader", START, 1);
        let partner_pos = Position::new(START.x + 1, START.y, START.z);
        let partner = player_at(&mut world, "Partner", partner_pos, 2);
        ensure_walkable_tile(&mut world.map, FAR, TEST_SYNTHETIC_GROUND_WP);
        let offer = world.items.insert(Item::new_single(ItemTypeId(3031)));
        world.trades.sides.insert(
            trader,
            TradeSide {
                partner,
                item: offer,
                accepted: false,
                house_id: None,
            },
        );

        crate::walk::internal_teleport_player(&mut world, ConnId(1), trader, FAR, false)
            .expect("teleport");
        assert!(
            !world.trades.sides.contains_key(&trader),
            "distance > 2 after the move cancels the trade"
        );
    }
}
