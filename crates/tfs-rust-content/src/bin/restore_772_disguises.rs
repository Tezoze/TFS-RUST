//! Put the 7.72 `Disguise` types back on `data/world/forgotten.otbm`.
//!
//! Usage: `restore-772-disguises <7.72 map dir with *.sec> [otbm]`. The disguise pairs
//! come from `data/items/772/items.ron` (`disguise`). Rewrites the OTBM in place and
//! prints what it restored and any 7.72 spot it could not place.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::otbm_disguise::{restore_disguises, sec_disguise_spots};

/// Types put back. Rust runs these natively from `items.ron` and the 7.72 floor rules:
/// directional stairs, blocking sandstone, burning fires, the passable ominous pillar and
/// the fixed box. Levers, quest chests, fished water, dig sand, drawbridges and the rest
/// keep their lookalike: the TFS scripts check the lookalike's id, and 7.72 drives them
/// with `moveuse.dat` rules Rust does not run.
const RESTORE: &[u16] = &[
    426, 427, 451, 465, 466, 467, 471, 472, 473, 474, 2139, 2141, 2142, 2143, 2149, 2150, 2151,
    2217, 2470,
];

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut args = std::env::args().skip(1);
    let sec_dir = PathBuf::from(args.next().expect("7.72 map dir"));
    let otbm = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("data/world/forgotten.otbm"));

    let db = ItemDatabase::load_ron(&root.join("data/items/772/items.ron")).expect("items.ron");
    let disguise: HashMap<u16, u16> = db
        .items
        .iter()
        .filter(|(id, t)| t.client_id != **id && RESTORE.contains(id))
        .map(|(id, t)| (*id, t.client_id))
        .collect();
    let spots = sec_disguise_spots(&sec_dir, &disguise).expect("sec files");
    let data = std::fs::read(&otbm).expect("read otbm");
    let (out, stats) = restore_disguises(&data, &spots).expect("rewrite");

    let restored: BTreeMap<u16, u32> = stats.restored.iter().map(|(k, v)| (*k, *v)).collect();
    let mut missing: BTreeMap<u16, u32> = BTreeMap::new();
    for (_, s) in &stats.missing {
        *missing.entry(s.source).or_insert(0) += 1;
    }
    for (id, n) in &restored {
        println!("restored {id} x{n}");
    }
    for (id, n) in &missing {
        println!("missing {id} x{n}");
    }
    for (pos, s) in stats.missing.iter().take(20) {
        println!("  e.g. {pos:?} {s:?}");
    }
    std::fs::write(&otbm, out).expect("write otbm");
}
