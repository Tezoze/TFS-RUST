//! Writes a Lua script makes to the game world.
//!
//! `tfs-rust-core` implements [`ScriptHost`] for `GameWorld`; the bridge lends the world as
//! `&mut dyn ScriptHost` for the length of one script call (see [`crate::world_scope`]).
//! Each method is the write behind one `call_*` binding in [`crate::lua_mutation`]. A method
//! that reports back to Lua returns `Some(value)`, or `None` when it has nothing to report.

use crate::lua_mutation::{
    CombatExecuteRequest, ConditionApplySpec, ConjureRequest, LuaMoveDestination, ShopItemSpec,
    ToolUseRequest,
};
use crate::script_error::ScriptResult;

/// One banker request from a script (`data/npc/lib/bank.lua`, docs/860/BANK_860.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BankRequest {
    /// Inventory coins into the bank account.
    Deposit { amount: u64 },
    /// Bank account into inventory coins.
    Withdraw { amount: u64 },
    /// Bank account to another character's bank account, online or not. A transfer to an
    /// offline character finishes after a database lookup; `npc` then says `done` or
    /// `failed`.
    Transfer {
        name: String,
        amount: u64,
        npc: Option<u64>,
        done: String,
        failed: String,
        /// Said instead of `failed` when the offline character only has a junior account;
        /// empty means `failed`.
        junior: String,
    },
    /// Swap coins: `count` coins of `to` for the same worth of `from`.
    Change { from: u16, to: u16, count: u32 },
}

/// Game-state writes requested from Lua userdata methods (`luascript.cpp`).
pub trait ScriptHost {
    /// Behind `call_lua_add_item`.
    fn player_add_item(&mut self, creature_id: u64, item_type: u16, count: u16)
    -> ScriptResult<()>;

    /// Behind `call_lua_add_item_full`.
    fn player_add_item_full(
        &mut self,
        creature_id: u64,
        item_type: u16,
        count: u32,
        sub_type: i32,
        can_drop_on_map: bool,
        slot: u8,
    ) -> ScriptResult<Option<u64>>;

    /// Behind `call_lua_remove_item`.
    fn player_remove_item(
        &mut self,
        creature_id: u64,
        item_type: u16,
        count: u32,
        sub_type: i32,
        ignore_equipped: bool,
    ) -> ScriptResult<Option<bool>>;

    /// Behind `call_lua_get_depot_chest`.
    fn player_get_depot_chest(
        &mut self,
        creature_id: u64,
        depot_id: u32,
        auto_create: bool,
    ) -> ScriptResult<Option<u64>>;

    /// `player:getDepotLocker(depotId)` — TFS `Player::getDepotLocker` (`player.cpp:826`).
    /// Behind `call_lua_get_depot_locker`.
    fn player_get_depot_locker(
        &mut self,
        creature_id: u64,
        depot_id: u32,
    ) -> ScriptResult<Option<u64>>;

    /// Behind `call_lua_get_inbox`.
    fn player_get_inbox(&mut self, creature_id: u64) -> ScriptResult<Option<u64>>;

    /// Behind `call_lua_item_move_to`.
    fn item_move_to(
        &mut self,
        item_id: u64,
        dest: LuaMoveDestination,
        flags: u32,
    ) -> ScriptResult<Option<bool>>;

    /// Behind `call_lua_item_remove`.
    fn item_remove(&mut self, item_id: u64, count: i32) -> ScriptResult<Option<bool>>;

    /// Behind `call_lua_container_add_item`.
    fn container_add_item(
        &mut self,
        container_id: u64,
        item_type: u16,
        count: u32,
        index: i32,
        flags: u32,
    ) -> ScriptResult<Option<u64>>;

    /// Behind `call_lua_set_action_id`.
    fn item_set_action_id(&mut self, item_id: u64, action_id: u16) -> ScriptResult<()>;

    /// Behind `call_lua_set_unique_id`.
    fn item_set_unique_id(&mut self, item_id: u64, unique_id: u16) -> ScriptResult<()>;

    /// Behind `call_lua_set_store_item`.
    fn item_set_store_item(&mut self, item_id: u64, store: bool) -> ScriptResult<()>;

    /// `item:setAttribute("keynumber", n)` — Remere custom attrs.
    fn item_set_custom_attribute(
        &mut self,
        item_id: u64,
        key: String,
        value: i64,
    ) -> ScriptResult<()>;

    /// `item:setAttribute` for a text; empty removes it. `false` = gone item or no text bit.
    fn item_set_text_attribute(
        &mut self,
        item_id: u64,
        attr_bits: u32,
        text: String,
    ) -> ScriptResult<bool> {
        let _ = (item_id, attr_bits, text);
        Err("item_set_text_attribute: not supported by this host".into())
    }

    /// `item:setAttribute` for a number. `false` = gone item or not writable.
    fn item_set_int_attribute(
        &mut self,
        item_id: u64,
        attr_bits: u32,
        value: i64,
    ) -> ScriptResult<bool> {
        let _ = (item_id, attr_bits, value);
        Err("item_set_int_attribute: not supported by this host".into())
    }

    /// `item:removeAttribute(ITEM_ATTRIBUTE_*)`.
    fn item_remove_attribute(&mut self, item_id: u64, attr_bits: u32) -> ScriptResult<bool> {
        let _ = (item_id, attr_bits);
        Err("item_remove_attribute: not supported by this host".into())
    }

    /// `item:setCustomAttribute(key, value)`, keeping the value's type.
    fn item_set_custom_value(
        &mut self,
        item_id: u64,
        key: String,
        value: tfs_rust_common::ScriptAttrValue,
    ) -> ScriptResult<bool> {
        let _ = (item_id, key, value);
        Err("item_set_custom_value: not supported by this host".into())
    }

    /// `item:removeCustomAttribute(key)`: `true` when the item had it.
    fn item_remove_custom_attribute(&mut self, item_id: u64, key: &str) -> ScriptResult<bool> {
        let _ = (item_id, key);
        Err("item_remove_custom_attribute: not supported by this host".into())
    }

    /// `item:setDestination(position)`: `false` when the item is no teleport.
    fn item_set_destination(
        &mut self,
        item_id: u64,
        dest: tfs_rust_common::Position,
    ) -> ScriptResult<bool> {
        let _ = (item_id, dest);
        Err("item_set_destination: not supported by this host".into())
    }

    /// 772 `SKILL_FED` refill — `player:feed(amount)` adds to `food_remaining`
    /// (`moveuse.cc:1846` `SetTimer(SKILL_FED, CurFoodTime + ObjFoodTime, ...)`).
    fn player_feed(&mut self, creature_id: u64, amount: u32) -> ScriptResult<()>;

    /// `player:sendCancelMessage(text)` — `protocolgame.cpp` `sendTextMessage(
    /// MESSAGE_STATUS_SMALL, text)`. LUA-3; outbound-only, immediate apply.
    /// `text` is the already-resolved player-visible message string (the binding
    /// maps integer RETURNVALUE codes to descriptions before constructing this).
    fn player_send_cancel_message(&mut self, creature_id: u64, text: String) -> ScriptResult<()>;

    /// `player:addCondition(condition)` — `luascript.cpp:2117`
    /// `Creature::addCondition`. LUA-4 / PC-3a Phase 3: full builder fields via
    /// [`ConditionApplySpec`].
    fn player_add_condition(
        &mut self,
        creature_id: u64,
        spec: ConditionApplySpec,
    ) -> ScriptResult<()>;

    /// `player:removeCondition(type, id, subId)` — `luascript.cpp:2118`
    /// `Creature::removeCondition`. LUA-4; immediate apply.
    fn player_remove_condition(
        &mut self,
        creature_id: u64,
        ctype: i32,
        cond_id: i32,
        sub_id: u32,
    ) -> ScriptResult<()>;

    /// `player:setInFight(bool)` — TFS `Player::onAttackedCreature` / PZ-lock
    /// fight flag. PC-3a Phase 3: `poison_storm.lua` sets in-fight when a
    /// player is hit by the AoE poison.
    fn player_set_in_fight(&mut self, creature_id: u64, in_fight: bool) -> ScriptResult<()>;

    /// `sendChannelMessage(channelId, type, message)` — `chat.cpp` channel
    /// broadcast (server-originated, anonymous speaker). LUA-4 §1.7.
    fn send_channel_message(
        &mut self,
        channel_id: u16,
        speak_type: u8,
        text: String,
    ) -> ScriptResult<()>;

    /// `Position:sendMagicEffect(effect)` — `game.cpp:4816` `addMagicEffect`.
    /// CH-6 talkaction `/i` green-sparkle at player position. Broadcasts the
    /// effect to all spectators at `(x, y, z)`.
    fn position_send_magic_effect(&mut self, x: u16, y: u16, z: u8, effect: u8)
    -> ScriptResult<()>;

    /// `item:decay()` — TFS `luaItemDecay` → `Game::startDecay`.
    fn item_decay(&mut self, item_id: u64) -> ScriptResult<()>;

    /// `item:setDecay(seconds, decayToId)` — instance duration + target, then `startDecay`.
    fn item_set_decay(
        &mut self,
        item_id: u64,
        seconds: u32,
        decay_to: u16,
    ) -> ScriptResult<Option<bool>>;

    /// `player:addMana(manaChange)` — `luascript.cpp` `luaPlayerAddMana`.
    /// PC-3a Phase 5: `conjureItem` dual-hand second-conjure mana deduction.
    /// Clamps to `[0, max_mana]`; no combat animation path.
    fn player_add_mana(&mut self, creature_id: u64, mana_change: i32) -> ScriptResult<()>;

    /// `player:addSoul(soulChange)` — TFS `luaPlayerAddSoul`; clamps to `[0, soul max]`.
    fn player_add_soul(&mut self, creature_id: u64, soul_change: i32) -> ScriptResult<()> {
        let _ = (creature_id, soul_change);
        Err("player_add_soul: not supported by this host".into())
    }

    /// `creature:addHealth(healthChange)` — TFS `luaCreatureAddHealth`.
    /// E4: HP clamp like `addMana` (not `combatChangeHealth`). 772 `Heal`
    /// in `DrinkPotion` (`magic.cc:2086`, `crskill.cc:58` `TSkill::Change`).
    fn player_add_health(&mut self, creature_id: u64, health_change: i32) -> ScriptResult<()>;

    /// `player:addManaSpent(amount)` — `luascript.cpp` `luaPlayerAddManaSpent`.
    /// PC-3a Phase 5: advances magic level via `Player::magic_increase`.
    fn player_add_mana_spent(&mut self, creature_id: u64, amount: u64) -> ScriptResult<()>;

    /// `player:drinkManaFluid` / `drinkLifeFluid` — `DrinkPotion` (`magic.cc:4327`).
    /// The amount is rolled on the game-thread glibc stream. Life does not clear paralyze.
    fn player_drink_fluid(&mut self, creature_id: u64, life: bool) -> ScriptResult<()>;

    /// `player:conjureFood()` — `CreateFood` (`magic.cc`): count and kinds are rolled on
    /// the game-thread glibc stream.
    fn player_conjure_food(&mut self, creature_id: u64) -> ScriptResult<()>;

    /// `item:transform(itemId[, count/subType])` — `luascript.cpp`
    /// `luaItemTransform` → `Game::transformItem`. PC-3a Phase 5: in-place
    /// type/subtype change + cylinder notify (inventory/container).
    fn item_transform(
        &mut self,
        item_id: u64,
        new_type: u16,
        sub_type: i32,
    ) -> ScriptResult<Option<bool>>;

    /// `combat:execute(creature, variant)` — PC-3a. The Lua side resolves area
    /// offsets + formula min/max, then the core applier iterates tiles, checks
    /// `throw_possible`, and applies damage via `combat_execute_with_stimulus`.
    /// C++ reference: `luascript.cpp:13198` `luaCombatExecute` → `Combat::doCombat`.
    fn combat_execute(&mut self, request: CombatExecuteRequest) -> ScriptResult<()>;

    /// `doAreaCombat(...)`: like [`Self::combat_execute`], but outside the running spell.
    fn area_combat(&mut self, request: CombatExecuteRequest) -> ScriptResult<()> {
        let _ = request;
        Err("area_combat: not supported by this host".into())
    }

    /// `doChallengeCreature(creature, target)` — PC-3a Phase 6.
    /// C++ `luaDoChallengeCreature` → `Monster::challengeCreature` (`monster.cpp:2070`).
    fn challenge_creature(
        &mut self,
        challenger_id: u64,
        target_id: u64,
    ) -> ScriptResult<Option<bool>>;

    /// `Game.createMonster(name, pos[, extended[, force[, magicEffect]]])` — PC-3a Gap 5.
    /// C++ `luascript.cpp` `luaGameCreateMonster`. Result creature id via
    /// [`set_mutation_item_result`] (None → Lua nil). `effect` (0 = none) is shown on the
    /// monster's field before it appears, as 7.72 `CreateMonster(..., ShowEffect)`.
    #[allow(clippy::too_many_arguments)]
    fn create_monster(
        &mut self,
        name: String,
        x: u16,
        y: u16,
        z: u8,
        extended: bool,
        force: bool,
        effect: u8,
    ) -> ScriptResult<Option<u64>>;

    /// `Game.summonCreature(master, name)` — `SearchSummonField` placement.
    fn summon_creature(&mut self, master_id: u64, name: String) -> ScriptResult<Option<u64>>;

    /// `Game.tryBreakIllusionItem(creature)` — `CancelInvisibility` item roll.
    fn try_break_illusion_item(&mut self, creature_id: u64) -> ScriptResult<Option<bool>>;

    /// `Game.startRaid(name)` — TFS `luaGameStartRaid`.
    fn start_raid(&mut self, name: String) -> ScriptResult<Option<i32>>;

    /// `Game.createNpc(name, pos[, force])` — TFS `luaGameCreateNpc`.
    fn create_npc(
        &mut self,
        name: String,
        x: u16,
        y: u16,
        z: u8,
        force: bool,
    ) -> ScriptResult<Option<u64>>;

    /// `npc:setMasterPos(pos[, radius])` — TFS `luaNpcSetMasterPos`.
    fn npc_set_master_pos(
        &mut self,
        npc_id: u64,
        x: u16,
        y: u16,
        z: u8,
        radius: Option<u16>,
    ) -> ScriptResult<Option<bool>>;

    /// `Game.setGameState(state)` — TFS `luaGameSetGameState`.
    fn set_game_state(&mut self, state: i32) -> ScriptResult<()>;

    /// `Game.reload(type)` — TFS `luaGameReload` (slim).
    fn game_reload(&mut self, reload_type: i32) -> ScriptResult<()>;

    /// `player:setSex(sex)` — TFS `luaPlayerSetSex`.
    fn player_set_sex(&mut self, creature_id: u64, sex: u8) -> ScriptResult<Option<bool>>;

    /// `party:setSharedExperience(enabled)` — TFS `luaPartySetSharedExperience`.
    fn party_set_shared_experience(
        &mut self,
        party_id: u32,
        enabled: bool,
    ) -> ScriptResult<Option<bool>>;

    /// `creature:addSummon(monster)` — set master + clear target/follow.
    fn add_summon(&mut self, master_id: u64, summon_id: u64) -> ScriptResult<Option<bool>>;

    /// `creature:removeSummon(monster)` — `creature.lua`.
    fn remove_summon(&mut self, master_id: u64, summon_id: u64) -> ScriptResult<Option<bool>>;

    /// `creature:setMonsterOutfit(monster, time)` — `creature.lua`.
    fn set_monster_outfit(
        &mut self,
        creature_id: u64,
        monster_name: String,
        ticks_ms: i32,
    ) -> ScriptResult<Option<bool>>;

    /// `creature:setItemOutfit(item, time)` — `creature.lua`.
    fn set_item_outfit(
        &mut self,
        creature_id: u64,
        item_type: u16,
        ticks_ms: i32,
    ) -> ScriptResult<Option<bool>>;

    /// `creature:addDamageCondition(...)` — `creature.lua`.
    fn add_damage_condition(
        &mut self,
        attacker_id: u64,
        target_id: u64,
        ctype: i32,
        list: i32,
        damage: i32,
        period: i32,
        rounds: i32,
    ) -> ScriptResult<Option<bool>>;

    /// `creature:move(tile, flags)` — `Game::internalMoveCreature` to tile.
    fn creature_move_to_tile(
        &mut self,
        creature_id: u64,
        x: u16,
        y: u16,
        z: u8,
        flags: u32,
    ) -> ScriptResult<Option<bool>>;

    /// `creature:teleportTo(pos[, pushMovement])` — `Game::internalTeleport`.
    fn creature_teleport(
        &mut self,
        creature_id: u64,
        x: u16,
        y: u16,
        z: u8,
        push_movement: bool,
    ) -> ScriptResult<Option<bool>>;

    /// `creature:sendTextMessage(type, text)` — `Player::sendTextMessage`.
    fn player_send_text_message(
        &mut self,
        creature_id: u64,
        msg_class: u8,
        text: String,
    ) -> ScriptResult<()>;

    /// NPC-7: `npc:say(text)` — schedule NPC speech via ToDo / immediate say path.
    fn npc_say(&mut self, npc_id: u64, text: String) -> ScriptResult<()>;

    /// NPC-7: `npc:setFocus(player|nil)`.
    fn npc_set_focus(&mut self, npc_id: u64, player_id: Option<u64>) -> ScriptResult<()>;

    /// `npc:setSpeechBubble(type)`.
    fn npc_set_speech_bubble(&mut self, npc_id: u64, bubble: u8) -> ScriptResult<()> {
        let _ = (npc_id, bubble);
        Err("npc_set_speech_bubble: not supported by this host".into())
    }

    /// `npc:endConversation([player])`: end the conversation quietly (no farewell).
    fn npc_end_conversation(&mut self, npc_id: u64, player_id: Option<u64>) -> ScriptResult<()> {
        let _ = (npc_id, player_id);
        Err("npc_end_conversation: not supported by this host".into())
    }

    /// Banker requests: `player:bankDeposit`, `bankWithdraw`, `bankTransfer`, `bankChange`
    /// (`data/npc/lib/bank.lua`). Returns the outcome code the script answers with.
    fn player_bank(
        &mut self,
        creature_id: u64,
        request: BankRequest,
    ) -> ScriptResult<&'static str> {
        let _ = (creature_id, request);
        Err("player_bank: not supported by this host".into())
    }

    /// NPC-7: deposit gold into `PlayerEconomy.balance` (removes coins first).
    fn player_bank_deposit(&mut self, creature_id: u64, amount: u64) -> ScriptResult<()>;

    /// NPC-7: withdraw from bank into inventory money.
    fn player_bank_withdraw(&mut self, creature_id: u64, amount: u64) -> ScriptResult<()>;

    /// `player:removeMoney(amount)` — inventory coins only (`Player::removeMoney`).
    fn player_remove_money(&mut self, creature_id: u64, amount: u64) -> ScriptResult<Option<bool>>;

    /// `player:removeTotalMoney(amount)` — inventory then bank (`data/lib/core/player.lua`).
    fn player_remove_total_money(
        &mut self,
        creature_id: u64,
        amount: u64,
    ) -> ScriptResult<Option<bool>>;

    /// `player:canCarryMoney(amount)` — weight + backpack slots (`data/lib/core/player.lua`).
    fn player_can_carry_money(
        &mut self,
        creature_id: u64,
        amount: u64,
    ) -> ScriptResult<Option<bool>>;

    /// `player:setBankBalance(balance)` — TFS `luaPlayerSetBankBalance`.
    fn player_set_bank_balance(&mut self, creature_id: u64, balance: u64) -> ScriptResult<()>;

    /// `player:setStamina(minutes)` — `800src/luascript.cpp` `luaPlayerSetStamina`.
    fn player_set_stamina(&mut self, creature_id: u64, minutes: u16) -> ScriptResult<()>;

    /// `player:addOutfit` / `addOutfitAddon` — `800src/luascript.cpp`.
    fn player_add_outfit(
        &mut self,
        creature_id: u64,
        look_type: u16,
        addons: u8,
    ) -> ScriptResult<()>;

    /// `player:addTibiaCoins(amount[, transferable[, reason]])`: `false` without a Store.
    fn player_add_tibia_coins(
        &mut self,
        creature_id: u64,
        amount: u64,
        transferable: bool,
        why: String,
    ) -> ScriptResult<bool> {
        let _ = (creature_id, amount, transferable, why);
        Ok(false)
    }

    /// `player:addMount(mount)` / `removeMount(mount)`: `false` when there is no such mount.
    fn player_set_mount(
        &mut self,
        creature_id: u64,
        mount_id: u8,
        owned: bool,
    ) -> ScriptResult<Option<bool>>;

    /// `player:removeOutfit(lookType)`.
    fn player_remove_outfit(
        &mut self,
        creature_id: u64,
        look_type: u16,
    ) -> ScriptResult<Option<bool>>;

    /// `player:removeOutfitAddon(lookType, addon)`.
    fn player_remove_outfit_addon(
        &mut self,
        creature_id: u64,
        look_type: u16,
        addons: u8,
    ) -> ScriptResult<Option<bool>>;

    /// `player:setPremiumEndsAt(timestamp)` — `Player::setPremiumTime` + DB.
    fn player_set_premium_ends_at(&mut self, creature_id: u64, ends_at: u32) -> ScriptResult<()>;

    /// `player:setStorageValue(key, value)` — `Player::addStorageValue` (`player.cpp`).
    /// `value == -1` erases the key.
    fn player_set_storage_value(
        &mut self,
        creature_id: u64,
        key: u32,
        value: i32,
    ) -> ScriptResult<()>;

    /// `player:setTown(town)` — `Player::setTown` (`player.h`). In-memory
    /// `town_id` only; no teleport. TFS `luaPlayerSetTown`.
    fn player_set_town(&mut self, creature_id: u64, town_id: u32) -> ScriptResult<()>;

    /// `setWorldLight(level, color)` — TFS `LuaScriptInterface::luaSetWorldLight`.
    /// C++ ref: `gameserver/src/luascript.cpp:3132-3145`.
    fn set_world_light(&mut self, level: u8, color: u8) -> ScriptResult<Option<bool>>;

    /// 772 `ClearField` before door close — shove stack mates off the door tile.
    /// `exclude_item_id` is the door (not moved); optional creature exclude for SeparationEvent.
    fn clear_field(
        &mut self,
        exclude_item_id: u64,
        exclude_creature_id: Option<u64>,
    ) -> ScriptResult<()>;

    /// `player:addSkillTries(skill, tries)` — `luascript.cpp` `luaPlayerAddSkillTries`
    /// → `Player::addSkillAdvance`. Does **not** apply `rateSkill` (the data-pack
    /// wrapper sets `APPLY_SKILL_MULTIPLIER = false`).
    fn player_add_skill_tries(
        &mut self,
        creature_id: u64,
        skill: i32,
        tries: u64,
    ) -> ScriptResult<Option<bool>>;

    /// `tile:addItem(itemId[, count[, flags]])` — `luascript.cpp` `luaTileAddItem`.
    fn tile_add_item(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
        count: u16,
        flags: u32,
    ) -> ScriptResult<Option<u64>>;

    /// `Game.createItem(itemId[, count[, position]])` — `luascript.cpp` `luaGameCreateItem`.
    /// `position = None` leaves the item detached (virtual cylinder).
    fn game_create_item(
        &mut self,
        item_type: u16,
        count: u16,
        position: Option<(u16, u16, u8)>,
    ) -> ScriptResult<Option<u64>>;

    /// `doTargetCombat` / `doTargetCombatHealth` — `luascript.cpp` `luaDoTargetCombat`.
    /// Single-target only; `attacker_id = None` is environment damage (`cid == 0`).
    fn target_combat_health(
        &mut self,
        attacker_id: Option<u64>,
        target_id: u64,
        combat_type: i32,
        damage_min: i32,
        damage_max: i32,
        effect: i32,
    ) -> ScriptResult<Option<bool>>;

    /// `creature:say(text[, type[, ghost[, target[, position]]]])` — E5. Viewport broadcast only; does **not**
    /// parse spells (`player_say`). 772 `Talk` (`TALK_SAY=1`); TFS `luaCreatureSay`.
    fn player_say(
        &mut self,
        creature_id: u64,
        text: String,
        speak_type: u8,
        target: Option<u64>,
        at: Option<(u16, u16, u8)>,
    ) -> ScriptResult<()>;

    /// `player:showTextDialog(itemId, text)` — E6. `0x96` text window.
    /// TFS `luaPlayerShowTextDialog`; 772 `SendEditText` (`sending.cc:1088`).
    fn player_show_text_dialog(
        &mut self,
        creature_id: u64,
        item_type: u16,
        text: String,
    ) -> ScriptResult<()>;

    /// `player:addItemEx` / `container:addItemEx` / `tile:addItemEx`.
    /// TFS `luaPlayerAddItemEx` / `luaContainerAddItemEx` / `luaTileAddItemEx`.
    /// Detached item only (`parent == None` = VirtualCylinder). Result is `RETURNVALUE_*`.
    fn add_item_ex(
        &mut self,
        item_id: u64,
        dest: LuaMoveDestination,
        can_drop_on_map: bool,
        index: i32,
        flags: u32,
    ) -> ScriptResult<Option<i32>>;

    /// `Game.createTile(position[, isDynamic])` / `Game.createTile(x, y, z[, isDynamic])`.
    /// TFS `luaGameCreateTile` — get-or-create tile. `is_dynamic` is accepted (TFS
    /// DynamicTile vs StaticTile) but unused: we only have `Tile::Normal` / `House`.
    fn game_create_tile(&mut self, x: u16, y: u16, z: u8, is_dynamic: bool) -> ScriptResult<()>;

    /// `player:registerEvent(name)` / `unregisterEvent(name)` — TFS `luaPlayerRegisterEvent`.
    fn player_register_creature_event(
        &mut self,
        creature_id: u64,
        name: String,
        register: bool,
    ) -> ScriptResult<Option<bool>>;

    /// `player:sendOutfitWindow()` — TFS `luaPlayerSendOutfitWindow`.
    fn player_send_outfit_window(&mut self, creature_id: u64) -> ScriptResult<()>;

    /// `player:sendTutorial(id)`: the 8.2 tutorial hint `0xDC`. `false` when the client
    /// has none.
    fn player_send_tutorial(&mut self, creature_id: u64, tutorial_id: u8) -> ScriptResult<bool> {
        let _ = (creature_id, tutorial_id);
        Err("player_send_tutorial: not supported by this host".into())
    }

    /// `modalWindow:sendToPlayer(player)`. `false` when the client has no such window.
    fn player_send_modal_window(
        &mut self,
        creature_id: u64,
        window: &crate::userdata::ModalWindow,
    ) -> ScriptResult<bool> {
        let _ = (creature_id, window);
        Err("player_send_modal_window: not supported by this host".into())
    }

    /// `player:sendExtendedOpcode(opcode, buffer)`. `false` when the client is no OTClient.
    fn player_send_extended_opcode(
        &mut self,
        creature_id: u64,
        opcode: u8,
        buffer: &str,
    ) -> ScriptResult<bool> {
        let _ = (creature_id, opcode, buffer);
        Err("player_send_extended_opcode: not supported by this host".into())
    }

    /// `player:addMapMark(pos, icon, text)`: the 8.2 automap mark `0xDD`. `false` when the
    /// client has none.
    fn player_add_map_mark(
        &mut self,
        creature_id: u64,
        pos: (u16, u16, u8),
        icon: u8,
        text: String,
    ) -> ScriptResult<bool> {
        let _ = (creature_id, pos, icon, text);
        Err("player_add_map_mark: not supported by this host".into())
    }

    /// `player:setOutfit(table)` — TFS `luaPlayerSetOutfit`.
    fn player_set_outfit(
        &mut self,
        creature_id: u64,
        look_type: i32,
        look_head: i32,
        look_body: i32,
        look_legs: i32,
        look_feet: i32,
        look_addons: i32,
    ) -> ScriptResult<()>;

    /// `player:setVocation(id)` — TFS `luaPlayerSetVocation`.
    fn player_set_vocation(
        &mut self,
        creature_id: u64,
        vocation_id: i32,
    ) -> ScriptResult<Option<bool>>;

    /// `creature:setDirection(dir)` — TFS `luaCreatureSetDirection`.
    fn player_set_direction(
        &mut self,
        creature_id: u64,
        direction: u8,
    ) -> ScriptResult<Option<bool>>;

    /// `saveServer()` / `Game.saveServer()` — TFS `luaSaveServer` → `Game::saveGameState`.
    fn save_server(&mut self) -> ScriptResult<()>;

    /// `player:setGhostMode(enabled)` — TFS `luaPlayerSetGhostMode`.
    fn player_set_ghost_mode(&mut self, creature_id: u64, enabled: bool) -> ScriptResult<()>;

    /// `creature:remove()` — TFS `luaCreatureRemove` (kick / despawn; not `item:remove`).
    fn creature_remove(&mut self, creature_id: u64) -> ScriptResult<()>;

    /// `house:setOwnerGuid(guid)` — TFS `luaHouseSetOwnerGuid`.
    fn house_set_owner(&mut self, house_id: u32, guid: u32) -> ScriptResult<()>;

    /// `house:setAccessList(listId, text)` — TFS `luaHouseSetAccessList`.
    fn house_set_access_list(
        &mut self,
        house_id: u32,
        list_id: u32,
        text: String,
    ) -> ScriptResult<()>;

    /// `house:kickPlayer(player, target)` — TFS `luaHouseKickPlayer`.
    fn house_kick_player(
        &mut self,
        house_id: u32,
        kicker_id: u64,
        target_id: u64,
    ) -> ScriptResult<Option<bool>>;

    /// `house:save()` — TFS `luaHouseSave` (marks house info dirty for persist).
    fn house_save(&mut self, house_id: u32) -> ScriptResult<()>;

    /// `house:startTrade` — TFS `luaHouseStartTrade` after pack checks.
    fn house_start_trade(
        &mut self,
        house_id: u32,
        player_id: u64,
        partner_id: u64,
    ) -> ScriptResult<Option<i32>>;

    /// `player:setEditHouse(house, listId)` — TFS `luaPlayerSetEditHouse`.
    fn player_set_edit_house(
        &mut self,
        creature_id: u64,
        house_id: u32,
        list_id: u32,
    ) -> ScriptResult<Option<bool>>;

    /// `player:sendHouseWindow(house, listId)` — TFS `luaPlayerSendHouseWindow`.
    fn player_send_house_window(
        &mut self,
        creature_id: u64,
        house_id: u32,
        list_id: u32,
    ) -> ScriptResult<Option<bool>>;

    /// `openShopWindow(cid, items, buyFn, sellFn)` — `npc.cpp` `luaOpenShopWindow`.
    fn open_shop_window(
        &mut self,
        player_id: u64,
        npc_id: u64,
        items: Vec<ShopItemSpec>,
    ) -> ScriptResult<()>;

    /// `closeShopWindow(cid)` — `npc.cpp` `luaCloseShopWindow`.
    fn close_shop_window(
        &mut self,
        player_id: u64,
        npc_id: Option<u64>,
        send_wire: bool,
    ) -> ScriptResult<()>;

    /// Native pack helpers (`onUseQuest` / `destroyItem` / `onUse*` / `checkScarabTile`).
    fn tool_use(&mut self, request: ToolUseRequest) -> ScriptResult<Option<bool>>;

    /// Native `Player:conjureItem`.
    fn conjure_item(&mut self, request: ConjureRequest) -> ScriptResult<Option<bool>>;

    /// One `random(min, max)` draw on the world's random stream, so Lua `math.random`
    /// rolls share the single glibc `rand()` stream 7.72 uses for every roll
    /// (`moveuse.cc:349` `Random`). `None` means the host has no such stream.
    fn world_random(&mut self, min: i32, max: i32) -> Option<i32> {
        let _ = (min, max);
        None
    }

    /// `Game.damage(attacker, victim, damageType, damage)`: 7.72 moveuse `Damage`
    /// (`moveuse.cc` DAMAGE → `TCreature::Damage`) with a 7.72 `DAMAGE_*` type.
    fn moveuse_damage(
        &mut self,
        attacker: Option<u64>,
        victim: u64,
        damage_type: i32,
        damage: i32,
    ) -> ScriptResult<bool> {
        let _ = (attacker, victim, damage_type, damage);
        Err("moveuse_damage: not supported by this host".into())
    }

    /// `Game.sendTextEffect(position, text[, radius])`: an anonymous line spoken at a
    /// position, as 7.72 `Text` / `TextEffect` in `moveuse.dat` (`moveuse.cc:922-944`).
    fn game_text_effect(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        text: &str,
        radius: i32,
    ) -> ScriptResult<()> {
        let _ = (x, y, z, text, radius);
        Err("game_text_effect: not supported by this host".into())
    }

    /// `Game.removeItemInPosition` — `data/lib/core/game.lua`.
    fn game_map_remove_item(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
    ) -> ScriptResult<Option<bool>>;

    /// `Game.transformItemInPosition` — `data/lib/core/game.lua`.
    fn game_map_transform_item(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        from_type: u16,
        to_type: u16,
    ) -> ScriptResult<Option<bool>>;

    /// `Game.removeItemsInPosition` — `data/lib/core/game.lua`.
    fn game_map_remove_movable_items(&mut self, x: u16, y: u16, z: u8) -> ScriptResult<()>;

    /// `Game.setMapItemActionId` — `data/lib/core/game.lua`.
    fn game_map_set_item_action_id(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
        action_id: u16,
    ) -> ScriptResult<Option<bool>>;

    /// `Game.setStorageValue` — ephemeral quest globals.
    fn game_set_global_storage(&mut self, key: u32, value: i32) -> ScriptResult<()>;

    /// `Tile.relocateTo` — `data/lib/core/tile.lua`.
    fn tile_relocate_to(
        &mut self,
        from_x: u16,
        from_y: u16,
        from_z: u8,
        to_x: u16,
        to_y: u16,
        to_z: u8,
    ) -> ScriptResult<Option<bool>>;

    /// `refreshMap()` — TFS `luaRefreshMap` / `Map::refreshMap`.
    fn refresh_map(&mut self) -> ScriptResult<Option<i32>>;

    /// `player:addExperience(exp[, sendText])` / `removeExperience` — TFS
    /// `luaPlayerAddExperience`; level changes as on a kill. `Ok(false)` when
    /// the creature is not a player.
    fn player_change_experience(
        &mut self,
        creature_id: u64,
        amount: u64,
        remove: bool,
        send_text: bool,
    ) -> ScriptResult<bool> {
        let _ = (creature_id, amount, remove, send_text);
        Err("player_change_experience: not supported by this host".into())
    }

    /// `player:gmTeleport` / `gmTeleportToPlayer` / `gmLevitate`: the 7.72 gamemaster
    /// spells `al ani para`, `al ani sio para` and `al ani hur para` (`magic.cc`).
    /// `spell` 0, 1, 2; `mark` is the map mark `param` names, when the script has one.
    fn player_gm_spell(
        &mut self,
        creature_id: u64,
        spell: u8,
        param: &str,
        mark: Option<(u16, u16, u8)>,
    ) -> ScriptResult<bool> {
        let _ = (creature_id, spell, param, mark);
        Err("player_gm_spell: not supported by this host".into())
    }

    /// `player:addSkillLevel(skill, levels)` / `addMagicLevel(levels)` — raise
    /// or lower a skill by whole levels on the server's own skill curve.
    fn player_add_skill_levels(
        &mut self,
        creature_id: u64,
        skill: i32,
        levels: i32,
    ) -> ScriptResult<bool> {
        let _ = (creature_id, skill, levels);
        Err("player_add_skill_levels: not supported by this host".into())
    }

    /// `creature:setHealth(health)`. A player keeps at least 1; a monster or NPC dies at 0.
    fn creature_set_health(&mut self, creature_id: u64, health: i32) -> ScriptResult<bool> {
        let _ = (creature_id, health);
        Err("creature_set_health: not supported by this host".into())
    }

    /// `creature:setMaxHealth(maxHealth)`, at least 1. Health above it is cut down.
    fn creature_set_max_health(&mut self, creature_id: u64, max_health: i32) -> ScriptResult<bool> {
        let _ = (creature_id, max_health);
        Err("creature_set_max_health: not supported by this host".into())
    }

    /// `creature:changeSpeed(delta)`, kept until changed back or until the player logs out.
    fn creature_change_speed(&mut self, creature_id: u64, delta: i32) -> ScriptResult<bool> {
        let _ = (creature_id, delta);
        Err("creature_change_speed: not supported by this host".into())
    }

    /// `creature:setTarget(creature or nil)`.
    fn creature_set_target(&mut self, creature_id: u64, target: Option<u64>) -> ScriptResult<bool> {
        let _ = (creature_id, target);
        Err("creature_set_target: not supported by this host".into())
    }

    /// `creature:setDropLoot(bool)`, monsters only.
    fn creature_set_drop_loot(&mut self, creature_id: u64, drop_loot: bool) -> ScriptResult<bool> {
        let _ = (creature_id, drop_loot);
        Err("creature_set_drop_loot: not supported by this host".into())
    }

    /// `player:setMaxMana(maxMana)`. Mana above it is cut down.
    fn player_set_max_mana(&mut self, creature_id: u64, max_mana: i32) -> ScriptResult<bool> {
        let _ = (creature_id, max_mana);
        Err("player_set_max_mana: not supported by this host".into())
    }

    /// `player:setCapacity(capacity)`, in hundredths of an ounce like `getCapacity`.
    fn player_set_capacity(&mut self, creature_id: u64, capacity: i32) -> ScriptResult<bool> {
        let _ = (creature_id, capacity);
        Err("player_set_capacity: not supported by this host".into())
    }

    /// `player:addMoney(amount)`, in coins.
    fn player_add_money(&mut self, creature_id: u64, amount: i32) -> ScriptResult<bool> {
        let _ = (creature_id, amount);
        Err("player_add_money: not supported by this host".into())
    }

    /// `player:save()`: queued, written by the database thread.
    fn player_save(&mut self, creature_id: u64) -> ScriptResult<bool> {
        let _ = creature_id;
        Err("player_save: not supported by this host".into())
    }

    /// `player:learnSpell(name)`. `false` for a spell the server does not have.
    fn player_learn_spell(&mut self, creature_id: u64, name: &str) -> ScriptResult<bool> {
        let _ = (creature_id, name);
        Err("player_learn_spell: not supported by this host".into())
    }

    /// `player:forgetSpell(name)`. `false` when the player did not know it.
    fn player_forget_spell(&mut self, creature_id: u64, name: &str) -> ScriptResult<bool> {
        let _ = (creature_id, name);
        Err("player_forget_spell: not supported by this host".into())
    }

    /// `player:addBlessing(index)` / `removeBlessing(index)`. `false` when nothing changed.
    fn player_set_blessing(
        &mut self,
        creature_id: u64,
        index: i32,
        on: bool,
    ) -> ScriptResult<bool> {
        let _ = (creature_id, index, on);
        Err("player_set_blessing: not supported by this host".into())
    }

    /// `player:openChannel(id)`: is the player in the channel afterwards.
    fn player_open_channel(&mut self, creature_id: u64, channel_id: u16) -> ScriptResult<bool> {
        let _ = (creature_id, channel_id);
        Err("player_open_channel: not supported by this host".into())
    }

    /// `player:setAccountType(type)` — TFS `luaPlayerSetAccountType`; also
    /// written to `accounts.type`.
    fn player_set_account_type(
        &mut self,
        creature_id: u64,
        account_type: u8,
    ) -> ScriptResult<bool> {
        let _ = (creature_id, account_type);
        Err("player_set_account_type: not supported by this host".into())
    }

    /// `player:sendPrivateMessage(speaker, text[, type])` — TFS
    /// `luaPlayerSendPrivateMessage` → `Player::sendPrivateMessage`.
    fn player_send_private_message(
        &mut self,
        creature_id: u64,
        speaker: Option<u64>,
        text: String,
        talk_type: u8,
    ) -> ScriptResult<bool> {
        let _ = (creature_id, speaker, text, talk_type);
        Err("player_send_private_message: not supported by this host".into())
    }

    /// `Position:sendDistanceEffect(toPos, effect)` — TFS
    /// `luaPositionSendDistanceEffect` → `Game::addDistanceEffect`.
    fn position_send_distance_effect(
        &mut self,
        from: (u16, u16, u8),
        to: (u16, u16, u8),
        effect: u8,
    ) -> ScriptResult<()> {
        let _ = (from, to, effect);
        Err("position_send_distance_effect: not supported by this host".into())
    }
}
