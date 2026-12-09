//! Action and unique ids of every map item, without building the map: lets tools and the
//! parity lab put the map editor's ids on items they lay themselves.

use std::collections::HashMap;

use tfs_rust_common::Position;
use tfs_rust_common::error::Result;
use tfs_rust_content::otbm::{OtbmFile, TileThing};

/// One map item with an action or unique id: `(item type, action id, unique id)`.
pub type MapItemIds = (u16, u16, u16);

/// Every item with an action or unique id, by field, in tile order.
pub fn map_item_ids(otbm: &OtbmFile) -> Result<HashMap<Position, Vec<MapItemIds>>> {
    let mut out: HashMap<Position, Vec<MapItemIds>> = HashMap::new();
    otbm.visit_tiles(|pos, _, _, things| {
        for thing in things {
            let TileThing::ItemNodeProps(props) = thing else {
                continue;
            };
            let Some((id, blob)) = props.split_first_chunk::<2>() else {
                continue;
            };
            let Ok(parsed) = crate::item::blob::parse_otbm_item_blob(blob, false) else {
                continue;
            };
            let (aid, uid) = (parsed.attrs.get_action_id(), parsed.attrs.get_unique_id());
            if aid != 0 || uid != 0 {
                out.entry(pos)
                    .or_default()
                    .push((u16::from_le_bytes(*id), aid, uid));
            }
        }
        Ok(())
    })?;
    Ok(out)
}
