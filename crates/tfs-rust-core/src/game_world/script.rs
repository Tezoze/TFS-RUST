//! Lua `ScriptContext` bridge over live `GameWorld` state.
//!
//! - TFS script API surface — `luascript.cpp` / `game.cpp`.

use slotmap::Key;
use tfs_rust_common::ItemTypeId;

use crate::creature::CreatureKind;
use crate::game_world::GameWorld;
use crate::inventory::slot_to_array_index;
use tfs_rust_common::PlayerGuid;
use tfs_rust_common::{ScriptCreatureId, ScriptItemId, ScriptThing};
use tfs_rust_content::spells::InstantSpellDef;

fn script_instant_from_def(d: &InstantSpellDef) -> tfs_rust_common::ScriptInstantSpell {
    tfs_rust_common::ScriptInstantSpell {
        name: d.name.clone(),
        words: d.words.clone(),
        level: d.level,
        magic_level: d.magic_level,
        mana: d.mana,
        mana_percent: d.mana_percent,
    }
}

impl tfs_rust_common::ScriptContext for GameWorld {
    fn get_creature(
        &self,
        id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<tfs_rust_common::ScriptCreatureData> {
        let cid = self.resolve_creature_from_script(id)?;
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => Some(tfs_rust_common::ScriptCreatureData {
                name: p.base.name.clone(),
                guid: p.guid.get(),
            }),
            CreatureKind::Monster(m) => Some(tfs_rust_common::ScriptCreatureData {
                name: m.base.name.clone(),
                guid: 0, // Monsters don't have GUIDs
            }),
            CreatureKind::Npc(n) => Some(tfs_rust_common::ScriptCreatureData {
                name: n.base.name.clone(),
                guid: 0, // NPCs don't have GUIDs
            }),
        }
    }

    fn get_item(
        &self,
        id: tfs_rust_common::ScriptItemId,
    ) -> Option<tfs_rust_common::ScriptItemRef> {
        self.resolve_item_u64(id)?;
        Some(tfs_rust_common::ScriptItemRef(id))
    }

    fn get_config_string(&self, key: &str) -> Option<String> {
        self.config.get_string(key).ok()
    }

    fn get_player_slot_item_id(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        slot: u8,
    ) -> Option<tfs_rust_common::ScriptItemId> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.get_player_inventory_item(cid, slot)
            .map(|i| i.data().as_ffi())
    }

    fn get_player_capacity(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<u32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.player_capacity_u32(cid)
    }

    fn get_player_free_capacity(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<u32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.player_free_capacity_u32(cid)
    }

    fn get_player_item_type_count(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        item_id: u16,
        sub_type: i32,
    ) -> Option<u32> {
        let item_id = ItemTypeId(item_id);
        let cid = self.resolve_creature_from_script(creature_id)?;
        Some(self.player_get_item_type_count(cid, item_id, sub_type))
    }

    fn get_item_data(
        &self,
        id: tfs_rust_common::ScriptItemId,
    ) -> Option<tfs_rust_common::ScriptItemData> {
        let iid = self.resolve_item_u64(id)?;
        let item = self.items.get(iid)?;
        let it = self.items_db.items.get(&item.item_type);
        let tw = it.map_or(0, |t| t.weight);
        let stack = it.is_some_and(|t| t.stackable());
        let w = item.total_weight_oz(tw, stack);
        Some(tfs_rust_common::ScriptItemData {
            item_type: item.item_type.get(),
            count: item.count,
            weight: w,
            name: it.map_or_default(|t| t.name.clone()),
            action_id: item.action_id(),
            unique_id: u32::from(item.unique_id()),
            is_store_item: item.is_store_item(),
            fluid_type: match it {
                Some(t) if t.is_fluid_container() || t.is_splash() => item.get_sub_type(t),
                _ => item.fluid_type(),
            },
            sub_type: it.map_or(item.count, |t| item.get_sub_type(t)),
        })
    }

    fn get_item_type_id_by_name(&self, name: &str) -> Option<u16> {
        self.item_type_id_by_name(name)
    }

    fn find_player_item_by_type(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        item_id: u16,
        depth_search: bool,
        sub_type: i32,
    ) -> Option<tfs_rust_common::ScriptItemId> {
        let item_id = ItemTypeId(item_id);
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.find_item_of_type(cid, item_id, depth_search, sub_type)
            .map(Self::item_to_script_id)
    }

    fn is_registered_container(&self, item_id: tfs_rust_common::ScriptItemId) -> bool {
        self.resolve_item_u64(item_id)
            .is_some_and(|i| self.script_is_registered_container(i))
    }

    fn get_container_data(
        &self,
        item_id: tfs_rust_common::ScriptItemId,
    ) -> Option<tfs_rust_common::ScriptContainerData> {
        let iid = self.resolve_item_u64(item_id)?;
        self.script_container_data(iid)
    }

    fn get_container_item_at(
        &self,
        container_id: tfs_rust_common::ScriptItemId,
        index: u32,
    ) -> Option<tfs_rust_common::ScriptItemId> {
        let cid = self.resolve_item_u64(container_id)?;
        self.script_container_item_at(cid, index)
            .map(Self::item_to_script_id)
    }

    fn get_container_items(
        &self,
        container_id: tfs_rust_common::ScriptItemId,
    ) -> Vec<tfs_rust_common::ScriptItemId> {
        let Some(root) = self.resolve_item_u64(container_id) else {
            return Vec::new();
        };
        self.script_container_items(root)
            .into_iter()
            .map(Self::item_to_script_id)
            .collect()
    }

    fn container_has_item(
        &self,
        container_id: tfs_rust_common::ScriptItemId,
        item_id: tfs_rust_common::ScriptItemId,
    ) -> bool {
        let (Some(root), Some(item)) = (
            self.resolve_item_u64(container_id),
            self.resolve_item_u64(item_id),
        ) else {
            return false;
        };
        self.script_container_has_item(root, item)
    }

    fn get_container_item_count_by_id(
        &self,
        container_id: tfs_rust_common::ScriptItemId,
        item_type: u16,
        sub_type: i32,
    ) -> u32 {
        let item_type = ItemTypeId(item_type);
        let Some(root) = self.resolve_item_u64(container_id) else {
            return 0;
        };
        self.script_container_item_count_by_id(root, item_type, sub_type)
    }

    fn get_player_container_id(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        container_id: tfs_rust_common::ScriptItemId,
    ) -> Option<u8> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        let root = self.resolve_item_u64(container_id)?;
        self.script_player_container_id(cid, root)
    }

    fn get_player_container_by_cid(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        client_cid: u8,
    ) -> Option<tfs_rust_common::ScriptItemId> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.script_player_container_by_cid(cid, client_cid)
            .map(Self::item_to_script_id)
    }

    fn get_player_container_index(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        client_cid: u8,
    ) -> Option<u16> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.script_player_container_index(cid, client_cid)
    }

    fn get_item_parent(
        &self,
        item_id: tfs_rust_common::ScriptItemId,
    ) -> Option<tfs_rust_common::ScriptCylinder> {
        let iid = self.resolve_item_u64(item_id)?;
        self.script_item_parent(iid)
    }

    fn get_item_top_parent(
        &self,
        item_id: tfs_rust_common::ScriptItemId,
    ) -> Option<tfs_rust_common::ScriptCylinder> {
        let iid = self.resolve_item_u64(item_id)?;
        self.script_item_top_parent(iid)
    }

    fn get_item_position(
        &self,
        item_id: tfs_rust_common::ScriptItemId,
    ) -> Option<tfs_rust_common::Position> {
        let iid = self.resolve_item_u64(item_id)?;
        self.script_item_position(iid)
    }

    fn get_player_food(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<u32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => Some(p.food_remaining),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    /// `player:getLevel()` — `Player::getLevel` (`player.h`).
    fn get_player_level(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<i32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => Some(p.level),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    /// `player:getEffectiveSkillLevel(skill)` — `luaPlayerGetEffectiveSkillLevel`.
    fn get_player_effective_skill(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        skill: i32,
    ) -> Option<i32> {
        let skill_nr = crate::player::combat::SkillNr::from_tfs_skill_id(skill)?;
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => {
                Some(p.skill_level_profile(skill_nr, &self.mechanics.profile))
            }
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    fn get_player_experience(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<u64> {
        self.script_player_experience(creature_id)
    }

    fn get_experience_for_level(&self, level: i32) -> Option<u64> {
        u32::try_from(level)
            .ok()
            .map(crate::creature::vocation::total_experience_for_level)
    }

    fn get_player_base_skill(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        skill: i32,
    ) -> Option<i32> {
        self.script_player_base_skill(creature_id, skill)
    }

    /// `player:isPzLocked()` — TFS `pzLocked`; 772 `earliest_protection_zone_round`.
    fn player_is_pz_locked(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<bool> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => Some(p.earliest_protection_zone_round > self.clock.round_nr),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    fn get_player_murder_timestamps(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Vec<i64> {
        let Some(cid) = self.resolve_creature_from_script(creature_id) else {
            return Vec::new();
        };
        match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p
                .murder_timestamps
                .iter()
                .copied()
                .filter(|&t| t != 0)
                .collect(),
            _ => Vec::new(),
        }
    }

    fn get_player_killer_end(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<i64> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => Some(p.playerkiller_end),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    /// `player:getStorageValue(key)` — `Player::getStorageValue` (`player.cpp`).
    fn get_player_storage_value(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        key: u32,
    ) -> i32 {
        let Some(cid) = self.resolve_creature_from_script(creature_id) else {
            return -1;
        };
        self.player_get_storage(cid, key)
    }

    /// `player:getAccountType()` — `accounts.type` tier (`enums.h:80-85`).
    fn get_player_account_type(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<u8> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => Some(p.account_type),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    /// `player:getVocation():getId()` backing read — `players.vocation`.
    fn get_player_vocation_id(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<i32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => Some(p.vocation_id),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    /// `player:hasFlag(flag)` — resolved `groups.xml` flag bits for `group_id`.
    /// Reuses `GameWorld::player_has_flag` (`player/stats.rs`), which resolves
    /// `groups.xml` via `flags_for_group` and tests the bit.
    fn player_has_flag(&self, creature_id: tfs_rust_common::ScriptCreatureId, flag: u64) -> bool {
        let Some(cid) = self.resolve_creature_from_script(creature_id) else {
            return false;
        };
        Self::player_has_flag(self, cid, flag)
    }

    /// `player:getCondition(type, id, subId)` — `luascript.cpp:2116`
    /// `Creature::getCondition`. LUA-4 read; scans active conditions for a
    /// match on `(ctype, sub_id)` and returns remaining ticks. `ctype` is the
    /// Lua-facing 772 bit-flag value, mapped via
    /// `condition_type_from_lua`.
    fn get_creature_condition(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        ctype: i32,
        _cond_id: i32,
        sub_id: u32,
    ) -> Option<i32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        let rust_ctype = crate::game_world::chat::condition_type_from_lua(ctype);
        self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => {
                for cond in &p.base.active_conditions {
                    if cond.ctype == rust_ctype
                        && cond.sub_id == sub_id
                        && let crate::condition::ConditionData::Generic { ticks } = cond.data
                    {
                        return Some(ticks);
                    }
                }
                None
            }
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    /// `Player(name)` constructor — `luascript.cpp` `luaPlayerCreate`. LUA-4
    /// read; resolves an online player by name via `player_by_name`.
    /// TFS `Game::getPlayerByName` is case-insensitive.
    fn get_player_by_name(&self, name: &str) -> Option<tfs_rust_common::ScriptCreatureId> {
        if let Some(cid) = self.player_by_name.get(name) {
            return Some(Self::creature_to_script_id(*cid));
        }
        self.player_by_name
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, cid)| Self::creature_to_script_id(*cid))
    }

    /// TFS `Game::getCreatureByName` — case-insensitive, first live match.
    fn get_creature_by_name(&self, name: &str) -> Option<tfs_rust_common::ScriptCreatureId> {
        // TFS checks the player name map first (`Game::getCreatureByName`); only then
        // walk NPCs and monsters (audit M4).
        if let Some(id) = self.get_player_by_name(name) {
            return Some(id);
        }
        self.creatures.iter().find_map(|(cid, kind)| {
            kind.base()
                .name
                .eq_ignore_ascii_case(name)
                .then(|| Self::creature_to_script_id(cid))
        })
    }

    fn get_player_town_id(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<i32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => Some(p.town_id),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    fn get_town_by_id(&self, town_id: u32) -> Option<tfs_rust_common::ScriptTownData> {
        self.map
            .towns
            .get(&town_id)
            .map(|t| tfs_rust_common::ScriptTownData {
                id: t.id,
                name: t.name.clone(),
                temple: t.temple_position,
            })
    }

    fn get_town_by_name(&self, name: &str) -> Option<tfs_rust_common::ScriptTownData> {
        self.map
            .towns
            .values()
            .find(|t| t.name.eq_ignore_ascii_case(name))
            .map(|t| tfs_rust_common::ScriptTownData {
                id: t.id,
                name: t.name.clone(),
                temple: t.temple_position,
            })
    }

    /// `player:getGroup():getId()` backing read — `players.group_id`.
    /// CH-6 talkaction access gating.
    fn get_player_group_id(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<u16> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => Some(p.group_id),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    /// `group:getAccess()` backing read — `groups.xml` `access` flag.
    /// CH-6 talkaction access gating.
    fn get_group_access(&self, group_id: u16) -> bool {
        self.groups.groups.get(&group_id).is_some_and(|g| g.access)
    }

    fn get_group_max_depot_items(&self, group_id: u16) -> u32 {
        self.groups
            .groups
            .get(&group_id)
            .map_or(2000, |g| g.max_depot_items)
    }

    fn get_group_max_vip_entries(&self, group_id: u16) -> u32 {
        self.groups
            .groups
            .get(&group_id)
            .map_or(20, |g| g.max_vip_entries)
    }

    /// `player:getPosition()` backing read — `Creature::getPosition`.
    /// CH-6 talkaction `sendMagicEffect` at player position.
    fn get_player_position(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<tfs_rust_common::Position> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).map(|k| k.position())
    }

    /// `player:getDirection()` — `Creature::getDirection` (`creature.h`).
    /// PC-3a: spell variant construction offsets the center position by one
    /// tile in the player's facing direction when `needDirection(true)` is set.
    fn get_player_direction(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<u8> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).map(|k| k.base().direction as u8)
    }

    fn get_player_last_login_saved(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<i64> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => Some(
                p.persist
                    .as_ref()
                    .map_or(0, |b| b.player_row.lastlogin as i64),
            ),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    fn get_player_last_logout(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<i64> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => Some(
                p.persist
                    .as_ref()
                    .map_or(0, |b| b.player_row.lastlogout as i64),
            ),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    fn get_player_sex(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<u8> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => Some(p.sex as u8),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    fn get_player_outfit(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<tfs_rust_common::ScriptOutfit> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        let base = self.creatures.get(cid)?.base();
        let o = &base.outfit;
        let mut outfit = tfs_rust_common::ScriptOutfit {
            look_type: o.look_type,
            look_head: o.look_head,
            look_body: o.look_body,
            look_legs: o.look_legs,
            look_feet: o.look_feet,
            look_addons: o.look_addons,
        };
        // TFS returns `getCurrentOutfit()`: the look of a running illusion counts.
        if let Some((look_type, _, colors)) = base.changed_look() {
            outfit.look_type = look_type;
            if let Some(colors) = colors {
                [
                    outfit.look_head,
                    outfit.look_body,
                    outfit.look_legs,
                    outfit.look_feet,
                ] = colors.map(i32::from);
                outfit.look_addons = 0;
            }
        }
        Some(outfit)
    }

    fn get_creature_health(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<i32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        Some(self.creatures.get(cid)?.base().health)
    }

    fn creature_is_dead(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<bool> {
        self.script_creature_is_dead(creature_id)
    }

    fn creature_can_see_position(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        pos: tfs_rust_common::Position,
    ) -> bool {
        self.script_creature_can_see_position(creature_id, pos)
    }

    fn get_creature_base_speed(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<i32> {
        self.script_creature_base_speed(creature_id)
    }

    fn creature_has_condition(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        ctype: i32,
        sub_id: Option<u32>,
    ) -> bool {
        self.script_creature_has_condition(creature_id, ctype, sub_id)
    }

    fn get_creature_target(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<tfs_rust_common::ScriptCreatureId> {
        self.script_creature_target(creature_id)
    }

    fn get_creature_follow(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<tfs_rust_common::ScriptCreatureId> {
        self.script_creature_follow(creature_id)
    }

    fn get_creature_damage_map(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<Vec<tfs_rust_common::ScriptDamageEntry>> {
        self.script_creature_damage_map(creature_id)
    }

    fn get_player_stat(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        stat: tfs_rust_common::ScriptPlayerStat,
    ) -> Option<u64> {
        self.script_player_stat(creature_id, stat)
    }

    fn get_player_skill_tries(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        skill: i32,
    ) -> Option<u64> {
        self.script_player_skill_tries(creature_id, skill)
    }

    fn get_player_skill_percent(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        skill: i32,
    ) -> Option<u8> {
        self.script_player_skill_percent(creature_id, skill)
    }

    fn player_can_learn_spell(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        name: &str,
    ) -> bool {
        self.script_player_can_learn_spell(creature_id, name)
    }

    fn player_has_blessing(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        index: i32,
    ) -> bool {
        self.script_player_has_blessing(creature_id, index)
    }

    fn get_monster_spawn_position(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<tfs_rust_common::Position> {
        self.script_monster_spawn_position(creature_id)
    }

    fn monster_is_idle(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<bool> {
        self.script_monster_is_idle(creature_id)
    }

    fn get_monster_by_name(&self, name: &str) -> Option<tfs_rust_common::ScriptCreatureId> {
        self.script_monster_by_name(name)
    }

    fn get_npc_by_name(&self, name: &str) -> Option<tfs_rust_common::ScriptCreatureId> {
        self.script_npc_by_name(name)
    }

    fn find_spectators(
        &self,
        query: tfs_rust_common::ScriptSpectatorQuery,
    ) -> Vec<tfs_rust_common::ScriptCreatureId> {
        self.script_find_spectators(query)
    }

    fn creature_counts(&self) -> tfs_rust_common::ScriptCreatureCounts {
        self.script_creature_counts()
    }

    fn list_town_ids(&self) -> Vec<u32> {
        self.script_list_town_ids()
    }

    fn get_game_state(&self) -> Option<i32> {
        self.script_game_state()
    }

    fn get_waypoint_position(&self, name: &str) -> Option<tfs_rust_common::Position> {
        self.script_waypoint_position(name)
    }

    fn get_party_invitees(&self, party_id: u32) -> Vec<tfs_rust_common::ScriptCreatureId> {
        self.script_party_invitees(party_id)
    }

    fn get_npc_speech_bubble(&self, npc_id: tfs_rust_common::ScriptCreatureId) -> Option<u8> {
        let cid = self.resolve_creature_from_script(npc_id)?;
        self.creatures.npc(cid).map(|n| n.speech_bubble)
    }

    fn get_creature_max_health(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<i32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        Some(self.creatures.get(cid)?.base().max_health)
    }

    fn get_vocation_promotion(&self, vocation_id: i32) -> Option<i32> {
        self.vocations.promoted_id(vocation_id)
    }

    fn get_vocation_demotion(&self, vocation_id: i32) -> Option<i32> {
        self.vocations.demotion_id(vocation_id)
    }

    fn vocation_exists(&self, vocation_id: i32) -> bool {
        self.vocations.get(vocation_id).is_some()
    }

    fn get_outfit_info(&self, look_type: i32) -> Option<(String, bool)> {
        if look_type < 0 || look_type > i32::from(u16::MAX) {
            return None;
        }
        self.outfits_db
            .get_by_looktype(look_type as u16)
            .map(|o| (o.name.clone(), o.premium))
    }

    /// `ItemType:isStackable()` backing read — `ItemType::stackable`.
    /// CH-6 talkaction `/i` count clamping.
    fn get_item_type_is_stackable(&self, item_type: u16) -> bool {
        let item_type = ItemTypeId(item_type);
        self.items_db.stackable_for_server(item_type)
    }

    /// `ItemType:isFluidContainer()` backing read — `ItemType::isFluidContainer`.
    /// CH-6 talkaction `/i` count clamping.
    fn get_item_type_is_fluid_container(&self, item_type: u16) -> bool {
        let item_type = ItemTypeId(item_type);
        self.items_db
            .items
            .get(&item_type)
            .is_some_and(|t| t.is_fluid_container())
    }

    /// `ItemType:getCharges()` — `ItemType::charges` (`src/items.h`).
    /// PC-3a Phase 5: `Player:conjureItem` charge fallback.
    fn get_item_type_charges(&self, item_type: u16) -> u32 {
        let item_type = ItemTypeId(item_type);
        self.items_db.items.get(&item_type).map_or(0, |t| t.charges)
    }

    /// `ItemType:getDestroyId()` — `ItemType::destroyTo` (`src/items.h`).
    fn get_item_type_destroy_id(&self, item_type: u16) -> u16 {
        let item_type = ItemTypeId(item_type);
        self.items_db
            .items
            .get(&item_type)
            .map_or(0, |t| t.destroy_to)
    }

    /// `ItemType:getDuration()` — the type's decay time in seconds.
    fn get_item_type_duration(&self, item_type: u16) -> u32 {
        self.items_db
            .items
            .get(&ItemTypeId(item_type))
            .map_or(0, |t| t.decay_time)
    }

    /// `ItemType:getFluidSource()` — `ItemType::fluidSource` (`src/items.h`).
    fn get_item_type_fluid_source(&self, item_type: u16) -> u8 {
        let item_type = ItemTypeId(item_type);
        self.items_db
            .items
            .get(&item_type)
            .map_or(0, |t| t.fluid_source)
    }

    /// `ItemType:getName()` — `ItemType::name` (`src/items.h`).
    fn get_item_type_name(&self, item_type: u16) -> String {
        let item_type = ItemTypeId(item_type);
        self.items_db
            .items
            .get(&item_type)
            .map_or_default(|t| t.name.clone())
    }

    /// `ItemType:getArticle()` — `ItemType::article` (`src/items.h`).
    fn get_item_type_article(&self, item_type: u16) -> String {
        let item_type = ItemTypeId(item_type);
        self.items_db
            .items
            .get(&item_type)
            .map_or_default(|t| t.article.clone())
    }

    /// `ItemType:getPluralName()` — `ItemType::getPluralName` (`src/items.h`).
    fn get_item_type_plural_name(&self, item_type: u16) -> String {
        let item_type = ItemTypeId(item_type);
        self.items_db
            .items
            .get(&item_type)
            .map_or_default(|t| t.get_plural_name())
    }

    /// `ItemType:getWeight` type weight — `ItemType::weight` (`src/items.h`).
    fn get_item_type_weight(&self, item_type: u16) -> u32 {
        let item_type = ItemTypeId(item_type);
        self.items_db.items.get(&item_type).map_or(0, |t| t.weight)
    }

    /// `ItemType:isContainer()` — `ItemType::isContainer` (`src/items.h`).
    fn get_item_type_is_container(&self, item_type: u16) -> bool {
        let item_type = ItemTypeId(item_type);
        self.items_db.is_container(item_type)
    }

    /// `item:hasAttribute(key)` — `ItemAttributes::hasAttribute` (`src/item.h`).
    /// PC-3a Phase 5: `conjureItem` checks `ITEM_ATTRIBUTE_DURATION`.
    fn item_has_attribute(&self, item_id: tfs_rust_common::ScriptItemId, attr_bits: u32) -> bool {
        let Some(iid) = self.resolve_item_u64(item_id) else {
            return false;
        };
        let Some(item) = self.items.get(iid) else {
            return false;
        };
        let Some(attrs) = item.attributes.as_ref() else {
            return false;
        };
        (attr_bits & attrs.attribute_bits()) != 0
    }

    /// Remere / OTBM custom attrs (`keynumber`, `keyholenumber`, …).
    fn item_has_custom_attribute(&self, item_id: tfs_rust_common::ScriptItemId, key: &str) -> bool {
        let Some(iid) = self.resolve_item_u64(item_id) else {
            return false;
        };
        self.items
            .get(iid)
            .and_then(|i| i.attributes.as_ref())
            .and_then(|a| a.get_custom_attribute(key))
            .is_some()
    }

    /// Bitflag int attrs — TFS `Item::getIntAttr` / `getStrAttr` subset.
    fn item_get_int_attribute(
        &self,
        item_id: tfs_rust_common::ScriptItemId,
        attr_bits: u32,
    ) -> Option<i64> {
        use crate::item::attributes::ItemAttrFlags;
        let iid = self.resolve_item_u64(item_id)?;
        let item = self.items.get(iid)?;
        let attrs = item.attributes.as_ref()?;
        let flag = ItemAttrFlags::from_bits_truncate(attr_bits);
        // Prefer the single matching bit (Lua passes one ITEM_ATTRIBUTE_*).
        if flag.contains(ItemAttrFlags::ACTION_ID) {
            return Some(i64::from(attrs.get_action_id()));
        }
        if flag.contains(ItemAttrFlags::UNIQUE_ID) {
            return Some(i64::from(attrs.get_unique_id()));
        }
        if flag.contains(ItemAttrFlags::DURATION) {
            // A decaying item answers its time left, as TFS `Item::getDuration` does
            // while `Game::checkDecay` counts it down.
            if item.decaying() == crate::item::attributes::DecayState::True {
                let now = self.decay_clock_now();
                if let Some(left) = self.decay.remaining_ms(iid, now) {
                    let ms = self.decay_clock_remaining_to_item_ms(left);
                    return Some(ms.min(i64::MAX as u64) as i64);
                }
            }
            return Some(i64::from(attrs.get_duration()));
        }
        if flag.contains(ItemAttrFlags::CHARGES) {
            return Some(i64::from(attrs.get_charges()));
        }
        if flag.contains(ItemAttrFlags::DOOR_ID) {
            return Some(i64::from(attrs.get_door_id()));
        }
        crate::lua::script_item_attributes::read_int(attrs, attr_bits)
    }

    fn item_get_custom_attribute(
        &self,
        item_id: tfs_rust_common::ScriptItemId,
        key: &str,
    ) -> Option<tfs_rust_common::ScriptAttrValue> {
        use crate::item::attributes::CustomAttrValue;
        let iid = self.resolve_item_u64(item_id)?;
        let attrs = self.items.get(iid)?.attributes.as_ref()?;
        match attrs.get_custom_attribute(key)? {
            CustomAttrValue::Integer(v) => Some(tfs_rust_common::ScriptAttrValue::Integer(*v)),
            CustomAttrValue::Float(v) => Some(tfs_rust_common::ScriptAttrValue::Float(*v)),
            CustomAttrValue::Boolean(v) => Some(tfs_rust_common::ScriptAttrValue::Boolean(*v)),
            CustomAttrValue::String(s) => Some(tfs_rust_common::ScriptAttrValue::String(s.clone())),
            CustomAttrValue::None => None,
        }
    }

    fn item_get_text_attribute(&self, item_id: ScriptItemId, attr_bits: u32) -> Option<String> {
        self.script_item_text(item_id, attr_bits)
    }

    fn item_get_destination(&self, item_id: ScriptItemId) -> Option<tfs_rust_common::Position> {
        self.script_item_destination(item_id)
    }

    fn get_item_type_info(&self, item_type: u16) -> Option<tfs_rust_common::ScriptItemTypeInfo> {
        self.script_item_type_info(item_type)
    }

    fn get_monster_type_info(&self, name: &str) -> Option<tfs_rust_common::ScriptMonsterTypeInfo> {
        self.script_monster_type_info(name)
    }

    fn get_vocation_info(&self, vocation_id: i32) -> Option<tfs_rust_common::ScriptVocationInfo> {
        self.script_vocation_info(vocation_id)
    }

    fn get_vocation_required_tries(&self, vocation_id: i32, skill: i32, level: i32) -> Option<u64> {
        self.script_vocation_required_tries(vocation_id, skill, level)
    }

    fn get_guild_members_online(&self, guild_id: u32) -> Vec<ScriptCreatureId> {
        self.script_guild_members_online(guild_id)
    }

    fn is_sight_clear(
        &self,
        from: tfs_rust_common::Position,
        to: tfs_rust_common::Position,
    ) -> bool {
        self.map.throw_possible(from, to, 0)
    }

    fn tile_get_item_count_by_id(
        &self,
        pos: tfs_rust_common::Position,
        item_type: u16,
        sub_type: i32,
    ) -> u32 {
        self.script_tile_item_count(pos, ItemTypeId(item_type), sub_type)
    }

    /// `Tile:getTopVisibleThing` — `tile.cpp` ~322–347.
    fn tile_get_top_visible_thing(
        &self,
        x: u16,
        y: u16,
        z: u8,
        viewer: Option<tfs_rust_common::ScriptCreatureId>,
    ) -> Option<tfs_rust_common::ScriptThing> {
        use crate::thing::LookTarget;
        let pos = tfs_rust_common::Position { x, y, z };
        let tile = self.map.get_tile(pos)?;
        let look = match viewer.and_then(|v| self.resolve_creature_from_script(v)) {
            Some(cid) => self.top_visible_look_target_on_tile(tile, cid),
            None => tile.top_visible_look_target(
                |cid| {
                    // C++ nullptr viewer: skip invisible / ghost players.
                    let Some(k) = self.creatures.get(cid) else {
                        return false;
                    };
                    if k.base().is_invisible() {
                        return false;
                    }
                    if let CreatureKind::Player(p) = k {
                        !p.ghost_mode
                    } else {
                        true
                    }
                },
                |iid| self.item_is_opaque_for_look(iid),
            ),
        }?;
        match look {
            LookTarget::Item(id) => Some(tfs_rust_common::ScriptThing::Item(id.data().as_ffi())),
            LookTarget::Creature(id) => {
                Some(tfs_rust_common::ScriptThing::Creature(id.data().as_ffi()))
            }
            // TFS `Tile::getTopVisibleThing` returns `ground` Item* when nothing else is visible
            // (`tile.cpp` ~360–375). OTBM / `addThing` hydrate `ground_item`.
            LookTarget::Ground(_) => tile
                .body()
                .ground_item
                .map(|id| tfs_rust_common::ScriptThing::Item(id.data().as_ffi())),
        }
    }

    /// `group:hasFlag(flag)` — `Group::flags & flag` (`src/groups.cpp`).
    /// PC-3a Phase 5: `conjureItem` dual-hand infinite-mana gate.
    fn group_has_flag(&self, group_id: u16, flag: u64) -> bool {
        let bits = crate::player_flags::flags_for_group(&self.groups, group_id);
        crate::player_flags::has_player_flag(bits, flag)
    }

    /// `player:getMana()` — `Player::getMana` (`player.h`).
    /// PC-3a Phase 5: `conjureItem` dual-hand second-conjure mana check.
    fn get_player_mana(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<i32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).and_then(|k| match k {
            CreatureKind::Player(p) => Some(p.mana),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    /// `player:getSoul()` — `Player::getSoul` (`player.h`).
    fn get_player_soul(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> Option<i32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.player(cid).map(|p| p.effective_soul())
    }

    /// `player:getMagicLevel()` — `Player::getMagicLevel` (`player.h`).
    /// PC-3a Phase 1: value-callback spells call `self:getMagicLevel()` inside
    /// Native `Player:computeDamage` / `computeHealing` / `computeSkillDamage`.
    fn get_player_magic_level(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> Option<i32> {
        let cid = self.resolve_creature_from_script(creature_id)?;
        self.creatures.get(cid).and_then(|k| match k {
            // 8.4 Enchant Party and the 8.0 Mastermind Potion raise it for a while.
            CreatureKind::Player(p) => Some(p.skills.maglevel + p.buff_magic()),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        })
    }

    /// Weapon combat parameters for the SKILL value callback
    /// (`CALLBACK_PARAM_SKILLVALUE`). C++ `Combat::getCombatDamage` —
    /// `combat.cpp:1155-1163`: `player->getWeaponSkill()`,
    /// `player->getWeapon()->getAttack()`, `player->getAttackFactor()`.
    fn get_player_weapon_combat_params(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> tfs_rust_common::WeaponCombatParams {
        let Some(cid) = self.resolve_creature_from_script(creature_id) else {
            return tfs_rust_common::WeaponCombatParams::default();
        };
        // TFS `Player::getAttackFactor` — `player.cpp`. Defaults to 1.0;
        // modified by conditions (e.g. haste/slow affect attack frequency,
        // not the factor itself in 772). We return 1.0 unless a condition
        // override is wired (future work).
        let attack_factor = 1.0;
        let weapon = self.player_get_weapon(cid, false);
        // With a bow or crossbow `getWeapon` is the ammunition, whose weapon type has no
        // skill in `getWeaponSkill`; TFS rolls it with `WeaponDistance::getWeaponDamage`,
        // which takes the distance skill (burst and poison arrows, `COMBAT_FORMULA_SKILL`).
        let is_ammo = weapon
            .and_then(|iid| self.items.get(iid))
            .and_then(|item| self.items_db.items.get(&item.item_type))
            .is_some_and(|t| t.weapon_type == crate::inventory::WEAPON_AMMO);
        let skill = if is_ammo {
            self.creatures.player(cid).map_or(0, |p| {
                p.skill_level(crate::player::combat::SkillNr::Distance)
            })
        } else {
            self.player_get_weapon_skill(cid, weapon)
        };
        let attack = weapon
            .and_then(|iid| self.items.get(iid))
            .and_then(|item| {
                // C++ `Item::getAttack` — attribute overrides `ItemType::attack`.
                item.attributes
                    .as_ref()
                    .and_then(|a| a.get_attack())
                    .or_else(|| self.items_db.items.get(&item.item_type).map(|t| t.attack))
            })
            .unwrap_or(0);
        tfs_rust_common::WeaponCombatParams {
            skill,
            attack,
            attack_factor,
        }
    }

    /// `COMBAT_FORMULA_SKILL` — TFS `setFormula` shape; rolls one ProbeValue sample
    /// (`GetAttackDamage`) for every client version.
    fn get_formula_skill_damage_bounds(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        _min_a: f64,
        _min_b: f64,
        max_a: f64,
        max_b: f64,
    ) -> (i32, i32) {
        use crate::combat::math::{FightMode, classic_probe_sample};

        let params = self.get_player_weapon_combat_params(creature_id);
        let level = self.get_player_level(creature_id).unwrap_or(1).max(0);
        let mode = self
            .resolve_creature_from_script(creature_id)
            .and_then(|cid| self.creatures.get(cid))
            .map_or_default(|k| match k {
                CreatureKind::Player(p) => p.attack_mode,
                CreatureKind::Monster(_) | CreatureKind::Npc(_) => FightMode::Balanced,
            });

        // One ProbeValue sample — same shape as `GetAttackDamage` (`crcombat.cc:220`).
        // Uses per-world glibc via `parity_random` (`&self`-accessible).
        let rolled = if let Some(v) =
            self.mechanics
                .hooks
                .weapon_damage(params.skill, params.attack, mode.code(), level)
        {
            v.max(0)
        } else {
            let max_roll = self.mechanics.profile.damage_probe.random_max.max(0);
            let factor = (self.parity_random(0, max_roll) + self.parity_random(0, max_roll)) / 2;
            classic_probe_sample(
                &self.mechanics.profile,
                params.skill,
                params.attack,
                mode,
                level,
                factor,
            )
        };
        let v = (f64::from(rolled) * max_a + max_b).round() as i32;
        (v, v)
    }

    fn get_spell_coeff(&self) -> (i32, i32) {
        (
            self.mechanics.profile.spell_coeff.level_mult,
            self.mechanics.profile.spell_coeff.magic_mult,
        )
    }

    /// Profile + Tier-2 `getSpellDamage` — `Player:computeDamage` / healing range.
    fn compute_magic_damage_range(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        damage: i32,
        variation: i32,
        limit_minimum: bool,
        limit_maximum: bool,
    ) -> (i32, i32) {
        self.compute_spell_range(
            creature_id,
            damage,
            variation,
            limit_minimum,
            limit_maximum,
            None,
        )
    }

    fn compute_spell_range(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        damage: i32,
        variation: i32,
        limit_minimum: bool,
        limit_maximum: bool,
        additive: Option<(f64, f64, f64, f64)>,
    ) -> (i32, i32) {
        let level = self.get_player_level(creature_id).unwrap_or(0);
        let magic = self.get_player_magic_level(creature_id).unwrap_or(0);
        if self.mechanics.profile.spell_coeff.mode == crate::formulas::SpellFormulaMode::Additive
            && let Some((magic_min, base_min, magic_max, base_max)) = additive
        {
            return crate::combat::math::additive_spell_range(
                self.mechanics.profile.spell_coeff.level_div,
                level,
                magic,
                magic_min,
                base_min,
                magic_max,
                base_max,
            );
        }
        crate::combat::math::spell_damage_range(
            &self.mechanics.profile,
            &self.mechanics.hooks,
            level,
            magic,
            damage,
            variation,
            limit_maximum, // clamp_max_100 — flag & 4
            limit_minimum, // clamp_min_100 — flag & 8
        )
    }

    fn compute_skill_damage_range(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        damage: i32,
        variation: i32,
        limit_minimum: bool,
        limit_maximum: bool,
    ) -> (i32, i32) {
        if self.mechanics.profile.berserk.model == crate::formulas::BerserkModel::Weapon {
            return self
                .resolve_creature_from_script(creature_id)
                .map_or((0, 0), |cid| self.player_berserk_weapon_range(cid));
        }
        let level = self.get_player_level(creature_id).unwrap_or(0);
        let (lo, hi) = self.compute_magic_damage_range(
            creature_id,
            damage,
            variation,
            limit_minimum,
            limit_maximum,
        );
        ((lo * level) / 25, (hi * level) / 25)
    }

    fn compute_magic_heal_range(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        damage: i32,
        variation: i32,
        limit_minimum: bool,
        limit_maximum: bool,
    ) -> (i32, i32) {
        self.compute_heal_spell_range(
            creature_id,
            damage,
            variation,
            limit_minimum,
            limit_maximum,
            None,
        )
    }

    fn compute_heal_spell_range(
        &self,
        creature_id: tfs_rust_common::ScriptCreatureId,
        damage: i32,
        variation: i32,
        limit_minimum: bool,
        limit_maximum: bool,
        additive: Option<(f64, f64, f64, f64)>,
    ) -> (i32, i32) {
        let level = self.get_player_level(creature_id).unwrap_or(0);
        let magic = self.get_player_magic_level(creature_id).unwrap_or(0);
        let coeff = self.mechanics.profile.heal_coeff;
        if coeff.mode == crate::formulas::SpellFormulaMode::Additive
            && let Some((magic_min, base_min, magic_max, base_max)) = additive
        {
            return crate::combat::math::additive_spell_range(
                coeff.level_div,
                level,
                magic,
                magic_min,
                base_min,
                magic_max,
                base_max,
            );
        }
        crate::combat::math::heal_damage_range(
            &self.mechanics.profile,
            &self.mechanics.hooks,
            level,
            magic,
            damage,
            variation,
            limit_maximum, // clamp_max_100 — flag & 4
            limit_minimum, // clamp_min_100 — flag & 8
        )
    }

    /// Creatures on area offsets — PC-3a Phase 3 `combat:getTargets`.
    fn get_creatures_on_area(
        &self,
        center_x: u16,
        center_y: u16,
        center_z: u8,
        offsets: &[(i32, i32)],
    ) -> Vec<tfs_rust_common::ScriptCreatureId> {
        let mut out = Vec::new();
        for &(dx, dy) in offsets {
            let tx = i32::from(center_x) + dx;
            let ty = i32::from(center_y) + dy;
            if tx < 0 || ty < 0 {
                continue;
            }
            let pos = tfs_rust_common::Position {
                x: tx as u16,
                y: ty as u16,
                z: center_z,
            };
            if let Some(tile) = self.map.get_tile(pos) {
                for &cid in tile.body().creatures() {
                    out.push(Self::creature_to_script_id(cid));
                }
            }
        }
        out
    }

    fn is_creature_player(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> bool {
        let Some(cid) = self.resolve_creature_from_script(creature_id) else {
            return false;
        };
        self.creatures.player(cid).is_some()
    }

    fn is_creature_in_ghost_mode(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> bool {
        let Some(cid) = self.resolve_creature_from_script(creature_id) else {
            return false;
        };
        matches!(
            self.creatures.get(cid),
            Some(CreatureKind::Player(p)) if p.ghost_mode
        )
    }

    fn get_player_ip(&self, creature_id: tfs_rust_common::ScriptCreatureId) -> u32 {
        let Some(cid) = self.resolve_creature_from_script(creature_id) else {
            return 0;
        };
        match self.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.lastip,
            _ => 0,
        }
    }

    fn register_script_item_uid(&self, item_id: ScriptItemId) -> u32 {
        // TFS `ScriptEnvironment::addThing` (`luascript.cpp:110-134`):
        // if the item has ATTR_UNIQUE_ID, return it; otherwise add to local map.
        let Some(iid) = self.resolve_item_u64(item_id) else {
            return 0;
        };
        let Some(item) = self.items.get(iid) else {
            return 0;
        };
        let uid = u32::from(item.unique_id());
        if uid != 0 {
            return uid;
        }
        // No ATTR_UNIQUE_ID — check reverse index for O(1) "already registered?".
        if let Some(&existing) = self.script_env.item_to_uid.borrow().get(&iid) {
            return existing;
        }
        self.prune_script_item_uids();
        let local_uid = self.script_env.last_uid.get();
        self.script_env.last_uid.set(local_uid + 1);
        self.script_env
            .local_map
            .borrow_mut()
            .insert(local_uid, iid);
        self.script_env
            .item_to_uid
            .borrow_mut()
            .insert(iid, local_uid);
        local_uid
    }

    fn get_depot_id_by_uid(&self, uid: u32) -> Option<u32> {
        // TFS `luaGetDepotId` (`luascript.cpp:3766`) → `getContainerByUID` →
        // `DepotLocker::getDepotId` (`ATTR_DEPOT_ID`).
        let iid = if uid <= u32::from(u16::MAX) {
            // ATTR_UNIQUE_ID path — search all items for matching unique_id.
            self.items
                .iter()
                .find(|(_, item)| u32::from(item.unique_id()) == uid)
                .map(|(k, _)| k)?
        } else {
            // Script env local map path.
            *self.script_env.local_map.borrow().get(&uid)?
        };
        let item = self.items.get(iid)?;
        if item.attributes.as_deref().is_some_and(|a| a.has_depot_id()) {
            Some(u32::from(item.depot_id()))
        } else {
            None
        }
    }

    fn tile_exists(&self, x: u16, y: u16, z: u8) -> bool {
        self.map
            .get_tile(tfs_rust_common::Position { x, y, z })
            .is_some()
    }

    fn tile_has_property(&self, x: u16, y: u16, z: u8, prop: i32) -> bool {
        // Only CONST_PROP_BLOCKSOLID (0) is needed for field rune gates.
        // C++ `Tile::hasProperty` — `tile.cpp:27` / `Item::hasProperty`.
        if prop != 0 {
            return false;
        }
        let pos = tfs_rust_common::Position { x, y, z };
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        if let Some(ground_type) = body.ground
            && self
                .items_db
                .items
                .get(&ground_type)
                .is_some_and(|t| t.block_solid())
        {
            return true;
        }
        for &iid in body.down_items().iter().chain(body.top_items().iter()) {
            if let Some(item) = self.items.get(iid)
                && self
                    .items_db
                    .items
                    .get(&item.item_type)
                    .is_some_and(|t| t.block_solid())
            {
                return true;
            }
        }
        false
    }

    fn get_world_type(&self) -> i32 {
        match self.settings.pvp.world_type {
            tfs_rust_common::WorldType::NoPvp => 0,
            tfs_rust_common::WorldType::Pvp => 1,
            tfs_rust_common::WorldType::PvpEnforced => 2,
        }
    }

    fn online_player_ids(&self) -> Vec<tfs_rust_common::ScriptCreatureId> {
        self.player_by_guid
            .values()
            .copied()
            .map(Self::creature_to_script_id)
            .collect()
    }

    fn get_world_time(&self) -> i32 {
        i32::from(self.world_time_minutes())
    }

    fn get_world_light(&self) -> (u8, u8) {
        self.current_world_light()
    }

    fn get_monster_type_look_type(&self, name: &str) -> Option<i32> {
        self.monsters_db
            .get_by_name(name)
            .map(|m| m.outfit.look_type)
    }

    fn get_monster_type_is_illusionable(&self, name: &str) -> bool {
        self.monsters_db
            .get_by_name(name)
            .is_some_and(|m| m.flags.illusionable)
    }

    fn monster_type_exists(&self, name: &str) -> bool {
        self.monsters_db.get_by_name(name).is_some()
    }

    fn tile_has_flag(&self, x: u16, y: u16, z: u8, flags: i32) -> bool {
        let pos = tfs_rust_common::Position { x, y, z };
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        let body = tile.body();
        // Match `tile.h` / `crate::tile::flags` bit positions (not the shifted
        // historical Lua aliases that included TILESTATE_REFRESH).
        let mut matched = body.flags as i32;

        const TILESTATE_PROTECTIONZONE: i32 = 1 << 7;
        const TILESTATE_MAGICFIELD: i32 = 1 << 12;
        const TILESTATE_BLOCKSOLID: i32 = 1 << 17;
        const TILESTATE_IMMOVABLEBLOCKSOLID: i32 = 1 << 19;
        const TILESTATE_FLOORCHANGE: i32 = 1 | 2 | 4 | 8 | 16 | 32 | 64;

        if self.tile_in_protection_zone(pos) {
            matched |= TILESTATE_PROTECTIONZONE;
        }
        // Property scan backs fill when flags are stale (pre-reset remove paths).
        if self.tile_has_property(x, y, z, 0) {
            matched |= TILESTATE_BLOCKSOLID;
            matched |= TILESTATE_IMMOVABLEBLOCKSOLID;
        }
        for &iid in body.down_items().iter().chain(body.top_items().iter()) {
            if let Some(item) = self.items.get(iid)
                && self
                    .items_db
                    .items
                    .get(&item.item_type)
                    .is_some_and(|t| t.is_magic_field())
            {
                matched |= TILESTATE_MAGICFIELD;
                break;
            }
        }
        if let Some(gt) = body.ground
            && self
                .items_db
                .items
                .get(&gt)
                .is_some_and(|t| t.floor_change != 0)
        {
            matched |= TILESTATE_FLOORCHANGE;
        }
        (matched & flags) != 0
    }

    fn tile_get_ground_type(&self, x: u16, y: u16, z: u8) -> Option<u16> {
        let pos = tfs_rust_common::Position { x, y, z };
        (self.map.get_tile(pos).and_then(|t| t.body().ground)).map(ItemTypeId::get)
    }

    fn tile_get_ground_item(&self, x: u16, y: u16, z: u8) -> Option<ScriptItemId> {
        let pos = tfs_rust_common::Position { x, y, z };
        self.map
            .get_tile(pos)
            .and_then(|t| t.body().ground_item)
            .map(Self::item_to_script_id)
    }

    fn tile_get_top_down_item(&self, x: u16, y: u16, z: u8) -> Option<ScriptItemId> {
        let pos = tfs_rust_common::Position { x, y, z };
        let tile = self.map.get_tile(pos)?;
        tile.get_top_down_item().map(|id| id.data().as_ffi())
    }

    fn tile_get_items(&self, x: u16, y: u16, z: u8) -> Vec<ScriptItemId> {
        let pos = tfs_rust_common::Position { x, y, z };
        let Some(tile) = self.map.get_tile(pos) else {
            return Vec::new();
        };
        let body = tile.body();
        let mut out = Vec::new();
        for &id in body.top_items() {
            out.push(id.data().as_ffi());
        }
        for &id in body.down_items() {
            out.push(id.data().as_ffi());
        }
        out
    }

    fn tile_get_creatures(&self, x: u16, y: u16, z: u8) -> Vec<ScriptCreatureId> {
        let pos = tfs_rust_common::Position { x, y, z };
        let Some(tile) = self.map.get_tile(pos) else {
            return Vec::new();
        };
        tile.body()
            .creatures()
            .iter()
            .map(|cid| cid.data().as_ffi())
            .collect()
    }

    fn tile_get_creature_count(&self, x: u16, y: u16, z: u8) -> u32 {
        self.tile_get_creatures(x, y, z).len() as u32
    }

    fn tile_get_thing_count(&self, x: u16, y: u16, z: u8) -> u32 {
        let pos = tfs_rust_common::Position { x, y, z };
        let Some(tile) = self.map.get_tile(pos) else {
            return 0;
        };
        let body = tile.body();
        let ground = if body.ground.is_some() { 1u32 } else { 0 };
        ground
            + body.top_items().len() as u32
            + body.creatures().len() as u32
            + body.down_items().len() as u32
    }

    fn tile_get_thing(&self, x: u16, y: u16, z: u8, index: u32) -> Option<ScriptThing> {
        let pos = tfs_rust_common::Position { x, y, z };
        let tile = self.map.get_tile(pos)?;
        let body = tile.body();
        let mut idx = index as usize;

        // TFS `Tile::getThing` — ground is index 0 (`tile.cpp` ~1294–1301).
        if body.ground.is_some() {
            if idx == 0 {
                return body
                    .ground_item
                    .map(|id| ScriptThing::Item(id.data().as_ffi()));
            }
            idx -= 1;
        }

        if idx < body.top_items().len() {
            return Some(ScriptThing::Item(body.top_items()[idx].data().as_ffi()));
        }
        idx -= body.top_items().len();

        if idx < body.creatures().len() {
            return Some(ScriptThing::Creature(body.creatures()[idx].data().as_ffi()));
        }
        idx -= body.creatures().len();

        if idx < body.down_items().len() {
            return Some(ScriptThing::Item(body.down_items()[idx].data().as_ffi()));
        }
        None
    }

    fn tile_get_item_by_id(&self, x: u16, y: u16, z: u8, item_type: u16) -> Option<ScriptItemId> {
        let item_type = ItemTypeId(item_type);
        let pos = tfs_rust_common::Position { x, y, z };
        let tile = self.map.get_tile(pos)?;
        let body = tile.body();
        // TFS `Game::findItemOfType` walks `getThing` — ground first (`game.cpp` ~1435).
        for iid in body.script_stack_item_ids() {
            let Some(item) = self.items.get(iid) else {
                continue;
            };
            if item.item_type == item_type {
                return Some(iid.data().as_ffi());
            }
        }
        None
    }

    fn tile_get_item_by_group(&self, x: u16, y: u16, z: u8, group: i32) -> Option<ScriptItemId> {
        // `itemloader.h` itemgroup_t — MAGICFIELD is deprecated; match type tag.
        const ITEM_GROUP_SPLASH: i32 = 11;
        const ITEM_GROUP_MAGICFIELD: i32 = 8;
        let pos = tfs_rust_common::Position { x, y, z };
        let tile = self.map.get_tile(pos)?;
        let body = tile.body();
        for iid in body.script_stack_item_ids() {
            let Some(item) = self.items.get(iid) else {
                continue;
            };
            let Some(it) = self.items_db.items.get(&item.item_type) else {
                continue;
            };
            let matches = match group {
                ITEM_GROUP_SPLASH => it.group == tfs_rust_content::otb::ItemType::GROUP_SPLASH,
                ITEM_GROUP_MAGICFIELD => it.is_magic_field(),
                _ => i32::from(it.group) == group,
            };
            if matches {
                return Some(iid.data().as_ffi());
            }
        }
        None
    }

    fn tile_query_add_creature(
        &self,
        x: u16,
        y: u16,
        z: u8,
        creature_id: ScriptCreatureId,
        flags: u32,
    ) -> i32 {
        let pos = tfs_rust_common::Position { x, y, z };
        let Some(tile) = self.map.get_tile(pos) else {
            return crate::return_value::ReturnValue::NotPossible as i32;
        };
        let Some(cid) = self.resolve_creature_u64(creature_id) else {
            return crate::return_value::ReturnValue::CreatureDoesNotExist as i32;
        };
        crate::return_value::ReturnValue::from_result(crate::walk::tile_query_add_creature(
            self, tile, cid, flags,
        )) as i32
    }

    fn tile_get_item_by_type(&self, x: u16, y: u16, z: u8, type_tag: i32) -> Option<ScriptItemId> {
        let pos = tfs_rust_common::Position { x, y, z };
        let tile = self.map.get_tile(pos)?;
        let body = tile.body();
        for iid in body.script_stack_item_ids() {
            let Some(item) = self.items.get(iid) else {
                continue;
            };
            let tag = self
                .items_db
                .items
                .get(&item.item_type)
                .map_or(0, |t| i32::from(t.type_tag));
            if tag == type_tag {
                return Some(iid.data().as_ffi());
            }
        }
        None
    }

    fn tile_is_walkable(&self, x: u16, y: u16, z: u8) -> bool {
        let pos = tfs_rust_common::Position { x, y, z };
        let Some(tile) = self.map.get_tile(pos) else {
            return false;
        };
        if tile.body().ground.is_none() {
            return false;
        }
        !self.tile_has_property(x, y, z, 0)
    }

    fn get_monster_type_is_summonable(&self, name: &str) -> bool {
        self.monsters_db
            .get_by_name(name)
            .is_some_and(|m| m.flags.summonable)
    }

    fn get_monster_type_is_convinceable(&self, name: &str) -> bool {
        self.monsters_db
            .get_by_name(name)
            .is_some_and(|m| m.flags.convinceable)
    }

    fn get_monster_type_mana_cost(&self, name: &str) -> u32 {
        self.monsters_db
            .get_by_name(name)
            .map_or(0, |m| m.mana_cost)
    }

    fn get_creature_summons(&self, creature_id: ScriptCreatureId) -> Vec<ScriptCreatureId> {
        let Some(master) = self.resolve_creature_u64(creature_id) else {
            return Vec::new();
        };
        self.creatures
            .iter()
            .filter(|(_, k)| k.base().master == Some(master))
            .map(|(id, _)| id.data().as_ffi())
            .collect()
    }

    fn get_creature_master(&self, creature_id: ScriptCreatureId) -> Option<ScriptCreatureId> {
        let cid = self.resolve_creature_u64(creature_id)?;
        let master = self.creatures.get(cid)?.base().master?;
        self.creatures.get(master)?;
        Some(master.data().as_ffi())
    }

    fn get_creature_closest_free_position(
        &self,
        creature_id: ScriptCreatureId,
        x: u16,
        y: u16,
        z: u8,
        max_radius: i32,
        must_be_reachable: bool,
    ) -> (u16, u16, u8) {
        let Some(cid) = self.resolve_creature_u64(creature_id) else {
            return (0, 0, 0);
        };
        let center = tfs_rust_common::Position { x, y, z };
        let pos = if self.creatures.player(cid).is_some() {
            self.player_get_closest_free_position(cid, center, max_radius, must_be_reachable)
        } else {
            self.get_closest_free_position(cid, center, max_radius, must_be_reachable)
        };
        (pos.x, pos.y, pos.z)
    }

    fn creature_can_access_pz(&self, creature_id: ScriptCreatureId) -> bool {
        self.resolve_creature_u64(creature_id)
            .is_some_and(|cid| self.creature_can_access_pz(cid))
    }

    fn get_creature_path_to_directions(
        &self,
        creature_id: ScriptCreatureId,
        x: u16,
        y: u16,
        z: u8,
        min_target_dist: i32,
        max_target_dist: i32,
        max_search_dist: i32,
    ) -> Option<Vec<u8>> {
        let cid = self.resolve_creature_u64(creature_id)?;
        let target = tfs_rust_common::Position { x, y, z };
        self.creature_has_path_to(
            cid,
            target,
            min_target_dist,
            max_target_dist,
            max_search_dist,
        )
        .map(|steps| steps.into_iter().rev().map(|d| d as u8).collect())
    }

    fn is_creature_monster(&self, creature_id: ScriptCreatureId) -> bool {
        self.resolve_creature_u64(creature_id)
            .and_then(|cid| self.creatures.get(cid))
            .is_some_and(|k| matches!(k, CreatureKind::Monster(_)))
    }

    fn get_creature_monster_type_name(&self, creature_id: ScriptCreatureId) -> Option<String> {
        let cid = self.resolve_creature_u64(creature_id)?;
        match self.creatures.get(cid)? {
            CreatureKind::Monster(m) => Some(m.base.name.clone()),
            CreatureKind::Player(_) | CreatureKind::Npc(_) => None,
        }
    }

    fn get_monster_slot_item_id(
        &self,
        creature_id: ScriptCreatureId,
        slot: u8,
    ) -> Option<ScriptItemId> {
        let cid = self.resolve_creature_u64(creature_id)?;
        let CreatureKind::Monster(m) = self.creatures.get(cid)? else {
            return None;
        };
        let idx = slot_to_array_index(slot)?;
        m.inventory
            .equipment
            .get(idx)
            .copied()
            .flatten()
            .map(|id| id.data().as_ffi())
    }

    fn get_monster_bag_item_id(&self, creature_id: ScriptCreatureId) -> Option<ScriptItemId> {
        let cid = self.resolve_creature_u64(creature_id)?;
        let CreatureKind::Monster(m) = self.creatures.get(cid)? else {
            return None;
        };
        m.inventory.bag().map(|id| id.data().as_ffi())
    }

    fn get_monster_body_item_ids(&self, creature_id: ScriptCreatureId) -> Vec<ScriptItemId> {
        let Some(cid) = self.resolve_creature_u64(creature_id) else {
            return Vec::new();
        };
        let Some(m) = self.creatures.monster(cid) else {
            return Vec::new();
        };
        // Body objects outside the bag slot.
        m.inventory
            .equipment
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != 2)
            .filter_map(|(_, id)| *id)
            .map(|id| id.data().as_ffi())
            .collect()
    }

    fn get_item_type_is_corpse(&self, item_type: u16) -> bool {
        let item_type = ItemTypeId(item_type);
        self.items_db
            .items
            .get(&item_type)
            .is_some_and(|t| t.is_corpse())
    }

    fn get_item_type_is_movable(&self, item_type: u16) -> bool {
        let item_type = ItemTypeId(item_type);
        self.items_db
            .items
            .get(&item_type)
            .is_none_or(|t| t.moveable())
    }

    fn get_item_type_is_ground_tile(&self, item_type: u16) -> bool {
        let item_type = ItemTypeId(item_type);
        self.items_db
            .items
            .get(&item_type)
            .is_some_and(|t| t.is_ground_tile())
    }

    fn get_item_type_slot_position(&self, item_type: u16) -> u32 {
        let item_type = ItemTypeId(item_type);
        self.items_db
            .items
            .get(&item_type)
            .map_or(0, |t| t.slot_position)
    }

    fn script_item_description(&self, item_id: ScriptItemId, look_distance: i32) -> Option<String> {
        self.lua_item_get_description(item_id, look_distance)
    }

    fn script_item_name_description(
        &self,
        item_id: ScriptItemId,
        add_article: bool,
    ) -> Option<String> {
        self.lua_item_get_name_description(item_id, add_article)
    }

    fn script_item_type_description(
        &self,
        item_type: u16,
        look_distance: i32,
        sub_type: u16,
    ) -> String {
        let item_type = ItemTypeId(item_type);
        self.lua_item_type_get_description(item_type, look_distance, sub_type)
    }

    fn script_item_type_name_description(
        &self,
        item_type: u16,
        sub_type: u16,
        add_article: bool,
    ) -> String {
        let item_type = ItemTypeId(item_type);
        self.lua_item_type_get_name_description(item_type, sub_type, add_article)
    }

    fn get_npc_parameter(&self, creature_id: ScriptCreatureId, key: &str) -> Option<String> {
        let cid = self.resolve_creature_u64(creature_id)?;
        let def_id = match self.creatures.get(cid)? {
            CreatureKind::Npc(n) => n.definition,
            CreatureKind::Player(_) | CreatureKind::Monster(_) => return None,
        };
        self.npcs_db
            .get(def_id)
            .and_then(|d| d.parameters.get(key).cloned())
    }

    fn npc_is_in_talk_range(&self, npc_id: ScriptCreatureId, player_id: ScriptCreatureId) -> bool {
        let Some(npc) = self.resolve_creature_u64(npc_id) else {
            return false;
        };
        let Some(player) = self.resolve_creature_u64(player_id) else {
            return false;
        };
        let tuning = self.mechanics.profile.npc;
        let Some(npc_pos) = self.creatures.get(npc).map(|k| k.base().position) else {
            return false;
        };
        let Some(p) = self.creatures.get(player).map(|k| k.base().position) else {
            return false;
        };
        p.z == npc_pos.z
            && (i32::from(p.x) - i32::from(npc_pos.x)).unsigned_abs() < tuning.focus_range_x as u32
            && (i32::from(p.y) - i32::from(npc_pos.y)).unsigned_abs() < tuning.focus_range_y as u32
    }

    fn get_npc_focus(&self, npc_id: ScriptCreatureId) -> Option<ScriptCreatureId> {
        let cid = self.resolve_creature_u64(npc_id)?;
        match self.creatures.get(cid)? {
            CreatureKind::Npc(n) => n.runtime.focus.map(|f| f.data().as_ffi()),
            CreatureKind::Player(_) | CreatureKind::Monster(_) => None,
        }
    }

    fn find_shop_npc_for_player(&self, player_id: ScriptCreatureId) -> Option<ScriptCreatureId> {
        let player = self.resolve_creature_u64(player_id)?;
        Self::find_shop_npc_for_player(self, player).map(|npc| npc.data().as_ffi())
    }

    fn get_player_bank_balance(&self, creature_id: ScriptCreatureId) -> Option<u64> {
        let cid = self.resolve_creature_u64(creature_id)?;
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => Some(p.economy.balance),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    fn get_player_stamina(&self, creature_id: ScriptCreatureId) -> Option<u16> {
        let cid = self.resolve_creature_u64(creature_id)?;
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => Some(p.stamina_minutes),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    fn mount_id_by_name(&self, name: &str) -> Option<u8> {
        self.mounts_db.by_name(name).map(|m| m.id)
    }

    fn player_has_mount(&self, creature_id: ScriptCreatureId, mount_id: u8) -> Option<bool> {
        let cid = self.resolve_creature_u64(creature_id)?;
        self.creatures.player(cid)?;
        let mount = self.mounts_db.by_id(mount_id)?;
        Some(Self::player_has_mount(self, cid, mount))
    }

    fn player_has_outfit(
        &self,
        creature_id: ScriptCreatureId,
        look_type: u16,
        addons: u8,
    ) -> Option<bool> {
        let cid = self.resolve_creature_u64(creature_id)?;
        if !self.creatures.player(cid).is_some() {
            return None;
        }
        Some(self.player_can_wear(cid, look_type, addons))
    }

    fn get_config_bool(&self, key: &str) -> Option<bool> {
        self.config.get_bool(key).ok()
    }

    fn get_config_number(&self, key: &str) -> Option<f64> {
        self.config.get_f64(key).ok()
    }

    fn get_player_premium_ends_at(&self, creature_id: ScriptCreatureId) -> Option<u32> {
        let cid = self.resolve_creature_u64(creature_id)?;
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => Some(p.premium_ends_at),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    fn player_is_premium(&self, creature_id: ScriptCreatureId) -> bool {
        let Some(cid) = self.resolve_creature_u64(creature_id) else {
            return false;
        };
        Self::player_is_premium(self, cid)
    }

    fn player_has_learned_spell(&self, creature_id: ScriptCreatureId, name: &str) -> bool {
        let Some(cid) = self.resolve_creature_u64(creature_id) else {
            return false;
        };
        self.creatures
            .get(cid)
            .and_then(|k| match k {
                CreatureKind::Player(p) => p.persist.as_ref(),
                CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
            })
            .is_some_and(|b| {
                crate::spell::learn::persist_knows_spell_name(&self.spells, &b.spells, name)
            })
    }

    fn list_instant_spells(&self) -> Vec<tfs_rust_common::ScriptInstantSpell> {
        let mut out: Vec<tfs_rust_common::ScriptInstantSpell> = self
            .spells
            .instant_by_name
            .values()
            .map(script_instant_from_def)
            .collect();
        out.sort_by(|a, b| a.level.cmp(&b.level).then(a.name.cmp(&b.name)));
        out
    }

    fn list_player_instant_spells(
        &self,
        creature_id: ScriptCreatureId,
    ) -> Vec<tfs_rust_common::ScriptInstantSpell> {
        let Some(cid) = self.resolve_creature_u64(creature_id) else {
            return Vec::new();
        };
        let mut out: Vec<tfs_rust_common::ScriptInstantSpell> = self
            .spells
            .instant_by_name
            .values()
            .filter(|d| self.player_knows_instant(cid, d))
            .map(script_instant_from_def)
            .collect();
        out.sort_by(|a, b| a.level.cmp(&b.level).then(a.name.cmp(&b.name)));
        out
    }

    fn tile_get_house_id(&self, x: u16, y: u16, z: u8) -> Option<u32> {
        let pos = tfs_rust_common::Position { x, y, z };
        match self.map.get_tile(pos)? {
            crate::tile::Tile::House(h) if h.house_id != 0 => Some(h.house_id),
            crate::tile::Tile::Normal(_) | crate::tile::Tile::House(_) => None,
        }
    }

    fn get_house(&self, house_id: u32) -> Option<tfs_rust_common::ScriptHouseData> {
        let rec = self.houses.records.get(&house_id)?;
        let owner = self
            .houses
            .houses
            .get(&house_id)
            .and_then(|a| a.owner_guid)
            .unwrap_or(PlayerGuid::new(0));
        let mut player_ids = Vec::new();
        for &pos in &rec.tiles {
            if let Some(tile) = self.map.get_tile(pos) {
                for &cid in tile.body().creatures() {
                    if self.creatures.player(cid).is_some() {
                        player_ids.push(cid.data().as_ffi());
                    }
                }
            }
        }
        Some(tfs_rust_common::ScriptHouseData {
            id: rec.id,
            name: rec.name.clone(),
            town_id: rec.town_id,
            rent: rec.rent,
            owner_guid: owner.get(),
            exit: rec.entry_pos,
            tiles: rec.tiles.clone(),
            door_item_ids: rec
                .doors
                .iter()
                .map(|(_, iid)| iid.data().as_ffi())
                .collect(),
            bed_item_ids: rec.beds.iter().map(|iid| iid.data().as_ffi()).collect(),
            player_ids,
            is_guild_hall: rec.is_guild_hall,
            size: rec.size,
            highest_bidder: rec.highest_bidder,
        })
    }

    fn list_house_ids(&self) -> Vec<u32> {
        self.houses.list_ids()
    }

    fn house_id_for_owner_guid(&self, owner_guid: u32) -> Option<u32> {
        self.houses.house_id_for_owner(PlayerGuid::new(owner_guid))
    }

    fn house_access_list(&self, house_id: u32, list_id: u32) -> Option<String> {
        self.houses.get_access_list_text(house_id, list_id)
    }

    fn house_door_id_at(&self, house_id: u32, x: u16, y: u16, z: u8) -> Option<u8> {
        let rec = self.houses.records.get(&house_id)?;
        let tile = self.map.get_tile(tfs_rust_common::Position { x, y, z })?;
        rec.door_id_at(|iid| tile.has_item(iid))
    }

    fn house_can_edit_access_list(
        &self,
        house_id: u32,
        list_id: u32,
        creature_id: tfs_rust_common::ScriptCreatureId,
    ) -> bool {
        let Some(cid) = self.resolve_creature_from_script(creature_id) else {
            return false;
        };
        let Some(p) = self.creatures.player(cid) else {
            return false;
        };
        let edit = crate::player_flags::has_player_flag(
            self.player_group_flags(cid),
            crate::player_flags::PLAYER_FLAG_CAN_EDIT_HOUSES,
        );
        self.houses
            .can_edit_list(house_id, list_id, &crate::house::HouseVisitor::of(p), edit)
    }

    fn get_creature_speed(&self, creature_id: ScriptCreatureId) -> Option<i32> {
        let cid = self.resolve_creature_u64(creature_id)?;
        Some(self.creatures.get(cid)?.base().speed)
    }

    fn is_creature_npc(&self, creature_id: ScriptCreatureId) -> bool {
        self.resolve_creature_u64(creature_id)
            .and_then(|cid| self.creatures.get(cid))
            .is_some_and(|k| matches!(k, CreatureKind::Npc(_)))
    }

    fn can_see_creature(&self, viewer: ScriptCreatureId, target: ScriptCreatureId) -> bool {
        let Some(v) = self.resolve_creature_u64(viewer) else {
            return false;
        };
        let Some(t) = self.resolve_creature_u64(target) else {
            return false;
        };
        Self::can_see_creature(self, v, t)
    }

    fn get_creature_skull(&self, creature_id: ScriptCreatureId) -> i32 {
        let Some(cid) = self.resolve_creature_u64(creature_id) else {
            return 0;
        };
        match self.creatures.get(cid) {
            Some(CreatureKind::Player(_)) => self.player_get_killing_mark(cid, cid) as i32,
            Some(k) => k.base().skull as i32,
            None => 0,
        }
    }

    fn get_player_account_id(&self, creature_id: ScriptCreatureId) -> Option<u32> {
        let cid = self.resolve_creature_u64(creature_id)?;
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => Some(p.account_id),
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    fn get_player_party_id(&self, creature_id: ScriptCreatureId) -> Option<u32> {
        let cid = self.resolve_creature_u64(creature_id)?;
        match self.creatures.get(cid)? {
            CreatureKind::Player(p) => p.social.party_id,
            CreatureKind::Monster(_) | CreatureKind::Npc(_) => None,
        }
    }

    fn get_player_guild(
        &self,
        creature_id: ScriptCreatureId,
    ) -> Option<tfs_rust_common::ScriptPlayerGuild> {
        let cid = self.resolve_creature_u64(creature_id)?;
        let social = &self.creatures.player(cid)?.social;
        Some(tfs_rust_common::ScriptPlayerGuild {
            id: social.guild_id?,
            name: social.guild_name.clone(),
            level: social.guild_level,
        })
    }

    fn get_party_leader(&self, party_id: u32) -> Option<ScriptCreatureId> {
        let party = self.parties.get(&party_id)?;
        self.creatures.get(party.leader)?;
        Some(party.leader.data().as_ffi())
    }

    fn party_shared_experience_active(&self, party_id: u32) -> bool {
        self.parties
            .get(&party_id)
            .is_some_and(|p| p.shared_experience_enabled)
    }

    fn get_party_members(&self, party_id: u32) -> Vec<ScriptCreatureId> {
        let Some(party) = self.parties.get(&party_id) else {
            return Vec::new();
        };
        party
            .members
            .iter()
            .filter_map(|cid| self.creatures.get(*cid).map(|_| cid.data().as_ffi()))
            .collect()
    }

    fn get_world_up_time(&self) -> u64 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        now.saturating_sub(self.started_at_unix).max(0) as u64
    }

    fn get_experience_stage(&self, level: i32) -> f64 {
        self.config.experience_rate_for_level(level).unwrap_or(1.0)
    }

    fn get_global_storage(&self, key: u32) -> Option<i32> {
        self.get_global_storage(key)
    }

    fn game_is_item_in_position(
        &self,
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
    ) -> Result<bool, String> {
        let item_type = ItemTypeId(item_type);
        Ok(self.game_is_item_in_position(tfs_rust_common::Position { x, y, z }, item_type)?)
    }

    fn game_is_decaying_item_in_position(
        &self,
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
    ) -> Result<bool, String> {
        let item_type = ItemTypeId(item_type);
        Ok(self
            .game_is_decaying_item_in_position(tfs_rust_common::Position { x, y, z }, item_type)?)
    }
}

#[cfg(test)]
mod e5_e6_e7_script_tests {
    use super::*;
    use crate::test_support::{insert_monster, insert_player, minimal_world, test_player};
    use crate::tile::{HouseTile, Tile, TileBody};
    use slotmap::Key;
    use tfs_rust_common::Position;
    use tfs_rust_common::ScriptContext;
    use tfs_rust_common::ScriptThing;
    use tfs_rust_common::enums::ZoneType;

    #[test]
    fn e5_lua_say_does_not_parse_spells() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let cid = insert_player(&mut world, test_player("Talker", pos));
        let id = cid.data().as_ffi();
        world
            .lua_script_player_say(id, "exura".into(), 1, None, None)
            .expect("say");
        let mana = match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => p.mana,
            _ => panic!("player"),
        };
        assert_eq!(mana, 50, "say must not consume spell mana");
    }

    #[test]
    fn e6_has_learned_spell_reads_persist_names() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let mut player = test_player("Mage", pos);
        if let Some(b) = player.persist.as_mut() {
            b.spells.push("Light Healing".into());
        }
        let cid = insert_player(&mut world, player);
        let id = cid.data().as_ffi();
        assert!(world.player_has_learned_spell(id, "light healing"));
        assert!(!world.player_has_learned_spell(id, "Berserk"));
    }

    #[test]
    fn e6_spellbook_lists_vocation_instants_without_player_spells() {
        use tfs_rust_content::spells::InstantSpellDef;

        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let cid = insert_player(&mut world, test_player("Mage", pos));
        let spells = std::sync::Arc::make_mut(&mut world.spells);
        spells.instant_by_name.insert(
            "Light Healing".into(),
            InstantSpellDef {
                name: "Light Healing".into(),
                words: "ex,ura".into(),
                level: 9,
                mana: 25,
                need_learn: false,
                vocations: Vec::new(),
                ..Default::default()
            },
        );
        spells.instant_by_name.insert(
            "Undead Legion".into(),
            InstantSpellDef {
                name: "Undead Legion".into(),
                words: "exana mort".into(),
                level: 15,
                need_learn: true,
                vocations: vec!["Druid".into()],
                ..Default::default()
            },
        );
        let listed = world.list_player_instant_spells(cid.data().as_ffi());
        assert!(
            listed.iter().any(|s| s.name == "Light Healing"),
            "vocation/empty voc must appear with learnSpells unset: {listed:?}"
        );
        assert!(
            !listed.iter().any(|s| s.name == "Undead Legion"),
            "wrong vocation stays out: {listed:?}"
        );
    }

    #[test]
    fn learn_spells_config_requires_persist_for_ex_words() {
        use tfs_rust_content::spells::InstantSpellDef;

        let mut world = minimal_world();
        world
            .config
            .lua()
            .globals()
            .set("learnSpells", true)
            .expect("set learnSpells");
        let pos = Position::new(50, 50, 7);
        let mut player = test_player("Mage", pos);
        if let Some(b) = player.persist.as_mut() {
            b.spells.push("20".into()); // SpellNr Find Person leftover
        }
        let cid = insert_player(&mut world, player);
        let spells = std::sync::Arc::make_mut(&mut world.spells);
        spells.instant_by_name.insert(
            "Find Person".into(),
            InstantSpellDef {
                name: "Find Person".into(),
                words: "ex,iva".into(),
                level: 8,
                vocations: Vec::new(),
                ..Default::default()
            },
        );
        spells.instant_by_name.insert(
            "Light Healing".into(),
            InstantSpellDef {
                name: "Light Healing".into(),
                words: "ex,ura".into(),
                level: 9,
                vocations: Vec::new(),
                ..Default::default()
            },
        );
        spells.instant_by_name.insert(
            "Invite Guests".into(),
            InstantSpellDef {
                name: "Invite Guests".into(),
                words: "aleta sio".into(),
                level: 0,
                vocations: Vec::new(),
                ..Default::default()
            },
        );
        let listed = world.list_player_instant_spells(cid.data().as_ffi());
        assert!(
            listed.iter().any(|s| s.name == "Find Person"),
            "SpellNr persist key must count as known: {listed:?}"
        );
        assert!(
            !listed.iter().any(|s| s.name == "Light Healing"),
            "unlearned ex spell must stay out: {listed:?}"
        );
        assert!(
            listed.iter().any(|s| s.name == "Invite Guests"),
            "house al* skips SpellKnown: {listed:?}"
        );
    }

    #[test]
    fn e7_tile_get_house_id_none_or_nonzero() {
        let mut world = minimal_world();
        let house = Position::new(10, 10, 7);
        let street = Position::new(11, 10, 7);
        world.map.insert_tile(
            house,
            Tile::House(HouseTile {
                inner: TileBody {
                    ground: Some(ItemTypeId(1)),
                    ground_item: None,
                    stacks: None,
                    flags: 0,
                    zone: ZoneType::Normal,
                },
                house_id: 7,
            }),
        );
        world.map.insert_tile(street, Tile::empty_normal());
        assert_eq!(world.tile_get_house_id(10, 10, 7), Some(7));
        assert_eq!(world.tile_get_house_id(11, 10, 7), None);
        assert_eq!(world.tile_get_house_id(99, 99, 7), None);
    }

    #[test]
    fn tile_get_item_by_id_finds_ground() {
        use crate::item::Item;

        let mut world = minimal_world();
        let pos = Position::new(100, 100, 7);
        let gid = world.items.insert(Item::new_single(493));
        world.map.insert_tile(
            pos,
            Tile::Normal(TileBody {
                ground: Some(ItemTypeId(493)),
                ground_item: Some(gid),
                stacks: None,
                flags: 0,
                zone: ZoneType::Normal,
            }),
        );
        assert_eq!(
            world.tile_get_item_by_id(100, 100, 7, 493),
            Some(gid.data().as_ffi())
        );
        assert_eq!(world.tile_get_item_by_id(100, 100, 7, 1284), None);
        assert_eq!(
            world.tile_get_thing(100, 100, 7, 0),
            Some(ScriptThing::Item(gid.data().as_ffi()))
        );
        assert_eq!(
            world.tile_get_top_visible_thing(100, 100, 7, None),
            Some(ScriptThing::Item(gid.data().as_ffi()))
        );
    }

    /// M3: `setTown` assigns `town_id`; `getMaster` is nil for wild, player for summon.
    #[test]
    fn m3_set_town_and_get_master() {
        let mut world = minimal_world();
        let pos = Position::new(50, 50, 7);
        let player_cid = insert_player(&mut world, test_player("Citizen", pos));
        let pid = player_cid.data().as_ffi();
        world.lua_script_player_set_town(pid, 4).expect("setTown");
        let town = match world.creatures.get(player_cid) {
            Some(CreatureKind::Player(p)) => p.town_id,
            _ => panic!("player"),
        };
        assert_eq!(town, 4);

        let wild = insert_monster(&mut world, "rat", pos, 200);
        assert_eq!(world.get_creature_master(wild.data().as_ffi()), None);

        let summon = insert_monster(&mut world, "bear", pos, 200);
        if let Some(m) = world.creatures.monster_mut(summon) {
            m.base.master = Some(player_cid);
        }
        assert_eq!(world.get_creature_master(summon.data().as_ffi()), Some(pid));
        assert_eq!(world.get_creature_master(pid), None);
    }
}
