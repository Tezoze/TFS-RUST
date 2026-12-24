//! The binary sectors of the 7.5 server (`runtime/map.bak`).
//!
//! No loader for this format survives; it was worked out from the files, which all parse
//! to the last byte, and checked against the 7.7 text map (same ground on 96.8% of shared
//! fields, water and grass variants aside).
//!
//! - Name: `XXXYYYZ.sec`, sector x, y and z in hex (`3e43d87` = 0996-0984-07).
//! - Byte 0: every field flag of the sector or-ed together.
//! - Bytes 1..=1024: field flags by **column** (`x * 32 + y`): 1 refresh, 2 no logout,
//!   4 protection zone.
//! - Then the objects by **row** (`y * 32 + x`). `FF` ends a field. `FE n` ends the field
//!   if it has objects, then skips `n` empty fields. A longer run starts with `FE FE`,
//!   255 fields each, and goes on with the next `FE`.
//! - An object is `group, number, value1: u32, value2: u32`. `conversion.lst` maps group
//!   and number to the 7.7 type. Liquid pools have four more bytes, types with text a
//!   NUL-terminated string, and containers their contents up to `FF`.

use std::collections::HashMap;
use std::path::Path;

use tfs_rust_common::error::Result;

use super::types::ObjectTypes;
use super::{Attrs, Object, Pos, SECTOR_SIZE, SectorMap, field_pos, read_file};

const FIELD_END: u8 = 0xFF;
const FIELD_SKIP: u8 = 0xFE;
const FIELDS: usize = 1024;
const OBJECTS_AT: usize = 1 + FIELDS;
const FLAG_REFRESH: u8 = 1;
const FLAG_NO_LOGOUT: u8 = 2;
const FLAG_PROTECTION: u8 = 4;

/// `(group, number)` → 7.7 type (`dat/conversion.lst`).
pub type Conversion = HashMap<(u8, u8), u16>;

pub fn load_conversion(path: &Path) -> Result<Conversion> {
    Ok(parse_conversion(&String::from_utf8_lossy(&read_file(
        path,
    )?)))
}

pub fn parse_conversion(text: &str) -> Conversion {
    text.lines()
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            let key = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
            Some((key, p.next()?.parse().ok()?))
        })
        .collect()
}

pub fn sector_of(stem: &str) -> Option<Pos> {
    if stem.len() != 7 || !stem.is_ascii() {
        return None;
    }
    let hex = |s: &str| u16::from_str_radix(s, 16).ok();
    Some((hex(&stem[..3])?, hex(&stem[3..6])?, hex(&stem[6..])? as u8))
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    types: &'a ObjectTypes,
    conversion: &'a Conversion,
}

impl Reader<'_> {
    fn object(&mut self) -> std::result::Result<Object, String> {
        let start = self.at;
        let raw = self
            .data
            .get(start..start + 10)
            .ok_or_else(|| format!("object at {start} is cut off"))?;
        let key = (raw[0], raw[1]);
        let id = *self
            .conversion
            .get(&key)
            .ok_or_else(|| format!("unknown object {key:?} at {start}"))?;
        let v1 = u32::from_le_bytes([raw[2], raw[3], raw[4], raw[5]]);
        let v2 = u32::from_le_bytes([raw[6], raw[7], raw[8], raw[9]]);
        self.at += 10;
        let is = |flag| self.types.has(id, flag);
        let (container, chest) = (is("Container"), is("Chest"));

        let mut attrs = Attrs::default();
        let small = |v: u32| Some(v.min(u32::from(u16::MAX)) as u16).filter(|v| *v != 0);
        if ["Cumulative", "LiquidContainer", "LiquidPool", "Rune"]
            .into_iter()
            .any(is)
        {
            attrs.subtype = Some(v1.min(255) as u8);
        }
        if is("KeyDoor") {
            attrs.keyhole_number = small(v1);
        } else if is("LevelDoor") {
            attrs.door_level = small(v1);
        } else if is("QuestDoor") {
            attrs.door_quest = small(v1);
            attrs.door_quest_value = small(v2);
        } else if is("Key") {
            attrs.key_number = small(v1);
        } else if chest {
            attrs.chest_quest = small(v2);
        }

        if is("LiquidPool") {
            self.at += 4;
        }
        if is("Text") || is("NameDoor") {
            let rest = self.data.get(self.at..).unwrap_or_default();
            let len = rest
                .iter()
                .position(|b| *b == 0)
                .ok_or_else(|| format!("unterminated text at {}", self.at))?;
            if len > 0 {
                attrs.text = Some(rest[..len].to_vec());
            }
            self.at += len + 1;
        }
        let mut object = Object::with(id, attrs);
        if container || chest {
            loop {
                match self.data.get(self.at) {
                    Some(&FIELD_END) => {
                        self.at += 1;
                        break;
                    }
                    Some(_) => object.contents.push(self.object()?),
                    None => return Err(format!("container at {start} is cut off")),
                }
            }
        }
        Ok(object)
    }
}

pub fn read_sector(
    data: &[u8],
    sector: Pos,
    types: &ObjectTypes,
    conversion: &Conversion,
    out: &mut SectorMap,
) -> std::result::Result<(), String> {
    if data.len() < OBJECTS_AT {
        return Err("sector is too short".into());
    }
    let side = usize::from(SECTOR_SIZE);
    let mut r = Reader {
        data,
        at: OBJECTS_AT,
        types,
        conversion,
    };
    let mut objects: Vec<Object> = Vec::new();
    let mut n = 0usize;
    let mut finish = |n: usize, objects: &mut Vec<Object>| {
        if n >= FIELDS {
            return Err(format!("object past the last field ({n})"));
        }
        let (x, y) = (n % side, n / side);
        let flags = data[1 + x * side + y];
        let field = out
            .entry(field_pos(sector, x as u16, y as u16))
            .or_default();
        field.refresh = flags & FLAG_REFRESH != 0;
        field.no_logout = flags & FLAG_NO_LOGOUT != 0;
        field.protection = flags & FLAG_PROTECTION != 0;
        field.objects = std::mem::take(objects);
        Ok(())
    };
    while let Some(&b) = data.get(r.at) {
        if b != FIELD_END && b != FIELD_SKIP {
            objects.push(r.object()?);
            continue;
        }
        let occupied = !objects.is_empty();
        if occupied {
            finish(n, &mut objects)?;
        }
        if b == FIELD_END {
            n += 1;
            r.at += 1;
        } else {
            let count = *data.get(r.at + 1).ok_or("skip without a count")?;
            r.at += 2;
            // `FE FE` is 254 fields on its own and 255 with more of the run to come.
            let goes_on = count == FIELD_SKIP && data.get(r.at) == Some(&FIELD_SKIP);
            n += usize::from(occupied) + usize::from(count) + usize::from(goes_on);
        }
    }
    if !objects.is_empty() {
        finish(n, &mut objects)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRV: &str = "\
TypeID = 100
Flags = {Bank}
TypeID = 200
Flags = {Container}
TypeID = 201
Flags = {Cumulative,Take}
TypeID = 202
Flags = {Text}
TypeID = 203
Flags = {LiquidPool}
TypeID = 204
Flags = {Chest}
TypeID = 205
Flags = {QuestDoor}
";

    fn object(number: u8, v1: u32, v2: u32) -> Vec<u8> {
        let mut o = vec![1, number];
        o.extend(v1.to_le_bytes());
        o.extend(v2.to_le_bytes());
        o
    }

    fn read(objects: &[u8], flag_at: usize) -> std::result::Result<SectorMap, String> {
        let conversion = parse_conversion(
            "1 0 100\r\n1 1 200\r\n1 2 201\r\n1 3 202\r\n1 4 203\r\n1 5 204\r\n1 6 205\r\n",
        );
        let mut data = vec![0u8; OBJECTS_AT];
        data[1 + flag_at] = FLAG_REFRESH | FLAG_PROTECTION;
        data.extend(objects);
        let mut map = SectorMap::new();
        read_sector(
            &data,
            (1, 2, 7),
            &ObjectTypes::parse(SRV),
            &conversion,
            &mut map,
        )?;
        Ok(map)
    }

    #[test]
    fn file_name_is_hex() {
        assert_eq!(sector_of("3e43d87"), Some((996, 984, 7)));
        assert_eq!(sector_of("0996-0984-07"), None);
    }

    #[test]
    fn objects_run_by_row_and_flags_by_column() {
        // Field (3, 0), then field (1, 1): 29 empty fields between them.
        let mut d = vec![FIELD_SKIP, 3];
        d.extend(object(0, 0, 0));
        d.extend([FIELD_SKIP, 29]);
        d.extend(object(0, 0, 0));
        let map = read(&d, 32 + 1).unwrap();
        assert_eq!(map.len(), 2);
        assert!(!map[&(35, 64, 7)].refresh);
        let f = &map[&(33, 65, 7)];
        assert!(f.refresh && f.protection && !f.no_logout);
    }

    #[test]
    fn long_skips_chain() {
        let at = |skips: &[u8]| {
            let mut d = skips.to_vec();
            d.extend(object(0, 0, 0));
            let map = read(&d, 0).unwrap();
            let (x, y, _) = *map.keys().next().unwrap();
            usize::from(y - 64) * 32 + usize::from(x - 32)
        };
        assert_eq!(at(&[0xFE, 0xFE]), 254);
        assert_eq!(at(&[0xFE, 0xFF]), 255);
        assert_eq!(at(&[0xFE, 0xFE, 0xFE, 1]), 256);
        assert_eq!(at(&[0xFE, 0xFE, 0xFE, 0xFE, 0xFE, 171]), 681);
    }

    #[test]
    fn reads_contents_text_pools_and_values() {
        let mut d = object(0, 0, 0);
        d.extend(object(1, 0x0111_8A32, 0));
        d.extend(object(2, 76, 0));
        d.push(FIELD_END); // container
        d.extend(object(3, 9, 0));
        d.extend(b"Hi\0");
        d.extend(object(4, 5, 5));
        d.extend([0; 4]);
        d.extend(object(5, 0x011A_32F7, 193));
        d.push(FIELD_END); // chest
        d.extend(object(6, 278, 2));
        let map = read(&d, 0).unwrap();
        let o = &map[&(32, 64, 7)].objects;
        let ids: Vec<u16> = o.iter().map(|o| o.id).collect();
        assert_eq!(ids, [100, 200, 202, 203, 204, 205]);
        assert_eq!(o[1].contents[0].attrs().unwrap().subtype, Some(76));
        assert_eq!(o[2].text(), Some(&b"Hi"[..]));
        assert_eq!(o[3].attrs().unwrap().subtype, Some(5));
        assert_eq!(o[4].attrs().unwrap().chest_quest, Some(193));
        let door = o[5].attrs().unwrap();
        assert_eq!(
            (door.door_quest, door.door_quest_value),
            (Some(278), Some(2))
        );
    }

    #[test]
    fn bad_sectors_are_errors() {
        assert!(read(&object(99, 0, 0), 0).is_err(), "unknown object");
        assert!(read(&object(0, 0, 0)[..6], 0).is_err(), "cut off");
        let mut d = [FIELD_SKIP, 254].repeat(5);
        d.extend(object(0, 0, 0));
        assert!(read(&d, 0).is_err(), "past the last field");
    }
}
