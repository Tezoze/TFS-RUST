//! Putting players out of a house onto its exit.
//! Corpus: `KickGuest(HouseID, Guest)` and `KickGuests` (`houses.c:433-492`), which end
//! `ChangeSubowners` / `ChangeGuests` (`houses.c:363`, `:414`) and the `alana sio` spell.

use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::player_flags::PLAYER_FLAG_CAN_EDIT_HOUSES;
use crate::tile::Tile;

use super::access::{AccessHouseLevel, GUEST_LIST, SUBOWNER_LIST};

/// `GraphicalEffect(Obj, 3)` before the move (`houses.c:446`).
const EFFECT_POFF: u8 = 3;
/// `GraphicalEffect(Obj, 11)` after the move (`houses.c:457`).
const EFFECT_ENERGY: u8 = 11;

impl GameWorld {
    /// `KickGuest(HouseID, Guest)` (`houses.c:433-458`): effect 3 where the guest stands,
    /// `Move` onto the house exit, effect 11 where the guest lands.
    ///
    /// Its bed clean-up, `UseObjects(0, Bed, Bed)`, runs the `moveuse.dat` bed rules with
    /// no user; the occupied-bed rule needs `IsHouseOwner (Obj1,User)`, which fails without
    /// one, so the bed stays as it is.
    pub(crate) fn house_kick_guest_to_exit(&mut self, house_id: u32, guest: CreatureId) {
        let Some(from) = self.creatures.get(guest).map(|k| k.position()) else {
            return;
        };
        self.broadcast_magic_effect(from, EFFECT_POFF);
        let exit = self
            .houses
            .records
            .get(&house_id)
            .map_or_default(|r| r.entry_pos);
        self.move_creature_772(guest, exit);
        if let Some(to) = self.creatures.get(guest).map(|k| k.position()) {
            self.broadcast_magic_effect(to, EFFECT_ENERGY);
        }
    }

    /// `KickGuests` (`houses.c:478-492`): every player in the house who is not invited
    /// (owner, subowner or guest) and lacks `ENTER_HOUSES` goes to the exit.
    pub(crate) fn house_kick_uninvited_guests(&mut self, house_id: u32) {
        let Some(rec) = self.houses.records.get(&house_id) else {
            return;
        };
        let guests: Vec<CreatureId> = rec
            .tiles
            .iter()
            .filter_map(|&pos| match self.map.get_tile(pos)? {
                Tile::House(h) if h.house_id == house_id => Some(h.inner.creatures()),
                _ => None,
            })
            .flatten()
            .copied()
            .filter(|&cid| self.creatures.player(cid).is_some())
            .collect();
        for cid in guests {
            // `ENTER_HOUSES` is the pack's `canedithouses` group flag.
            if self.house_access_level_of(house_id, cid, false) != AccessHouseLevel::NotInvited
                || self.player_has_flag(cid, PLAYER_FLAG_CAN_EDIT_HOUSES)
            {
                continue;
            }
            self.house_kick_guest_to_exit(house_id, cid);
        }
    }

    /// A guest or subowner list was replaced: `ChangeGuests` / `ChangeSubowners` end in
    /// `KickGuests` (`houses.c:363`, `:414`). Door lists kick nobody (`ChangeNameDoor`).
    pub(crate) fn house_access_list_changed(&mut self, house_id: u32, list_id: u32) {
        if matches!(list_id, GUEST_LIST | SUBOWNER_LIST) {
            self.house_kick_uninvited_guests(house_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use tfs_rust_common::{ConnId, PlayerGuid, Position};

    use crate::house::GUEST_LIST;
    use crate::test_support::{TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world};
    use crate::test_world::support::{ensure_walkable_tile, insert_player, test_player};
    use crate::tile::{HouseTile, Tile, TileBody};

    const HOUSE: u32 = 3;

    fn magic_effects(world: &crate::game_world::GameWorld, conn: ConnId) -> Vec<(Position, u8)> {
        world.sessions.outgoing.get(&conn).map_or_default(|pkts| {
            pkts.iter()
                .filter(|p| p.len() == 7 && p[0] == 0x83)
                .map(|p| {
                    let x = u16::from_le_bytes([p[1], p[2]]);
                    let y = u16::from_le_bytes([p[3], p[4]]);
                    (Position::new(x, y, p[5]), p[6])
                })
                .collect()
        })
    }

    /// `ChangeGuests` ends in `KickGuests` (`houses.c:414`): a guest taken off the list
    /// goes to the exit with effects 3 and 11; one still on it stays.
    #[test]
    fn guest_list_edit_kicks_the_removed_guest_only() {
        let mut world = beat_driven_test_world();
        let room = Position::new(100, 100, 7);
        let room2 = Position::new(101, 100, 7);
        let exit = Position::new(100, 102, 7);
        ensure_walkable_tile(&mut world.map, exit, TEST_SYNTHETIC_GROUND_WP);
        for pos in [room, room2] {
            world.map.insert_tile(
                pos,
                Tile::House(HouseTile {
                    inner: TileBody {
                        ground: Some(TEST_SYNTHETIC_GROUND_WP),
                        ..TileBody::new()
                    },
                    house_id: HOUSE,
                }),
            );
            world.houses.attach_tile(HOUSE, pos);
        }
        if let Some(rec) = world.houses.records.get_mut(&HOUSE) {
            rec.entry_pos = exit;
        }
        world.houses.set_owner(HOUSE, PlayerGuid::new(99));
        world
            .houses
            .apply_list_row(HOUSE, GUEST_LIST, "Gone\nStays", |_| None);

        let gone = insert_player(&mut world, test_player("Gone", room));
        world.map.register_creature_at(room, gone);
        let stays = insert_player(&mut world, test_player("Stays", room2));
        world.map.register_creature_at(room2, stays);
        let yard = Position::new(101, 102, 7);
        ensure_walkable_tile(&mut world.map, yard, TEST_SYNTHETIC_GROUND_WP);
        let mut owner = test_player("Owner", yard);
        owner.guid = PlayerGuid::new(99);
        // `ChangeGuests` needs a premium account (`houses.c:399`).
        owner.premium_ends_at = u32::MAX;
        let owner = insert_player(&mut world, owner);
        world.map.register_creature_at(yard, owner);
        let conn = ConnId(7);
        world.register_conn_mapping(conn, owner);
        world.sessions.outgoing.clear();

        // 7.72 `CEditList` type 1 (guest list) for the house id.
        assert_eq!(
            world.player_update_house_window(owner, 1, HOUSE, "Stays".into()),
            Ok(())
        );

        assert_eq!(world.creatures.get(gone).map(|k| k.position()), Some(exit));
        assert_eq!(
            world.creatures.get(stays).map(|k| k.position()),
            Some(room2)
        );
        assert_eq!(magic_effects(&world, conn), vec![(room, 3), (exit, 11)]);
    }
}
