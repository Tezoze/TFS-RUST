//! `{map}-travel.ron`: NPC destinations that lie elsewhere on that map.
//!
//! The NPC scripts hold the 7.72 positions and serve every map. A map whose ships are built
//! differently lists its own arrival spots here, next to its house and spawn files.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;
use tfs_rust_common::error::{Result, TfsRustError};

use super::dialogue::{DialogueAction, ServiceKind};
use super::{NpcDatabase, NpcDefinition};

type Pos = (i32, i32, i32);

/// Script position → position on this map.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TravelMoves(HashMap<Pos, Pos>);

#[derive(Deserialize)]
struct Travel {
    moved: Vec<Move>,
}

#[derive(Deserialize)]
struct Move {
    from: Pos,
    to: Pos,
}

impl TravelMoves {
    pub fn load(path: &Path) -> Result<Self> {
        let error = |message| TfsRustError::Content {
            file: path.to_string_lossy().into_owned(),
            message,
        };
        let text = std::fs::read_to_string(path).map_err(|e| error(e.to_string()))?;
        Self::parse(&text).map_err(error)
    }

    pub fn parse(text: &str) -> std::result::Result<Self, String> {
        let travel: Travel = ron::from_str(text).map_err(|e| e.to_string())?;
        let mut moves = HashMap::new();
        for Move { from, to } in travel.moved {
            if moves.insert(from, to).is_some() {
                return Err(format!("{from:?} is listed twice"));
            }
        }
        Ok(Self(moves))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (Pos, Pos)> {
        self.0.iter().map(|(from, to)| (*from, *to))
    }
}

/// Every place this NPC can send a player to.
fn destinations(def: &mut NpcDefinition) -> impl Iterator<Item = (&mut i32, &mut i32, &mut i32)> {
    let spoken = def.dialogue.iter_mut().flat_map(|d| &mut d.rules);
    let spoken = spoken.flat_map(|r| &mut r.actions).filter_map(|a| match a {
        DialogueAction::Teleport { x, y, z, .. } => Some((x, y, z)),
        DialogueAction::Service { offer } => match &mut offer.kind {
            ServiceKind::Travel { x, y, z, .. } => Some((x, y, z)),
            _ => None,
        },
        _ => None,
    });
    let named = def.destinations.iter_mut();
    spoken.chain(named.map(|d| (&mut d.x, &mut d.y, &mut d.z)))
}

impl NpcDatabase {
    /// Send travellers to the spots of this map. Returns how many destinations changed.
    pub fn move_destinations(&mut self, moves: &TravelMoves) -> usize {
        if moves.is_empty() {
            return 0;
        }
        let mut changed = 0;
        for def in &mut self.by_id {
            for (x, y, z) in destinations(Arc::make_mut(def)) {
                if let Some(to) = moves.0.get(&(*x, *y, *z)) {
                    (*x, *y, *z) = *to;
                    changed += 1;
                }
            }
        }
        changed
    }

    /// Every place an NPC can send a player to, with the NPC's name.
    pub fn all_destinations(&self) -> Vec<(String, Pos)> {
        let mut out = Vec::new();
        for def in &self.by_id {
            let mut def = NpcDefinition::clone(def);
            let name = def.name.clone();
            out.extend(destinations(&mut def).map(|(x, y, z)| (name.clone(), (*x, *y, *z))));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_moves_and_refuses_doubles() {
        let one = "(from: (1, 2, 6), to: (3, 4, 7))";
        let moves = TravelMoves::parse(&format!("(moved: [{one}])")).unwrap();
        assert_eq!(moves.iter().collect::<Vec<_>>(), [((1, 2, 6), (3, 4, 7))]);
        assert!(TravelMoves::parse(&format!("(moved: [{one}, {one}])")).is_err());
        assert!(TravelMoves::parse("(moved: [])").unwrap().is_empty());
    }
}
