//! Every item of 8.0, 8.60 and 10.98 has the place in a field's stack that the client's `Tibia.dat` gives it. A wrong one
//! crashes the 8.00 client: the server then names the wrong thing when a player steps off a stone.
//! The same for the byte after an item's number (count, liquid, charges of a rune): one hunting spear without it
//! made the client read the rest of the map wrongly.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use tfs_rust_common::ProtocolVersion;
use tfs_rust_content::items::ItemDatabase;

const ORDINARY: u8 = 5;
const ANIMATED: u8 = 6;

struct Client {
    last: u16,
    /// Types that are not ordinary objects.
    classes: HashMap<u16, u8>,
    /// Types with one more byte in the packets.
    counted: HashSet<u16>,
    /// Types with more than one frame: 10.98 sends a byte for these, too.
    animated: HashSet<u16>,
}

fn client(list: &str) -> Client {
    let (mut last, mut classes) = (0, HashMap::new());
    let (mut counted, mut animated) = (HashSet::new(), HashSet::new());
    for line in list.lines().filter(|line| !line.starts_with('#')) {
        let (name, ids) = line.split_once(' ').expect("name and ids");
        let class = match name {
            "ground" => 0,
            "border" => 1,
            "bottom" => 2,
            "top" => 3,
            "counted" => ORDINARY,
            "animated" => ANIMATED,
            _ => {
                last = ids.parse().expect("number");
                continue;
            }
        };
        for range in ids.split(' ') {
            let (from, to) = range.split_once('-').unwrap_or((range, range));
            for id in from.parse().expect("number")..=to.parse().expect("number") {
                match class {
                    ORDINARY => _ = counted.insert(id),
                    ANIMATED => _ = animated.insert(id),
                    _ => _ = classes.insert(id, class),
                }
            }
        }
    }
    Client {
        last,
        classes,
        counted,
        animated,
    }
}

fn wrong(version: ProtocolVersion, list: &str) -> Vec<String> {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let db = ItemDatabase::load_version(&data, version).expect("catalog");
    let Client {
        last,
        classes,
        counted,
        animated,
    } = client(list);
    assert!(last > 7000 && classes.len() > 1500 && counted.len() > 200);
    let (mut wrong, mut second_grounds) = (Vec::new(), 0);
    for (id, item) in &db.items {
        // The 8.60 and 10.98 clients have no ground flag on this sand, which nothing uses as an object.
        if item.client_id > last || (version != ProtocolVersion::V800 && id.get() == 133) {
            continue;
        }
        // `wire_item_has_count`: 8.0 sends the charges of runes as well.
        let rune =
            version == ProtocolVersion::V800 && (item.is_rune() || item.name == "spell rune");
        let sent = item.stackable() || item.is_splash() || item.is_fluid_container() || rune;
        if sent != counted.contains(&item.client_id) {
            wrong.push(format!("{id} {}: count byte sent: {sent}", item.name));
        }
        if version == ProtocolVersion::V1098
            && item.is_animation() != animated.contains(&item.client_id)
        {
            wrong.push(format!("{id} {}: animation byte", item.name));
        }
        let client = classes.get(&item.client_id).copied().unwrap_or(ORDINARY);
        let ours = match () {
            () if item.is_ground_tile() => 0,
            () if item.always_on_top() => item.always_on_top_order,
            () => ORDINARY,
        };
        // Marquees and turtles are a second ground for the client; ours lie on the ground as borders do.
        if (ours, client) == (1, 0) {
            second_grounds += 1;
        } else if ours != client {
            let name = &item.name;
            wrong.push(format!("{id} {name}: {ours}, the client has {client}"));
        }
    }
    assert_eq!(second_grounds, 22);
    wrong
}

#[test]
fn the_8_00_client_stacks_the_items_the_same() {
    let list = include_str!("fixtures/stack_order_800.txt");
    let wrong = wrong(ProtocolVersion::V800, list);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_8_60_client_stacks_the_items_the_same() {
    let list = include_str!("fixtures/stack_order_860.txt");
    let wrong = wrong(ProtocolVersion::V860, list);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_10_98_client_stacks_the_items_the_same() {
    let list = include_str!("fixtures/stack_order_1098.txt");
    let wrong = wrong(ProtocolVersion::V1098, list);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
