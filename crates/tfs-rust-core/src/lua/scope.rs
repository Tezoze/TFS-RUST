//! Scoped Lua script execution: the world is lent to scripts as a read context and as a
//! [`tfs_rust_lua::ScriptHost`] for their writes.
//!
//! C++ reference: `LuaScriptInterface::executeTimer` / creature event dispatch — single game thread.

use crate::chat::hooks::ChannelSpeakResult;
use crate::cylinder::Cylinder;
use crate::event_dispatcher::TalkActionResult;
use crate::game_world::{GameWorld, TileMoveEventItem};
use crate::ids::{CreatureId, ItemId};
use crate::return_value::ReturnValue;
use tfs_rust_common::Position;
use tfs_rust_lua::{self, MoveEventKind};

/// Register the Lua database bridge once at server startup. Script writes need no
/// registration: `GameWorld` is lent to scripts as a [`tfs_rust_lua::ScriptHost`]
/// (`lua/script_host.rs`).
pub fn register_lua_mutation_hooks() {
    tfs_rust_lua::register_lua_db_bridge(crate::lua::database::apply_lua_db);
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
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::player::move_policy::on_player_move_item(world, item, &to)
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
    crate::player::move_policy::on_player_item_moved(world, item, &to);
}

/// TFS `Events::eventPlayerOnReportBug`.
pub fn fire_on_player_report_bug(
    world: &mut GameWorld,
    player: CreatureId,
    message: &str,
    pos: Position,
    category: u8,
) {
    crate::lua::lend::with_script_world(world, |events| {
        events.on_player_report_bug(player, message, pos, category);
    });
}

/// Run a creature login script with read context and mutation scope active.
pub fn fire_on_login(world: &mut GameWorld, cid: CreatureId) {
    crate::lua::lend::with_script_world(world, |events| {
        events.on_login(cid);
    });
}

/// TFS `GlobalEvents::startup` (`globalevent.cpp`).
pub fn fire_on_startup(world: &mut GameWorld) {
    crate::lua::lend::with_script_world(world, |events| {
        events.on_startup();
    });
}

/// TFS `GlobalEvents::execute(GLOBALEVENT_SHUTDOWN)` (`globalevent.cpp`).
pub fn fire_on_shutdown(world: &mut GameWorld) {
    crate::lua::lend::with_script_world(world, |events| {
        events.on_shutdown();
    });
}

/// TFS `Game::checkPlayersRecord` → `GLOBALEVENT_RECORD` (`game.cpp`).
pub fn fire_on_record(world: &mut GameWorld, current: u32, old: u32) {
    crate::lua::lend::with_script_world(world, |events| {
        events.on_record(current, old);
    });
}

/// After a successful spawn: `players_online` row + `Game::checkPlayersRecord`.
pub fn after_player_online(world: &mut GameWorld, guid: u32) {
    let db = world.db.clone();
    crate::persistence::db_writer::submit(async move {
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
    crate::persistence::db_writer::submit(async move {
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
    crate::lua::lend::with_script_world(world, |events| {
        events.execute_timer_event(event_id);
    });
}

/// CH-6: Dispatch a talkaction with read context and mutation scope active.
///
/// C++ reference: `talkaction.cpp:84-134` `TalkActions::playerSaySpell` →
/// `TalkAction::executeSay`. The `onSay` Lua callback may trigger mutations
/// (`addItem`, `sendMagicEffect`, …) so the mutation scope must be active.
pub fn fire_talkaction(world: &mut GameWorld, cid: CreatureId, text: &str) -> TalkActionResult {
    crate::lua::lend::with_script_world(world, |events| {
        let result = events.dispatch_talkaction(text, cid);
        tracing::debug!(?cid, text, ?result, "fire_talkaction result");
        result
    })
}

/// `Channel.canJoin`. False denies the join. No hook allows it.
pub fn fire_channel_can_join(world: &mut GameWorld, channel_id: u16, cid: CreatureId) -> bool {
    crate::lua::lend::with_script_world(world, |events| events.channel_can_join(channel_id, cid))
}

/// `Channel.onJoin` after the player is a member.
pub fn fire_channel_on_join(world: &mut GameWorld, channel_id: u16, cid: CreatureId) {
    crate::lua::lend::with_script_world(world, |events| {
        events.channel_on_join(channel_id, cid);
    });
}

/// `Channel.onLeave` while the player is still a member.
pub fn fire_channel_on_leave(world: &mut GameWorld, channel_id: u16, cid: CreatureId) {
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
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
    // 7.72 Heal Friend runs natively (`magic.cc` `HealFriend`).
    if let Some(ok) = world.cast_heal_friend_spell_772(spell_words, cid, param) {
        return ok;
    }
    // 7.72 Challenge runs natively (`magic.cc` `Challenge`).
    if let Some(ok) = world.cast_challenge_spell_772(spell_words, cid) {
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
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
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
    // 7.72 `Use` hands a `USEEVENT` object to its `moveuse.dat` rules (`operate.cc:2570-2575`,
    // `UseObject` / `UseObjects`, `moveuse.cc:2213-2260`). A script bound to the object's
    // action or unique id (a custom quest script) still goes first.
    let bound_script =
        (action_id != 0 || unique_id != 0) && world.events.has_use_action(0, action_id, unique_id);
    if !bound_script {
        let target = match (target_creature, target_item) {
            (Some(c), _) => Some(crate::moveuse::MoveUseThing::Creature(c)),
            (None, Some(t)) if t != item => Some(crate::moveuse::MoveUseThing::Item(t)),
            _ => None,
        };
        if let Some(handled) = crate::moveuse::try_use_event(world, player, item, target) {
            return handled;
        }
    }
    if !world.events.has_use_action(item_type, action_id, unique_id) {
        return false;
    }
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::doors::on_creature_step(world, cid, from, step_in_items);
    // 772 `Move` ends with `CollisionEvent(Obj, Con)` (`operate.cc:1455`).
    if world.creatures.get(cid).is_some_and(|k| k.position() == to) {
        world.mu_collision_event(crate::moveuse::MoveUseThing::Creature(cid), to);
    }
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

    crate::lua::lend::with_script_world(world, |events| {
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
    // Item-id registrations (`onAddItem:id(...)`) need Lua too, not only action ids without
    // a native handler. The 7.72 collision rules themselves are item rules
    // ([`GameWorld::item_collision_772`]).
    let item_id_event = world
        .events
        .has_item_id_move_event(is_add, false, item_type, action_id, unique_id)
        || tile_items.iter().any(|s| {
            s.item_id != item
                && world.events.has_item_id_move_event(
                    is_add,
                    true,
                    s.item_type,
                    s.action_id,
                    s.unique_id,
                )
        });
    if !item_id_event
        && !crate::aid_move_events::item_move_needs_lua(
            &world.aid_move_handlers,
            item,
            action_id,
            is_add,
            &tile_items,
        )
    {
        return;
    }
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
        events.on_player_equip_check(player, item, item_type, slot, player_level)
    })
}

/// TFS `MoveEvents::onPlayerEquip` — `postAddNotification`.
pub fn fire_on_player_equip(world: &mut GameWorld, player: CreatureId, item: ItemId, slot: u8) {
    let item_type = world.items.get(item).map(|i| i.item_type).unwrap_or(0);
    let player_level = player_level_u32(world, player);
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
        events.on_npc_appear(npc, callback);
    });
}

/// NPC-7: fire `onDisappear`.
pub fn fire_npc_disappear(
    world: &mut GameWorld,
    npc: CreatureId,
    callback: tfs_rust_content::npcs::NpcCallbackId,
) {
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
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
    crate::lua::lend::with_script_world(world, |events| {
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
