//! What only the 7.5 map needs: things 7.7 rebuilt elsewhere, so the 7.7 OTBM has their
//! values at the wrong place.

use std::collections::HashSet;

use super::types::ObjectTypes;
use super::{Pos, SectorMap};

/// Boat captains: 7.7 home, new home. The deck and the gangway of the old ships are on
/// floor 7; floor 6, the deck in 7.7, is only a cabin on top. Port Hope's ship is the
/// exception, its gangway is on floor 6.
pub const NPC_HOMES: [(Pos, Pos); 8] = [
    // Captain Bluebear, Thais
    ((32310, 32210, 6), (32311, 32210, 7)),
    // Captain Greyhound, Carlin
    ((32388, 31822, 6), (32388, 31822, 7)),
    // Captain Seagull, Ab'Dendriel
    ((32735, 31668, 6), (32735, 31668, 7)),
    // Captain Seahorse, Edron
    ((33176, 31764, 6), (33176, 31764, 7)),
    // Captain Fearless, Venore
    ((32955, 32022, 6), (32955, 32022, 7)),
    // Petros, Darashia
    ((33289, 32481, 6), (33289, 32481, 7)),
    // Captain Sinbeard, Ankrahmun
    ((33094, 32884, 6), (33094, 32884, 7)),
    // Captain Jack
    ((32189, 31957, 6), (32187, 31960, 7)),
];

/// The way off the ghost ship and where it leads: the ship in Darashia, as in 7.7.
const GHOST_SHIP_EXIT: (Pos, Pos) = ((33328, 32181, 6), (33288, 32481, 7));

/// Give the ghost ship's forcefield its destination. False when this map has none there.
pub fn link_ghost_ship(map: &mut SectorMap, types: &ObjectTypes) -> bool {
    let (at, to) = GHOST_SHIP_EXIT;
    let field = map.get_mut(&at).and_then(|f| {
        f.objects
            .iter_mut()
            .find(|o| types.name(o.id).ends_with("magic forcefield"))
    });
    let Some(field) = field else {
        return false;
    };
    field.attrs_mut().destination.get_or_insert(to);
    true
}

/// The first shape of a house that was rebuilt, from a comment in `houses.dat`.
#[derive(Debug, PartialEq, Eq)]
pub struct OldHouse {
    pub name: String,
    pub exit: Pos,
    pub fields: HashSet<Pos>,
}

/// `[x,y,z]` triples of a `houses.dat` line.
fn positions(line: &str) -> Vec<Pos> {
    line.split('[')
        .filter_map(|s| {
            let mut n = s.split(']').next()?.split(',').map(str::trim);
            let pos = (
                n.next()?.parse().ok()?,
                n.next()?.parse().ok()?,
                n.next()?.parse().ok()?,
            );
            n.next().is_none().then_some(pos)
        })
        .collect()
}

/// Commented-out houses: `# alte <name>`, then `# Exit = …` and `# Fields = …`. The name is
/// that of the house without its article.
pub fn old_houses(houses_dat: &str) -> Vec<OldHouse> {
    let mut out: Vec<OldHouse> = Vec::new();
    for line in houses_dat.lines() {
        let Some(line) = line.strip_prefix("# ") else {
            continue;
        };
        if let Some(name) = line.strip_prefix("alte ") {
            out.push(OldHouse {
                name: name.trim().into(),
                exit: Pos::default(),
                fields: HashSet::new(),
            });
        } else if let Some(house) = out.last_mut() {
            if line.starts_with("Exit") {
                house.exit = positions(line).first().copied().unwrap_or_default();
            } else if line.starts_with("Fields") {
                house.fields = positions(line).into_iter().collect();
            }
        }
    }
    out.retain(|h| h.exit != Pos::default() && !h.fields.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::super::{Field, Object};
    use super::*;

    #[test]
    fn reads_commented_houses_only() {
        let dat = "ID = 1\nName = \"The Tibianic\"\nExit = [9,9,05]\nFields = {[9,8,05]}\n\n\
                   # alte Tibianic\n# Exit = [32262,32013,6]\n# Center = [32270,32013,7]\n\
                   # Fields = {[32260,32010,6],[32259,32011,06]}\n\n# alte Leer\n# note\n";
        let fields = [(32260, 32010, 6), (32259, 32011, 6)].into();
        assert_eq!(
            old_houses(dat),
            [OldHouse {
                name: "Tibianic".into(),
                exit: (32262, 32013, 6),
                fields
            }]
        );
    }

    #[test]
    fn ghost_ship_exit_is_linked_once() {
        let types = ObjectTypes::parse("TypeID = 1949\nName = \"a magic forcefield\"\n");
        let (at, to) = GHOST_SHIP_EXIT;
        let mut map = SectorMap::new();
        assert!(!link_ghost_ship(&mut map, &types));
        let field = Field {
            objects: vec![Object::new(1949)],
            ..Field::default()
        };
        map.insert(at, field);
        assert!(link_ghost_ship(&mut map, &types));
        assert_eq!(map[&at].objects[0].attrs().unwrap().destination, Some(to));
    }
}
