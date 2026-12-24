//! System of a CD inside a `.zip` or `.7z` (ADR 0027 « Rangement », ADR 0023 §4.3), from the header of the archive
//! alone: nothing is decoded. The libretro Redump DATs list the first track of a disc, so a CD of several tracks is
//! mostly recognised by its name.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use rusqlite::Connection;

use super::{Classified, stem};
use crate::archive::{Listed, is_archive_ext};
use crate::catalog::Catalog;
use crate::db::{dat_lines, db_error};
use crate::scan::{is_cancelled, is_disc_image, is_m3u, lower_ext};
use crate::tidy::{TidyReason, TidyStatus};
use crate::{LibraryError, SystemInfo};

/// Files that may be a part of the disc and that no DAT line can vouch for (`.chd` and `.pbp` too).
const UNCHECKED: &[&str] = &[
    "wav", "mp3", "ogg", "flac", "ape", "raw", "img", "mdf", "nrg", "cdi", "ecm",
];

/// `(system id, game)` of the DAT lines of one track.
type Lines = BTreeSet<(String, String)>;

/// What the DATs of the official systems say, each question asked once per plan: many discs share a silent track, and
/// no index covers the names.
pub(super) struct Dats<'c> {
    cat: &'c Catalog,
    conn: &'c Connection,
    lines: RefCell<HashMap<(u32, u64), Rc<Lines>>>,
    names: RefCell<HashMap<String, HashSet<String>>>,
}

impl<'c> Dats<'c> {
    pub(super) fn new(cat: &'c Catalog, conn: &'c Connection) -> Self {
        Dats {
            cat,
            conn,
            lines: RefCell::default(),
            names: RefCell::default(),
        }
    }

    fn official(&self) -> impl Iterator<Item = &'c SystemInfo> + use<'c> {
        self.cat.systems().iter().filter(|s| !s.is_custom())
    }

    fn is_disc(&self, id: &str) -> bool {
        self.cat.system(id).is_some_and(|s| s.disc)
    }

    /// In every official system, not only those of discs: a track that is also a cartridge proves nothing.
    fn lines(&self, crc: u32, size: u64) -> Result<Rc<Lines>, LibraryError> {
        if let Some(known) = self.lines.borrow().get(&(crc, size)) {
            return Ok(known.clone());
        }
        let mut found = Lines::new();
        for system in self.official() {
            let games = dat_lines(self.conn, system, crc, size)?;
            found.extend(games.into_iter().map(|(game, _)| (system.id.clone(), game)));
        }
        let found = Rc::new(found);
        self.lines.borrow_mut().insert((crc, size), found.clone());
        Ok(found)
    }

    /// Lines of each distinct track; none for a track without CRC32.
    fn lines_of(
        &self,
        contents: &Contents,
        cancel: &AtomicBool,
    ) -> Result<Vec<Rc<Lines>>, LibraryError> {
        let lines = |track: &Option<(u32, u64)>| {
            if is_cancelled(cancel) {
                return Err(LibraryError::Cancelled);
            }
            track.map_or_else(|| Ok(Rc::default()), |(crc, size)| self.lines(crc, size))
        };
        contents.tracks.iter().map(lines).collect()
    }

    /// The name to the letter, unlike the name search of the scan.
    fn has_game(&self, system: &str, name: &str) -> Result<bool, LibraryError> {
        if let Some(names) = self.names.borrow().get(system) {
            return Ok(names.contains(name));
        }
        let names: HashSet<String> = self
            .conn
            .prepare_cached("SELECT DISTINCT game FROM dat_entry WHERE system = ?1")
            .and_then(|mut stmt| stmt.query_map([system], |r| r.get(0))?.collect())
            .map_err(db_error)?;
        let found = names.contains(name);
        self.names.borrow_mut().insert(system.to_owned(), names);
        Ok(found)
    }
}

#[derive(Default)]
struct Contents {
    /// Number of `.bin` and `.iso`.
    files: usize,
    /// Their distinct `(crc32, size)`; `None`: the header has no CRC32.
    tracks: BTreeSet<Option<(u32, u64)>>,
    /// Extensions of an official system, `.bin` and playlists excepted: what the user's choices come from.
    extensions: BTreeSet<String>,
    unchecked: bool,
    /// A game file that is not of a disc, or an archive.
    other_game: bool,
    /// A file of a game that emu-rust cannot decode.
    locked: bool,
}

impl Contents {
    fn of(cat: &Catalog, entries: &[Listed]) -> Self {
        let mut c = Contents::default();
        for entry in entries.iter().filter(|e| e.info.is_file) {
            // A name the scan would skip still counts here: it may be one more track.
            let name = entry.file_name.as_ref().unwrap_or(&entry.info.name);
            let Some(ext) = lower_ext(Path::new(name)) else {
                continue;
            };
            let size = entry.info.size;
            if ext == "bin" || ext == "iso" {
                c.files += 1;
                c.tracks.insert(entry.info.crc32.map(|crc| (crc, size)));
            } else if UNCHECKED.contains(&ext.as_str()) || (is_disc_image(&ext) && ext != "cue") {
                c.unchecked = true;
            } else if ext != "cue" && !is_m3u(&ext) {
                if size == 0 || !(is_archive_ext(&ext) || !cat.for_extension(&ext).is_empty()) {
                    continue;
                }
                c.other_game = true;
            }
            c.locked |= size > 0 && entry.info.access.fault().is_some();
            if ext != "bin" && !is_m3u(&ext) {
                c.extensions.insert(ext);
            }
        }
        c
    }

    /// The one game listing every track, if it is of a disc system; `None` at the least doubt, two editions with the
    /// same tracks included.
    fn game(&self, dats: &Dats<'_>, lines: &[Rc<Lines>]) -> Option<(String, String)> {
        if self.unchecked || self.other_game || self.locked {
            return None;
        }
        let (first, others) = lines.split_first()?;
        let mut common = first
            .iter()
            .filter(|line| others.iter().all(|l| l.contains(line)));
        let game = common.next()?;
        (common.next().is_none() && dats.is_disc(&game.0)).then(|| game.clone())
    }
}

/// Whether the `.bin` files of an archive without disc image are, or may be, the tracks of a CD: one is in the DAT of
/// a disc, or there are several and not all of them are in the DAT of a cartridge.
pub(super) fn may_be_disc(
    dats: &Dats<'_>,
    entries: &[Listed],
    cancel: &AtomicBool,
) -> Result<bool, LibraryError> {
    let contents = Contents::of(dats.cat, entries);
    if contents.files == 0 || contents.other_game {
        return Ok(false);
    }
    let lines = dats.lines_of(&contents, cancel)?;
    let of_disc = lines
        .iter()
        .any(|l| l.iter().any(|(system, _)| dats.is_disc(system)));
    Ok(of_disc || (contents.files > 1 && lines.iter().any(|l| l.is_empty())))
}

/// The archive at `path` holds a CD, or a `.bin` that nothing identifies: sure by its tracks, else by its exact name,
/// else the user's choice.
pub(super) fn classify(
    dats: &Dats<'_>,
    path: &Path,
    entries: &[Listed],
    cancel: &AtomicBool,
) -> Result<Classified, LibraryError> {
    let contents = Contents::of(dats.cat, entries);
    if contents.locked {
        return Ok(Classified::status(TidyStatus::Unknown));
    }
    let name = stem(path);
    let lines = dats.lines_of(&contents, cancel)?;
    if let Some((system, game)) = contents.game(dats, &lines) {
        return Ok(Classified::sure(&system, TidyReason::DatHash, game));
    }
    // Without a disc image, a `.bin` may be a track of any disc as well as a cartridge.
    let bare = !contents.extensions.iter().any(|e| is_disc_image(e));
    let choices: Vec<&SystemInfo> = dats
        .official()
        .filter(|s| {
            let takes = |e: &String| contents.extensions.contains(e) || (bare && e == "bin");
            (bare && s.disc) || s.extensions.iter().any(takes)
        })
        .collect();
    if !contents.other_game {
        let mut named = Vec::new();
        for system in &choices {
            if dats.has_game(&system.id, &name)? {
                named.push(*system);
            }
        }
        if let [one] = named.as_slice() {
            let contradicted = lines
                .iter()
                .any(|l| !l.is_empty() && l.iter().all(|(s, _)| *s != one.id));
            if one.disc && !contradicted {
                return Ok(Classified::sure(&one.id, TidyReason::DatName, name));
            }
        }
    }
    Ok(Classified::ambiguous(
        choices.iter().map(|s| s.id.clone()).collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Library;

    #[test]
    fn each_track_is_searched_once_and_a_cancellation_stops_the_search() {
        let lib = Library::open_in_memory().unwrap();
        let sql = "INSERT INTO dat_info (system, source, name, entries, imported_unix)
                       VALUES ('psx', 'redump', 'N', 1, 1);
                   INSERT INTO dat_entry (system, source, game, rom_name, size, crc32)
                       VALUES ('psx', 'redump', 'G', 'r', 10, 1);";
        lib.conn.execute_batch(sql).unwrap();
        let cat = Catalog::official();
        let dats = Dats::new(&cat, &lib.conn);
        let contents = Contents {
            files: 2,
            tracks: [Some((1, 10)), None].into(),
            ..Contents::default()
        };
        let cancel = AtomicBool::new(true);
        let stopped = dats.lines_of(&contents, &cancel);
        assert!(matches!(stopped, Err(LibraryError::Cancelled)));

        let never = AtomicBool::new(false);
        let first = dats.lines_of(&contents, &never).unwrap();
        assert_eq!(first.iter().map(|l| l.len()).sum::<usize>(), 1);
        assert!(dats.has_game("psx", "G").unwrap());
        // Answered without the database from now on.
        lib.conn.execute_batch("DELETE FROM dat_entry").unwrap();
        assert_eq!(dats.lines_of(&contents, &never).unwrap(), first);
        assert!(dats.has_game("psx", "G").unwrap());
    }
}
