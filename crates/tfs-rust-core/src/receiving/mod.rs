//! Client game packet router: 772 `ReceiveData` (`receiving.cc`) turns one decoded
//! packet into a world action. The beat loop, batching and connection bookkeeping
//! stay in [`crate::game_loop`].

mod gate;
#[cfg(test)]
mod logout_tests;
mod objects;
mod walk;

use std::collections::VecDeque;
use std::time::Instant;

use tfs_rust_common::{ConnId, GameCommand, GamePacket};
use tfs_rust_net::GameCmdTx;
use tokio::sync::mpsc::Receiver;
use tracing::trace;

use crate::game_world::GameWorld;
use crate::script_events::creature_arg;
use tfs_rust_common::PlayerGuid;
use tfs_rust_common::script_event::{CallbackKind, CreatureHook, EventArg};

/// Game-thread pending commands with receive Instant (OBS-1 command age).
pub(crate) type PendingQueue = VecDeque<(Instant, GameCommand)>;

#[inline]
pub(crate) fn pending_push(pending: &mut PendingQueue, cmd: GameCommand) {
    pending.push_back((Instant::now(), cmd));
}

/// Quit closes the socket in this call on every client.
/// 772 `ProcessConnections` waited until the next round (`connections.cc:44-49`).
/// The body and its poff stay for `ProcessCreatures` (`crmain.cc:1113-1125`).
pub(crate) struct ImmediateLogout {
    pub(crate) stop_fight: bool,
}

pub(crate) fn handle_game_packet(
    world: &mut GameWorld,
    conn_id: ConnId,
    packet: GamePacket,
    game_rx: &mut Receiver<GameCommand>,
    cmd_tx: &GameCmdTx,
    pending: &mut PendingQueue,
    immediate_logout: &mut Option<ImmediateLogout>,
) {
    let now = Instant::now();
    if !gate::command_allowed(world, conn_id, &packet) {
        return;
    }
    match packet {
        GamePacket::EnterGame => {}
        GamePacket::Ping => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_receive_ping(conn_id, cid, now);
            }
        }
        GamePacket::PingBack => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_receive_ping_back(conn_id, cid);
            }
        }
        GamePacket::ExtendedOpcode { opcode, buffer } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                let args = [
                    creature_arg(cid),
                    EventArg::int(opcode),
                    EventArg::Text(buffer),
                ];
                world.run_creature_hook(CreatureHook::ExtendedOpcode, cid, &args);
            }
        }
        GamePacket::Move(dir) => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_move_request(conn_id, cid, dir, now);
            }
        }
        GamePacket::AutoWalk { path } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_auto_walk_path(conn_id, cid, path, now);
            }
        }
        GamePacket::Turn(dir) => {
            // 7.72 `CRotate` (`receiving.cc:213-231`): queued like any other ToDo entry.
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_turn_request(cid, dir, now);
            }
        }
        GamePacket::StopAutoWalk => {
            walk::stop_auto_walk(world, conn_id, now, game_rx, cmd_tx, pending);
        }
        GamePacket::Attack {
            creature_id,
            sequence,
        } => {
            world.sessions.attack_sequence.insert(conn_id, sequence);
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                // 772 `CAttack(Follow=false)` — `receiving.cc:1133-1155`.
                world.player_set_attack_dest(conn_id, cid, creature_id, false);
            }
        }
        GamePacket::Follow {
            creature_id,
            sequence,
        } => {
            world.sessions.attack_sequence.insert(conn_id, sequence);
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                // 772 `CAttack(Follow=true)` — `receiving.cc:1133-1155`.
                world.player_set_attack_dest(conn_id, cid, creature_id, true);
            }
        }
        GamePacket::CancelAttackAndFollow => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                // 772 `CCancelAttack` — `SetAttackDest(0)` + `ToDoStop` (`receiving.cc`,
                // `cract.cc:1002-1008`). 1098 defers to Phase 2.
                world.player_cancel_attack_and_follow(conn_id, cid);
            }
        }
        GamePacket::FightModes {
            raw_fight_mode,
            raw_chase_mode,
            raw_secure_mode,
            ..
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                // 772 `0xA7` `FIGHT_MODES` — `SetAttackMode` + `SetChaseMode` + `SetSecureMode`
                // (`crcombat.cc:325-355`). PC-4 wires all three setters; the attack-mode change
                // applies `DelayAttack(2000)` (`crcombat.cc:334`).
                world.player_set_fight_modes(cid, raw_fight_mode, raw_chase_mode, raw_secure_mode);
            }
        }
        GamePacket::Throw(payload) => objects::throw(world, conn_id, payload),
        GamePacket::UseItem(payload) => objects::use_item(world, conn_id, payload),
        GamePacket::UseItemEx(payload) => objects::use_item_ex(world, conn_id, payload),
        GamePacket::UseWithCreature {
            from_pos,
            sprite_id,
            from_stack_pos,
            creature_id: target_wire,
        } => objects::use_with_creature(
            world,
            conn_id,
            from_pos,
            sprite_id,
            from_stack_pos,
            target_wire,
        ),
        GamePacket::RotateItem {
            pos,
            sprite_id,
            stack_pos,
        } => objects::rotate_item(world, conn_id, pos, sprite_id, stack_pos),
        GamePacket::CloseContainer { cid: client_cid } => {
            if let Some(creature_id) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_close_container(conn_id, creature_id, client_cid);
            }
        }
        GamePacket::UpArrowContainer { cid: client_cid } => {
            if let Some(creature_id) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_up_container(conn_id, creature_id, client_cid);
            }
        }
        GamePacket::UpdateContainer { cid: client_cid } => {
            if let Some(creature_id) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_update_container(conn_id, creature_id, client_cid);
            }
        }
        GamePacket::SeekInContainer {
            cid: client_cid,
            index,
        } => {
            if let Some(creature_id) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_seek_in_container(conn_id, creature_id, client_cid, index);
            }
        }
        GamePacket::BrowseField { pos } => {
            if let Some(creature_id) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_browse_field(conn_id, creature_id, pos);
            }
        }
        GamePacket::EquipObject { sprite_id } => {
            if let Some(creature_id) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_quick_equip(conn_id, creature_id, sprite_id);
            }
        }
        GamePacket::LookAt { pos, stack_pos } => {
            if let Some(creature_id) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_look_at(conn_id, creature_id, pos, stack_pos);
            }
        }
        GamePacket::Logout => {
            // `CQuitGame` → `Logout(0, true)` (`receiving.cc:81-91`). Close in this call
            // on every version so the client does not drop after the poof.
            if world.sessions.dead.contains(&conn_id)
                || world.sessions.logout_at_round.contains_key(&conn_id)
            {
                world.schedule_connection_logout(conn_id, 0, true, false);
            } else if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                if world.player_logout_allowed(conn_id, cid, false) {
                    // `CQuitGame`: an accepted quit drops the queued actions before
                    // `Logout(0, true)` (`receiving.c:1537`), so no step runs before removal.
                    world.creature_todo_clear(cid);
                    *immediate_logout = Some(ImmediateLogout { stop_fight: true });
                }
            } else {
                *immediate_logout = Some(ImmediateLogout { stop_fight: true });
            }
        }
        GamePacket::Say(payload) => {
            // 772 `CTalk` — `receiving.cc:901-903`: enqueue `TDTalk` + `ToDoStart`.
            // `player_say` (spells / RecordTalk / SendTalk) runs in `Execute`.
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_request_say(
                    cid,
                    payload.speak_class,
                    payload.channel_id,
                    &payload.receiver,
                    &payload.text,
                );
            }
        }
        GamePacket::RequestChannels => {
            // CH-4: `Game::playerRequestChannels` — `game.cpp:3490-3502`.
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_request_channels(conn_id, cid);
            }
        }
        GamePacket::RequestOutfit => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_request_outfit(conn_id, cid);
            }
        }
        GamePacket::SetOutfit(payload) => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_change_outfit(conn_id, cid, payload);
            }
        }
        GamePacket::ToggleMount { mount } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_toggle_mount(cid, mount);
            }
        }
        GamePacket::ModalWindowAnswer {
            window_id,
            button,
            choice,
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_answer_modal_window(cid, window_id, button, choice);
            }
        }
        GamePacket::StoreOpen { category } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_open_store(cid, category);
            }
        }
        GamePacket::StoreBrowse { category } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_browse_store(cid, &category);
            }
        }
        GamePacket::StoreBuy { offer, new_name } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_buy_in_store(cid, offer, new_name);
            }
        }
        GamePacket::StoreHistory { page, per_page } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_read_coin_history(cid, page, per_page);
            }
        }
        GamePacket::GiftCoins { name, amount } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_gift_coins(cid, name, amount);
            }
        }
        GamePacket::MarketLeave => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_leave_market(cid);
            }
        }
        GamePacket::MarketBrowse { browse_id } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_browse_market(cid, browse_id);
            }
        }
        GamePacket::MarketCreateOffer {
            offer_type,
            sprite_id,
            amount,
            price,
            anonymous,
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_create_market_offer(
                    cid, offer_type, sprite_id, amount, price, anonymous,
                );
            }
        }
        GamePacket::MarketCancelOffer { timestamp, counter } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_cancel_market_offer(cid, timestamp, counter);
            }
        }
        GamePacket::MarketAcceptOffer {
            timestamp,
            counter,
            amount,
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_accept_market_offer(cid, timestamp, counter, amount);
            }
        }
        GamePacket::OpenChannel { channel_id } => {
            // CH-4: `Game::playerOpenChannel` — `game.cpp:3490-3502`.
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_open_channel(conn_id, cid, channel_id);
            }
        }
        GamePacket::CloseChannel { channel_id } => {
            // CH-4: `Game::playerCloseChannel` — `game.cpp:3490-3502`.
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_close_channel(cid, channel_id);
            }
        }
        GamePacket::OpenPrivateChannel { receiver } => {
            // CH-4: `Game::playerOpenPrivateChannel` — `game.cpp:3490-3502`.
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_open_private_channel(conn_id, cid, &receiver);
            }
        }
        GamePacket::CreatePrivateChannel => {
            // CH-4: `Game::playerCreatePrivateChannel` — `game.cpp:2023`.
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_create_private_channel(conn_id, cid);
            }
        }
        GamePacket::ChannelInvite { name } => {
            // CH-4: `Game::playerChannelInvite` — `chat.cpp:29-52`.
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_channel_invite(cid, &name);
            }
        }
        GamePacket::ChannelExclude { name } => {
            // CH-4: `Game::playerChannelExclude` — `chat.cpp:29-52`.
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_channel_exclude(cid, &name);
            }
        }
        GamePacket::TextWindow {
            window_text_id,
            new_text,
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied()
                && let Err(rv) = world.player_write_item(cid, window_text_id, new_text)
            {
                world.send_cancel_message(conn_id, rv);
            }
        }
        GamePacket::HouseWindow {
            door_id,
            house_id: window_text_id,
            text,
        } => {
            // 772 `CEditList` (`receiving.c:1173`): a refused edit gets `SendResult`.
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied()
                && let Err(Some(rv)) =
                    world.player_update_house_window(cid, door_id, window_text_id, text)
            {
                world.send_cancel_message(conn_id, rv);
            }
        }
        GamePacket::BugReport(payload) => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                let pos = payload
                    .position
                    .unwrap_or_else(|| world.creatures.get(cid).map_or_default(|k| k.position()));
                world.run_callback(
                    CallbackKind::ReportBug,
                    &[
                        creature_arg(cid),
                        EventArg::Text(payload.message),
                        EventArg::Position(pos),
                        EventArg::int(payload.category),
                    ],
                );
            }
        }
        GamePacket::RequestTrade {
            pos,
            sprite_id,
            stack_pos,
            player_id,
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_request_trade(conn_id, cid, pos, sprite_id, stack_pos, player_id);
            }
        }
        GamePacket::LookInTrade {
            counter_offer,
            index,
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_look_in_trade(conn_id, cid, counter_offer, index);
            }
        }
        GamePacket::AcceptTrade => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_accept_trade(cid);
            }
        }
        GamePacket::CloseTrade => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_close_trade(cid);
            }
        }
        GamePacket::LookInShop { item_id, count } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_look_in_shop(conn_id, cid, item_id, count);
            }
        }
        GamePacket::PlayerPurchase {
            item_id,
            count,
            amount,
            ignore_cap,
            in_backpacks,
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_purchase_item(cid, item_id, count, amount, ignore_cap, in_backpacks);
            }
        }
        GamePacket::PlayerSale {
            item_id,
            count,
            amount,
            ignore_equipped,
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_sell_item(cid, item_id, count, amount, ignore_equipped);
            }
        }
        GamePacket::CloseShop => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_close_shop(cid, true);
            }
        }
        GamePacket::VipAdd { name } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_add_vip(cid, name);
            }
        }
        GamePacket::VipRemove { guid } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_remove_vip(cid, PlayerGuid::new(guid));
            }
        }
        GamePacket::VipEdit {
            guid,
            description,
            icon,
            notify,
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_edit_vip(cid, PlayerGuid::new(guid), description, icon, notify);
            }
        }
        GamePacket::PartyInvite { target_id } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_party_invite(conn_id, cid, target_id);
            }
        }
        GamePacket::PartyJoin { target_id } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_party_join(conn_id, cid, target_id);
            }
        }
        GamePacket::PartyRevokeInvite { target_id } => {
            // 7.72 `receiving.c`: dropped unless the player is in a party
            // (`GetPartyLeader(false) != 0`).
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied()
                && world.player_has_party(cid, false)
            {
                world.player_party_revoke_invite(conn_id, cid, target_id);
            }
        }
        GamePacket::PartyPassLeadership { target_id } => {
            // 7.72 `receiving.c`: dropped unless the player is in a party
            // (`GetPartyLeader(false) != 0`).
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied()
                && world.player_has_party(cid, false)
            {
                world.player_party_pass_leadership(conn_id, cid, target_id);
            }
        }
        GamePacket::PartyLeave => {
            // 7.72 `receiving.c`: dropped unless the player is in a party
            // (`GetPartyLeader(false) != 0`).
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied()
                && world.player_has_party(cid, false)
            {
                world.player_party_leave(cid, false);
            }
        }
        GamePacket::ClassicRuleViolation {
            name,
            reason,
            action,
            comment,
            statement_id,
            ip_banishment,
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_classic_rule_violation(
                    cid,
                    &name,
                    reason,
                    action,
                    &comment,
                    statement_id,
                    ip_banishment,
                );
            }
        }
        GamePacket::ProcessRuleViolation { name } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.process_request_772(cid, &name);
            }
        }
        GamePacket::RemoveRuleViolation { name } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.remove_request_772(cid, &name);
            }
        }
        GamePacket::RuleViolationReport(report) => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_report_860(cid, &report);
            }
        }
        GamePacket::CloseNpcChannel => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_close_npc_channel(cid);
            }
        }
        GamePacket::CancelRuleViolation => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.cancel_request_772(cid);
            }
        }
        GamePacket::DebugAssert {
            assert_line,
            date,
            description,
            comment,
        } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.log_client_error_file(cid, &assert_line, &date, &description, &comment);
            }
        }
        GamePacket::UpdateTile { pos } => {
            // `CRefreshField` → `SendFieldData` (`receiving.cc:1349`, `sending.cc:580`).
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_refresh_field(conn_id, cid, pos);
            }
        }
        GamePacket::QuestLog => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_show_quest_log(cid);
            }
        }
        GamePacket::QuestLine { quest_id } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_show_quest_line(cid, quest_id);
            }
        }
        GamePacket::PartyShareExperience { active } => {
            if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
                world.player_party_share_experience(cid, active);
            }
        }
        _ => trace!(
            conn_id = conn_id.0,
            ?packet,
            "game packet — simulation Phase 9+"
        ),
    }
    // Phase 4: 1098 `process_walk_deadlines` call deleted — both eras use the ToDo queue.
}
