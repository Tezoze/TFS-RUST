//! The shipped `data/` with some files changed or added, as an operator would do it. Everything
//! else is linked, so nothing is copied. Also included by the core crate's tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub struct EditedPack(PathBuf);

impl EditedPack {
    /// `files`: path in `data/` and text.
    pub fn new(files: &[(&str, &str)]) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let pack = Self(std::env::temp_dir().join(format!("tfs-pack-{}-{n}", std::process::id())));
        std::fs::create_dir_all(&pack.0).expect("folder");
        link_contents(&shipped(), &pack.0);
        for (rel, text) in files {
            pack.write(rel, text);
        }
        pack
    }

    pub fn root(&self) -> &Path {
        &self.0
    }

    pub fn write(&self, rel: &str, text: impl AsRef<[u8]>) {
        let path = self.0.join(rel);
        self.own_folder(path.parent().expect("folder"));
        let _ = std::fs::remove_file(&path);
        std::fs::write(path, text).expect("file");
    }

    #[allow(dead_code)]
    pub fn remove(&self, rel: &str) {
        let path = self.0.join(rel);
        self.own_folder(path.parent().expect("folder"));
        std::fs::remove_file(path).expect("a shipped file");
    }

    /// Turn a linked folder into one of the pack's own, with links to what is in it.
    fn own_folder(&self, folder: &Path) {
        if folder == self.0 {
            return;
        }
        self.own_folder(folder.parent().expect("inside the pack"));
        if folder.is_symlink() {
            let shipped = std::fs::read_link(folder).expect("link");
            remove_link(folder);
            std::fs::create_dir(folder).expect("folder");
            link_contents(&shipped, folder);
        } else if !folder.exists() {
            std::fs::create_dir(folder).expect("folder");
        }
    }
}

impl Drop for EditedPack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn shipped() -> PathBuf {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    data.canonicalize().expect("data folder")
}

fn link_contents(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).expect("folder").flatten() {
        let target = to.join(entry.file_name());
        #[cfg(unix)]
        std::os::unix::fs::symlink(entry.path(), target).expect("link");
        #[cfg(windows)]
        if entry.path().is_dir() {
            std::os::windows::fs::symlink_dir(entry.path(), target).expect("link");
        } else {
            std::os::windows::fs::symlink_file(entry.path(), target).expect("link");
        }
    }
}

fn remove_link(folder: &Path) {
    #[cfg(unix)]
    std::fs::remove_file(folder).expect("link");
    #[cfg(windows)]
    std::fs::remove_dir(folder).expect("link");
}
