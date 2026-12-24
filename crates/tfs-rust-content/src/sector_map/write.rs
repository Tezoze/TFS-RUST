//! Write a sector map as OTBM (`iomap.cpp` `IOMap::loadMap` reads it back).

use std::collections::{BTreeMap, HashMap};

use super::{Attrs, Field, Object, Pos, SectorMap};
use crate::client_id_rewrite::write_escaped;
use crate::otbm::TownData;

const NODE_START: u8 = 0xFE;
const NODE_END: u8 = 0xFF;

const ROOT: u8 = 0;
const MAP_DATA: u8 = 2;
const TILE_AREA: u8 = 4;
const TILE: u8 = 5;
const ITEM: u8 = 6;
const TOWNS: u8 = 12;
const TOWN: u8 = 13;
const HOUSE_TILE: u8 = 14;

const ATTR_DESCRIPTION: u8 = 1;
const ATTR_TILE_FLAGS: u8 = 3;
const ATTR_ITEM: u8 = 9;
const ATTR_SPAWN_FILE: u8 = 11;
const ATTR_HOUSE_FILE: u8 = 13;

const FLAG_PROTECTION: u32 = 1;
const FLAG_NO_LOGOUT: u32 = 8;
const FLAG_REFRESH: u32 = 32;

/// 7.7 chests carry `1000 + ChestQuestNumber` as their action id (`quests.lua`).
const CHEST_ACTION_BASE: u16 = 1000;

pub struct MapInfo<'a> {
    pub width: u16,
    pub height: u16,
    pub description: &'a str,
    pub spawn_file: &'a str,
    pub house_file: &'a str,
    pub towns: &'a HashMap<u32, TownData>,
}

fn put_string(out: &mut Vec<u8>, s: &[u8]) {
    let len = s.len().min(usize::from(u16::MAX));
    out.extend((len as u16).to_le_bytes());
    out.extend(&s[..len]);
}

fn open(out: &mut Vec<u8>, kind: u8, props: &[u8]) {
    out.extend([NODE_START, kind]);
    write_escaped(out, props);
}

fn item_props(id: u16, attrs: Option<&Attrs>) -> Vec<u8> {
    let mut p = id.to_le_bytes().to_vec();
    let Some(a) = attrs else {
        return p;
    };
    let mut word = |attr: u8, v: Option<u16>| {
        if let Some(v) = v {
            p.push(attr);
            p.extend(v.to_le_bytes());
        }
    };
    let chest = a.chest_quest.map(|n| CHEST_ACTION_BASE.saturating_add(n));
    word(4, a.action_id.or(chest));
    word(10, a.depot_id);
    // RME `iomap_otbm.h` `OTBM_ATTR_KEYNUMBER`…`DOORLEVEL`; `item/blob.rs` reads them.
    word(23, a.key_number);
    word(24, a.keyhole_number);
    word(25, a.door_quest);
    word(26, a.door_quest_value);
    word(27, a.door_level);
    if let Some(t) = &a.text {
        p.push(6);
        put_string(&mut p, t);
    }
    if let Some((x, y, z)) = a.destination {
        p.push(8);
        p.extend(x.to_le_bytes());
        p.extend(y.to_le_bytes());
        p.push(z);
    }
    if let Some(n) = a.house_door {
        p.extend([14, n]);
    }
    if let Some(n) = a.subtype {
        p.extend([15, n]);
    }
    p
}

fn item(out: &mut Vec<u8>, o: &Object) {
    open(out, ITEM, &item_props(o.id, o.attrs()));
    for c in &o.contents {
        item(out, c);
    }
    out.push(NODE_END);
}

fn tile(out: &mut Vec<u8>, (x, y, _): Pos, field: &Field, house: Option<u32>) {
    let mut p = vec![x as u8, y as u8];
    if let Some(h) = house {
        p.extend(h.to_le_bytes());
    }
    let mut flags = 0;
    for (on, flag) in [
        (field.protection, FLAG_PROTECTION),
        (field.no_logout, FLAG_NO_LOGOUT),
        (field.refresh, FLAG_REFRESH),
    ] {
        if on {
            flags |= flag;
        }
    }
    if flags != 0 {
        p.push(ATTR_TILE_FLAGS);
        p.extend(u32::to_le_bytes(flags));
    }
    let mut rest = field.objects.as_slice();
    if let [ground, others @ ..] = rest
        && ground.is_plain()
    {
        p.push(ATTR_ITEM);
        p.extend(ground.id.to_le_bytes());
        rest = others;
    }
    open(out, house.map_or(TILE, |_| HOUSE_TILE), &p);
    for o in rest {
        item(out, o);
    }
    out.push(NODE_END);
}

/// The whole OTBM. Fields run in a fixed order, so equal maps give equal files.
pub fn write_otbm(map: &SectorMap, houses: &HashMap<Pos, u32>, info: &MapInfo<'_>) -> Vec<u8> {
    let mut areas: BTreeMap<(u8, u16, u16), Vec<Pos>> = BTreeMap::new();
    for &pos in map.keys() {
        areas
            .entry((pos.2, pos.0 & 0xFF00, pos.1 & 0xFF00))
            .or_default()
            .push(pos);
    }

    let mut out = vec![0; 4];
    let mut p = 2u32.to_le_bytes().to_vec();
    p.extend(info.width.to_le_bytes());
    p.extend(info.height.to_le_bytes());
    // Item database version, as in `forgotten.otbm`.
    p.extend(2u32.to_le_bytes());
    p.extend(7u32.to_le_bytes());
    open(&mut out, ROOT, &p);

    p.clear();
    for (attr, value) in [
        (ATTR_DESCRIPTION, info.description),
        (ATTR_SPAWN_FILE, info.spawn_file),
        (ATTR_HOUSE_FILE, info.house_file),
    ] {
        p.push(attr);
        put_string(&mut p, value.as_bytes());
    }
    open(&mut out, MAP_DATA, &p);

    for ((z, x, y), mut fields) in areas {
        p.clear();
        p.extend(x.to_le_bytes());
        p.extend(y.to_le_bytes());
        p.push(z);
        open(&mut out, TILE_AREA, &p);
        fields.sort_unstable();
        for pos in fields {
            tile(&mut out, pos, &map[&pos], houses.get(&pos).copied());
        }
        out.push(NODE_END);
    }

    open(&mut out, TOWNS, &[]);
    let mut towns: Vec<&TownData> = info.towns.values().collect();
    towns.sort_by_key(|t| t.id);
    for t in towns {
        p.clear();
        p.extend(t.id.to_le_bytes());
        put_string(&mut p, t.name.as_bytes());
        p.extend(t.temple_position.x.to_le_bytes());
        p.extend(t.temple_position.y.to_le_bytes());
        p.push(t.temple_position.z);
        open(&mut out, TOWN, &p);
        out.push(NODE_END);
    }
    out.extend([NODE_END; 3]);
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::otbm::{OtbmLoader, TileThing};

    #[test]
    fn loader_reads_back_what_was_written() {
        // 255 and 253 need escaping in positions and ids.
        let pos = (0x7DFF, 0x7DFD, 7);
        let mut chest = Object::with(
            2546,
            Attrs {
                chest_quest: Some(94),
                ..Attrs::default()
            },
        );
        chest.contents.push(Object::new(0x0DFE));
        let map = SectorMap::from([(
            pos,
            Field {
                protection: true,
                refresh: true,
                objects: vec![Object::new(429), chest],
                ..Field::default()
            },
        )]);
        let bytes = write_otbm(
            &map,
            &HashMap::from([(pos, 254)]),
            &MapInfo {
                width: 65000,
                height: 65000,
                description: "test",
                spawn_file: "a-spawn.xml",
                house_file: "a-houses.xml",
                towns: &HashMap::new(),
            },
        );
        let otbm = OtbmLoader::from_bytes(Path::new("t.otbm"), bytes).unwrap();
        assert_eq!(otbm.spawn_file.as_deref(), Some("a-spawn.xml"));
        let mut seen = 0;
        otbm.visit_tiles(|p, house, flags, things| {
            seen += 1;
            assert_eq!((p.x, p.y, p.z), pos);
            assert_eq!((house, flags), (Some(254), 33));
            assert!(matches!(things[0], TileThing::EmbeddedItemId(429)));
            let TileThing::ItemNodeWithContents(n) = &things[1] else {
                panic!("chest lost its contents");
            };
            assert_eq!(n.props, [0xF2, 0x09, 4, 0x46, 0x04]);
            assert_eq!(n.children[0].item_id(), Some(0x0DFE));
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, 1);
    }

    #[test]
    fn door_values_use_the_editor_attributes() {
        let a = Attrs {
            door_quest: Some(278),
            door_quest_value: Some(3),
            ..Attrs::default()
        };
        assert_eq!(
            item_props(1676, Some(&a)),
            [0x8C, 0x06, 25, 0x16, 0x01, 26, 3, 0]
        );
    }
}
