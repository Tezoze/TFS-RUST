//! A creature moved by the server, not by its own step: 7.72 `Move(0, Creature, MapCon,
//! -1, true, NONE)` (`operate.cc` `Move`), used by map teleports and gamemaster/house spells.

use tfs_rust_common::Position;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;

impl GameWorld {
    /// `Move(0, Creature, MapCon, -1, true, NONE)` (`operate.cc` Move): with no moving
    /// creature `CheckMapDestination` checks nothing, then `NotifyTurn`, `MoveObject`, the
    /// collision events and `NotifyGo`, the same tail as a push (`player_throw.rs`).
    pub(crate) fn move_creature_772(&mut self, cid: CreatureId, dest: Position) {
        let Some(from) = self.creatures.get(cid).map(|k| k.position()) else {
            return;
        };
        if from == dest || self.map.get_tile(dest).is_none() {
            return;
        }
        let dir = crate::walk::direction_from_positions(from, dest);
        if let Some(k) = self.creatures.get_mut(cid) {
            crate::walk::set_direction_from_step_for_kick(from, dest, k);
        }
        // `NotifyGo` sets `EarliestWalkTime` before `NotifyAllCreatures` raises the move
        // stimuli (`operate.c` `Move`), and a `ToDoYield` started by one of them waits
        // until then (`cract.c` `CalculateDelay`, `TDWait`). So the walk time is set
        // before the map move, which raises those stimuli here: a sleeping monster that
        // `RefreshSector` displaces is next due at its walk time, not one millisecond on.
        self.apply_notify_go_after_relocate(cid, from, dest, dir, false);
        let left = self.move_creature_on_map(cid, from, dest);
        let _ = self.apply_query_destination_chain(cid, dest);
        let to = self.creatures.get(cid).map_or(dest, |k| k.position());
        if to != dest {
            self.apply_notify_go_after_relocate(cid, from, to, dir, false);
        }
        // The move is announced before its collisions run (`operate.c` `Move`, as in
        // `push_moves_announced_one_by_one`): a tile that changes under the creature lies
        // outside the map its own client still has, and the original stops there
        // (`Map.cpp` 155).
        self.emit_player_relocate_self_packets(cid, from, to, left.own);
        self.broadcast_spectator_move(cid, from, to, &left.snap);
        // `NotifyGo` player tail at the landing tile, after spectators saw the move
        // (`cract.cc:1528-1572`).
        self.check_player_reach_after_move(cid);
        for (moved, npc_from, npc_to) in self.flush_step_events_after_announce(Some(cid)) {
            self.npc_dispatch_creature_move(moved, npc_from, npc_to, false);
        }
    }
}
