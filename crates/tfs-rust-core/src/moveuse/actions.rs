//! `ExecuteAction` (`moveuse.cc:946-1493`), one arm per action. An `Err` is the action's
//! `RESULT`: the caller logs it and the rule goes on, as `ExecuteAction`'s catch does.

use tfs_rust_common::Position;
use tfs_rust_common::enums::CombatType;
use tfs_rust_lua::moveuse::{MoveUseAction, MoveUseKind, MoveUseObject, MoveUseObjects};

use super::objects::MoveUseThing;
use crate::combat::{CombatDamage, CombatParams};
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;

fn pos((x, y, z): (u16, u16, u8)) -> Position {
    Position { x, y, z }
}

fn offset(p: Position, (dx, dy, dz): (i32, i32, i32)) -> Position {
    Position {
        x: (i32::from(p.x) + dx) as u16,
        y: (i32::from(p.y) + dy) as u16,
        z: (i32::from(p.z) + dz) as u8,
    }
}

/// `DAMAGE_*` bits (`enums.hh:148-157`) as the combat path's types.
fn damage_combat_type(damage_type: i32) -> Option<CombatType> {
    Some(match damage_type {
        0x0001 => CombatType::Physical,
        0x0002 => CombatType::Earth,
        0x0004 => CombatType::Fire,
        0x0008 => CombatType::Energy,
        0x0020 => CombatType::PoisonPeriodic,
        0x0040 => CombatType::FirePeriodic,
        0x0080 => CombatType::EnergyPeriodic,
        0x0100 => CombatType::LifeDrain,
        0x0200 => CombatType::ManaDrain,
        _ => return None,
    })
}

/// `TALK_INFO_MESSAGE` on the 7.72 wire.
const MESSAGE_INFO_DESCR: u8 = 0x16;

/// `EFFECT_ENERGY` (`enums.hh`).
const EFFECT_ENERGY: u8 = 11;

/// `TALK_ANIMAL_LOW` (`enums.hh:667`).
const TALK_ANIMAL_LOW: u8 = 16;

impl GameWorld {
    /// One `moveuse.dat` action. Actions that make or find an object store it in `Temp`.
    pub(crate) fn moveuse_action(
        &mut self,
        kind: MoveUseKind,
        objects: &mut MoveUseObjects,
        action: &MoveUseAction,
    ) -> Result<(), String> {
        use MoveUseAction as A;
        let set_temp = |objects: &mut MoveUseObjects, t: Option<MoveUseThing>| {
            objects.temp = t.map_or(MoveUseObject::None, MoveUseThing::to_object);
        };
        // `Delete(Obj, IsUseEvent ? 1 : -1)` (`moveuse.cc:1393-1408`).
        let delete_count = if kind.is_use_event() { 1 } else { -1 };
        match action {
            A::CreateOnMap {
                pos: p,
                type_id,
                value,
            } => {
                let t = self.mu_create_on_map(pos(*p), *type_id, *value);
                set_temp(objects, t);
            }
            A::Create {
                obj,
                type_id,
                value,
            } => {
                let near = self.mu_object(objects, *obj).ok_or("Create: no object")?;
                let t = self.mu_create_near(near, *type_id, *value);
                set_temp(objects, t);
            }
            A::MonsterOnMap { pos: p, monster } => self.mu_monster(pos(*p), monster),
            A::Monster { obj, monster } => {
                let p = self.mu_object_pos(objects, *obj)?;
                self.mu_monster(p, monster);
            }
            A::EffectOnMap { pos: p, effect } => self.broadcast_magic_effect(pos(*p), *effect),
            A::Effect { obj, effect } => {
                let p = self.mu_object_pos(objects, *obj)?;
                self.broadcast_magic_effect(p, *effect);
            }
            A::TextOnMap {
                pos: p,
                text,
                radius,
            } => self.mu_text_effect(text, pos(*p), *radius),
            A::Text { obj, text, radius } => {
                let p = self.mu_object_pos(objects, *obj)?;
                self.mu_text_effect(text, p, *radius);
            }
            A::ChangeOnMap {
                pos: p,
                old_type,
                new_type,
                value,
            } => {
                let t = self.mu_first_spec_object(pos(*p), *old_type);
                set_temp(objects, t);
                let t = t.ok_or_else(|| format!("ChangeOnMap: no object {old_type} on {p:?}"))?;
                self.mu_change(t, *new_type, *value);
            }
            A::Change {
                obj,
                new_type,
                value,
            } => {
                let t = self.mu_object(objects, *obj).ok_or("Change: no object")?;
                self.mu_change(t, *new_type, *value);
            }
            A::ChangeRel {
                obj,
                rel,
                old_type,
                new_type,
                value,
            } => {
                let at = offset(self.mu_object_pos(objects, *obj)?, *rel);
                let t = self.mu_first_spec_object(at, *old_type);
                set_temp(objects, t);
                let t = t.ok_or_else(|| format!("ChangeRel: no object {old_type} on {at:?}"))?;
                self.mu_change(t, *new_type, *value);
            }
            A::SetQuestValue { obj, quest, value } => {
                let c = self
                    .mu_player(self.mu_object(objects, *obj))
                    .ok_or("SetQuestValue: not a player")?;
                self.player_set_storage(c, *quest, *value)?;
            }
            A::Damage {
                attacker,
                victim,
                damage_type,
                amount,
            } => self.mu_damage(objects, *attacker, *victim, *damage_type, *amount)?,
            A::MoveTopOnMap {
                pos: p,
                type_id,
                to,
            } => {
                let first = self
                    .mu_first_spec_object(pos(*p), *type_id)
                    .ok_or_else(|| format!("MoveTopOnMap: no object {type_id} on {p:?}"))?;
                let above = self.mu_objects_above(first);
                self.mu_move_all_objects(&above, pos(*to), None, true);
            }
            A::MoveTop { obj, to } => {
                let t = self.mu_object(objects, *obj).ok_or("MoveTop: no object")?;
                let above = self.mu_objects_above(t);
                self.mu_move_all_objects(&above, pos(*to), None, true);
            }
            A::MoveTopRel { obj, rel } => {
                let t = self
                    .mu_object(objects, *obj)
                    .ok_or("MoveTopRel: no object")?;
                let dest = offset(self.mu_object_pos(objects, *obj)?, *rel);
                let above = self.mu_objects_above(t);
                self.mu_move_all_objects(&above, dest, None, true);
            }
            A::Move { obj, to } => {
                let t = self.mu_object(objects, *obj).ok_or("Move: no object")?;
                self.mu_move_one_object(t, pos(*to));
            }
            A::MoveRel {
                obj,
                reference,
                rel,
            } => {
                let t = self.mu_object(objects, *obj).ok_or("MoveRel: no object")?;
                let dest = offset(self.mu_object_pos(objects, *reference)?, *rel);
                self.mu_move_one_object(t, dest);
            }
            A::DeleteTopOnMap { pos: p, type_id } => {
                let first = self
                    .mu_first_spec_object(pos(*p), *type_id)
                    .ok_or_else(|| format!("DeleteTopOnMap: no object {type_id} on {p:?}"))?;
                // `DeleteAllObjects(First, First, true)`: everything from `First` up, last
                // first, except `First` and creatures.
                let mut chain = vec![first];
                chain.extend(self.mu_objects_above(first));
                for &t in chain.iter().rev() {
                    if t == first {
                        continue;
                    }
                    if matches!(t, MoveUseThing::Creature(_)) {
                        // The decompile logs and stops the walk here.
                        break;
                    }
                    self.mu_delete(t, -1);
                }
            }
            A::DeleteOnMap { pos: p, type_id } => {
                let t = self
                    .mu_first_spec_object(pos(*p), *type_id)
                    .ok_or_else(|| format!("DeleteOnMap: no object {type_id} on {p:?}"))?;
                self.mu_delete(t, delete_count);
            }
            A::Delete { obj } => {
                let t = self.mu_object(objects, *obj).ok_or("Delete: no object")?;
                self.mu_delete(t, delete_count);
            }
            A::DeleteInInventory {
                obj,
                type_id,
                value,
            } => {
                let c = match self.mu_object(objects, *obj) {
                    Some(MoveUseThing::Creature(c)) => c,
                    _ => return Err("DeleteInInventory: not a creature".into()),
                };
                // `DeleteAtCreature(ID, Type, 1, Value)` (`operate.cc:2750`): the first
                // `GetInventoryObject` match loses one piece (`Delete(Obj, -1)`, or one off a
                // cumulative pile).
                let found = self
                    .mu_inventory_object(c, *type_id, *value)
                    .ok_or_else(|| format!("DeleteInInventory: no {type_id} at the creature"))?;
                let cumulative = self
                    .items_db
                    .items
                    .get(type_id)
                    .is_some_and(|t| t.stackable());
                self.mu_delete(found, if cumulative { 1 } else { -1 });
            }
            A::Description { obj, creature } => {
                let c = self
                    .mu_player(self.mu_object(objects, *creature))
                    .ok_or("Description: not a player")?;
                let t = self
                    .mu_object(objects, *obj)
                    .ok_or("Description: no object")?;
                self.mu_description(c, t);
            }
            A::SetStart { obj, pos: p } => {
                let c = self
                    .mu_player(self.mu_object(objects, *obj))
                    .ok_or("SetStart: not a player")?;
                self.mu_set_start(c, pos(*p))?;
            }
            A::LoadDepot {
                pos: p,
                type_id,
                creature,
                depot,
            } => {
                let c = self
                    .mu_player(self.mu_object(objects, *creature))
                    .ok_or("LoadDepot: not a player")?;
                let MoveUseThing::Item(locker) = self
                    .mu_first_spec_object(pos(*p), *type_id)
                    .ok_or_else(|| format!("LoadDepot: no object {type_id} on {p:?}"))?
                else {
                    return Err("LoadDepot: the depot is a creature".into());
                };
                self.mu_load_depot(c, locker, *depot);
            }
            A::SaveDepot {
                pos: p,
                type_id,
                creature,
                ..
            } => {
                self.mu_player(self.mu_object(objects, *creature))
                    .ok_or("SaveDepot: not a player")?;
                self.mu_first_spec_object(pos(*p), *type_id)
                    .ok_or_else(|| format!("SaveDepot: no object {type_id} on {p:?}"))?;
                // The depot lives with the player and is saved with the player (logout,
                // server save), so there is nothing to write back or clear here.
            }
            A::SendMail { obj } => {
                if let Some(MoveUseThing::Item(i)) = self.mu_object(objects, *obj) {
                    self.send_mail(i);
                }
            }
            A::SetAttribute { .. }
            | A::ChangeAttribute { .. }
            | A::WriteName { .. }
            | A::WriteText { .. }
            | A::Logout { .. }
            | A::MoveAllOnMap { .. }
            | A::MoveAll { .. }
            | A::MoveAllRel { .. }
            | A::Retrieve { .. }
            | A::DeleteAllOnMap { .. } => {
                return Err(format!("moveuse action not ported yet: {action:?}"));
            }
        }
        Ok(())
    }

    fn mu_object_pos(
        &self,
        objects: &MoveUseObjects,
        r: tfs_rust_lua::moveuse::MoveUseRef,
    ) -> Result<Position, String> {
        self.mu_object(objects, r)
            .and_then(|t| self.mu_coordinates(t))
            .ok_or_else(|| format!("moveuse: object {r:?} has no position"))
    }

    /// `CreateMonster(Race, x, y, z, 0, 0, true)`.
    /// `CreateMonster(Race, x, y, z, 0, 0, true)` (`crnonpl.cc:3202`): placed on a free field
    /// near the spot, then `EFFECT_ENERGY` where it stands.
    fn mu_monster(&mut self, at: Position, monster: &str) {
        let placed = match self.lua_script_create_monster(monster, at.x, at.y, at.z, true, false) {
            Ok(Some(raw)) => self
                .creatures
                .get(CreatureId::from(slotmap::KeyData::from_ffi(raw)))
                .map(|k| k.position()),
            _ => None,
        };
        match placed {
            Some(pos) => self.broadcast_magic_effect(pos, EFFECT_ENERGY),
            None => tracing::debug!(monster, ?at, "moveuse: monster not placed"),
        }
    }

    /// `TextEffect(Text, x, y, z, Radius)` (`moveuse.cc:922-944`): an anonymous
    /// `TALK_ANIMAL_LOW` line at the position for players in the square.
    fn mu_text_effect(&mut self, text: &str, at: Position, radius: i32) {
        use tfs_rust_net::codec::wire::CreatureSayWire;
        let r = radius.max(0) as u16;
        let viewers = self.spectator_players_in_box(at, r, r, true);
        for (conn, _viewer, viewer_pos) in viewers {
            let same = viewer_pos.z == at.z;
            let far = radius > 30 || (radius > 7 && viewer_pos.z <= 7 && at.z <= 7);
            if !(same || far) {
                continue;
            }
            let pkt = self.codec.encode_creature_say(
                0,
                &CreatureSayWire {
                    speaker_name: String::new(),
                    level: 0,
                    speak_type: TALK_ANIMAL_LOW,
                    pos: at,
                    text: text.into(),
                },
            );
            self.enqueue_outgoing(conn, pkt.into_bytes());
        }
    }

    /// `Victim->Damage(Attacker, Damage, DamageType)` (`moveuse.cc:1110-1141`).
    fn mu_damage(
        &mut self,
        objects: &MoveUseObjects,
        attacker: tfs_rust_lua::moveuse::MoveUseRef,
        victim: tfs_rust_lua::moveuse::MoveUseRef,
        damage_type: i32,
        amount: i32,
    ) -> Result<(), String> {
        let attacker = match self.mu_object(objects, attacker) {
            Some(MoveUseThing::Creature(c)) => Some(c),
            Some(MoveUseThing::Item(i)) => self.field_owner_attacker(Some(i)),
            None => None,
        };
        let victim = match self.mu_object(objects, victim) {
            Some(MoveUseThing::Creature(c)) => c,
            _ => return Err("Damage: victim is not a creature".into()),
        };
        let ct = damage_combat_type(damage_type)
            .ok_or_else(|| format!("Damage: unknown damage type {damage_type}"))?;
        let armor = (ct == CombatType::Physical).then(|| self.mu_armor(victim));
        self.combat_execute_with_stimulus(
            attacker,
            victim,
            &CombatDamage {
                primary: (ct, -amount),
                secondary: (CombatType::Undefined, 0),
            },
            &CombatParams {
                armor,
                ..CombatParams::default()
            },
        );
        Ok(())
    }

    fn mu_armor(&self, cid: CreatureId) -> i32 {
        match self.creatures.get(cid) {
            Some(CreatureKind::Player(_)) => self.player_get_armor_strength(cid),
            Some(CreatureKind::Monster(_)) => self.monster_get_armor_strength(cid),
            _ => 0,
        }
    }

    /// `SendMessage(Connection, TALK_INFO_MESSAGE, "%s.", GetInfo(Obj))`.
    fn mu_description(&mut self, player: CreatureId, thing: MoveUseThing) {
        let MoveUseThing::Item(item) = thing else {
            return;
        };
        let Some(text) = self
            .items
            .get(item)
            .and_then(|i| self.items_db.items.get(&i.item_type))
            // The item table stores the 7.72 `Description` with a period appended; moveuse.cc
            // Description prints the raw text as "%s.".
            .map(|t| {
                let d = t.description.trim();
                d.strip_suffix('.').unwrap_or(d).to_string()
            })
            .filter(|d| !d.is_empty())
        else {
            return;
        };
        let _ = self.lua_script_player_send_text_message(
            slotmap::Key::data(&player).as_ffi(),
            MESSAGE_INFO_DESCR,
            format!("{text}."),
        );
    }
}
