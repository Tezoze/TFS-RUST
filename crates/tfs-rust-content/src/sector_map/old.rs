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

/// Levers that stood pulled when the map was saved, what they move, and the ends of two
/// bridges whose water or lava is one object with its shore here. The lever scripts need all
/// of them as on the 7.7 map.
const RESET: [Pos; 22] = [
    // Rat bridge, Rookgaard
    (32098, 32204, 8),
    (32104, 32204, 8),
    (32100, 32205, 8),
    (32101, 32205, 8),
    // Library wall, Rookgaard
    (32093, 32174, 8),
    (32095, 32173, 8),
    // Troll room, Rookgaard academy
    (32092, 32148, 9),
    (32092, 32149, 10),
    // Dworc hole, Port Hope
    (32652, 32922, 8),
    (32649, 32923, 8),
    // Dog race, Venore
    (32914, 32078, 5),
    (32915, 32076, 6),
    (32915, 32080, 6),
    // Beholder bridge, Thais, and its northern lever
    (32413, 32230, 10),
    (32410, 32231, 10),
    (32411, 32231, 10),
    (32410, 32232, 10),
    (32411, 32232, 10),
    // Wasp hole, Ab'Dendriel
    (32627, 31699, 10),
    (32629, 31699, 10),
    // Netlios, Venore
    (32684, 32084, 9),
    (32687, 32084, 9),
];
/// The southern lever of the beholder bridge, which 7.7 moved: its place here, its type while
/// the bridge is up, and its action id.
const BEHOLDER_LEVER: (Pos, u16, u16) = ((32417, 32254, 10), 2773, 2060);

/// Give the lever scripts the state of the clean 7.7 map to start from. Returns the fields it
/// changed. Run it before the overlay, which looks for the levers in that state.
pub fn reset_levers(map: &mut SectorMap, reference: &SectorMap) -> Vec<Pos> {
    let mut changed = Vec::new();
    for pos in RESET {
        if let (Some(field), Some(clean)) = (map.get_mut(&pos), reference.get(&pos))
            && field.objects != clean.objects
        {
            field.objects.clone_from(&clean.objects);
            changed.push(pos);
        }
    }
    changed
}

/// Give the beholder bridge its southern lever. False when this map has none there.
pub fn link_beholder_lever(map: &mut SectorMap, types: &ObjectTypes) -> bool {
    let (at, id, action_id) = BEHOLDER_LEVER;
    let lever = map
        .get_mut(&at)
        .and_then(|f| f.objects.iter_mut().find(|o| types.name(o.id) == "a lever"));
    let Some(lever) = lever else {
        return false;
    };
    lever.id = id;
    lever.attrs_mut().action_id = Some(action_id);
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
    fn levers_go_back_and_the_moved_one_gets_its_script() {
        let field = |ids: &[u16]| Field {
            objects: ids.iter().map(|id| Object::new(*id)).collect(),
            ..Field::default()
        };
        let (lever, elsewhere) = ((32093, 32174, 8), (1, 1, 7));
        let mut map: SectorMap = [
            (lever, field(&[436, 2773])),
            (elsewhere, field(&[436, 2773])),
            (BEHOLDER_LEVER.0, field(&[351, 2772])),
        ]
        .into();
        let clean: SectorMap = [lever, elsewhere]
            .map(|pos| (pos, field(&[436, 2772])))
            .into();
        assert_eq!(reset_levers(&mut map, &clean), [lever]);
        assert_eq!(map[&lever].objects[1].id, 2772);
        assert_eq!(map[&elsewhere].objects[1].id, 2773);

        let types = ObjectTypes::parse("TypeID = 2772\nName = \"a lever\"\n");
        assert!(link_beholder_lever(&mut map, &types));
        let moved = &map[&BEHOLDER_LEVER.0].objects[1];
        assert_eq!(moved.id, 2773);
        assert_eq!(moved.attrs().unwrap().action_id, Some(2060));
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
