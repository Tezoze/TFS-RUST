//! Which packets a connection may send right now (772 `CommandAllowed`,
//! `receiving.cc:17-21`, and the `Earliest*Time` receipt gate).

use tfs_rust_common::{ConnId, GamePacket};
use tracing::trace;

use crate::game_world::GameWorld;

/// Receipt gate run before any packet handler: a dead connection only takes quit, ping and
/// error reports, and a player packet refreshes the connection rounds, then waits out the
/// `Earliest*Time` lockout when it is a timed action. `false` drops the packet.
pub(super) fn command_allowed(world: &mut GameWorld, conn_id: ConnId, packet: &GamePacket) -> bool {
    // 772 `CommandAllowed` for CONNECTION_DEAD / CONNECTION_LOGOUT (`receiving.cc:17-21`).
    if world.sessions.dead.contains(&conn_id) {
        match packet {
            GamePacket::Logout
            | GamePacket::Ping
            | GamePacket::PingBack
            | GamePacket::BugReport(_)
            | GamePacket::DebugAssert { .. } => {
                if let Some(state) = world.sessions.dead_state.get_mut(&conn_id) {
                    state.last_command_round = world.clock.round_nr;
                }
            }
            _ => {
                trace!(
                    conn_id = conn_id.0,
                    ?packet,
                    "game packet ignored — connection dead (post-death)"
                );
                return false;
            }
        }
    }
    if let Some(cid) = world.sessions.conn_to_creature.get(&conn_id).copied() {
        // Phase 4: 1098 no longer resets rounds differently — both eras use the 772
        // `ProcessConnections` round tracking.
        world.player_reset_connection_rounds(
            cid,
            crate::connections::packet_counts_as_action(packet),
        );
        if game_packet_requires_timed_action(packet)
            && !world.player_packet_action_ready(cid, packet)
        {
            trace!(
                conn_id = conn_id.0,
                ?packet,
                "game packet ignored — Earliest*Time / nextAction lockout"
            );
            return false;
        }
    }
    true
}

/// TFS `Player::canDoAction` / `nextAction` — packets that must **not** run while the step lockout
/// is active (`player.cpp`). Walk, turn, ping, and most UI/look/channel packets stay ungated; the
/// default is **gated** for gameplay (use/attack/trade/etc.).  
// C++ reference: per-handler checks in `game.cpp` / `player.cpp`; refine when each opcode is ported.
pub(super) fn game_packet_requires_timed_action(packet: &GamePacket) -> bool {
    !matches!(
        packet,
        GamePacket::EnterGame
            | GamePacket::Logout
            | GamePacket::Ping
            | GamePacket::PingBack
            | GamePacket::Move(_)
            | GamePacket::AutoWalk { .. }
            | GamePacket::StopAutoWalk
            // C++ `CAttack` (`receiving.cc:1133-1155`) has NO `EarliestAttackTime` gate —
            // `SetAttackDest` + `ToDoAttack` + `ToDoStart` run unconditionally at packet receipt.
            // The attack cooldown is only checked in `CanToDoAttack` (`crcombat.cc:442-511`) when
            // the `TDAttack` executes, not at packet receipt. Gating `Attack`/`Follow` here
            // silently drops target-swap packets while the player is mid-attack cooldown.
            | GamePacket::Attack { .. }
            | GamePacket::Follow { .. }
            | GamePacket::ExtendedOpcode { .. }
            | GamePacket::Turn(_)
            | GamePacket::CancelAttackAndFollow
            | GamePacket::FightModes { .. }
            | GamePacket::LookAt { .. }
            | GamePacket::LookInBattleList { .. }
            | GamePacket::BrowseField { .. }
            | GamePacket::UpdateTile { .. }
            | GamePacket::GetObjectInfo
            | GamePacket::Say(_)
            | GamePacket::RequestChannels
            | GamePacket::OpenChannel { .. }
            | GamePacket::CloseChannel { .. }
            | GamePacket::OpenPrivateChannel { .. }
            // 7.72 `COpenChannel` / `CInviteToChannel` / `CExcludeFromChannel`
            // (`receiving.cc:1256-1321`) run at receipt with no `Earliest*` gate.
            | GamePacket::CreatePrivateChannel
            | GamePacket::ChannelInvite { .. }
            | GamePacket::ChannelExclude { .. }
            | GamePacket::CloseNpcChannel
            | GamePacket::CloseContainer { .. }
            | GamePacket::UpArrowContainer { .. }
            | GamePacket::UpdateContainer { .. }
            | GamePacket::SeekInContainer { .. }
            | GamePacket::UseItem(_)
            | GamePacket::UseItemEx(_)
            | GamePacket::UseWithCreature { .. }
            // F8 S6 — `Throw`/`RotateItem` now route through the ToDo engine (Wait{100} +
            // CalculateDelay gate), so the `player_packet_action_ready` receipt-time gate is
            // redundant and would drop packets the ToDo engine would correctly queue.
            | GamePacket::Throw(_)
            | GamePacket::RotateItem { .. }
            | GamePacket::BugReport(_)
            | GamePacket::ThankYou
            | GamePacket::DebugAssert { .. }
            | GamePacket::QuestLog
            | GamePacket::QuestLine { .. }
            | GamePacket::VipAdd { .. }
            | GamePacket::VipRemove { .. }
            | GamePacket::VipEdit { .. }
            | GamePacket::RequestOutfit
            | GamePacket::SetOutfit(_)
            | GamePacket::RequestTrade { .. }
            | GamePacket::LookInTrade { .. }
            | GamePacket::AcceptTrade
            | GamePacket::CloseTrade
            | GamePacket::LookInShop { .. }
            | GamePacket::PlayerPurchase { .. }
            | GamePacket::PlayerSale { .. }
            | GamePacket::CloseShop
            | GamePacket::PartyInvite { .. }
            | GamePacket::PartyJoin { .. }
            | GamePacket::PartyRevokeInvite { .. }
            | GamePacket::PartyPassLeadership { .. }
            | GamePacket::PartyLeave
            | GamePacket::PartyShareExperience { .. }
            // 7.72 `CEditText` / `CEditList` (`receiving.c`) run at receipt, ungated.
            | GamePacket::TextWindow { .. }
            | GamePacket::HouseWindow { .. }
            // 7.72 `CRuleViolation`, `CProcessRequest`, `CRemoveRequest`, `CCancelRequest`.
            | GamePacket::ClassicRuleViolation { .. }
            | GamePacket::ProcessRuleViolation { .. }
            | GamePacket::RemoveRuleViolation { .. }
            | GamePacket::CancelRuleViolation
            // The 8.55-8.60 report dialog (`0xF2`) only logs and answers; the client waits
            // for the `0xF2` answer, so it is never dropped by the action lockout.
            | GamePacket::RuleViolationReport(_)
            | GamePacket::NotUsed { .. }
    )
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
