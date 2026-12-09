//! [`NpcActionHost`] implementation on [`GameWorld`] (NPC-5).

use slotmap::Key;
use tfs_rust_common::Position;
use tfs_rust_common::enums::{ConditionType, WorldType};

use super::actions::NpcActionHost;
use crate::combat::apply_condition;
use crate::condition::{ActiveCondition, ConditionData};
use crate::creature::CreatureKind;
use crate::creature::vocation::VocationProfile;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use tfs_rust_content::otb::ItemType;

/// C++ `Create` applies `Npc->Data` as object `Value` for subtype-bearing types
/// (`operate.cc:1178-1187` — fluid, key, rune charges).
fn npc_item_uses_session_data(it: &ItemType) -> bool {
    it.is_fluid_container() || it.is_splash() || it.is_key() || it.is_rune()
}

impl NpcActionHost for GameWorld {
    fn create_item(
        &mut self,
        player: CreatureId,
        item_id: i32,
        count: i32,
        data: i32,
    ) -> Result<(), String> {
        if item_id <= 0 || count <= 0 {
            return Ok(());
        }
        let id = u16::try_from(item_id).map_err(|_| format!("invalid item id {item_id}"))?;
        self.npc_give_to(player, id, count as u32, data)
    }

    fn delete_item(
        &mut self,
        player: CreatureId,
        item_id: i32,
        count: i32,
        data: i32,
    ) -> Result<(), String> {
        if item_id <= 0 || count <= 0 {
            return Ok(());
        }
        let id = u16::try_from(item_id).map_err(|_| format!("invalid item id {item_id}"))?;
        self.npc_get_from(player, id, count as u32, data)
    }

    fn create_money(&mut self, player: CreatureId, amount: i32) -> Result<(), String> {
        self.player_create_money(player, amount)
    }

    fn delete_money(&mut self, player: CreatureId, amount: i32) -> Result<(), String> {
        self.player_delete_money(player, amount)
    }

    fn set_hp(&mut self, player: CreatureId, value: i32) -> Result<(), String> {
        let Some(p) = self.creatures.player_mut(player) else {
            return Err("set_hp: player not found".into());
        };
        let max = p.base.max_health.max(1);
        p.base.health = value.clamp(0, max);
        // `TSkillHitpoints::Set` (`crskill.cc:679-697`): player data to the player, then
        // `AnnounceChangedCreature(CREATURE_HEALTH_CHANGED)` to everyone who sees them.
        self.damage_announce_hitpoints(player);
        Ok(())
    }

    fn set_poison(&mut self, player: CreatureId, cycles: i32, param: i32) -> Result<(), String> {
        set_dot_condition(self, player, ConditionType::Poison, cycles, param)
    }

    /// 772 `Burning(Cycle, MaxCount)` (`crnonpl.cc:1227-1240`): only when `Cycle` is 0 or the
    /// player's burning timer is below it, `SetTimer(SKILL_BURNING, Cycle, MaxCount, MaxCount)`
    /// and `FireDamageOrigin = 0`. Each Event deals 10 fire damage (`crskill.cc:1054`).
    fn set_burning(&mut self, player: CreatureId, cycles: i32, param: i32) -> Result<(), String> {
        if self.creatures.player(player).is_none() {
            return Err("set_burning: player not found".into());
        }
        if cycles != 0 && self.player_condition_cycles(player, ConditionType::Fire) >= cycles {
            return Ok(());
        }
        if cycles <= 0 {
            return set_dot_condition(self, player, ConditionType::Fire, cycles, param);
        }
        let max_count = param.max(0);
        let cond = ActiveCondition::new(
            0,
            0,
            ConditionType::Fire,
            ConditionData::Damage {
                total_rank: 10,
                factor_percent: 50,
            },
            Some(cycles),
        )
        .with_skill_timer(max_count, max_count);
        if let Some(kind) = self.creatures.get_mut(player) {
            kind.base_mut().fire_damage_origin = None;
        }
        apply_condition(&mut self.creatures, player, cond);
        self.on_condition_started(player, ConditionType::Fire);
        Ok(())
    }

    fn effect_me(&mut self, npc: CreatureId, effect_id: u16) -> Result<(), String> {
        let pos = self
            .creatures
            .get(npc)
            .map(|k| k.position())
            .ok_or_else(|| "effect_me: npc not found".to_string())?;
        self.broadcast_magic_effect(pos, effect_id as u8);
        Ok(())
    }

    fn effect_opp(&mut self, player: CreatureId, effect_id: u16) -> Result<(), String> {
        let pos = self
            .creatures
            .get(player)
            .map(|k| k.position())
            .ok_or_else(|| "effect_opp: player not found".to_string())?;
        self.broadcast_magic_effect(pos, effect_id as u8);
        Ok(())
    }

    fn set_quest_value(&mut self, player: CreatureId, id: u32, value: i32) -> Result<(), String> {
        self.player_set_storage(player, id, value)
    }

    fn set_profession(&mut self, player: CreatureId, vocation: i32) -> Result<(), String> {
        let profile = self
            .vocations
            .get(vocation)
            .map(VocationProfile::from_def)
            .unwrap_or_else(|| VocationProfile {
                id: vocation,
                ..VocationProfile::default()
            });
        let Some(p) = self.creatures.player_mut(player) else {
            return Err("set_profession: player not found".into());
        };
        p.vocation_id = vocation;
        p.vocation_profile = profile;
        if let Some(ref mut persist) = p.persist {
            persist.player_row.vocation = vocation;
        }
        self.send_player_stats(player);
        // L1 — 772 `ClearProfession` / profession change calls `CheckCombatValues()`
        // (`crplayer.cc` promotion NPC arm) → `DelayAttack(2000)` if weapon identity
        // changes (e.g. vocation-only weapon becomes unequippable).
        self.player_check_combat_values(player);
        Ok(())
    }

    fn teach_spell(&mut self, player: CreatureId, spell: i32) -> Result<(), String> {
        let name = crate::spell::learn::teach_spell_persist_key_for_registry(spell, &self.spells);
        let Some(p) = self.creatures.player_mut(player) else {
            return Err("teach_spell: player not found".into());
        };
        let persist = p
            .persist
            .as_mut()
            .ok_or_else(|| "teach_spell: player has no persist baseline".to_string())?;
        if !crate::spell::learn::persist_knows_spell_nr(&persist.spells, spell) {
            persist.spells.push(name);
        }
        Ok(())
    }

    fn add_blessing(&mut self, player: CreatureId, index: i32) -> Result<(), String> {
        let Some(blessing) = tfs_rust_content::npcs::Blessing::from_index(index) else {
            return Ok(());
        };
        if let Some(quest) = blessing.quest_id() {
            self.player_set_storage(player, quest, 1)?;
            return Ok(());
        }
        let Some(p) = self.creatures.player_mut(player) else {
            return Err("add_blessing: player not found".into());
        };
        p.blessings |= blessing.mask();
        if let Some(ref mut persist) = p.persist {
            persist.player_row.blessings = p.blessings;
        }
        Ok(())
    }

    fn set_town(&mut self, player: CreatureId, town_id: i32) -> Result<(), String> {
        if town_id < 0 {
            return Ok(());
        }
        let ffi = player.data().as_ffi();
        self.lua_script_player_set_town(ffi, town_id as u32)
    }

    fn promote(&mut self, player: CreatureId) -> Result<(), String> {
        const STORAGE_PROMOTION: u32 = 30018;
        let current = match self.creatures.get(player) {
            Some(CreatureKind::Player(p)) => p.vocation_id,
            _ => return Err("promote: player not found".into()),
        };
        let next = self
            .vocations
            .promoted_id(current)
            .unwrap_or(current.saturating_add(4));
        self.set_profession(player, next)?;
        self.player_set_storage(player, STORAGE_PROMOTION, 1)
    }

    fn summon(&mut self, npc: CreatureId, monster: &str) -> Result<(), String> {
        let pos = self
            .creatures
            .get(npc)
            .map(|k| k.position())
            .ok_or_else(|| "summon: npc not found".to_string())?;
        // `CreateMonster` binds Master (`crnonpl.cc:2012`). A free-field search
        // places the body; the NPC is the master.
        if self
            .monster_create_summon(npc, monster, true, pos)
            .is_none()
        {
            return Err(format!("summon: unknown monster {monster:?}"));
        }
        Ok(())
    }

    fn teleport(&mut self, player: CreatureId, x: i32, y: i32, z: i32) -> Result<(), String> {
        let dest = Position {
            x: u16::try_from(x).map_err(|_| format!("teleport: bad x {x}"))?,
            y: u16::try_from(y).map_err(|_| format!("teleport: bad y {y}"))?,
            z: u8::try_from(z).map_err(|_| format!("teleport: bad z {z}"))?,
        };
        let ffi = player.data().as_ffi();
        let ok = self.lua_script_creature_teleport(ffi, dest.x, dest.y, dest.z, false)?;
        if !ok {
            return Err("teleport failed".into());
        }
        Ok(())
    }

    fn set_start_position(
        &mut self,
        player: CreatureId,
        npc: CreatureId,
        pos: Option<(i32, i32, i32)>,
    ) -> Result<(i32, i32, i32), String> {
        let (x, y, z) = match pos {
            Some(p) => p,
            None => {
                let home = match self.creatures.get(npc) {
                    Some(CreatureKind::Npc(n)) => n.runtime.home_position,
                    _ => {
                        return Err("set_start_position: npc not found".into());
                    }
                };
                (i32::from(home.x), i32::from(home.y), i32::from(home.z))
            }
        };
        // 772 `StartPosition` sets `startx/y/z`, where the player wakes after death
        // (`crnonpl.cc:1265-1274`). Rust respawns at the temple of `town_id`, so pick the
        // town whose temple is that spot. Writing the login position, as before, was lost
        // on the next save.
        let town = town_for_start_position(&self.map.towns, x, y, z)
            .ok_or_else(|| format!("set_start_position: no town for [{x},{y},{z}]"))?;
        let Some(p) = self.creatures.player_mut(player) else {
            return Err("set_start_position: player not found".into());
        };
        p.town_id = town as i32;
        if let Some(ref mut persist) = p.persist {
            persist.player_row.town_id = town as i32;
        }
        Ok((x, y, z))
    }

    fn open_defined_shop(&mut self, npc: CreatureId, player: CreatureId) -> Result<(), String> {
        self.player_open_npc_shop(player, npc);
        Ok(())
    }

    fn list_destinations(&mut self, npc: CreatureId, _player: CreatureId) -> Result<(), String> {
        self.npc_say_destinations(npc)
    }

    fn offer_service(
        &mut self,
        npc: CreatureId,
        player: CreatureId,
        offer: &tfs_rust_content::npcs::ServiceOffer,
    ) -> Result<(), String> {
        self.apply_npc_service(npc, player, offer)
    }

    fn collect_npc_lines(&mut self, npc: CreatureId, on: bool) {
        if let Some(n) = self.creatures.npc_mut(npc) {
            n.runtime.rule_lines = on.then(Vec::new);
        }
    }

    fn take_npc_lines(&mut self, npc: CreatureId) -> Vec<String> {
        self.creatures
            .npc_mut(npc)
            .and_then(|n| n.runtime.rule_lines.as_mut())
            .map(std::mem::take)
            .unwrap_or_default()
    }

    fn invoke_custom_action(
        &mut self,
        npc: CreatureId,
        player: CreatureId,
        callback_id: tfs_rust_content::npcs::NpcCallbackId,
    ) -> Result<(), String> {
        let mut vars = tfs_rust_content::npcs::NpcCustomVars::default();
        self.invoke_custom_action_with_vars(npc, player, callback_id, &mut vars)
    }

    fn invoke_custom_action_with_vars(
        &mut self,
        npc: CreatureId,
        player: CreatureId,
        callback_id: tfs_rust_content::npcs::NpcCallbackId,
        vars: &mut tfs_rust_content::npcs::NpcCustomVars,
    ) -> Result<(), String> {
        if crate::lua::scope::fire_npc_custom_action(self, npc, player, callback_id, vars) {
            Ok(())
        } else {
            Err("custom action failed or returned false".into())
        }
    }
}

impl GameWorld {
    /// 772 `TNPC::GiveTo` — `crnonpl.cc:1870-1895`.
    ///
    /// Stackable items are added in stacks of ≤100; non-stackable items spawn as `amount`
    /// separate objects, each created with `sub_type = data`. A hard cap prevents malformed
    /// behaviour files from allocating unbounded items.
    pub fn npc_give_to(
        &mut self,
        player: CreatureId,
        item_id: u16,
        amount: u32,
        data: i32,
    ) -> Result<(), String> {
        if amount == 0 {
            return Ok(());
        }
        const MAX_ITEMS: u32 = 500;
        let amount = if amount > MAX_ITEMS {
            tracing::warn!(
                player = ?player,
                item_id,
                requested = amount,
                "npc_give_to: amount exceeds cap of {MAX_ITEMS}"
            );
            MAX_ITEMS
        } else {
            amount
        };
        let it = self.items_db.items.get(&item_id);
        let stackable = it.map(|t| t.stackable()).unwrap_or(false);
        let effective_data = if it.is_some_and(npc_item_uses_session_data) {
            data
        } else {
            -1
        };
        // Each object goes through `CreateAtCreature` (`crnonpl.cc:1883-1893`): the first
        // empty body slot that takes it, then a body container, then the floor. Keys
        // and runes keep the script path, which stamps the key number / charges.
        let is_key = it.is_some_and(|t| t.is_key() || t.is_rune());
        if stackable {
            let mut remaining = amount;
            while remaining > 0 {
                let chunk = remaining.min(100);
                self.create_at_creature(player, item_id, chunk as u16)
                    .ok_or_else(|| format!("failed to add item {item_id} x{chunk}"))?;
                remaining -= chunk;
            }
        } else if !is_key {
            let value = u16::try_from(effective_data.max(0)).unwrap_or(0);
            for _ in 0..amount {
                self.create_at_creature(player, item_id, value)
                    .ok_or_else(|| format!("failed to add item {item_id}"))?;
            }
        } else {
            let ffi = player.data().as_ffi();
            for _ in 0..amount {
                self.lua_script_player_add_item_full(ffi, item_id, 1, effective_data, true, 0)?
                    .ok_or_else(|| format!("failed to add item {item_id}"))?;
            }
        }
        Ok(())
    }

    /// 772 `TNPC::GetFrom` / `DeleteAtCreature` — `crnonpl.cc:1896-1908`, `operate.cc:2728-2751`.
    ///
    /// Stackable items remove a total of `amount` (partial-stack support). Non-stackable items
    /// remove `amount` whole objects. A hard cap prevents malformed behaviour files from deleting
    /// unbounded items. `data` is reserved for Phase 2 fluid/key subtype threading.
    pub fn npc_get_from(
        &mut self,
        player: CreatureId,
        item_id: u16,
        amount: u32,
        data: i32,
    ) -> Result<(), String> {
        if amount == 0 {
            return Ok(());
        }
        const MAX_ITEMS: u32 = 500;
        let amount = if amount > MAX_ITEMS {
            tracing::warn!(
                player = ?player,
                item_id,
                requested = amount,
                "npc_get_from: amount exceeds cap of {MAX_ITEMS}"
            );
            MAX_ITEMS
        } else {
            amount
        };
        let it = self.items_db.items.get(&item_id);
        let effective_data = if it.is_some_and(npc_item_uses_session_data) {
            data
        } else {
            -1
        };
        // `player_remove_item_of_type` already branches on CUMULATIVE internally, mirroring
        // `DeleteAtCreature`; the split is explicit here for parity with `npc_give_to`.
        if !self.delete_at_creature(player, item_id, amount, effective_data) {
            return Err(format!("failed to delete item {item_id} x{amount}"));
        }
        Ok(())
    }

    /// Read quest/storage value (missing → `-1`, matching 772 `GetQuestValue`).
    pub fn player_get_storage(&self, cid: CreatureId, storage_id: u32) -> i32 {
        let Some(p) = self.creatures.player(cid) else {
            return -1;
        };
        p.persist
            .as_ref()
            .and_then(|b| {
                b.storage
                    .iter()
                    .find(|(k, _)| *k == storage_id)
                    .map(|(_, v)| *v)
            })
            .unwrap_or(-1)
    }

    /// 772 NPC `QuestValue(n)`: a quest value the player never set reads as 0, because
    /// 7.72 keeps quest values in a zeroed per-player array. Lua storage keeps TFS's
    /// `-1` for a missing key (`player_get_storage`).
    pub fn player_quest_value_772(&self, cid: CreatureId, storage_id: u32) -> i32 {
        let Some(p) = self.creatures.player(cid) else {
            return 0;
        };
        p.persist
            .as_ref()
            .and_then(|b| {
                b.storage
                    .iter()
                    .find(|(k, _)| *k == storage_id)
                    .map(|(_, v)| *v)
            })
            .unwrap_or(0)
    }

    /// Upsert quest/storage for save export. `value == -1` erases the key
    /// (`Player::addStorageValue` — `800src/player.cpp`).
    /// Client 7.9+ sends `Your questlog has been updated.` once per round when
    /// `Quests::isQuestStorage` matches. Login load does not call this path.
    pub fn player_set_storage(
        &mut self,
        cid: CreatureId,
        storage_id: u32,
        value: i32,
    ) -> Result<(), String> {
        // `getStorageValue` reports a missing key as 0 (`800src/player.cpp`).
        let old_value = {
            let Some(p) = self.creatures.player(cid) else {
                return Err("set_storage: player not found".into());
            };
            p.persist
                .as_ref()
                .and_then(|b| {
                    b.storage
                        .iter()
                        .find(|(k, _)| *k == storage_id)
                        .map(|(_, v)| *v)
                })
                .unwrap_or(0)
        };
        {
            let Some(p) = self.creatures.player_mut(cid) else {
                return Err("set_storage: player not found".into());
            };
            let persist = p
                .persist
                .as_mut()
                .ok_or_else(|| "set_storage: player has no persist baseline".to_string())?;
            if value == -1 {
                persist.storage.retain(|(k, _)| *k != storage_id);
            } else if let Some(slot) = persist.storage.iter_mut().find(|(k, _)| *k == storage_id) {
                slot.1 = value;
            } else {
                persist.storage.push((storage_id, value));
            }
        }
        if let Some(p) = self.creatures.player_mut(cid) {
            p.blessings = crate::blessing::apply_quest_to_bits(p.blessings, storage_id, value);
            if let Some(persist) = p.persist.as_mut() {
                persist.player_row.blessings = p.blessings;
            }
        }
        if value == -1 {
            return Ok(());
        }
        self.questlog_toast(cid, storage_id, value, old_value);
        Ok(())
    }

    /// `Player::addStorageValue` quest line — `MESSAGE_EVENT_ADVANCE` (`0x13`).
    fn questlog_toast(&mut self, cid: CreatureId, key: u32, value: i32, old_value: i32) {
        if self.codec.version().raw() < 790 {
            return;
        }
        if !self.quests.is_quest_storage(key, value, old_value) {
            return;
        }
        if self.questlog_toasted_round.get(&cid) == Some(&self.clock.round_nr) {
            return;
        }
        self.questlog_toasted_round.insert(cid, self.clock.round_nr);
        let id = cid.data().as_ffi();
        let _ = self.lua_script_player_send_text_message(
            id,
            0x13,
            "Your questlog has been updated.".to_string(),
        );
    }

    /// Condition timer rounds for poison/fire (0 when absent).
    pub fn player_condition_cycles(&self, cid: CreatureId, ctype: ConditionType) -> i32 {
        let Some(kind) = self.creatures.get(cid) else {
            return 0;
        };
        kind.base()
            .active_conditions
            .iter()
            .find(|c| c.ctype == ctype)
            .map(|c| c.timer_rounds_left.unwrap_or(1).max(0))
            .unwrap_or(0)
    }

    pub(crate) fn npc_world_pvp_flags(&self) -> (bool, bool) {
        match self.settings.pvp.world_type {
            WorldType::PvpEnforced => (true, false),
            WorldType::NoPvp => (false, true),
            _ => (false, false),
        }
    }
}

/// The town whose temple is `[x,y,z]`, or else the nearest temple on that floor, then on
/// any floor. The 7.72 start positions are the town temples.
fn town_for_start_position(
    towns: &std::collections::HashMap<u32, tfs_rust_content::otbm::TownData>,
    x: i32,
    y: i32,
    z: i32,
) -> Option<u32> {
    towns
        .iter()
        .min_by_key(|(id, t)| {
            let p = t.temple_position;
            let other_floor = i32::from(p.z) != z;
            let dist = (i32::from(p.x) - x).abs().max((i32::from(p.y) - y).abs());
            (other_floor, dist, **id)
        })
        .map(|(id, _)| *id)
}

fn set_dot_condition(
    world: &mut GameWorld,
    player: CreatureId,
    ctype: ConditionType,
    cycles: i32,
    param: i32,
) -> Result<(), String> {
    if cycles <= 0 {
        let removed = if let Some(kind) = world.creatures.get_mut(player) {
            let base = kind.base_mut();
            let before = base.active_conditions.len();
            base.active_conditions.retain(|c| c.ctype != ctype);
            before != base.active_conditions.len()
        } else {
            false
        };
        if removed {
            world.on_condition_ended(player, ctype);
        }
        return Ok(());
    }
    let cond = ActiveCondition::new(
        0,
        0,
        ctype,
        ConditionData::Damage {
            total_rank: param.abs().max(1),
            factor_percent: 50,
        },
        Some(cycles),
    );
    apply_condition(&mut world.creatures, player, cond);
    world.on_condition_started(player, ctype);
    Ok(())
}

impl GameWorld {
    /// NPC-7: Lua `npc:say`.
    pub fn npc_lua_say_u64(&mut self, npc_u64: u64, text: &str) -> Result<(), String> {
        let npc = self
            .resolve_creature_u64(npc_u64)
            .ok_or_else(|| "npc not found".to_string())?;
        self.npc_say_line(npc, text);
        Ok(())
    }

    /// Say a line from Lua or a native service with the normal reply timing.
    ///
    /// Inside a dialogue rule the line joins the rule's replies in action order and gets
    /// the 772 reply delay (`crnonpl.cc:1110-1115`). Anywhere else it goes after whatever
    /// the NPC is already saying, one second later, as a reply would.
    pub(crate) fn npc_say_line(&mut self, npc: CreatureId, text: &str) {
        let now = self.clock.server_ms;
        let initial = u64::from(self.mechanics.profile.npc.reply_initial_delay_ms);
        let Some(n) = self.creatures.npc_mut(npc) else {
            return;
        };
        if let Some(lines) = n.runtime.rule_lines.as_mut() {
            lines.push(text.to_string());
            return;
        }
        let todo = &mut n.base.todo;
        todo.queue
            .push_back(crate::creature::todo::CreatureAction::Wait {
                deadline_ms: now.saturating_add(initial),
            });
        todo.queue
            .push_back(crate::creature::todo::CreatureAction::talk_text(text));
        if !todo.locked {
            self.todo_start(npc);
        }
    }

    /// NPC-7: Lua `npc:setFocus`.
    pub fn npc_lua_set_focus_u64(
        &mut self,
        npc_u64: u64,
        player_u64: Option<u64>,
    ) -> Result<(), String> {
        let npc = self
            .resolve_creature_u64(npc_u64)
            .ok_or_else(|| "npc not found".to_string())?;
        let player = match player_u64 {
            None => None,
            Some(id) => Some(
                self.resolve_creature_u64(id)
                    .ok_or_else(|| "player not found".to_string())?,
            ),
        };
        if let Some(p) = player
            && self.creatures.player(p).is_none()
        {
            return Err("setFocus: not a player".into());
        }
        let round = self.clock.round_nr;
        let Some(n) = self.creatures.npc_mut(npc) else {
            return Err("not an npc".into());
        };
        // Same state a greeting leaves (`TNPC::TalkStimulus`, `crnonpl.cc:1702-1710`):
        // talking to that player from this round, turned towards them. `nil` ends the
        // conversation quietly.
        n.runtime.focus = player;
        match player {
            Some(p) => {
                n.runtime.activity = crate::creature::NpcActivity::Talking;
                n.runtime.last_talk_round = round;
                let mut sink = super::events::DialogueTrace::default();
                self.npc_turn_to(npc, p, &mut sink);
            }
            None => n.runtime.activity = crate::creature::NpcActivity::Idle,
        }
        Ok(())
    }

    /// NPC-7: deposit inventory gold into bank balance.
    pub fn player_bank_deposit_u64(&mut self, player_u64: u64, amount: u64) -> Result<(), String> {
        if amount == 0 {
            return Ok(());
        }
        let cid = self
            .resolve_creature_u64(player_u64)
            .ok_or_else(|| "player not found".to_string())?;
        let amount_i = i32::try_from(amount).map_err(|_| "deposit amount too large".to_string())?;
        self.player_delete_money(cid, amount_i)?;
        if let Some(p) = self.creatures.player_mut(cid) {
            p.economy.balance = p.economy.balance.saturating_add(amount);
            Ok(())
        } else {
            Err("not a player".into())
        }
    }

    /// NPC-7: withdraw bank balance into inventory gold.
    pub fn player_bank_withdraw_u64(&mut self, player_u64: u64, amount: u64) -> Result<(), String> {
        if amount == 0 {
            return Ok(());
        }
        let cid = self
            .resolve_creature_u64(player_u64)
            .ok_or_else(|| "player not found".to_string())?;
        let amount_i =
            i32::try_from(amount).map_err(|_| "withdraw amount too large".to_string())?;
        {
            let Some(p) = self.creatures.player_mut(cid) else {
                return Err("not a player".into());
            };
            if p.economy.balance < amount {
                return Err("insufficient bank balance".into());
            }
            p.economy.balance -= amount;
        }
        self.player_create_money(cid, amount_i)
    }

    /// TFS `Player::removeMoney` — inventory gold/platinum/crystal only.
    pub fn player_remove_money_u64(&mut self, player_u64: u64, amount: u64) -> bool {
        let Some(cid) = self.resolve_creature_u64(player_u64) else {
            return false;
        };
        if amount == 0 {
            return true;
        }
        let Ok(amount_i) = i32::try_from(amount) else {
            return false;
        };
        self.player_delete_money(cid, amount_i).is_ok()
    }

    /// TFS `Player::setBankBalance`.
    pub fn player_set_bank_balance_u64(&mut self, player_u64: u64, balance: u64) -> bool {
        let Some(cid) = self.resolve_creature_u64(player_u64) else {
            return false;
        };
        let Some(p) = self.creatures.player_mut(cid) else {
            return false;
        };
        p.economy.balance = balance;
        true
    }
}
