//! A field the server does not know is a warning with the file, the field and the closest name.
//! The shipped files give none.

#[path = "../../tfs-rust-lua/tests/support/warnings.rs"]
mod warnings;

use std::path::{Path, PathBuf};

use tfs_rust_common::{DataPaths, MechanicsVersion, ProtocolVersion};
use tfs_rust_content::groups::GroupDatabase;
use tfs_rust_content::items::ItemDatabase;
use tfs_rust_content::monster_lua::{load_monster_paths, parse_monster_lua};
use tfs_rust_content::vocations::{VOCATIONS_FILE, VocationRegistry};
use warnings::warnings_of;

const NONE: [&str; 0] = [];

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// `data/<rel>` with `from` replaced, in a file of its own.
fn edited(rel: &str, from: &str, to: &str) -> PathBuf {
    let text = std::fs::read_to_string(data().join(rel)).expect("a shipped file");
    assert!(text.contains(from), "{rel} has no {from}");
    let name = rel.replace('/', "-");
    let path = std::env::temp_dir().join(format!("tfs-fields-{}-{name}", std::process::id()));
    std::fs::write(&path, text.replacen(from, to, 1)).expect("write");
    path
}

#[test]
fn the_shipped_files_are_quiet() {
    for version in [
        MechanicsVersion::V740,
        ProtocolVersion::V772.into(),
        ProtocolVersion::V800.into(),
        ProtocolVersion::V860.into(),
    ] {
        let paths = DataPaths::for_version(data(), version);
        let items = ItemDatabase::load_paths(&paths).expect("items");
        let (warnings, ()) = warnings_of(|| {
            load_monster_paths(&paths, &items).expect("monsters");
            GroupDatabase::load(&paths.file("defs/groups.lua")).expect("groups");
            VocationRegistry::load(&paths.file(VOCATIONS_FILE)).expect("vocations");
        });
        assert_eq!(warnings, NONE, "{version:?}");
    }
}

#[test]
fn a_monster_typo_is_logged_with_its_file() {
    let source = "return { schema = 1, name = 'A', speeed = 100, flags = { pushabel = true } }";
    let items = ItemDatabase::load_ron(&data().join("items/items.ron")).expect("items");
    let (warnings, monster) =
        warnings_of(|| parse_monster_lua(source, "data/monster/a.lua", &items));
    assert_eq!(monster.expect("the rest of the file counts").name, "A");
    let nothing = "is not a field the server knows, so it does nothing";
    assert_eq!(
        warnings,
        [
            format!("data/monster/a.lua: speeed {nothing} (did you mean speed?)"),
            format!("data/monster/a.lua: flags.pushabel {nothing} (did you mean pushable?)"),
        ]
    );
}

#[test]
fn a_vocation_typo_is_logged() {
    let file = edited(VOCATIONS_FILE, "melee_damage", "mele_damage");
    let (warnings, loaded) = warnings_of(|| VocationRegistry::load(&file));
    loaded.expect("vocations");
    let _ = std::fs::remove_file(&file);
    let [warning] = &warnings[..] else {
        panic!("{warnings:#?}");
    };
    assert!(warning.starts_with(&file.display().to_string()));
    assert!(warning.contains("vocations[1].formula.mele_damage"));
    assert!(warning.ends_with("(did you mean melee_damage?)"));
}

#[test]
fn a_group_typo_and_a_dead_flag_are_logged_once() {
    let text = std::fs::read_to_string(data().join("defs/groups.lua")).expect("groups");
    // In every group that has it.
    let text = text
        .replace("canbroadcast =", "canbrodcast =")
        .replace("setmaxspeed =", "NotGainExperience =")
        .replacen(
            "max_vip_entries =",
            "max_vip_entrys = 1, max_vip_entries =",
            1,
        );
    let file = std::env::temp_dir().join(format!("tfs-groups-{}.lua", std::process::id()));
    std::fs::write(&file, text).expect("write");
    let (warnings, loaded) = warnings_of(|| GroupDatabase::load(&file));
    loaded.expect("groups");
    let _ = std::fs::remove_file(&file);
    let shown = file.display();
    let staff = "(gamemaster, community manager, god)";
    assert_eq!(
        warnings,
        [
            format!(
                "{shown}: groups[1].max_vip_entrys is not a field the server knows, so it does \
                 nothing (did you mean max_vip_entries?)"
            ),
            format!(
                "{shown}: the flag NotGainExperience {staff} does nothing on this server; \
                 remove it"
            ),
            format!(
                "{shown}: canbrodcast {staff} is not a flag the server knows, so it does \
                 nothing (did you mean canbroadcast?)"
            ),
        ]
    );
}
