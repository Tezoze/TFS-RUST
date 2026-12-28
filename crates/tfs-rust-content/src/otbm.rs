//! OTBM map loader (tiles, towns, waypoints, external spawn/house file refs).
//!
//! Production load streams tiles through [`OtbmFile::visit_tiles`] into the runtime
//! grid — never a `HashMap<Position, TileData>` stage (Phase C RSS).
//! C++ reference: src/iomap.cpp IOMap::{loadMap, parseTileArea, parseMapDataAttributes}

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tfs_rust_common::Position;
use tfs_rust_common::error::{Result, TfsRustError};
use tracing::info;

/// One stack entry on a map tile (ground or top items), in map load order.
#[derive(Debug, Clone)]
pub enum TileThing {
    /// `OTBM_ATTR_ITEM` — only `uint16` item type id is read by `Item::CreateItem(PropStream)` (src/item.cpp).
    EmbeddedItemId(u16),
    /// Full unescaped OTBM props for an `OTBM_ITEM` child node (`Item::CreateItem` + `unserializeItemNode`).
    ItemNodeProps(Vec<u8>),
    /// An `OTBM_ITEM` node that holds its own `OTBM_ITEM` children: a container and its
    /// contents (`Container::unserializeItemNode`). 7.72 `LoadObjects` loads them too.
    ItemNodeWithContents(OtbmItemNode),
}

/// One `OTBM_ITEM` node: unescaped props (`u16` type id first) and the items inside it,
/// in file order (first child = first slot).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtbmItemNode {
    pub props: Vec<u8>,
    pub children: Vec<Self>,
}

impl OtbmItemNode {
    /// The `u16` item type id at the start of the props.
    pub fn item_id(&self) -> Option<u16> {
        item_id_from_otbm_item_props(&self.props)
    }
}

/// Item-id counts from an OTBM walk (`all` includes house tiles).
#[derive(Debug, Clone, Default)]
pub struct ItemIdTally {
    pub all: HashMap<u16, u32>,
    pub house_tiles: HashMap<u16, u32>,
}

#[derive(Debug, Clone)]
pub struct TileData {
    pub position: Position,
    pub house_id: Option<u32>,
    pub tile_flags: u32,
    pub things: Vec<TileThing>,
}

#[derive(Debug, Clone)]
pub struct HouseData {
    pub id: u32,
}

#[derive(Debug, Clone)]
pub struct TownData {
    pub id: u32,
    pub name: String,
    pub temple_position: Position,
}

#[derive(Debug, Clone, Default)]
pub struct MapData {
    pub width: u16,
    pub height: u16,
    /// Filename from `OTBM_ATTR_EXT_SPAWN_FILE` (relative to OTBM directory), if set.
    pub spawn_file: Option<String>,
    /// Filename from `OTBM_ATTR_EXT_HOUSE_FILE`, if set.
    pub house_file: Option<String>,
    /// Filled by `pipeline::load_all` when `*-spawn.xml` exists (see `spawn_file` / default name; map path is configurable).
    pub spawn_zones: Vec<crate::spawns::SpawnZone>,
    pub houses: HashMap<u32, HouseData>,
    pub towns: HashMap<u32, TownData>,
    pub waypoints: HashMap<String, Position>,
}

/// Parsed OTBM kept as a node tree + file bytes. Tiles are streamed via
/// [`OtbmFile::visit_tiles`] — callers convert immediately into the runtime grid.
pub struct OtbmFile {
    path: PathBuf,
    data: Vec<u8>,
    nodes: Vec<Node>,
    pub width: u16,
    pub height: u16,
    pub spawn_file: Option<String>,
    pub house_file: Option<String>,
    pub towns: HashMap<u32, TownData>,
    pub waypoints: HashMap<String, Position>,
}

pub struct OtbmLoader;

impl OtbmLoader {
    /// Read the OTBM and parse the node tree. Does not stage tiles.
    pub fn open(path: &Path) -> Result<OtbmFile> {
        info!("Loading OTBM map from {:?}", path);
        let data = std::fs::read(path).map_err(|e| TfsRustError::Content {
            file: path.to_string_lossy().into(),
            message: e.to_string(),
        })?;
        Self::from_bytes(path, data)
    }

    /// Parse an already-read OTBM buffer. `path` is for error messages only.
    pub fn from_bytes(path: &Path, data: Vec<u8>) -> Result<OtbmFile> {
        let t0 = std::time::Instant::now();
        let nodes = parse_otb_tree(&data, path)?;
        let root = NodeRef(&nodes);
        let root_props = unescaped_props(&data, root, path)?;
        if root_props.len() < 16 {
            return Err(TfsRustError::Content {
                file: path.to_string_lossy().into_owned(),
                message: "invalid OTBM root header".to_string(),
            });
        }

        let width = u16::from_le_bytes([root_props[4], root_props[5]]);
        let height = u16::from_le_bytes([root_props[6], root_props[7]]);

        let Some(map_node) = root.children().find(|node| node.node_type == OTBM_MAP_DATA) else {
            return Err(TfsRustError::Content {
                file: path.to_string_lossy().into_owned(),
                message: "missing OTBM_MAP_DATA node".to_string(),
            });
        };

        let map_props = unescaped_props(&data, map_node, path)?;
        let (spawn_file, house_file) = parse_map_data_attributes(&map_props, path)?;

        let mut towns = HashMap::new();
        let mut waypoints = HashMap::new();
        for child in map_node.children() {
            match child.node_type {
                OTBM_TOWNS => parse_towns(&data, child, &mut towns, path)?,
                OTBM_WAYPOINTS => parse_waypoints(&data, child, &mut waypoints, path)?,
                _ => {}
            }
        }

        info!(
            width,
            height,
            elapsed_ms = t0.elapsed().as_millis(),
            "OTBM tree parsed (no tile HashMap)"
        );
        Ok(OtbmFile {
            path: path.to_path_buf(),
            data,
            nodes,
            width,
            height,
            spawn_file,
            house_file,
            towns,
            waypoints,
        })
    }
}

impl OtbmFile {
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn root(&self) -> NodeRef<'_> {
        NodeRef(&self.nodes)
    }

    /// Walk `OTBM_TILE` / `OTBM_HOUSETILE` nodes in file order.
    ///
    /// `on_tile` must convert (or copy) the slice before returning — `things` is
    /// reused for the next tile. House ids are collected from `HOUSETILE` nodes
    /// the same way `IOMap::parseTileArea` registers houses (`src/iomap.cpp`).
    pub fn visit_tiles<F>(&self, mut on_tile: F) -> Result<HashMap<u32, HouseData>>
    where
        F: FnMut(Position, Option<u32>, u32, &[TileThing]) -> Result<()>,
    {
        let Some(map_node) = self
            .root()
            .children()
            .find(|node| node.node_type == OTBM_MAP_DATA)
        else {
            return Err(TfsRustError::Content {
                file: self.path.to_string_lossy().into_owned(),
                message: "missing OTBM_MAP_DATA node".to_string(),
            });
        };

        let mut houses = HashMap::new();
        let mut things = Vec::new();
        let mut tile_props = Vec::new();
        for child in map_node.children() {
            if child.node_type == OTBM_TILE_AREA {
                parse_tile_area(
                    &self.data,
                    child,
                    &mut houses,
                    &mut things,
                    &mut tile_props,
                    &mut on_tile,
                    &self.path,
                )?;
            }
        }
        Ok(houses)
    }

    /// Metadata only (no tile stage). Spawn XML / house XML attach later.
    /// Count every item type id in tile props and nested `OTBM_ITEM` nodes.
    ///
    /// `house_tiles` counts ids on `OTBM_HOUSETILE` and their children. The repo has
    /// no `tile_store` seed blobs; those rows are not in the OTBM.
    pub fn tally_item_ids(&self) -> Result<ItemIdTally> {
        let mut tally = ItemIdTally::default();
        self.tally_node(self.root(), false, &mut tally)?;
        Ok(tally)
    }

    fn tally_node(&self, node: NodeRef<'_>, in_house: bool, tally: &mut ItemIdTally) -> Result<()> {
        let house = in_house || node.node_type == OTBM_HOUSETILE;
        if node.node_type == OTBM_ITEM {
            let props = unescaped_props(&self.data, node, &self.path)?;
            if props.len() >= 2 {
                let id = u16::from_le_bytes([props[0], props[1]]);
                *tally.all.entry(id).or_insert(0) += 1;
                if house {
                    *tally.house_tiles.entry(id).or_insert(0) += 1;
                }
            }
        } else if node.node_type == OTBM_TILE || node.node_type == OTBM_HOUSETILE {
            let props = unescaped_props(&self.data, node, &self.path)?;
            let mut cursor = if node.node_type == OTBM_HOUSETILE {
                6
            } else {
                2
            };
            while cursor < props.len() {
                let attr = props[cursor];
                cursor += 1;
                match attr {
                    OTBM_ATTR_TILE_FLAGS => cursor += 4,
                    OTBM_ATTR_ITEM => {
                        if cursor + 2 > props.len() {
                            break;
                        }
                        let id = u16::from_le_bytes([props[cursor], props[cursor + 1]]);
                        cursor += 2;
                        *tally.all.entry(id).or_insert(0) += 1;
                        if house {
                            *tally.house_tiles.entry(id).or_insert(0) += 1;
                        }
                    }
                    _ => break,
                }
            }
        }
        for child in node.children() {
            self.tally_node(child, house, tally)?;
        }
        Ok(())
    }

    pub fn map_data(&self) -> MapData {
        MapData {
            width: self.width,
            height: self.height,
            spawn_file: self.spawn_file.clone(),
            house_file: self.house_file.clone(),
            spawn_zones: Vec::new(),
            houses: HashMap::new(),
            towns: self.towns.clone(),
            waypoints: self.waypoints.clone(),
        }
    }
}

const ESCAPE: u8 = 0xFD;
const NODE_START: u8 = 0xFE;
const NODE_END: u8 = 0xFF;

const OTBM_MAP_DATA: u8 = 2;
const OTBM_TILE_AREA: u8 = 4;
const OTBM_TILE: u8 = 5;
const OTBM_ITEM: u8 = 6;
const OTBM_TOWNS: u8 = 12;
const OTBM_TOWN: u8 = 13;
const OTBM_HOUSETILE: u8 = 14;
const OTBM_WAYPOINTS: u8 = 15;
const OTBM_WAYPOINT: u8 = 16;

// src/iomap.h OTBM_AttrTypes_t
const OTBM_ATTR_DESCRIPTION: u8 = 1;
const OTBM_ATTR_TILE_FLAGS: u8 = 3;
const OTBM_ATTR_ITEM: u8 = 9;
const OTBM_ATTR_EXT_SPAWN_FILE: u8 = 11;
const OTBM_ATTR_EXT_HOUSE_FILE: u8 = 13;

/// One node of the file. All nodes lie in a single `Vec` in file order, so the nodes inside
/// a node come right after it.
///
/// One allocation on purpose. With a `Vec` of children in each node, the freed tree left
/// hundreds of MB of gaps among the tiles and items of the map, which the allocator never
/// gave back to the system (930 MB on a map with 9.4 million tiles).
#[derive(Debug, Clone)]
struct Node {
    node_type: u8,
    props_begin: u32,
    props_end: u32,
    /// How many nodes this one spans: itself and everything inside it.
    span: u32,
}

/// A node (the first of the slice) with everything inside it (the rest).
#[derive(Clone, Copy)]
struct NodeRef<'a>(&'a [Node]);

impl<'a> NodeRef<'a> {
    /// The nodes directly inside this one, in file order.
    fn children(self) -> impl Iterator<Item = NodeRef<'a>> {
        let mut rest = &self.0[1..];
        std::iter::from_fn(move || {
            let span = rest.first()?.span as usize;
            let (child, after) = rest.split_at(span);
            rest = after;
            Some(NodeRef(child))
        })
    }

    fn has_children(self) -> bool {
        self.0.len() > 1
    }
}

impl std::ops::Deref for NodeRef<'_> {
    type Target = Node;

    fn deref(&self) -> &Node {
        &self.0[0]
    }
}

fn parse_map_data_attributes(
    props: &[u8],
    path: &Path,
) -> Result<(Option<String>, Option<String>)> {
    let mut cursor = 0usize;
    let mut spawn = None;
    let mut house = None;
    while cursor < props.len() {
        let attr = read_u8_at(props, &mut cursor, path)?;
        match attr {
            OTBM_ATTR_DESCRIPTION => {
                let _desc = read_prop_string(props, &mut cursor, path)?;
            }
            OTBM_ATTR_EXT_SPAWN_FILE => {
                spawn = Some(read_prop_string(props, &mut cursor, path)?);
            }
            OTBM_ATTR_EXT_HOUSE_FILE => {
                house = Some(read_prop_string(props, &mut cursor, path)?);
            }
            _ => {
                return Err(TfsRustError::Content {
                    file: path.to_string_lossy().into_owned(),
                    message: format!("unknown OTBM map data attribute {attr} (see src/iomap.cpp)"),
                });
            }
        }
    }
    Ok((spawn, house))
}

/// The nodes of the file in file order, the root first.
fn parse_otb_tree(data: &[u8], path: &Path) -> Result<Vec<Node>> {
    let error = |message: &str| TfsRustError::Content {
        file: path.to_string_lossy().into_owned(),
        message: message.to_string(),
    };
    if data.len() < 6 {
        return Err(error("OTBM file too small"));
    }
    // `Node` keeps its offsets as `u32`.
    if u32::try_from(data.len()).is_err() {
        return Err(error("OTBM file over 4 GB"));
    }

    let id = &data[0..4];
    if id != b"OTBM" && id != [0, 0, 0, 0] {
        return Err(error("invalid OTBM identifier"));
    }

    if data[4] != NODE_START {
        return Err(error("invalid OTBM root start marker"));
    }

    let mut nodes: Vec<Node> = Vec::new();
    // Indices of the nodes that have not ended yet, the root first.
    let mut open: Vec<usize> = Vec::new();
    let mut idx = 4;
    while idx < data.len() {
        match data[idx] {
            marker @ (NODE_START | NODE_END) => {
                // The props of a node end at its first child or at its own end.
                if let Some(&at) = open.last()
                    && at + 1 == nodes.len()
                {
                    nodes[at].props_end = idx as u32;
                }
                if marker == NODE_START {
                    let Some(&node_type) = data.get(idx + 1) else {
                        return Err(error("missing node type"));
                    };
                    idx += 2;
                    open.push(nodes.len());
                    nodes.push(Node {
                        node_type,
                        props_begin: idx as u32,
                        props_end: idx as u32,
                        span: 1,
                    });
                } else {
                    idx += 1;
                    if let Some(at) = open.pop() {
                        nodes[at].span = (nodes.len() - at) as u32;
                    }
                    // What follows the root is not read.
                    if open.is_empty() {
                        break;
                    }
                }
            }
            ESCAPE => idx += 2,
            _ => idx += 1,
        }
    }
    // Only the root may miss its end marker.
    if open.len() > 1 {
        return Err(error("unterminated child node"));
    }
    nodes[0].span = nodes.len() as u32;
    Ok(nodes)
}

fn unescape_props_into(
    data: &[u8],
    node: NodeRef<'_>,
    out: &mut Vec<u8>,
    path: &Path,
) -> Result<()> {
    let (begin, end) = (node.props_begin as usize, node.props_end as usize);
    if begin > end || end > data.len() {
        return Err(TfsRustError::Content {
            file: path.to_string_lossy().into_owned(),
            message: "invalid OTBM property range".to_string(),
        });
    }
    out.clear();
    let need = end - begin;
    if out.capacity() < need {
        out.reserve(need);
    }
    let mut idx = begin;
    while idx < end {
        let b = data[idx];
        if b == ESCAPE {
            idx += 1;
            if idx >= end {
                return Err(TfsRustError::Content {
                    file: path.to_string_lossy().into_owned(),
                    message: "dangling OTBM escape in props".to_string(),
                });
            }
            out.push(data[idx]);
        } else {
            out.push(b);
        }
        idx += 1;
    }
    Ok(())
}

fn unescaped_props(data: &[u8], node: NodeRef<'_>, path: &Path) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    unescape_props_into(data, node, &mut out, path)?;
    Ok(out)
}

fn parse_tile_area<F>(
    data: &[u8],
    area: NodeRef<'_>,
    houses: &mut HashMap<u32, HouseData>,
    things: &mut Vec<TileThing>,
    tile_props: &mut Vec<u8>,
    on_tile: &mut F,
    path: &Path,
) -> Result<()>
where
    F: FnMut(Position, Option<u32>, u32, &[TileThing]) -> Result<()>,
{
    let props = unescaped_props(data, area, path)?;
    if props.len() < 5 {
        return Err(TfsRustError::Content {
            file: path.to_string_lossy().into_owned(),
            message: "invalid tile area props".to_string(),
        });
    }
    let base_x = u16::from_le_bytes([props[0], props[1]]);
    let base_y = u16::from_le_bytes([props[2], props[3]]);
    let z = props[4];

    for tile in area.children() {
        if tile.node_type != OTBM_TILE && tile.node_type != OTBM_HOUSETILE {
            continue;
        }
        unescape_props_into(data, tile, tile_props, path)?;
        if tile_props.len() < 2 {
            continue;
        }
        let x = base_x.saturating_add(u16::from(tile_props[0]));
        let y = base_y.saturating_add(u16::from(tile_props[1]));
        let mut house_id = None;
        let mut cursor = 2usize;
        if tile.node_type == OTBM_HOUSETILE {
            if tile_props.len() < 6 {
                return Err(TfsRustError::Content {
                    file: path.to_string_lossy().into_owned(),
                    message: "housetile missing house id".to_string(),
                });
            }
            let id =
                u32::from_le_bytes([tile_props[2], tile_props[3], tile_props[4], tile_props[5]]);
            house_id = Some(id);
            houses.entry(id).or_insert(HouseData { id });
            cursor = 6;
        }

        let mut tile_flags: u32 = 0;
        things.clear();

        while cursor < tile_props.len() {
            let attr = read_u8_at(tile_props, &mut cursor, path)?;
            match attr {
                OTBM_ATTR_TILE_FLAGS => {
                    let flags = read_u32_at(tile_props, &mut cursor, path)?;
                    tile_flags = flags;
                }
                OTBM_ATTR_ITEM => {
                    let id = read_u16_at(tile_props, &mut cursor, path)?;
                    things.push(TileThing::EmbeddedItemId(id));
                }
                other => {
                    return Err(TfsRustError::Content {
                        file: path.to_string_lossy().into_owned(),
                        message: format!(
                            "unknown tile attribute {other} at ({x},{y},{z}) (src/iomap.cpp)"
                        ),
                    });
                }
            }
        }

        for item_node in tile.children() {
            if item_node.node_type != OTBM_ITEM {
                return Err(TfsRustError::Content {
                    file: path.to_string_lossy().into_owned(),
                    message: format!("expected OTBM_ITEM child at ({x},{y},{z})"),
                });
            }
            let raw = unescaped_props(data, item_node, path)?;
            if !item_node.has_children() {
                things.push(TileThing::ItemNodeProps(raw));
            } else {
                let children = item_node_children(data, item_node, (x, y, z), path)?;
                things.push(TileThing::ItemNodeWithContents(OtbmItemNode {
                    props: raw,
                    children,
                }));
            }
        }

        on_tile(Position::new(x, y, z), house_id, tile_flags, things)?;
    }
    Ok(())
}

/// The `OTBM_ITEM` children of an item node, recursively (container contents).
fn item_node_children(
    data: &[u8],
    node: NodeRef<'_>,
    at: (u16, u16, u8),
    path: &Path,
) -> Result<Vec<OtbmItemNode>> {
    let mut out = Vec::new();
    for child in node.children() {
        if child.node_type != OTBM_ITEM {
            let (x, y, z) = at;
            return Err(TfsRustError::Content {
                file: path.to_string_lossy().into_owned(),
                message: format!("expected OTBM_ITEM inside an item at ({x},{y},{z})"),
            });
        }
        out.push(OtbmItemNode {
            props: unescaped_props(data, child, path)?,
            children: item_node_children(data, child, at, path)?,
        });
    }
    Ok(out)
}

fn parse_towns(
    data: &[u8],
    towns: NodeRef<'_>,
    out: &mut HashMap<u32, TownData>,
    path: &Path,
) -> Result<()> {
    for town in towns.children() {
        if town.node_type != OTBM_TOWN {
            continue;
        }
        let props = unescaped_props(data, town, path)?;
        let mut cursor = 0usize;
        if props.len() < 4 {
            continue;
        }
        let id = read_u32_at_slice(&props, &mut cursor, path)?;
        let name = read_prop_string(&props, &mut cursor, path)?;
        let x = read_u16_at_slice(&props, &mut cursor, path)?;
        let y = read_u16_at_slice(&props, &mut cursor, path)?;
        let z = read_u8_at_slice(&props, &mut cursor, path)?;
        out.insert(
            id,
            TownData {
                id,
                name,
                temple_position: Position::new(x, y, z),
            },
        );
    }
    Ok(())
}

fn parse_waypoints(
    data: &[u8],
    waypoints: NodeRef<'_>,
    out: &mut HashMap<String, Position>,
    path: &Path,
) -> Result<()> {
    for waypoint in waypoints.children() {
        if waypoint.node_type != OTBM_WAYPOINT {
            continue;
        }
        let props = unescaped_props(data, waypoint, path)?;
        let mut cursor = 0usize;
        let name = read_prop_string(&props, &mut cursor, path)?;
        let x = read_u16_at_slice(&props, &mut cursor, path)?;
        let y = read_u16_at_slice(&props, &mut cursor, path)?;
        let z = read_u8_at_slice(&props, &mut cursor, path)?;
        out.insert(name, Position::new(x, y, z));
    }
    Ok(())
}

fn read_u8_at(data: &[u8], cursor: &mut usize, path: &Path) -> Result<u8> {
    if *cursor >= data.len() {
        return Err(TfsRustError::Content {
            file: path.to_string_lossy().into_owned(),
            message: "unexpected EOF in OTBM props".to_string(),
        });
    }
    let v = data[*cursor];
    *cursor += 1;
    Ok(v)
}

fn read_u16_at(data: &[u8], cursor: &mut usize, path: &Path) -> Result<u16> {
    let lo = read_u8_at(data, cursor, path)?;
    let hi = read_u8_at(data, cursor, path)?;
    Ok(u16::from_le_bytes([lo, hi]))
}

fn read_u32_at(data: &[u8], cursor: &mut usize, path: &Path) -> Result<u32> {
    let b0 = read_u8_at(data, cursor, path)?;
    let b1 = read_u8_at(data, cursor, path)?;
    let b2 = read_u8_at(data, cursor, path)?;
    let b3 = read_u8_at(data, cursor, path)?;
    Ok(u32::from_le_bytes([b0, b1, b2, b3]))
}

fn read_u32_at_slice(data: &[u8], cursor: &mut usize, path: &Path) -> Result<u32> {
    read_u32_at(data, cursor, path)
}

fn read_u16_at_slice(data: &[u8], cursor: &mut usize, path: &Path) -> Result<u16> {
    read_u16_at(data, cursor, path)
}

fn read_u8_at_slice(data: &[u8], cursor: &mut usize, path: &Path) -> Result<u8> {
    read_u8_at(data, cursor, path)
}

fn read_prop_string(data: &[u8], cursor: &mut usize, path: &Path) -> Result<String> {
    let len = read_u16_at(data, cursor, path)? as usize;
    if *cursor + len > data.len() {
        return Err(TfsRustError::Content {
            file: path.to_string_lossy().into_owned(),
            message: "unexpected EOF reading string".to_string(),
        });
    }
    let value = String::from_utf8_lossy(&data[*cursor..*cursor + len]).to_string();
    *cursor += len;
    Ok(value)
}

// --- OTBM item stream ids (C++ `Item::CreateItem(PropStream&)` — `src/item.cpp`) ---

/// First `u16` of an `OTBM_ITEM` props buffer is the item type id.
/// Map bytes are already persistent client ids; the PVP pair remap lives in the cutover rewriter.
pub fn item_id_from_otbm_item_props(raw: &[u8]) -> Option<u16> {
    if raw.len() < 2 {
        return None;
    }
    Some(u16::from_le_bytes([raw[0], raw[1]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_escaped(out: &mut Vec<u8>, b: u8) {
        if b == ESCAPE || b == NODE_START || b == NODE_END {
            out.push(ESCAPE);
        }
        out.push(b);
    }

    fn emit_node(out: &mut Vec<u8>, ty: u8, props: &[u8], children: impl FnOnce(&mut Vec<u8>)) {
        out.push(NODE_START);
        out.push(ty);
        for &b in props {
            push_escaped(out, b);
        }
        children(out);
        out.push(NODE_END);
    }

    fn fixture_bytes() -> Vec<u8> {
        let mut body = Vec::new();
        let mut root_props = Vec::new();
        root_props.extend_from_slice(&2u32.to_le_bytes());
        root_props.extend_from_slice(&256u16.to_le_bytes());
        root_props.extend_from_slice(&256u16.to_le_bytes());
        root_props.extend_from_slice(&3u32.to_le_bytes());
        root_props.extend_from_slice(&57u32.to_le_bytes());

        emit_node(&mut body, 0, &root_props, |root| {
            emit_node(root, OTBM_MAP_DATA, &[], |map| {
                let mut area_props = Vec::new();
                area_props.extend_from_slice(&100u16.to_le_bytes());
                area_props.extend_from_slice(&100u16.to_le_bytes());
                area_props.push(7);
                emit_node(map, OTBM_TILE_AREA, &area_props, |area| {
                    let mut tile_props = vec![0u8, 0];
                    tile_props.push(OTBM_ATTR_ITEM);
                    tile_props.extend_from_slice(&100u16.to_le_bytes());
                    emit_node(area, OTBM_TILE, &tile_props, |_| {});

                    let mut house_props = vec![1u8, 0];
                    house_props.extend_from_slice(&7u32.to_le_bytes());
                    emit_node(area, OTBM_HOUSETILE, &house_props, |tile| {
                        emit_node(tile, OTBM_ITEM, &100u16.to_le_bytes(), |_| {});
                    });
                });

                emit_node(map, OTBM_TOWNS, &[], |towns| {
                    let mut props = Vec::new();
                    props.extend_from_slice(&1u32.to_le_bytes());
                    let name = b"Thais";
                    props.extend_from_slice(&(name.len() as u16).to_le_bytes());
                    props.extend_from_slice(name);
                    props.extend_from_slice(&100u16.to_le_bytes());
                    props.extend_from_slice(&100u16.to_le_bytes());
                    props.push(7);
                    emit_node(towns, OTBM_TOWN, &props, |_| {});
                });

                emit_node(map, OTBM_WAYPOINTS, &[], |wps| {
                    let mut props = Vec::new();
                    let name = b"depot";
                    props.extend_from_slice(&(name.len() as u16).to_le_bytes());
                    props.extend_from_slice(name);
                    props.extend_from_slice(&110u16.to_le_bytes());
                    props.extend_from_slice(&120u16.to_le_bytes());
                    props.push(7);
                    emit_node(wps, OTBM_WAYPOINT, &props, |_| {});
                });
            });
        });

        let mut file = b"OTBM".to_vec();
        file.extend_from_slice(&body);
        file
    }

    fn fixture() -> OtbmFile {
        OtbmLoader::from_bytes(Path::new("tiny.otbm"), fixture_bytes()).expect("parse fixture")
    }

    #[test]
    fn open_parses_towns_and_waypoints_without_staging_tiles() {
        let otbm = fixture();
        assert_eq!(otbm.width, 256);
        assert_eq!(otbm.height, 256);
        assert_eq!(otbm.towns.len(), 1);
        assert_eq!(otbm.towns[&1].name, "Thais");
        assert_eq!(
            otbm.waypoints.get("depot"),
            Some(&Position::new(110, 120, 7))
        );
        let meta = otbm.map_data();
        assert!(meta.houses.is_empty());
        assert!(meta.spawn_zones.is_empty());
    }

    #[test]
    fn visit_tiles_streams_file_order_and_house_ids() {
        let otbm = fixture();
        let mut seen = Vec::new();
        let houses = otbm
            .visit_tiles(|pos, house_id, flags, things| {
                seen.push((pos, house_id, flags, things.to_vec()));
                Ok(())
            })
            .expect("visit");
        assert_eq!(houses.len(), 1);
        assert!(houses.contains_key(&7));
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].0, Position::new(100, 100, 7));
        assert_eq!(seen[0].1, None);
        assert!(matches!(
            seen[0].3.as_slice(),
            [TileThing::EmbeddedItemId(100)]
        ));
        assert_eq!(seen[1].0, Position::new(101, 100, 7));
        assert_eq!(seen[1].1, Some(7));
        match seen[1].3.as_slice() {
            [TileThing::ItemNodeProps(raw)] => {
                assert_eq!(raw.as_slice(), [100u8, 0]);
            }
            other => panic!("expected item-node props, got {other:?}"),
        }
        let mut n = 0usize;
        otbm.visit_tiles(|_, _, _, _| {
            n += 1;
            Ok(())
        })
        .expect("second visit");
        assert_eq!(n, 2);
    }

    #[test]
    fn visit_tiles_keeps_container_contents_in_file_order() {
        let mut body = Vec::new();
        let mut root_props = Vec::new();
        root_props.extend_from_slice(&2u32.to_le_bytes());
        root_props.extend_from_slice(&256u16.to_le_bytes());
        root_props.extend_from_slice(&256u16.to_le_bytes());
        root_props.extend_from_slice(&3u32.to_le_bytes());
        root_props.extend_from_slice(&57u32.to_le_bytes());
        emit_node(&mut body, 0, &root_props, |root| {
            emit_node(root, OTBM_MAP_DATA, &[], |map| {
                let mut area = Vec::new();
                area.extend_from_slice(&100u16.to_le_bytes());
                area.extend_from_slice(&100u16.to_le_bytes());
                area.push(7);
                emit_node(map, OTBM_TILE_AREA, &area, |tiles| {
                    emit_node(tiles, OTBM_TILE, &[0, 0], |tile| {
                        // A chest (2472) holding a bag (2853) with a coin, then a book.
                        emit_node(tile, OTBM_ITEM, &2472u16.to_le_bytes(), |chest| {
                            emit_node(chest, OTBM_ITEM, &2853u16.to_le_bytes(), |bag| {
                                emit_node(bag, OTBM_ITEM, &3031u16.to_le_bytes(), |_| {});
                            });
                            emit_node(chest, OTBM_ITEM, &2834u16.to_le_bytes(), |_| {});
                        });
                    });
                });
            });
        });
        let mut file = b"OTBM".to_vec();
        file.extend_from_slice(&body);
        let otbm = OtbmLoader::from_bytes(Path::new("nested.otbm"), file).expect("parse");
        let mut seen = Vec::new();
        otbm.visit_tiles(|_, _, _, things| {
            seen.extend_from_slice(things);
            Ok(())
        })
        .expect("visit");
        let [TileThing::ItemNodeWithContents(chest)] = seen.as_slice() else {
            panic!("expected one container node, got {seen:?}");
        };
        assert_eq!(chest.item_id(), Some(2472));
        let ids: Vec<_> = chest
            .children
            .iter()
            .map(super::OtbmItemNode::item_id)
            .collect();
        assert_eq!(ids, vec![Some(2853), Some(2834)]);
        assert_eq!(chest.children[0].children[0].item_id(), Some(3031));
        assert!(chest.children[1].children.is_empty());
    }

    fn open_error(bytes: Vec<u8>) -> String {
        match OtbmLoader::from_bytes(Path::new("bad.otbm"), bytes) {
            Ok(_) => panic!("a damaged map must not load"),
            Err(e) => e.to_string(),
        }
    }

    #[test]
    fn a_map_cut_off_inside_a_node_does_not_load() {
        let whole = fixture_bytes();
        // Without its last byte only the root is open, and every other node is complete.
        let root_open = whole[..whole.len() - 1].to_vec();
        let otbm = OtbmLoader::from_bytes(Path::new("cut.otbm"), root_open).expect("root open");
        assert_eq!(otbm.towns.len(), 1);
        // One byte less and the map data node is open too.
        let cut = open_error(whole[..whole.len() - 2].to_vec());
        assert!(cut.contains("unterminated child node"), "{cut}");
        // Cut right after the start marker of the map data node.
        let start = whole
            .windows(2)
            .position(|w| w == [NODE_START, OTBM_MAP_DATA])
            .expect("map data node");
        let cut = open_error(whole[..=start].to_vec());
        assert!(cut.contains("missing node type"), "{cut}");
    }

    #[test]
    fn marker_bytes_in_props_do_not_open_or_close_nodes() {
        let mut root_props = vec![0u8; 16];
        root_props[4..8].copy_from_slice(&[NODE_START, NODE_END, ESCAPE, 0]);
        let mut file = b"OTBM".to_vec();
        emit_node(&mut file, 0, &root_props, |root| {
            emit_node(root, OTBM_MAP_DATA, &[], |map| {
                let area = [NODE_START, 0, NODE_END, 0, 7];
                emit_node(map, OTBM_TILE_AREA, &area, |tiles| {
                    for dx in [0, 1] {
                        emit_node(tiles, OTBM_TILE, &[dx, 0], |tile| {
                            emit_node(tile, OTBM_ITEM, &[NODE_END, ESCAPE], |_| {});
                        });
                    }
                });
            });
        });
        // What follows the root is not part of the map.
        file.extend_from_slice(&[NODE_START, 9, NODE_END]);
        let otbm = OtbmLoader::from_bytes(Path::new("markers.otbm"), file).expect("parse");
        assert_eq!((otbm.width, otbm.height), (0xFFFE, 0x00FD));
        let mut seen = Vec::new();
        otbm.visit_tiles(|pos, _, _, things| {
            let [TileThing::ItemNodeProps(raw)] = things else {
                panic!("expected one item, got {things:?}");
            };
            seen.push((pos, item_id_from_otbm_item_props(raw)));
            Ok(())
        })
        .expect("visit");
        let id = Some(0xFDFF);
        assert_eq!(
            seen,
            vec![
                (Position::new(0xFE, 0xFF, 7), id),
                (Position::new(0xFF, 0xFF, 7), id),
            ]
        );
    }
}
