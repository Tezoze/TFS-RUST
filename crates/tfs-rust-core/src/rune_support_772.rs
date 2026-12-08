//! 7.72 paralyze, convince creature, animate dead and desintegrate runes: the
//! `UseMagicItem` arms of spells 54, 12, 83 and 78 (`magic.cc:4277`, `:4179`, `:4309`,
//! `:4304`), `MagicGoStrength` (`magic.cc:2258`), `Convince` (`magic.cc:2602`),
//! `RaiseDead` and `CleanupField`.

use slotmap::Key;
use tfs_rust_common::enums::ConditionType;
use tfs_rust_common::{Position, WorldType};

use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::{CreatureKind, creature_immune_paralyze, speed_mdact};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::player::active_vocation::effective_vocation_id;
use crate::return_value::ReturnValue;

pub(crate) const PARALYZE: u16 = 3165;
pub(crate) const CONVINCE: u16 = 3177;
pub(crate) const ANIMATE_DEAD: u16 = 3203;
pub(crate) const DESINTEGRATE: u16 = 3197;
/// `SpellList[54]`: Mana 1400, SoulPoints 3 (`magic.cc:4867-4875`).
const PARALYZE_MANA: i32 = 1400;
const PARALYZE_SOUL: i32 = 3;
/// `PROFESSION_DRUID`.
const VOCATION_DRUID: i32 = 2;
const EFFECT_POFF: u8 = 3;
const EFFECT_BONE_HIT: u8 = 10;
const EFFECT_MAGIC_BLUE: u8 = 13;
const EFFECT_MAGIC_RED: u8 = 14;
const EFFECT_MAGIC_GREEN: u8 = 15;

impl GameWorld {
    /// `CheckMana(Actor, ManaPoints, SoulPoints, Delay)` (`magic.cc:731`) with a cost:
    /// `NOTENOUGHMANA` / `NOTENOUGHSOULPOINTS` unless the player has unlimited mana,
    /// then the cost, the player data and the spell clock.
    pub(crate) fn rune_check_mana_cost(
        &mut self,
        cid: CreatureId,
        mana: i32,
        soul: i32,
        delay_ms: u64,
    ) -> Result<(), ReturnValue> {
        let Some(CreatureKind::Player(p)) = self.creatures.get(cid) else {
            return Ok(());
        };
        let unlimited =
            self.player_has_flag(cid, crate::player_flags::PLAYER_FLAG_HAS_INFINITE_MANA);
        if !unlimited {
            if p.mana < mana {
                return Err(ReturnValue::NotEnoughMana);
            }
            if p.economy.soul < soul {
                return Err(ReturnValue::NotEnoughSoul);
            }
        }
        self.spell_spend_mana(cid, mana.max(0) as u32, soul.max(0) as u32);
        self.player_apply_spell_exhaust_ms(cid, delay_ms);
        Ok(())
    }

    /// Spell 54: `NOCREATURE` without a target, `NOTUSABLE` unless a druid, then
    /// `MagicGoStrength(Actor, Target, 1400, 3, -101, 1)`. Paralyze does not check
    /// secure mode: `MagicGoStrength` has no `CheckAffectedPlayers`.
    pub(crate) fn rune_paralyze(
        &mut self,
        cid: CreatureId,
        target: Option<CreatureId>,
    ) -> Result<(), ReturnValue> {
        let target = target.ok_or(ReturnValue::CanOnlyUseThisRuneOnCreatures)?;
        let vocation = match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => effective_vocation_id(&self.vocations, p.vocation_id),
            _ => 0,
        };
        if vocation != VOCATION_DRUID {
            return Err(ReturnValue::CannotUseThisObject);
        }
        if self
            .creatures
            .get(target)
            .is_some_and(creature_immune_paralyze)
        {
            return Err(ReturnValue::NotPossible);
        }
        if self.pvp_config.world_type == WorldType::NoPvp
            && self.is_peaceful_772(cid)
            && self.is_peaceful_772(target)
        {
            return Err(ReturnValue::YouMayNotAttackThisPlayer);
        }
        self.rune_check_mana_cost(cid, PARALYZE_MANA, PARALYZE_SOUL, 1000)?;

        // `SetMDAct(-Act - 20)` then `SetTimer(SKILL_GO_STRENGTH, 1, 10, 10, -1)`.
        let go_act = self
            .creatures
            .get(target)
            .map(|k| k.base().base_speed)
            .unwrap_or(0);
        let cond = ActiveCondition {
            id: 0,
            sub_id: 0,
            ctype: ConditionType::Paralyze,
            data: ConditionData::Speed {
                flat_delta: speed_mdact(go_act, -101),
            },
            timer_rounds_left: Some(1),
            skill_count: 10,
            skill_max_count: 10,
            field_dot: false,
        };
        if let Some(kind) = self.creatures.get_mut(target) {
            kind.base_mut()
                .active_conditions
                .retain(|c| !matches!(c.ctype, ConditionType::Haste | ConditionType::Paralyze));
        }
        crate::combat::apply_condition(&mut self.creatures, target, cond);
        if let Some(kind) = self.creatures.get_mut(target) {
            Self::recompute_speed_from_conditions(kind.base_mut());
        }
        let target_is_player = matches!(self.creatures.get(target), Some(CreatureKind::Player(_)));
        if target_is_player {
            self.send_player_icons(target);
        }
        self.announce_creature_speed(target);

        // `BlockLogout(60, Target->Type == PLAYER)`, then the two effects.
        if matches!(self.creatures.get(cid), Some(CreatureKind::Player(_))) {
            self.player_block_logout_infight(cid, target_is_player);
        }
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_GREEN);
        }
        if let Some(pos) = self.creatures.get(target).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_RED);
        }
        Ok(())
    }

    /// Spell 12: `NOCREATURE` without a target, then `Convince(Actor, Target)`.
    pub(crate) fn rune_convince(
        &mut self,
        cid: CreatureId,
        target: Option<CreatureId>,
    ) -> Result<(), ReturnValue> {
        let target = target.ok_or(ReturnValue::CanOnlyUseThisRuneOnCreatures)?;
        let race = match self.creatures.get(target) {
            Some(CreatureKind::Monster(m)) => m.base.name.clone(),
            _ => return Err(ReturnValue::YouMayNotAttackThisPlayer),
        };
        let actor_is_player = matches!(self.creatures.get(cid), Some(CreatureKind::Player(_)));
        let summoned = self
            .creatures
            .get(cid)
            .map(|k| k.base().summoned_creatures)
            .unwrap_or(0);
        if actor_is_player && summoned >= 2 {
            return Err(ReturnValue::CannotControlMoreCreatures);
        }
        if self.pvp_config.world_type == WorldType::NoPvp
            && self.is_peaceful_772(cid)
            && self.is_peaceful_772(target)
        {
            return Err(ReturnValue::YouMayNotAttackThisPlayer);
        }
        let Some((convinceable, cost)) = self
            .monsters_db
            .get_by_name(&race)
            .map(|m| (m.flags.convinceable, m.mana_cost as i32))
        else {
            return Err(ReturnValue::NotPossible);
        };
        if !convinceable {
            return Err(ReturnValue::NotPossible);
        }
        let delay = match self.pvp_config.world_type {
            WorldType::PvpEnforced => 1000,
            _ => 2000,
        };
        self.rune_check_mana_cost(cid, cost, 0, delay)?;
        self.convince_monster_772(cid, target);
        if let Some(pos) = self.creatures.get(cid).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, EFFECT_MAGIC_BLUE);
        }
        if let Some(pos) = self.creatures.get(target).map(|k| k.position()) {
            self.broadcast_magic_effect(pos, EFFECT_BONE_HIT);
        }
        Ok(())
    }

    /// `TMonster::Convince` (`crnonpl.cc:3132`): the monster leaves its home, changes
    /// master and restarts its list with a 100 ms wait. Its target stays.
    fn convince_monster_772(&mut self, master: CreatureId, slave: CreatureId) {
        self.notify_monsterhome_of_death(slave);
        let master_is_player = matches!(self.creatures.get(master), Some(CreatureKind::Player(_)));
        let previous = self.creatures.get(slave).and_then(|k| k.base().master);
        if let Some(CreatureKind::Monster(m)) = self.creatures.get_mut(slave) {
            m.base.bind_master(master, master_is_player);
            m.base.drop_loot = false;
            m.base.skill_loss = false;
        }
        if let Some(previous) = previous {
            self.note_summon_released(previous);
        }
        self.note_summon_bound(master);
        self.creature_todo_clear(slave);
        self.enqueue_creature_wait(slave, 100);
        self.todo_start(slave);
    }

    /// 7.72 `CORPSETYPE`: 0 for the human corpses (`objects.srv` 4240-4248), 1 for every
    /// other corpse; `None` without the `CORPSE` flag.
    fn corpse_type_772(&self, type_id: u16) -> Option<u8> {
        let t = self.items_db.items.get(&type_id)?;
        if !t.is_corpse() {
            return None;
        }
        Some(if (4240..=4248).contains(&type_id) {
            0
        } else {
            1
        })
    }

    /// The field's objects in 7.72 map order (`GetFirstObject` / `getNextObject`).
    fn rune_field_items(&self, pos: Position) -> Vec<ItemId> {
        self.map
            .get_tile(pos)
            .map(|t| t.body().script_stack_item_ids().collect())
            .unwrap_or_default()
    }

    /// `OUTOFRANGE` unless the field is next to the actor on its floor.
    fn rune_next_to_actor(&self, cid: CreatureId, pos: Position) -> Result<(), ReturnValue> {
        let Some(actor) = self.creatures.get(cid).map(|k| k.position()) else {
            return Err(ReturnValue::NotPossible);
        };
        let distance = (i32::from(actor.x) - i32::from(pos.x))
            .abs()
            .max((i32::from(actor.y) - i32::from(pos.y)).abs());
        if pos.x == 0xFFFF || distance > 1 || actor.z != pos.z {
            return Err(ReturnValue::DestinationOutOfReach);
        }
        Ok(())
    }

    /// `RaiseDead(Actor, Dest, 0, 0)` (`magic.cc:1971`): a non-human corpse next to the
    /// actor becomes a skeleton that serves it.
    pub(crate) fn rune_raise_dead(
        &mut self,
        cid: CreatureId,
        dest: Position,
    ) -> Result<(), ReturnValue> {
        self.rune_next_to_actor(cid, dest)?;
        let corpse = self.rune_field_items(dest).into_iter().find(|id| {
            self.items
                .get(*id)
                .and_then(|i| self.corpse_type_772(i.item_type))
                == Some(1)
        });
        let Some(corpse) = corpse else {
            return Err(ReturnValue::CannotUseThisObject);
        };
        let field = match self.search_free_field(dest, 1) {
            Some(p) if !self.tile_in_protection_zone(p) => p,
            _ => return Err(ReturnValue::NotEnoughRoom),
        };
        let delay = match self.pvp_config.world_type {
            WorldType::PvpEnforced => 1000,
            _ => 2000,
        };
        self.rune_check_mana_cost(cid, 0, 0, delay)?;
        let _ = self.lua_script_item_remove(corpse.data().as_ffi(), -1);
        // `CreateMonster(33, x, y, z, 0, Actor->ID, true)`: its own `SearchFreeField(2)`.
        let place_at = self.search_free_field(field, 2).unwrap_or(field);
        let master_is_player = matches!(self.creatures.get(cid), Some(CreatureKind::Player(_)));
        let _ = self.monster_create_summon_at(cid, master_is_player, "skeleton", true, place_at);
        Ok(())
    }

    /// `CleanupField(Actor, Dest, 0, 0)` (`magic.cc:1347`): every movable object but
    /// human corpses goes, then a POFF and `BlockLogout(60, true)`.
    pub(crate) fn rune_cleanup_field(
        &mut self,
        cid: CreatureId,
        dest: Position,
    ) -> Result<(), ReturnValue> {
        self.rune_next_to_actor(cid, dest)?;
        self.rune_check_mana_cost(cid, 0, 0, 1000)?;
        for id in self.rune_field_items(dest) {
            let Some(type_id) = self.items.get(id).map(|i| i.item_type) else {
                continue;
            };
            let movable = self
                .items_db
                .items
                .get(&type_id)
                .is_some_and(|t| t.moveable());
            if movable && self.corpse_type_772(type_id) != Some(0) {
                let _ = self.lua_script_item_remove(id.data().as_ffi(), -1);
            }
        }
        self.broadcast_magic_effect(dest, EFFECT_POFF);
        if matches!(self.creatures.get(cid), Some(CreatureKind::Player(_))) {
            self.player_block_logout_infight(cid, true);
        }
        Ok(())
    }
}
