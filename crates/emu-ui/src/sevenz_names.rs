//! Extensions of the files inside a `.7z`, for the launch (pad style, BIOS table, cartridge or floppies). Listing a
//! `.7z` can take [`emu_library::archive::MAX_7Z_LIST_TIME`]: a worker thread does it before the launch is decided, and
//! the interface thread only reads what is remembered here. The only names that leave this module are those of the disks
//! of a computer added by the user ([`disk_names`]), one of which may have to be chosen.
//!
//! The runtime lists the archive again when it extracts it, but its answer comes too late (and never for a core that
//! reads `.7z` itself): the content rules of a core absent from `cores.toml` are needed before the preparation, and the
//! pad style by every launch. Only the header is decoded (bounded), so the gate of the decoders is not taken, as in the
//! scan.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use emu_runtime::AddedRules;

use crate::lang::Message;

/// Archives remembered; the oldest is forgotten first.
const MAX_REMEMBERED: usize = 64;
/// A longer "extension" is the end of an odd name.
const MAX_EXTENSION: usize = 16;

/// Lower-case extensions, distinct, in archive order. Empty for an archive that cannot be read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Extensions {
    /// Of every file.
    pub all: Vec<String>,
    /// Of the files that are not empty; `""` stands for those without a usable extension.
    pub with_data: Vec<String>,
}

/// The file as it was listed: another content is listed again.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Self {
            path: path.to_owned(),
            size: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

static REMEMBERED: Mutex<Vec<(Stamp, Arc<Extensions>)>> = Mutex::new(Vec::new());

thread_local! {
    static INTERFACE_THREAD: Cell<bool> = const { Cell::new(false) };
}

/// From now on [`extensions`] answers "nothing known" on this thread rather than open an archive.
pub(crate) fn never_list_on_this_thread() {
    INTERFACE_THREAD.with(|t| t.set(true));
}

fn remembered() -> MutexGuard<'static, Vec<(Stamp, Arc<Extensions>)>> {
    REMEMBERED.lock().unwrap_or_else(|e| e.into_inner())
}

fn find(stamp: &Stamp) -> Option<Arc<Extensions>> {
    remembered()
        .iter()
        .find(|(s, _)| s == stamp)
        .map(|(_, e)| Arc::clone(e))
}

/// The `.7z` of `files` that a worker thread has to list (with [`extensions`]) before the interface thread asks. A
/// missing file has nothing to list.
pub(crate) fn to_list(files: &[PathBuf]) -> Vec<PathBuf> {
    files
        .iter()
        .filter(|f| crate::content::has_7z_ext(f))
        .filter(|f| Stamp::of(f).is_some_and(|s| find(&s).is_none()))
        .cloned()
        .collect()
}

/// Extensions inside the `.7z` at `path`, listed once per content. Blocks while listing, except on the interface
/// thread ([`never_list_on_this_thread`]).
pub(crate) fn extensions(path: &Path) -> Arc<Extensions> {
    let Some(stamp) = Stamp::of(path) else {
        return Arc::default();
    };
    if let Some(known) = find(&stamp) {
        return known;
    }
    if INTERFACE_THREAD.with(Cell::get) {
        tracing::debug!(".7z archive not listed yet: content unknown");
        return Arc::default();
    }
    let listed = Arc::new(list(path));
    let mut all = remembered();
    all.retain(|(s, _)| s.path != stamp.path);
    if all.len() >= MAX_REMEMBERED {
        all.remove(0);
    }
    all.push((stamp, Arc::clone(&listed)));
    listed
}

/// What [`disk_names`] was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DisksKey {
    stamp: Stamp,
    accepted: Vec<String>,
    rules: AddedRules,
}

/// The names of the disks, or why the archive gives none.
type DiskNames = Result<Vec<String>, Message>;

static REMEMBERED_DISKS: Mutex<Vec<(DisksKey, DiskNames)>> = Mutex::new(Vec::new());

fn known_disks(key: &DisksKey) -> Option<DiskNames> {
    let known = REMEMBERED_DISKS.lock().unwrap_or_else(|e| e.into_inner());
    known
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, names)| names.clone())
}

/// [`emu_runtime::archived_disk_names`], a `.7z` being listed once per content. `None`: it is not listed yet and this is
/// the interface thread, or the file is missing.
pub(crate) fn disk_names(
    archive: &Path,
    accepted: &[String],
    rules: &AddedRules,
) -> Option<DiskNames> {
    let list = || {
        emu_runtime::archived_disk_names(archive, accepted, rules)
            .map_err(|e| crate::ui::text::launch_error(&crate::UiError::Runtime(e)))
    };
    if !crate::content::has_7z_ext(archive) {
        return Some(list());
    }
    let key = DisksKey {
        stamp: Stamp::of(archive)?,
        accepted: accepted.to_vec(),
        rules: rules.clone(),
    };
    if let Some(known) = known_disks(&key) {
        return Some(known);
    }
    if INTERFACE_THREAD.with(Cell::get) {
        return None;
    }
    let names = list();
    let mut all = REMEMBERED_DISKS.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|(k, _)| k.stamp.path != key.stamp.path);
    if all.len() >= MAX_REMEMBERED {
        drop(all.remove(0));
    }
    all.push((key, names.clone()));
    Some(names)
}

/// The `.7z` of `files` whose disks a worker thread has to list first, with [`disk_names`].
pub(crate) fn disks_to_list(
    files: &[PathBuf],
    accepted: &[String],
    rules: &AddedRules,
) -> Vec<PathBuf> {
    let unknown = |file: &&PathBuf| {
        Stamp::of(file).is_some_and(|stamp| {
            let (accepted, rules) = (accepted.to_vec(), rules.clone());
            known_disks(&DisksKey {
                stamp,
                accepted,
                rules,
            })
            .is_none()
        })
    };
    files
        .iter()
        .filter(|f| crate::content::has_7z_ext(f))
        .filter(unknown)
        .cloned()
        .collect()
}

fn list(path: &Path) -> Extensions {
    let mut out = Extensions::default();
    // Unreadable: the reason is given by the extraction, which fails the same way.
    for entry in emu_library::archive::list_entries(path).unwrap_or_default() {
        if !entry.is_file {
            continue;
        }
        let ext = extension_of(&entry.name);
        if entry.size > 0 && !out.with_data.contains(&ext) {
            out.with_data.push(ext.clone());
        }
        if !ext.is_empty() && !out.all.contains(&ext) {
            out.all.push(ext);
        }
    }
    out
}

/// Extension of an entry (untrusted name, either separator); `""` without a usable one.
fn extension_of(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or_default();
    match file.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && !ext.is_empty()
                && ext.len() <= MAX_EXTENSION
                && ext.bytes().all(|b| b.is_ascii_graphic()) =>
        {
            ext.to_ascii_lowercase()
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_archive::write_7z;
    use crate::test_dir::TestDir;

    #[test]
    fn entry_names_only_give_clean_extensions() {
        for (name, expected) in [
            ("a/b.dir/Game.SFC", "sfc"),
            ("..\\..\\evil.md", "md"),
            ("folder.md/readme", ""),
            (".hidden", ""),
            ("name.", ""),
            ("x.s\u{202E}fc", ""),
            ("x.a\nb", ""),
            ("x.aaaaaaaaaaaaaaaaaaaaaaaa", ""),
        ] {
            assert_eq!(extension_of(name), expected, "{name:?}");
        }
    }

    #[test]
    fn the_interface_thread_never_opens_an_archive() {
        let dir = TestDir::new();
        let path = dir.path().join("Game.7z");
        write_7z(&path, &[("Game.sfc", b"rom"), ("empty.txt", b"")]);
        let files = [path.clone(), dir.path().join("missing.7z")];
        let on_interface = |path: &Path| {
            let path = path.to_owned();
            std::thread::spawn(move || {
                never_list_on_this_thread();
                (*extensions(&path)).clone()
            })
            .join()
            .unwrap()
        };
        assert_eq!(
            to_list(&files),
            std::slice::from_ref(&path),
            "not the missing one"
        );
        assert_eq!(on_interface(&path), Extensions::default());
        assert_eq!(
            to_list(&files),
            std::slice::from_ref(&path),
            "nothing was remembered"
        );

        let listed = extensions(&path);
        assert_eq!(listed.all, ["sfc", "txt"]);
        assert_eq!(listed.with_data, ["sfc"]);
        assert!(to_list(&files).is_empty());
        assert_eq!(on_interface(&path), *listed);

        // Another content under the same name.
        write_7z(&path, &[("Other game.md", b"other rom")]);
        assert_eq!(to_list(&files), std::slice::from_ref(&path));
        assert_eq!(extensions(&path).all, ["md"]);
    }

    #[test]
    fn a_damaged_archive_is_listed_once() {
        let dir = TestDir::new();
        let path = dir.path().join("bad.7z");
        std::fs::write(&path, b"not a 7z").unwrap();
        assert_eq!(*extensions(&path), Extensions::default());
        assert!(to_list(&[path]).is_empty());
    }
}
