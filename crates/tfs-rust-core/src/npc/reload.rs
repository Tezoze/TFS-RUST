//! `/reload npcs` (TFS `RELOAD_TYPE_NPCS`): load the NPC scripts again without a restart.
//!
//! The live NPCs keep their position, conversation and queue; only their type (rules,
//! callbacks, shop, voices) is swapped. A reload that fails, or that drops a type some
//! live NPC still uses, changes nothing.

use std::rc::Rc;
use std::sync::Arc;

use tfs_rust_content::npcs::NpcDatabase;

use crate::game_world::GameWorld;
use crate::ids::CreatureId;

/// `RELOAD_TYPE_ALL` / `RELOAD_TYPE_NPCS` (`data/lib` constants).
pub(crate) const RELOAD_TYPE_ALL: i32 = 0;
pub(crate) const RELOAD_TYPE_NPCS: i32 = 11;

impl GameWorld {
    /// Run `/reload npcs`. Called with no script on the stack.
    pub(crate) fn npc_reload(&mut self) -> Result<usize, String> {
        let items = Arc::clone(&self.items_db);
        let Some(events) = Rc::get_mut(&mut self.events) else {
            return Err("event dispatcher is still in use".into());
        };
        let Some(result) = events.reload_npcs(&items) else {
            return Err("this server has no NPC scripts to reload".into());
        };
        let outcome = result.and_then(|db| self.npc_swap_database(db));
        if let Some(events) = Rc::get_mut(&mut self.events) {
            events.finish_npc_reload(outcome.is_ok());
        }
        outcome
    }

    /// Point every live NPC at its type in `db` (by name) and install `db`. Refuses,
    /// changing nothing, when a live NPC's type is missing from `db`.
    fn npc_swap_database(&mut self, db: NpcDatabase) -> Result<usize, String> {
        let mut remap: Vec<(CreatureId, tfs_rust_content::npcs::NpcTypeId)> = Vec::new();
        let mut missing: Vec<String> = Vec::new();
        for (id, kind) in self.creatures.iter() {
            let crate::creature::CreatureKind::Npc(n) = kind else {
                continue;
            };
            let Some(old) = self.npcs_db.get(n.definition) else {
                continue;
            };
            match db.get_by_name(&old.name) {
                Some(new) => remap.push((id, new.id)),
                None => missing.push(old.name.clone()),
            }
        }
        if !missing.is_empty() {
            missing.sort();
            missing.dedup();
            return Err(format!(
                "NPC types still in use are missing from the new scripts: {}",
                missing.join(", ")
            ));
        }
        let db = Arc::new(db);
        for (npc, def_id) in remap {
            let policy = db
                .get(def_id)
                .and_then(|d| d.dialogue.as_ref().map(|p| p.policy));
            if let Some(n) = self.creatures.npc_mut(npc) {
                n.definition = def_id;
                if let Some(policy) = policy {
                    n.runtime.policy = policy;
                }
            }
        }
        let count = db.len();
        self.npcs_db = db;
        Ok(count)
    }
}
