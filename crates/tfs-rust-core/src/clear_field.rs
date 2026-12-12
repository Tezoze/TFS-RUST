//! Clear occupants when an item becomes `UNPASS` (door close).
//!
//! Outcomes: 772 `ClearField` / `MoveAllObjects` / `JumpPossible`
//! (`moveuse.c:487-502`, `441-458`; `info.cc:702-726`); field order from
//! `GetObjectPriority` / `PlaceObject` (`map.c:641-700`).
//! Domain: TFS door scripts call this before `item:transform` to closed.

use tfs_rust_common::Position;
use tfs_rust_common::enums::Direction;

use crate::cylinder::{Cylinder, CylinderFlags};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::refused::LogRefused;
use crate::tile::flags as tilestate;

/// One object of a map field, in 772 field order.
#[derive(Clone, Copy)]
enum FieldObject {
    Item(ItemId),
    Creature(CreatureId),
}

/// Direction scan order — must match `ClearField` OffsetX/Y (`moveuse.cc:586-587`).
const CLEAR_FIELD_DIRS: [Direction; 4] = [
    Direction::East,
    Direction::South,
    Direction::West,
    Direction::North,
];

impl GameWorld {
    /// 772 `ClearField(Obj, Exclude)` (`moveuse.c:487`) — shove the objects above
    /// `exclude_item` in field order off its tile before it becomes `UNPASS` (door close).
    ///
    /// `exclude_creature`: SeparationEvent passes the walker so they are not moved again
    /// (`moveuse.cc:2338`). Click-close uses `None`.
    pub(crate) fn clear_field(
        &mut self,
        exclude_item: ItemId,
        exclude_creature: Option<CreatureId>,
    ) {
        let Some(pos) = self.script_item_position(exclude_item) else {
            return;
        };

        let Some(dest) = self.clear_field_find_dest(pos) else {
            return;
        };
        if dest == pos {
            return;
        }

        self.move_all_objects_from_tile(pos, dest, exclude_item, exclude_creature);
    }

    /// `UseChangeObject` UNLAY arm (`moveuse.cc:2184-2204`) — E/S/W/N, `BANK && !UNPASS`,
    /// no `JumpPossible`. Exclude the transforming item. Call from use-transform only.
    pub(crate) fn unlay_shuffle(&mut self, exclude_item: ItemId) {
        let Some(pos) = self.script_item_position(exclude_item) else {
            return;
        };
        let Some(dest) = self.unlay_shuffle_find_dest(pos) else {
            return;
        };
        if dest == pos {
            return;
        }
        self.move_all_objects_from_tile(pos, dest, exclude_item, None);
    }

    fn unlay_shuffle_find_dest(&self, origin: Position) -> Option<Position> {
        for dir in CLEAR_FIELD_DIRS {
            let dest = origin.offset(dir);
            if self.tile_is_bank_without_unpass_items(dest) {
                return Some(dest);
            }
        }
        None
    }

    /// First `BANK && !UNPASS`, else `JumpPossible` — same E/S/W/N order as decompile.
    fn clear_field_find_dest(&self, origin: Position) -> Option<Position> {
        for dir in CLEAR_FIELD_DIRS {
            let dest = origin.offset(dir);
            if self.move_possible_for_clear(dest) {
                return Some(dest);
            }
        }
        for dir in CLEAR_FIELD_DIRS {
            let dest = origin.offset(dir);
            if self.jump_possible(dest, false) {
                return Some(dest);
            }
        }
        None
    }

    /// 772 `MovePossible` (`info.h:65`) for ClearField pass 1: `CoordinateFlag(BANK) &&
    /// !CoordinateFlag(UNPASS)`. `CoordinateFlag` (`map.c:964`) also sees creatures, whose
    /// object type is `UNPASS`, so an occupied field fails.
    fn move_possible_for_clear(&self, pos: Position) -> bool {
        self.tile_is_bank_without_unpass_items(pos)
            && self
                .map
                .get_tile(pos)
                .is_some_and(|t| t.body().creatures().is_empty())
    }

    /// Bank ground and no `UNPASS` item on the field; creatures are not checked.
    fn tile_is_bank_without_unpass_items(&self, pos: Position) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        let Some(ground) = body.ground else {
            return false;
        };
        if !self.items_db.is_terrain_bank(ground) {
            return false;
        }
        if (body.flags & tilestate::BLOCKSOLID) != 0 {
            return false;
        }
        !body
            .down_items()
            .iter()
            .chain(body.top_items().iter())
            .any(|&iid| {
                self.items
                    .get(iid)
                    .is_some_and(|it| self.items_db.is_unpassable(it.item_type))
            })
    }

    /// 772 `JumpPossible` (`info.cc:702-726`). `avoid_players` unused by ClearField (`false`).
    pub(crate) fn jump_possible(&self, pos: Position, avoid_players: bool) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        let Some(ground) = body.ground else {
            return false;
        };
        if !self.items_db.is_terrain_bank(ground) {
            return false;
        }

        for &iid in body.down_items().iter().chain(body.top_items().iter()) {
            let Some(item) = self.items.get(iid) else {
                continue;
            };
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                continue;
            };
            // `UNPASS && UNMOVE` → hard fail.
            if it.block_solid() && !it.moveable() {
                return false;
            }
        }

        if avoid_players {
            for &cid in body.creatures() {
                if self.creatures.player(cid).is_some() {
                    return false;
                }
            }
        }
        true
    }

    /// Objects after `anchor` on the field at `pos`, in 772 field order (`map.c:641`
    /// `GetObjectPriority`, `PlaceObject`): Clip, Bottom, Top in that order, creatures
    /// newest first, then other items newest first. Splashes are Clip-priority.
    fn field_objects_after(&self, pos: Position, anchor: ItemId) -> Vec<FieldObject> {
        let Some(tile) = self.map.get_tile(pos) else {
            return Vec::new();
        };
        let body = tile.body();
        let is_low = |iid: ItemId| !self.item_is_cip_priority_bottom(iid);
        // `down_items` and `creatures` storage order: see `Tile::get_item_stack_pos_cip`.
        let mut field: Vec<FieldObject> = body
            .down_items()
            .iter()
            .rev()
            .filter(|&&iid| !is_low(iid))
            .chain(body.top_items())
            .map(|&iid| FieldObject::Item(iid))
            .chain(
                body.creatures()
                    .iter()
                    .rev()
                    .map(|&c| FieldObject::Creature(c)),
            )
            .chain(
                body.down_items()
                    .iter()
                    .filter(|&&iid| is_low(iid))
                    .map(|&iid| FieldObject::Item(iid)),
            )
            .collect();
        match field
            .iter()
            .position(|o| matches!(o, FieldObject::Item(iid) if *iid == anchor))
        {
            Some(i) => field.split_off(i + 1),
            None => Vec::new(),
        }
    }

    /// 772 `MoveAllObjects(Obj.getNextObject(), Dest, Exclude, true)` (`moveuse.c:441`):
    /// moves every object above `anchor`, last in field order first (the corpus recurses
    /// before moving), so other items go oldest first, then creatures, then a Top object.
    /// Pools and magic fields are deleted; `Move(..., NoMerge=true)` never stacks onto `to`.
    fn move_all_objects_from_tile(
        &mut self,
        from: Position,
        to: Position,
        anchor: ItemId,
        exclude_creature: Option<CreatureId>,
    ) {
        for object in self.field_objects_after(from, anchor).into_iter().rev() {
            let iid = match object {
                FieldObject::Creature(cid) => {
                    if exclude_creature != Some(cid) {
                        self.teleport_creature(cid, to.x, to.y, to.z, true)
                            .log_refused();
                    }
                    continue;
                }
                FieldObject::Item(iid) => iid,
            };
            let Some(item) = self.items.get(iid) else {
                continue;
            };
            let count = item.count;
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                continue;
            };
            if it.is_magic_field() || it.is_splash() {
                self.internal_remove_item_from_tile(from, iid, u16::MAX)
                    .log_refused();
                continue;
            }
            // MoveUnmovable=true — attempt move even for UNMOVE; failures are ignored
            // (the corpus logs RESULT and continues).
            self.internal_move_item(
                None,
                Cylinder::Tile { pos: from },
                Cylinder::Tile { pos: to },
                iid,
                count,
                CylinderFlags::NO_LIMIT.union(CylinderFlags::NO_MERGE),
                None,
            )
            .log_refused();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cylinder::CylinderFlags;
    use crate::item::Item;
    use crate::test_support::minimal_world;
    use crate::test_world::support::{insert_player, test_player};
    use crate::tile::{Tile, flags};
    use tfs_rust_common::ItemTypeId;
    use tfs_rust_content::otb::ItemType;

    fn register_type(world: &mut GameWorld, item_type_id: ItemTypeId, mut it: ItemType) {
        it.id = item_type_id.get();
        it.server_id = item_type_id.get();
        let mut items = std::collections::HashMap::clone(&world.items_db.items);
        items.insert(item_type_id, it);
        let client_to_server = std::collections::HashMap::clone(&world.items_db.client_to_server);
        world.items_db = std::sync::Arc::new(tfs_rust_content::items::ItemDatabase {
            items,
            client_to_server,
        });
    }

    /// An open door: `Top` in 772 field order (always-on-top order 3).
    fn top_door_type() -> ItemType {
        ItemType {
            flags: 1 << 13, // FLAG_ALWAYSONTOP
            always_on_top_order: 3,
            ..ItemType::default()
        }
    }

    fn place_bank(world: &mut GameWorld, pos: Position) {
        world.map.insert_tile(pos, Tile::empty_normal());
        if let Some(t) = world.map.get_tile_mut(pos) {
            t.body_mut().ground = Some(ItemTypeId(100));
        }
    }

    #[test]
    fn clear_field_prefers_east_then_south() {
        let mut world = minimal_world();
        let mut g = ItemType::default();
        g.group = 1;
        register_type(&mut world, ItemTypeId(100), g);

        let door_pos = Position::new(100, 100, 7);
        let east = Position::new(101, 100, 7);
        let south = Position::new(100, 101, 7);
        for p in [door_pos, east, south] {
            place_bank(&mut world, p);
        }
        // Block east — must fall through to south.
        if let Some(t) = world.map.get_tile_mut(east) {
            t.body_mut().flags |= flags::BLOCKSOLID;
        }

        const DOOR: ItemTypeId = ItemTypeId(9301);
        register_type(&mut world, DOOR, top_door_type());

        let door = world.items.insert(Item::new_single(DOOR));
        world
            .internal_add_item_to_tile(door_pos, door, CylinderFlags::NO_LIMIT)
            .expect("door");

        let player = insert_player(&mut world, test_player("DoorStand", door_pos));
        world.map.register_creature_at(door_pos, player);
        world.clear_field(door, None);

        let after = world.creatures.get(player).unwrap().position();
        assert_eq!(after, south, "east blocked → shove south");
        assert!(
            world
                .map
                .get_tile(door_pos)
                .unwrap()
                .body()
                .creatures()
                .is_empty()
        );
    }

    /// `MovePossible` sees creatures: an occupied east field fails pass 1, so A goes south.
    #[test]
    fn clear_field_skips_field_with_creature() {
        let mut world = minimal_world();
        let mut g = ItemType::default();
        g.group = 1;
        register_type(&mut world, ItemTypeId(100), g);

        let door_pos = Position::new(130, 130, 7);
        let east = Position::new(131, 130, 7);
        let south = Position::new(130, 131, 7);
        for p in [door_pos, east, south] {
            place_bank(&mut world, p);
        }
        const DOOR: ItemTypeId = ItemTypeId(9306);
        register_type(&mut world, DOOR, top_door_type());
        let door = world.items.insert(Item::new_single(DOOR));
        world
            .internal_add_item_to_tile(door_pos, door, CylinderFlags::NO_LIMIT)
            .expect("door");

        let a = insert_player(&mut world, test_player("OnDoor", door_pos));
        world.map.register_creature_at(door_pos, a);
        let b = insert_player(&mut world, test_player("EastOfDoor", east));
        world.map.register_creature_at(east, b);

        world.clear_field(door, None);
        assert_eq!(world.creatures.get(a).unwrap().position(), south);
        assert_eq!(world.creatures.get(b).unwrap().position(), east);
    }

    #[test]
    fn clear_field_jump_possible_when_all_unpass() {
        let mut world = minimal_world();
        let mut g = ItemType::default();
        g.group = 1;
        register_type(&mut world, ItemTypeId(100), g);

        const BOX: ItemTypeId = ItemTypeId(9302);
        let mut box_ty = ItemType::default();
        box_ty.block_solid_override = Some(true);
        box_ty.moveable_override = Some(true);
        register_type(&mut world, BOX, box_ty);

        const DOOR: ItemTypeId = ItemTypeId(9303);
        register_type(&mut world, DOOR, top_door_type());

        let door_pos = Position::new(110, 110, 7);
        let neighbors = [
            Position::new(111, 110, 7),
            Position::new(110, 111, 7),
            Position::new(109, 110, 7),
            Position::new(110, 109, 7),
        ];
        for p in std::iter::once(door_pos).chain(neighbors) {
            place_bank(&mut world, p);
        }
        // All four neighbors: movable UNPASS (fails pass-1, passes JumpPossible).
        for p in neighbors {
            let box_id = world.items.insert(Item::new_single(BOX));
            world
                .internal_add_item_to_tile(p, box_id, CylinderFlags::NO_LIMIT)
                .expect("box");
        }

        let door = world.items.insert(Item::new_single(DOOR));
        world
            .internal_add_item_to_tile(door_pos, door, CylinderFlags::NO_LIMIT)
            .expect("door");
        let player = insert_player(&mut world, test_player("JumpOut", door_pos));
        world.map.register_creature_at(door_pos, player);

        world.clear_field(door, None);
        assert_eq!(
            world.creatures.get(player).unwrap().position(),
            neighbors[0],
            "JumpPossible picks east first"
        );
    }

    #[test]
    fn clear_field_removes_magic_field_on_door_tile() {
        let mut world = minimal_world();
        let mut g = ItemType::default();
        g.group = 1;
        register_type(&mut world, ItemTypeId(100), g);

        const FIELD: ItemTypeId = ItemTypeId(9304);
        let mut field = ItemType::default();
        field.type_tag = 6; // MAGICFIELD
        register_type(&mut world, FIELD, field);
        register_type(&mut world, ItemTypeId(9305), top_door_type());

        let door_pos = Position::new(120, 120, 7);
        let east = Position::new(121, 120, 7);
        for p in [door_pos, east] {
            place_bank(&mut world, p);
        }

        let door = world.items.insert(Item::new_single(9305));
        world
            .internal_add_item_to_tile(door_pos, door, CylinderFlags::NO_LIMIT)
            .unwrap();
        let field_id = world.items.insert(Item::new_single(FIELD));
        world
            .internal_add_item_to_tile(door_pos, field_id, CylinderFlags::NO_LIMIT)
            .unwrap();

        world.clear_field(door, None);
        assert!(
            world.items.get(field_id).is_none(),
            "magic field deleted on door tile, not moved"
        );
    }

    const BORDER: ItemTypeId = ItemTypeId(9310);
    const DOOR_TOP: ItemTypeId = ItemTypeId(9311);
    const GOLD: ItemTypeId = ItemTypeId(9312);

    /// Bank door field (200,200,7) holding a border (Clip) and an open door (Top), with a
    /// free bank field east of it. Returns the door and border.
    fn door_field_with_border(world: &mut GameWorld) -> (ItemId, ItemId) {
        let mut g = ItemType::default();
        g.group = 1;
        register_type(world, ItemTypeId(100), g);
        register_type(
            world,
            BORDER,
            ItemType {
                flags: 1 << 13, // FLAG_ALWAYSONTOP, immovable
                always_on_top_order: 1,
                ..ItemType::default()
            },
        );
        register_type(world, DOOR_TOP, top_door_type());
        register_type(
            world,
            GOLD,
            ItemType {
                flags: (1 << 5) | (1 << 6) | (1 << 7), // pickupable, moveable, stackable
                ..ItemType::default()
            },
        );
        let door_pos = Position::new(200, 200, 7);
        for p in [door_pos, Position::new(201, 200, 7)] {
            place_bank(world, p);
        }
        let border = world.items.insert(Item::new_single(BORDER));
        world
            .internal_add_item_to_tile(door_pos, border, CylinderFlags::NO_LIMIT)
            .expect("border");
        let door = world.items.insert(Item::new_single(DOOR_TOP));
        world
            .internal_add_item_to_tile(door_pos, door, CylinderFlags::NO_LIMIT)
            .expect("door");
        (door, border)
    }

    /// `ClearField` moves only `Obj.getNextObject()` onward (`moveuse.c:494`): a border is
    /// Clip, before the Top door in field order (`map.c:641`), so it stays.
    #[test]
    fn clear_field_leaves_border_below_the_door() {
        let mut world = minimal_world();
        let (door, border) = door_field_with_border(&mut world);
        world.clear_field(door, None);
        assert_eq!(
            world.items.get(border).and_then(|i| i.parent),
            Some(Cylinder::Tile {
                pos: Position::new(200, 200, 7)
            })
        );
    }

    /// `MoveAllObjects` moves with `NoMerge = true` (`moveuse.c:450`): 50 gold pushed onto
    /// 30 gold stays a separate pile.
    #[test]
    fn clear_field_does_not_merge_stacks() {
        let mut world = minimal_world();
        let (door, _) = door_field_with_border(&mut world);
        let east = Position::new(201, 200, 7);
        let pushed = world.items.insert(Item::new(GOLD, 50));
        world
            .internal_add_item_to_tile(Position::new(200, 200, 7), pushed, CylinderFlags::NO_LIMIT)
            .expect("gold on door");
        let lying = world.items.insert(Item::new(GOLD, 30));
        world
            .internal_add_item_to_tile(east, lying, CylinderFlags::NO_LIMIT)
            .expect("gold east");

        world.clear_field(door, None);

        let mut counts: Vec<u16> = world
            .map
            .get_tile(east)
            .expect("east")
            .body()
            .down_items()
            .iter()
            .filter_map(|&iid| world.items.get(iid).map(|i| i.count))
            .collect();
        counts.sort_unstable();
        assert_eq!(counts, vec![30, 50]);
    }

    /// The corpus recurses to the field end before moving (`moveuse.c:447`), so the items
    /// after the creatures move first and the creature last.
    #[test]
    fn clear_field_moves_items_before_creatures() {
        use tfs_rust_common::ConnId;
        let mut world = minimal_world();
        let (door, _) = door_field_with_border(&mut world);
        let door_pos = Position::new(200, 200, 7);
        let gold = world.items.insert(Item::new(GOLD, 50));
        world
            .internal_add_item_to_tile(door_pos, gold, CylinderFlags::NO_LIMIT)
            .expect("gold on door");
        let walker = insert_player(&mut world, test_player("OnDoor", door_pos));
        world.map.register_creature_at(door_pos, walker);
        let conn = ConnId(7);
        crate::test_support::insert_spectator_player(
            &mut world,
            conn,
            test_player("Viewer", Position::new(203, 200, 7)),
        );
        world.sessions.outgoing.clear();

        world.clear_field(door, None);

        let packets: Vec<&[u8]> = world
            .sessions
            .outgoing
            .get(&conn)
            .map_or_else(Vec::new, |pkts| pkts.iter().map(|p| p.as_ref()).collect());
        // Gold leaves the door field at stackpos 4 (ground, border, door, creature, gold)...
        assert_eq!(packets.first(), Some(&&[0x6C, 200, 0, 200, 0, 7, 4][..]));
        // ...and the creature is added east last (`0x6A` carrying a creature, `0x61`).
        let last = packets.last().copied().unwrap_or_default();
        assert_eq!(
            (last.first(), last.get(7)),
            (Some(&0x6A), Some(&0x61)),
            "creature moves after the gold: {packets:02x?}"
        );
        assert_eq!(
            world.items.get(gold).and_then(|i| i.parent),
            Some(Cylinder::Tile {
                pos: Position::new(201, 200, 7)
            })
        );
    }
}
