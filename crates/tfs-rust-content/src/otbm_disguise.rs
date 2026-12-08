//! Put 7.72 `Disguise` types back on an OTBM converted by client id.
//!
//! 7.72 sends a `Disguise` type as its `DisguiseTarget` (`sending.cc:174`), so a map
//! converted by client id holds the lookalike (469 for stairs 451, 2469 for quest box
//! 2543). The 7.72 sector files (`map/*.sec`) still name the real type per field.
//! [`sec_disguise_spots`] lists them and [`restore_disguises`] rewrites the matching
//! OTBM item ids in place, leaving every other byte as it was.

use std::collections::HashMap;
use std::path::Path;

use tfs_rust_common::error::{Result, TfsRustError};

use crate::client_id_rewrite::{
    read_data_u16, read_raw_props, unescape, write_data_u16, write_escaped,
};

const ESCAPE: u8 = 0xFD;
const NODE_START: u8 = 0xFE;
const NODE_END: u8 = 0xFF;
const OTBM_TILE_AREA: u8 = 4;
const OTBM_TILE: u8 = 5;
const OTBM_ITEM: u8 = 6;
const OTBM_HOUSETILE: u8 = 14;
const OTBM_ATTR_TILE_FLAGS: u8 = 3;
const OTBM_ATTR_ITEM: u8 = 9;

/// 7.72 sector side in fields (`map.cc` sector files `SSSS-TTTT-ZZ.sec`).
const SECTOR_SIZE: u16 = 32;

/// `(source, id)`: the converted map shows `source` as `id`, not as its 7.72
/// `DisguiseTarget`. TFS kept blocking sandstone 426 as client id 425 (the OTB's
/// blocking row 4331, see `client_id_census.rs`); 7.72 disguises it as 424.
const ALT_LOOKALIKE: &[(u16, u16)] = &[(426, 425)];

/// One disguised object on a 7.72 field: the `nth` (0-based) top-level object of
/// type `target` there is really `source`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisguiseSpot {
    pub source: u16,
    pub target: u16,
    pub nth: u16,
}

/// Field position → disguised objects on it.
pub type SpotMap = HashMap<(u16, u16, u8), Vec<DisguiseSpot>>;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RestoreStats {
    /// Ids rewritten, by source type.
    pub restored: HashMap<u16, u32>,
    /// Spots whose field or object was not found in the OTBM.
    pub missing: Vec<((u16, u16, u8), DisguiseSpot)>,
}

/// Top-level object types of one `Content={...}` list, in order. Nested container
/// contents and `Key=value` attributes are skipped.
pub fn sec_content_types(content: &str) -> Vec<u16> {
    let b = content.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut i = 0;
    let mut expect_type = false;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
            }
            b'{' => {
                depth += 1;
                expect_type = depth == 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                i += 1;
            }
            b',' => {
                expect_type = depth == 1;
                i += 1;
            }
            c if c.is_ascii_digit() && expect_type => {
                let start = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                if let Ok(t) = content[start..i].parse() {
                    out.push(t);
                }
                expect_type = false;
            }
            c if c.is_ascii_whitespace() => i += 1,
            _ => {
                expect_type = false;
                i += 1;
            }
        }
    }
    out
}

/// Disguised objects in one 7.72 sector file's text.
pub fn sec_file_spots(
    sector: (u16, u16, u8),
    text: &str,
    disguise: &HashMap<u16, u16>,
    out: &mut SpotMap,
) {
    for line in text.lines() {
        let Some((head, rest)) = line.split_once(':') else {
            continue;
        };
        let Some((ox, oy)) = head.trim().split_once('-') else {
            continue;
        };
        let (Ok(ox), Ok(oy)) = (ox.parse::<u16>(), oy.parse::<u16>()) else {
            continue;
        };
        let Some(start) = rest.find("Content={") else {
            continue;
        };
        let types = sec_content_types(&rest[start + "Content=".len()..]);
        let mut seen: HashMap<u16, u16> = HashMap::new();
        let mut spots = Vec::new();
        for t in types {
            let target = disguise.get(&t).copied().unwrap_or(t);
            let nth = seen.entry(target).or_insert(0);
            if target != t {
                spots.push(DisguiseSpot {
                    source: t,
                    target,
                    nth: *nth,
                });
            }
            *nth += 1;
        }
        if !spots.is_empty() {
            let pos = (
                sector.0 * SECTOR_SIZE + ox,
                sector.1 * SECTOR_SIZE + oy,
                sector.2,
            );
            out.entry(pos).or_default().extend(spots);
        }
    }
}

/// Disguised objects in every `SSSS-TTTT-ZZ.sec` under `dir`.
pub fn sec_disguise_spots(dir: &Path, disguise: &HashMap<u16, u16>) -> Result<SpotMap> {
    let err = |m: String| TfsRustError::Content {
        file: dir.to_string_lossy().into_owned(),
        message: m,
    };
    let mut out = SpotMap::new();
    for entry in std::fs::read_dir(dir).map_err(|e| err(e.to_string()))? {
        let path = entry.map_err(|e| err(e.to_string()))?.path();
        let Some(stem) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".sec"))
        else {
            continue;
        };
        let parts: Vec<&str> = stem.split('-').collect();
        let [sx, sy, sz] = parts.as_slice() else {
            continue;
        };
        let (Ok(sx), Ok(sy), Ok(sz)) = (sx.parse(), sy.parse(), sz.parse()) else {
            continue;
        };
        let bytes = std::fs::read(&path).map_err(|e| err(e.to_string()))?;
        let text = String::from_utf8_lossy(&bytes);
        sec_file_spots((sx, sy, sz), &text, disguise, &mut out);
    }
    Ok(out)
}

struct Walk<'a> {
    data: &'a [u8],
    spots: &'a SpotMap,
    out: Vec<u8>,
    stats: RestoreStats,
    visited: std::collections::HashSet<(u16, u16, u8)>,
}

/// Where a node sits, which decides how its props are read.
#[derive(Clone, Copy)]
enum Parent {
    Other,
    Area(u16, u16, u8),
    /// A field; its state is the `tile` argument of its children.
    Tile,
    Item,
}

struct TileState {
    pos: (u16, u16, u8),
    seen: HashMap<u16, u16>,
    pending: Vec<DisguiseSpot>,
}

impl Walk<'_> {
    fn bad(m: &str) -> TfsRustError {
        TfsRustError::Content {
            file: "otbm".into(),
            message: m.into(),
        }
    }

    /// The id an object of type `id` on this field gets: its source when it is the
    /// disguised occurrence.
    fn restore(&mut self, tile: &mut TileState, id: u16) -> u16 {
        let nth = tile.seen.entry(id).or_insert(0);
        let n = *nth;
        *nth += 1;
        if let Some(k) = tile
            .pending
            .iter()
            .position(|s| s.target == id && s.nth == n)
        {
            let spot = tile.pending.swap_remove(k);
            *self.stats.restored.entry(spot.source).or_insert(0) += 1;
            return spot.source;
        }
        if let Some(k) = tile
            .pending
            .iter()
            .position(|s| ALT_LOOKALIKE.contains(&(s.source, id)))
        {
            let spot = tile.pending.swap_remove(k);
            *self.stats.restored.entry(spot.source).or_insert(0) += 1;
            return spot.source;
        }
        id
    }

    fn node(&mut self, i: &mut usize, parent: Parent, tile: &mut Option<TileState>) -> Result<()> {
        let data = self.data;
        if data.get(*i) != Some(&NODE_START) || *i + 1 >= data.len() {
            return Err(Self::bad("expected OTBM node"));
        }
        let ty = data[*i + 1];
        self.out.push(NODE_START);
        self.out.push(ty);
        *i += 2;
        let mut me = Parent::Other;
        let mut my_tile: Option<TileState> = None;
        match (ty, parent) {
            (OTBM_TILE_AREA, _) => {
                let raw = read_raw_props(data, i)?;
                let p = unescape(&raw);
                if p.len() >= 5 {
                    me = Parent::Area(
                        u16::from_le_bytes([p[0], p[1]]),
                        u16::from_le_bytes([p[2], p[3]]),
                        p[4],
                    );
                }
                self.out.extend_from_slice(&raw);
            }
            (OTBM_TILE | OTBM_HOUSETILE, Parent::Area(bx, by, bz)) => {
                let raw = read_raw_props(data, i)?;
                let p = unescape(&raw);
                if p.len() < 2 {
                    self.out.extend_from_slice(&raw);
                } else {
                    let pos = (bx + u16::from(p[0]), by + u16::from(p[1]), bz);
                    self.visited.insert(pos);
                    let mut st = TileState {
                        pos,
                        seen: HashMap::new(),
                        pending: self.spots.get(&pos).cloned().unwrap_or_default(),
                    };
                    let header = if ty == OTBM_HOUSETILE { 6 } else { 2 };
                    let mut q = p[..header.min(p.len())].to_vec();
                    let mut c = header;
                    while c < p.len() {
                        let attr = p[c];
                        c += 1;
                        q.push(attr);
                        match attr {
                            OTBM_ATTR_TILE_FLAGS => {
                                let end = (c + 4).min(p.len());
                                q.extend_from_slice(&p[c..end]);
                                c = end;
                            }
                            OTBM_ATTR_ITEM if c + 2 <= p.len() => {
                                let id = u16::from_le_bytes([p[c], p[c + 1]]);
                                let id = self.restore(&mut st, id);
                                q.extend_from_slice(&id.to_le_bytes());
                                c += 2;
                            }
                            _ => {
                                q.extend_from_slice(&p[c..]);
                                c = p.len();
                            }
                        }
                    }
                    write_escaped(&mut self.out, &q);
                    my_tile = Some(st);
                    me = Parent::Tile;
                }
            }
            (OTBM_ITEM, Parent::Tile) => {
                let id = read_data_u16(data, i)?;
                let id = match tile.as_mut() {
                    Some(st) => self.restore(st, id),
                    None => id,
                };
                write_data_u16(&mut self.out, id);
                me = Parent::Item;
            }
            (OTBM_ITEM, _) => me = Parent::Item,
            _ => {}
        }
        loop {
            match data.get(*i) {
                Some(&NODE_START) => {
                    if my_tile.is_some() {
                        self.node(i, me, &mut my_tile)?;
                    } else {
                        self.node(i, me, tile)?;
                    }
                }
                Some(&NODE_END) => {
                    self.out.push(NODE_END);
                    *i += 1;
                    break;
                }
                Some(&ESCAPE) => {
                    self.out.push(ESCAPE);
                    if let Some(&b) = data.get(*i + 1) {
                        self.out.push(b);
                    }
                    *i += 2;
                }
                Some(&b) => {
                    self.out.push(b);
                    *i += 1;
                }
                None => return Err(Self::bad("unterminated OTBM node")),
            }
        }
        if let Some(st) = my_tile {
            for spot in st.pending {
                self.stats.missing.push((st.pos, spot));
            }
        }
        Ok(())
    }
}

/// Rewrite the OTBM ids that `spots` names back to their 7.72 source types.
/// Spots on fields the OTBM lacks are reported as missing too.
pub fn restore_disguises(data: &[u8], spots: &SpotMap) -> Result<(Vec<u8>, RestoreStats)> {
    if data.len() < 6 {
        return Err(Walk::bad("OTBM too small"));
    }
    let mut w = Walk {
        data,
        spots,
        out: Vec::with_capacity(data.len()),
        stats: RestoreStats::default(),
        visited: std::collections::HashSet::new(),
    };
    w.out.extend_from_slice(&data[..4]);
    let mut i = 4;
    let mut none = None;
    w.node(&mut i, Parent::Other, &mut none)?;
    w.out.extend_from_slice(&data[i..]);
    // Fields the OTBM does not have.
    for (pos, list) in spots {
        if !w.visited.contains(pos) {
            w.stats.missing.extend(list.iter().map(|s| (*pos, *s)));
        }
    }
    Ok((w.out, w.stats))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_types_skip_attributes_and_nested_contents() {
        let t = sec_content_types(
            r#"{4600, 2543 Content={3031 Amount=5, 2148}, 3031 Amount=10, 2566 String="a, {b}"}"#,
        );
        assert_eq!(t, vec![4600, 2543, 3031, 2566]);
    }

    #[test]
    fn sec_spots_count_the_nth_lookalike() {
        let disguise = HashMap::from([(2543u16, 2469u16)]);
        let mut out = SpotMap::new();
        sec_file_spots(
            (1000, 1000, 7),
            "03-04: Content={4600, 2469, 2543}\n",
            &disguise,
            &mut out,
        );
        assert_eq!(
            out.get(&(32003, 32004, 7)),
            Some(&vec![DisguiseSpot {
                source: 2543,
                target: 2469,
                nth: 1
            }])
        );
    }
}
