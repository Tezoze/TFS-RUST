//! Values the sector files do not hold and the converted 7.7 OTBM does: house fields and
//! door numbers, script action ids, depot numbers and teleport destinations.

use std::collections::{HashMap, HashSet};

use tfs_rust_common::error::Result;

use super::types::ObjectTypes;
use super::{Attrs, Pos, SectorMap};
use crate::otbm::{OtbmFile, TileThing};

const ATTR_ACTION_ID: u8 = 4;
const ATTR_TEXT: u8 = 6;
const ATTR_DESTINATION: u8 = 8;
const ATTR_DEPOT_ID: u8 = 10;
const ATTR_HOUSE_DOOR: u8 = 14;
const ATTR_COUNT: u8 = 15;

#[derive(Debug, Default)]
pub struct Overlay {
    pub houses: HashMap<Pos, u32>,
    values: HashMap<Pos, Vec<(u16, Attrs)>>,
}

impl Overlay {
    pub fn load(otbm: &OtbmFile, types: &ObjectTypes) -> Result<Self> {
        let mut out = Self::default();
        otbm.visit_tiles(|p, house, _, things| {
            let pos = (p.x, p.y, p.z);
            if let Some(house) = house {
                out.houses.insert(pos, house);
            }
            for thing in things {
                let props = match thing {
                    TileThing::EmbeddedItemId(_) => continue,
                    TileThing::ItemNodeProps(p) => p,
                    TileThing::ItemNodeWithContents(n) => &n.props,
                };
                let [lo, hi, rest @ ..] = props.as_slice() else {
                    continue;
                };
                let id = u16::from_le_bytes([*lo, *hi]);
                let mut a = script_values(rest);
                if types.has(id, "Chest") {
                    // Its quest number, which the sector file has too.
                    a.action_id = None;
                }
                if a != Attrs::default() {
                    out.values.entry(pos).or_default().push((id, a));
                }
            }
            Ok(())
        })?;
        Ok(out)
    }

    /// Give house `id` other fields. Returns how many it had.
    pub fn set_house(&mut self, id: u32, fields: &HashSet<Pos>) -> u32 {
        let before = self.houses.len();
        self.houses.retain(|_, house| *house != id);
        let had = before - self.houses.len();
        self.houses.extend(fields.iter().map(|pos| (*pos, id)));
        had as u32
    }

    /// Copy the values onto the same objects of `map`. Returns those it could not place.
    pub fn apply(&self, map: &mut SectorMap) -> Vec<(Pos, u16)> {
        let mut lost = Vec::new();
        for (pos, values) in &self.values {
            let mut objects: Vec<_> = map
                .get_mut(pos)
                .map_or_default(|f| f.objects.iter_mut().collect());
            for (id, a) in values {
                let Some(i) = objects.iter().position(|o| o.id == *id) else {
                    lost.push((*pos, *id));
                    continue;
                };
                let to = objects.swap_remove(i).attrs_mut();
                to.action_id = a.action_id;
                to.depot_id = a.depot_id;
                to.house_door = a.house_door;
                to.destination = a.destination;
            }
        }
        lost.sort_unstable();
        lost
    }
}

/// Stops at the first attribute it does not know.
fn script_values(mut p: &[u8]) -> Attrs {
    let mut a = Attrs::default();
    loop {
        p = match *p {
            [ATTR_ACTION_ID, lo, hi, ref rest @ ..] => {
                a.action_id = Some(u16::from_le_bytes([lo, hi]));
                rest
            }
            [ATTR_DEPOT_ID, lo, hi, ref rest @ ..] => {
                a.depot_id = Some(u16::from_le_bytes([lo, hi]));
                rest
            }
            [ATTR_HOUSE_DOOR, n, ref rest @ ..] => {
                a.house_door = Some(n);
                rest
            }
            [ATTR_COUNT, _, ref rest @ ..] => rest,
            [ATTR_DESTINATION, x0, x1, y0, y1, z, ref rest @ ..] => {
                a.destination = Some((
                    u16::from_le_bytes([x0, x1]),
                    u16::from_le_bytes([y0, y1]),
                    z,
                ));
                rest
            }
            [ATTR_TEXT, lo, hi, ref rest @ ..] => {
                let len = usize::from(u16::from_le_bytes([lo, hi]));
                rest.get(len..).unwrap_or_default()
            }
            _ => return a,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_script_values_past_text_and_count() {
        let a = script_values(&[
            6, 2, 0, b'h', b'i', 15, 3, 4, 0x80, 0x0C, 8, 1, 0, 2, 0, 7, 14, 9,
        ]);
        assert_eq!(a.action_id, Some(3200));
        assert_eq!(a.destination, Some((1, 2, 7)));
        assert_eq!(a.house_door, Some(9));
    }
}
