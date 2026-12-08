//! Scoped Lua script execution with read context + mutation applier.
//!
//! C++ reference: `LuaScriptInterface::executeTimer` / creature event dispatch — single game thread.

use crate::chat_hooks::ChannelSpeakResult;
use crate::cylinder::Cylinder;
use crate::event_dispatcher::TalkActionResult;
use crate::game_world::{GameWorld, TileMoveEventItem};
use crate::ids::{CreatureId, ItemId};
use crate::return_value::ReturnValue;
use tfs_rust_common::Position;
use tfs_rust_lua::{
    self, LuaMutation, MoveEventKind, set_mutation_bool_result, set_mutation_i32_result,
    set_mutation_item_result,
};

fn apply_lua_mutation(world: &mut dyn std::any::Any, mutation: LuaMutation) -> Result<(), String> {
    let world = world
        .downcast_mut::<GameWorld>()
        .ok_or_else(|| "Lua mutation scope does not hold a GameWorld".to_string())?;
    match mutation {
        LuaMutation::PlayerAddItem {
            creature_id,
            item_type,
            count,
        } => world.lua_script_add_item(creature_id, item_type, count),
        LuaMutation::PlayerAddItemFull {
            creature_id,
            item_type,
            count,
            sub_type,
            can_drop_on_map,
            slot,
        } => {
            let result = world.lua_script_player_add_item_full(
                creature_id,
                item_type,
                count,
                sub_type,
                can_drop_on_map,
                slot,
            )?;
            if let Some(id) = result {
                set_mutation_item_result(id);
            }
            Ok(())
        }
        LuaMutation::PlayerRemoveItem {
            creature_id,
            item_type,
            count,
            sub_type,
            ignore_equipped,
        } => {
            let ok = world.lua_script_remove_item(
                creature_id,
                item_type,
                count,
                sub_type,
                ignore_equipped,
            )?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::PlayerGetDepotChest {
            creature_id,
            depot_id,
            auto_create,
        } => {
            let result = world.lua_script_get_depot_chest(creature_id, depot_id, auto_create)?;
            if let Some(id) = result {
                set_mutation_item_result(id);
            }
            Ok(())
        }
        LuaMutation::PlayerGetDepotLocker {
            creature_id,
            depot_id,
        } => {
            let result = world.lua_script_get_depot_locker(creature_id, depot_id)?;
            if let Some(id) = result {
                set_mutation_item_result(id);
            }
            Ok(())
        }
        LuaMutation::PlayerGetInbox { creature_id } => {
            let result = world.lua_script_get_inbox(creature_id)?;
            if let Some(id) = result {
                set_mutation_item_result(id);
            }
            Ok(())
        }
        LuaMutation::ItemMoveTo {
            item_id,
            dest,
            flags,
        } => {
            let ok = world.lua_script_item_move_to(item_id, dest, flags)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::ItemRemove { item_id, count } => {
            let ok = world.lua_script_item_remove(item_id, count)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::ContainerAddItem {
            container_id,
            item_type,
            count,
            index,
            flags,
        } => {
            let result = world.lua_script_container_add_item(
                container_id,
                item_type,
                count,
                index,
                flags,
            )?;
            if let Some(id) = result {
                set_mutation_item_result(id);
            }
            Ok(())
        }
        LuaMutation::ItemSetActionId { item_id, action_id } => {
            world.lua_script_set_action_id(item_id, action_id)
        }
        LuaMutation::ItemSetUniqueId { item_id, unique_id } => {
            world.lua_script_set_unique_id(item_id, unique_id)
        }
        LuaMutation::ItemSetStoreItem { item_id, store } => {
            world.lua_script_set_store_item(item_id, store)
        }
        LuaMutation::ItemSetCustomAttribute {
            item_id,
            key,
            value,
        } => world.lua_script_set_custom_attribute(item_id, key, value),
        LuaMutation::PlayerFeed {
            creature_id,
            amount,
        } => world.lua_script_player_feed(creature_id, amount),
        LuaMutation::PlayerSendCancelMessage { creature_id, text } => {
            world.lua_script_player_send_cancel_message(creature_id, text)
        }
        LuaMutation::PlayerAddCondition { creature_id, spec } => {
            world.lua_script_player_add_condition(creature_id, spec)
        }
        LuaMutation::PlayerSetInFight {
            creature_id,
            in_fight,
        } => world.lua_script_player_set_in_fight(creature_id, in_fight),
        LuaMutation::PlayerRemoveCondition {
            creature_id,
            ctype,
            cond_id,
            sub_id,
        } => world.lua_script_player_remove_condition(creature_id, ctype, cond_id, sub_id),
        LuaMutation::SendChannelMessage {
            channel_id,
            speak_type,
            text,
        } => world.lua_script_send_channel_message(channel_id, speak_type, text),
        LuaMutation::PositionSendMagicEffect { x, y, z, effect } => {
            let pos = tfs_rust_common::Position { x, y, z };
            world.broadcast_magic_effect(pos, effect);
            Ok(())
        }
        LuaMutation::ItemDecay { item_id } => {
            // TFS `luaItemDecay` → `Item::startDecaying` → `Game::startDecay`.
            if let Some(id) = world.resolve_item_u64(item_id) {
                world.start_decay(id);
            }
            Ok(())
        }
        LuaMutation::ItemSetDecay {
            item_id,
            seconds,
            decay_to,
        } => {
            let ok = world
                .resolve_item_u64(item_id)
                .is_some_and(|id| world.set_item_decay(id, seconds, decay_to));
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::PlayerAddMana {
            creature_id,
            mana_change,
        } => world.lua_script_player_add_mana(creature_id, mana_change),
        LuaMutation::PlayerAddHealth {
            creature_id,
            health_change,
        } => world.lua_script_player_add_health(creature_id, health_change),
        LuaMutation::PlayerAddManaSpent {
            creature_id,
            amount,
        } => world.lua_script_player_add_mana_spent(creature_id, amount),
        LuaMutation::PlayerDrinkFluid { creature_id, life } => {
            world.drink_potion(creature_id, life)
        }
        LuaMutation::PlayerConjureFood { creature_id } => world.conjure_food(creature_id),
        LuaMutation::ItemTransform {
            item_id,
            new_type,
            sub_type,
        } => {
            let ok = world.lua_script_item_transform(item_id, new_type, sub_type)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::CombatExecute { request } => {
            // PC-3a: `combat:execute(creature, variant)` — synchronous AoE combat.
            // C++ reference: `luascript.cpp:13198` `luaCombatExecute` →
            // `Combat::doCombat` (`combat.cpp:683,737`). The Lua side resolved
            // area offsets + formula min/max; the core iterates tiles, checks
            // `throw_possible`, and applies damage per creature.
            world.combat_execute_from_lua(&request)
        }
        LuaMutation::ChallengeCreature {
            challenger_id,
            target_id,
        } => {
            let ok = world.lua_do_challenge_creature(challenger_id, target_id);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::CreateMonster {
            name,
            x,
            y,
            z,
            extended,
            force,
        } => {
            let result = world.lua_script_create_monster(&name, x, y, z, extended, force)?;
            if let Some(id) = result {
                set_mutation_item_result(id);
            }
            Ok(())
        }
        LuaMutation::SummonCreature { master_id, name } => {
            if let Some(id) = world.lua_script_summon_creature(master_id, &name) {
                set_mutation_item_result(id);
            }
            Ok(())
        }
        LuaMutation::TryBreakIllusionItem { creature_id } => {
            let broken = world.lua_script_try_break_illusion_item(creature_id);
            set_mutation_bool_result(broken);
            Ok(())
        }
        LuaMutation::StartRaid { name } => {
            let rv = world.schedule_raid_now(&name);
            set_mutation_i32_result(crate::raid_waves::raid_return_to_lua_i32(rv));
            Ok(())
        }
        LuaMutation::CreateNpc {
            name,
            x,
            y,
            z,
            force,
        } => {
            let result = world.lua_script_create_npc(&name, x, y, z, force)?;
            if let Some(id) = result {
                set_mutation_item_result(id);
            }
            Ok(())
        }
        LuaMutation::NpcSetMasterPos {
            npc_id,
            x,
            y,
            z,
            radius,
        } => {
            let ok = world.lua_script_npc_set_master_pos(npc_id, x, y, z, radius);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::SetGameState { state } => {
            world.lua_script_set_game_state(state);
            Ok(())
        }
        LuaMutation::GameReload { reload_type } => {
            crate::lua_lend::request_script_reload(reload_type);
            Ok(())
        }
        LuaMutation::PlayerSetSex { creature_id, sex } => {
            let ok = world.lua_script_player_set_sex(creature_id, sex);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::PartySetSharedExperience { party_id, enabled } => {
            let ok = world.lua_script_party_set_shared_experience(party_id, enabled);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::AddSummon {
            master_id,
            summon_id,
        } => {
            let ok = world.lua_script_add_summon(master_id, summon_id)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::RemoveSummon {
            master_id,
            summon_id,
        } => {
            let ok = world.lua_script_remove_summon(master_id, summon_id)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::SetMonsterOutfit {
            creature_id,
            monster_name,
            ticks_ms,
        } => {
            let ok = world.lua_script_set_monster_outfit(creature_id, &monster_name, ticks_ms)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::SetItemOutfit {
            creature_id,
            item_type,
            ticks_ms,
        } => {
            let ok = world.lua_script_set_item_outfit(creature_id, item_type, ticks_ms)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::AddDamageCondition {
            attacker_id,
            target_id,
            ctype,
            list,
            damage,
            period,
            rounds,
        } => {
            let ok = world.lua_script_add_damage_condition(
                attacker_id,
                target_id,
                ctype,
                list,
                damage,
                period,
                rounds,
            )?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::CreatureMoveToTile {
            creature_id,
            x,
            y,
            z,
            flags,
        } => {
            let ret = world.lua_script_creature_move_to_tile(creature_id, x, y, z, flags)?;
            set_mutation_bool_result(ret);
            Ok(())
        }
        LuaMutation::CreatureTeleport {
            creature_id,
            x,
            y,
            z,
            push_movement,
        } => {
            let ok = world.lua_script_creature_teleport(creature_id, x, y, z, push_movement)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::PlayerSendTextMessage {
            creature_id,
            msg_class,
            text,
        } => world.lua_script_player_send_text_message(creature_id, msg_class, text),
        LuaMutation::NpcSay { npc_id, text } => world.npc_lua_say_u64(npc_id, text.as_str()),
        LuaMutation::NpcSetFocus { npc_id, player_id } => {
            world.npc_lua_set_focus_u64(npc_id, player_id)
        }
        LuaMutation::PlayerBankDeposit {
            creature_id,
            amount,
        } => world.player_bank_deposit_u64(creature_id, amount),
        LuaMutation::PlayerBankWithdraw {
            creature_id,
            amount,
        } => world.player_bank_withdraw_u64(creature_id, amount),
        LuaMutation::PlayerRemoveMoney {
            creature_id,
            amount,
        } => {
            let ok = world.player_remove_money_u64(creature_id, amount);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::PlayerRemoveTotalMoney {
            creature_id,
            amount,
        } => {
            let ok = world.player_remove_total_money_u64(creature_id, amount);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::PlayerCanCarryMoney {
            creature_id,
            amount,
        } => {
            let ok = world.player_can_carry_money_u64(creature_id, amount);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::PlayerSetBankBalance {
            creature_id,
            balance,
        } => {
            let ok = world.player_set_bank_balance_u64(creature_id, balance);
            if ok {
                Ok(())
            } else {
                Err("player not found".into())
            }
        }
        LuaMutation::PlayerSetStamina {
            creature_id,
            minutes,
        } => {
            let ok = world.player_set_stamina_u64(creature_id, minutes);
            if ok {
                Ok(())
            } else {
                Err("player not found".into())
            }
        }
        LuaMutation::PlayerAddOutfit {
            creature_id,
            look_type,
            addons,
        } => {
            let ok = world.player_add_outfit_u64(creature_id, look_type, addons);
            if ok {
                Ok(())
            } else {
                Err("player not found".into())
            }
        }
        LuaMutation::PlayerRemoveOutfit {
            creature_id,
            look_type,
        } => match world.player_remove_outfit_u64(creature_id, look_type) {
            Some(removed) => {
                set_mutation_bool_result(removed);
                Ok(())
            }
            None => Err("player not found".into()),
        },
        LuaMutation::PlayerRemoveOutfitAddon {
            creature_id,
            look_type,
            addons,
        } => match world.player_remove_outfit_addon_u64(creature_id, look_type, addons) {
            Some(removed) => {
                set_mutation_bool_result(removed);
                Ok(())
            }
            None => Err("player not found".into()),
        },
        LuaMutation::PlayerSetPremiumEndsAt {
            creature_id,
            ends_at,
        } => {
            let ok = world.player_set_premium_ends_at_u64(creature_id, ends_at);
            if ok {
                Ok(())
            } else {
                Err("player not found".into())
            }
        }
        LuaMutation::PlayerSetStorageValue {
            creature_id,
            key,
            value,
        } => world.lua_script_player_set_storage(creature_id, key, value),
        LuaMutation::PlayerSetTown {
            creature_id,
            town_id,
        } => world.lua_script_player_set_town(creature_id, town_id),
        LuaMutation::SetWorldLight { level, color } => {
            let ok = world.set_world_light(level, color);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::ClearField {
            exclude_item_id,
            exclude_creature_id,
        } => {
            let w = world;
            let Some(item) = w.resolve_item_u64(exclude_item_id) else {
                return Ok(());
            };
            let exclude_cid = exclude_creature_id.and_then(|id| w.resolve_creature_u64(id));
            w.clear_field(item, exclude_cid);
            Ok(())
        }
        LuaMutation::PlayerAddSkillTries {
            creature_id,
            skill,
            tries,
        } => {
            let ok = world.lua_script_add_skill_tries(creature_id, skill, tries)?;
            if ok {
                set_mutation_bool_result(true);
            }
            Ok(())
        }
        LuaMutation::TileAddItem {
            x,
            y,
            z,
            item_type,
            count,
            flags,
        } => {
            let result = world.lua_script_tile_add_item(x, y, z, item_type, count, flags)?;
            if let Some(id) = result {
                set_mutation_item_result(id);
            }
            Ok(())
        }
        LuaMutation::GameCreateItem {
            item_type,
            count,
            position,
        } => {
            let result = world.lua_script_game_create_item(item_type, count, position)?;
            if let Some(id) = result {
                set_mutation_item_result(id);
            }
            Ok(())
        }
        LuaMutation::TargetCombatHealth {
            attacker_id,
            target_id,
            combat_type,
            damage_min,
            damage_max,
            effect,
        } => {
            let ok = world.lua_script_target_combat_health(
                attacker_id,
                target_id,
                combat_type,
                damage_min,
                damage_max,
                effect,
            )?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::PlayerSay {
            creature_id,
            text,
            speak_type,
        } => world.lua_script_player_say(creature_id, text, speak_type),
        LuaMutation::PlayerShowTextDialog {
            creature_id,
            item_type,
            text,
        } => world.lua_script_show_text_dialog(creature_id, item_type, text),
        LuaMutation::AddItemEx {
            item_id,
            dest,
            can_drop_on_map,
            index,
            flags,
        } => {
            let rv = world.lua_script_add_item_ex(item_id, dest, can_drop_on_map, index, flags)?;
            set_mutation_i32_result(rv);
            Ok(())
        }
        LuaMutation::GameCreateTile {
            x,
            y,
            z,
            is_dynamic,
        } => world.lua_script_game_create_tile(x, y, z, is_dynamic),
        LuaMutation::PlayerRegisterCreatureEvent {
            creature_id,
            name,
            register,
        } => {
            let ok =
                world.lua_script_player_register_creature_event(creature_id, name, register)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::PlayerSendOutfitWindow { creature_id } => {
            world.lua_script_send_outfit_window(creature_id)
        }
        LuaMutation::PlayerSetOutfit {
            creature_id,
            look_type,
            look_head,
            look_body,
            look_legs,
            look_feet,
            look_addons,
        } => world.lua_script_set_outfit(
            creature_id,
            look_type,
            look_head,
            look_body,
            look_legs,
            look_feet,
            look_addons,
        ),
        LuaMutation::PlayerSetVocation {
            creature_id,
            vocation_id,
        } => {
            let ok = world.lua_script_set_vocation(creature_id, vocation_id)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::PlayerSetDirection {
            creature_id,
            direction,
        } => {
            let ok = world.lua_script_set_direction(creature_id, direction)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::SaveServer => {
            world.lua_script_save_server();
            Ok(())
        }
        LuaMutation::PlayerSetGhostMode {
            creature_id,
            enabled,
        } => world.lua_script_set_ghost_mode(creature_id, enabled),
        LuaMutation::CreatureRemove { creature_id } => {
            world.lua_script_creature_remove(creature_id)
        }
        LuaMutation::HouseSetOwner { house_id, guid } => {
            world.lua_script_house_set_owner(house_id, guid);
            Ok(())
        }
        LuaMutation::HouseSetAccessList {
            house_id,
            list_id,
            text,
        } => {
            world.lua_script_house_set_access_list(house_id, list_id, text);
            Ok(())
        }
        LuaMutation::HouseKickPlayer {
            house_id,
            kicker_id,
            target_id,
        } => {
            let ok = world.lua_script_house_kick_player(house_id, kicker_id, target_id);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::HouseSave { house_id } => {
            let _ = house_id;
            Ok(())
        }
        LuaMutation::HouseStartTrade {
            house_id,
            player_id,
            partner_id,
        } => {
            let rv = world.lua_house_start_trade(house_id, player_id, partner_id);
            set_mutation_i32_result(rv);
            Ok(())
        }
        LuaMutation::PlayerSetEditHouse {
            creature_id,
            house_id,
            list_id,
        } => {
            let ok = world.lua_script_player_set_edit_house(creature_id, house_id, list_id);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::PlayerSendHouseWindow {
            creature_id,
            house_id,
            list_id,
        } => {
            let ok = world.lua_script_player_send_house_window(creature_id, house_id, list_id);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::OpenShopWindow {
            player_id,
            npc_id,
            items,
        } => {
            let Some(player) = world.resolve_creature_from_script(player_id) else {
                return Err("openShopWindow: player not found".into());
            };
            let Some(npc) = world.resolve_creature_from_script(npc_id) else {
                return Err("openShopWindow: npc not found".into());
            };
            let active = items
                .into_iter()
                .map(|item| crate::shop::ActiveShopItem {
                    item_id: item.item_id,
                    sub_type: item.sub_type,
                    buy_price: item.buy_price,
                    sell_price: item.sell_price,
                    name: item.name,
                    container_id: item.container_id,
                })
                .collect();
            world.player_open_shop(player, npc, active);
            Ok(())
        }
        LuaMutation::CloseShopWindow {
            player_id,
            npc_id,
            send_wire,
        } => {
            let Some(player) = world.resolve_creature_from_script(player_id) else {
                return Ok(());
            };
            if let Some(npc_u64) = npc_id {
                let merchant = world.player_shop_npc(player);
                let expected = world.resolve_creature_from_script(npc_u64);
                if merchant != expected {
                    return Ok(());
                }
            }
            world.player_close_shop(player, send_wire);
            Ok(())
        }
        LuaMutation::ToolUse { request } => {
            let ok = crate::tool_use::apply(world, &request);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::ConjureItem { request } => {
            let ok = crate::conjure::apply(world, &request);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::GameMapRemoveItem { x, y, z, item_type } => {
            let pos = tfs_rust_common::Position { x, y, z };
            let ok = world.game_remove_item_in_position(pos, item_type)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::GameMapTransformItem {
            x,
            y,
            z,
            from_type,
            to_type,
        } => {
            let pos = tfs_rust_common::Position { x, y, z };
            let ok = world.game_transform_item_in_position(pos, from_type, to_type)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::GameMapRemoveMovableItems { x, y, z } => {
            let pos = tfs_rust_common::Position { x, y, z };
            world.game_remove_items_in_position(pos)
        }
        LuaMutation::GameMapSetItemActionId {
            x,
            y,
            z,
            item_type,
            action_id,
        } => {
            let pos = tfs_rust_common::Position { x, y, z };
            let ok = world.game_set_map_item_action_id(pos, item_type, action_id)?;
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::GameSetGlobalStorage { key, value } => {
            world.set_global_storage(key, value);
            Ok(())
        }
        LuaMutation::TileRelocateTo {
            from_x,
            from_y,
            from_z,
            to_x,
            to_y,
            to_z,
        } => {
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
            let ok = world.tile_relocate_to(from, to);
            set_mutation_bool_result(ok);
            Ok(())
        }
        LuaMutation::RefreshMap => {
            let n = world.refresh_map();
            set_mutation_i32_result(n as i32);
            Ok(())
        }
    }
}

/// Register the mutation applier once at server startup.
pub fn register_lua_mutation_hooks() {
    tfs_rust_lua::register_lua_mutation_applier(apply_lua_mutation);
    tfs_rust_lua::register_lua_db_bridge(crate::lua_database::apply_lua_db);
}

/// Run `Monster:onSpawn` / EventCallback onSpawn after native spawn loot.
pub fn fire_on_monster_spawned(
    world: &mut GameWorld,
    cid: CreatureId,
    startup: bool,
    artificial: bool,
) {
    let pos = world
        .creatures
        .get(cid)
        .map(|k| k.position())
        .unwrap_or_default();
    crate::lua_lend::with_script_world(world, |events| {
        events.on_monster_spawned(cid, pos, startup, artificial);
    });
}

/// TFS `Events::eventPlayerOnMoveItem` after native queryAdd, before the transfer.
pub fn fire_on_player_move_item(
    world: &mut GameWorld,
    _player: CreatureId,
    item: ItemId,
    _count: u16,
    _from: Cylinder,
    to: Cylinder,
) -> ReturnValue {
    crate::player_move_policy::on_player_move_item(world, item, &to)
}

/// TFS `Events::eventPlayerOnItemMoved` after a successful transfer.
pub fn fire_on_player_item_moved(
    world: &mut GameWorld,
    _player: CreatureId,
    item: ItemId,
    _count: u16,
    _from: Cylinder,
    to: Cylinder,
) {
    crate::player_move_policy::on_player_item_moved(world, item, &to);
}

/// TFS `Events::eventPlayerOnReportBug`.
pub fn fire_on_player_report_bug(
    world: &mut GameWorld,
    player: CreatureId,
    message: &str,
    pos: Position,
    category: u8,
) {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_player_report_bug(player, message, pos, category);
    });
}

/// Run a creature login script with read context and mutation scope active.
pub fn fire_on_login(world: &mut GameWorld, cid: CreatureId) {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_login(cid);
    });
}

/// TFS `GlobalEvents::startup` (`globalevent.cpp`).
pub fn fire_on_startup(world: &mut GameWorld) {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_startup();
    });
}

/// TFS `GlobalEvents::execute(GLOBALEVENT_SHUTDOWN)` (`globalevent.cpp`).
pub fn fire_on_shutdown(world: &mut GameWorld) {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_shutdown();
    });
}

/// TFS `Game::checkPlayersRecord` → `GLOBALEVENT_RECORD` (`game.cpp`).
pub fn fire_on_record(world: &mut GameWorld, current: u32, old: u32) {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_record(current, old);
    });
}

/// After a successful spawn: `players_online` row + `Game::checkPlayersRecord`.
pub fn after_player_online(world: &mut GameWorld, guid: u32) {
    let db = world.db.clone();
    let _ = crate::io_runtime::spawn_io(async move {
        if let Err(e) = tfs_rust_db::insert_player_online(&db, guid).await {
            tracing::warn!(error = %e, guid, "players_online insert failed");
        }
    });
    let current = world.player_by_guid.len() as u32;
    if current <= world.players_record {
        return;
    }
    let old = world.players_record;
    world.players_record = current;
    let db = world.db.clone();
    let _ = crate::io_runtime::spawn_io(async move {
        if let Err(e) = tfs_rust_db::save_players_record(&db, current).await {
            tracing::warn!(error = %e, current, "players_record save failed");
        }
    });
    fire_on_record(world, current, old);
}

/// Execute a fired `addEvent` timer callback with read context and mutation scope.
///
/// C++ reference: `LuaEnvironment::executeTimerEvent` (`luascript.cpp:18238`).
/// Called from the game loop when `GameCommand::LuaCallback { event_id }` arrives.
pub fn fire_on_timer_event(world: &mut GameWorld, event_id: u64) {
    crate::lua_lend::with_script_world(world, |events| {
        events.execute_timer_event(event_id);
    });
}

/// CH-6: Dispatch a talkaction with read context and mutation scope active.
///
/// C++ reference: `talkaction.cpp:84-134` `TalkActions::playerSaySpell` →
/// `TalkAction::executeSay`. The `onSay` Lua callback may trigger mutations
/// (`addItem`, `sendMagicEffect`, …) so the mutation scope must be active.
pub fn fire_talkaction(world: &mut GameWorld, cid: CreatureId, text: &str) -> TalkActionResult {
    crate::lua_lend::with_script_world(world, |events| {
        let result = events.dispatch_talkaction(text, cid);
        tracing::debug!(?cid, text, ?result, "fire_talkaction result");
        result
    })
}

/// `Channel.canJoin`. False denies the join. No hook allows it.
pub fn fire_channel_can_join(world: &mut GameWorld, channel_id: u16, cid: CreatureId) -> bool {
    crate::lua_lend::with_script_world(world, |events| events.channel_can_join(channel_id, cid))
}

/// `Channel.onJoin` after the player is a member.
pub fn fire_channel_on_join(world: &mut GameWorld, channel_id: u16, cid: CreatureId) {
    crate::lua_lend::with_script_world(world, |events| {
        events.channel_on_join(channel_id, cid);
    });
}

/// `Channel.onLeave` while the player is still a member.
pub fn fire_channel_on_leave(world: &mut GameWorld, channel_id: u16, cid: CreatureId) {
    crate::lua_lend::with_script_world(world, |events| {
        events.channel_on_leave(channel_id, cid);
    });
}

/// `Channel.onSpeak`. Cancel drops the line; Retype replaces the speak type.
pub fn fire_channel_on_speak(
    world: &mut GameWorld,
    channel_id: u16,
    cid: CreatureId,
    speak_type: u8,
    message: &str,
) -> ChannelSpeakResult {
    crate::lua_lend::with_script_world(world, |events| {
        events.channel_on_speak(channel_id, cid, speak_type, message)
    })
}

/// PC-3a: Dispatch a spell's `onCastSpell` Lua callback with read context and
/// mutation scope active.
///
/// C++ reference: `InstantSpell::castSpell` → `LuaEnvironment::callLuaFunction`
/// (`spells.cpp` / `luascript.cpp:363`). The callback may trigger mutations
/// (`combat:execute`, `sendMagicEffect`, …) so the mutation scope must be active.
/// Returns `true` if the callback was found and returned `true`.
pub fn fire_on_cast_spell(
    world: &mut GameWorld,
    spell_words: &str,
    cid: CreatureId,
    need_direction: bool,
    has_param: bool,
    param: &str,
) -> bool {
    // 7.72 haste spells run natively (`magic.cc` `MagicGoStrength`).
    if let Some(ok) = world.cast_go_strength_spell_772(spell_words, cid) {
        return ok;
    }
    if let Some(ok) = crate::native_spell_combat::try_native_instant_cast(
        world,
        spell_words,
        cid,
        need_direction,
        has_param,
        param,
    ) {
        return ok;
    }
    crate::lua_lend::with_script_world(world, |events| {
        events.dispatch_on_cast_spell(spell_words, cid, need_direction, has_param, param)
    })
}

/// PC-3a Gap 6: Fire a rune script callback (`rune:{id}`).
pub fn fire_on_cast_rune(
    world: &mut GameWorld,
    rune_id: u16,
    cid: CreatureId,
    target_creature: Option<CreatureId>,
    target_pos: Option<(u16, u16, u8)>,
) -> bool {
    if let Some(ok) = crate::native_spell_combat::try_native_rune_cast(
        world,
        rune_id,
        cid,
        target_creature,
        target_pos,
    ) {
        return ok;
    }
    crate::lua_lend::with_script_world(world, |events| {
        events.dispatch_on_cast_rune(rune_id, cid, target_creature, target_pos)
    })
}

/// TFS `Game::playerUseItem` / `playerUseItemEx` — hotkey uses send `(0xFFFF, 0, 0)`.
#[inline]
pub fn is_hotkey_use_position(pos: tfs_rust_common::Position) -> bool {
    pos.x == 0xFFFF && pos.y == 0 && pos.z == 0
}

/// TFS `Action::executeUse` — fire Lua `onUse` if registered for this item.
///
/// Returns `true` when Lua handled the use (skip native container/teleport).
/// `is_hotkey` is the 6th Lua arg (`callFunction(6)`).
#[allow(clippy::too_many_arguments)]
pub fn fire_on_use_action(
    world: &mut GameWorld,
    player: CreatureId,
    item: ItemId,
    from: tfs_rust_common::Position,
    target_item: Option<ItemId>,
    target_creature: Option<CreatureId>,
    to: tfs_rust_common::Position,
    is_hotkey: bool,
) -> bool {
    if crate::doors::try_use(world, player, item, target_item, to) {
        return true;
    }
    let (item_type, action_id, unique_id) = world
        .items
        .get(item)
        .map(|i| (i.item_type, i.action_id(), i.unique_id()))
        .unwrap_or((0, 0, 0));
    if !world.events.has_use_action(item_type, action_id, unique_id) {
        return false;
    }
    crate::lua_lend::with_script_world(world, |events| {
        events.dispatch_on_use_action(
            player,
            item,
            item_type,
            action_id,
            unique_id,
            from,
            target_item,
            target_creature,
            to,
            is_hotkey,
        )
    })
}

/// TFS `MoveEvents::onCreatureMove` StepOut/StepIn — fire with mutation + ScriptContext.
///
/// C++ reference: `tile.cpp` `postRemoveNotification` / `postAddNotification` →
/// `MoveEvents::onCreatureMove` → `MoveEvent::executeStep`. Revscripts like
/// `closing_doors.lua` call `Tile()`, `item:transform`, `doRelocate` — all need the
/// same scope as `fire_on_use_action`. Called from `move_creature_on_map` after the
/// creature has left `from` and landed on `to` so `getCreatureCount()` sees leavers gone.
pub(crate) fn fire_creature_step_events(
    world: &mut GameWorld,
    cid: CreatureId,
    from: tfs_rust_common::Position,
    to: tfs_rust_common::Position,
    step_out_items: &[TileMoveEventItem],
    step_in_items: &[TileMoveEventItem],
) {
    crate::stepping_tiles::on_creature_step(world, cid, from, to, step_out_items, step_in_items);
    crate::doors::on_creature_step(world, cid, from, step_out_items, step_in_items);
    crate::aid_move_events::on_creature_step(world, cid, from, to, step_out_items, step_in_items);

    let step_out_lua: Vec<TileMoveEventItem> = step_out_items
        .iter()
        .copied()
        .filter(|item| {
            if world
                .aid_move_handlers
                .is_native(MoveEventKind::StepOut, item.action_id)
            {
                return false;
            }
            world.events.has_creature_move_event(
                false,
                item.item_type,
                item.action_id,
                item.unique_id,
            )
        })
        .collect();
    let step_in_lua: Vec<TileMoveEventItem> = step_in_items
        .iter()
        .copied()
        .filter(|item| {
            if world
                .aid_move_handlers
                .is_native(MoveEventKind::StepIn, item.action_id)
            {
                return false;
            }
            world.events.has_creature_move_event(
                true,
                item.item_type,
                item.action_id,
                item.unique_id,
            )
        })
        .collect();
    if step_out_lua.is_empty() && step_in_lua.is_empty() {
        return;
    }

    crate::lua_lend::with_script_world(world, |events| {
        // C++ `getLastPosition()` for executeStep — tile we left (`from`).
        let last_pos = from;
        for item in &step_out_lua {
            let _ = events.on_step_out(
                Some(cid),
                item.item_id,
                item.item_type,
                item.action_id,
                item.unique_id,
                from,
                last_pos,
            );
        }
        for item in &step_in_lua {
            let _ = events.on_step_in(
                Some(cid),
                item.item_id,
                item.item_type,
                item.action_id,
                item.unique_id,
                to,
                last_pos,
            );
        }
    });
}

/// TFS `MoveEvents::onItemMove` — fire AddItem/RemoveItem after the tile change.
///
/// C++ reference: `tile.cpp` `postAddNotification` (`LINK_OWNER`) /
/// `postRemoveNotification` → `MoveEvents::onItemMove` → `executeAddRemItem`.
/// Pack scripts (`premium_bridge.lua`) call `doRelocate` / `Tile()` — same
/// mutation + ScriptContext nest as `fire_creature_step_events`.
pub(crate) fn fire_item_move_events(
    world: &mut GameWorld,
    item: ItemId,
    pos: tfs_rust_common::Position,
    is_add: bool,
) {
    let (item_type, action_id, unique_id) = world
        .items
        .get(item)
        .map(|i| (i.item_type, i.action_id(), i.unique_id()))
        .unwrap_or((0, 0, 0));
    let tile_items = world.tile_move_event_items(pos);
    if is_add {
        crate::aid_move_events::on_item_move_add(world, item, pos, &tile_items);
    }
    if !crate::aid_move_events::item_move_needs_lua(
        &world.aid_move_handlers,
        item,
        action_id,
        is_add,
        &tile_items,
    ) {
        return;
    }
    crate::lua_lend::with_script_world(world, |events| {
        events.on_item_move(
            item,
            item_type,
            action_id,
            unique_id,
            pos,
            is_add,
            &tile_items,
        );
    });
}

/// TFS `Weapon::executeUseWeapon` — fire `onUseWeapon(player, variant[, hit])`.
pub fn fire_on_use_weapon(
    world: &mut GameWorld,
    item_id: u16,
    cid: CreatureId,
    target_creature: Option<CreatureId>,
    target_pos: Option<(u16, u16, u8)>,
    hit: bool,
) -> bool {
    crate::lua_lend::with_script_world(world, |events| {
        events.dispatch_on_use_weapon(item_id, cid, target_creature, target_pos, hit)
    })
}

/// TFS `Events::eventPlayerOnInventoryUpdate` with read/mutation scope for userdata.
pub fn fire_on_player_inventory_update(
    world: &mut GameWorld,
    player: CreatureId,
    item: ItemId,
    slot: u8,
    equip: bool,
) {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_player_inventory_update(player, item, slot, equip);
    });
}

/// TFS `MoveEvents::onPlayerEquip` with `isCheck == true` — `player.cpp` `queryAdd`.
pub fn fire_on_player_equip_check(
    world: &mut GameWorld,
    player: CreatureId,
    item: ItemId,
    slot: u8,
) -> ReturnValue {
    let item_type = world.items.get(item).map(|i| i.item_type).unwrap_or(0);
    let player_level = player_level_u32(world, player);
    crate::lua_lend::with_script_world(world, |events| {
        events.on_player_equip_check(player, item, item_type, slot, player_level)
    })
}

/// TFS `MoveEvents::onPlayerEquip` — `postAddNotification`.
pub fn fire_on_player_equip(world: &mut GameWorld, player: CreatureId, item: ItemId, slot: u8) {
    let item_type = world.items.get(item).map(|i| i.item_type).unwrap_or(0);
    let player_level = player_level_u32(world, player);
    crate::lua_lend::with_script_world(world, |events| {
        events.on_player_equip(player, item, item_type, slot, player_level);
    });
    // Native `MoveEvent::EquipItem` abilities — `movement.cpp` (speed/skills/stats).
    // XML `function="onEquipItem"` is a C++ builtin, not the Lua stub we register.
    world.apply_equip_item_abilities(player, item, slot);
}

/// TFS `MoveEvents::onPlayerDeEquip` — `postRemoveNotification`.
pub fn fire_on_player_deequip(world: &mut GameWorld, player: CreatureId, item: ItemId, slot: u8) {
    let item_type = world.items.get(item).map(|i| i.item_type).unwrap_or(0);
    let player_level = player_level_u32(world, player);
    // Native deequip abilities first — needs `inventoryAbilities` still true
    // (`DeEquipItem` clears the flag itself; `clear_inventory_ability_on_deequip` is redundant).
    world.remove_equip_item_abilities(player, item, slot);
    crate::lua_lend::with_script_world(world, |events| {
        events.on_player_deequip(player, item, item_type, slot, player_level);
    });
}

fn player_level_u32(world: &GameWorld, player: CreatureId) -> u32 {
    world
        .creatures
        .get(player)
        .and_then(|c| match c {
            crate::creature::CreatureKind::Player(p) => Some(p.level.max(0) as u32),
            _ => None,
        })
        .unwrap_or(0)
}

/// NPC-7: fire `onAppear` for a registered lifecycle callback.
pub fn fire_npc_appear(
    world: &mut GameWorld,
    npc: CreatureId,
    callback: tfs_rust_content::npcs::NpcCallbackId,
) {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_npc_appear(npc, callback);
    });
}

/// NPC-7: fire `onDisappear`.
pub fn fire_npc_disappear(
    world: &mut GameWorld,
    npc: CreatureId,
    callback: tfs_rust_content::npcs::NpcCallbackId,
) {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_npc_disappear(npc, callback);
    });
}

/// NPC-7: fire `onMove`.
pub fn fire_npc_move(
    world: &mut GameWorld,
    npc: CreatureId,
    callback: tfs_rust_content::npcs::NpcCallbackId,
    from: tfs_rust_common::Position,
    to: tfs_rust_common::Position,
) {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_npc_move(npc, callback, from, to);
    });
}

/// NPC-7: fire custom `onSay` lifecycle callback.
pub fn fire_npc_say(
    world: &mut GameWorld,
    npc: CreatureId,
    callback: tfs_rust_content::npcs::NpcCallbackId,
    speaker: CreatureId,
    text: &str,
) {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_npc_say(npc, callback, speaker, text);
    });
}

/// NPC-7: fire `onThink` only when a callback id is registered on the definition.
pub fn fire_npc_think(
    world: &mut GameWorld,
    npc: CreatureId,
    callback: tfs_rust_content::npcs::NpcCallbackId,
    interval_ms: u32,
) {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_npc_think(npc, callback, interval_ms);
    });
}

/// NPC-7: evaluate a custom dialogue predicate (read-only by contract).
pub fn fire_npc_custom_predicate(
    world: &mut GameWorld,
    npc: CreatureId,
    player: CreatureId,
    callback: tfs_rust_content::npcs::NpcCallbackId,
) -> bool {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_npc_custom_predicate(npc, player, callback)
    })
}

/// NPC-7: run a custom dialogue action with immediate mutation scope.
pub fn fire_npc_custom_action(
    world: &mut GameWorld,
    npc: CreatureId,
    player: CreatureId,
    callback: tfs_rust_content::npcs::NpcCallbackId,
) -> bool {
    crate::lua_lend::with_script_world(world, |events| {
        events.on_npc_custom_action(npc, player, callback)
    })
}

#[cfg(test)]
mod tests {
    use super::is_hotkey_use_position;
    use tfs_rust_common::Position;

    #[test]
    fn hotkey_use_position_is_ffff_0_0() {
        assert!(is_hotkey_use_position(Position::new(0xFFFF, 0, 0)));
        assert!(!is_hotkey_use_position(Position::new(0xFFFF, 1, 0)));
        assert!(!is_hotkey_use_position(Position::new(100, 100, 7)));
    }
}
