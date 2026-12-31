//! Per-version data overlays.
//!
//! `data/` is the 7.72 base. A version that changed scripts or creatures has an
//! overlay folder, `data/versions/<version>/`, holding only the files that differ (same
//! relative paths as in `data/`). Loaders list their files through [`DataPaths::files`],
//! which merges the chain: the most specific overlay wins, then the next, then the base.
//!
//! A single file that every version has comes from [`DataPaths::file`].
//!
//! An overlay may also list base files that its version does not have in
//! `data/versions/<version>/removed.txt` (one path relative to `data/` per line, `#`
//! starts a comment, a line ending in `/` names a whole folder). A removal applies to the
//! layers below the overlay that lists it.
//!
//! The chains are explicit (`overlay_chain`): 8.60 inherits 8.0, 7.4 and 10.98 have
//! their own folder, while 7.72 uses the base alone. The items of 10.98 build on those of
//! 8.60 (`item_chain`); its scripts and creatures do not.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use crate::MechanicsVersion;

/// Folder under `data/` that holds the overlays.
pub const VERSIONS_DIR: &str = "versions";
/// File in an overlay that lists base files the version does not have.
pub const REMOVED_FILE: &str = "removed.txt";

/// Item ids, action ids, unique ids and storage keys that shipped content never uses, so an
/// operator's own ones cannot meet a later shipped one.
pub const OWN_IDS: std::ops::RangeInclusive<u16> = 50_000..=59_999;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataPaths {
    root: PathBuf,
    version: MechanicsVersion,
    /// Least specific first (the order they are applied in).
    overlays: Vec<PathBuf>,
    /// The same for the items.
    item_overlays: Vec<PathBuf>,
}

/// One line of a `removed.txt`.
struct Removal {
    path: PathBuf,
    folder: bool,
}

impl Removal {
    fn covers(&self, rel: &Path) -> bool {
        if self.folder {
            rel.starts_with(&self.path)
        } else {
            rel == self.path
        }
    }

    /// Whether the loaders honour it. The server cannot do without the other files, and those
    /// beside a map go with the map.
    fn can_work(&self) -> bool {
        const OPTIONAL: &[&str] = &["defs/scarab_tiles.lua", "XML/quests.xml"];
        if self.folder {
            let mut dirs = READ_FOLDERS.iter().map(|(dir, _, _)| *dir);
            return dirs
                .any(|dir| self.path.starts_with(dir) || Path::new(dir).starts_with(&self.path));
        }
        is_read(&self.path) || OPTIONAL.iter().any(|f| self.path == Path::new(f))
    }
}

/// Folders the server reads whatever is in them: the folder, the ending of its files, and
/// whether subfolders count. [`DataPaths::problems`] reports a script anywhere else.
const READ_FOLDERS: &[(&str, &str, bool)] = &[
    ("scripts/actions", "lua", true),
    ("scripts/movements", "lua", true),
    ("scripts/spells", "lua", true),
    ("scripts/talkactions", "lua", true),
    ("scripts/eventcallbacks", "lua", true),
    ("scripts/globalevents", "lua", true),
    ("scripts/lib", "lua", true),
    ("scripts/creaturescripts", "lua", false),
    ("scripts/weapons", "lua", false),
    ("scripts/chatchannels", "lua", false),
    ("scripts", "lua", false),
    ("lib/core", "lua", true),
    ("monster", "lua", true),
    ("npc/scripts", "lua", true),
    ("npc/catalogs", "lua", false),
    ("npc/lib", "lua", false),
    ("raids", "xml", true),
];

impl DataPaths {
    /// Overlay versions for `version`, most specific first.
    pub fn overlay_chain(version: impl Into<MechanicsVersion>) -> &'static [u16] {
        match version.into().raw() {
            740 => &[740],
            800 => &[800],
            860 => &[860, 800],
            1098 => &[1098],
            _ => &[],
        }
    }

    /// Overlay versions whose items `version` has, most specific first.
    pub fn item_chain(version: impl Into<MechanicsVersion>) -> &'static [u16] {
        let version = version.into();
        match version.raw() {
            1098 => &[1098, 860, 800],
            _ => Self::overlay_chain(version),
        }
    }

    /// `root` alone, with no overlays (tests, tools, staging copies).
    pub fn base(root: impl Into<PathBuf>, version: impl Into<MechanicsVersion>) -> Self {
        Self {
            root: root.into(),
            version: version.into(),
            overlays: Vec::new(),
            item_overlays: Vec::new(),
        }
    }

    /// `root` plus the overlays of `version` that exist on disk.
    pub fn for_version(root: impl Into<PathBuf>, version: impl Into<MechanicsVersion>) -> Self {
        let root = root.into();
        let version = version.into();
        let folders = |chain: &[u16]| {
            chain
                .iter()
                .rev()
                .map(|v| root.join(VERSIONS_DIR).join(v.to_string()))
                .filter(|d| d.is_dir())
                .collect()
        };
        Self {
            overlays: folders(Self::overlay_chain(version)),
            item_overlays: folders(Self::item_chain(version)),
            root,
            version,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn version(&self) -> MechanicsVersion {
        self.version
    }

    /// Overlay folders in use, least specific first.
    pub fn overlays(&self) -> &[PathBuf] {
        &self.overlays
    }

    /// Overlay folders whose items are in use, least specific first.
    pub fn item_overlays(&self) -> &[PathBuf] {
        &self.item_overlays
    }

    /// Files under `rel_dir` (relative to `data/`), merged over the overlays and sorted by
    /// their path relative to `rel_dir`. A file replaces the one with the same path below it.
    /// Folders that do not exist contribute nothing. `recursive` also lists subfolders. A `#`
    /// before its name switches a file off.
    pub fn files(&self, rel_dir: impl AsRef<Path>, recursive: bool) -> Vec<PathBuf> {
        let rel_dir = rel_dir.as_ref();
        let mut merged = BTreeMap::new();
        add_layer(&mut merged, &self.root.join(rel_dir), recursive);
        for overlay in &self.overlays {
            for removal in read_removed(overlay) {
                merged.retain(|rel, _| !removal.covers(&rel_dir.join(rel)));
            }
            add_layer(&mut merged, &overlay.join(rel_dir), recursive);
        }
        merged.retain(|rel, _| !is_note(rel));
        merged.into_values().collect()
    }

    /// The most specific copy of one file (`rel` is relative to `data/`), or its base path
    /// when no overlay has it. For files every version needs, so `removed.txt` is not read.
    pub fn file(&self, rel: impl AsRef<Path>) -> PathBuf {
        let rel = rel.as_ref();
        self.overlays
            .iter()
            .rev()
            .map(|overlay| overlay.join(rel))
            .find(|p| p.is_file())
            .unwrap_or_else(|| self.root.join(rel))
    }

    /// Every copy of one file, least specific first: for a table that the layers build up
    /// together, where a version lists only what it changes.
    pub fn layers(&self, rel: impl AsRef<Path>) -> Vec<PathBuf> {
        let rel = rel.as_ref();
        std::iter::once(&self.root)
            .chain(&self.overlays)
            .map(|layer| layer.join(rel))
            .filter(|p| p.is_file())
            .collect()
    }

    /// As [`Self::file`], for a file the server can do without: `None` when there is none, or
    /// when an overlay removes it and none above brings it back.
    pub fn optional_file(&self, rel: impl AsRef<Path>) -> Option<PathBuf> {
        let rel = rel.as_ref();
        for overlay in self.overlays.iter().rev() {
            let path = overlay.join(rel);
            if path.is_file() {
                return Some(path);
            }
            if read_removed(overlay).iter().any(|r| r.covers(rel)) {
                return None;
            }
        }
        Some(self.root.join(rel)).filter(|p| p.is_file())
    }

    /// Mistakes in the data folder that would otherwise pass without a word.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (i, overlay) in self.overlays.iter().enumerate() {
            let list = overlay.join(REMOVED_FILE);
            if list.is_file()
                && let Err(e) = std::fs::read_to_string(&list)
            {
                out.push(format!("{}: cannot be read: {e}", list.display()));
            }
            for removal in read_removed(overlay) {
                let mut below = self.overlays[..i].iter().chain([&self.root]);
                let found = below.any(|layer| {
                    let path = layer.join(&removal.path);
                    if removal.folder {
                        path.is_dir()
                    } else {
                        path.is_file()
                    }
                });
                let path = removal.path.display();
                if found && !removal.can_work() {
                    out.push(format!(
                        "{}: \"{path}\" cannot be removed, only scripts, monsters, NPCs, raids, \
                         defs/scarab_tiles.lua and XML/quests.xml can",
                        list.display(),
                    ));
                }
                if !found {
                    out.push(format!(
                        "{}: \"{path}\" matches nothing below this folder{}",
                        list.display(),
                        if removal.folder {
                            ""
                        } else {
                            " (a whole folder needs a / at the end)"
                        }
                    ));
                }
            }
        }
        for layer in [&self.root].into_iter().chain(&self.overlays) {
            let mut scripts = BTreeMap::new();
            add_layer(&mut scripts, &layer.join("scripts"), true);
            for (rel, path) in scripts {
                if !is_read(&Path::new("scripts").join(&rel)) && !is_note(&rel) {
                    out.push(format!("{}: the server does not read this", path.display()));
                }
            }
        }
        out
    }

    /// Whether `rel_dir` exists in the base or any overlay.
    pub fn dir_exists(&self, rel_dir: impl AsRef<Path>) -> bool {
        let rel_dir = rel_dir.as_ref();
        self.root.join(rel_dir).is_dir() || self.overlays.iter().any(|o| o.join(rel_dir).is_dir())
    }
}

fn add_layer(merged: &mut BTreeMap<PathBuf, PathBuf>, dir: &Path, recursive: bool) {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if recursive {
                    stack.push(path);
                }
            } else if let Ok(rel) = path.strip_prefix(dir) {
                merged.insert(rel.to_path_buf(), path);
            }
        }
    }
}

fn read_removed(layer: &Path) -> Vec<Removal> {
    let Ok(text) = std::fs::read_to_string(layer.join(REMOVED_FILE)) else {
        return Vec::new();
    };
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(|l| Removal {
            path: Path::new(l.trim_end_matches('/'))
                .components()
                .filter(|c| *c != Component::CurDir)
                .collect(),
            folder: l.ends_with('/'),
        })
        .collect()
}

fn is_read(rel: &Path) -> bool {
    let folder = rel.parent().unwrap_or_else(|| Path::new(""));
    READ_FOLDERS.iter().any(|(dir, ending, recursive)| {
        rel.extension().is_some_and(|e| e == *ending)
            && if *recursive {
                folder.starts_with(dir)
            } else {
                folder == Path::new(dir)
            }
    })
}

/// Hidden files, notes, and scripts switched off with `#`: not a mistake.
fn is_note(rel: &Path) -> bool {
    let hidden = |c: Component| c.as_os_str().to_string_lossy().starts_with('.');
    let name = rel.file_name().unwrap_or_default().to_string_lossy();
    rel.components().any(hidden)
        || name.starts_with('#')
        || name.starts_with("README")
        || name.starts_with("LICENSE")
        || rel.extension().is_some_and(|e| e == "md")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProtocolVersion;

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    struct TempDir(PathBuf);
    impl TempDir {
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tree() -> TempDir {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = TempDir(std::env::temp_dir().join(format!(
            "tfs-data-paths-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        )));
        let r = dir.path();
        write(r, "scripts/weapons/wands.lua", "base");
        write(r, "scripts/weapons/rods.lua", "base");
        write(r, "scripts/spells/attack/poison_storm.lua", "base");
        write(r, "scripts/spells/attack/energy_beam.lua", "base");
        write(r, "versions/800/scripts/weapons/rods.lua", "800");
        write(r, "versions/860/scripts/weapons/wands.lua", "860");
        write(
            r,
            "versions/860/scripts/spells/attack/eternal_winter.lua",
            "860",
        );
        write(
            r,
            "versions/860/removed.txt",
            "# 8.1 removed it\nscripts/spells/attack/poison_storm.lua\n",
        );
        dir
    }

    fn read(paths: &[PathBuf]) -> Vec<String> {
        paths
            .iter()
            .map(|p| std::fs::read_to_string(p).unwrap())
            .collect()
    }

    #[test]
    fn the_most_specific_overlay_wins() {
        let dir = tree();
        let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V860);
        let files = dp.files("scripts/weapons", false);
        assert_eq!(read(&files), ["800", "860"]); // rods.lua, wands.lua
        let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V800);
        assert_eq!(read(&dp.files("scripts/weapons", false)), ["800", "base"]);
    }

    #[test]
    fn the_base_version_sees_only_the_base() {
        let dir = tree();
        let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V772);
        assert!(dp.overlays().is_empty());
        assert_eq!(read(&dp.files("scripts/weapons", false)), ["base", "base"]);
    }

    #[test]
    fn version_1098_has_only_the_items_of_860() {
        let dir = tree();
        let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V1098);
        assert_eq!(read(&dp.files("scripts/weapons", false)), ["base", "base"]);
        assert_eq!(dp.item_overlays().len(), 2);
        write(
            dir.path(),
            "versions/1098/scripts/weapons/wands.lua",
            "1098",
        );
        let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V1098);
        assert_eq!(read(&dp.files("scripts/weapons", false)), ["base", "1098"]);
        assert_eq!(dp.item_overlays().len(), 3);
    }

    #[test]
    fn the_740_overlay_reaches_only_740() {
        let dir = tree();
        write(
            dir.path(),
            "versions/740/removed.txt",
            "scripts/weapons/rods.lua\n",
        );
        write(dir.path(), "versions/740/scripts/weapons/wands.lua", "740");
        let weapons = |v: MechanicsVersion| {
            read(&DataPaths::for_version(dir.path(), v).files("scripts/weapons", false))
        };
        assert_eq!(weapons(MechanicsVersion::V740), ["740"]);
        assert_eq!(weapons(ProtocolVersion::V772.into()), ["base", "base"]);
        assert_eq!(weapons(ProtocolVersion::V800.into()), ["800", "base"]);
    }

    #[test]
    fn overlays_add_and_remove_files() {
        let dir = tree();
        let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V860);
        let names: Vec<_> = dp
            .files("scripts/spells", true)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["energy_beam.lua", "eternal_winter.lua"]);
        // Removal is relative to `data/`, so asking for a subfolder still drops it.
        assert_eq!(dp.files("scripts/spells/attack", false).len(), 2);
        let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V772);
        assert_eq!(dp.files("scripts/spells", true).len(), 2);
    }

    #[test]
    fn a_single_file_comes_from_the_most_specific_overlay() {
        let dir = tree();
        let read = |v: ProtocolVersion, rel: &str| {
            std::fs::read_to_string(DataPaths::for_version(dir.path(), v).file(rel)).unwrap()
        };
        let (wands, rods) = ("scripts/weapons/wands.lua", "scripts/weapons/rods.lua");
        assert_eq!(read(ProtocolVersion::V860, wands), "860");
        assert_eq!(read(ProtocolVersion::V860, rods), "800");
        assert_eq!(read(ProtocolVersion::V800, wands), "base");
        assert_eq!(read(ProtocolVersion::V772, wands), "base");
        let missing = DataPaths::for_version(dir.path(), ProtocolVersion::V860).file("no.lua");
        assert_eq!(missing, dir.path().join("no.lua"));
    }

    #[test]
    fn layers_are_every_copy_of_a_file_the_base_first() {
        let dir = tree();
        let wands = "scripts/weapons/wands.lua";
        let layers = |v| DataPaths::for_version(dir.path(), v).layers(wands);
        assert_eq!(read(&layers(ProtocolVersion::V860)), ["base", "860"]);
        assert_eq!(read(&layers(ProtocolVersion::V800)), ["base"]);
        write(dir.path(), "versions/800/scripts/weapons/wands.lua", "800");
        assert_eq!(read(&layers(ProtocolVersion::V860)), ["base", "800", "860"]);
        assert_eq!(read(&layers(ProtocolVersion::V772)), ["base"]);
    }

    #[test]
    fn missing_folders_are_empty() {
        let dir = tree();
        let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V860);
        assert!(dp.files("monster", true).is_empty());
        assert!(!dp.dir_exists("monster"));
        assert!(dp.dir_exists("scripts/spells"));
    }

    fn names(paths: &[PathBuf]) -> Vec<String> {
        let name = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
        paths.iter().map(name).collect()
    }

    #[test]
    fn a_line_ending_in_a_slash_removes_a_folder_from_the_layers_below() {
        let dir = tree();
        write(dir.path(), "scripts/spells/attack_more.lua", "base");
        write(
            dir.path(),
            "versions/860/removed.txt",
            "scripts/spells/attack/\n",
        );
        let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V860);
        let all = names(&dp.files("scripts/spells", true));
        assert_eq!(all, ["eternal_winter.lua", "attack_more.lua"]);
        // Asked for the folder itself.
        assert_eq!(
            names(&dp.files("scripts/spells/attack", false)),
            ["eternal_winter.lua"]
        );
        write(dir.path(), "versions/860/removed.txt", "scripts/\n");
        assert_eq!(read(&dp.files("scripts/weapons", false)), ["860"]);
    }

    #[test]
    fn an_optional_file_can_be_removed_and_brought_back() {
        let dir = tree();
        write(dir.path(), "raids/raids.xml", "base");
        let read = |rel: &str| {
            let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V860);
            let file = dp.optional_file(rel);
            file.map(|p| std::fs::read_to_string(p).unwrap())
        };
        assert_eq!(read("raids/raids.xml").as_deref(), Some("base"));
        write(dir.path(), "versions/800/removed.txt", "raids/\n");
        assert_eq!(read("raids/raids.xml"), None);
        write(dir.path(), "versions/860/raids/raids.xml", "860");
        assert_eq!(read("raids/raids.xml").as_deref(), Some("860"));
        assert_eq!(read("no.xml"), None);
    }

    #[test]
    fn mistakes_are_reported() {
        let dir = tree();
        for file in [
            "defs/doors.lua",
            "defs/scarab_tiles.lua",
            "scripts/custom/x.lua",
            "scripts/weapons/old/x.lua",
            "scripts/README.md",
            "scripts/talkactions/mine/x.lua",
            "scripts/custom/#off.lua",
        ] {
            write(dir.path(), file, "");
        }
        write(
            dir.path(),
            "versions/860/removed.txt",
            "scripts/weapons/wands.lua\nscripts/weapons/typo.lua\nscripts/spells\nraids/\n\
             defs/doors.lua\n./defs/scarab_tiles.lua\n./scripts/spells/\n",
        );
        let problems = DataPaths::for_version(dir.path(), ProtocolVersion::V860).problems();
        let has = |text: &str| problems.iter().any(|p| p.contains(text));
        assert!(has("typo.lua") && has("\"scripts/spells\"") && has("\"raids\""));
        assert!(has("\"defs/doors.lua\" cannot be removed"));
        assert!(has("custom/x.lua") && has("old/x.lua"));
        assert_eq!(problems.len(), 6, "{problems:#?}");
    }

    #[test]
    fn the_shipped_data_folder_has_no_mistakes() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let newest = [
            ProtocolVersion::V772,
            ProtocolVersion::V860,
            ProtocolVersion::V1098,
        ]
        .map(MechanicsVersion::from);
        for v in [MechanicsVersion::V740].into_iter().chain(newest) {
            let paths = DataPaths::for_version(&data, v);
            assert_eq!(paths.problems(), Vec::<String>::new());
        }
    }

    #[test]
    fn a_hash_switches_a_file_off() {
        let dir = tree();
        write(dir.path(), "scripts/weapons/#mine.lua", "");
        write(dir.path(), "scripts/weapons/.mine.lua.swp", "");
        let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V772);
        let files = dp.files("scripts/weapons", true);
        assert_eq!(names(&files), ["rods.lua", "wands.lua"]);
    }
}
