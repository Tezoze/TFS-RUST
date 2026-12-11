//! TFS-style NPC callbacks about other creatures (`onCreatureAppear`,
//! `onCreatureDisappear`, `onCreatureMove`) and the once-a-second `onThink`.
//!
//! 7.72 has no such callbacks (its NPCs only get `CreatureMoveStimulus` for their
//! conversation partner), so these are a pack feature. They run after the native move
//! stimulus, use the same nearby-NPC fan-out, and only call Lua for NPCs whose type
//! registered one of them. "Sees" means the 7.72 client viewport
//! ([`crate::game_world::spectators::protocol_can_see`]).

use tfs_rust_common::Position;

use crate::game_world::GameWorld;
use crate::game_world::spectators::protocol_can_see;
use crate::ids::CreatureId;

/// Which callback a move maps to for one NPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CreatureEvent {
    Appear,
    Disappear,
    Move,
}

/// Classify a move for an NPC at `npc_pos`. A placement (`from == to`, not deleted) is an
/// appear; a removal is a disappear; a step is an appear or disappear when it crosses the
/// edge of the view and a move when both ends are seen. Nothing when neither end is seen.
pub(crate) fn classify(
    npc_pos: Position,
    from: Position,
    to: Position,
    deleted: bool,
) -> Option<CreatureEvent> {
    let saw = protocol_can_see(npc_pos, from);
    let sees = protocol_can_see(npc_pos, to);
    if deleted {
        return saw.then_some(CreatureEvent::Disappear);
    }
    if from == to {
        return sees.then_some(CreatureEvent::Appear);
    }
    match (saw, sees) {
        (true, true) => Some(CreatureEvent::Move),
        (false, true) => Some(CreatureEvent::Appear),
        (true, false) => Some(CreatureEvent::Disappear),
        (false, false) => None,
    }
}

impl GameWorld {
    /// Fire the creature callbacks on each nearby NPC (`npcs` may repeat; each NPC fires
    /// once). `moved` itself is skipped: an NPC's own steps use `onMove`.
    pub(crate) fn npc_fire_creature_events(
        &mut self,
        npcs: &[CreatureId],
        moved: CreatureId,
        from: Position,
        to: Position,
        deleted: bool,
    ) {
        let mut seen: Vec<CreatureId> = Vec::new();
        for &npc_id in npcs {
            if npc_id == moved || seen.contains(&npc_id) {
                continue;
            }
            seen.push(npc_id);
            let Some(n) = self.creatures.npc(npc_id) else {
                continue;
            };
            let Some(def) = self.npcs_db.get(n.definition) else {
                continue;
            };
            let callbacks = (
                def.on_creature_appear,
                def.on_creature_disappear,
                def.on_creature_move,
            );
            if callbacks == (None, None, None) {
                continue;
            }
            let Some(event) = classify(n.base.position, from, to, deleted) else {
                continue;
            };
            let (callback, positions) = match event {
                CreatureEvent::Appear => (callbacks.0, None),
                CreatureEvent::Disappear => (callbacks.1, None),
                CreatureEvent::Move => (callbacks.2, Some((from, to))),
            };
            if let Some(cb) = callback {
                crate::lua::scope::fire_npc_creature_event(self, npc_id, cb, moved, positions);
            }
        }
    }
}

/// TFS `EVENT_CREATURE_THINK_INTERVAL`: `onThink` gets the time since the last call.
pub(crate) const NPC_THINK_INTERVAL_MS: u32 = 1000;

impl GameWorld {
    /// Fire `onThink` on every NPC whose type registered one, once per Other round (one
    /// second). It runs whether the NPC is asleep or talking and never touches the 7.72
    /// NPC state or random stream itself.
    pub(crate) fn npc_tick_think(&mut self) {
        let due: Vec<(CreatureId, tfs_rust_content::npcs::NpcCallbackId)> = self
            .creatures
            .iter()
            .filter_map(|(id, k)| match k {
                crate::creature::CreatureKind::Npc(n) => self
                    .npcs_db
                    .get(n.definition)
                    .and_then(|d| d.on_think)
                    .map(|cb| (id, cb)),
                crate::creature::CreatureKind::Player(_)
                | crate::creature::CreatureKind::Monster(_) => None,
            })
            .collect();
        for (npc_id, cb) in due {
            if self.creatures.npc(npc_id).is_some() {
                crate::lua::scope::fire_npc_think(self, npc_id, cb, NPC_THINK_INTERVAL_MS);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CreatureEvent, classify};
    use tfs_rust_common::Position;

    #[test]
    fn classify_follows_the_view_edge() {
        let npc = Position::new(100, 100, 7);
        let near = Position::new(103, 100, 7);
        let next = Position::new(104, 100, 7);
        let far = Position::new(120, 100, 7);
        assert_eq!(
            classify(npc, near, near, false),
            Some(CreatureEvent::Appear)
        );
        assert_eq!(
            classify(npc, near, near, true),
            Some(CreatureEvent::Disappear)
        );
        assert_eq!(classify(npc, near, next, false), Some(CreatureEvent::Move));
        assert_eq!(classify(npc, far, near, false), Some(CreatureEvent::Appear));
        assert_eq!(
            classify(npc, near, far, false),
            Some(CreatureEvent::Disappear)
        );
        assert_eq!(classify(npc, far, far, false), None);
    }
}
