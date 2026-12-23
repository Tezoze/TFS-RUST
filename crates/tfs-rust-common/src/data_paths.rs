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
//! On top of all that go the operator's own folders (`config.lua` `dataLayers`), which have the
//! same shape as an overlay ([`DataPaths::with_own_layers`]). Their files come after all
//! shipped ones in every listing, so where the later of two registrations wins, theirs does.
//!
//! The chains are explicit (`overlay_chain`): 8.60 inherits 8.0, 7.4 has its own
//! folder, while 7.72 and 10.98 use the base alone.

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
    /// The operator's folders, on top of the overlays; the last one wins.
    own: Vec<PathBuf>,
}

/// What a file of an own folder does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnFileKind {
    /// No layer below has this path.
    New,
    /// Used instead of this file.
    Replaces(PathBuf),
    /// Merged with the files of the same name below it.
    AddsTo,
    /// `removed.txt`.
    Removes,
    /// The server has no use for a file here: a wrong folder, name or ending.
    NotRead,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnFile {
    /// Path inside the own folder.
    pub rel: PathBuf,
    pub kind: OwnFileKind,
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
            return dirs.any(|dir| {
                dir != "world"
                    && (self.path.starts_with(dir) || Path::new(dir).starts_with(&self.path))
            });
        }
        let read = is_read(&self.path) && !self.path.starts_with("world");
        read && !READ_FILES.iter().any(|f| self.path == Path::new(f))
            || OPTIONAL.iter().any(|f| self.path == Path::new(f))
    }
}

/// What the server reads from an own folder: a folder, the ending of its files, and whether
/// subfolders count. [`DataPaths::problems`] reports everything else.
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
    ("world", "otbm", true),
    ("world", "xml", true),
    ("world", "ron", true),
];

const READ_FILES: &[&str] = &[
    REMOVED_FILE,
    "item_changes.ron",
    "defs/vocations.lua",
    "defs/groups.lua",
    "defs/doors.lua",
    "defs/tools.lua",
    "defs/tiles.lua",
    "defs/scarab_tiles.lua",
    "XML/outfits.xml",
    "XML/mounts.xml",
    "XML/quests.xml",
];

/// Files that are merged with those of the layers below, `formulas/<version>.lua` being another.
const MERGED_FILES: &[&str] = &["item_changes.ron", "raids/raids.xml"];

impl DataPaths {
    /// Overlay versions for `version`, most specific first.
    pub fn overlay_chain(version: impl Into<MechanicsVersion>) -> &'static [u16] {
        match version.into().raw() {
            740 => &[740],
            800 => &[800],
            860 => &[860, 800],
            _ => &[],
        }
    }

    /// `root` alone, with no overlays (tests, tools, staging copies).
    pub fn base(root: impl Into<PathBuf>, version: impl Into<MechanicsVersion>) -> Self {
        Self {
            root: root.into(),
            version: version.into(),
            overlays: Vec::new(),
            own: Vec::new(),
        }
    }

    /// `root` plus the overlays of `version` that exist on disk.
    pub fn for_version(root: impl Into<PathBuf>, version: impl Into<MechanicsVersion>) -> Self {
        let root = root.into();
        let version = version.into();
        let overlays = Self::overlay_chain(version)
            .iter()
            .rev()
            .map(|v| root.join(VERSIONS_DIR).join(v.to_string()))
            .filter(|d| d.is_dir())
            .collect();
        Self {
            root,
            version,
            overlays,
            own: Vec::new(),
        }
    }

    /// Put the operator's folders on top, in this order: the last one wins.
    #[must_use]
    pub fn with_own_layers(mut self, layers: Vec<PathBuf>) -> Self {
        self.own = layers;
        self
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

    /// The operator's folders, lowest first.
    pub fn own_layers(&self) -> &[PathBuf] {
        &self.own
    }

    /// Everything on top of the base, lowest first: overlays, then own folders.
    pub fn layers(&self) -> impl DoubleEndedIterator<Item = &Path> {
        self.overlays.iter().chain(&self.own).map(PathBuf::as_path)
    }

    /// The own folder `path` lies in, counted from 1 (the lowest); 0 for a shipped file.
    pub fn own_level(&self, path: &Path) -> usize {
        self.own
            .iter()
            .rposition(|own| path.starts_with(own))
            .map_or(0, |i| i + 1)
    }

    /// `path` relative to the layer it lies in.
    pub fn relative<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        self.layers()
            .rev()
            .chain([self.root.as_path()])
            .find_map(|layer| path.strip_prefix(layer).ok())
    }

    /// Files under `rel_dir` (relative to `data/`), merged over the layers. Folders that do not
    /// exist contribute nothing. `recursive` also lists subfolders.
    ///
    /// First the shipped files, sorted by their path relative to `rel_dir`, then those of each
    /// own folder, sorted the same way. A file replaces the one with the same path below it. In
    /// an own folder, `#` before a name switches the file off.
    pub fn files(&self, rel_dir: impl AsRef<Path>, recursive: bool) -> Vec<PathBuf> {
        let rel_dir = rel_dir.as_ref();
        let mut groups: Vec<BTreeMap<PathBuf, PathBuf>> = vec![BTreeMap::new()];
        add_layer(&mut groups[0], &self.root.join(rel_dir), recursive);
        for overlay in &self.overlays {
            remove(&mut groups, overlay, rel_dir);
            add_layer(&mut groups[0], &overlay.join(rel_dir), recursive);
        }
        for own in &self.own {
            remove(&mut groups, own, rel_dir);
            let mut files = BTreeMap::new();
            add_layer(&mut files, &own.join(rel_dir), recursive);
            files.retain(|rel, _| !is_note(rel));
            for lower in &mut groups {
                lower.retain(|rel, _| !files.contains_key(rel));
            }
            groups.push(files);
        }
        groups.into_iter().flat_map(BTreeMap::into_values).collect()
    }

    /// The most specific copy of one file (`rel` is relative to `data/`), or its base path
    /// when no layer has it. For files every version needs, so `removed.txt` is not read.
    pub fn file(&self, rel: impl AsRef<Path>) -> PathBuf {
        let rel = rel.as_ref();
        self.layers()
            .rev()
            .map(|layer| layer.join(rel))
            .find(|p| p.is_file())
            .unwrap_or_else(|| self.root.join(rel))
    }

    /// As [`Self::file`], for a file the server can do without: `None` when no layer has it, or
    /// when one removes it and none above brings it back.
    pub fn optional_file(&self, rel: impl AsRef<Path>) -> Option<PathBuf> {
        let rel = rel.as_ref();
        for layer in self.layers().rev() {
            let path = layer.join(rel);
            if path.is_file() {
                return Some(path);
            }
            if self.removes(layer, rel) {
                return None;
            }
        }
        Some(self.root.join(rel)).filter(|p| p.is_file())
    }

    /// Whether `layer` takes `rel` away from the layers below it.
    pub fn removes(&self, layer: &Path, rel: &Path) -> bool {
        read_removed(layer).iter().any(|r| r.covers(rel))
    }

    /// Folders that hold the files beside a map, the first one first. `map` is the map file
    /// itself, `rel_dir` its folder relative to a layer. An own folder may add files to a map
    /// from below it, but nothing below the map's own layer counts: a copied map must not pick
    /// up the houses or spawns of the shipped one.
    pub fn folders_beside(&self, map: &Path, rel_dir: &Path) -> Vec<PathBuf> {
        let level = self.own_level(map);
        // `TFS_MAP_OTBM` may be an absolute path: then only its own folder counts.
        let above = self.own.iter().skip(level).rev();
        above
            .filter(|_| rel_dir.is_relative())
            .map(|own| own.join(rel_dir))
            .chain(map.parent().map(Path::to_path_buf))
            .collect()
    }

    /// The files of `own` (one of [`Self::own_layers`]) and what each does, notes left out.
    pub fn own_files(&self, own: &Path) -> Vec<OwnFile> {
        let level = self.own.iter().take_while(|o| *o != own).count();
        let formulas = PathBuf::from(format!("formulas/{}.lua", self.version.raw()));
        let mut files = BTreeMap::new();
        add_layer(&mut files, own, true);
        let kind = |rel: &Path| {
            if rel == Path::new(REMOVED_FILE) {
                return OwnFileKind::Removes;
            }
            if rel == formulas || MERGED_FILES.iter().any(|f| rel == Path::new(f)) {
                return OwnFileKind::AddsTo;
            }
            if !is_read(rel) {
                return OwnFileKind::NotRead;
            }
            // Highest first.
            let own = self.own[..level].iter().rev();
            let below = own.chain(self.overlays.iter().rev()).chain([&self.root]);
            below
                .map(|layer| layer.join(rel))
                .find(|p| p.is_file())
                .map_or(OwnFileKind::New, OwnFileKind::Replaces)
        };
        files
            .into_keys()
            .filter(|rel| !is_note(rel))
            .map(|rel| OwnFile {
                kind: kind(&rel),
                rel,
            })
            .collect()
    }

    /// Mistakes in the layers that would otherwise pass without a word.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let layers: Vec<&Path> = self.layers().collect();
        for (i, layer) in layers.iter().enumerate() {
            let list = layer.join(REMOVED_FILE);
            if list.is_file()
                && let Err(e) = std::fs::read_to_string(&list)
            {
                out.push(format!("{}: cannot be read: {e}", list.display()));
            }
            for removal in read_removed(layer) {
                let below = layers[..i].iter().copied().chain([self.root.as_path()]);
                let found = below.map(|l| l.join(&removal.path)).any(|p| {
                    if removal.folder {
                        p.is_dir()
                    } else {
                        p.is_file()
                    }
                });
                if found && !removal.can_work() {
                    out.push(format!(
                        "{}: \"{}\" cannot be removed, only scripts, monsters, NPCs, raids, \
                         defs/scarab_tiles.lua and XML/quests.xml can. Use a file of the same path \
                         instead",
                        list.display(),
                        removal.path.display(),
                    ));
                }
                if !found {
                    out.push(format!(
                        "{}: \"{}\" matches nothing below this folder{}",
                        list.display(),
                        removal.path.display(),
                        if removal.folder {
                            ""
                        } else {
                            " (a whole folder needs a / at the end)"
                        }
                    ));
                }
            }
        }
        for own in &self.own {
            for file in self.own_files(own) {
                if file.kind == OwnFileKind::NotRead {
                    let path = own.join(file.rel);
                    out.push(format!("{}: the server does not read this", path.display()));
                }
            }
        }
        out
    }

    /// Whether `rel_dir` exists in the base or any overlay.
    pub fn dir_exists(&self, rel_dir: impl AsRef<Path>) -> bool {
        let rel_dir = rel_dir.as_ref();
        self.root.join(rel_dir).is_dir() || self.layers().any(|l| l.join(rel_dir).is_dir())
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

/// Take what `layer` removes out of the layers below it.
fn remove(groups: &mut [BTreeMap<PathBuf, PathBuf>], layer: &Path, rel_dir: &Path) {
    for removal in read_removed(layer) {
        for group in &mut *groups {
            group.retain(|rel, _| !removal.covers(&rel_dir.join(rel)));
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
    READ_FILES.iter().any(|f| rel == Path::new(f))
        || READ_FOLDERS.iter().any(|(dir, ending, recursive)| {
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
    let hidden = |c: std::path::Component| c.as_os_str().to_string_lossy().starts_with('.');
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
    fn base_versions_see_only_the_base() {
        let dir = tree();
        for v in [ProtocolVersion::V772, ProtocolVersion::V1098] {
            let dp = DataPaths::for_version(dir.path(), v);
            assert!(dp.overlays().is_empty());
            assert_eq!(read(&dp.files("scripts/weapons", false)), ["base", "base"]);
        }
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
    fn missing_folders_are_empty() {
        let dir = tree();
        let dp = DataPaths::for_version(dir.path(), ProtocolVersion::V860);
        assert!(dp.files("monster", true).is_empty());
        assert!(!dp.dir_exists("monster"));
        assert!(dp.dir_exists("scripts/spells"));
    }

    fn own(dir: &TempDir, version: ProtocolVersion, layers: &[&str]) -> DataPaths {
        let layers = layers.iter().map(|l| dir.path().join("own").join(l));
        DataPaths::for_version(dir.path(), version).with_own_layers(layers.collect())
    }

    fn names(paths: &[PathBuf]) -> Vec<String> {
        let name = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
        paths.iter().map(name).collect()
    }

    /// An own file with another name comes after the shipped files, whatever its name: where
    /// the later registration wins, the operator's does.
    #[test]
    fn own_files_come_last_and_the_last_folder_wins() {
        let dir = tree();
        write(dir.path(), "own/a/scripts/weapons/axes.lua", "a");
        write(dir.path(), "own/a/scripts/weapons/wands.lua", "a");
        write(dir.path(), "own/b/scripts/weapons/wands.lua", "b");
        let dp = own(&dir, ProtocolVersion::V772, &["a", "b"]);
        let files = dp.files("scripts/weapons", false);
        assert_eq!(names(&files), ["rods.lua", "axes.lua", "wands.lua"]);
        assert_eq!(read(&files), ["base", "a", "b"]);
        let levels: Vec<usize> = files.iter().map(|f| dp.own_level(f)).collect();
        assert_eq!(levels, [0, 1, 2]);
        assert_eq!(
            dp.relative(&files[2]),
            Some(Path::new("scripts/weapons/wands.lua"))
        );
        assert_eq!(dp.file("scripts/weapons/wands.lua"), files[2]);
        // Above the version folders too.
        let dp = own(&dir, ProtocolVersion::V860, &["a"]);
        assert_eq!(read(&dp.files("scripts/weapons", false)), ["800", "a", "a"]);
    }

    #[test]
    fn an_empty_own_folder_changes_nothing() {
        let dir = tree();
        std::fs::create_dir_all(dir.path().join("own/a")).unwrap();
        for v in [ProtocolVersion::V772, ProtocolVersion::V860] {
            let (with, without) = (own(&dir, v, &["a"]), own(&dir, v, &[]));
            for rel in ["scripts/weapons", "scripts/spells", "scripts", "monster"] {
                assert_eq!(with.files(rel, true), without.files(rel, true));
            }
            assert!(with.problems().is_empty());
        }
    }

    #[test]
    fn a_line_ending_in_a_slash_removes_a_folder_from_the_layers_below() {
        let dir = tree();
        write(dir.path(), "scripts/spells/attack_more.lua", "base");
        write(dir.path(), "own/a/removed.txt", "scripts/spells/attack/\n");
        write(dir.path(), "own/a/scripts/spells/attack/mine.lua", "a");
        let dp = own(&dir, ProtocolVersion::V860, &["a"]);
        let all = names(&dp.files("scripts/spells", true));
        assert_eq!(all, ["attack_more.lua", "mine.lua"]);
        // Asked for the folder itself, or for all of `data/`.
        assert_eq!(
            names(&dp.files("scripts/spells/attack", false)),
            ["mine.lua"]
        );
        write(dir.path(), "own/b/removed.txt", "scripts/\n");
        let dp = own(&dir, ProtocolVersion::V860, &["a", "b"]);
        assert!(dp.files("scripts/spells/attack", false).is_empty());
    }

    #[test]
    fn an_optional_file_can_be_removed_and_brought_back() {
        let dir = tree();
        write(dir.path(), "raids/raids.xml", "base");
        write(dir.path(), "own/a/removed.txt", "raids/\n");
        write(dir.path(), "own/b/raids/raids.xml", "b");
        let v = ProtocolVersion::V772;
        let read = |dp: DataPaths| {
            let file = dp.optional_file("raids/raids.xml");
            file.map(|p| std::fs::read_to_string(p).unwrap())
        };
        assert_eq!(read(own(&dir, v, &[])).as_deref(), Some("base"));
        assert_eq!(read(own(&dir, v, &["a"])), None);
        assert_eq!(read(own(&dir, v, &["a", "b"])).as_deref(), Some("b"));
        assert_eq!(own(&dir, v, &[]).optional_file("no.xml"), None);
    }

    /// The files beside a map come from its own folder or one above it, never from below.
    #[test]
    fn an_own_map_never_gets_the_files_of_a_shipped_one() {
        let dir = tree();
        write(dir.path(), "world/shipped.otbm", "base");
        write(dir.path(), "own/a/world/mine.otbm", "a");
        let dp = own(&dir, ProtocolVersion::V772, &["a", "b"]);
        let at = |p: &str| dir.path().join(p);
        let world = Path::new("world");
        assert_eq!(
            dp.folders_beside(&dp.file("world/mine.otbm"), world),
            [at("own/b/world"), at("own/a/world")]
        );
        assert_eq!(
            dp.folders_beside(&dp.file("world/shipped.otbm"), world),
            [at("own/b/world"), at("own/a/world"), at("world")]
        );
    }

    #[test]
    fn mistakes_in_a_layer_are_reported() {
        let dir = tree();
        write(
            dir.path(),
            "own/a/removed.txt",
            "scripts/weapons/wands.lua\nscripts/weapons/typo.lua\nscripts/spells\nraids/\n",
        );
        for good in [
            "scripts/talkactions/mine/x.lua",
            "world/my-spawn-extra.xml",
            "item_changes.ron",
            "README.md",
            ".git/config",
            "monster/#off.lua",
        ] {
            write(dir.path(), &format!("own/a/{good}"), "");
        }
        for bad in ["scripts/custom/x.lua", "monster/rat.txt", "spells/x.lua"] {
            write(dir.path(), &format!("own/a/{bad}"), "");
        }
        let problems = own(&dir, ProtocolVersion::V772, &["a"]).problems();
        let has = |text: &str| problems.iter().any(|p| p.contains(text));
        assert!(has("typo.lua") && has("\"scripts/spells\"") && has("\"raids\""));
        assert!(has("custom/x.lua") && has("rat.txt") && has("spells/x.lua"));
        assert_eq!(problems.len(), 6, "{problems:#?}");
    }

    /// `#` switches a file of an own folder off, whatever loader lists it.
    #[test]
    fn a_hash_switches_an_own_file_off() {
        let dir = tree();
        write(dir.path(), "own/a/scripts/weapons/#mine.lua", "");
        write(dir.path(), "own/a/scripts/weapons/.mine.lua.swp", "");
        write(dir.path(), "own/a/scripts/weapons/#rods.lua", "");
        let with = |layers: &[&str]| {
            own(&dir, ProtocolVersion::V772, layers).files("scripts/weapons", true)
        };
        assert_eq!(with(&["a"]), with(&[]));
    }

    #[test]
    fn a_removal_that_cannot_work_is_reported() {
        let dir = tree();
        for file in [
            "world/spawns.xml",
            "defs/doors.lua",
            "defs/scarab_tiles.lua",
        ] {
            write(dir.path(), file, "");
        }
        let list = "world/spawns.xml\ndefs/doors.lua\n../scripts/\n\
                    ./defs/scarab_tiles.lua\n./scripts/spells/\n";
        write(dir.path(), "own/a/removed.txt", list);
        let dp = own(&dir, ProtocolVersion::V772, &["a"]);
        let problems = dp.problems();
        assert_eq!(problems.len(), 3, "{problems:#?}");
        assert!(
            dp.files("scripts/spells", true).is_empty(),
            "./ is the same"
        );
        assert_eq!(dp.optional_file("defs/scarab_tiles.lua"), None);
    }

    /// What `--check-data` lists.
    #[test]
    fn each_own_file_says_what_it_does() {
        let dir = tree();
        for file in [
            "own/a/scripts/weapons/rods.lua",
            "own/b/scripts/weapons/rods.lua",
            "own/b/scripts/weapons/mine.lua",
            "own/b/formulas/860.lua",
            "own/b/formulas/772.lua",
            "own/b/raids/raids.xml",
            "own/b/removed.txt",
            "own/b/README.md",
        ] {
            write(dir.path(), file, "");
        }
        let dp = own(&dir, ProtocolVersion::V860, &["a", "b"]);
        let rods = PathBuf::from("scripts/weapons/rods.lua");
        let list = |layer: &str| -> Vec<(String, OwnFileKind)> {
            let files = dp.own_files(&dir.path().join(layer)).into_iter();
            let name = |f: &OwnFile| f.rel.display().to_string();
            files.map(|f| (name(&f), f.kind)).collect()
        };
        let below = |layer: &str| OwnFileKind::Replaces(dir.path().join(layer).join(&rods));
        assert_eq!(
            list("own/a"),
            [(rods.display().to_string(), below("versions/800"))]
        );
        let is = |name: &str, kind| (name.to_string(), kind);
        assert_eq!(
            list("own/b"),
            [
                is("formulas/772.lua", OwnFileKind::NotRead),
                is("formulas/860.lua", OwnFileKind::AddsTo),
                is("raids/raids.xml", OwnFileKind::AddsTo),
                is("removed.txt", OwnFileKind::Removes),
                is("scripts/weapons/mine.lua", OwnFileKind::New),
                is("scripts/weapons/rods.lua", below("own/a")),
            ]
        );
    }

    /// The shipped overlays must not start with complaints.
    #[test]
    fn the_shipped_overlays_have_no_problems() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let versions = [ProtocolVersion::V800, ProtocolVersion::V860].map(Into::into);
        for v in versions.into_iter().chain([MechanicsVersion::V740]) {
            assert!(DataPaths::for_version(&data, v).problems().is_empty());
        }
    }
}
