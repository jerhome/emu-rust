//! Temporary folder private to one test, removed on drop (GitHub issue #6: no test writes in the shared `/tmp`).
//! Include with `#[path = "../../../tests/support/test_dir.rs"] mod test_dir;`; the crate needs `tempfile`.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

pub struct TestDir {
    tmp: tempfile::TempDir,
    root: PathBuf,
}

impl TestDir {
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        // macOS temp dirs sit behind the /var -> /private/var link.
        let root = fs::canonicalize(tmp.path()).unwrap();
        Self { tmp, root }
    }

    /// Canonical root.
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// The same folder as the system names it, through a link on macOS.
    pub fn uncanonical_path(&self) -> &Path {
        self.tmp.path()
    }

    /// Creates (if needed) `<root>/private-tmp`, meant to replace the system temporary folder: see [`tmp_vars`].
    pub fn private_tmp(&self) -> PathBuf {
        let dir = self.root.join("private-tmp");
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}

/// Variables that make `std::env::temp_dir()` answer `dir`, for `EnvGuard::set` (this process) or
/// `Command::envs` (a child).
pub fn tmp_vars(dir: &Path) -> Vec<(&'static str, &str)> {
    let value = dir.to_str().unwrap();
    let names: &[&str] = if cfg!(windows) {
        &["TMP", "TEMP"]
    } else {
        &["TMPDIR"]
    };
    names.iter().map(|name| (*name, value)).collect()
}
