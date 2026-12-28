//! Limits of the VFS (`vfs.rs`) for a core that plays a working copy (design v8.6-clavier-souris §8.2): the files of the
//! player stay out of its reach, and a disk is never in two drives.
//!
//! - Anything written, created, renamed or deleted is in the working folder.
//! - Anything read or listed is there or in one of the given folders (system, saves), or is a file linked from them.
//! - A file already open is not opened again, whatever the mode: minivmac puts its disk in two drives, and tries again
//!   read-only when it cannot write. Nor is it renamed or deleted meanwhile.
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

impl Lease {
    /// The file to open: links followed, unlike the path the core gave.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

/// Each method returns the path to act on; `None`: refused. The path of the core is not to be used after the check: on
/// macOS a final slash makes the system follow a link that the check did not.
impl Confinement {
    /// A folder of `readable` that cannot be used is left out, and logged.
    pub(crate) fn new(work: &Path, readable: &[&Path]) -> io::Result<Self> {
        let canonical = |dir: &&Path| {
            dir.canonicalize()
                .inspect_err(|e| {
                    tracing::warn!("the core cannot read {}: {e}", dir.display());
                })
                .ok()
        };
        Ok(Self {
            work: work.canonicalize()?,
            readable: readable.iter().filter_map(canonical).collect(),
            open: OpenFiles::default(),
        })
    }

    /// An existing file or folder, to read or list. A link that the player put directly in a readable folder may lead to
    /// a file elsewhere (a ROM kept with others): the core cannot make such a link through the VFS.
    pub(crate) fn may_read(&self, path: &Path) -> Option<PathBuf> {
        let target = path.canonicalize().ok()?;
        let inside = |dir: &PathBuf| target.starts_with(dir);
        let linked = || {
            let link = entry(path)?;
            let folder = link.parent()?;
            Some(target.is_file() && self.readable.iter().any(|dir| dir == folder))
        };
        (inside(&self.work) || self.readable.iter().any(inside) || linked() == Some(true))
            .then_some(target)
    }

    /// A new entry. The entry itself, not what it links to.
    pub(crate) fn may_create(&self, path: &Path) -> Option<PathBuf> {
        entry(path).filter(|p| self.changeable(p))
    }

    /// An entry to rename or delete, or the new name of one. Refused while it is open, or holds an open file: the file
    /// could be opened again under its other name.
    pub(crate) fn may_change(&self, path: &Path) -> Option<PathBuf> {
        self.may_create(path)
            .filter(|p| !lock(&self.open).iter().any(|open| open.starts_with(p)))
    }

    /// To call before opening the file.
    pub(crate) fn open(&self, path: &Path, write: bool) -> Option<Lease> {
        let path = if write {
            let entry = entry(path)?;
            let target = if entry.is_symlink() {
                // Fails on a link to nothing, whose target would be created.
                entry.canonicalize().ok()?
            } else {
                entry
            };
            Some(target).filter(|p| self.changeable(p))?
        } else {
            self.may_read(path)?
        };
        lock(&self.open).insert(path.clone()).then(|| Lease {
            open: Arc::clone(&self.open),
            path,
        })
    }

    fn changeable(&self, path: &Path) -> bool {
        path.starts_with(&self.work) && path != self.work
    }
}

/// `path` made canonical, except that a link in last position is not followed, even with a final slash.
fn entry(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?;
    let folder = match path.parent()? {
        p if p.as_os_str().is_empty() => Path::new("."),
        p => p,
    };
    let entry = folder.canonicalize().ok()?.join(name);
    if entry.is_symlink() {
        return Some(entry);
    }
    // The name as the disk spells it, where the case does not count.
    Some(entry.canonicalize().unwrap_or(entry))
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
        assert!(bench.limits.may_read(&data.join("system")).is_some());
        assert!(bench.limits.may_read(&work).is_some());
        assert!(bench.limits.may_change(&work.join("new")).is_some());
        let outside = [
            bench.root.join("disk.img"),
            work.join("..").join("..").join("disk.img"),
            data.join("work-other").join("new"),
            data.clone(),
            PathBuf::from("disk1.dsk"),
            work.join(".."),
        ];
        for path in &outside {
            assert!(bench.limits.may_read(path).is_none(), "{path:?}");
            assert!(bench.limits.open(path, false).is_none(), "{path:?}");
        }
        for path in outside.iter().chain([&rom, &work]) {
            assert!(bench.limits.may_change(path).is_none(), "{path:?}");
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
            assert!(bench.limits.may_read(path).is_none(), "{path:?}");
            assert!(bench.limits.open(path, false).is_none(), "{path:?}");
            assert!(bench.limits.open(path, true).is_none(), "{path:?}");
        }
        assert!(bench.limits.may_change(&folder.join("disk.img")).is_none());
        // The link itself, with a final slash too.
        let slash = PathBuf::from(format!("{}/", folder.display()));
        for path in [&folder, &slash] {
            let entry = bench.limits.may_change(path).unwrap();
            assert_eq!(entry.as_os_str(), folder_entry(&work).as_os_str());
        }
        let slash = PathBuf::from(format!("{}/", nothing.display()));
        assert!(bench.limits.open(&slash, true).is_none());
    }

    #[cfg(unix)]
    fn folder_entry(work: &Path) -> PathBuf {
        work.canonicalize().unwrap().join("folder")
    }

    #[test]
    fn an_open_file_keeps_its_name() {
        let bench = bench();
        let work = bench.root.join("data").join("work");
        let folder = work.join("folder");
        fs::create_dir(&folder).unwrap();
        let disk = folder.join("disk.img");
        let lease = bench.limits.open(&disk, true).unwrap();
        for path in [&disk, &folder] {
            assert!(bench.limits.may_change(path).is_none(), "{path:?}");
        }
        assert!(bench.limits.may_create(&folder).is_some());
        assert!(bench.limits.may_change(&work.join("disk.img")).is_some());
        drop(lease);
        assert!(bench.limits.may_change(&disk).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_put_in_the_system_folder_leads_to_a_file_to_read() {
        let bench = bench();
        let system = bench.root.join("data").join("system");
        let original = bench.root.join("disk.img");
        fs::create_dir(system.join("deep")).unwrap();
        let link = |name: PathBuf, target: &Path| {
            let link = system.join(name);
            std::os::unix::fs::symlink(target, &link).unwrap();
            link
        };
        let rom = link("link.rom".into(), &original);
        let lease = bench.limits.open(&rom, false).unwrap();
        assert_eq!(lease.path(), original.canonicalize().unwrap());
        drop(lease);
        assert!(bench.limits.open(&rom, true).is_none());
        let folder = link("folder".into(), &bench.root);
        let deep = link(Path::new("deep").join("link.rom"), &original);
        for path in [&folder, &folder.join("disk.img"), &deep] {
            assert!(bench.limits.may_read(path).is_none(), "{path:?}");
        }
    }
}
