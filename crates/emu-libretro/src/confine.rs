//! Limits of the VFS (`vfs.rs`) for a core that plays a working copy (design v8.6-clavier-souris §8.2): the files of the
//! player stay out of its reach, and a disk is never in two drives.
//!
//! - Anything written, created, renamed or deleted is in the working folder.
//! - Anything read or listed is there or in one of the given folders (system, saves).
//! - A file already open is not opened again, whatever the mode: minivmac puts its disk in two drives, and tries again
//!   read-only when it cannot write.
//!
//! This is no sandbox: the core is native code and can bypass the VFS. Links are followed before a path is judged. The
//! state is global because the core may call the VFS from any thread; `ProcessGuard` allows one core at a time.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

type OpenFiles = Arc<Mutex<HashSet<PathBuf>>>;

static CURRENT: Mutex<Option<Arc<Confinement>>> = Mutex::new(None);

/// Every path is canonical.
pub(crate) struct Confinement {
    work: PathBuf,
    readable: Vec<PathBuf>,
    open: OpenFiles,
}

/// The file is open; dropped with its handle.
pub(crate) struct Lease {
    open: OpenFiles,
    path: PathBuf,
}

impl Drop for Lease {
    fn drop(&mut self) {
        lock(&self.open).remove(&self.path);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `None`: the core has the whole VFS.
pub(crate) fn current() -> Option<Arc<Confinement>> {
    lock(&CURRENT).clone()
}

pub(crate) fn set(confinement: Option<Confinement>) {
    *lock(&CURRENT) = confinement.map(Arc::new);
}

impl Confinement {
    /// Folders of `readable` that do not exist are left out.
    pub(crate) fn new(work: &Path, readable: &[&Path]) -> io::Result<Self> {
        Ok(Self {
            work: work.canonicalize()?,
            readable: readable
                .iter()
                .filter_map(|dir| dir.canonicalize().ok())
                .collect(),
            open: OpenFiles::default(),
        })
    }

    /// The file or folder exists and may be read or listed.
    pub(crate) fn may_read(&self, path: &Path) -> bool {
        path.canonicalize().is_ok_and(|p| self.readable(&p))
    }

    /// The entry itself, not what it links to, may be created, renamed or deleted.
    pub(crate) fn may_change(&self, path: &Path) -> bool {
        entry(path).is_some_and(|p| self.changeable(&p))
    }

    /// To call before opening the file. `None`: refused.
    pub(crate) fn open(&self, path: &Path, write: bool) -> Option<Lease> {
        let path = match path.canonicalize() {
            Ok(path) => path,
            // A link to nothing: opening it to write would create its target.
            Err(_) if path.is_symlink() => return None,
            Err(_) => entry(path)?,
        };
        let allowed = if write {
            self.changeable(&path)
        } else {
            self.readable(&path)
        };
        (allowed && lock(&self.open).insert(path.clone())).then(|| Lease {
            open: Arc::clone(&self.open),
            path,
        })
    }

    fn readable(&self, path: &Path) -> bool {
        path.starts_with(&self.work) || self.readable.iter().any(|dir| path.starts_with(dir))
    }

    fn changeable(&self, path: &Path) -> bool {
        path.starts_with(&self.work) && path != self.work
    }
}

/// `path` with its folder made canonical, its last component left as it is.
fn entry(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?;
    let folder = match path.parent()? {
        p if p.as_os_str().is_empty() => Path::new("."),
        p => p,
    };
    Some(folder.canonicalize().ok()?.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Bench {
        _temp: tempfile::TempDir,
        root: PathBuf,
        limits: Confinement,
    }

    /// `home/disk.img` is out of reach; `home/data/work/disk.img` is the copy.
    fn bench() -> Bench {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("home");
        let data = root.join("data");
        for dir in ["work", "work-other", "system"] {
            fs::create_dir_all(data.join(dir)).unwrap();
        }
        fs::write(root.join("disk.img"), b"original").unwrap();
        fs::write(data.join("work").join("disk.img"), b"copy").unwrap();
        fs::write(data.join("system").join("rom"), b"rom").unwrap();
        let limits = Confinement::new(
            &data.join("work"),
            &[&data.join("system"), &data.join("missing")],
        )
        .unwrap();
        Bench {
            _temp: temp,
            root,
            limits,
        }
    }

    #[test]
    fn a_file_is_open_once_until_it_is_closed() {
        let bench = bench();
        let data = bench.root.join("data");
        let disk = data.join("work").join("disk.img");
        let detour = data.join("system").join("..").join("work").join("disk.img");
        let lease = bench.limits.open(&disk, true).unwrap();
        for path in [&disk, &detour] {
            assert!(bench.limits.open(path, true).is_none());
            assert!(bench.limits.open(path, false).is_none());
        }
        let new = data.join("work").join("new.img");
        let _other = bench.limits.open(&new, true).unwrap();
        assert!(bench.limits.open(&new, true).is_none());
        drop(lease);
        assert!(bench.limits.open(&detour, false).is_some());
    }

    #[test]
    fn only_the_working_folder_is_written() {
        let bench = bench();
        let data = bench.root.join("data");
        let work = data.join("work");
        let rom = data.join("system").join("rom");
        assert!(bench.limits.open(&rom, false).is_some());
        assert!(bench.limits.may_read(&data.join("system")) && bench.limits.may_read(&work));
        assert!(bench.limits.may_change(&work.join("new")));
        let outside = [
            bench.root.join("disk.img"),
            work.join("..").join("..").join("disk.img"),
            data.join("work-other").join("new"),
            data.clone(),
            PathBuf::from("disk1.dsk"),
            work.join(".."),
        ];
        for path in &outside {
            assert!(!bench.limits.may_read(path), "{path:?}");
            assert!(bench.limits.open(path, false).is_none(), "{path:?}");
        }
        for path in outside.iter().chain([&rom, &work]) {
            assert!(!bench.limits.may_change(path), "{path:?}");
            assert!(bench.limits.open(path, true).is_none(), "{path:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_out_of_the_working_folder_are_refused() {
        let bench = bench();
        let work = bench.root.join("data").join("work");
        let link = |name: &str, target: &Path| {
            let link = work.join(name);
            std::os::unix::fs::symlink(target, &link).unwrap();
            link
        };
        let disk = link("link.img", &bench.root.join("disk.img"));
        let nothing = link("nothing.img", &bench.root.join("created.img"));
        let folder = link("folder", &bench.root);
        for path in [&disk, &nothing, &folder.join("disk.img")] {
            assert!(!bench.limits.may_read(path), "{path:?}");
            assert!(bench.limits.open(path, false).is_none(), "{path:?}");
            assert!(bench.limits.open(path, true).is_none(), "{path:?}");
        }
        assert!(!bench.limits.may_change(&folder.join("disk.img")));
        assert!(bench.limits.may_change(&disk), "the link itself");
    }
}
