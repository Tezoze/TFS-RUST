//! [`tfs_rust_lua::ScriptHost`] for the game world: applies the writes Lua scripts make.
//!
//! C++ reference: the mutating `LuaScriptInterface` functions (`luascript.cpp`).

use tfs_rust_common::{ItemTypeId, Position};
use tfs_rust_lua::lua_mutation::{
    CombatExecuteRequest, ConditionApplySpec, ConjureRequest, LuaMoveDestination, ShopItemSpec,
    ToolUseRequest,
};

use crate::game_world::GameWorld;
use tfs_rust_common::PlayerGuid;
use tfs_rust_lua::{ScriptError, ScriptResult};

impl tfs_rust_lua::ScriptHost for GameWorld {
    fn player_add_item(
        &mut self,
        creature_id: u64,
        item_type: u16,
        count: u16,
    ) -> ScriptResult<()> {
        self.lua_script_add_item(creature_id, ItemTypeId(item_type), count)
    }

    fn player_add_item_full(
        &mut self,
        creature_id: u64,
        item_type: u16,
        count: u32,
        sub_type: i32,
        can_drop_on_map: bool,
        slot: u8,
    ) -> ScriptResult<Option<u64>> {
        self.lua_script_player_add_item_full(
            creature_id,
            ItemTypeId(item_type),
            count,
            sub_type,
            can_drop_on_map,
            slot,
        )
    }

    fn player_remove_item(
        &mut self,
        creature_id: u64,
        item_type: u16,
        count: u32,
        sub_type: i32,
        ignore_equipped: bool,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_remove_item(
            creature_id,
            ItemTypeId(item_type),
            count,
            sub_type,
            ignore_equipped,
        )?;
        Ok(Some(ok))
    }

    fn player_get_depot_chest(
        &mut self,
        creature_id: u64,
        depot_id: u32,
        auto_create: bool,
    ) -> ScriptResult<Option<u64>> {
        self.lua_script_get_depot_chest(creature_id, depot_id, auto_create)
    }

    fn player_get_depot_locker(
        &mut self,
        creature_id: u64,
        depot_id: u32,
    ) -> ScriptResult<Option<u64>> {
        self.lua_script_get_depot_locker(creature_id, depot_id)
    }

    fn player_get_inbox(&mut self, creature_id: u64) -> ScriptResult<Option<u64>> {
        self.lua_script_get_inbox(creature_id)
    }

    fn item_move_to(
        &mut self,
        item_id: u64,
        dest: LuaMoveDestination,
        flags: u32,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_item_move_to(item_id, dest, flags)?;
        Ok(Some(ok))
    }

    fn item_remove(&mut self, item_id: u64, count: i32) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_item_remove(item_id, count)?;
        Ok(Some(ok))
    }

    fn container_add_item(
        &mut self,
        container_id: u64,
        item_type: u16,
        count: u32,
        index: i32,
        flags: u32,
    ) -> ScriptResult<Option<u64>> {
        self.lua_script_container_add_item(container_id, ItemTypeId(item_type), count, index, flags)
    }

    fn item_set_action_id(&mut self, item_id: u64, action_id: u16) -> ScriptResult<()> {
        self.lua_script_set_action_id(item_id, action_id)
    }

    fn item_set_unique_id(&mut self, item_id: u64, unique_id: u16) -> ScriptResult<()> {
        self.lua_script_set_unique_id(item_id, unique_id)
    }

    fn item_set_store_item(&mut self, item_id: u64, store: bool) -> ScriptResult<()> {
        self.lua_script_set_store_item(item_id, store)
    }

    fn item_set_custom_attribute(
        &mut self,
        item_id: u64,
        key: String,
        value: i64,
    ) -> ScriptResult<()> {
        self.lua_script_set_custom_attribute(item_id, key, value)
    }

    fn item_set_text_attribute(
        &mut self,
        item_id: u64,
        attr_bits: u32,
        text: String,
    ) -> ScriptResult<bool> {
        self.script_item_set_text(item_id, attr_bits, text)
    }

    fn item_set_int_attribute(
        &mut self,
        item_id: u64,
        attr_bits: u32,
        value: i64,
    ) -> ScriptResult<bool> {
        self.script_item_set_int(item_id, attr_bits, value)
    }

    fn item_remove_attribute(&mut self, item_id: u64, attr_bits: u32) -> ScriptResult<bool> {
        self.script_item_remove_attribute(item_id, attr_bits)
    }

    fn item_set_custom_value(
        &mut self,
        item_id: u64,
        key: String,
        value: tfs_rust_common::ScriptAttrValue,
    ) -> ScriptResult<bool> {
        self.script_item_set_custom(item_id, key, value)
    }

    fn item_remove_custom_attribute(&mut self, item_id: u64, key: &str) -> ScriptResult<bool> {
        self.script_item_remove_custom(item_id, key)
    }

    fn item_set_destination(&mut self, item_id: u64, dest: Position) -> ScriptResult<bool> {
        self.script_item_set_destination(item_id, dest)
    }

    fn player_feed(&mut self, creature_id: u64, amount: u32) -> ScriptResult<()> {
        self.lua_script_player_feed(creature_id, amount)
    }

    fn player_send_cancel_message(&mut self, creature_id: u64, text: String) -> ScriptResult<()> {
        self.lua_script_player_send_cancel_message(creature_id, text)
    }

    fn player_add_condition(
        &mut self,
        creature_id: u64,
        spec: ConditionApplySpec,
    ) -> ScriptResult<()> {
        self.lua_script_player_add_condition(creature_id, spec)
    }

    fn player_set_in_fight(&mut self, creature_id: u64, in_fight: bool) -> ScriptResult<()> {
        self.lua_script_player_set_in_fight(creature_id, in_fight)
    }

    fn player_remove_condition(
        &mut self,
        creature_id: u64,
        ctype: i32,
        cond_id: i32,
        sub_id: u32,
    ) -> ScriptResult<()> {
        self.lua_script_player_remove_condition(creature_id, ctype, cond_id, sub_id)
    }

    fn send_channel_message(
        &mut self,
        channel_id: u16,
        speak_type: u8,
        text: String,
    ) -> ScriptResult<()> {
        self.lua_script_send_channel_message(channel_id, speak_type, text)
    }

    fn position_send_magic_effect(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        effect: u8,
    ) -> ScriptResult<()> {
        let pos = tfs_rust_common::Position { x, y, z };
        self.broadcast_magic_effect(pos, effect);
        Ok(())
    }

    fn item_decay(&mut self, item_id: u64) -> ScriptResult<()> {
        // TFS `luaItemDecay` → `Item::startDecaying` → `Game::startDecay`.
        if let Some(id) = self.resolve_item_u64(item_id) {
            self.start_decay(id);
        }
        Ok(())
    }

    fn item_set_decay(
        &mut self,
        item_id: u64,
        seconds: u32,
        decay_to: u16,
    ) -> ScriptResult<Option<bool>> {
        let ok = self
            .resolve_item_u64(item_id)
            .is_some_and(|id| self.set_item_decay(id, seconds, decay_to));
        Ok(Some(ok))
    }

    fn player_add_mana(&mut self, creature_id: u64, mana_change: i32) -> ScriptResult<()> {
        self.lua_script_player_add_mana(creature_id, mana_change)
    }

    fn player_add_soul(&mut self, creature_id: u64, soul_change: i32) -> ScriptResult<()> {
        let cid = self
            .resolve_creature_u64(creature_id)
            .ok_or(ScriptError::CreatureNotFound)?;
        self.add_soul(cid, soul_change)
    }

    fn player_add_health(&mut self, creature_id: u64, health_change: i32) -> ScriptResult<()> {
        self.lua_script_player_add_health(creature_id, health_change)
    }

    fn player_add_mana_spent(&mut self, creature_id: u64, amount: u64) -> ScriptResult<()> {
        self.lua_script_player_add_mana_spent(creature_id, amount)
    }

    fn player_drink_fluid(&mut self, creature_id: u64, life: bool) -> ScriptResult<()> {
        self.drink_potion(creature_id, life)
    }

    fn player_conjure_food(&mut self, creature_id: u64) -> ScriptResult<()> {
        self.conjure_food(creature_id)
    }

    fn item_transform(
        &mut self,
        item_id: u64,
        new_type: u16,
        sub_type: i32,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_item_transform(item_id, ItemTypeId(new_type), sub_type)?;
        Ok(Some(ok))
    }

    fn combat_execute(&mut self, request: CombatExecuteRequest) -> ScriptResult<()> {
        // PC-3a: `combat:execute(creature, variant)` — synchronous AoE combat.
        // C++ reference: `luascript.cpp:13198` `luaCombatExecute` →
        // `Combat::doCombat` (`combat.cpp:683,737`). The Lua side resolved
        // area offsets + formula min/max; the core iterates tiles, checks
        // `throw_possible`, and applies damage per creature.
        // A Lua spell centred on its caster is a 7.72 circle spell:
        // `ExecuteCircleSpell` (`magic.c`) visits the `Circle` rings from the
        // centre outwards, so the tiles go out in ring order, not matrix order.
        let mut request = request;
        if (request.center_x, request.center_y, request.center_z)
            == (request.caster_x, request.caster_y, request.caster_z)
        {
            crate::combat::spell_tile_order::order_spell_offsets(&mut request.area_offsets, None);
        }
        self.combat_execute_from_lua(&request)
    }

    fn area_combat(&mut self, request: CombatExecuteRequest) -> ScriptResult<()> {
        // Its own blast: the target limit and the exhaust of a spell or rune script that is
        // running belong to that spell's `combat:execute`.
        let only = self.script_env.combat_only_target.take();
        let exhaust = std::mem::take(&mut self.script_env.rune_effect_exhaust);
        let result = self.combat_execute(request);
        self.script_env.combat_only_target = only;
        self.script_env.rune_effect_exhaust = exhaust;
        result
    }

    fn challenge_creature(
        &mut self,
        challenger_id: u64,
        target_id: u64,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_do_challenge_creature(challenger_id, target_id);
        Ok(Some(ok))
    }

    fn create_monster(
        &mut self,
        name: String,
        x: u16,
        y: u16,
        z: u8,
        extended: bool,
        force: bool,
        effect: u8,
    ) -> ScriptResult<Option<u64>> {
        self.lua_script_create_monster(&name, x, y, z, extended, force, effect)
    }

    fn summon_creature(&mut self, master_id: u64, name: String) -> ScriptResult<Option<u64>> {
        Ok(self.lua_script_summon_creature(master_id, &name))
    }

    fn try_break_illusion_item(&mut self, creature_id: u64) -> ScriptResult<Option<bool>> {
        let broken = self.lua_script_try_break_illusion_item(creature_id);
        Ok(Some(broken))
    }

    fn start_raid(&mut self, name: String) -> ScriptResult<Option<i32>> {
        let rv = self.schedule_raid_now(&name);
        Ok(Some(crate::raid_waves::raid_return_to_lua_i32(
            crate::return_value::ReturnValue::from_result(rv),
        )))
    }

    fn create_npc(
        &mut self,
        name: String,
        x: u16,
        y: u16,
        z: u8,
        force: bool,
    ) -> ScriptResult<Option<u64>> {
        self.lua_script_create_npc(&name, x, y, z, force)
    }

    fn npc_set_master_pos(
        &mut self,
        npc_id: u64,
        x: u16,
        y: u16,
        z: u8,
        radius: Option<u16>,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_npc_set_master_pos(npc_id, x, y, z, radius);
        Ok(Some(ok))
    }

    fn set_game_state(&mut self, state: i32) -> ScriptResult<()> {
        self.lua_script_set_game_state(state);
        Ok(())
    }

    fn game_reload(&mut self, reload_type: i32) -> ScriptResult<()> {
        crate::lua::lend::request_script_reload(reload_type);
        Ok(())
    }

    fn player_set_sex(&mut self, creature_id: u64, sex: u8) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_player_set_sex(creature_id, sex);
        Ok(Some(ok))
    }

    fn party_set_shared_experience(
        &mut self,
        party_id: u32,
        enabled: bool,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_party_set_shared_experience(party_id, enabled);
        Ok(Some(ok))
    }

    fn add_summon(&mut self, master_id: u64, summon_id: u64) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_add_summon(master_id, summon_id)?;
        Ok(Some(ok))
    }

    fn remove_summon(&mut self, master_id: u64, summon_id: u64) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_remove_summon(master_id, summon_id)?;
        Ok(Some(ok))
    }

    fn set_monster_outfit(
        &mut self,
        creature_id: u64,
        monster_name: String,
        ticks_ms: i32,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_set_monster_outfit(creature_id, &monster_name, ticks_ms)?;
        Ok(Some(ok))
    }

    fn set_item_outfit(
        &mut self,
        creature_id: u64,
        item_type: u16,
        ticks_ms: i32,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_set_item_outfit(creature_id, ItemTypeId(item_type), ticks_ms)?;
        Ok(Some(ok))
    }

    fn add_damage_condition(
        &mut self,
        attacker_id: u64,
        target_id: u64,
        ctype: i32,
        list: i32,
        damage: i32,
        period: i32,
        rounds: i32,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_add_damage_condition(
            attacker_id,
            target_id,
            ctype,
            list,
            damage,
            period,
            rounds,
        )?;
        Ok(Some(ok))
    }

    fn creature_move_to_tile(
        &mut self,
        creature_id: u64,
        x: u16,
        y: u16,
        z: u8,
        flags: u32,
    ) -> ScriptResult<Option<bool>> {
        let ret = self.lua_script_creature_move_to_tile(creature_id, x, y, z, flags)?;
        Ok(Some(ret))
    }

    fn creature_teleport(
        &mut self,
        creature_id: u64,
        x: u16,
        y: u16,
        z: u8,
        push_movement: bool,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_creature_teleport(creature_id, x, y, z, push_movement)?;
        Ok(Some(ok))
    }

    fn player_send_text_message(
        &mut self,
        creature_id: u64,
        msg_class: u8,
        text: String,
    ) -> ScriptResult<()> {
        self.lua_script_player_send_text_message(creature_id, msg_class, text)
    }

    fn npc_say(&mut self, npc_id: u64, text: String) -> ScriptResult<()> {
        self.npc_lua_say_u64(npc_id, text.as_str())
    }

    fn npc_set_focus(&mut self, npc_id: u64, player_id: Option<u64>) -> ScriptResult<()> {
        self.npc_lua_set_focus_u64(npc_id, player_id)
    }

    fn npc_set_speech_bubble(&mut self, npc_id: u64, bubble: u8) -> ScriptResult<()> {
        self.npc_lua_set_speech_bubble_u64(npc_id, bubble)
    }

    fn npc_end_conversation(&mut self, npc_id: u64, player_id: Option<u64>) -> ScriptResult<()> {
        self.npc_lua_end_conversation_u64(npc_id, player_id)
    }

    fn player_bank(
        &mut self,
        creature_id: u64,
        request: tfs_rust_lua::BankRequest,
    ) -> ScriptResult<&'static str> {
        self.player_bank_u64(creature_id, request)
    }

    fn player_bank_deposit(&mut self, creature_id: u64, amount: u64) -> ScriptResult<()> {
        self.player_bank_deposit_u64(creature_id, amount)
    }

    fn player_bank_withdraw(&mut self, creature_id: u64, amount: u64) -> ScriptResult<()> {
        self.player_bank_withdraw_u64(creature_id, amount)
    }

    fn player_remove_money(&mut self, creature_id: u64, amount: u64) -> ScriptResult<Option<bool>> {
        let ok = self.player_remove_money_u64(creature_id, amount);
        Ok(Some(ok))
    }

    fn player_remove_total_money(
        &mut self,
        creature_id: u64,
        amount: u64,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.player_remove_total_money_u64(creature_id, amount);
        Ok(Some(ok))
    }

    fn player_can_carry_money(
        &mut self,
        creature_id: u64,
        amount: u64,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.player_can_carry_money_u64(creature_id, amount);
        Ok(Some(ok))
    }

    fn player_set_bank_balance(&mut self, creature_id: u64, balance: u64) -> ScriptResult<()> {
        let ok = self.player_set_bank_balance_u64(creature_id, balance);
        if ok {
            Ok(())
        } else {
            Err(ScriptError::PlayerNotFound)
        }
    }

    fn player_set_stamina(&mut self, creature_id: u64, minutes: u16) -> ScriptResult<()> {
        let ok = self.player_set_stamina_u64(creature_id, minutes);
        if ok {
            Ok(())
        } else {
            Err(ScriptError::PlayerNotFound)
        }
    }

    fn player_add_outfit(
        &mut self,
        creature_id: u64,
        look_type: u16,
        addons: u8,
    ) -> ScriptResult<()> {
        let ok = self.player_add_outfit_u64(creature_id, look_type, addons);
        if ok {
            Ok(())
        } else {
            Err(ScriptError::PlayerNotFound)
        }
    }

    fn player_add_tibia_coins(
        &mut self,
        creature_id: u64,
        amount: u64,
        transferable: bool,
        why: String,
    ) -> ScriptResult<bool> {
        Ok(self.player_add_coins_u64(creature_id, amount, transferable, why))
    }

    fn player_set_mount(
        &mut self,
        creature_id: u64,
        mount_id: u8,
        owned: bool,
    ) -> ScriptResult<Option<bool>> {
        Ok(Some(self.player_set_mount_owned_u64(
            creature_id,
            mount_id,
            owned,
        )))
    }

    fn player_remove_outfit(
        &mut self,
        creature_id: u64,
        look_type: u16,
    ) -> ScriptResult<Option<bool>> {
        match self.player_remove_outfit_u64(creature_id, look_type) {
            Some(removed) => Ok(Some(removed)),
            None => Err(ScriptError::PlayerNotFound),
        }
    }

    fn player_remove_outfit_addon(
        &mut self,
        creature_id: u64,
        look_type: u16,
        addons: u8,
    ) -> ScriptResult<Option<bool>> {
        match self.player_remove_outfit_addon_u64(creature_id, look_type, addons) {
            Some(removed) => Ok(Some(removed)),
            None => Err(ScriptError::PlayerNotFound),
        }
    }

    fn player_set_premium_ends_at(&mut self, creature_id: u64, ends_at: u32) -> ScriptResult<()> {
        let ok = self.player_set_premium_ends_at_u64(creature_id, ends_at);
        if ok {
            Ok(())
        } else {
            Err(ScriptError::PlayerNotFound)
        }
    }

    fn player_set_storage_value(
        &mut self,
        creature_id: u64,
        key: u32,
        value: i32,
    ) -> ScriptResult<()> {
        self.lua_script_player_set_storage(creature_id, key, value)
    }

    fn player_set_town(&mut self, creature_id: u64, town_id: u32) -> ScriptResult<()> {
        self.lua_script_player_set_town(creature_id, town_id)
    }

    fn set_world_light(&mut self, level: u8, color: u8) -> ScriptResult<Option<bool>> {
        let ok = self.set_world_light(level, color);
        Ok(Some(ok))
    }

    fn clear_field(
        &mut self,
        exclude_item_id: u64,
        exclude_creature_id: Option<u64>,
    ) -> ScriptResult<()> {
        let w = self;
        let Some(item) = w.resolve_item_u64(exclude_item_id) else {
            return Ok(());
        };
        let exclude_cid = exclude_creature_id.and_then(|id| w.resolve_creature_u64(id));
        w.clear_field(item, exclude_cid);
        Ok(())
    }

    fn player_change_experience(
        &mut self,
        creature_id: u64,
        amount: u64,
        remove: bool,
        send_text: bool,
    ) -> ScriptResult<bool> {
        self.script_player_change_experience(creature_id, amount, remove, send_text)
    }

    fn player_gm_spell(
        &mut self,
        creature_id: u64,
        spell: u8,
        param: &str,
        mark: Option<(u16, u16, u8)>,
    ) -> ScriptResult<bool> {
        let Some(spell) = crate::spell::gm_teleport_772::GmSpell::from_code(spell) else {
            return Err(format!("player_gm_spell: unknown spell {spell}").into());
        };
        let Some(cid) = self.resolve_creature_u64(creature_id) else {
            return Ok(false);
        };
        let mark = mark.map(|(x, y, z)| tfs_rust_common::position::Position { x, y, z });
        Ok(self.gm_spell_772(cid, spell, param, mark))
    }

    fn player_add_skill_levels(
        &mut self,
        creature_id: u64,
        skill: i32,
        levels: i32,
    ) -> ScriptResult<bool> {
        self.script_player_add_skill_levels(creature_id, skill, levels)
    }

    fn creature_set_health(&mut self, creature_id: u64, health: i32) -> ScriptResult<bool> {
        self.script_creature_set_health(creature_id, health)
    }

    fn creature_set_max_health(&mut self, creature_id: u64, max_health: i32) -> ScriptResult<bool> {
        self.script_creature_set_max_health(creature_id, max_health)
    }

    fn creature_change_speed(&mut self, creature_id: u64, delta: i32) -> ScriptResult<bool> {
        self.script_creature_change_speed(creature_id, delta)
    }

    fn creature_set_target(&mut self, creature_id: u64, target: Option<u64>) -> ScriptResult<bool> {
        self.script_creature_set_target(creature_id, target)
    }

    fn creature_set_drop_loot(&mut self, creature_id: u64, drop_loot: bool) -> ScriptResult<bool> {
        self.script_creature_set_drop_loot(creature_id, drop_loot)
    }

    fn player_set_max_mana(&mut self, creature_id: u64, max_mana: i32) -> ScriptResult<bool> {
        self.script_player_set_max_mana(creature_id, max_mana)
    }

    fn player_set_capacity(&mut self, creature_id: u64, capacity: i32) -> ScriptResult<bool> {
        self.script_player_set_capacity(creature_id, capacity)
    }

    fn player_add_money(&mut self, creature_id: u64, amount: i32) -> ScriptResult<bool> {
        self.script_player_add_money(creature_id, amount)
    }

    fn player_save(&mut self, creature_id: u64) -> ScriptResult<bool> {
        self.script_player_save(creature_id)
    }

    fn player_learn_spell(&mut self, creature_id: u64, name: &str) -> ScriptResult<bool> {
        self.script_player_learn_spell(creature_id, name)
    }

    fn player_forget_spell(&mut self, creature_id: u64, name: &str) -> ScriptResult<bool> {
        self.script_player_forget_spell(creature_id, name)
    }

    fn player_set_blessing(
        &mut self,
        creature_id: u64,
        index: i32,
        on: bool,
    ) -> ScriptResult<bool> {
        self.script_player_set_blessing(creature_id, index, on)
    }

    fn player_open_channel(&mut self, creature_id: u64, channel_id: u16) -> ScriptResult<bool> {
        self.script_player_open_channel(creature_id, channel_id)
    }

    fn player_set_account_type(
        &mut self,
        creature_id: u64,
        account_type: u8,
    ) -> ScriptResult<bool> {
        self.script_player_set_account_type(creature_id, account_type)
    }

    fn player_send_private_message(
        &mut self,
        creature_id: u64,
        speaker: Option<u64>,
        text: String,
        talk_type: u8,
    ) -> ScriptResult<bool> {
        self.script_player_send_private_message(creature_id, speaker, text, talk_type)
    }

    fn position_send_distance_effect(
        &mut self,
        from: (u16, u16, u8),
        to: (u16, u16, u8),
        effect: u8,
    ) -> ScriptResult<()> {
        let at = |(x, y, z): (u16, u16, u8)| tfs_rust_common::Position { x, y, z };
        self.broadcast_distance_shoot(at(from), at(to), effect);
        Ok(())
    }

    fn player_add_skill_tries(
        &mut self,
        creature_id: u64,
        skill: i32,
        tries: u64,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_add_skill_tries(creature_id, skill, tries)?;
        Ok(ok.then_some(true))
    }

    fn tile_add_item(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
        count: u16,
        flags: u32,
    ) -> ScriptResult<Option<u64>> {
        self.lua_script_tile_add_item(x, y, z, ItemTypeId(item_type), count, flags)
    }

    fn game_create_item(
        &mut self,
        item_type: u16,
        count: u16,
        position: Option<(u16, u16, u8)>,
    ) -> ScriptResult<Option<u64>> {
        self.lua_script_game_create_item(ItemTypeId(item_type), count, position)
    }

    fn target_combat_health(
        &mut self,
        attacker_id: Option<u64>,
        target_id: u64,
        combat_type: i32,
        damage_min: i32,
        damage_max: i32,
        effect: i32,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_target_combat_health(
            attacker_id,
            target_id,
            combat_type,
            damage_min,
            damage_max,
            effect,
        )?;
        Ok(Some(ok))
    }

    fn player_say(
        &mut self,
        creature_id: u64,
        text: String,
        speak_type: u8,
        target: Option<u64>,
        at: Option<(u16, u16, u8)>,
    ) -> ScriptResult<()> {
        let at = at.map(|(x, y, z)| Position { x, y, z });
        self.lua_script_player_say(creature_id, text, speak_type, target, at)
    }

    fn player_show_text_dialog(
        &mut self,
        creature_id: u64,
        item_type: u16,
        text: String,
    ) -> ScriptResult<()> {
        self.lua_script_show_text_dialog(creature_id, ItemTypeId(item_type), text)
    }

    fn add_item_ex(
        &mut self,
        item_id: u64,
        dest: LuaMoveDestination,
        can_drop_on_map: bool,
        index: i32,
        flags: u32,
    ) -> ScriptResult<Option<i32>> {
        let rv = self.lua_script_add_item_ex(item_id, dest, can_drop_on_map, index, flags)?;
        Ok(Some(rv))
    }

    fn game_create_tile(&mut self, x: u16, y: u16, z: u8, is_dynamic: bool) -> ScriptResult<()> {
        self.lua_script_game_create_tile(x, y, z, is_dynamic)
    }

    fn player_register_creature_event(
        &mut self,
        creature_id: u64,
        name: String,
        register: bool,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_player_register_creature_event(creature_id, name, register)?;
        Ok(Some(ok))
    }

    fn player_send_outfit_window(&mut self, creature_id: u64) -> ScriptResult<()> {
        self.lua_script_send_outfit_window(creature_id)
    }

    fn player_send_tutorial(&mut self, creature_id: u64, tutorial_id: u8) -> ScriptResult<bool> {
        self.lua_script_send_tutorial(creature_id, tutorial_id)
    }

    fn player_send_modal_window(
        &mut self,
        creature_id: u64,
        window: &tfs_rust_lua::ModalWindow,
    ) -> ScriptResult<bool> {
        self.player_send_modal_window_u64(creature_id, window)
    }

    fn player_send_extended_opcode(
        &mut self,
        creature_id: u64,
        opcode: u8,
        buffer: &str,
    ) -> ScriptResult<bool> {
        self.lua_script_send_extended_opcode(creature_id, opcode, buffer)
    }

    fn player_add_map_mark(
        &mut self,
        creature_id: u64,
        pos: (u16, u16, u8),
        icon: u8,
        text: String,
    ) -> ScriptResult<bool> {
        self.lua_script_add_map_mark(creature_id, pos, icon, &text)
    }

    fn player_set_outfit(
        &mut self,
        creature_id: u64,
        look_type: i32,
        look_head: i32,
        look_body: i32,
        look_legs: i32,
        look_feet: i32,
        look_addons: i32,
    ) -> ScriptResult<()> {
        self.lua_script_set_outfit(
            creature_id,
            look_type,
            look_head,
            look_body,
            look_legs,
            look_feet,
            look_addons,
        )
    }

    fn player_set_vocation(
        &mut self,
        creature_id: u64,
        vocation_id: i32,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_set_vocation(creature_id, vocation_id)?;
        Ok(Some(ok))
    }

    fn player_set_direction(
        &mut self,
        creature_id: u64,
        direction: u8,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_set_direction(creature_id, direction)?;
        Ok(Some(ok))
    }

    fn save_server(&mut self) -> ScriptResult<()> {
        self.lua_script_save_server();
        Ok(())
    }

    fn player_set_ghost_mode(&mut self, creature_id: u64, enabled: bool) -> ScriptResult<()> {
        self.lua_script_set_ghost_mode(creature_id, enabled)
    }

    fn creature_remove(&mut self, creature_id: u64) -> ScriptResult<()> {
        self.lua_script_creature_remove(creature_id)
    }

    fn house_set_owner(&mut self, house_id: u32, guid: u32) -> ScriptResult<()> {
        self.lua_script_house_set_owner(house_id, PlayerGuid::new(guid));
        Ok(())
    }

    fn house_set_access_list(
        &mut self,
        house_id: u32,
        list_id: u32,
        text: String,
    ) -> ScriptResult<()> {
        self.lua_script_house_set_access_list(house_id, list_id, text);
        Ok(())
    }

    fn house_kick_player(
        &mut self,
        house_id: u32,
        kicker_id: u64,
        target_id: u64,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_house_kick_player(house_id, kicker_id, target_id);
        Ok(Some(ok))
    }

    fn house_save(&mut self, house_id: u32) -> ScriptResult<()> {
        let _ = house_id;
        Ok(())
    }

    fn house_start_trade(
        &mut self,
        house_id: u32,
        player_id: u64,
        partner_id: u64,
    ) -> ScriptResult<Option<i32>> {
        let rv = self.lua_house_start_trade(house_id, player_id, partner_id);
        Ok(Some(rv))
    }

    fn player_set_edit_house(
        &mut self,
        creature_id: u64,
        house_id: u32,
        list_id: u32,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_player_set_edit_house(creature_id, house_id, list_id);
        Ok(Some(ok))
    }

    fn player_send_house_window(
        &mut self,
        creature_id: u64,
        house_id: u32,
        list_id: u32,
    ) -> ScriptResult<Option<bool>> {
        let ok = self.lua_script_player_send_house_window(creature_id, house_id, list_id);
        Ok(Some(ok))
    }

    fn open_shop_window(
        &mut self,
        player_id: u64,
        npc_id: u64,
        items: Vec<ShopItemSpec>,
    ) -> ScriptResult<()> {
        let Some(player) = self.resolve_creature_from_script(player_id) else {
            return Err("openShopWindow: player not found".into());
        };
        let Some(npc) = self.resolve_creature_from_script(npc_id) else {
            return Err("openShopWindow: npc not found".into());
        };
        let active = items
            .into_iter()
            .map(|item| crate::shop::ActiveShopItem {
                item_id: ItemTypeId(item.item_id),
                sub_type: item.sub_type,
                buy_price: item.buy_price,
                sell_price: item.sell_price,
                name: item.name,
                container_id: item.container_id,
            })
            .collect();
        self.player_open_shop(player, npc, active);
        Ok(())
    }

    fn close_shop_window(
        &mut self,
        player_id: u64,
        npc_id: Option<u64>,
        send_wire: bool,
    ) -> ScriptResult<()> {
        let Some(player) = self.resolve_creature_from_script(player_id) else {
            return Ok(());
        };
        if let Some(npc_u64) = npc_id {
            let merchant = self.player_shop_npc(player);
            let expected = self.resolve_creature_from_script(npc_u64);
            if merchant != expected {
                return Ok(());
            }
        }
        self.player_close_shop(player, send_wire);
        Ok(())
    }

    fn tool_use(&mut self, request: ToolUseRequest) -> ScriptResult<Option<bool>> {
        let ok = crate::tool_use::apply(self, &request);
        Ok(Some(ok))
    }

    fn conjure_item(&mut self, request: ConjureRequest) -> ScriptResult<Option<bool>> {
        let ok = crate::conjure::apply(self, &request);
        Ok(Some(ok))
    }

    fn world_random(&mut self, min: i32, max: i32) -> Option<i32> {
        Some(self.parity_random(min, max))
    }

    fn moveuse_damage(
        &mut self,
        attacker: Option<u64>,
        victim: u64,
        damage_type: i32,
        damage: i32,
    ) -> ScriptResult<bool> {
        let attacker = attacker.and_then(|id| self.resolve_creature_u64(id));
        let Some(victim) = self.resolve_creature_u64(victim) else {
            return Ok(false);
        };
        Ok(self.moveuse_damage_772(attacker, victim, damage_type, damage))
    }

    fn game_text_effect(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        text: &str,
        radius: i32,
    ) -> ScriptResult<()> {
        self.text_effect_772(text, tfs_rust_common::Position { x, y, z }, radius);
        Ok(())
    }

    fn game_map_remove_item(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
    ) -> ScriptResult<Option<bool>> {
        let pos = tfs_rust_common::Position { x, y, z };
        let ok = self.game_remove_item_in_position(pos, ItemTypeId(item_type))?;
        Ok(Some(ok))
    }

    fn game_map_transform_item(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        from_type: u16,
        to_type: u16,
    ) -> ScriptResult<Option<bool>> {
        let pos = tfs_rust_common::Position { x, y, z };
        let ok =
            self.game_transform_item_in_position(pos, ItemTypeId(from_type), ItemTypeId(to_type))?;
        Ok(Some(ok))
    }

    fn game_map_remove_movable_items(&mut self, x: u16, y: u16, z: u8) -> ScriptResult<()> {
        let pos = tfs_rust_common::Position { x, y, z };
        self.game_remove_items_in_position(pos)
    }

    fn game_map_set_item_action_id(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
        action_id: u16,
    ) -> ScriptResult<Option<bool>> {
        let pos = tfs_rust_common::Position { x, y, z };
        let ok = self.game_set_map_item_action_id(pos, ItemTypeId(item_type), action_id)?;
        Ok(Some(ok))
    }

    fn game_set_global_storage(&mut self, key: u32, value: i32) -> ScriptResult<()> {
        self.set_global_storage(key, value);
        Ok(())
    }

    fn tile_relocate_to(
        &mut self,
        from_x: u16,
        from_y: u16,
        from_z: u8,
        to_x: u16,
        to_y: u16,
        to_z: u8,
    ) -> ScriptResult<Option<bool>> {
        let from = tfs_rust_common::Position {
            x: from_x,
            y: from_y,
            z: from_z,
        };
        let to = tfs_rust_common::Position {
            x: to_x,
            y: to_y,
            z: to_z,
        };
        let ok = self.tile_relocate_to(from, to);
        Ok(Some(ok))
    }

    fn refresh_map(&mut self) -> ScriptResult<Option<i32>> {
        let n = self.refresh_map();
        Ok(Some(n as i32))
    }
}
