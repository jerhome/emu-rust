//! Which working copies a savestate was made with (ADR 0027, « Sauvegardes d'état et chemin des disquettes »): puae and
//! hatari keep the path of the floppies in the state and write there once it is loaded, whatever game is there now.
//!
//! The note is `none`, or a fingerprint of the path of the folder as the core got it, followed by that of the mark left
//! beside the folder when the player last started over: the new copies often take the same path. A fingerprint, because
//! a path may be longer than a value of the header, or not UTF-8. Copies deleted to make room leave no mark: they are
//! made again identical.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::content::io_error;
use crate::error::RuntimeError;
use crate::media::for_core;
use crate::saves::{FileMode, fnv1a64, read_bounded, write_atomic};
use crate::work_lock::reset_mark_name;

const NONE: &str = "none";
const MAX_MARK_BYTES: usize = 256;

/// What a session writes in its states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkNote(String);

impl WorkNote {
    pub fn none() -> Self {
        Self(NONE.to_owned())
    }

    /// For the copies in `dir`, whose lock is held.
    pub fn of(dir: &Path) -> Self {
        let path = path_print(dir);
        Self(match read_mark(&mark_path(dir)) {
            Ok(None) => path,
            Ok(Some(mark)) => format!("{path}+{:016x}", fnv1a64(&mark)),
            Err(e) => {
                tracing::warn!("mark of the working copies not read: {}", e.kind());
                // Which states are from before cannot be told: only those of this session are accepted.
                format!("{path}+{:016x}", fnv1a64(unique().as_bytes()))
            }
        })
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_none(&self) -> bool {
        self.0 == NONE
    }
}

/// Whether `note`, read in a state, is about the copies in `dir`, before or after the player started over.
pub(crate) fn designates(note: &str, dir: &Path) -> bool {
    let saved = note.split('+').next();
    // Up to 8.6.0-rc.2, the path was given to every core as it is.
    saved == Some(path_print(dir).as_str()) || saved == Some(print_of(&absolute(dir)).as_str())
}

/// Links are not resolved: the core keeps the path it was given, written as [`for_core`] does. applewin finds in a state
/// the name of its own copy, which depends on it: one made with the other form would start without its disk.
fn path_print(dir: &Path) -> String {
    let dir = absolute(dir);
    // `<saves>/<core_id>/<game>.disks`
    let core_id = dir.parent().and_then(Path::file_name);
    let core_id = core_id.unwrap_or_default().to_string_lossy();
    print_of(&for_core(&core_id, &dir))
}

fn absolute(dir: &Path) -> PathBuf {
    std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf())
}

fn print_of(dir: &Path) -> String {
    format!("{:016x}", fnv1a64(&exact_bytes(dir)))
}

#[cfg(unix)]
fn exact_bytes(path: &Path) -> Vec<u8> {
    crate::workcopy::path_key(path)
}

#[cfg(windows)]
fn exact_bytes(path: &Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn mark_path(dir: &Path) -> PathBuf {
    let folder = dir.file_name().unwrap_or_default().to_string_lossy();
    dir.with_file_name(reset_mark_name(&folder))
}

fn read_mark(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }
    let mark = read_bounded(path, MAX_MARK_BYTES)?;
    if mark.len() > MAX_MARK_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(mark))
}

/// Never given twice, whatever the clock says.
fn unique() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("{now}-{}-{n}", std::process::id())
}

/// The mark of a folder about to be deleted at the request of the player.
pub(crate) struct ResetMark {
    path: PathBuf,
    /// `Ok(None)`: there was none.
    before: io::Result<Option<Vec<u8>>>,
}

impl ResetMark {
    /// Under the lock of the folder. An error means that nothing must be deleted: the states of before could not be
    /// refused.
    pub fn renew(saves_core_dir: &Path, folder: &str) -> Result<Self, RuntimeError> {
        let path = saves_core_dir.join(reset_mark_name(folder));
        let before = read_mark(&path);
        let mark = format!("emu-rust reset 1\n{}\n", unique());
        write_atomic(&path, mark.as_bytes(), FileMode::Default).map_err(|e| io_error(&path, e))?;
        Ok(Self { path, before })
    }

    /// The folder could not be deleted: its states are good again. If this fails, or if the mark of before is not known,
    /// they stay refused: without any mark, those from before an earlier reset would be accepted.
    pub fn put_back(self) {
        let done = match &self.before {
            Ok(Some(mark)) => write_atomic(&self.path, mark, FileMode::Default),
            Ok(None) => fs::remove_file(&self.path),
            Err(e) => Err(e.kind().into()),
        };
        if let Err(e) = done {
            tracing::warn!("mark of the working copies not put back: {}", e.kind());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state made while the path was given otherwise is refused, but still keeps the copies from being evicted.
    #[test]
    fn a_state_of_the_other_form_of_the_path_is_told_apart() {
        let tmp = tempfile::tempdir().unwrap();
        for core in ["applewin", "puae"] {
            let dir = tmp.path().join(core).join("Foo.disks");
            let before = print_of(&absolute(&dir));
            let now = WorkNote::of(&dir);
            assert!(designates(&before, &dir) && designates(now.as_str(), &dir));
            let told_apart = cfg!(windows) && core == "applewin";
            assert_eq!(now.as_str() != before, told_apart, "{core}");
        }
    }
}
