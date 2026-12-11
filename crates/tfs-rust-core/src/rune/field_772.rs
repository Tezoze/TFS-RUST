//! 7.72 field, wall and bomb runes: `CreateField`, `CreateFieldWall` and
//! `MassCreateField` (`magic.cc:984-1310`) as `UseMagicItem` calls them
//! (`magic.cc:4208-4320`).

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::{Position, WorldType};

use crate::combat::disc_offsets;
use crate::creature::MonsterFieldType;
use crate::cylinder::CylinderFlags;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::item::Item;
use crate::item::attributes::ItemAttributes;
use crate::login_out::creature_wire_id;
use crate::return_value::ReturnValue;
use crate::tile::MapStackEntry;

/// `FIELD_TYPE_*` a rune lays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuneField {
    Fire,
    Poison,
    Energy,
    MagicWall,
}

/// `GetSpecialObject(MAGICFIELD_MAGICWALL)`.
const ITEM_MAGICWALL: u16 = 2128;
/// `ANIMATION_FIRE` / `ANIMATION_ENERGY` (`enums.hh:14-15`).
const ANIMATION_FIRE: u8 = 4;
const ANIMATION_ENERGY: u8 = 5;

/// What a field/wall/bomb rune does in its `UseMagicItem` arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldRune {
    /// `CreateField(Actor, Dest, 0, 0, Type)`.
    Single(RuneField),
    /// `CreateFieldWall(Actor, Dest, 0, 0, Type, Width)`.
    Wall(RuneField, i32),
    /// `MassCreateField(Actor, Dest, 0, 0, Type, Radius)`.
    Mass(RuneField, usize),
}

/// The field runes' arms (`magic.cc:4208-4320`): spells 17, 25-28, 32, 33, 55, 86, 91.
pub(crate) fn field_rune(rune_id: ItemTypeId) -> Option<FieldRune> {
    Some(match rune_id {
        ItemTypeId(3192) => FieldRune::Mass(RuneField::Fire, 2),
        ItemTypeId(3188) => FieldRune::Single(RuneField::Fire),
        ItemTypeId(3172) => FieldRune::Single(RuneField::Poison),
        ItemTypeId(3164) => FieldRune::Single(RuneField::Energy),
        ItemTypeId(3190) => FieldRune::Wall(RuneField::Fire, 2),
        ItemTypeId(3176) => FieldRune::Wall(RuneField::Poison, 2),
        ItemTypeId(3166) => FieldRune::Wall(RuneField::Energy, 3),
        ItemTypeId(3149) => FieldRune::Mass(RuneField::Energy, 2),
        ItemTypeId(3180) => FieldRune::Single(RuneField::MagicWall),
        ItemTypeId(3173) => FieldRune::Mass(RuneField::Poison, 2),
        _ => return None,
    })
}

fn animation(field: RuneField) -> u8 {
    if field == RuneField::Fire {
        ANIMATION_FIRE
    } else {
        ANIMATION_ENERGY
    }
}

/// `GetDirection(dx, dy)` (`magic.cc:890`) turned into `CreateFieldWall`'s step
/// (`magic.cc:1219-1258`); `None` is `DIRECTION_NONE`.
fn wall_step(dx: i32, dy: i32) -> Option<(i32, i32)> {
    const NS: (i32, i32) = (1, 0);
    const EW: (i32, i32) = (0, 1);
    const SW_NE: (i32, i32) = (1, 1);
    const SE_NW: (i32, i32) = (-1, 1);
    if dx == 0 {
        return (dy != 0).then_some(NS);
    }
    let tangent = (-dy * 256) / dx;
    Some(if tangent >= 618 {
        NS
    } else if tangent >= 106 {
        SW_NE
    } else if tangent >= -106 {
        EW
    } else if tangent >= -618 {
        SE_NW
    } else {
        NS
    })
}

fn offset(pos: Position, dx: i32, dy: i32) -> Option<Position> {
    let x = u16::try_from(i32::from(pos.x) + dx).ok()?;
    let y = u16::try_from(i32::from(pos.y) + dy).ok()?;
    Some(Position::new(x, y, pos.z))
}

impl GameWorld {
    /// 772 `FieldPossible` (`info.cc:728`): the first object must be a bank, and no
    /// non-creature object may be `UNPASS` or `UNLAY`. A magic wall also needs every
    /// object, creatures included, to be passable.
    pub(crate) fn field_possible_772(&self, pos: Position, magic_wall: bool) -> bool {
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let chain = tile.body().map_object_chain();
        let Some(MapStackEntry::Ground(server_id)) = chain.first() else {
            return false;
        };
        if !self.items_db.is_terrain_bank(*server_id) {
            return false;
        }
        let blocks = |type_id: ItemTypeId| {
            self.items_db
                .items
                .get(&type_id)
                .is_some_and(|t| t.is_unpassable() || t.is_unlay())
        };
        for entry in &chain {
            match entry {
                // Creature objects are `UNPASS`.
                MapStackEntry::Creature(_) => {
                    if magic_wall {
                        return false;
                    }
                }
                MapStackEntry::Ground(sid) => {
                    if blocks(*sid) {
                        return false;
                    }
                }
                MapStackEntry::Item(item_id) => {
                    let Some(item) = self.items.get(*item_id) else {
                        return false;
                    };
                    if blocks(item.item_type) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// `CreateField(x, y, z, FieldType, Owner, Peaceful)` (`magic.cc:984`).
    fn create_field_772(&mut self, cid: CreatureId, pos: Position, field: RuneField) {
        let kind = match field {
            RuneField::Fire => MonsterFieldType::Fire,
            RuneField::Poison => MonsterFieldType::Poison,
            RuneField::Energy => MonsterFieldType::Energy,
            RuneField::MagicWall => {
                if !self.field_possible_772(pos, true) {
                    return;
                }
                let owner = self
                    .creatures
                    .get(cid)
                    .map(|kind| creature_wire_id(cid, kind));
                let mut item = Item::new_single(ITEM_MAGICWALL);
                if let Some(owner) = owner {
                    item.attributes
                        .get_or_insert_with(|| Box::new(ItemAttributes::new()))
                        .set_owner(owner);
                }
                let iid = self.items.insert(item);
                if self
                    .internal_add_item_to_tile(pos, iid, CylinderFlags::NONE)
                    .is_err()
                {
                    self.items.remove(iid);
                }
                return;
            }
        };
        self.monster_create_field(cid, pos, kind);
    }

    fn rune_field_delay(&self) -> u64 {
        match self.settings.pvp.world_type {
            WorldType::PvpEnforced => 1000,
            WorldType::NoPvp | WorldType::Pvp => 2000,
        }
    }

    /// The `BlockLogout(60, true)` at the end of each field spell for fire, poison and
    /// energy (`magic.cc:1091`, `:1180`, `:1308`).
    fn rune_field_block_logout(&mut self, cid: CreatureId, field: RuneField) {
        if field != RuneField::MagicWall && self.creatures.player(cid).is_some() {
            self.player_block_logout_infight(cid, true);
        }
    }

    /// Runs a field rune's arm. `Err` is the result thrown inside the arm.
    pub(crate) fn cast_field_rune_772(
        &mut self,
        cid: CreatureId,
        rune: FieldRune,
        dest: Position,
    ) -> Result<(), ReturnValue> {
        let Some(actor) = self.creatures.get(cid).map(|k| k.position()) else {
            return Err(ReturnValue::NotPossible);
        };
        if dest.x == 0xFFFF {
            return Err(ReturnValue::NotPossible);
        }
        match rune {
            FieldRune::Single(field) => {
                // `CreateField(Actor, Target, ...)` (`magic.cc:1056`).
                if !self.field_possible_772(dest, field == RuneField::MagicWall) {
                    return Err(ReturnValue::NotEnoughRoom);
                }
                self.rune_field_checks(cid, actor, dest)?;
                self.broadcast_distance_shoot(actor, dest, animation(field));
                self.create_field_772(cid, dest, field);
                self.rune_field_block_logout(cid, field);
            }
            FieldRune::Mass(field, radius) => {
                // `MassCreateField` (`magic.cc:1124`).
                self.rune_field_checks(cid, actor, dest)?;
                if actor != dest {
                    self.broadcast_distance_shoot(actor, dest, animation(field));
                }
                for (dx, dy) in disc_offsets(radius) {
                    let Some(pos) = offset(dest, dx, dy) else {
                        continue;
                    };
                    if self.tile_in_protection_zone(pos) || !self.map.throw_possible(dest, pos, 0) {
                        continue;
                    }
                    self.create_field_772(cid, pos, field);
                }
                self.rune_field_block_logout(cid, field);
            }
            FieldRune::Wall(field, width) => {
                // `CreateFieldWall` (`magic.cc:1187`).
                self.rune_field_checks(cid, actor, dest)?;
                if actor != dest {
                    self.broadcast_distance_shoot(actor, dest, animation(field));
                }
                let (sx, sy) = wall_step(
                    i32::from(dest.x) - i32::from(actor.x),
                    i32::from(dest.y) - i32::from(actor.y),
                )
                .ok_or(ReturnValue::NotEnoughRoom)?;
                self.create_field_772(cid, dest, field);
                let diagonal = sx != 0 && sy != 0;
                for i in 1..=width {
                    let mut spots = vec![(i * sx, i * sy)];
                    if diagonal {
                        spots.push((i * sx, (i - 1) * sy));
                    }
                    spots.push((-i * sx, -i * sy));
                    if diagonal {
                        spots.push((-i * sx, -(i - 1) * sy));
                    }
                    for (dx, dy) in spots {
                        let Some(pos) = offset(dest, dx, dy) else {
                            continue;
                        };
                        if self.map.throw_possible(actor, pos, 0)
                            && !self.tile_in_protection_zone(pos)
                        {
                            self.create_field_772(cid, pos, field);
                        }
                    }
                }
                self.rune_field_block_logout(cid, field);
            }
        }
        Ok(())
    }

    /// `CheckAffectedPlayers`, `ThrowPossible` (`CANNOTTHROW`) and `CheckMana(0, 0,
    /// Delay)`, shared by the three field spells.
    fn rune_field_checks(
        &mut self,
        cid: CreatureId,
        actor: Position,
        dest: Position,
    ) -> Result<(), ReturnValue> {
        if !self.check_affected_players(cid, dest) {
            return Err(ReturnValue::TurnSecureModeToAttackUnmarkedPlayers);
        }
        if !self.map.throw_possible(actor, dest, 0) {
            return Err(ReturnValue::CannotThrow);
        }
        let delay = self.rune_field_delay();
        self.rune_check_mana(cid, delay);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wall_step_follows_get_direction() {
        assert_eq!(wall_step(0, -3), Some((1, 0)));
        assert_eq!(wall_step(0, 0), None);
        assert_eq!(wall_step(-2, 0), Some((0, 1)));
        assert_eq!(wall_step(-1, -1), Some((-1, 1)));
        assert_eq!(wall_step(2, -2), Some((1, 1)));
        assert_eq!(wall_step(1, 3), Some((1, 0)));
    }
}
