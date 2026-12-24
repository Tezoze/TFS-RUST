//! 7.72 floor changes from moveuse.dat `Collision ... -> MoveTopRel(Obj1,[dx,dy,dz])`.
//!
//! 7.72 has no floor-change tile flags. A stair, hole or ramp carries `CollisionEvent`
//! (`objects.srv`) and its moveuse rule moves everything above it by a fixed offset
//! (`moveuse.cc` `CollisionEvent` walks the field's objects from the bank up, and
//! `MOVEUSE_ACTION_MOVETOPREL` calls `MoveAllObjects` onto `GetMapContainer(x+dx, y+dy, z+dz)`).
//! The offset belongs to the item type, so corner stairs and ramps land diagonally.
//!
//! Tiles whose type has no rule here (the TFS map's merged stair 469, trapdoors that also
//! `Change`) keep the flag-based `queryDestination` in `walk_tile.rs`.

use crate::game_world::GameWorld;
use crate::walk::FLAG_NOLIMIT;
use crate::walk::walk_tile::query_destination;
use tfs_rust_common::ItemTypeId;
use tfs_rust_common::Position;

/// `(type, dx, dy, dz, creature_only)` — every unconditional `Collision` rule in 7.72
/// `dat/moveuse.dat` whose only action is `MoveTopRel(Obj1, ...)`, in file order.
/// `creature_only` is the `IsCreature (Obj2)` condition (open trapdoor 476).
const MOVE_TOP_REL: &[(u16, i8, i8, i8, bool)] = &[
    (294, 0, 0, 1, false),
    (369, 0, 0, 1, false),
    (370, 0, 0, 1, false),
    (385, 0, 0, 1, false),
    (394, 0, 0, 1, false),
    (411, 0, 0, 1, false),
    (412, 0, 0, 1, false),
    (413, 0, 1, 1, false),
    (414, 0, 1, 1, false),
    (428, 0, 1, 1, false),
    (4823, 0, 1, 1, false),
    (4824, 0, 1, 1, false),
    (4825, 0, 1, 1, false),
    (4826, 0, 1, 1, false),
    (432, 0, 0, 1, false),
    (433, 0, 0, 1, false),
    (434, 0, 1, 1, false),
    (437, 0, 1, 1, false),
    (438, 0, 1, 1, false),
    (451, 0, 1, 1, false),
    (465, 0, -1, 1, false),
    (466, -1, 0, 1, false),
    (467, 1, 0, 1, false),
    (471, -1, -1, 1, false),
    (472, 1, -1, 1, false),
    (473, -1, 1, 1, false),
    (474, 1, 1, 1, false),
    (476, 0, 0, 1, true),
    (482, 0, 0, 1, false),
    (5081, 0, 0, 1, false),
    (483, 0, 0, 1, false),
    (484, 0, 1, 1, false),
    (485, 0, 1, 1, false),
    (566, 0, 1, 1, false),
    (567, 1, 0, 1, false),
    (594, 0, 0, 1, false),
    (595, 0, 0, 1, false),
    (600, -1, 0, 1, false),
    (601, 1, 0, 1, false),
    (604, -1, 0, 1, false),
    (605, 1, 0, 1, false),
    (607, 0, 0, 1, false),
    (609, 0, 0, 1, false),
    (610, 0, 0, 1, false),
    (615, 0, 0, 1, false),
    (1067, 0, 0, 1, false),
    (1080, 0, 0, 1, false),
    (1156, 0, 1, 1, false),
    (1947, 0, -1, -1, false),
    (1950, 1, 0, -1, false),
    (1952, -1, 0, -1, false),
    (1954, 0, 1, -1, false),
    (1956, 0, -1, -1, false),
    (1958, 0, -1, -1, false),
    (1960, 1, 0, -1, false),
    (1962, -1, 0, -1, false),
    (1964, 0, 1, -1, false),
    (1966, 0, -1, -1, false),
    (1969, 1, 0, -1, false),
    (1971, -1, 0, -1, false),
    (1973, 0, 1, -1, false),
    (1975, 0, -1, -1, false),
    (1977, 0, -1, -1, false),
    (1978, -1, 0, -1, false),
    (2192, -1, -1, -1, false),
    (2194, 1, -1, -1, false),
    (2196, 1, 1, -1, false),
    (2198, -1, 1, -1, false),
];

/// The 7.72 `MoveTopRel` offset for `type_id`, if its collision rule fires for this mover.
pub(crate) fn move_top_rel(
    type_id: ItemTypeId,
    mover_is_creature: bool,
) -> Option<(i32, i32, i32)> {
    MOVE_TOP_REL
        .iter()
        .find(|r| r.0 == type_id.get() && (mover_is_creature || !r.4))
        .map(|r| (i32::from(r.1), i32::from(r.2), i32::from(r.3)))
}

fn offset(pos: Position, d: (i32, i32, i32)) -> Position {
    Position {
        x: (i32::from(pos.x) + d.0) as u16,
        y: (i32::from(pos.y) + d.1) as u16,
        z: (i32::from(pos.z) + d.2) as u8,
    }
}

impl GameWorld {
    /// One floor-change hop for a thing that landed on `pos`.
    ///
    /// 7.72 `CollisionEvent` (`moveuse.cc:2354`) checks the field's objects from the first
    /// (bank) up; the first `MoveTopRel` rule moves the mover. Without a rule, falls back to
    /// TFS `Tile::queryDestination` flags (`tile.cpp:735-830`).
    pub(crate) fn floor_change_step(
        &self,
        pos: Position,
        mover_is_creature: bool,
    ) -> Option<(Position, u32)> {
        let tile = self.map.get_tile(pos)?;
        let body = tile.body();
        let item_types = body.ground.into_iter().chain(
            body.top_items()
                .iter()
                .chain(body.down_items().iter())
                .filter_map(|&iid| self.items.get(iid).map(|it| it.item_type)),
        );
        for type_id in item_types {
            if let Some(d) = move_top_rel(type_id, mover_is_creature) {
                let dest = offset(pos, d);
                // `GetMapContainer` throws on a missing field, so nothing moves.
                return self.map.get_tile(dest).map(|_| (dest, FLAG_NOLIMIT));
            }
        }
        query_destination(&self.map, pos, body.flags)
    }

    /// `floor_change_step` chained up to `MAP_MAX_LAYERS` (16) hops, for items.
    /// Returns the final position and `FLAG_NOLIMIT` when the item left `start`.
    pub(crate) fn floor_change_chain_item(&self, start: Position) -> (Position, u32) {
        const MAP_MAX_LAYERS: usize = 16;
        let mut pos = start;
        let mut extra_flags = 0u32;
        for _ in 0..MAP_MAX_LAYERS {
            let Some((new_pos, extra)) = self.floor_change_step(pos, false) else {
                break;
            };
            if new_pos == pos {
                break;
            }
            pos = new_pos;
            extra_flags |= extra;
        }
        (pos, extra_flags)
    }
}

#[cfg(test)]
mod tests {
    use super::move_top_rel;
    use tfs_rust_common::ItemTypeId;

    #[test]
    fn corner_stairs_and_ramps_move_diagonally() {
        assert_eq!(move_top_rel(ItemTypeId(471), true), Some((-1, -1, 1)));
        assert_eq!(move_top_rel(ItemTypeId(474), true), Some((1, 1, 1)));
        assert_eq!(move_top_rel(ItemTypeId(2192), true), Some((-1, -1, -1)));
        assert_eq!(move_top_rel(ItemTypeId(2196), true), Some((1, 1, -1)));
        assert_eq!(move_top_rel(ItemTypeId(413), false), Some((0, 1, 1)));
    }

    #[test]
    fn merged_stair_469_and_creature_only_trapdoor() {
        assert_eq!(move_top_rel(ItemTypeId(469), true), None);
        assert_eq!(move_top_rel(ItemTypeId(476), true), Some((0, 0, 1)));
        assert_eq!(move_top_rel(ItemTypeId(476), false), None);
    }

    /// The stairs, ramps and holes 7.8 to 8.0 added have no 7.72 rule and move by the
    /// `floor_change` of their catalog row.
    #[test]
    fn stairs_new_in_8_0_change_floor() {
        use crate::map::apply_item_tile_flags;
        use crate::test_world::support::minimal_world;
        use crate::tile::{Tile, TileBody};
        use tfs_rust_common::{Position, ProtocolVersion};
        use tfs_rust_content::items::ItemDatabase;

        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let at = Position::new(100, 100, 8);
        for version in [ProtocolVersion::V800, ProtocolVersion::V860] {
            let db = ItemDatabase::load_version(&data, version).expect("items");
            let lands = |id: u16| {
                let mut world = minimal_world();
                for z in 7..=9 {
                    for x in 98..=102 {
                        for y in 98..=102 {
                            let tile = Tile::Normal(TileBody::default());
                            world.map.insert_tile(Position::new(x, y, z), tile);
                        }
                    }
                }
                let id = ItemTypeId(id);
                let mut body = TileBody::default();
                body.ground = Some(id);
                apply_item_tile_flags(&mut body, &db.items[&id], &db);
                world.map.insert_tile(at, Tile::Normal(body));
                world.floor_change_step(at, true).map(|(to, _)| to)
            };
            for (ids, to) in [
                (&[5257, 5259, 6911][..], Position::new(99, 100, 7)),
                (&[5258, 6915], Position::new(100, 99, 7)),
                (&[6909], Position::new(101, 100, 7)),
                (&[6913], Position::new(100, 101, 7)),
                (
                    &[
                        5544, 5691, 5731, 6127, 6128, 6129, 6130, 6172, 6173, 6754, 6755, 6756,
                        6917, 6918, 6919, 6920, 6921, 6922, 6923, 6924, 7053, 7181, 7182,
                    ],
                    Position::new(100, 100, 9),
                ),
            ] {
                for &id in ids {
                    assert_eq!(lands(id), Some(to), "{id} in {version:?}");
                }
            }
        }
    }
}
