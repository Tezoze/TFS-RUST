//! 7.72 paralyze, convince creature, animate dead and desintegrate runes: the
//! `UseMagicItem` arms of spells 54, 12, 83 and 78 (`magic.cc:4277`, `:4179`, `:4309`,
//! `:4304`), `MagicGoStrength` (`magic.cc:2258`), `Convince` (`magic.cc:2602`),
//! `RaiseDead` and `CleanupField`.

use tfs_rust_common::ItemTypeId;
use tfs_rust_common::enums::ConditionType;
use tfs_rust_common::{Position, WorldType};

use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::{CreatureKind, creature_immune_paralyze, speed_mdact};
use crate::game_world::GameWorld;
use crate::ids::{CreatureId, ItemId};
use crate::player::active_vocation::effective_vocation_id;
use crate::refused::LogRefused;
use crate::return_value::ReturnValue;

pub(crate) const PARALYZE: ItemTypeId = ItemTypeId(3165);
pub(crate) const CONVINCE: ItemTypeId = ItemTypeId(3177);
pub(crate) const ANIMATE_DEAD: ItemTypeId = ItemTypeId(3203);
pub(crate) const DESINTEGRATE: ItemTypeId = ItemTypeId(3197);
/// Spell 54, the same words in every version. Using the rune costs what the spell costs.
const PARALYZE_WORDS: &str = "ad,ana, ani";
/// `SpellList[54]`: Mana 1400, SoulPoints 3 (`magic.cc:4867-4875`), for a data pack that does
/// not have the spell.
const PARALYZE_COST_772: (i32, i32) = (1400, 3);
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
        let Some(p) = self.creatures.player(cid) else {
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
    /// `MagicGoStrength(Actor, Target, Mana, SoulPoints, -101, 1)` with the two costs of
    /// `SpellList[54]`: 1400 and 3, in 7.4 900 and 0 (docs/740.md). Paralyze does not check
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
        if self.settings.pvp.world_type == WorldType::NoPvp
            && self.is_peaceful_772(cid)
            && self.is_peaceful_772(target)
        {
            return Err(ReturnValue::YouMayNotAttackThisPlayer);
        }
        let (mana, soul) = self
            .spells
            .get_instant_by_words(PARALYZE_WORDS)
            .map_or(PARALYZE_COST_772, |s| (s.mana as i32, s.soul as i32));
        self.rune_check_mana_cost(cid, mana, soul, 1000)?;

        // `SetMDAct(-Act - 20)` then `SetTimer(SKILL_GO_STRENGTH, 1, 10, 10, -1)`.
        let go_act = self
            .creatures
            .get(target)
            .map_or(0, |k| k.base().base_speed);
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
            non_lethal: false,
            full_player_damage: false,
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
        let target_is_player = self.creatures.player(target).is_some();
        if target_is_player {
            self.send_player_icons(target);
        }
        self.announce_creature_speed(target);

        // `BlockLogout(60, Target->Type == PLAYER)`, then the two effects.
        if self.creatures.player(cid).is_some() {
            let block_pz = self.attack_blocks_pz(cid, target);
            self.player_block_logout_infight(cid, block_pz);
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
        let actor_is_player = self.creatures.player(cid).is_some();
        let summoned = self
            .creatures
            .get(cid)
            .map_or(0, |k| k.base().summoned_creatures);
        if actor_is_player && summoned >= 2 {
            return Err(ReturnValue::CannotControlMoreCreatures);
        }
        if self.settings.pvp.world_type == WorldType::NoPvp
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
        let delay = match self.settings.pvp.world_type {
            WorldType::PvpEnforced => 1000,
            WorldType::NoPvp | WorldType::Pvp => 2000,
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
    /// `crnonpl.cc:3139-3142`: `Home = 0`, so `MonsterhomeInRange` never leashes it again.
    fn convince_monster_772(&mut self, master: CreatureId, slave: CreatureId) {
        self.notify_monsterhome_of_death(slave);
        let master_is_player = self.creatures.player(master).is_some();
        let previous = self.creatures.get(slave).and_then(|k| k.base().master);
        if let Some(m) = self.creatures.monster_mut(slave) {
            m.base.bind_master(master, master_is_player);
            m.base.drop_loot = false;
            m.base.skill_loss = false;
            // `home_radius <= 0` is `Home == 0`: the summon follows its master anywhere.
            m.home_radius = 0;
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
    pub(crate) fn corpse_type_772(&self, type_id: ItemTypeId) -> Option<u8> {
        let t = self.items_db.items.get(&type_id)?;
        if !t.is_corpse() {
            return None;
        }
        Some(if (4240..=4248).contains(&type_id.get()) {
            0
        } else {
            1
        })
    }

    /// The field's objects in 7.72 map order (`GetFirstObject` / `getNextObject`).
    fn rune_field_items(&self, pos: Position) -> Vec<ItemId> {
        self.map
            .get_tile(pos)
            .map_or_default(|t| t.body().script_stack_item_ids().collect())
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
        let delay = match self.settings.pvp.world_type {
            WorldType::PvpEnforced => 1000,
            WorldType::NoPvp | WorldType::Pvp => 2000,
        };
        self.rune_check_mana_cost(cid, 0, 0, delay)?;
        self.remove_item_count(corpse, -1).log_refused();
        // `CreateMonster(33, x, y, z, 0, Actor->ID, true)`: its own `SearchFreeField(2)`.
        let place_at = self.search_free_field(field, 2).unwrap_or(field);
        let master_is_player = self.creatures.player(cid).is_some();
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
                self.remove_item_count(id, -1).log_refused();
            }
        }
        self.broadcast_magic_effect(dest, EFFECT_POFF);
        if self.creatures.player(cid).is_some() {
            self.player_block_logout_infight(cid, true);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        TEST_SYNTHETIC_GROUND_WP, beat_driven_test_world, ensure_walkable_tile, insert_monster,
        insert_player, test_player,
    };
    use tfs_rust_common::{DataPaths, MechanicsVersion, ProtocolVersion};

    /// Using the rune costs what the version's Paralyze spell costs, whatever its name.
    #[test]
    fn using_a_paralyze_rune_costs_the_spell_cost() {
        let data = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        for (version, mana, soul) in [
            (MechanicsVersion::V740, 900, 0),
            (ProtocolVersion::V772.into(), 1400, 3),
            (ProtocolVersion::V860.into(), 1400, 3),
        ] {
            let mut runtime = tfs_rust_lua::LuaRuntime::new().expect("runtime");
            runtime
                .set_data_paths(DataPaths::for_version(data.as_path(), version))
                .expect("data paths");
            let mut world = beat_driven_test_world();
            world.spells = std::sync::Arc::new(runtime.load_spell_scripts(&data).expect("spells"));
            let path = data.join("defs/vocations.lua");
            world.vocations = std::sync::Arc::new(
                tfs_rust_content::vocations::VocationRegistry::load(&path).expect("vocations"),
            );
            let pos = Position::new(100, 100, 7);
            let target_pos = Position::new(101, 100, 7);
            ensure_walkable_tile(&mut world.map, pos, TEST_SYNTHETIC_GROUND_WP);
            ensure_walkable_tile(&mut world.map, target_pos, TEST_SYNTHETIC_GROUND_WP);
            let mut druid = test_player("Druid", pos);
            druid.vocation_id = VOCATION_DRUID;
            druid.mana = mana - 1;
            druid.max_mana = 2000;
            druid.economy.soul = soul;
            let cid = insert_player(&mut world, druid);
            let target = insert_monster(&mut world, "Rat", target_pos, 200);

            let refused = world.rune_paralyze(cid, Some(target));
            assert_eq!(refused, Err(ReturnValue::NotEnoughMana), "{version}");
            world.creatures.player_mut(cid).expect("druid").mana = mana;
            assert_eq!(world.rune_paralyze(cid, Some(target)), Ok(()), "{version}");
            let p = world.creatures.player(cid).expect("druid");
            assert_eq!((p.mana, p.economy.soul), (0, 0), "{version}");
        }
    }

    /// `TMonster::Convince` clears the home (`crnonpl.cc:3139-3142`): no spawn-box leash after.
    #[test]
    fn convinced_monster_loses_home_leash() {
        let mut world = beat_driven_test_world();
        let home = Position::new(100, 100, 7);
        let far = Position::new(101, 100, 7);
        ensure_walkable_tile(&mut world.map, home, TEST_SYNTHETIC_GROUND_WP);
        ensure_walkable_tile(&mut world.map, far, TEST_SYNTHETIC_GROUND_WP);
        let master = insert_monster(&mut world, "Rat", Position::new(102, 102, 7), 200);
        let slave = insert_monster(&mut world, "Rat", home, 200);
        if let Some(m) = world.creatures.monster_mut(slave) {
            m.spawn_position = Position::new(90, 100, 7);
            m.home_radius = 1;
        }
        assert!(!world.monster_move_possible_planning(slave, far, false));
        world.convince_monster_772(master, slave);
        assert!(world.monster_move_possible_planning(slave, far, false));
    }
}
