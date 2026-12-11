//! `tfs-map-render <data dir> <out dir> [map name]`
//!
//! Walks `<data dir>/world/<map name>.otbm` once and writes one minimap-style PNG per
//! floor (one pixel per field) into `<out dir>`, for the dashboard's heat map
//! (`TFS_DASH_MAP_DIR`). Run it again after the map changes. It needs no database and
//! no client files.

mod raster;
mod shade;

use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use tfs_rust_common::ProtocolVersion;
use tfs_rust_common::item_type_id::ItemTypeId;
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::otbm::{OtbmLoader, TileThing, item_id_from_otbm_item_props};

use crate::raster::Canvas;
use crate::shade::{Thing, field_shade};

fn thing_id(thing: &TileThing) -> Option<u16> {
    match thing {
        TileThing::EmbeddedItemId(id) => Some(*id),
        TileThing::ItemNodeProps(props) => item_id_from_otbm_item_props(props),
        TileThing::ItemNodeWithContents(node) => node.item_id(),
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(data_dir), Some(out_dir)) = (args.first(), args.get(1)) else {
        bail!("usage: tfs-map-render <data dir> <out dir> [map name, default forgotten]");
    };
    let map_name = args.get(2).map_or("forgotten", String::as_str);
    let data_dir = PathBuf::from(data_dir);
    let out_dir = PathBuf::from(out_dir);

    let items_path = ItemDatabase::ron_path(&data_dir, ProtocolVersion::V772);
    let items = ItemDatabase::load_ron(&items_path)
        .with_context(|| format!("load {}", items_path.display()))?;
    let map_path = data_dir.join("world").join(format!("{map_name}.otbm"));
    let map =
        OtbmLoader::open(&map_path).with_context(|| format!("open {}", map_path.display()))?;

    let mut canvas = Canvas::default();
    let mut things: Vec<Thing<'_>> = Vec::new();
    map.visit_tiles(|pos, _house, _flags, stack| {
        things.clear();
        for id in stack.iter().filter_map(thing_id) {
            if let Some(item) = items.items.get(&ItemTypeId(id)) {
                things.push(Thing {
                    name: item.name.as_str(),
                    ground: item.is_ground_tile(),
                    blocks: item.is_unpassable(),
                    changes_floor: item.floor_change != 0,
                });
            }
        }
        canvas.put(pos.x, pos.y, pos.z, field_shade(&things));
        Ok(())
    })
    .with_context(|| format!("read {}", map_path.display()))?;

    let floors = canvas.write(&out_dir)?;
    let bounds = canvas.bounds().context("no fields")?;
    println!(
        "{} fields on {} floors, {} x {} from x {} y {}, written to {}",
        canvas.len(),
        floors.len(),
        bounds.width,
        bounds.height,
        bounds.x,
        bounds.y,
        out_dir.display()
    );
    Ok(())
}
