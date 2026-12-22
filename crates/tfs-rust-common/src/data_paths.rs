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
//! starts a comment). A removal applies to the layers below the overlay that lists it.
//!
//! The chains are explicit (`overlay_chain`): 8.60 inherits 8.0, 7.4 has its own
//! folder, while 7.72 and 10.98 use the base alone.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::MechanicsVersion;

/// Folder under `data/` that holds the overlays.
pub const VERSIONS_DIR: &str = "versions";
/// File in an overlay that lists base files the version does not have.
pub const REMOVED_FILE: &str = "removed.txt";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataPaths {
    root: PathBuf,
    version: MechanicsVersion,
    /// Least specific first (the order they are applied in).
    overlays: Vec<PathBuf>,
}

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

    /// Files under `rel_dir` (relative to `data/`), merged over the chain and sorted by
    /// their path relative to `rel_dir`. `recursive` also lists subfolders. Folders that
    /// do not exist contribute nothing.
    pub fn files(&self, rel_dir: impl AsRef<Path>, recursive: bool) -> Vec<PathBuf> {
        let rel_dir = rel_dir.as_ref();
        let mut merged: BTreeMap<PathBuf, PathBuf> = BTreeMap::new();
        add_layer(&mut merged, &self.root.join(rel_dir), recursive);
        for overlay in &self.overlays {
            for removed in read_removed(overlay) {
                if let Ok(rest) = removed.strip_prefix(rel_dir) {
                    merged.remove(rest);
                }
            }
            add_layer(&mut merged, &overlay.join(rel_dir), recursive);
        }
        merged.into_values().collect()
    }

    /// The most specific copy of one file (`rel` is relative to `data/`), or its base path
    /// when no overlay has it. For files every version needs, so `removed.txt` is not read.
    pub fn file(&self, rel: impl AsRef<Path>) -> PathBuf {
        let rel = rel.as_ref();
        self.overlays
            .iter()
            .rev()
            .map(|o| o.join(rel))
            .find(|p| p.is_file())
            .unwrap_or_else(|| self.root.join(rel))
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

fn read_removed(overlay: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(overlay.join(REMOVED_FILE)) else {
        return Vec::new();
    };
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect()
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
}
