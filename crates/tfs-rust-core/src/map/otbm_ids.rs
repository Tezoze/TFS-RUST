//! Action and unique ids of every map item, without building the map: lets tools and the
//! parity lab put the map editor's ids on items they lay themselves.

use std::collections::HashMap;
use tfs_rust_common::ItemTypeId;

use tfs_rust_common::Position;
use tfs_rust_common::error::Result;
use tfs_rust_content::otbm::{OtbmFile, TileThing};

/// One map item with an action id, unique id or teleport destination.
#[derive(Debug, Clone, Copy)]
pub struct MapItemIds {
    pub item_type: ItemTypeId,
    pub action_id: u16,
    pub unique_id: u16,
    pub tele_dest: Option<Position>,
}

/// Every item with an action id, unique id or teleport destination, by field, in tile
/// order.
pub fn map_item_ids(otbm: &OtbmFile) -> Result<HashMap<Position, Vec<MapItemIds>>> {
    let mut out: HashMap<Position, Vec<MapItemIds>> = HashMap::new();
    otbm.visit_tiles(|pos, _, _, things| {
        for thing in things {
            let props = match thing {
                TileThing::ItemNodeProps(props) => props,
                TileThing::ItemNodeWithContents(node) => &node.props,
                TileThing::EmbeddedItemId(_) => continue,
            };
            let Some((id, blob)) = props.split_first_chunk::<2>() else {
                continue;
            };
            let Ok(parsed) = crate::item::blob::parse_otbm_item_blob(blob, false) else {
                continue;
            };
            let ids = MapItemIds {
                item_type: ItemTypeId(u16::from_le_bytes(*id)),
                action_id: parsed.attrs.get_action_id(),
                unique_id: parsed.attrs.get_unique_id(),
                tele_dest: parsed.attrs.tele_dest(),
            };
            if ids.action_id != 0 || ids.unique_id != 0 || ids.tele_dest.is_some() {
                out.entry(pos).or_default().push(ids);
            }
        }
        Ok(())
    })?;
    Ok(out)
}
