//! System of a CD inside a `.zip` or `.7z` (ADR 0027 « Rangement », ADR 0023 §4.3), from the header of the archive
//! alone: nothing is decoded. The libretro Redump DATs list one file per disc, its first track: the other tracks are
//! always unknown. A complete Redump DAT, imported by hand, lists them all.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use rusqlite::Connection;

use super::{Classified, stem};
use crate::archive::{Listed, is_archive_ext};
use crate::catalog::Catalog;
use crate::db::{SEGA_32X, dat_lines, db_error};
use crate::scan::{audio_track_name, is_cancelled, is_disc_image, is_m3u, lower_ext};
use crate::tidy::{TidyReason, TidyStatus};
use crate::{LibraryError, SystemInfo};

/// Audio tracks of a `.cue`, in no DAT.
const AUDIO: &[&str] = &["wav", "mp3", "ogg", "flac", "ape", "raw"];
/// Images that emu-rust does not check: maybe another disc (`.chd` and `.pbp` too).
const UNCHECKED: &[&str] = &["img", "mdf", "nrg", "cdi", "ecm"];

/// `(system id, game)` of the DAT lines of one track, and whether it is the first track of that game.
type Lines = BTreeMap<(String, String), bool>;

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
            for (game, rom_name) in games {
                *found.entry((system.id.clone(), game)).or_default() |=
                    !audio_track_name(Path::new(&rom_name));
            }
        }
        let found = Rc::new(found);
        self.lines.borrow_mut().insert((crc, size), found.clone());
        Ok(found)
    }

    /// Lines of each track; none for a track without CRC32.
    fn lines_of(
        &self,
        contents: &Contents,
        cancel: &AtomicBool,
    ) -> Result<Vec<Rc<Lines>>, LibraryError> {
        let lines = |track: &Track| {
            if is_cancelled(cancel) {
                return Err(LibraryError::Cancelled);
            }
            track
                .id
                .map_or_else(|| Ok(Rc::default()), |(crc, size)| self.lines(crc, size))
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

/// A `.bin` or `.iso`.
struct Track {
    /// `(crc32, size)`; `None`: the header has no CRC32.
    id: Option<(u32, u64)>,
    iso: bool,
    /// Named `(Track 02)` or more.
    secondary: bool,
}

#[derive(Default)]
struct Contents {
    tracks: Vec<Track>,
    /// Number of `.cue`.
    sheets: usize,
    /// Extensions of an official system, `.bin` and playlists excepted: what the user's choices come from.
    extensions: BTreeSet<String>,
    /// [`UNCHECKED`], `.chd` or `.pbp`.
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
                c.tracks.push(Track {
                    id: entry.info.crc32.map(|crc| (crc, size)),
                    iso: ext == "iso",
                    secondary: audio_track_name(Path::new(name)),
                });
            } else if ext == "cue" {
                c.sheets += 1;
            } else if UNCHECKED.contains(&ext.as_str()) || is_disc_image(&ext) {
                c.unchecked = true;
            } else if !AUDIO.contains(&ext.as_str()) && !is_m3u(&ext) {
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

    /// Whether a file beside the recognised tracks may be another disc.
    fn another_disc(&self, lines: &[Rc<Lines>]) -> bool {
        let stray = |t: &Track| t.iso || self.sheets > 1 || (self.sheets == 0 && !t.secondary);
        let mut unknown = self.tracks.iter().zip(lines).filter(|(_, l)| l.is_empty());
        self.unchecked || unknown.any(|(t, _)| stray(t))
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
    if contents.tracks.is_empty() || contents.other_game {
        return Ok(false);
    }
    let lines = dats.lines_of(&contents, cancel)?;
    let of_disc = lines
        .iter()
        .any(|l| l.keys().any(|(system, _)| dats.is_disc(system)));
    Ok(of_disc || (contents.tracks.len() > 1 && lines.iter().any(|l| l.is_empty())))
}

/// The archive at `path` holds a CD, or a `.bin` that nothing identifies. Sure when the recognised tracks are of one
/// game, by themselves if the first one is there, or with the exact name of the file; suggested by that name alone; else the user's choice.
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
    // Without a disc image, a `.bin` may be a track of any disc as well as a cartridge.
    let bare = !contents.extensions.iter().any(|e| is_disc_image(e));
    let may_hold = |s: &SystemInfo| {
        let cartridge = || s.id == SEGA_32X || s.extensions.iter().any(|e| e == "bin");
        (bare && (s.disc || cartridge()))
            || s.extensions.iter().any(|e| contents.extensions.contains(e))
    };
    let choices: Vec<&SystemInfo> = dats.official().filter(|s| may_hold(s)).collect();
    let ambiguous = Classified::ambiguous(choices.iter().map(|s| s.id.clone()).collect());
    if contents.other_game {
        return Ok(ambiguous);
    }
    let name = stem(path);
    let mut named = Vec::new();
    for system in &choices {
        if dats.has_game(&system.id, &name)? {
            named.push(*system);
        }
    }
    let lines = dats.lines_of(&contents, cancel)?;
    let known: Vec<&Rc<Lines>> = lines.iter().filter(|l| !l.is_empty()).collect();
    let Some((first, others)) = known.split_first() else {
        return Ok(match named.as_slice() {
            [one] if one.disc => Classified::suggested(&one.id, TidyReason::DatName, name),
            _ => ambiguous,
        });
    };
    // The games that every recognised track is of.
    let common: Vec<&(String, String)> = first
        .keys()
        .filter(|line| others.iter().all(|l| l.contains_key(line)))
        .collect();
    if let [line @ (system, game)] = common.as_slice()
        && dats.is_disc(system)
        // The other tracks are the same in a translated disc, and often in several games.
        && known.iter().any(|l| l.get(line) == Some(&true))
        && !contents.another_disc(&lines)
        // A file named like another game contradicts its tracks.
        && (named.is_empty() || *game == name)
    {
        return Ok(Classified::sure(system, TidyReason::DatHash, game.clone()));
    }
    let same_name: Vec<&str> = common
        .iter()
        .filter(|(_, game)| *game == name)
        .map(|(system, _)| system.as_str())
        .collect();
    Ok(match same_name.as_slice() {
        [system] if dats.is_disc(system) => Classified::sure(system, TidyReason::DatName, name),
        _ => ambiguous,
    })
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
            tracks: [Some((1, 10)), None]
                .map(|id| Track {
                    id,
                    iso: false,
                    secondary: false,
                })
                .into(),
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
