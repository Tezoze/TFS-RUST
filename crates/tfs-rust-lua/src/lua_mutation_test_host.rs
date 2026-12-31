//! Test stand-in for the game world: `()` implements [`ScriptHost`] by turning each call
//! into a [`LuaMutation`] record and handing it to the applier the test registered.

use std::any::Any;
use std::cell::Cell;
use std::sync::OnceLock;

use super::*;
use crate::script_error::ScriptResult;

/// Game-state mutation requested from Lua userdata methods.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LuaMutation {
    PlayerAddItem {
        creature_id: u64,
        item_type: u16,
        count: u16,
    },
    PlayerAddItemFull {
        creature_id: u64,
        item_type: u16,
        count: u32,
        sub_type: i32,
        can_drop_on_map: bool,
        slot: u8,
    },
    PlayerRemoveItem {
        creature_id: u64,
        item_type: u16,
        count: u32,
        sub_type: i32,
        ignore_equipped: bool,
    },
    PlayerGetDepotChest {
        creature_id: u64,
        depot_id: u32,
        auto_create: bool,
    },
    PlayerGetDepotLocker {
        creature_id: u64,
        depot_id: u32,
    },
    PlayerGetInbox {
        creature_id: u64,
    },
    ItemMoveTo {
        item_id: u64,
        dest: LuaMoveDestination,
        flags: u32,
    },
    ItemRemove {
        item_id: u64,
        count: i32,
    },
    ContainerAddItem {
        container_id: u64,
        item_type: u16,
        count: u32,
        index: i32,
        flags: u32,
    },
    ItemSetActionId {
        item_id: u64,
        action_id: u16,
    },
    ItemSetUniqueId {
        item_id: u64,
        unique_id: u16,
    },
    ItemSetStoreItem {
        item_id: u64,
        store: bool,
    },
    /// `item:setAttribute("keynumber", n)` — Remere custom attrs.
    ItemSetCustomAttribute {
        item_id: u64,
        key: String,
        /// Integer payload (doors/keys); extend later for string/float if needed.
        value: i64,
    },
    /// 772 `SKILL_FED` refill — `player:feed(amount)` adds to `food_remaining`
    /// (`moveuse.cc:1846` `SetTimer(SKILL_FED, CurFoodTime + ObjFoodTime, ...)`).
    PlayerFeed {
        creature_id: u64,
        amount: u32,
    },
    /// `player:sendCancelMessage(text)` — `protocolgame.cpp` `sendTextMessage(
    /// MESSAGE_STATUS_SMALL, text)`. LUA-3; outbound-only, immediate apply.
    /// `text` is the already-resolved player-visible message string (the binding
    /// maps integer RETURNVALUE codes to descriptions before constructing this).
    PlayerSendCancelMessage {
        creature_id: u64,
        text: String,
    },
    /// `player:addCondition(condition)` — `luascript.cpp:2117`
    /// `Creature::addCondition`. LUA-4 / PC-3a Phase 3: full builder fields via
    /// [`ConditionApplySpec`].
    PlayerAddCondition {
        creature_id: u64,
        spec: ConditionApplySpec,
    },
    /// `player:removeCondition(type, id, subId)` — `luascript.cpp:2118`
    /// `Creature::removeCondition`. LUA-4; immediate apply.
    PlayerRemoveCondition {
        creature_id: u64,
        ctype: i32,
        cond_id: i32,
        sub_id: u32,
    },
    /// `player:setInFight(bool)` — TFS `Player::onAttackedCreature` / PZ-lock
    /// fight flag. PC-3a Phase 3: `poison_storm.lua` sets in-fight when a
    /// player is hit by the AoE poison.
    PlayerSetInFight {
        creature_id: u64,
        in_fight: bool,
    },
    /// `sendChannelMessage(channelId, type, message)` — `chat.cpp` channel
    /// broadcast (server-originated, anonymous speaker). LUA-4 §1.7.
    SendChannelMessage {
        channel_id: u16,
        speak_type: u8,
        text: String,
    },
    /// `Position:sendMagicEffect(effect)` — `game.cpp:4816` `addMagicEffect`.
    /// CH-6 talkaction `/i` green-sparkle at player position. Broadcasts the
    /// effect to all spectators at `(x, y, z)`.
    PositionSendMagicEffect {
        x: u16,
        y: u16,
        z: u8,
        effect: u8,
    },
    /// `item:decay()` — TFS `luaItemDecay` → `Game::startDecay`.
    ItemDecay {
        item_id: u64,
    },
    /// `item:setDecay(seconds, decayToId)` — instance duration + target, then `startDecay`.
    ItemSetDecay {
        item_id: u64,
        seconds: u32,
        decay_to: u16,
    },
    /// `player:addMana(manaChange)` — `luascript.cpp` `luaPlayerAddMana`.
    /// PC-3a Phase 5: `conjureItem` dual-hand second-conjure mana deduction.
    /// Clamps to `[0, max_mana]`; no combat animation path.
    PlayerAddMana {
        creature_id: u64,
        mana_change: i32,
    },
    /// `creature:addHealth(healthChange)` — TFS `luaCreatureAddHealth`.
    /// E4: HP clamp like `addMana` (not `combatChangeHealth`). 772 `Heal`
    /// in `DrinkPotion` (`magic.cc:2086`, `crskill.cc:58` `TSkill::Change`).
    PlayerAddHealth {
        creature_id: u64,
        health_change: i32,
    },
    /// `player:addManaSpent(amount)` — `luascript.cpp` `luaPlayerAddManaSpent`.
    /// PC-3a Phase 5: advances magic level via `Player::magic_increase`.
    PlayerAddManaSpent {
        creature_id: u64,
        amount: u64,
    },
    /// `player:drinkManaFluid` / `drinkLifeFluid` — `DrinkPotion` (`magic.cc:4327`).
    /// The amount is rolled on the game-thread glibc stream. Life does not clear paralyze.
    PlayerDrinkFluid {
        creature_id: u64,
        life: bool,
    },
    /// `player:conjureFood()` — `CreateFood` (`magic.cc`): count and kinds are rolled on
    /// the game-thread glibc stream.
    PlayerConjureFood {
        creature_id: u64,
    },
    /// `item:transform(itemId[, count/subType])` — `luascript.cpp`
    /// `luaItemTransform` → `Game::transformItem`. PC-3a Phase 5: in-place
    /// type/subtype change + cylinder notify (inventory/container).
    ItemTransform {
        item_id: u64,
        new_type: u16,
        sub_type: i32,
    },
    /// `combat:execute(creature, variant)` — PC-3a. The Lua side resolves area
    /// offsets + formula min/max, then the core applier iterates tiles, checks
    /// `throw_possible`, and applies damage via `combat_execute_with_stimulus`.
    /// C++ reference: `luascript.cpp:13198` `luaCombatExecute` → `Combat::doCombat`.
    CombatExecute {
        request: CombatExecuteRequest,
    },
    /// `doChallengeCreature(creature, target)` — PC-3a Phase 6.
    /// C++ `luaDoChallengeCreature` → `Monster::challengeCreature` (`monster.cpp:2070`).
    ChallengeCreature {
        challenger_id: u64,
        target_id: u64,
    },
    /// `Game.createMonster(name, pos[, extended[, force]])` — PC-3a Gap 5.
    /// C++ `luascript.cpp` `luaGameCreateMonster`. Result creature id via
    /// [`set_mutation_item_result`] (None → Lua nil).
    CreateMonster {
        name: String,
        x: u16,
        y: u16,
        z: u8,
        extended: bool,
        force: bool,
    },
    /// `Game.summonCreature(master, name)` — `SearchSummonField` placement.
    SummonCreature {
        master_id: u64,
        name: String,
    },
    /// `Game.tryBreakIllusionItem(creature)` — `CancelInvisibility` item roll.
    TryBreakIllusionItem {
        creature_id: u64,
    },
    /// `Game.startRaid(name)` — TFS `luaGameStartRaid`.
    StartRaid {
        name: String,
    },
    /// `Game.createNpc(name, pos[, force])` — TFS `luaGameCreateNpc`.
    CreateNpc {
        name: String,
        x: u16,
        y: u16,
        z: u8,
        force: bool,
    },
    /// `npc:setMasterPos(pos[, radius])` — TFS `luaNpcSetMasterPos`.
    NpcSetMasterPos {
        npc_id: u64,
        x: u16,
        y: u16,
        z: u8,
        radius: Option<u16>,
    },
    /// `Game.setGameState(state)` — TFS `luaGameSetGameState`.
    SetGameState {
        state: i32,
    },
    /// `Game.reload(type)` — TFS `luaGameReload` (slim).
    GameReload {
        reload_type: i32,
    },
    /// `player:setSex(sex)` — TFS `luaPlayerSetSex`.
    PlayerSetSex {
        creature_id: u64,
        sex: u8,
    },
    /// `party:setSharedExperience(enabled)` — TFS `luaPartySetSharedExperience`.
    PartySetSharedExperience {
        party_id: u32,
        enabled: bool,
    },
    /// `creature:addSummon(monster)` — set master + clear target/follow.
    AddSummon {
        master_id: u64,
        summon_id: u64,
    },
    /// `creature:removeSummon(monster)` — `creature.lua`.
    RemoveSummon {
        master_id: u64,
        summon_id: u64,
    },
    /// `creature:setMonsterOutfit(monster, time)` — `creature.lua`.
    SetMonsterOutfit {
        creature_id: u64,
        monster_name: String,
        ticks_ms: i32,
    },
    /// `creature:setItemOutfit(item, time)` — `creature.lua`.
    SetItemOutfit {
        creature_id: u64,
        item_type: u16,
        ticks_ms: i32,
    },
    /// `creature:addDamageCondition(...)` — `creature.lua`.
    AddDamageCondition {
        attacker_id: u64,
        target_id: u64,
        ctype: i32,
        list: i32,
        damage: i32,
        period: i32,
        rounds: i32,
    },
    /// `creature:move(tile, flags)` — `Game::internalMoveCreature` to tile.
    CreatureMoveToTile {
        creature_id: u64,
        x: u16,
        y: u16,
        z: u8,
        flags: u32,
    },
    /// `creature:teleportTo(pos[, pushMovement])` — `Game::internalTeleport`.
    CreatureTeleport {
        creature_id: u64,
        x: u16,
        y: u16,
        z: u8,
        push_movement: bool,
    },
    /// `creature:sendTextMessage(type, text)` — `Player::sendTextMessage`.
    PlayerSendTextMessage {
        creature_id: u64,
        msg_class: u8,
        text: String,
    },
    /// NPC-7: `npc:say(text)` — schedule NPC speech via ToDo / immediate say path.
    NpcSay {
        npc_id: u64,
        text: String,
    },
    /// NPC-7: `npc:setFocus(player|nil)`.
    NpcSetFocus {
        npc_id: u64,
        player_id: Option<u64>,
    },
    /// NPC-7: deposit gold into `PlayerEconomy.balance` (removes coins first).
    PlayerBankDeposit {
        creature_id: u64,
        amount: u64,
    },
    /// NPC-7: withdraw from bank into inventory money.
    PlayerBankWithdraw {
        creature_id: u64,
        amount: u64,
    },
    /// `player:removeMoney(amount)` — inventory coins only (`Player::removeMoney`).
    PlayerRemoveMoney {
        creature_id: u64,
        amount: u64,
    },
    /// `player:removeTotalMoney(amount)` — inventory then bank (`data/lib/core/player.lua`).
    PlayerRemoveTotalMoney {
        creature_id: u64,
        amount: u64,
    },
    /// `player:canCarryMoney(amount)` — weight + backpack slots (`data/lib/core/player.lua`).
    PlayerCanCarryMoney {
        creature_id: u64,
        amount: u64,
    },
    /// `player:setBankBalance(balance)` — TFS `luaPlayerSetBankBalance`.
    PlayerSetBankBalance {
        creature_id: u64,
        balance: u64,
    },
    /// `player:setStamina(minutes)` — `800src/luascript.cpp` `luaPlayerSetStamina`.
    PlayerSetStamina {
        creature_id: u64,
        minutes: u16,
    },
    /// `player:addOutfit` / `addOutfitAddon` — `800src/luascript.cpp`.
    PlayerAddOutfit {
        creature_id: u64,
        look_type: u16,
        addons: u8,
    },
    /// `player:addMount(mount)` / `removeMount(mount)`.
    PlayerSetMount {
        creature_id: u64,
        mount_id: u8,
        owned: bool,
    },
    /// `player:removeOutfit(lookType)`.
    PlayerRemoveOutfit {
        creature_id: u64,
        look_type: u16,
    },
    /// `player:removeOutfitAddon(lookType, addon)`.
    PlayerRemoveOutfitAddon {
        creature_id: u64,
        look_type: u16,
        addons: u8,
    },
    /// `player:setPremiumEndsAt(timestamp)` — `Player::setPremiumTime` + DB.
    PlayerSetPremiumEndsAt {
        creature_id: u64,
        ends_at: u32,
    },
    /// `player:setStorageValue(key, value)` — `Player::addStorageValue` (`player.cpp`).
    /// `value == -1` erases the key.
    PlayerSetStorageValue {
        creature_id: u64,
        key: u32,
        value: i32,
    },
    /// `player:setTown(town)` — `Player::setTown` (`player.h`). In-memory
    /// `town_id` only; no teleport. TFS `luaPlayerSetTown`.
    PlayerSetTown {
        creature_id: u64,
        town_id: u32,
    },
    /// `setWorldLight(level, color)` — TFS `LuaScriptInterface::luaSetWorldLight`.
    /// C++ ref: `gameserver/src/luascript.cpp:3132-3145`.
    SetWorldLight {
        level: u8,
        color: u8,
    },
    /// 772 `ClearField` before door close — shove stack mates off the door tile.
    /// `exclude_item_id` is the door (not moved); optional creature exclude for SeparationEvent.
    ClearField {
        exclude_item_id: u64,
        exclude_creature_id: Option<u64>,
    },
    /// `player:addSkillTries(skill, tries)` — `luascript.cpp` `luaPlayerAddSkillTries`
    /// → `Player::addSkillAdvance`. Does **not** apply `rateSkill` (the data-pack
    /// wrapper sets `APPLY_SKILL_MULTIPLIER = false`).
    PlayerAddSkillTries {
        creature_id: u64,
        skill: i32,
        tries: u64,
    },
    /// `tile:addItem(itemId[, count[, flags]])` — `luascript.cpp` `luaTileAddItem`.
    TileAddItem {
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
        count: u16,
        flags: u32,
    },
    /// `Game.createItem(itemId[, count[, position]])` — `luascript.cpp` `luaGameCreateItem`.
    /// `position = None` leaves the item detached (virtual cylinder).
    GameCreateItem {
        item_type: u16,
        count: u16,
        position: Option<(u16, u16, u8)>,
    },
    /// `doTargetCombat` / `doTargetCombatHealth` — `luascript.cpp` `luaDoTargetCombat`.
    /// Single-target only; `attacker_id = None` is environment damage (`cid == 0`).
    TargetCombatHealth {
        attacker_id: Option<u64>,
        target_id: u64,
        combat_type: i32,
        damage_min: i32,
        damage_max: i32,
        effect: i32,
    },
    /// `creature:say(text[, type])` — E5. Viewport broadcast only; does **not**
    /// parse spells (`player_say`). 772 `Talk` (`TALK_SAY=1`); TFS `luaCreatureSay`.
    PlayerSay {
        creature_id: u64,
        text: String,
        speak_type: u8,
        target: Option<u64>,
        at: Option<(u16, u16, u8)>,
    },
    /// `player:showTextDialog(itemId, text)` — E6. `0x96` text window.
    /// TFS `luaPlayerShowTextDialog`; 772 `SendEditText` (`sending.cc:1088`).
    PlayerShowTextDialog {
        creature_id: u64,
        item_type: u16,
        text: String,
    },
    /// `player:addItemEx` / `container:addItemEx` / `tile:addItemEx`.
    /// TFS `luaPlayerAddItemEx` / `luaContainerAddItemEx` / `luaTileAddItemEx`.
    /// Detached item only (`parent == None` = VirtualCylinder). Result is `RETURNVALUE_*`.
    AddItemEx {
        item_id: u64,
        dest: LuaMoveDestination,
        can_drop_on_map: bool,
        index: i32,
        flags: u32,
    },
    /// `Game.createTile(position[, isDynamic])` / `Game.createTile(x, y, z[, isDynamic])`.
    /// TFS `luaGameCreateTile` — get-or-create tile. `is_dynamic` is accepted (TFS
    /// DynamicTile vs StaticTile) but unused: we only have `Tile::Normal` / `House`.
    GameCreateTile {
        x: u16,
        y: u16,
        z: u8,
        is_dynamic: bool,
    },
    /// `player:registerEvent(name)` / `unregisterEvent(name)` — TFS `luaPlayerRegisterEvent`.
    PlayerRegisterCreatureEvent {
        creature_id: u64,
        name: String,
        register: bool,
    },
    /// `player:sendOutfitWindow()` — TFS `luaPlayerSendOutfitWindow`.
    PlayerSendOutfitWindow {
        creature_id: u64,
    },
    /// `player:setOutfit(table)` — TFS `luaPlayerSetOutfit`.
    PlayerSetOutfit {
        creature_id: u64,
        look_type: i32,
        look_head: i32,
        look_body: i32,
        look_legs: i32,
        look_feet: i32,
        look_addons: i32,
    },
    /// `player:setVocation(id)` — TFS `luaPlayerSetVocation`.
    PlayerSetVocation {
        creature_id: u64,
        vocation_id: i32,
    },
    /// `creature:setDirection(dir)` — TFS `luaCreatureSetDirection`.
    PlayerSetDirection {
        creature_id: u64,
        direction: u8,
    },
    /// `saveServer()` / `Game.saveServer()` — TFS `luaSaveServer` → `Game::saveGameState`.
    SaveServer,
    /// `player:setGhostMode(enabled)` — TFS `luaPlayerSetGhostMode`.
    PlayerSetGhostMode {
        creature_id: u64,
        enabled: bool,
    },
    /// `creature:remove()` — TFS `luaCreatureRemove` (kick / despawn; not `item:remove`).
    CreatureRemove {
        creature_id: u64,
    },
    /// `house:setOwnerGuid(guid)` — TFS `luaHouseSetOwnerGuid`.
    HouseSetOwner {
        house_id: u32,
        guid: u32,
    },
    /// `house:setAccessList(listId, text)` — TFS `luaHouseSetAccessList`.
    HouseSetAccessList {
        house_id: u32,
        list_id: u32,
        text: String,
    },
    /// `house:kickPlayer(player, target)` — TFS `luaHouseKickPlayer`.
    HouseKickPlayer {
        house_id: u32,
        kicker_id: u64,
        target_id: u64,
    },
    /// `house:save()` — TFS `luaHouseSave` (marks house info dirty for persist).
    HouseSave {
        house_id: u32,
    },
    /// `house:startTrade` — TFS `luaHouseStartTrade` after pack checks.
    HouseStartTrade {
        house_id: u32,
        player_id: u64,
        partner_id: u64,
    },
    /// `player:setEditHouse(house, listId)` — TFS `luaPlayerSetEditHouse`.
    PlayerSetEditHouse {
        creature_id: u64,
        house_id: u32,
        list_id: u32,
    },
    /// `player:sendHouseWindow(house, listId)` — TFS `luaPlayerSendHouseWindow`.
    PlayerSendHouseWindow {
        creature_id: u64,
        house_id: u32,
        list_id: u32,
    },
    /// `openShopWindow(cid, items, buyFn, sellFn)` — `npc.cpp` `luaOpenShopWindow`.
    OpenShopWindow {
        player_id: u64,
        npc_id: u64,
        items: Vec<ShopItemSpec>,
    },
    /// `closeShopWindow(cid)` — `npc.cpp` `luaCloseShopWindow`.
    CloseShopWindow {
        player_id: u64,
        npc_id: Option<u64>,
        send_wire: bool,
    },
    /// Native pack helpers (`onUseQuest` / `destroyItem` / `onUse*` / `checkScarabTile`).
    ToolUse {
        request: ToolUseRequest,
    },
    /// Native `Player:conjureItem`.
    ConjureItem {
        request: ConjureRequest,
    },
    /// `Game.removeItemInPosition` — `data/lib/core/game.lua`.
    GameMapRemoveItem {
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
    },
    /// `Game.transformItemInPosition` — `data/lib/core/game.lua`.
    GameMapTransformItem {
        x: u16,
        y: u16,
        z: u8,
        from_type: u16,
        to_type: u16,
    },
    /// `Game.removeItemsInPosition` — `data/lib/core/game.lua`.
    GameMapRemoveMovableItems {
        x: u16,
        y: u16,
        z: u8,
    },
    /// `Game.setMapItemActionId` — `data/lib/core/game.lua`.
    GameMapSetItemActionId {
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
        action_id: u16,
    },
    /// `Game.setStorageValue` — ephemeral quest globals.
    GameSetGlobalStorage {
        key: u32,
        value: i32,
    },
    /// `Tile.relocateTo` — `data/lib/core/tile.lua`.
    TileRelocateTo {
        from_x: u16,
        from_y: u16,
        from_z: u8,
        to_x: u16,
        to_y: u16,
        to_z: u8,
    },
    /// `refreshMap()` — TFS `luaRefreshMap` / `Map::refreshMap`.
    RefreshMap,
}

/// Applies one [`LuaMutation`] in a test (the world arrives as `&mut ()`).
pub type LuaMutationApplier = fn(&mut dyn Any, LuaMutation) -> ScriptResult<()>;

static MUTATION_APPLIER: OnceLock<LuaMutationApplier> = OnceLock::new();

thread_local! {
    static TEST_APPLIER: Cell<Option<LuaMutationApplier>> = const { Cell::new(None) };
    static MUTATION_BOOL_RESULT: Cell<Option<bool>> = const { Cell::new(None) };
    static MUTATION_ITEM_RESULT: Cell<Option<u64>> = const { Cell::new(None) };
    static MUTATION_I32_RESULT: Cell<Option<i32>> = const { Cell::new(None) };
}

/// Register the test applier for this thread (and the process, first caller wins).
pub fn register_lua_mutation_applier(applier: LuaMutationApplier) {
    TEST_APPLIER.with(|c| c.set(Some(applier)));
    let _ = MUTATION_APPLIER.set(applier);
}

fn apply_test_mutation(mutation: LuaMutation) -> ScriptResult<()> {
    let applier = TEST_APPLIER
        .with(|c| c.get())
        .or_else(|| MUTATION_APPLIER.get().copied())
        .ok_or_else(|| "Lua mutation applier not registered".to_string())?;
    applier(&mut (), mutation)
}

/// Result cells of the enclosing mutation scope, cleared for a nested scope and restored after.
pub(crate) struct SavedMutationResults(Option<bool>, Option<u64>, Option<i32>);

pub(crate) fn enter_mutation_results() -> SavedMutationResults {
    SavedMutationResults(
        MUTATION_BOOL_RESULT.replace(None),
        MUTATION_ITEM_RESULT.replace(None),
        MUTATION_I32_RESULT.replace(None),
    )
}

pub(crate) fn restore_mutation_results(saved: SavedMutationResults) {
    MUTATION_BOOL_RESULT.set(saved.0);
    MUTATION_ITEM_RESULT.set(saved.1);
    MUTATION_I32_RESULT.set(saved.2);
}

fn take_mutation_bool_result() -> Option<bool> {
    MUTATION_BOOL_RESULT.take()
}

fn take_mutation_item_result() -> Option<u64> {
    MUTATION_ITEM_RESULT.take()
}

fn take_mutation_i32_result() -> Option<i32> {
    MUTATION_I32_RESULT.take()
}

pub fn set_mutation_bool_result(v: bool) {
    MUTATION_BOOL_RESULT.set(Some(v));
}

pub fn set_mutation_item_result(v: u64) {
    MUTATION_ITEM_RESULT.set(Some(v));
}

pub fn set_mutation_i32_result(v: i32) {
    MUTATION_I32_RESULT.set(Some(v));
}

impl crate::script_host::ScriptHost for () {
    fn player_add_item(
        &mut self,
        creature_id: u64,
        item_type: u16,
        count: u16,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerAddItem {
            creature_id,
            item_type,
            count,
        })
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
        apply_test_mutation(LuaMutation::PlayerAddItemFull {
            creature_id,
            item_type,
            count,
            sub_type,
            can_drop_on_map,
            slot,
        })?;
        Ok(take_mutation_item_result())
    }
    fn player_remove_item(
        &mut self,
        creature_id: u64,
        item_type: u16,
        count: u32,
        sub_type: i32,
        ignore_equipped: bool,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerRemoveItem {
            creature_id,
            item_type,
            count,
            sub_type,
            ignore_equipped,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_get_depot_chest(
        &mut self,
        creature_id: u64,
        depot_id: u32,
        auto_create: bool,
    ) -> ScriptResult<Option<u64>> {
        apply_test_mutation(LuaMutation::PlayerGetDepotChest {
            creature_id,
            depot_id,
            auto_create,
        })?;
        Ok(take_mutation_item_result())
    }
    fn player_get_depot_locker(
        &mut self,
        creature_id: u64,
        depot_id: u32,
    ) -> ScriptResult<Option<u64>> {
        apply_test_mutation(LuaMutation::PlayerGetDepotLocker {
            creature_id,
            depot_id,
        })?;
        Ok(take_mutation_item_result())
    }
    fn player_get_inbox(&mut self, creature_id: u64) -> ScriptResult<Option<u64>> {
        apply_test_mutation(LuaMutation::PlayerGetInbox { creature_id })?;
        Ok(take_mutation_item_result())
    }
    fn item_move_to(
        &mut self,
        item_id: u64,
        dest: LuaMoveDestination,
        flags: u32,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::ItemMoveTo {
            item_id,
            dest,
            flags,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn item_remove(&mut self, item_id: u64, count: i32) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::ItemRemove { item_id, count })?;
        Ok(take_mutation_bool_result())
    }
    fn container_add_item(
        &mut self,
        container_id: u64,
        item_type: u16,
        count: u32,
        index: i32,
        flags: u32,
    ) -> ScriptResult<Option<u64>> {
        apply_test_mutation(LuaMutation::ContainerAddItem {
            container_id,
            item_type,
            count,
            index,
            flags,
        })?;
        Ok(take_mutation_item_result())
    }
    fn item_set_action_id(&mut self, item_id: u64, action_id: u16) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::ItemSetActionId { item_id, action_id })
    }
    fn item_set_unique_id(&mut self, item_id: u64, unique_id: u16) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::ItemSetUniqueId { item_id, unique_id })
    }
    fn item_set_store_item(&mut self, item_id: u64, store: bool) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::ItemSetStoreItem { item_id, store })
    }
    fn item_set_custom_attribute(
        &mut self,
        item_id: u64,
        key: String,
        value: i64,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::ItemSetCustomAttribute {
            item_id,
            key,
            value,
        })
    }
    fn player_feed(&mut self, creature_id: u64, amount: u32) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerFeed {
            creature_id,
            amount,
        })
    }
    fn player_send_cancel_message(&mut self, creature_id: u64, text: String) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerSendCancelMessage { creature_id, text })
    }
    fn player_add_condition(
        &mut self,
        creature_id: u64,
        spec: ConditionApplySpec,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerAddCondition { creature_id, spec })
    }
    fn player_remove_condition(
        &mut self,
        creature_id: u64,
        ctype: i32,
        cond_id: i32,
        sub_id: u32,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerRemoveCondition {
            creature_id,
            ctype,
            cond_id,
            sub_id,
        })
    }
    fn player_set_in_fight(&mut self, creature_id: u64, in_fight: bool) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerSetInFight {
            creature_id,
            in_fight,
        })
    }
    fn send_channel_message(
        &mut self,
        channel_id: u16,
        speak_type: u8,
        text: String,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::SendChannelMessage {
            channel_id,
            speak_type,
            text,
        })
    }
    fn position_send_magic_effect(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        effect: u8,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PositionSendMagicEffect { x, y, z, effect })
    }
    fn item_decay(&mut self, item_id: u64) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::ItemDecay { item_id })
    }
    fn item_set_decay(
        &mut self,
        item_id: u64,
        seconds: u32,
        decay_to: u16,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::ItemSetDecay {
            item_id,
            seconds,
            decay_to,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_add_mana(&mut self, creature_id: u64, mana_change: i32) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerAddMana {
            creature_id,
            mana_change,
        })
    }
    fn player_add_health(&mut self, creature_id: u64, health_change: i32) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerAddHealth {
            creature_id,
            health_change,
        })
    }
    fn player_add_mana_spent(&mut self, creature_id: u64, amount: u64) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerAddManaSpent {
            creature_id,
            amount,
        })
    }
    fn player_drink_fluid(&mut self, creature_id: u64, life: bool) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerDrinkFluid { creature_id, life })
    }
    fn player_conjure_food(&mut self, creature_id: u64) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerConjureFood { creature_id })
    }
    fn item_transform(
        &mut self,
        item_id: u64,
        new_type: u16,
        sub_type: i32,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::ItemTransform {
            item_id,
            new_type,
            sub_type,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn combat_execute(&mut self, request: CombatExecuteRequest) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::CombatExecute { request })
    }
    fn challenge_creature(
        &mut self,
        challenger_id: u64,
        target_id: u64,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::ChallengeCreature {
            challenger_id,
            target_id,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn create_monster(
        &mut self,
        name: String,
        x: u16,
        y: u16,
        z: u8,
        extended: bool,
        force: bool,
        _effect: u8,
    ) -> ScriptResult<Option<u64>> {
        apply_test_mutation(LuaMutation::CreateMonster {
            name,
            x,
            y,
            z,
            extended,
            force,
        })?;
        Ok(take_mutation_item_result())
    }
    fn summon_creature(&mut self, master_id: u64, name: String) -> ScriptResult<Option<u64>> {
        apply_test_mutation(LuaMutation::SummonCreature { master_id, name })?;
        Ok(take_mutation_item_result())
    }
    fn try_break_illusion_item(&mut self, creature_id: u64) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::TryBreakIllusionItem { creature_id })?;
        Ok(take_mutation_bool_result())
    }
    fn start_raid(&mut self, name: String) -> ScriptResult<Option<i32>> {
        apply_test_mutation(LuaMutation::StartRaid { name })?;
        Ok(take_mutation_i32_result())
    }
    fn create_npc(
        &mut self,
        name: String,
        x: u16,
        y: u16,
        z: u8,
        force: bool,
    ) -> ScriptResult<Option<u64>> {
        apply_test_mutation(LuaMutation::CreateNpc {
            name,
            x,
            y,
            z,
            force,
        })?;
        Ok(take_mutation_item_result())
    }
    fn npc_set_master_pos(
        &mut self,
        npc_id: u64,
        x: u16,
        y: u16,
        z: u8,
        radius: Option<u16>,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::NpcSetMasterPos {
            npc_id,
            x,
            y,
            z,
            radius,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn set_game_state(&mut self, state: i32) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::SetGameState { state })
    }
    fn game_reload(&mut self, reload_type: i32) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::GameReload { reload_type })
    }
    fn player_set_sex(&mut self, creature_id: u64, sex: u8) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerSetSex { creature_id, sex })?;
        Ok(take_mutation_bool_result())
    }
    fn party_set_shared_experience(
        &mut self,
        party_id: u32,
        enabled: bool,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PartySetSharedExperience { party_id, enabled })?;
        Ok(take_mutation_bool_result())
    }
    fn add_summon(&mut self, master_id: u64, summon_id: u64) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::AddSummon {
            master_id,
            summon_id,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn remove_summon(&mut self, master_id: u64, summon_id: u64) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::RemoveSummon {
            master_id,
            summon_id,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn set_monster_outfit(
        &mut self,
        creature_id: u64,
        monster_name: String,
        ticks_ms: i32,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::SetMonsterOutfit {
            creature_id,
            monster_name,
            ticks_ms,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn set_item_outfit(
        &mut self,
        creature_id: u64,
        item_type: u16,
        ticks_ms: i32,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::SetItemOutfit {
            creature_id,
            item_type,
            ticks_ms,
        })?;
        Ok(take_mutation_bool_result())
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
        apply_test_mutation(LuaMutation::AddDamageCondition {
            attacker_id,
            target_id,
            ctype,
            list,
            damage,
            period,
            rounds,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn creature_move_to_tile(
        &mut self,
        creature_id: u64,
        x: u16,
        y: u16,
        z: u8,
        flags: u32,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::CreatureMoveToTile {
            creature_id,
            x,
            y,
            z,
            flags,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn creature_teleport(
        &mut self,
        creature_id: u64,
        x: u16,
        y: u16,
        z: u8,
        push_movement: bool,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::CreatureTeleport {
            creature_id,
            x,
            y,
            z,
            push_movement,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_send_text_message(
        &mut self,
        creature_id: u64,
        msg_class: u8,
        text: String,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerSendTextMessage {
            creature_id,
            msg_class,
            text,
        })
    }
    fn npc_say(&mut self, npc_id: u64, text: String) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::NpcSay { npc_id, text })
    }
    fn npc_set_focus(&mut self, npc_id: u64, player_id: Option<u64>) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::NpcSetFocus { npc_id, player_id })
    }
    fn player_bank_deposit(&mut self, creature_id: u64, amount: u64) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerBankDeposit {
            creature_id,
            amount,
        })
    }
    fn player_bank_withdraw(&mut self, creature_id: u64, amount: u64) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerBankWithdraw {
            creature_id,
            amount,
        })
    }
    fn player_remove_money(&mut self, creature_id: u64, amount: u64) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerRemoveMoney {
            creature_id,
            amount,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_remove_total_money(
        &mut self,
        creature_id: u64,
        amount: u64,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerRemoveTotalMoney {
            creature_id,
            amount,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_can_carry_money(
        &mut self,
        creature_id: u64,
        amount: u64,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerCanCarryMoney {
            creature_id,
            amount,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_set_bank_balance(&mut self, creature_id: u64, balance: u64) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerSetBankBalance {
            creature_id,
            balance,
        })
    }
    fn player_set_stamina(&mut self, creature_id: u64, minutes: u16) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerSetStamina {
            creature_id,
            minutes,
        })
    }
    fn player_add_outfit(
        &mut self,
        creature_id: u64,
        look_type: u16,
        addons: u8,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerAddOutfit {
            creature_id,
            look_type,
            addons,
        })
    }
    fn player_set_mount(
        &mut self,
        creature_id: u64,
        mount_id: u8,
        owned: bool,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerSetMount {
            creature_id,
            mount_id,
            owned,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_remove_outfit(
        &mut self,
        creature_id: u64,
        look_type: u16,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerRemoveOutfit {
            creature_id,
            look_type,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_remove_outfit_addon(
        &mut self,
        creature_id: u64,
        look_type: u16,
        addons: u8,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerRemoveOutfitAddon {
            creature_id,
            look_type,
            addons,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_set_premium_ends_at(&mut self, creature_id: u64, ends_at: u32) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerSetPremiumEndsAt {
            creature_id,
            ends_at,
        })
    }
    fn player_set_storage_value(
        &mut self,
        creature_id: u64,
        key: u32,
        value: i32,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerSetStorageValue {
            creature_id,
            key,
            value,
        })
    }
    fn player_set_town(&mut self, creature_id: u64, town_id: u32) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerSetTown {
            creature_id,
            town_id,
        })
    }
    fn set_world_light(&mut self, level: u8, color: u8) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::SetWorldLight { level, color })?;
        Ok(take_mutation_bool_result())
    }
    fn clear_field(
        &mut self,
        exclude_item_id: u64,
        exclude_creature_id: Option<u64>,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::ClearField {
            exclude_item_id,
            exclude_creature_id,
        })
    }
    fn player_add_skill_tries(
        &mut self,
        creature_id: u64,
        skill: i32,
        tries: u64,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerAddSkillTries {
            creature_id,
            skill,
            tries,
        })?;
        Ok(take_mutation_bool_result())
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
        apply_test_mutation(LuaMutation::TileAddItem {
            x,
            y,
            z,
            item_type,
            count,
            flags,
        })?;
        Ok(take_mutation_item_result())
    }
    fn game_create_item(
        &mut self,
        item_type: u16,
        count: u16,
        position: Option<(u16, u16, u8)>,
    ) -> ScriptResult<Option<u64>> {
        apply_test_mutation(LuaMutation::GameCreateItem {
            item_type,
            count,
            position,
        })?;
        Ok(take_mutation_item_result())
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
        apply_test_mutation(LuaMutation::TargetCombatHealth {
            attacker_id,
            target_id,
            combat_type,
            damage_min,
            damage_max,
            effect,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_say(
        &mut self,
        creature_id: u64,
        text: String,
        speak_type: u8,
        target: Option<u64>,
        at: Option<(u16, u16, u8)>,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerSay {
            creature_id,
            text,
            speak_type,
            target,
            at,
        })
    }
    fn player_show_text_dialog(
        &mut self,
        creature_id: u64,
        item_type: u16,
        text: String,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerShowTextDialog {
            creature_id,
            item_type,
            text,
        })
    }
    fn add_item_ex(
        &mut self,
        item_id: u64,
        dest: LuaMoveDestination,
        can_drop_on_map: bool,
        index: i32,
        flags: u32,
    ) -> ScriptResult<Option<i32>> {
        apply_test_mutation(LuaMutation::AddItemEx {
            item_id,
            dest,
            can_drop_on_map,
            index,
            flags,
        })?;
        Ok(take_mutation_i32_result())
    }
    fn game_create_tile(&mut self, x: u16, y: u16, z: u8, is_dynamic: bool) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::GameCreateTile {
            x,
            y,
            z,
            is_dynamic,
        })
    }
    fn player_register_creature_event(
        &mut self,
        creature_id: u64,
        name: String,
        register: bool,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerRegisterCreatureEvent {
            creature_id,
            name,
            register,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_send_outfit_window(&mut self, creature_id: u64) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerSendOutfitWindow { creature_id })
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
        apply_test_mutation(LuaMutation::PlayerSetOutfit {
            creature_id,
            look_type,
            look_head,
            look_body,
            look_legs,
            look_feet,
            look_addons,
        })
    }
    fn player_set_vocation(
        &mut self,
        creature_id: u64,
        vocation_id: i32,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerSetVocation {
            creature_id,
            vocation_id,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_set_direction(
        &mut self,
        creature_id: u64,
        direction: u8,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerSetDirection {
            creature_id,
            direction,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn save_server(&mut self) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::SaveServer)
    }
    fn player_set_ghost_mode(&mut self, creature_id: u64, enabled: bool) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::PlayerSetGhostMode {
            creature_id,
            enabled,
        })
    }
    fn creature_remove(&mut self, creature_id: u64) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::CreatureRemove { creature_id })
    }
    fn house_set_owner(&mut self, house_id: u32, guid: u32) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::HouseSetOwner { house_id, guid })
    }
    fn house_set_access_list(
        &mut self,
        house_id: u32,
        list_id: u32,
        text: String,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::HouseSetAccessList {
            house_id,
            list_id,
            text,
        })
    }
    fn house_kick_player(
        &mut self,
        house_id: u32,
        kicker_id: u64,
        target_id: u64,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::HouseKickPlayer {
            house_id,
            kicker_id,
            target_id,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn house_save(&mut self, house_id: u32) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::HouseSave { house_id })
    }
    fn house_start_trade(
        &mut self,
        house_id: u32,
        player_id: u64,
        partner_id: u64,
    ) -> ScriptResult<Option<i32>> {
        apply_test_mutation(LuaMutation::HouseStartTrade {
            house_id,
            player_id,
            partner_id,
        })?;
        Ok(take_mutation_i32_result())
    }
    fn player_set_edit_house(
        &mut self,
        creature_id: u64,
        house_id: u32,
        list_id: u32,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerSetEditHouse {
            creature_id,
            house_id,
            list_id,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn player_send_house_window(
        &mut self,
        creature_id: u64,
        house_id: u32,
        list_id: u32,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::PlayerSendHouseWindow {
            creature_id,
            house_id,
            list_id,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn open_shop_window(
        &mut self,
        player_id: u64,
        npc_id: u64,
        items: Vec<ShopItemSpec>,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::OpenShopWindow {
            player_id,
            npc_id,
            items,
        })
    }
    fn close_shop_window(
        &mut self,
        player_id: u64,
        npc_id: Option<u64>,
        send_wire: bool,
    ) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::CloseShopWindow {
            player_id,
            npc_id,
            send_wire,
        })
    }
    fn tool_use(&mut self, request: ToolUseRequest) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::ToolUse { request })?;
        Ok(take_mutation_bool_result())
    }
    fn conjure_item(&mut self, request: ConjureRequest) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::ConjureItem { request })?;
        Ok(take_mutation_bool_result())
    }
    fn game_map_remove_item(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::GameMapRemoveItem { x, y, z, item_type })?;
        Ok(take_mutation_bool_result())
    }
    fn game_map_transform_item(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        from_type: u16,
        to_type: u16,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::GameMapTransformItem {
            x,
            y,
            z,
            from_type,
            to_type,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn game_map_remove_movable_items(&mut self, x: u16, y: u16, z: u8) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::GameMapRemoveMovableItems { x, y, z })
    }
    fn game_map_set_item_action_id(
        &mut self,
        x: u16,
        y: u16,
        z: u8,
        item_type: u16,
        action_id: u16,
    ) -> ScriptResult<Option<bool>> {
        apply_test_mutation(LuaMutation::GameMapSetItemActionId {
            x,
            y,
            z,
            item_type,
            action_id,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn game_set_global_storage(&mut self, key: u32, value: i32) -> ScriptResult<()> {
        apply_test_mutation(LuaMutation::GameSetGlobalStorage { key, value })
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
        apply_test_mutation(LuaMutation::TileRelocateTo {
            from_x,
            from_y,
            from_z,
            to_x,
            to_y,
            to_z,
        })?;
        Ok(take_mutation_bool_result())
    }
    fn refresh_map(&mut self) -> ScriptResult<Option<i32>> {
        apply_test_mutation(LuaMutation::RefreshMap)?;
        Ok(take_mutation_i32_result())
    }
}
