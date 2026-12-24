//! `data/defs/{doors,tiles,tools,scarab_tiles}.lua`: a field the server does not know is a
//! warning, and the shipped files give none.

use tfs_rust_common::{DataPaths, MechanicsVersion, ProtocolVersion};

#[path = "../../tfs-rust-lua/tests/support/warnings.rs"]
mod warnings;
use crate::edited_pack_tests::edited_pack::EditedPack;
use warnings::warnings_of;

fn load(pack: &EditedPack, version: MechanicsVersion) -> Vec<String> {
    let paths = DataPaths::for_version(pack.root(), version);
    warnings_of(|| crate::run_server::load_tables(&paths)).0
}

#[test]
fn the_shipped_defs_are_quiet() {
    let pack = EditedPack::new(&[]);
    for version in [
        MechanicsVersion::V740,
        ProtocolVersion::V772.into(),
        ProtocolVersion::V800.into(),
        ProtocolVersion::V860.into(),
    ] {
        assert_eq!(load(&pack, version), [] as [&str; 0], "{version:?}");
    }
}

#[test]
fn a_typo_in_a_def_is_reported() {
    for (file, from, to, shown) in [
        ("doors.lua", "openExtra =", "openExta =", "openExta"),
        ("tiles.lua", "stepOut =", "stepOutt =", "stepOutt"),
        ("tools.lua", "ropeSpots =", "ropeSpot =", "ropeSpot"),
        ("tools.lua", "rushWood =", "rushwod =", "ids.rushwod"),
        ("tools.lua", "timerSecs =", "timerSec =", "scarab.timerSec"),
        (
            "tools.lua",
            "sandHole = 20",
            "sandHol = 20",
            "chances.sandHol",
        ),
        ("tools.lua", "skillRoll =", "skilRoll =", "fishing.skilRoll"),
        (
            "tools.lua",
            "postMoveEffectId =",
            "postMoveEffect =",
            "moveItemPolicy.postMoveEffect",
        ),
        ("scarab_tiles.lua", "positions =", "position =", "position"),
        ("scarab_tiles.lua", "z = 7", "zz = 7", "positions[1].zz"),
    ] {
        let rel = format!("defs/{file}");
        let shipped = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let text = std::fs::read_to_string(shipped.join(&rel)).expect("def");
        assert!(text.contains(from), "{file}: {from}");
        let pack = EditedPack::new(&[(&rel, &text.replacen(from, to, 1))]);
        let warnings = load(&pack, ProtocolVersion::V772.into());
        let start = format!("{rel}: {shown} is not a field the server knows");
        let [warning] = &warnings[..] else {
            panic!("{start}: {warnings:#?}");
        };
        assert!(
            warning.contains(&start) && warning.contains("did you mean"),
            "{warning}"
        );
    }
}
