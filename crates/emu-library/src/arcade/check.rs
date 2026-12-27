//! Whether the files a core asks for a game are there (design v8.5 section 6): the list, against the CRC32 and sizes of
//! the headers. Pure: it opens nothing. What cannot be known is `Unchecked`, never a mark.

use std::collections::HashSet;
use std::rc::Rc;

use super::list::{ArcadeList, Entry, FileKey};
use super::{ArcadeCheck, ArcadeSource, ArcadeStatus};

/// Parents followed, the BIOS included; a list may hold a loop.
const MAX_PARENTS: usize = 4;
/// Names kept in [`ArcadeCheck::missing`].
const MAX_MISSING: usize = 20;

/// What the header of an archive tells.
#[derive(Debug, Default)]
pub(crate) struct Content {
    pub(crate) files: HashSet<FileKey>,
    /// The archive could be opened.
    pub(crate) readable: bool,
    /// Every file is in `files`: neither damaged, nor encrypted, nor packed in a way emu-rust does not read.
    pub(crate) whole: bool,
}

struct Parent<'l> {
    name: &'l str,
    /// `None`: the list does not describe it (`psarc95`), it is taken for a BIOS.
    entry: Option<&'l Entry>,
    files: HashSet<FileKey>,
    archives: Vec<Rc<Content>>,
}

/// Files of one BIOS that a game asks for.
#[derive(Default)]
struct Board {
    asked: usize,
    found: usize,
    fixed_missing: bool,
    revisions: usize,
    revisions_found: usize,
}

/// `own`: the archive of the game first, then the others of the same name the core also opens; empty if the core does
/// not read this kind of archive. `archives_of`: the archives of a parent, by its name, that the core finds.
pub(crate) fn check(
    list: &ArcadeList,
    source: &ArcadeSource,
    name: &str,
    own: &[Rc<Content>],
    archives_of: &mut dyn FnMut(&str) -> Vec<Rc<Content>>,
) -> ArcadeCheck {
    let mut check = ArcadeCheck {
        core: source.core.to_owned(),
        title: None,
        status: ArcadeStatus::Unknown,
        missing: Vec::new(),
        poor: false,
        samples: None,
    };
    let Some(entry) = list.entry(name).filter(|e| !e.bios) else {
        return check;
    };
    check.title = Some(entry.title.to_string());
    check.poor = entry.poor;
    check.samples = entry.samples.as_deref().map(str::to_owned);
    if entry.disk {
        check.status = ArcadeStatus::HardDisk;
        return check;
    }
    check.status = ArcadeStatus::Unchecked;
    if own.is_empty() {
        return check;
    }
    let parents = parents_of(list, name, entry, archives_of);
    let (status, missing) = compare(list, source, entry, own, &parents);
    let mut read = own.iter().chain(parents.iter().flat_map(|p| &p.archives));
    // An archive that could not be read may hold what is missing.
    if status == ArcadeStatus::Complete || read.all(|c| c.whole) {
        check.status = status;
        check.missing = missing;
    }
    check
}

fn parents_of<'l>(
    list: &'l ArcadeList,
    name: &str,
    entry: &'l Entry,
    archives_of: &mut dyn FnMut(&str) -> Vec<Rc<Content>>,
) -> Vec<Parent<'l>> {
    let mut parents: Vec<Parent<'l>> = Vec::new();
    let mut next = entry.romof.as_deref();
    while let Some(parent) = next
        && parents.len() < MAX_PARENTS
        && parent != name
        && !parents.iter().any(|p| p.name == parent)
    {
        let entry = list.entry(parent);
        parents.push(Parent {
            name: parent,
            entry,
            files: entry
                .map(|e| list.files(e).iter().map(|f| f.key).collect())
                .unwrap_or_default(),
            archives: archives_of(parent),
        });
        next = entry.and_then(|e| e.romof.as_deref());
    }
    parents
}

/// The files a game asks for that none of its parents has: those that tell its archive from any other.
pub(crate) fn own_files(list: &ArcadeList, name: &str, entry: &Entry) -> Vec<FileKey> {
    let parents = parents_of(list, name, entry, &mut |_| Vec::new());
    let undescribed = parents.iter().any(|p| p.entry.is_none());
    let files = list.files(entry).iter();
    files
        .filter(|f| !f.revision && !(undescribed && f.merged))
        .map(|f| f.key)
        .filter(|key| !parents.iter().any(|p| p.files.contains(key)))
        .collect()
}

fn compare(
    list: &ArcadeList,
    source: &ArcadeSource,
    entry: &Entry,
    own: &[Rc<Content>],
    parents: &[Parent<'_>],
) -> (ArcadeStatus, Vec<String>) {
    let is_found = |key: &FileKey| {
        let archives = own.iter().chain(parents.iter().flat_map(|p| &p.archives));
        archives.into_iter().any(|c| c.files.contains(key))
    };
    let is_bios = |p: &Parent<'_>| p.entry.is_none_or(|e| e.bios);
    let undescribed = parents.iter().position(|p| p.entry.is_none());
    let mut boards: Vec<Board> = parents.iter().map(|_| Board::default()).collect();
    let mut absent_parents: Vec<usize> = Vec::new();
    let mut files: Vec<&str> = Vec::new();
    let (mut own_missing, mut parent_missing) = (false, false);
    for file in list.files(entry) {
        // The first set that had the file: a BIOS, else the farthest parent.
        let origins = || (0..parents.len()).filter(|i| parents[*i].files.contains(&file.key));
        let origin = origins()
            .find(|i| is_bios(&parents[*i]))
            .or_else(|| origins().next_back())
            .or(undescribed.filter(|_| file.merged));
        let found = is_found(&file.key);
        match origin {
            Some(i) if is_bios(&parents[i]) => {
                let board = &mut boards[i];
                board.asked += 1;
                board.found += usize::from(found);
                if file.revision {
                    board.revisions += 1;
                    board.revisions_found += usize::from(found);
                } else {
                    board.fixed_missing |= !found;
                }
            }
            // One of several, without a BIOS to look for it in: nothing to say.
            _ if found || file.revision => {}
            Some(i) => {
                parent_missing = true;
                if !parents[i].archives.is_empty() {
                    files.push(list.name_of(file));
                } else if !absent_parents.contains(&i) {
                    absent_parents.push(i);
                }
            }
            None => {
                own_missing = true;
                files.push(list.name_of(file));
            }
        }
    }
    let unmet = |board: &Board| board.asked == 0 || board.found < board.asked;
    // It may be the right BIOS: only its name is known, and nothing of it could be read.
    let unread_bios = parents.iter().zip(&boards).any(|(parent, board)| {
        let archives = &parent.archives;
        parent.entry.is_none()
            && unmet(board)
            && !archives.is_empty()
            && !archives.iter().any(|c| c.readable)
    });
    let absent_bios: Vec<usize> = (0..parents.len())
        .filter(|&i| {
            let (parent, board) = (&parents[i], &boards[i]);
            if parent.entry.is_none() {
                return parent.archives.is_empty() && unmet(board);
            }
            if source.marks_bios_revisions {
                board.fixed_missing || (board.revisions > 0 && board.revisions_found == 0)
            } else {
                board.asked > 0 && board.found == 0
            }
        })
        .collect();
    let status = if own_missing {
        ArcadeStatus::OtherVersion
    } else if parent_missing {
        if absent_parents.is_empty() {
            ArcadeStatus::OtherVersion
        } else {
            ArcadeStatus::ParentMissing
        }
    } else if !absent_bios.is_empty() {
        ArcadeStatus::BiosMissing
    } else if unread_bios || list.files(entry).is_empty() {
        // Nothing to compare.
        ArcadeStatus::Unchecked
    } else {
        ArcadeStatus::Complete
    };
    // The archives first: they are never cut from the end of a long answer.
    let archives = absent_parents.iter().chain(&absent_bios);
    let missing = archives
        .map(|i| format!("{}.zip", parents[*i].name))
        .chain(files.into_iter().map(str::to_owned))
        .take(MAX_MISSING)
        .collect();
    (status, missing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arcade::ARCADE_SOURCES;

    /// Every game of a real list, with archives made from the list itself (each file once, where it comes from), is
    /// complete; without its archive, it is not.
    #[test]
    #[ignore = "needs the real lists: EMU_ARCADE_LISTS=<folder of <core>.xml>"]
    fn every_real_game_is_complete_with_its_own_archives() {
        let folder = std::env::var_os("EMU_ARCADE_LISTS").expect("EMU_ARCADE_LISTS");
        for source in ARCADE_SOURCES {
            let path = std::path::Path::new(&folder).join(format!("{}.xml", source.core));
            let list = ArcadeList::load(&path).unwrap();
            // What a split collection holds: the files that no parent has.
            let split = |name: &str| -> Vec<Rc<Content>> {
                let Some(entry) = list.entry(name) else {
                    return vec![Rc::new(Content {
                        readable: true,
                        whole: true,
                        ..Content::default()
                    })];
                };
                let mut files: HashSet<FileKey> = list.files(entry).iter().map(|f| f.key).collect();
                for parent in parents_of(&list, name, entry, &mut |_| Vec::new()) {
                    files.retain(|f| !parent.files.contains(f));
                }
                vec![Rc::new(Content {
                    files,
                    readable: true,
                    whole: true,
                })]
            };
            let mut counts = std::collections::BTreeMap::new();
            for name in list.names().filter(|n| !list.is_bios(n)) {
                let whole = check(&list, source, name, &split(name), &mut |p| split(p));
                let alone = check(&list, source, name, &split(name), &mut |_| Vec::new());
                *counts
                    .entry(format!("{:?}, alone {:?}", whole.status, alone.status))
                    .or_insert(0) += 1;
                let expected = [ArcadeStatus::Complete, ArcadeStatus::HardDisk];
                assert!(expected.contains(&whole.status), "{name}: {whole:?}");
            }
            println!("{}: {counts:#?}", source.core);
        }
    }
}
