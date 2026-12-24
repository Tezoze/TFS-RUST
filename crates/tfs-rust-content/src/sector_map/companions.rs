//! House and spawn files for a converted map, fitted from those of the 7.7 map.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use roxmltree::Document;

use super::types::ObjectTypes;
use super::{Pos, SectorMap};
use crate::houses_xml::HouseXmlEntry;

/// A creature can stand there.
pub fn walkable(map: &SectorMap, types: &ObjectTypes, pos: Pos) -> bool {
    map.get(&pos).is_some_and(|f| {
        f.objects.first().is_some_and(|o| types.has(o.id, "Bank"))
            && !f.objects.iter().any(|o| types.has(o.id, "Unpass"))
    })
}

/// A house that lost fields: `(id, kept, before)`.
pub type ShrunkHouse = (u32, u32, u32);

/// House fields that exist on `map`, and the houses that lost some.
pub fn fit_houses(
    map: &SectorMap,
    houses: &HashMap<Pos, u32>,
) -> (HashMap<Pos, u32>, Vec<ShrunkHouse>) {
    let mut count: HashMap<u32, (u32, u32)> = HashMap::new();
    let mut kept = HashMap::new();
    for (&pos, &house) in houses {
        let c = count.entry(house).or_default();
        c.1 += 1;
        if map.contains_key(&pos) {
            c.0 += 1;
            kept.insert(pos, house);
        }
    }
    let mut changed: Vec<_> = count
        .into_iter()
        .filter(|(_, (k, n))| k != n)
        .map(|(id, (k, n))| (id, k, n))
        .collect();
    changed.sort_unstable();
    (kept, changed)
}

/// Give house doors without a number the next free one of their house. Returns them.
pub fn number_doors(
    map: &mut SectorMap,
    types: &ObjectTypes,
    houses: &HashMap<Pos, u32>,
) -> Vec<(Pos, u32, u8)> {
    let mut used: HashMap<u32, HashSet<u8>> = HashMap::new();
    let mut new = Vec::new();
    for (&pos, &house) in houses {
        for o in map.get(&pos).map_or(&[][..], |f| &f.objects) {
            if types.has(o.id, "NameDoor") {
                match o.attrs().and_then(|a| a.house_door) {
                    Some(n) => {
                        used.entry(house).or_default().insert(n);
                    }
                    None => new.push((pos, house)),
                }
            }
        }
    }
    new.sort_unstable();
    let mut out = Vec::new();
    for (pos, house) in new {
        let used = used.entry(house).or_default();
        let Some(n) = (1..=u8::MAX).find(|n| !used.contains(n)) else {
            continue;
        };
        let door = map.get_mut(&pos).and_then(|f| {
            f.objects.iter_mut().find(|o| {
                types.has(o.id, "NameDoor") && o.attrs().is_none_or(|a| a.house_door.is_none())
            })
        });
        if let Some(door) = door {
            door.attrs_mut().house_door = Some(n);
            used.insert(n);
            out.push((pos, house, n));
        }
    }
    out
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

/// `{map}-houses.xml`. `changed` is from [`fit_houses`]; its lost fields come off `size`,
/// which sets the rent (`house_prices.rs`).
pub fn houses_xml(houses: &[HouseXmlEntry], changed: &[ShrunkHouse]) -> String {
    let mut out = String::from("<?xml version=\"1.0\"?>\n<houses>\n");
    for h in houses {
        let lost = changed
            .iter()
            .find(|c| c.0 == h.id)
            .map_or(0, |(_, kept, before)| before - kept);
        let _ = writeln!(
            out,
            "\t<house name=\"{}\" houseid=\"{}\" entryx=\"{}\" entryy=\"{}\" entryz=\"{}\" \
             rent=\"{}\" townid=\"{}\" size=\"{}\" />",
            xml_escape(&h.name),
            h.id,
            h.entry.x,
            h.entry.y,
            h.entry.z,
            h.rent,
            h.town_id,
            h.size.saturating_sub(lost).max(1),
        );
    }
    out.push_str("</houses>\n");
    out
}

/// How far an NPC is moved to find footing.
const NPC_RANGE: u16 = 6;

/// The nearest field to stand on around `(x, y, z)`: on that floor, else the one below.
pub fn nearest_walkable(map: &SectorMap, types: &ObjectTypes, (x, y, z): Pos) -> Option<Pos> {
    [z, z + 1].into_iter().find_map(|z| {
        let xs = x.saturating_sub(NPC_RANGE)..=x.saturating_add(NPC_RANGE);
        xs.flat_map(|nx| {
            (y.saturating_sub(NPC_RANGE)..=y.saturating_add(NPC_RANGE)).map(move |ny| (nx, ny, z))
        })
        .filter(|p| walkable(map, types, *p))
        .min_by_key(|p| {
            let (dx, dy) = (p.0.abs_diff(x), p.1.abs_diff(y));
            (dx.max(dy), dx + dy, *p)
        })
    })
}

/// A `<spawn>` block that could not stay where it was, with the creatures in it.
#[derive(Debug, PartialEq, Eq)]
pub struct SpawnChange {
    pub center: Pos,
    /// `None`: left out.
    pub to: Option<Pos>,
    pub creatures: Vec<String>,
}

/// Copy the spawn file. `place` gives each block its centre (the flag is true for NPCs),
/// or `None` to leave it out.
pub fn fit_spawns(
    xml: &str,
    place: impl Fn(Pos, bool) -> Option<Pos>,
) -> Result<(String, Vec<SpawnChange>), String> {
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let mut out = String::from("<?xml version=\"1.0\"?>\n<spawns>\n");
    let mut changes = Vec::new();
    for spawn in doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("spawn"))
    {
        let n = |key: &str| {
            spawn
                .attribute(key)
                .and_then(|v| v.parse::<u16>().ok())
                .ok_or_else(|| format!("spawn without {key}"))
        };
        let center = (n("centerx")?, n("centery")?, n("centerz")? as u8);
        let npc = spawn.children().any(|c| c.has_tag_name("npc"));
        let to = place(center, npc);
        if let Some(to) = to {
            let mut block = xml[spawn.range()].to_string();
            for (key, old, new) in [
                ("centerx", center.0, to.0),
                ("centery", center.1, to.1),
                ("centerz", center.2.into(), to.2.into()),
                // Creatures repeat the floor.
                (" z", center.2.into(), to.2.into()),
            ] {
                if old != new {
                    block = block.replace(&format!("{key}=\"{old}\""), &format!("{key}=\"{new}\""));
                }
            }
            let _ = writeln!(out, "\t{block}");
        }
        if to != Some(center) {
            changes.push(SpawnChange {
                center,
                to,
                creatures: spawn
                    .children()
                    .filter_map(|c| c.attribute("name"))
                    .map(str::to_string)
                    .collect(),
            });
        }
    }
    out.push_str("</spawns>\n");
    Ok((out, changes))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::{Field, Object};
    use super::*;
    use crate::houses_xml::load_houses_xml_str;

    const SPAWNS: &str = r#"<?xml version="1.0"?>
<spawns>
	<spawn centerx="1" centery="2" centerz="7" radius="5">
		<monster name="Rat" x="0" y="0" z="7" spawntime="60" />
	</spawn>
	<spawn centerx="9" centery="9" centerz="7" radius="5">
		<npc name="sam" x="0" y="0" z="7" spawntime="60" />
	</spawn>
</spawns>"#;

    #[test]
    fn spawns_are_kept_moved_or_left_out() {
        let (out, changes) = fit_spawns(SPAWNS, |p, npc| npc.then_some((8, p.1, 8))).unwrap();
        assert!(!out.contains("Rat"));
        assert!(out.contains(r#"centerx="8" centery="9" centerz="8""#));
        assert!(out.contains(r#"x="0" y="0" z="8""#), "{out}");
        assert!(Document::parse(&out).is_ok());
        let to: Vec<_> = changes.iter().map(|c| c.to).collect();
        assert_eq!(to, [None, Some((8, 9, 8))]);
        let (_, changes) = fit_spawns(SPAWNS, |p, _| Some(p)).unwrap();
        assert!(changes.is_empty());
    }

    #[test]
    fn npcs_find_the_nearest_footing() {
        let types = ObjectTypes::parse("TypeID = 1\nFlags = {Bank}\n");
        let at = |pos| {
            let field = Field {
                objects: vec![Object::new(1)],
                ..Field::default()
            };
            (pos, field)
        };
        let near = |map: &SectorMap| nearest_walkable(map, &types, (50, 50, 6));
        let below = at((50, 50, 7));
        assert_eq!(near(&[below.clone()].into()), Some((50, 50, 7)));
        let map = [below, at((53, 50, 6)), at((48, 50, 6))].into();
        assert_eq!(near(&map), Some((48, 50, 6)));
        assert_eq!(near(&[at((57, 50, 6))].into()), None);
    }

    #[test]
    fn houses_shrink_with_the_map_and_new_doors_get_numbers() {
        let types = ObjectTypes::parse("TypeID = 5\nFlags = {NameDoor}\n");
        let (a, b, gone) = ((1, 1, 7), (2, 1, 7), (3, 1, 7));
        let mut numbered = Object::new(5);
        numbered.attrs_mut().house_door = Some(1);
        let field = |o| Field {
            objects: vec![o],
            ..Field::default()
        };
        let mut map = SectorMap::from([(a, field(numbered)), (b, field(Object::new(5)))]);
        let (kept, changed) = fit_houses(&map, &HashMap::from([(a, 4), (b, 4), (gone, 4)]));
        assert_eq!((kept.len(), &changed[..]), (2, &[(4, 2, 3)][..]));
        assert_eq!(number_doors(&mut map, &types, &kept), [(b, 4, 2)]);

        let xml = r#"<houses><house name="A &amp; B" houseid="4" entryx="1" entryy="1" entryz="7" rent="5" townid="1" size="10"/></houses>"#;
        let path = Path::new("h.xml");
        let houses = load_houses_xml_str(xml, path).unwrap();
        let back = load_houses_xml_str(&houses_xml(&houses, &changed), path).unwrap();
        assert_eq!((back[0].name.as_str(), back[0].size), ("A & B", 9));
    }
}
