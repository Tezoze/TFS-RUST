//! Bounded "players near a point" lookups through the 16×16 sector index (audit M4).
//!
//! Spawn radius shrink and NPC sleep checks used to walk every creature in the world
//! (about 23k on the forgotten map) on each respawn and for every awake NPC every 2 s.
//! 772 does the same queries with `TFindCreatures` over its sector chains
//! (`crmain.cc:101-144`), which this mirrors: collect the sectors overlapping the box,
//! then apply the caller's exact distance and floor test.

use tfs_rust_common::Position;

use crate::creature::{CreatureKind, Player};
use crate::game_world::GameWorld;

impl GameWorld {
    /// Call `f` for every player whose XY lies within `range_x` / `range_y` of `center`
    /// (any floor). `f` returns `false` to stop early.
    pub(crate) fn for_each_player_near(
        &self,
        center: Position,
        range_x: u16,
        range_y: u16,
        mut f: impl FnMut(&Player) -> bool,
    ) {
        let mut ids = Vec::new();
        self.map
            .grid
            .collect_spectators(center.x, center.y, center.z, range_x, range_y, &mut ids);
        for id in ids {
            if let Some(CreatureKind::Player(p)) = self.creatures.get(id) {
                let pos = p.base.position;
                if pos.x.abs_diff(center.x) <= range_x
                    && pos.y.abs_diff(center.y) <= range_y
                    && !f(p)
                {
                    return;
                }
            }
        }
    }
}
