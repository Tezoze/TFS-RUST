//! `CheckCondition` (`moveuse.cc:86-373`), one arm per condition.

use tfs_rust_common::Position;
use tfs_rust_lua::moveuse::{MoveUseCondition, MoveUseKind, MoveUseObjects};

use super::objects::{MoveUseThing, TYPEID_CREATURE};
use crate::game_world::GameWorld;
use crate::game_world::lifecycle::LogoutPossible;
use crate::ids::{CreatureId, ItemId};
use crate::tile::Tile;

fn pos((x, y, z): (u16, u16, u8)) -> Position {
    Position { x, y, z }
}

impl GameWorld {
    /// One `moveuse.dat` condition. Conditions that find an object store it in `Temp`.
    pub(crate) fn moveuse_condition(
        &mut self,
        _kind: MoveUseKind,
        objects: &mut MoveUseObjects,
        condition: &MoveUseCondition,
    ) -> Result<bool, String> {
        use MoveUseCondition as C;
        Ok(match condition {
            C::IsPosition { obj, pos: p } => self
                .mu_object(objects, *obj)
                .and_then(|t| self.mu_coordinates(t))
                .is_some_and(|at| at == pos(*p)),
            C::IsType { obj, type_id } => self
                .mu_object(objects, *obj)
                .is_some_and(|t| self.mu_type(t) == *type_id),
            C::IsCreature { obj } => {
                matches!(
                    self.mu_object(objects, *obj),
                    Some(MoveUseThing::Creature(_))
                )
            }
            C::IsPlayer { obj } => self.mu_player(self.mu_object(objects, *obj)).is_some(),
            C::IsPeaceful { obj } => match self.mu_object(objects, *obj) {
                Some(MoveUseThing::Creature(c)) => self.creature_is_peaceful(c),
                _ => false,
            },
            C::MayLogout { obj } => self
                .mu_player(self.mu_object(objects, *obj))
                .is_some_and(|c| self.player_logout_possible(c) == LogoutPossible::Ok),
            C::HasLevel { obj, op, value } => match self.mu_object(objects, *obj) {
                Some(MoveUseThing::Creature(c)) => {
                    op.compare(i64::from(self.mu_creature_level(c)), i64::from(*value))
                }
                _ => false,
            },
            C::HasRight { obj, right } => self
                .mu_player(self.mu_object(objects, *obj))
                .is_some_and(|c| self.mu_has_right(c, right)),
            C::HasQuestValue {
                obj,
                quest,
                op,
                value,
            } => self
                .mu_player(self.mu_object(objects, *obj))
                .is_some_and(|c| {
                    op.compare(i64::from(self.mu_quest_value(c, *quest)), i64::from(*value))
                }),
            C::CountObjects { obj, op, value } => {
                let n = self
                    .mu_object(objects, *obj)
                    .and_then(|t| self.mu_coordinates(t))
                    .map_or(0, |p| self.mu_tile_chain(p).len());
                op.compare(n as i64, i64::from(*value))
            }
            C::CountObjectsOnMap { pos: p, op, value } => {
                op.compare(self.mu_tile_chain(pos(*p)).len() as i64, i64::from(*value))
            }
            C::IsObjectThere { pos: p, type_id } => {
                let found = self.mu_first_spec_object(pos(*p), *type_id);
                objects.temp = found.map_or(Default::default(), MoveUseThing::to_object);
                found.is_some()
            }
            C::IsCreatureThere { pos: p } => {
                let found = self.mu_first_spec_object(pos(*p), TYPEID_CREATURE);
                objects.temp = found.map_or(Default::default(), MoveUseThing::to_object);
                found.is_some()
            }
            C::IsPlayerThere { pos: p } => {
                let found = self.mu_first_spec_object(pos(*p), TYPEID_CREATURE);
                objects.temp = found.map_or(Default::default(), MoveUseThing::to_object);
                self.mu_player(found).is_some()
            }
            C::IsObjectInInventory {
                obj,
                type_id,
                count,
            } => match self.mu_object(objects, *obj) {
                Some(MoveUseThing::Creature(c)) => {
                    let found = self.mu_inventory_object(c, *type_id, *count);
                    objects.temp = found.map_or(Default::default(), MoveUseThing::to_object);
                    found.is_some()
                }
                _ => false,
            },
            C::IsProtectionZone { obj } => self
                .mu_object(objects, *obj)
                .and_then(|t| self.mu_coordinates(t))
                .is_some_and(|p| self.mu_is_protection_zone(p)),
            C::IsHouse { obj } => self
                .mu_object(objects, *obj)
                .and_then(|t| self.mu_coordinates(t))
                .is_some_and(|p| self.mu_house_id(p).is_some()),
            C::IsHouseOwner { obj, creature } => {
                let house = self
                    .mu_object(objects, *obj)
                    .and_then(|t| self.mu_coordinates(t))
                    .and_then(|p| self.mu_house_id(p));
                match (house, self.mu_player(self.mu_object(objects, *creature))) {
                    (Some(h), Some(c)) => self.mu_is_house_owner(h, c),
                    _ => false,
                }
            }
            C::Random { percent } => self.parity_random(1, 100) <= *percent,
            C::HasFlag { obj, flag } => match self.mu_object(objects, *obj) {
                Some(t) => self.mu_has_flag(t, flag)?,
                None => false,
            },
            C::HasInstanceAttribute {
                obj,
                attribute,
                op,
                value,
            } => match self.mu_object(objects, *obj) {
                Some(t) => {
                    let a = self.mu_instance_attribute(t, attribute)?;
                    op.compare(i64::from(a), i64::from(*value))
                }
                None => false,
            },
            C::HasProfession { obj, profession } => self
                .mu_player(self.mu_object(objects, *obj))
                .is_some_and(|c| self.mu_effective_profession(c) == *profession),
            C::TestSkill { .. } | C::IsDressed { .. } => {
                return Err(format!("moveuse condition not ported yet: {condition:?}"));
            }
        })
    }

    /// `getObjectType().getFlag(FLAG)` for the flags the rules name. `Clip` is the
    /// `objects.srv` border layer, the items' always-on-top order 1; a creature has none.
    fn mu_has_flag(&self, thing: MoveUseThing, flag: &str) -> Result<bool, String> {
        let MoveUseThing::Item(i) = thing else {
            return Ok(false);
        };
        let ty = self
            .items
            .get(i)
            .and_then(|it| self.items_db.items.get(&it.item_type));
        match flag.to_ascii_lowercase().as_str() {
            "clip" => Ok(ty.is_some_and(|t| t.always_on_top() && t.always_on_top_order == 1)),
            other => Err(format!("HasFlag: flag {other} not ported")),
        }
    }

    /// `Obj.getAttribute(INSTANCEATTRIBUTE)` for the attributes the rules name. The item's
    /// fluid subtype holds the 7.72 liquid number (`FLUID_BLOOD = 5`).
    fn mu_instance_attribute(&self, thing: MoveUseThing, attribute: &str) -> Result<i32, String> {
        let MoveUseThing::Item(i) = thing else {
            return Ok(0);
        };
        let Some(item) = self.items.get(i) else {
            return Ok(0);
        };
        match attribute.to_ascii_lowercase().as_str() {
            "containerliquidtype" | "poolliquidtype" => Ok(i32::from(item.fluid_type())),
            other => Err(format!(
                "HasInstanceAttribute: attribute {other} not ported"
            )),
        }
    }

    /// `TPlayer::GetEffectiveProfession` (`crplayer.cc:1115`) as a 7.72 `PROFESSION_*`
    /// number: 1 knight, 2 paladin, 3 sorcerer, 4 druid, promotion removed.
    fn mu_effective_profession(&self, cid: CreatureId) -> i32 {
        let Some(stored) = self.player_stored_vocation_id(cid) else {
            return 0;
        };
        let id = crate::player::active_vocation::effective_vocation_id(&self.vocations, stored);
        let name = self
            .vocations
            .get(id)
            .map(|v| v.name.to_ascii_lowercase())
            .unwrap_or_default();
        if name.contains("knight") {
            1
        } else if name.contains("paladin") {
            2
        } else if name.contains("sorcerer") {
            3
        } else if name.contains("druid") {
            4
        } else {
            0
        }
    }

    fn mu_creature_level(&self, cid: CreatureId) -> u32 {
        match self.creatures.player(cid) {
            Some(p) => p.level.max(0) as u32,
            None => 0,
        }
    }

    /// `CheckRight` for the rights `moveuse.dat` asks about.
    fn mu_has_right(&self, cid: CreatureId, right: &str) -> bool {
        match right {
            "PREMIUM_ACCOUNT" => self.player_is_premium(cid),
            // Gamemaster groups (`access`) carry the special move/use right.
            "SPECIAL_MOVEUSE" => self.creatures.player(cid).is_some_and(|p| {
                self.groups
                    .groups
                    .get(&p.group_id)
                    .is_some_and(|g| g.access)
            }),
            _ => {
                tracing::warn!(right, "moveuse HasRight: unknown right");
                false
            }
        }
    }

    /// `GetQuestValue`: 0 when never set (`crplayer.cc:1161-1170`).
    pub(crate) fn mu_quest_value(&self, cid: CreatureId, quest: u32) -> i32 {
        self.creatures
            .player(cid)
            .and_then(|p| p.persist.as_ref())
            .and_then(|b| b.storage.iter().find(|(k, _)| *k == quest).map(|(_, v)| *v))
            .unwrap_or(0)
    }

    /// `GetInventoryObject(CreatureID, Type, Value)` (`info.cc:458-500`): first inside the
    /// containers worn in each body slot (depth first), then the body slots themselves. For
    /// liquid containers and keys `Value` must match too (`GetRowObject`, `info.cc:433-456`).
    pub(crate) fn mu_inventory_object(
        &self,
        cid: CreatureId,
        type_id: u16,
        value: i32,
    ) -> Option<MoveUseThing> {
        let slots: Vec<ItemId> = self
            .creatures
            .player(cid)?
            .equipment_slots
            .iter()
            .flatten()
            .copied()
            .collect();
        for &body in &slots {
            if let Some(cont) = self.container_registry.get(body) {
                let row: Vec<ItemId> = cont.items.to_vec();
                if let Some(found) = self.mu_row_object(&row, type_id, value, true) {
                    return Some(MoveUseThing::Item(found));
                }
            }
        }
        for &body in &slots {
            if let Some(found) = self.mu_row_object(&[body], type_id, value, false) {
                return Some(MoveUseThing::Item(found));
            }
        }
        None
    }

    fn mu_row_object(
        &self,
        row: &[ItemId],
        type_id: u16,
        value: i32,
        recurse: bool,
    ) -> Option<ItemId> {
        for &id in row {
            if recurse && let Some(cont) = self.container_registry.get(id) {
                let inner: Vec<ItemId> = cont.items.to_vec();
                if let Some(found) = self.mu_row_object(&inner, type_id, value, true) {
                    return Some(found);
                }
            }
            let Some(item) = self.items.get(id) else {
                continue;
            };
            if item.item_type != type_id {
                continue;
            }
            let Some(it) = self.items_db.items.get(&type_id) else {
                continue;
            };
            let liquid_ok = !it.is_fluid_container() || i32::from(item.fluid_type()) == value;
            let key_ok = !it.is_key() || i32::from(item.action_id()) == value;
            if liquid_ok && key_ok {
                return Some(id);
            }
        }
        None
    }

    fn mu_is_protection_zone(&self, p: Position) -> bool {
        self.map
            .get_tile(p)
            .is_some_and(|t| t.body().flags & crate::tile::flags::PROTECTIONZONE != 0)
    }

    fn mu_house_id(&self, p: Position) -> Option<u32> {
        match self.map.get_tile(p) {
            Some(Tile::House(h)) if h.house_id != 0 => Some(h.house_id),
            _ => None,
        }
    }

    fn mu_is_house_owner(&self, house_id: u32, cid: CreatureId) -> bool {
        let Some(guid) = self.creatures.player(cid).map(|p| p.guid) else {
            return false;
        };
        self.houses.house_id_for_owner(guid) == Some(house_id)
    }
}
