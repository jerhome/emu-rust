//! Private temporary folders holding extracted contents, and the sweep of those a dead process left behind.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use tempfile::TempDir;

const PREFIX: &str = "emu-rust-content-";

/// Empty file locked for as long as the folder is in use; a process that dies releases it.
const IN_USE: &str = ".in-use";

/// Age after which a folder that nobody holds is taken for the leftover of a dead process.
const STALE_CONTENT_AGE: Duration = Duration::from_secs(24 * 3600);

/// The system temporary directory: only production code calls this directly. Tests going through
/// the production API also create folders there, each with a unique name.
#[expect(
    clippy::disallowed_methods,
    reason = "production places extracted contents in the system temporary directory"
)]
pub(crate) fn system_temp_dir() -> PathBuf {
    std::env::temp_dir()
}

/// Removed when dropped: it must outlive the core that reads its files (Windows cannot delete an open file).
#[derive(Debug)]
pub(crate) struct ContentDir {
    /// `None` when the file system has no locks: only its age then protects the folder.
    in_use: Option<File>,
    /// `None` only while dropping.
    dir: Option<TempDir>,
}

impl ContentDir {
    /// In the temporary directory of the system.
    pub fn new() -> io::Result<Self> {
        Self::new_in(&system_temp_dir())
    }

    /// Owner-only (`0700` on Unix from creation): the shared temp dir is world-writable.
    pub fn new_in(parent: &Path) -> io::Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix(PREFIX);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir_in(parent)?;
        // Until the lock is held, a sweep spares the folder because it is new.
        let in_use = match lock_new(&dir.path().join(IN_USE)) {
            Ok(file) => Some(file),
            Err(e) => {
                tracing::warn!("temporary content folder not locked: {}", e.kind());
                None
            }
        };
        Ok(Self {
            in_use,
            dir: Some(dir),
        })
    }

    pub fn path(&self) -> &Path {
        self.dir.as_ref().map_or(Path::new(""), TempDir::path)
    }
}

impl Drop for ContentDir {
    fn drop(&mut self) {
        // Closed first: Windows cannot delete an open file.
        drop(self.in_use.take());
        if let Some(Err(e)) = self.dir.take().map(TempDir::close)
            && e.kind() != io::ErrorKind::NotFound
        {
            // Not `e` itself: it quotes the path.
            tracing::warn!("cannot remove a temporary content folder: {}", e.kind());
        }
    }
}

fn lock_new(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.try_lock()?;
    Ok(file)
}

/// Whether a process holds the lock of `dir`. Without a lock file (folder made by an earlier version) or without locks
/// in the file system: `false`, only the age counts.
fn is_in_use(dir: &Path) -> bool {
    let path = dir.join(IN_USE);
    // Neither created nor followed if it is a link.
    if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
        return false;
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    match options.open(&path) {
        // The lock is released at once: nobody takes it again on a folder this old.
        Ok(file) => matches!(file.try_lock(), Err(TryLockError::WouldBlock)),
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}

/// Removes the `emu-rust-content-*` folders of the system temporary directory older than 24 h, except those of a game
/// still being played: a crash or a killed process never ran the `Drop` that removes them. Best effort; returns how
/// many folders were removed.
pub fn sweep_stale_temp_dirs(now: SystemTime) -> usize {
    sweep_stale_in(&system_temp_dir(), now)
}

/// Same as [`sweep_stale_temp_dirs`] but scans `dir` instead of the system temporary directory.
pub fn sweep_stale_in(dir: &Path, now: SystemTime) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(PREFIX) {
            continue;
        }
        // `DirEntry::file_type` does not follow symlinks: a link is never entered.
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age >= STALE_CONTENT_AGE);
        if !stale || is_in_use(&entry.path()) {
            continue;
        }
        match fs::remove_dir_all(entry.path()) {
            Ok(()) => removed += 1,
            Err(e) => tracing::warn!(
                "cannot remove a stale temporary content folder: {}",
                e.kind()
            ),
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prepare::tests::test_dir::TestDir;

    fn tomorrow() -> SystemTime {
        SystemTime::now() + Duration::from_secs(25 * 3600)
    }

    #[test]
    fn sweep_removes_only_old_content_folders() {
        let tmp = TestDir::new();
        let old = tmp.path().join("emu-rust-content-abc");
        let other = tmp.path().join("something-else");
        let file = tmp.path().join("emu-rust-content-file");
        fs::create_dir(&old).unwrap();
        fs::create_dir(&other).unwrap();
        fs::write(old.join("g.lnx"), b"x").unwrap();
        fs::write(&file, b"x").unwrap();
        let now = SystemTime::now();
        assert_eq!(sweep_stale_in(tmp.path(), now), 0, "fresh folder kept");
        assert_eq!(sweep_stale_in(tmp.path(), tomorrow()), 1);
        assert!(!old.exists() && other.exists() && file.exists());
    }

    #[test]
    fn a_folder_in_use_is_kept_and_an_abandoned_one_is_removed() {
        let tmp = TestDir::new();
        let used = ContentDir::new_in(tmp.path()).unwrap();
        fs::write(used.path().join("g.lnx"), b"x").unwrap();
        // As left by a dead process: the lock file is there, nobody holds it.
        let abandoned = tmp.path().join("emu-rust-content-abc");
        fs::create_dir(&abandoned).unwrap();
        fs::write(abandoned.join(IN_USE), b"").unwrap();
        fs::write(abandoned.join("g.lnx"), b"x").unwrap();

        assert_eq!(sweep_stale_in(tmp.path(), tomorrow()), 1);
        assert!(!abandoned.exists());
        assert!(used.path().join("g.lnx").exists());
        let path = used.path().to_path_buf();
        drop(used);
        assert!(!path.exists());
    }

    /// A link named like the lock file is neither followed nor locked.
    #[cfg(unix)]
    #[test]
    fn a_link_does_not_pass_for_a_lock() {
        let tmp = TestDir::new();
        let used = ContentDir::new_in(tmp.path()).unwrap();
        let forged = tmp.path().join("emu-rust-content-abc");
        fs::create_dir(&forged).unwrap();
        std::os::unix::fs::symlink(used.path().join(IN_USE), forged.join(IN_USE)).unwrap();
        assert_eq!(sweep_stale_in(tmp.path(), tomorrow()), 1);
        assert!(!forged.exists() && used.path().join(IN_USE).exists());
    }
}
