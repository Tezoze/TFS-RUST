//! Every lever script of `forgotten.otbm` has its lever on `map750.otbm` too. The map was
//! saved while some levers stood pulled, and a conversion once left those without a script.

use std::collections::BTreeSet;
use std::path::Path;

use tfs_rust_content::otbm::{OtbmLoader, TileThing};

const ACTION_ID: u8 = 4;
/// Levers and other objects that scripts in `data/scripts/actions/map` are bound to.
const SCRIPTS: std::ops::Range<u16> = 2000..3000;
/// The inner door of Banuta: that part of the city is not on the older map.
const NOT_THERE: [u16; 2] = [2005, 2006];

fn script_ids(map: &str) -> BTreeSet<u16> {
    let mut ids = BTreeSet::new();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/world");
    OtbmLoader::open(&path.join(map))
        .expect("map")
        .visit_tiles(|_, _, _, things| {
            for thing in things {
                let props = match thing {
                    TileThing::EmbeddedItemId(_) => continue,
                    TileThing::ItemNodeProps(p) => p,
                    TileThing::ItemNodeWithContents(n) => &n.props,
                };
                // The type, then the action id: levers have nothing before it.
                if let [_, _, ACTION_ID, lo, hi, ..] = props.as_slice() {
                    ids.insert(u16::from_le_bytes([*lo, *hi]));
                }
            }
            Ok(())
        })
        .expect("tiles");
    ids.retain(|id| SCRIPTS.contains(id));
    ids
}

#[test]
fn every_lever_script_has_its_lever_on_the_older_map() {
    let (new, old) = (script_ids("forgotten.otbm"), script_ids("map750.otbm"));
    assert!(new.len() > 70, "only {} scripts found", new.len());
    let missing: Vec<u16> = new.difference(&old).copied().collect();
    assert_eq!(missing, NOT_THERE);
}
