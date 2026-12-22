//! `data/items/items.ron` against the 7.72 `objects.srv`, type by type.
//!
//! `objects.srv` is not in the repository: without it (`TFS_OBJECTS_SRV`,
//! `TFS_REFERENCE_DIR` or `reference/`) the test passes without comparing anything.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use tfs_rust_common::ItemTypeId;
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::objects_srv::resolve_objects_srv_path;

/// Types below 100 are body containers there and fluids here. The 7.72 client ends at 5089.
const TYPES: std::ops::RangeInclusive<u16> = 100..=5089;

/// The cuckoo clock 2663 expires into itself in `objects.srv` and would call for ever; ours
/// goes back to 2662, as the hanging clocks 2664 and 2668 do.
const CUCKOO_CLOCK: u16 = 2663;

#[derive(Default)]
struct SrvType {
    name: String,
    description: String,
    flags: HashSet<String>,
    attributes: HashMap<String, i64>,
}

impl SrvType {
    fn has(&self, flag: &str) -> bool {
        self.flags.contains(flag)
    }

    /// The first of `names` the type has, else 0.
    fn number(&self, names: &[&str]) -> i64 {
        names
            .iter()
            .find_map(|name| self.attributes.get(*name).copied())
            .unwrap_or(0)
    }
}

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn objects_srv() -> Option<PathBuf> {
    resolve_objects_srv_path().or_else(|| {
        let path = data_dir().join("../reference/cipsoft-772/runtime/dat/objects.srv");
        path.is_file().then_some(path)
    })
}

fn parse(text: &str) -> BTreeMap<u16, SrvType> {
    let mut types: BTreeMap<u16, SrvType> = BTreeMap::new();
    let mut id = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let list = || value.trim_matches(['{', '}']).split(',').map(str::trim);
        if key.trim() == "TypeID" {
            id = value
                .split_whitespace()
                .next()
                .and_then(|id| id.parse::<u16>().ok());
            continue;
        }
        let Some(id) = id else { continue };
        let row = types.entry(id).or_default();
        match key.trim() {
            "Name" => row.name = value.trim_matches('"').to_string(),
            "Description" => row.description = value.trim_matches('"').to_string(),
            "Flags" => row.flags = list().map(str::to_string).collect(),
            "Attributes" => {
                row.attributes = list()
                    .filter_map(|pair| pair.split_once('='))
                    .filter_map(|(name, n)| Some((name.trim().to_string(), n.trim().parse().ok()?)))
                    .collect();
            }
            _ => {}
        }
    }
    types
}

#[test]
fn items_ron_matches_objects_srv() {
    let Some(path) = objects_srv() else {
        eprintln!("objects.srv not found: nothing compared");
        return;
    };
    let bytes = std::fs::read(&path).expect("objects.srv");
    let types = parse(&String::from_utf8_lossy(&bytes));
    let items = ItemDatabase::load_ron(&ItemDatabase::base_path(&data_dir())).expect("items.ron");

    let mut wrong = Vec::new();
    let mut compared = 0;
    for id in TYPES {
        let (srv, item) = match (types.get(&id), items.items.get(&ItemTypeId(id))) {
            (Some(srv), Some(item)) => (srv, item),
            (None, None) => continue,
            (srv, _) => {
                wrong.push(format!(
                    "{id}: only in {}",
                    srv.map_or("items.ron", |_| "objects.srv")
                ));
                continue;
            }
        };
        compared += 1;

        let name = format!("{} {}", item.article, item.name);
        let texts = [
            ("name", srv.name.trim(), name.trim()),
            (
                "description",
                srv.description.trim_end_matches('.'),
                item.description.trim_end_matches('.'),
            ),
        ];
        for (what, theirs, ours) in texts {
            if theirs != ours {
                wrong.push(format!("{id} {what}: {theirs:?} is {ours:?}"));
            }
        }

        let bottom = srv.has("Bottom");
        let flags = [
            ("Bank", item.is_ground_tile()),
            ("Unpass", item.block_solid()),
            ("Unmove", !item.moveable()),
            ("Unthrow", item.block_projectile()),
            ("Unlay", item.is_unlay()),
            ("Avoid", item.is_avoid()),
            ("Height", item.has_height()),
            ("Cumulative", item.stackable()),
            ("Rotate", item.rotatable()),
            ("Hang", item.is_hangable()),
            ("HookEast", item.is_vertical()),
            ("HookSouth", item.is_horizontal()),
            ("Light", item.has_light_flag()),
            ("MultiUse", item.useable()),
            ("ForceUse", item.force_use()),
            ("Container", item.is_container()),
            ("LiquidContainer", item.is_fluid_container()),
            ("LiquidPool", item.is_splash()),
            ("Corpse", item.is_corpse()),
            ("Key", item.is_key()),
            ("Write", item.can_write_text && !item.write_once),
            ("WriteOnce", item.write_once),
            ("ExpireStop", item.stop_time),
        ];
        for (flag, ours) in flags {
            // Fire fields that have burned down keep the field type but hurt nobody.
            let burned_down = flag == "Avoid" && srv.has("MagicField") && !srv.has("Avoid");
            if srv.has(flag) != ours && !burned_down {
                wrong.push(format!("{id} {}: {flag} is {ours}", srv.name));
            }
        }
        if item.can_read_text() && !srv.has("Text") {
            wrong.push(format!("{id} {}: readable without Text", srv.name));
        }

        let order = if srv.has("Clip") {
            1
        } else if bottom {
            2
        } else if srv.has("Top") {
            3
        } else {
            0
        };
        // Nobody walks on a solid ground, so its terrain cost does not matter.
        let waypoints = if srv.has("Unpass") {
            i64::from(item.speed)
        } else {
            srv.number(&["Waypoints"])
        };
        let expires = srv.has("Expire") && id != CUCKOO_CLOCK;
        let numbers = [
            ("order", order, i64::from(item.always_on_top_order)),
            ("Waypoints", waypoints, i64::from(item.speed)),
            (
                "Weight",
                srv.number(&["Weight"]),
                // Fixed quest chests keep a weight that nothing shows.
                if srv.has("Take") {
                    i64::from(item.weight)
                } else {
                    0
                },
            ),
            (
                "Capacity",
                srv.number(&["Capacity"]),
                if item.is_container() {
                    i64::from(item.max_items)
                } else {
                    0
                },
            ),
            (
                "Brightness",
                srv.number(&["Brightness"]),
                i64::from(item.light_level),
            ),
            (
                "LightColor",
                srv.number(&["LightColor"]),
                i64::from(item.light_color),
            ),
            (
                "ExpireTarget",
                if expires {
                    srv.number(&["ExpireTarget"])
                } else {
                    -1
                },
                if id == CUCKOO_CLOCK {
                    -1
                } else {
                    i64::from(item.decay_to)
                },
            ),
            (
                "TotalExpireTime",
                srv.number(&["TotalExpireTime"]),
                i64::from(item.decay_time),
            ),
            (
                "RotateTarget",
                srv.number(&["RotateTarget"]),
                i64::from(item.rotate_to),
            ),
            (
                "DestroyTarget",
                srv.number(&["DestroyTarget"]),
                i64::from(item.destroy_to),
            ),
            (
                "DisguiseTarget",
                if srv.has("Disguise") {
                    srv.number(&["DisguiseTarget"])
                } else {
                    i64::from(id)
                },
                i64::from(item.client_id),
            ),
            (
                "attack",
                srv.number(&["WeaponAttackValue", "ThrowAttackValue", "AmmoAttackValue"]),
                i64::from(item.attack),
            ),
            (
                "defense",
                srv.number(&["WeaponDefendValue", "ThrowDefendValue", "ShieldDefendValue"]),
                i64::from(item.defense),
            ),
            (
                "ArmorValue",
                srv.number(&["ArmorValue"]),
                i64::from(item.armor),
            ),
            (
                "MinimumLevel",
                srv.number(&["MinimumLevel"]),
                i64::from(item.min_req_level),
            ),
            (
                "TotalUses",
                srv.number(&["TotalUses"]),
                i64::from(item.charges),
            ),
            (
                "MaxLength",
                srv.number(&["MaxLength", "MaxLengthOnce"]),
                i64::from(item.max_text_len),
            ),
        ];
        for (what, theirs, ours) in numbers {
            if theirs != ours {
                wrong.push(format!("{id} {}: {what} {theirs} is {ours}", srv.name));
            }
        }
    }
    assert_eq!(compared, 4990, "types compared");
    assert!(
        wrong.is_empty(),
        "items.ron differs from objects.srv in {} places:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
