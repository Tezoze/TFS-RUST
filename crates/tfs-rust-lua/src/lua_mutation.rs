//! Lua script writes to the game world, and the request types they carry.
//!
//! Each `call_*` function is the native side of one Lua binding: it forwards to the
//! [`ScriptHost`](crate::ScriptHost) lent for the current script call.
//!
//! C++ reference: `LuaScriptInterface` methods that mutate game state (`luascript.cpp`).

use crate::script_error::ScriptResult;
use crate::world_scope::with_script_host;

/// Quest chest reward row — `functions.lua` `chest.item` / `chest.content[]`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuestRewardSpec {
    pub id: u16,
    pub count: Option<u16>,
    pub subtype: Option<u16>,
    pub charges: Option<u16>,
    pub text: Option<String>,
    pub keynumber: Option<i64>,
}

/// Parsed `onUseQuest` chest table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuestChestSpec {
    pub storage_value: u32,
    pub item: QuestRewardSpec,
    pub content: Vec<QuestRewardSpec>,
}

/// One NPC shop catalog row from `openShopWindow` item table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopItemSpec {
    pub item_id: u16,
    pub sub_type: u8,
    pub buy_price: u32,
    pub sell_price: u32,
    pub name: String,
    pub container_id: Option<u16>,
}

/// One native tool-use helper. Inner op keeps a single `ScriptHost` method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolUseKind {
    DestroyItem,
    Machete,
    Pick,
    Knife,
    Rope,
    Shovel,
    Scythe,
    FishingRod,
    Quest,
    CheckScarab,
}

/// Arguments for [`ScriptHost::tool_use`](crate::ScriptHost::tool_use).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolUseRequest {
    pub kind: ToolUseKind,
    pub player: u64,
    /// Used item (tool / chest). Unused for `checkScarabTile`.
    pub item: Option<u64>,
    /// Target Item/Container userdata id when `target_is_item_userdata`.
    pub target_item: Option<u64>,
    pub target_creature: Option<u64>,
    /// `true` only for Item/Container userdata (`destroyItem` type check).
    pub target_is_item_userdata: bool,
    /// `target.itemid` — `None` when the field is Lua nil (creature / missing).
    pub target_itemid: Option<u16>,
    pub target_actionid: u16,
    pub from: (u16, u16, u8),
    pub to: (u16, u16, u8),
    pub quest: Option<QuestChestSpec>,
}

/// Arguments for [`ScriptHost::conjure_item`](crate::ScriptHost::conjure_item).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConjureRequest {
    pub player: u64,
    /// Extra dual-hand mana (integer first arg, or `Spell.mana`).
    pub mana_cost: i32,
    /// `Spell.soul` when the first arg is a Spell userdata, else 0.
    pub soul_cost: i32,
    pub reagent_id: u16,
    pub conjure_id: u16,
    /// `None` / `Some(0)` trigger `ItemType:getCharges()` fallback.
    pub conjure_count: Option<u32>,
    pub effect: u8,
}

/// Snapshot of a Lua `ConditionBuilder` for the mutation / combat-execute seam.
/// PC-3a Phases 2–3: core maps this to `ActiveCondition` via
/// `active_condition_from_apply_spec`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConditionApplySpec {
    /// 772 bit-flag `ConditionType_t` (e.g. `CONDITION_LIGHT = 1<<8`).
    pub ctype: i32,
    pub cond_id: i32,
    pub sub_id: u32,
    /// Duration in ms (`CONDITION_PARAM_TICKS` / `setTicks`).
    pub ticks: i32,
    pub speed: i32,
    pub light_level: i32,
    pub light_color: i32,
    /// 772 DoT cycle strength (`CONDITION_PARAM_CYCLE`).
    pub cycle: i32,
    pub count: i32,
    pub max_count: i32,
    pub look_type: i32,
    /// Item shown instead of a creature outfit (`lookTypeEx`, a 7.72 object type).
    pub look_type_ex: i32,
    pub health_gain: i32,
    pub health_ticks: i32,
    pub mana_gain: i32,
    pub mana_ticks: i32,
    /// `CONDITION_PARAM_OWNERGUID` — DoT credit when caster is offline / indirect.
    pub owner_guid: i32,
    /// `CONDITION_PARAM_SKILL_*` flat changes (fist, club, sword, axe, distance,
    /// shielding, fishing) of a `CONDITION_ATTRIBUTES`.
    pub skills: [i32; 7],
    /// `CONDITION_PARAM_STAT_MAGICPOINTS`.
    pub magic_points: i32,
    /// `CONDITION_PARAM_BUFF_SPELL`.
    pub buff: bool,
}

/// Parameters for `Combat:execute()` — PC-3a. Built by the Lua `Combat:execute()`
/// method from `CombatDef` + variant resolution, passed to the core applier.
///
/// C++ reference: `Combat::doCombat` / `doAreaCombat` — `combat.cpp:683,737,929`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatExecuteRequest {
    /// Caster creature ID (slotmap key bits as u64).
    pub caster_id: u64,
    /// Spell center position (target tile or caster position).
    pub center_x: u16,
    pub center_y: u16,
    pub center_z: u8,
    /// Caster position — used for LoS checks on directional spells.
    /// 772 `AngleShapeSpell` uses `ThrowPossible(ActorX, ActorY, ActorZ, ...)`
    /// (from caster), while `ExecuteCircleSpell` uses `ThrowPossible(DestX, ...)`
    /// (from center). When center == caster (non-directional), these are equal.
    pub caster_x: u16,
    pub caster_y: u16,
    pub caster_z: u8,
    /// Combat damage type bit-flag (COMBAT_PHYSICALDAMAGE=1, etc.).
    pub combat_type: i32,
    /// Magic effect byte (CONST_ME_*).
    pub effect: i32,
    /// Whether the combat is aggressive (PZ lock / PVP gate).
    pub aggressive: bool,
    /// Whether armor is applied.
    pub block_armor: bool,
    /// Whether shield defense is applied.
    pub block_shield: bool,
    /// Resolved area offsets relative to center (from matrix or ring).
    pub area_offsets: Vec<(i32, i32)>,
    /// Pre-computed damage min/max (from formula + callback resolution).
    pub damage_min: i32,
    pub damage_max: i32,
    /// Conditions from `combat:addCondition` — applied per target after damage.
    /// C++ `CombatParams::conditionList` — `combat.h:44`.
    pub conditions: Vec<ConditionApplySpec>,
    /// `COMBAT_PARAM_DISPEL` — 772 bit-flag condition type to remove per target.
    /// `None` / `0` means no dispel. C++ `CombatParams::dispelType` — `combat.h:52`.
    pub dispel_type: Option<i32>,
    /// `COMBAT_PARAM_CREATEITEM` — item type id to place on affected tiles.
    /// `0` = none. C++ `CombatParams::itemId` — `combat.h` / `combatTileEffects`.
    pub create_item: i32,
    /// `COMBAT_PARAM_NODAMAGE` — skip damage roll (FX / CREATEITEM / conditions still run).
    /// C++ `CombatParams` path when damage is suppressed — `combat.h`.
    pub no_damage: bool,
    /// `COMBAT_PARAM_DISTANCEEFFECT` — shoot type (`CONST_ANI_*`); `0` = none.
    /// C++ `CombatParams::distanceEffect` / `postCombatEffects` — `combat.cpp:643`.
    pub distance_effect: i32,
    /// `COMBAT_PARAM_TARGETCASTERORTOPMOST` — per tile, hit caster if standing there else topmost.
    /// C++ `CombatParams::targetCasterOrTopMost` — `combat.cpp:751-788`.
    pub target_caster_or_topmost: bool,
}

/// Destination for `item:moveTo` — `luascript.cpp` `luaItemMoveTo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LuaMoveDestination {
    Container { item_id: u64 },
    Player { creature_id: u64 },
    Tile { x: u16, y: u16, z: u8 },
}

pub fn call_lua_add_item(creature_id: u64, item_type: u16, count: u16) -> ScriptResult<()> {
    with_script_host(|host| host.player_add_item(creature_id, item_type, count))
}

pub fn call_lua_add_item_full(
    creature_id: u64,
    item_type: u16,
    count: u32,
    sub_type: i32,
    can_drop_on_map: bool,
    slot: u8,
) -> ScriptResult<Option<u64>> {
    with_script_host(|host| {
        host.player_add_item_full(
            creature_id,
            item_type,
            count,
            sub_type,
            can_drop_on_map,
            slot,
        )
    })
}

pub fn call_lua_remove_item(
    creature_id: u64,
    item_type: u16,
    count: u32,
    sub_type: i32,
    ignore_equipped: bool,
) -> ScriptResult<bool> {
    let result = with_script_host(|host| {
        host.player_remove_item(creature_id, item_type, count, sub_type, ignore_equipped)
    })?;
    Ok(result.unwrap_or(false))
}

pub fn call_lua_get_depot_chest(
    creature_id: u64,
    depot_id: u32,
    auto_create: bool,
) -> ScriptResult<Option<u64>> {
    with_script_host(|host| host.player_get_depot_chest(creature_id, depot_id, auto_create))
}

/// `player:getDepotLocker(depotId)` — TFS `Player::getDepotLocker` (`player.cpp:826`).
pub fn call_lua_get_depot_locker(creature_id: u64, depot_id: u32) -> ScriptResult<Option<u64>> {
    with_script_host(|host| host.player_get_depot_locker(creature_id, depot_id))
}

pub fn call_lua_get_inbox(creature_id: u64) -> ScriptResult<Option<u64>> {
    with_script_host(|host| host.player_get_inbox(creature_id))
}

pub fn call_lua_item_move_to(
    item_id: u64,
    dest: LuaMoveDestination,
    flags: u32,
) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.item_move_to(item_id, dest, flags))?;
    Ok(result.unwrap_or(false))
}

pub fn call_lua_item_remove(item_id: u64, count: i32) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.item_remove(item_id, count))?;
    Ok(result.unwrap_or(false))
}

pub fn call_lua_container_add_item(
    container_id: u64,
    item_type: u16,
    count: u32,
    index: i32,
    flags: u32,
) -> ScriptResult<Option<u64>> {
    with_script_host(|host| host.container_add_item(container_id, item_type, count, index, flags))
}

pub fn call_lua_set_action_id(item_id: u64, action_id: u16) -> ScriptResult<()> {
    with_script_host(|host| host.item_set_action_id(item_id, action_id))
}

pub fn call_lua_set_unique_id(item_id: u64, unique_id: u16) -> ScriptResult<()> {
    with_script_host(|host| host.item_set_unique_id(item_id, unique_id))
}

pub fn call_lua_set_store_item(item_id: u64, store: bool) -> ScriptResult<()> {
    with_script_host(|host| host.item_set_store_item(item_id, store))
}

pub fn call_lua_set_custom_attribute(item_id: u64, key: String, value: i64) -> ScriptResult<()> {
    with_script_host(|host| host.item_set_custom_attribute(item_id, key, value))
}

/// `item:setAttribute(ITEM_ATTRIBUTE_*, text)`.
pub fn call_lua_set_text_attribute(
    item_id: u64,
    attr_bits: u32,
    text: String,
) -> ScriptResult<bool> {
    with_script_host(|host| host.item_set_text_attribute(item_id, attr_bits, text))
}

/// `item:setAttribute(ITEM_ATTRIBUTE_*, number)`.
pub fn call_lua_set_int_attribute(item_id: u64, attr_bits: u32, value: i64) -> ScriptResult<bool> {
    with_script_host(|host| host.item_set_int_attribute(item_id, attr_bits, value))
}

/// `item:removeAttribute(ITEM_ATTRIBUTE_*)`.
pub fn call_lua_remove_attribute(item_id: u64, attr_bits: u32) -> ScriptResult<bool> {
    with_script_host(|host| host.item_remove_attribute(item_id, attr_bits))
}

/// `item:setCustomAttribute(key, value)`.
pub fn call_lua_set_custom_value(
    item_id: u64,
    key: String,
    value: tfs_rust_common::ScriptAttrValue,
) -> ScriptResult<bool> {
    with_script_host(|host| host.item_set_custom_value(item_id, key, value))
}

/// `item:removeCustomAttribute(key)`.
pub fn call_lua_remove_custom_attribute(item_id: u64, key: &str) -> ScriptResult<bool> {
    with_script_host(|host| host.item_remove_custom_attribute(item_id, key))
}

/// `item:setDestination(position)`.
pub fn call_lua_set_destination(
    item_id: u64,
    dest: tfs_rust_common::Position,
) -> ScriptResult<bool> {
    with_script_host(|host| host.item_set_destination(item_id, dest))
}

/// 772 `player:feed(amount)` — refill `food_remaining` (`moveuse.cc:1846`).
pub fn call_lua_feed(creature_id: u64, amount: u32) -> ScriptResult<()> {
    with_script_host(|host| host.player_feed(creature_id, amount))
}

/// `player:sendCancelMessage(text)` — LUA-3. Enqueues a
/// `MESSAGE_STATUS_SMALL` text message to the player's connection.
/// `text` is the already-resolved player-visible message.
pub fn call_lua_send_cancel_message(creature_id: u64, text: String) -> ScriptResult<()> {
    with_script_host(|host| host.player_send_cancel_message(creature_id, text))
}

/// `player:addCondition(condition)` — LUA-4 / PC-3a Phase 3. Immediate-apply
/// condition add with full [`ConditionApplySpec`] fields.
pub fn call_lua_add_condition(creature_id: u64, spec: ConditionApplySpec) -> ScriptResult<()> {
    with_script_host(|host| host.player_add_condition(creature_id, spec))
}

/// `player:setInFight(bool)` — PC-3a Phase 3 (`poison_storm.lua`).
pub fn call_lua_set_in_fight(creature_id: u64, in_fight: bool) -> ScriptResult<()> {
    with_script_host(|host| host.player_set_in_fight(creature_id, in_fight))
}

/// `player:removeCondition(type, id, subId)` — LUA-4. Immediate-apply
/// condition removal.
pub fn call_lua_remove_condition(
    creature_id: u64,
    ctype: i32,
    cond_id: i32,
    sub_id: u32,
) -> ScriptResult<()> {
    with_script_host(|host| host.player_remove_condition(creature_id, ctype, cond_id, sub_id))
}

/// `sendChannelMessage(channelId, type, message)` — LUA-4 §1.7.
/// Server-originated channel broadcast (anonymous speaker).
pub fn call_lua_send_channel_message(
    channel_id: u16,
    speak_type: u8,
    text: String,
) -> ScriptResult<()> {
    with_script_host(|host| host.send_channel_message(channel_id, speak_type, text))
}

/// `Position:sendMagicEffect(effect)` — CH-6. Broadcasts a magic effect to
/// all spectators at `(x, y, z)`. C++ `Game::addMagicEffect`.
pub fn call_lua_send_magic_effect(x: u16, y: u16, z: u8, effect: u8) -> ScriptResult<()> {
    with_script_host(|host| host.position_send_magic_effect(x, y, z, effect))
}

/// `item:decay()` — schedules via core `GameWorld::start_decay`.
pub fn call_lua_item_decay(item_id: u64) -> ScriptResult<()> {
    with_script_host(|host| host.item_decay(item_id))
}

/// `item:setDecay(seconds, decayToId)` — instance decay on a type with no duration.
pub fn call_lua_item_set_decay(item_id: u64, seconds: u32, decay_to: u16) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.item_set_decay(item_id, seconds, decay_to))?;
    Ok(result.unwrap_or(false))
}

/// `player:addMana(manaChange)` — PC-3a Phase 5. Clamps mana to `[0, max_mana]`.
/// C++ `luascript.cpp` `luaPlayerAddMana` → `Player::changeMana`.
pub fn call_lua_add_mana(creature_id: u64, mana_change: i32) -> ScriptResult<()> {
    with_script_host(|host| host.player_add_mana(creature_id, mana_change))
}

/// `player:addSoul(soulChange)` — TFS `luaPlayerAddSoul` → `Player::changeSoul`: clamps to
/// `[0, vocation soul max]`. The 8.1 gem enchanting pays 2 soul points with it.
pub fn call_lua_add_soul(creature_id: u64, soul_change: i32) -> ScriptResult<()> {
    with_script_host(|host| host.player_add_soul(creature_id, soul_change))
}

/// `creature:addHealth(healthChange)` — E4. Clamps HP to `[0, max]`.
/// Domain: TFS `luaCreatureAddHealth`. Outcomes: 772 `Heal` (`magic.cc:2086`).
pub fn call_lua_add_health(creature_id: u64, health_change: i32) -> ScriptResult<()> {
    with_script_host(|host| host.player_add_health(creature_id, health_change))
}

/// `player:addManaSpent(amount)` — PC-3a Phase 5. Advances magic level.
/// C++ `luascript.cpp` `luaPlayerAddManaSpent` → `Player::addManaSpent`.
pub fn call_lua_add_mana_spent(creature_id: u64, amount: u64) -> ScriptResult<()> {
    with_script_host(|host| host.player_add_mana_spent(creature_id, amount))
}

/// `player:drinkManaFluid` / `drinkLifeFluid` — `DrinkPotion` (`magic.cc:4327`).
pub fn call_lua_drink_fluid(creature_id: u64, life: bool) -> ScriptResult<()> {
    with_script_host(|host| host.player_drink_fluid(creature_id, life))
}

/// `player:conjureFood()` — `CreateFood` (`magic.cc`).
pub fn call_lua_conjure_food(creature_id: u64) -> ScriptResult<()> {
    with_script_host(|host| host.player_conjure_food(creature_id))
}

/// `item:transform(itemId[, count/subType])` — PC-3a Phase 5.
/// C++ `luascript.cpp` `luaItemTransform` → `Game::transformItem`.
pub fn call_lua_item_transform(item_id: u64, new_type: u16, sub_type: i32) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.item_transform(item_id, new_type, sub_type))?;
    Ok(result.unwrap_or(false))
}

/// `combat:execute(creature, variant)` — PC-3a. Synchronous AoE combat
/// execution. C++ reference: `luascript.cpp:13198` `luaCombatExecute` →
/// `Combat::doCombat` (`combat.cpp:683,737`). The core applier iterates
/// `area_offsets`, checks `throw_possible` per tile, and applies damage.
pub fn call_combat_execute(request: CombatExecuteRequest) -> ScriptResult<()> {
    with_script_host(|host| host.combat_execute(request))
}

/// `doAreaCombat(...)`.
pub fn call_area_combat(request: CombatExecuteRequest) -> ScriptResult<()> {
    with_script_host(|host| host.area_combat(request))
}

/// `doChallengeCreature(creature, target)` — PC-3a Phase 6.
/// C++ `luascript.cpp` `luaDoChallengeCreature` → `Monster::challengeCreature`.
pub fn call_do_challenge_creature(challenger_id: u64, target_id: u64) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.challenge_creature(challenger_id, target_id))?;
    Ok(result.unwrap_or(false))
}

/// `Game.summonCreature(master, name)` — search-summon-field placement.
pub fn call_summon_creature(master_id: u64, name: String) -> ScriptResult<Option<u64>> {
    with_script_host(|host| host.summon_creature(master_id, name))
}

/// `Game.tryBreakIllusionItem(creature)` — PVP-enforced illusion item break.
pub fn call_try_break_illusion_item(creature_id: u64) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.try_break_illusion_item(creature_id))?;
    Ok(result.unwrap_or(false))
}

/// `Game.createMonster` — PC-3a Gap 5. Returns created creature id bits, or None.
pub fn call_create_monster(
    name: String,
    x: u16,
    y: u16,
    z: u8,
    extended: bool,
    force: bool,
    effect: u8,
) -> ScriptResult<Option<u64>> {
    with_script_host(|host| host.create_monster(name, x, y, z, extended, force, effect))
}

/// `Game.startRaid(name)` — TFS `luaGameStartRaid`. Returns `RETURNVALUE_*` integer.
pub fn call_start_raid(name: String) -> ScriptResult<i32> {
    let result = with_script_host(|host| host.start_raid(name))?;
    Ok(result.unwrap_or(61))
}

pub fn call_create_npc(
    name: String,
    x: u16,
    y: u16,
    z: u8,
    force: bool,
) -> ScriptResult<Option<u64>> {
    with_script_host(|host| host.create_npc(name, x, y, z, force))
}

pub fn call_npc_set_master_pos(
    npc_id: u64,
    x: u16,
    y: u16,
    z: u8,
    radius: Option<u16>,
) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.npc_set_master_pos(npc_id, x, y, z, radius))?;
    Ok(result.unwrap_or(false))
}

pub fn call_set_game_state(state: i32) -> ScriptResult<()> {
    with_script_host(|host| host.set_game_state(state))
}

pub fn call_game_reload(reload_type: i32) -> ScriptResult<()> {
    with_script_host(|host| host.game_reload(reload_type))
}

pub fn call_lua_set_sex(creature_id: u64, sex: u8) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.player_set_sex(creature_id, sex))?;
    Ok(result.unwrap_or(false))
}

pub fn call_party_set_shared_experience(party_id: u32, enabled: bool) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.party_set_shared_experience(party_id, enabled))?;
    Ok(result.unwrap_or(false))
}

pub fn call_add_summon(master_id: u64, summon_id: u64) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.add_summon(master_id, summon_id))?;
    Ok(result.unwrap_or(false))
}

pub fn call_remove_summon(master_id: u64, summon_id: u64) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.remove_summon(master_id, summon_id))?;
    Ok(result.unwrap_or(false))
}

pub fn call_set_monster_outfit(
    creature_id: u64,
    monster_name: &str,
    ticks_ms: i32,
) -> ScriptResult<bool> {
    let result = with_script_host(|host| {
        host.set_monster_outfit(creature_id, monster_name.to_string(), ticks_ms)
    })?;
    Ok(result.unwrap_or(false))
}

pub fn call_set_item_outfit(creature_id: u64, item_type: u16, ticks_ms: i32) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.set_item_outfit(creature_id, item_type, ticks_ms))?;
    Ok(result.unwrap_or(false))
}

pub fn call_add_damage_condition(
    attacker_id: u64,
    target_id: u64,
    ctype: i32,
    list: i32,
    damage: i32,
    period: i32,
    rounds: i32,
) -> ScriptResult<bool> {
    let result = with_script_host(|host| {
        host.add_damage_condition(attacker_id, target_id, ctype, list, damage, period, rounds)
    })?;
    Ok(result.unwrap_or(false))
}

pub fn call_creature_move_to_tile(
    creature_id: u64,
    x: u16,
    y: u16,
    z: u8,
    flags: u32,
) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.creature_move_to_tile(creature_id, x, y, z, flags))?;
    Ok(result.unwrap_or(false))
}

pub fn call_creature_teleport(
    creature_id: u64,
    x: u16,
    y: u16,
    z: u8,
    push_movement: bool,
) -> ScriptResult<bool> {
    let result =
        with_script_host(|host| host.creature_teleport(creature_id, x, y, z, push_movement))?;
    Ok(result.unwrap_or(false))
}

pub fn call_send_text_message(creature_id: u64, msg_class: u8, text: String) -> ScriptResult<()> {
    with_script_host(|host| host.player_send_text_message(creature_id, msg_class, text))
}

pub fn call_lua_npc_say(npc_id: u64, text: &str) -> ScriptResult<()> {
    with_script_host(|host| host.npc_say(npc_id, text.to_string()))
}

pub fn call_lua_npc_set_focus(npc_id: u64, player_id: Option<u64>) -> ScriptResult<()> {
    with_script_host(|host| host.npc_set_focus(npc_id, player_id))
}

pub fn call_lua_npc_set_speech_bubble(npc_id: u64, bubble: u8) -> ScriptResult<()> {
    with_script_host(|host| host.npc_set_speech_bubble(npc_id, bubble))
}

pub fn call_lua_npc_end_conversation(npc_id: u64, player_id: Option<u64>) -> ScriptResult<()> {
    with_script_host(|host| host.npc_end_conversation(npc_id, player_id))
}

pub fn call_lua_bank_deposit(creature_id: u64, amount: u64) -> ScriptResult<()> {
    with_script_host(|host| host.player_bank_deposit(creature_id, amount))
}

pub fn call_lua_bank_withdraw(creature_id: u64, amount: u64) -> ScriptResult<()> {
    with_script_host(|host| host.player_bank_withdraw(creature_id, amount))
}

/// `player:bankDeposit` / `bankWithdraw` / `bankTransfer` / `bankChange`: the outcome code.
pub fn call_lua_bank(
    creature_id: u64,
    request: crate::script_host::BankRequest,
) -> ScriptResult<&'static str> {
    with_script_host(|host| host.player_bank(creature_id, request))
}

/// `player:removeMoney(amount)` — returns whether inventory coins covered `amount`.
pub fn call_lua_remove_money(creature_id: u64, amount: u64) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.player_remove_money(creature_id, amount))?;
    Ok(result.unwrap_or(false))
}

/// `player:removeTotalMoney(amount)` — inventory then bank.
pub fn call_lua_remove_total_money(creature_id: u64, amount: u64) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.player_remove_total_money(creature_id, amount))?;
    Ok(result.unwrap_or(false))
}

/// `player:canCarryMoney(amount)` — weight + recursive backpack slots.
pub fn call_lua_can_carry_money(creature_id: u64, amount: u64) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.player_can_carry_money(creature_id, amount))?;
    Ok(result.unwrap_or(false))
}

/// `player:setBankBalance(balance)`.
pub fn call_lua_set_bank_balance(creature_id: u64, balance: u64) -> ScriptResult<()> {
    with_script_host(|host| host.player_set_bank_balance(creature_id, balance))
}

/// `player:setStamina(minutes)` — clamped to the formula max.
pub fn call_lua_set_stamina(creature_id: u64, minutes: u16) -> ScriptResult<()> {
    with_script_host(|host| host.player_set_stamina(creature_id, minutes))
}

/// `player:addOutfit(lookType)` / `addOutfitAddon(lookType, addon)`.
pub fn call_lua_add_outfit(creature_id: u64, look_type: u16, addons: u8) -> ScriptResult<()> {
    with_script_host(|host| host.player_add_outfit(creature_id, look_type, addons))
}

/// `player:addMount(mount)` / `removeMount(mount)`.
pub fn call_lua_set_mount(creature_id: u64, mount_id: u8, owned: bool) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.player_set_mount(creature_id, mount_id, owned))?;
    Ok(result.unwrap_or(false))
}

/// `player:addTibiaCoins(amount[, transferable[, reason]])`.
pub fn call_lua_add_tibia_coins(
    creature_id: u64,
    amount: u64,
    transferable: bool,
    why: String,
) -> ScriptResult<bool> {
    with_script_host(|host| host.player_add_tibia_coins(creature_id, amount, transferable, why))
}

/// `player:removeOutfit(lookType)`.
pub fn call_lua_remove_outfit(creature_id: u64, look_type: u16) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.player_remove_outfit(creature_id, look_type))?;
    Ok(result.unwrap_or(false))
}

/// `player:removeOutfitAddon(lookType, addon)`.
pub fn call_lua_remove_outfit_addon(
    creature_id: u64,
    look_type: u16,
    addons: u8,
) -> ScriptResult<bool> {
    let result =
        with_script_host(|host| host.player_remove_outfit_addon(creature_id, look_type, addons))?;
    Ok(result.unwrap_or(false))
}

pub fn call_lua_set_premium_ends_at(creature_id: u64, ends_at: u32) -> ScriptResult<()> {
    with_script_host(|host| host.player_set_premium_ends_at(creature_id, ends_at))
}

pub fn call_lua_set_storage_value(creature_id: u64, key: u32, value: i32) -> ScriptResult<()> {
    with_script_host(|host| host.player_set_storage_value(creature_id, key, value))
}

/// `player:setTown(town)` — `luaPlayerSetTown`. Assigns `town_id` only.
pub fn call_lua_set_town(creature_id: u64, town_id: u32) -> ScriptResult<()> {
    with_script_host(|host| host.player_set_town(creature_id, town_id))
}

/// `setWorldLight(level, color)` — TFS `LuaScriptInterface::luaSetWorldLight`.
/// C++ ref: `gameserver/src/luascript.cpp:3132-3145`.
pub fn call_lua_set_world_light(level: u8, color: u8) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.set_world_light(level, color))?;
    Ok(result.unwrap_or(false))
}

/// `Game.clearField(item[, excludeCreature])` — 772 `ClearField` (`moveuse.cc:569`).
pub fn call_clear_field(
    exclude_item_id: u64,
    exclude_creature_id: Option<u64>,
) -> ScriptResult<()> {
    with_script_host(|host| host.clear_field(exclude_item_id, exclude_creature_id))
}

/// `player:addSkillTries(skill, tries)` — `luaPlayerAddSkillTries`.
/// `true` when the player exists, `None` → Lua `nil`.
pub fn call_lua_add_skill_tries(
    creature_id: u64,
    skill: i32,
    tries: u64,
) -> ScriptResult<Option<bool>> {
    with_script_host(|host| host.player_add_skill_tries(creature_id, skill, tries))
}

/// `creature:say(text[, type[, ghost[, target[, position]]]])` — E5. Viewport say; no spell parser.
pub fn call_lua_player_say(
    creature_id: u64,
    text: String,
    speak_type: u8,
    target: Option<u64>,
    at: Option<(u16, u16, u8)>,
) -> ScriptResult<()> {
    with_script_host(|host| host.player_say(creature_id, text, speak_type, target, at))
}

/// `player:showTextDialog(itemId, text)` — E6. Read-only `0x96` window.
pub fn call_lua_show_text_dialog(
    creature_id: u64,
    item_type: u16,
    text: String,
) -> ScriptResult<()> {
    with_script_host(|host| host.player_show_text_dialog(creature_id, item_type, text))
}

/// `tile:addItem(itemId[, count[, flags]])` — `luaTileAddItem`.
pub fn call_lua_tile_add_item(
    x: u16,
    y: u16,
    z: u8,
    item_type: u16,
    count: u16,
    flags: u32,
) -> ScriptResult<Option<u64>> {
    with_script_host(|host| host.tile_add_item(x, y, z, item_type, count, flags))
}

/// `Game.createItem(itemId[, count[, position]])` — `luaGameCreateItem`.
pub fn call_lua_game_create_item(
    item_type: u16,
    count: u16,
    position: Option<(u16, u16, u8)>,
) -> ScriptResult<Option<u64>> {
    with_script_host(|host| host.game_create_item(item_type, count, position))
}

/// `player:addItemEx` / `container:addItemEx` / `tile:addItemEx`.
/// Returns `RETURNVALUE_*` (`0` = `RETURNVALUE_NOERROR`).
pub fn call_lua_add_item_ex(
    item_id: u64,
    dest: LuaMoveDestination,
    can_drop_on_map: bool,
    index: i32,
    flags: u32,
) -> ScriptResult<i32> {
    let result =
        with_script_host(|host| host.add_item_ex(item_id, dest, can_drop_on_map, index, flags))?;
    Ok(result.unwrap_or(1))
}

/// `Game.createTile(position[, isDynamic])` — `luaGameCreateTile`.
pub fn call_lua_game_create_tile(x: u16, y: u16, z: u8, is_dynamic: bool) -> ScriptResult<()> {
    with_script_host(|host| host.game_create_tile(x, y, z, is_dynamic))
}

/// `doTargetCombat` / `doTargetCombatHealth` — `luaDoTargetCombat`.
pub fn call_do_target_combat_health(
    attacker_id: Option<u64>,
    target_id: u64,
    combat_type: i32,
    damage_min: i32,
    damage_max: i32,
    effect: i32,
) -> ScriptResult<bool> {
    let result = with_script_host(|host| {
        host.target_combat_health(
            attacker_id,
            target_id,
            combat_type,
            damage_min,
            damage_max,
            effect,
        )
    })?;
    Ok(result.unwrap_or(false))
}

/// `player:registerEvent` / `unregisterEvent` — TFS `luaPlayerRegisterEvent`.
pub fn call_player_register_creature_event(
    creature_id: u64,
    name: String,
    register: bool,
) -> ScriptResult<bool> {
    let result =
        with_script_host(|host| host.player_register_creature_event(creature_id, name, register))?;
    Ok(result.unwrap_or(false))
}

/// `player:sendOutfitWindow()` — TFS `luaPlayerSendOutfitWindow`.
pub fn call_lua_send_outfit_window(creature_id: u64) -> ScriptResult<()> {
    with_script_host(|host| host.player_send_outfit_window(creature_id))
}

/// `player:sendTutorial(id)` — the 8.2 tutorial hint.
pub fn call_lua_send_tutorial(creature_id: u64, tutorial_id: u8) -> ScriptResult<bool> {
    with_script_host(|host| host.player_send_tutorial(creature_id, tutorial_id))
}

/// `modalWindow:sendToPlayer(player)`.
pub fn call_lua_send_modal_window(
    creature_id: u64,
    window: &crate::userdata::ModalWindow,
) -> ScriptResult<bool> {
    with_script_host(|host| host.player_send_modal_window(creature_id, window))
}

/// `player:sendExtendedOpcode(opcode, buffer)`.
pub fn call_lua_send_extended_opcode(
    creature_id: u64,
    opcode: u8,
    buffer: &str,
) -> ScriptResult<bool> {
    with_script_host(|host| host.player_send_extended_opcode(creature_id, opcode, buffer))
}

/// `player:addMapMark(pos, icon, text)` — the 8.2 automap mark.
pub fn call_lua_add_map_mark(
    creature_id: u64,
    pos: (u16, u16, u8),
    icon: u8,
    text: String,
) -> ScriptResult<bool> {
    with_script_host(|host| host.player_add_map_mark(creature_id, pos, icon, text))
}

/// `player:setOutfit(...)` — TFS `luaPlayerSetOutfit`.
pub fn call_lua_set_outfit(
    creature_id: u64,
    look_type: i32,
    look_head: i32,
    look_body: i32,
    look_legs: i32,
    look_feet: i32,
    look_addons: i32,
) -> ScriptResult<()> {
    with_script_host(|host| {
        host.player_set_outfit(
            creature_id,
            look_type,
            look_head,
            look_body,
            look_legs,
            look_feet,
            look_addons,
        )
    })
}

/// `player:setVocation(id)` — TFS `luaPlayerSetVocation`.
pub fn call_lua_set_vocation(creature_id: u64, vocation_id: i32) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.player_set_vocation(creature_id, vocation_id))?;
    Ok(result.unwrap_or(false))
}

/// `creature:setDirection(dir)` — TFS `luaCreatureSetDirection`.
pub fn call_lua_set_direction(creature_id: u64, direction: u8) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.player_set_direction(creature_id, direction))?;
    Ok(result.unwrap_or(false))
}

/// `saveServer()` / `Game.saveServer()` — TFS `luaSaveServer` → `Game::saveGameState`.
pub fn call_lua_save_server() -> ScriptResult<()> {
    with_script_host(|host| host.save_server())
}

/// `player:setGhostMode(enabled)` — TFS `luaPlayerSetGhostMode`.
pub fn call_lua_set_ghost_mode(creature_id: u64, enabled: bool) -> ScriptResult<()> {
    with_script_host(|host| host.player_set_ghost_mode(creature_id, enabled))
}

/// `creature:remove()` — TFS `luaCreatureRemove`.
pub fn call_lua_creature_remove(creature_id: u64) -> ScriptResult<()> {
    with_script_host(|host| host.creature_remove(creature_id))
}

/// `house:setOwnerGuid(guid)`.
pub fn call_house_set_owner(house_id: u32, guid: u32) -> ScriptResult<()> {
    with_script_host(|host| host.house_set_owner(house_id, guid))
}

/// `house:setAccessList(listId, text)`.
pub fn call_house_set_access_list(house_id: u32, list_id: u32, text: String) -> ScriptResult<()> {
    with_script_host(|host| host.house_set_access_list(house_id, list_id, text))
}

/// `house:kickPlayer(player, target)`.
pub fn call_house_kick_player(house_id: u32, kicker_id: u64, target_id: u64) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.house_kick_player(house_id, kicker_id, target_id))?;
    Ok(result.unwrap_or(false))
}

/// `house:save()`.
pub fn call_house_save(house_id: u32) -> ScriptResult<()> {
    with_script_host(|host| host.house_save(house_id))
}

/// `house:startTrade` native P2P trade start.
pub fn call_house_start_trade(house_id: u32, player_id: u64, partner_id: u64) -> ScriptResult<i32> {
    let result = with_script_host(|host| host.house_start_trade(house_id, player_id, partner_id))?;
    Ok(result.unwrap_or(1))
}

/// `player:setEditHouse(house, listId)`.
pub fn call_player_set_edit_house(
    creature_id: u64,
    house_id: u32,
    list_id: u32,
) -> ScriptResult<bool> {
    let result =
        with_script_host(|host| host.player_set_edit_house(creature_id, house_id, list_id))?;
    Ok(result.unwrap_or(false))
}

/// `player:sendHouseWindow(house, listId)`.
pub fn call_player_send_house_window(
    creature_id: u64,
    house_id: u32,
    list_id: u32,
) -> ScriptResult<bool> {
    let result =
        with_script_host(|host| host.player_send_house_window(creature_id, house_id, list_id))?;
    Ok(result.unwrap_or(false))
}

/// Native `onUse*` / `destroyItem` / `onUseQuest` / `checkScarabTile`.
pub fn call_lua_tool_use(request: ToolUseRequest) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.tool_use(request))?;
    Ok(result.unwrap_or(false))
}

/// Native `Player:conjureItem`.
pub fn call_lua_conjure_item(request: ConjureRequest) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.conjure_item(request))?;
    Ok(result.unwrap_or(false))
}

/// Lua `math.random` on the world's random stream; `None` when no world is lent.
pub fn call_world_random(min: i32, max: i32) -> Option<i32> {
    with_script_host(|host| Ok(host.world_random(min, max)))
        .ok()
        .flatten()
}

/// `Game.damage(attacker, victim, damageType, damage)`.
pub fn call_moveuse_damage(
    attacker: Option<u64>,
    victim: u64,
    damage_type: i32,
    damage: i32,
) -> ScriptResult<bool> {
    with_script_host(|host| host.moveuse_damage(attacker, victim, damage_type, damage))
}

/// `Game.sendTextEffect(position, text[, radius])`.
pub fn call_game_text_effect(x: u16, y: u16, z: u8, text: &str, radius: i32) -> ScriptResult<()> {
    with_script_host(|host| host.game_text_effect(x, y, z, text, radius))
}

/// `Game.removeItemInPosition` — `data/lib/core/game.lua`.
pub fn call_game_map_remove_item(x: u16, y: u16, z: u8, item_type: u16) -> ScriptResult<bool> {
    let result = with_script_host(|host| host.game_map_remove_item(x, y, z, item_type))?;
    Ok(result.unwrap_or(false))
}

/// `Game.transformItemInPosition` — `data/lib/core/game.lua`.
pub fn call_game_map_transform_item(
    x: u16,
    y: u16,
    z: u8,
    from_type: u16,
    to_type: u16,
) -> ScriptResult<bool> {
    let result =
        with_script_host(|host| host.game_map_transform_item(x, y, z, from_type, to_type))?;
    Ok(result.unwrap_or(false))
}

/// `Game.removeItemsInPosition` — `data/lib/core/game.lua`.
pub fn call_game_map_remove_movable_items(x: u16, y: u16, z: u8) -> ScriptResult<()> {
    with_script_host(|host| host.game_map_remove_movable_items(x, y, z))
}

/// `Game.setMapItemActionId` — `data/lib/core/game.lua`.
pub fn call_game_map_set_item_action_id(
    x: u16,
    y: u16,
    z: u8,
    item_type: u16,
    action_id: u16,
) -> ScriptResult<bool> {
    let result =
        with_script_host(|host| host.game_map_set_item_action_id(x, y, z, item_type, action_id))?;
    Ok(result.unwrap_or(false))
}

/// `Tile.relocateTo` — `data/lib/core/tile.lua`.
pub fn call_tile_relocate_to(
    from_x: u16,
    from_y: u16,
    from_z: u8,
    to_x: u16,
    to_y: u16,
    to_z: u8,
) -> ScriptResult<bool> {
    let result =
        with_script_host(|host| host.tile_relocate_to(from_x, from_y, from_z, to_x, to_y, to_z))?;
    Ok(result.unwrap_or(false))
}

/// `refreshMap()` — restore OTBM refresh tiles; returns tile count.
pub fn call_refresh_map() -> ScriptResult<u32> {
    let result = with_script_host(|host| host.refresh_map())?;
    Ok(result.unwrap_or(0) as u32)
}

/// `Game.setStorageValue` — ephemeral quest globals.
pub fn call_game_set_global_storage(key: u32, value: i32) -> ScriptResult<()> {
    with_script_host(|host| host.game_set_global_storage(key, value))
}

/// TFS `openShopWindow` — native shop open after callbacks are stored.
pub fn call_lua_open_shop_window(
    player_id: u64,
    npc_id: u64,
    items: Vec<ShopItemSpec>,
) -> ScriptResult<()> {
    with_script_host(|host| host.open_shop_window(player_id, npc_id, items))
}

/// TFS `closeShopWindow` — native shop close.
pub fn call_lua_close_shop_window(
    player_id: u64,
    npc_id: Option<u64>,
    send_wire: bool,
) -> ScriptResult<()> {
    with_script_host(|host| host.close_shop_window(player_id, npc_id, send_wire))
}

#[cfg(test)]
#[path = "lua_mutation_test_host.rs"]
mod test_host;
#[cfg(test)]
pub use test_host::*;

/// `player:addExperience` / `player:removeExperience`.
pub fn call_lua_change_experience(
    creature_id: u64,
    amount: u64,
    remove: bool,
    send_text: bool,
) -> ScriptResult<bool> {
    with_script_host(|host| host.player_change_experience(creature_id, amount, remove, send_text))
}

/// `player:gmTeleport` / `gmTeleportToPlayer` / `gmLevitate`.
pub fn call_lua_gm_spell(
    creature_id: u64,
    spell: u8,
    param: &str,
    mark: Option<(u16, u16, u8)>,
) -> ScriptResult<bool> {
    with_script_host(|host| host.player_gm_spell(creature_id, spell, param, mark))
}

/// `player:addSkillLevel(skill, levels)` / `player:addMagicLevel(levels)`.
pub fn call_lua_add_skill_levels(creature_id: u64, skill: i32, levels: i32) -> ScriptResult<bool> {
    with_script_host(|host| host.player_add_skill_levels(creature_id, skill, levels))
}

/// `creature:setHealth(health)`. A player keeps at least 1; a monster or NPC dies at 0.
pub fn call_creature_set_health(creature_id: u64, health: i32) -> ScriptResult<bool> {
    with_script_host(|host| host.creature_set_health(creature_id, health))
}

/// `creature:setMaxHealth(maxHealth)`, at least 1. Health above it is cut down.
pub fn call_creature_set_max_health(creature_id: u64, max_health: i32) -> ScriptResult<bool> {
    with_script_host(|host| host.creature_set_max_health(creature_id, max_health))
}

/// `creature:changeSpeed(delta)`, kept until changed back or until the player logs out.
pub fn call_creature_change_speed(creature_id: u64, delta: i32) -> ScriptResult<bool> {
    with_script_host(|host| host.creature_change_speed(creature_id, delta))
}

/// `creature:setTarget(creature or nil)`.
pub fn call_creature_set_target(creature_id: u64, target: Option<u64>) -> ScriptResult<bool> {
    with_script_host(|host| host.creature_set_target(creature_id, target))
}

/// `creature:setDropLoot(bool)`, monsters only.
pub fn call_creature_set_drop_loot(creature_id: u64, drop_loot: bool) -> ScriptResult<bool> {
    with_script_host(|host| host.creature_set_drop_loot(creature_id, drop_loot))
}

/// `player:setMaxMana(maxMana)`. Mana above it is cut down.
pub fn call_player_set_max_mana(creature_id: u64, max_mana: i32) -> ScriptResult<bool> {
    with_script_host(|host| host.player_set_max_mana(creature_id, max_mana))
}

/// `player:setCapacity(capacity)`, in hundredths of an ounce like `getCapacity`.
pub fn call_player_set_capacity(creature_id: u64, capacity: i32) -> ScriptResult<bool> {
    with_script_host(|host| host.player_set_capacity(creature_id, capacity))
}

/// `player:addMoney(amount)`, in coins.
pub fn call_player_add_money(creature_id: u64, amount: i32) -> ScriptResult<bool> {
    with_script_host(|host| host.player_add_money(creature_id, amount))
}

/// `player:save()`: queued, written by the database thread.
pub fn call_player_save(creature_id: u64) -> ScriptResult<bool> {
    with_script_host(|host| host.player_save(creature_id))
}

/// `player:learnSpell(name)`. `false` for a spell the server does not have.
pub fn call_player_learn_spell(creature_id: u64, name: &str) -> ScriptResult<bool> {
    with_script_host(|host| host.player_learn_spell(creature_id, name))
}

/// `player:forgetSpell(name)`. `false` when the player did not know it.
pub fn call_player_forget_spell(creature_id: u64, name: &str) -> ScriptResult<bool> {
    with_script_host(|host| host.player_forget_spell(creature_id, name))
}

/// `player:addBlessing(index)` / `removeBlessing(index)`. `false` when nothing changed.
pub fn call_player_set_blessing(creature_id: u64, index: i32, on: bool) -> ScriptResult<bool> {
    with_script_host(|host| host.player_set_blessing(creature_id, index, on))
}

/// `player:openChannel(id)`: is the player in the channel afterwards.
pub fn call_player_open_channel(creature_id: u64, channel_id: u16) -> ScriptResult<bool> {
    with_script_host(|host| host.player_open_channel(creature_id, channel_id))
}

/// `player:setAccountType(type)`.
pub fn call_lua_set_account_type(creature_id: u64, account_type: u8) -> ScriptResult<bool> {
    with_script_host(|host| host.player_set_account_type(creature_id, account_type))
}

/// `player:sendPrivateMessage(speaker, text[, type])`.
pub fn call_lua_send_private_message(
    creature_id: u64,
    speaker: Option<u64>,
    text: String,
    talk_type: u8,
) -> ScriptResult<bool> {
    with_script_host(|host| host.player_send_private_message(creature_id, speaker, text, talk_type))
}

/// `Position:sendDistanceEffect(toPos, effect)`.
pub fn call_lua_send_distance_effect(
    from: (u16, u16, u8),
    to: (u16, u16, u8),
    effect: u8,
) -> ScriptResult<()> {
    with_script_host(|host| host.position_send_distance_effect(from, to, effect))
}
