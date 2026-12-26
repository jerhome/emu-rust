//! The arcade files on the disk, for the scan and for the tidy: which folder is the one of the machine, which lists are
//! there, what an archive holds.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use super::check::{Content, own_files};
use super::{ARCADE_SOURCES, ArcadeList, ArcadeSource};
use crate::LibraryError;
use crate::archive::{ArchiveReader, EntryAccess, Fault, format_of};
use crate::catalog::Catalog;
use crate::custom::ARCADE_ID;

/// Whether the folders of a file, the name of the root first, give it to the arcade machine: the first folder below the
/// root named after a system decides, then the root itself. Under a root named after another system, never.
pub(crate) fn in_folder(cat: &Catalog, folders: &[String]) -> bool {
    let Some((root, below)) = folders.split_first() else {
        return false;
    };
    let is_system = |name: &String| cat.system(name).is_some();
    if root != ARCADE_ID && is_system(root) {
        return false;
    }
    below.iter().find(|name| is_system(name)).unwrap_or(root) == ARCADE_ID
}

pub(crate) type Lists = Vec<(&'static ArcadeSource, ArcadeList)>;

/// The lists of `dir` that can be used, and why the others cannot. A missing list is not an error.
pub(crate) fn load_lists(dir: &Path) -> (Lists, Vec<(PathBuf, LibraryError)>) {
    let (mut lists, mut refused) = (Vec::new(), Vec::new());
    for source in ARCADE_SOURCES {
        let path = dir.join(format!("{}.xml", source.core));
        match ArcadeList::load(&path) {
            Ok(list) => lists.push((source, list)),
            Err(LibraryError::Io { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => refused.push((path, e)),
        }
    }
    (lists, refused)
}

/// `Err`: the message to report. Nothing is decompressed.
pub(crate) fn read_header(path: &Path, cancel: &AtomicBool) -> Result<Content, String> {
    let format = format_of(path).ok_or_else(|| Fault::Corrupt.message())?;
    let archive =
        ArchiveReader::open(path, format, u64::MAX, cancel).map_err(|fault| fault.message())?;
    let mut content = Content {
        files: HashSet::new(),
        readable: true,
        whole: true,
    };
    for file in archive.entries.iter().map(|e| &e.info) {
        if !file.is_file || file.size == 0 {
            continue;
        }
        match file.crc32 {
            Some(crc32) if file.access == EntryAccess::Readable => {
                content.files.insert((crc32, file.size));
            }
            _ => content.whole = false,
        }
    }
    Ok(content)
}

/// The title of an archive found anywhere, when a list knows its name and it holds every file of the game that no parent
/// has (one file of a BIOS is enough). `None` too for an archive that cannot be wholly read, and for a game without a
/// file of its own: nothing tells it.
pub(crate) fn recognise(lists: &Lists, path: &Path, cancel: &AtomicBool) -> Option<String> {
    let name = path.file_stem()?.to_str()?.to_ascii_lowercase();
    let known = || lists.iter().filter_map(|(_, l)| Some((l, l.entry(&name)?)));
    known().next()?;
    let content = read_header(path, cancel).ok().filter(|c| c.whole)?;
    known()
        .any(|(list, entry)| {
            if entry.bios {
                let mut files = list.files(entry).iter();
                return files.any(|f| content.files.contains(&f.key));
            }
            let own = own_files(list, &name, entry);
            !own.is_empty() && own.iter().all(|key| content.files.contains(key))
        })
        .then_some(())?;
    // The title the scan gives it: the first list that knows it as a game.
    let game = known().find(|(_, e)| !e.bios).or_else(|| known().next());
    game.map(|(_, entry)| entry.title.to_string())
}
