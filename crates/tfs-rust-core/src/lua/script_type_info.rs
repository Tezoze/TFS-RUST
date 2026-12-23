//! Reads for scripts about item types, monster types, vocations, guilds and sight.

use slotmap::Key;
use tfs_rust_common::{
    ItemTypeId, Position, ScriptCreatureId, ScriptItemTypeInfo, ScriptLootInfo,
    ScriptMonsterTypeInfo, ScriptVocationInfo,
};
use tfs_rust_content::monsters::LootBlock;

use crate::combat::math::req_skill_tries;
use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::player::combat::SkillNr;

/// TFS `SKILL_MAGLEVEL` (`enums.h:294`).
const SKILL_MAGLEVEL: i32 = 7;

fn loot_info(block: &LootBlock) -> ScriptLootInfo {
    ScriptLootInfo {
        item_id: block.id,
        chance: block.chance,
        max_count: block.countmax,
        sub_type: block.sub_type,
        action_id: block.action_id,
        text: block.text.clone(),
        child_loot: block.child_loot.iter().map(loot_info).collect(),
    }
}

impl GameWorld {
    pub(crate) fn script_item_type_info(&self, item_type: u16) -> Option<ScriptItemTypeInfo> {
        let it = self.items_db.items.get(&ItemTypeId(item_type))?;
        Some(ScriptItemTypeInfo {
            type_tag: it.type_tag,
            group: it.group,
            attack: it.attack,
            defense: it.defense,
            extra_defense: it.extra_defense,
            armor: it.armor,
            weapon_type: it.weapon_type,
            shoot_range: it.shoot_range,
            hit_chance: i32::from(it.hit_chance),
            ammo_type: it.ammo_type,
            slot_position: it.slot_position,
            decay_to: it.decay_to,
            capacity: it.max_items,
            min_req_level: it.min_req_level,
            min_req_magic_level: it.min_req_magic_level,
            is_rune: it.is_rune(),
            is_door: it.is_door(),
            is_magic_field: it.is_magic_field(),
            is_pickupable: it.takeable(),
            is_blocking: it.block_solid() || it.block_projectile(),
            is_writable: it.can_write_text,
            is_readable: it.can_read_text(),
        })
    }

    pub(crate) fn script_monster_type_info(&self, name: &str) -> Option<ScriptMonsterTypeInfo> {
        let m = self.monsters_db.get_by_name(name)?;
        Some(ScriptMonsterTypeInfo {
            name_description: m.name_description.clone(),
            max_health: m.health_max,
            experience: m.experience,
            race: m.race.clone(),
            corpse_id: m.outfit.corpse_id,
            base_speed: m.speed,
            armor: m.defenses.armor.unwrap_or(0),
            defense: m.defenses.defense.unwrap_or(0),
            max_summons: m.max_summons,
            is_hostile: m.flags.is_hostile,
            is_pushable: m.flags.pushable,
            look_head: m.outfit.look_head,
            look_body: m.outfit.look_body,
            look_legs: m.outfit.look_legs,
            look_feet: m.outfit.look_feet,
            look_addons: m.outfit.look_addons,
            loot: m.loot.iter().map(loot_info).collect(),
        })
    }

    pub(crate) fn script_vocation_info(&self, vocation_id: i32) -> Option<ScriptVocationInfo> {
        let v = self.vocations.get(vocation_id)?;
        Some(ScriptVocationInfo {
            name: v.name.clone(),
            description: v.description.clone(),
            max_soul: v.soul_max,
            health_gain: v.gain_hp,
            mana_gain: v.gain_mana,
            capacity_gain: v.gain_cap,
            attack_speed: v.attack_speed_ms,
            base_speed: v.base_speed,
        })
    }

    /// Tries from `level - 1` to `level` on the server's own curve, the one
    /// `skill_increase` / `magic_increase` walk. `None` for an unknown vocation or skill.
    pub(crate) fn script_vocation_required_tries(
        &self,
        vocation_id: i32,
        skill: i32,
        level: i32,
    ) -> Option<u64> {
        let v = self.vocations.get(vocation_id)?;
        let tries = &self.mechanics.profile.skill_tries;
        // Totals beyond the largest number differ by 0; no level is free.
        let at_least_some = |n: u64, trains: bool| if n == 0 && trains { u64::MAX } else { n };
        let hooks = &self.mechanics.hooks;
        if skill == SKILL_MAGLEVEL {
            return Some(at_least_some(
                req_skill_tries(
                    hooks,
                    -1,
                    level,
                    tries.magic_skill_base,
                    f64::from(v.mana_multiplier),
                    tries.magic_min_level,
                ),
                level > tries.magic_min_level,
            ));
        }
        let idx = SkillNr::from_tfs_skill_id(skill)?.try_index();
        let min = tries.min_level[idx];
        Some(at_least_some(
            req_skill_tries(
                hooks,
                idx as i32,
                level,
                tries.skill_base[idx],
                f64::from(v.skill_multipliers[idx]),
                min,
            ),
            level > min,
        ))
    }

    pub(crate) fn script_guild_members_online(&self, guild_id: u32) -> Vec<ScriptCreatureId> {
        self.creatures
            .iter()
            .filter(|(_, kind)| {
                matches!(kind, CreatureKind::Player(p) if p.social.guild_id == Some(guild_id))
            })
            .map(|(cid, _)| cid.data().as_ffi())
            .collect()
    }

    pub(crate) fn script_tile_item_count(
        &self,
        pos: Position,
        item_type: ItemTypeId,
        sub_type: i32,
    ) -> u32 {
        let (Some(tile), Some(it)) = (self.map.get_tile(pos), self.items_db.items.get(&item_type))
        else {
            return 0;
        };
        tile.body()
            .script_stack_item_ids()
            .filter_map(|iid| self.items.get(iid))
            .filter(|item| item.item_type == item_type)
            .map(|item| match item.count_by_type(it, sub_type) {
                // The count of a rune or a vial is its charges or its liquid.
                n if !it.stackable() => n.min(1),
                n => n,
            })
            .sum()
    }
}
