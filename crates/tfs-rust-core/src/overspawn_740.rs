//! 7.4 overspawn: a monster lured away from its spawn stays alive and the spawn makes a new one
//! (docs/740.md). Since 7.5 the monster is removed instead (`TMonster::IdleStimulus`,
//! `crnonpl.cc:2407`).

use tfs_rust_common::Position;

use crate::creature::Monster;
use crate::game_world::GameWorld;
use crate::ids::CreatureId;
use crate::monster::ai::monsterhome_in_range;

/// More than `range` squares from the spawn, or on another floor.
fn left_spawn(pos: Position, home: Position, range: i32) -> bool {
    pos.z != home.z || !monsterhome_in_range(pos, home, range)
}

/// How far from its spawn a 7.4 monster walks when it is not attacking, so it does not overspawn
/// by itself. `home_radius` is positive.
pub(crate) fn roam_radius(m: &Monster, range: i32) -> i32 {
    let own = m.home_radius.min(range);
    if monsterhome_in_range(m.base.position, m.spawn_position, own) {
        own
    } else {
        // Lured out of a home smaller than the range: without this it could not take a step.
        range
    }
}

impl GameWorld {
    /// Frees the spawn of a monster that left it. The monster then has no home, like a
    /// convinced one: nothing leashes it and its death starts no respawn.
    pub(crate) fn overspawn_if_away(&mut self, cid: CreatureId, range: i32) {
        let Some(m) = self.creatures.monster(cid) else {
            return;
        };
        if m.base.is_summon()
            || m.home_radius <= 0
            || !left_spawn(m.base.position, m.spawn_position, range)
        {
            return;
        }
        self.notify_monsterhome_of_death(cid);
        if let Some(m) = self.creatures.monster_mut(cid) {
            m.home_radius = 0;
        }
    }
}
