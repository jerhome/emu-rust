//! System of a CD inside a `.zip` or `.7z` (ADR 0027 « Rangement », ADR 0023 §4.3), from the header of the archive
//! alone: nothing is decoded. The libretro Redump DATs list the first track of a disc, so a CD of several tracks is
//! mostly recognised by its name.

use std::collections::BTreeSet;
use std::path::Path;

use rusqlite::{Connection, params};

use super::{Classified, stem};
use crate::archive::{Listed, is_archive_ext};
use crate::catalog::Catalog;
use crate::db::{dat_lines, db_error};
use crate::scan::{is_disc_image, is_m3u, lower_ext};
use crate::tidy::{TidyReason, TidyStatus};
use crate::{LibraryError, SystemInfo};

/// Files that may be a part of the disc and that no DAT line can vouch for (`.chd` and `.pbp` too).
const UNCHECKED: &[&str] = &[
    "wav", "mp3", "ogg", "flac", "ape", "raw", "img", "mdf", "nrg", "cdi", "ecm",
];

/// `(system id, game)` of the DAT lines of one track.
type Lines = BTreeSet<(String, String)>;

#[derive(Default)]
struct Contents {
    /// `(crc32, size)` of every `.bin` and `.iso`; `None`: the header has no CRC32.
    tracks: Vec<Option<(u32, u64)>>,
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
                c.tracks.push(entry.info.crc32.map(|crc| (crc, size)));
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

    fn lines_of_tracks(
        &self,
        conn: &Connection,
        cat: &Catalog,
    ) -> Result<Vec<Lines>, LibraryError> {
        let lines = |track: &Option<(u32, u64)>| {
            let mut found = Lines::new();
            // Every official system, not only those of discs: a track that is also a cartridge proves nothing.
            for system in official(cat) {
                if let Some((crc, size)) = *track {
                    let games = dat_lines(conn, system, crc, size)?;
                    found.extend(games.into_iter().map(|(game, _)| (system.id.clone(), game)));
                }
            }
            Ok(found)
        };
        self.tracks.iter().map(lines).collect()
    }

    /// The one game listing every track, if it is of a disc system; `None` at the least doubt, two editions with the
    /// same tracks included.
    fn game(&self, cat: &Catalog, lines: &[Lines]) -> Option<(String, String)> {
        if self.unchecked || self.other_game || self.locked {
            return None;
        }
        let mut common = lines
            .iter()
            .cloned()
            .reduce(|a, b| a.intersection(&b).cloned().collect())?;
        let game = common.pop_first()?;
        let disc = cat.system(&game.0).is_some_and(|s| s.disc);
        (common.is_empty() && disc).then_some(game)
    }
}

/// Whether the tracks of an archive are those of a CD, be there a `.cue` or not. A cartridge in `.bin` is not.
pub(super) fn is_known(
    cat: &Catalog,
    conn: &Connection,
    entries: &[Listed],
) -> Result<bool, LibraryError> {
    let contents = Contents::of(cat, entries);
    if contents.tracks.is_empty() || contents.other_game {
        return Ok(false);
    }
    let lines = contents.lines_of_tracks(conn, cat)?;
    Ok(contents.game(cat, &lines).is_some())
}

/// The archive at `path` is known to hold a CD: sure by its tracks, else by its exact name, else the user's choice.
pub(super) fn classify(
    cat: &Catalog,
    conn: &Connection,
    path: &Path,
    entries: &[Listed],
) -> Result<Classified, LibraryError> {
    let contents = Contents::of(cat, entries);
    if contents.locked {
        return Ok(Classified::status(TidyStatus::Unknown));
    }
    let name = stem(path);
    let lines = contents.lines_of_tracks(conn, cat)?;
    if let Some((system, game)) = contents.game(cat, &lines) {
        return Ok(Classified::sure(&system, TidyReason::DatHash, game));
    }
    let mut choices: Vec<&SystemInfo> = official(cat)
        .filter(|s| s.extensions.iter().any(|e| contents.extensions.contains(e)))
        .collect();
    if choices.is_empty() {
        // Tracks alone, recognised by their first bytes.
        choices = official(cat).filter(|s| s.disc).collect();
    }
    if !contents.other_game {
        let mut named = Vec::new();
        for system in &choices {
            if has_game(conn, system, &name)? {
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

fn official(cat: &Catalog) -> impl Iterator<Item = &SystemInfo> {
    cat.systems().iter().filter(|s| !s.is_custom())
}

/// The name to the letter, unlike the name search of the scan.
fn has_game(conn: &Connection, system: &SystemInfo, name: &str) -> Result<bool, LibraryError> {
    conn.prepare_cached("SELECT EXISTS(SELECT 1 FROM dat_entry WHERE system = ?1 AND game = ?2)")
        .and_then(|mut stmt| stmt.query_row(params![system.id, name], |r| r.get(0)))
        .map_err(db_error)
}
