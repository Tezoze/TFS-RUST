//! Exhaust, talk-buffer and mute timers that survive a relog, as in 7.72.
//!
//! 772 reference: `TPlayer::SaveData` copies `EarliestYellRound`,
//! `EarliestTradeChannelRound`, `EarliestSpellTime`, `EarliestMultiuseTime`,
//! `TalkBufferFullTime`, `MutingEndRound` and `NumberOfMutings` into the player's
//! in-memory `PlayerData` pool slot at logout (`crplayer.cc:574-580`), and
//! `TPlayer::LoadData` copies them back at the next login (`crplayer.cc:504-510`). They
//! are never written to disk, so a server restart clears them. A slot stays until the
//! 2000-slot pool is full and it is the first one that can be freed
//! (`crplayer.cc:16`, `AssignPlayerPoolSlot` ~2742-2770).
//!
//! Rust keeps the same values per character guid from logout to the next login, in RAM
//! only. The yell wait is not here: it is the `YellTicks` condition, which already
//! survives a relog with the other persistent conditions.

use std::collections::VecDeque;

use rustc_hash::FxHashMap;

use crate::chat::talk::PlayerTalkGuard;
use crate::creature::Player;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use tfs_rust_common::PlayerGuid;

/// `PlayerDataPool` size (`crplayer.cc:16`).
const POOL_SLOTS: usize = 2000;

/// The timers `TPlayer::SaveData` keeps for one character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CarriedTimers {
    earliest_spell_server_ms: u64,
    earliest_multiuse_server_ms: u64,
    talk_buffer_full_time: u64,
    muting_end_round: u32,
    number_of_mutings: u32,
    earliest_trade_channel_round: u32,
}

impl CarriedTimers {
    fn from_player(p: &Player) -> Self {
        Self {
            earliest_spell_server_ms: p.base.earliest_spell_server_ms,
            earliest_multiuse_server_ms: p.base.earliest_multiuse_server_ms,
            talk_buffer_full_time: p.talk_guard.talk_buffer_full_time,
            muting_end_round: p.talk_guard.muting_end_round,
            number_of_mutings: p.talk_guard.number_of_mutings,
            earliest_trade_channel_round: p.talk_guard.earliest_trade_channel_round,
        }
    }

    fn apply_to(&self, p: &mut Player) {
        p.base.earliest_spell_server_ms = self.earliest_spell_server_ms;
        p.base.earliest_multiuse_server_ms = self.earliest_multiuse_server_ms;
        p.talk_guard = PlayerTalkGuard {
            talk_buffer_full_time: self.talk_buffer_full_time,
            muting_end_round: self.muting_end_round,
            number_of_mutings: self.number_of_mutings,
            earliest_trade_channel_round: self.earliest_trade_channel_round,
            ..PlayerTalkGuard::default()
        };
    }

    /// Nothing here differs from a fresh login.
    fn is_spent(&self, server_ms: u64, round_nr: u32) -> bool {
        self.number_of_mutings == 0
            && self.earliest_spell_server_ms <= server_ms
            && self.earliest_multiuse_server_ms <= server_ms
            && self.talk_buffer_full_time <= server_ms
            && self.muting_end_round <= round_nr
            && self.earliest_trade_channel_round <= round_nr
    }
}

/// Timers of logged-out characters, keyed by guid, oldest logout first.
#[derive(Debug, Default)]
pub(crate) struct RelogCarry {
    by_guid: FxHashMap<PlayerGuid, CarriedTimers>,
    order: VecDeque<PlayerGuid>,
}

impl RelogCarry {
    fn stash(&mut self, guid: PlayerGuid, timers: CarriedTimers) {
        if self.by_guid.insert(guid, timers).is_some() {
            self.order.retain(|&g| g != guid);
        }
        self.order.push_back(guid);
        while self.by_guid.len() > POOL_SLOTS {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.by_guid.remove(&oldest);
        }
    }

    fn take(&mut self, guid: PlayerGuid) -> Option<CarriedTimers> {
        let timers = self.by_guid.remove(&guid)?;
        self.order.retain(|&g| g != guid);
        Some(timers)
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.by_guid.len()
    }
}

impl GameWorld {
    /// `TPlayer::SaveData` timer half: keep the player's timers for the next login.
    pub(crate) fn stash_relog_timers(&mut self, cid: CreatureId) {
        let Some(p) = self.creatures.player(cid) else {
            return;
        };
        let guid = p.guid;
        let timers = CarriedTimers::from_player(p);
        if timers.is_spent(self.clock.server_ms, self.clock.round_nr) {
            self.relog_carry.take(guid);
            return;
        }
        self.relog_carry.stash(guid, timers);
    }

    /// `TPlayer::LoadData` timer half: put back what the last logout kept. The entry
    /// stays (as the 772 pool slot does), so a login that fails after this point loses
    /// nothing; the next logout overwrites or clears it.
    pub(crate) fn restore_relog_timers(&mut self, guid: PlayerGuid, player: &mut Player) {
        if let Some(timers) = self.relog_carry.by_guid.get(&guid) {
            timers.apply_to(player);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::creature::CreatureKind;
    use crate::test_support::{insert_player, minimal_world, test_player};
    use tfs_rust_common::Position;

    fn muted_player(world: &mut GameWorld, guid: PlayerGuid) -> CreatureId {
        let mut p = test_player("Spammer", Position::new(100, 100, 7));
        p.guid = guid;
        p.base.earliest_spell_server_ms = world.clock.server_ms + 2_000;
        p.base.earliest_multiuse_server_ms = world.clock.server_ms + 1_000;
        p.talk_guard.muting_end_round = world.clock.round_nr + 45;
        p.talk_guard.number_of_mutings = 3;
        p.talk_guard.earliest_trade_channel_round = world.clock.round_nr + 120;
        p.talk_guard.talk_buffer_full_time = world.clock.server_ms + 7_500;
        insert_player(world, p)
    }

    #[test]
    fn relog_keeps_mute_exhaust_and_trade_channel_wait() {
        let mut world = minimal_world();
        let cid = muted_player(&mut world, PlayerGuid::new(42));
        let before = match world.creatures.get(cid) {
            Some(CreatureKind::Player(p)) => CarriedTimers::from_player(p),
            _ => unreachable!(),
        };
        world.stash_relog_timers(cid);
        world.creatures.remove(cid);

        let mut fresh = test_player("Spammer", Position::new(100, 100, 7));
        fresh.guid = PlayerGuid::new(42);
        world.restore_relog_timers(PlayerGuid::new(42), &mut fresh);
        assert_eq!(CarriedTimers::from_player(&fresh), before);

        // A login that failed after restoring must not have used the timers up.
        let mut retry = test_player("Spammer", Position::new(100, 100, 7));
        retry.guid = PlayerGuid::new(42);
        world.restore_relog_timers(PlayerGuid::new(42), &mut retry);
        assert_eq!(CarriedTimers::from_player(&retry), before);
    }

    #[test]
    fn nothing_is_kept_for_a_player_with_no_pending_timer() {
        let mut world = minimal_world();
        let mut p = test_player("Quiet", Position::new(100, 100, 7));
        p.guid = PlayerGuid::new(7);
        let cid = insert_player(&mut world, p);
        world.stash_relog_timers(cid);
        assert_eq!(world.relog_carry.len(), 0);
    }

    #[test]
    fn carry_is_bounded_by_the_pool_size_oldest_first() {
        let mut carry = RelogCarry::default();
        let timers = CarriedTimers {
            earliest_spell_server_ms: 0,
            earliest_multiuse_server_ms: 0,
            talk_buffer_full_time: 0,
            muting_end_round: 0,
            number_of_mutings: 1,
            earliest_trade_channel_round: 0,
        };
        for guid in 0..(POOL_SLOTS as u32 + 5) {
            carry.stash(PlayerGuid::new(guid), timers);
        }
        assert_eq!(carry.len(), POOL_SLOTS);
        assert!(carry.take(PlayerGuid::new(0)).is_none());
        assert!(carry.take(PlayerGuid::new(POOL_SLOTS as u32 + 4)).is_some());
    }
}
