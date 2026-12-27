//! The CD of a console held by a `.zip` or `.7z` (ADR 0027 « 8.1.1 », design v8.1 §9.3.2): which files of the
//! archive make it, and the `.cue` rewritten for the names they have once extracted. The scan and the launch share
//! these rules, and so does the tidy, which also finds here the console of a CD its folder and first track do not
//! name (ADR 0027 « Rangement », ADR 0023 §4.3), from the header of the archive alone. The libretro Redump DATs list
//! one file per disc, its first track: the other tracks are always unknown. A complete Redump DAT, imported by hand,
//! lists them all. Every input is untrusted.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use rusqlite::Connection;

use crate::archive::{
    ArchiveEntryInfo, ArchiveReader, Fault, Listed, MAX_DISC_ARCHIVE_BYTES, MAX_DISC_BYTES,
    entry_file_name, format_of, is_archive_ext, is_cancelled,
};
use crate::catalog::Catalog;
use crate::db::{RedumpEntry, RedumpSet, SEGA_32X, dat_lines, db_error};
use crate::disc::{MAX_CUE_REFERENCES, MAX_CUE_SIZE, file_line_name};
use crate::scan::{EXECUTABLE_EXTENSIONS, audio_track_name, is_disc_image, is_m3u, lower_ext};
use crate::tidy::{Classified, TidyReason, TidyStatus, stem};
use crate::{LibraryError, SystemInfo};

/// Files that may go with a `.cue`.
const TRACKS: &[&str] = &[
    "bin", "iso", "img", "wav", "mp3", "ogg", "flac", "ape", "raw",
];
/// A CD by themselves, without a `.cue`.
const IMAGES: &[&str] = &["iso", "chd", "pbp"];
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";
/// `FILE` lines of a `.cue` of an archive: two for each of the 99 tracks of a CD (a gap kept in another file).
const MAX_CUE_FILE_LINES: usize = 2 * MAX_CUE_REFERENCES;

/// One file of an archive, as its listing names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedFile {
    /// Raw name in the archive, folders included.
    pub entry: String,
    pub size: u64,
    /// `None`: the archive gives none.
    pub crc32: Option<u32>,
}

/// The files of the only CD of an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedDisc {
    /// The `.cue`, `.iso`, `.chd` or `.pbp`.
    pub main: ArchivedFile,
    /// Tracks that may go with a `.cue`, in archive order; empty for the others.
    pub tracks: Vec<ArchivedFile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ArchivedDiscRefusal {
    SeveralDiscs,
    /// Tracks without a `.cue`.
    TrackWithoutCue,
    /// A `.cue` without any file that may be its track.
    NoTrack,
    /// Two files that would have the same name once extracted (case ignored).
    SameName,
    /// Larger than [`MAX_DISC_BYTES`] once extracted.
    TooLarge,
}

impl ArchivedDiscRefusal {
    /// English, without any path.
    pub fn message(self) -> &'static str {
        match self {
            Self::SeveralDiscs => {
                "several CDs in the archive: extract it, or convert each CD to CHD"
            }
            Self::TrackWithoutCue => {
                "CD track without a .cue file in the archive: add the .cue, or extract the archive"
            }
            Self::NoTrack => {
                ".cue file without a readable track in the archive (.ecm tracks, for instance): convert the tracks back \
                 to .bin, or convert the CD to CHD"
            }
            Self::SameName => {
                "two files of the CD would have the same name once extracted: extract the archive and \
                 rename them"
            }
            Self::TooLarge => "CD too large: 2 GiB at most once extracted",
        }
    }
}

/// What macOS adds to an archive, never a file of a CD: the `__MACOSX` folder, the AppleDouble `._` files and
/// `.DS_Store`. `entry`: raw name, folders included.
pub(crate) fn is_mac_junk(entry: &str) -> bool {
    let mut parts = entry.rsplit(['/', '\\']);
    let file = parts.next().unwrap_or_default();
    file.starts_with("._") || file == ".DS_Store" || parts.any(|folder| folder == "__MACOSX")
}

/// `None`: no console CD here (cartridge, floppies, DOS game). Header only; nothing is decoded.
pub fn archived_disc(
    entries: &[ArchiveEntryInfo],
) -> Option<Result<ArchivedDisc, ArchivedDiscRefusal>> {
    // (entry, file name in lower case, extension)
    let files: Vec<(&ArchiveEntryInfo, String, String)> = entries
        .iter()
        .filter(|e| e.is_file && e.size > 0 && !is_mac_junk(&e.name))
        .filter_map(|e| {
            let name = entry_file_name(e.name.as_bytes())?;
            let ext = lower_ext(Path::new(&name))?;
            Some((e, name.to_lowercase(), ext))
        })
        .collect();
    // A program makes it a DOS game (design v4.0 §3.4), whatever disc image lies beside it.
    if files
        .iter()
        .any(|(_, _, ext)| EXECUTABLE_EXTENSIONS.contains(&ext.as_str()))
    {
        return None;
    }
    let of = |wanted: &[&str]| -> Vec<&(&ArchiveEntryInfo, String, String)> {
        files
            .iter()
            .filter(|(_, _, ext)| wanted.contains(&ext.as_str()))
            .collect()
    };
    let (main, tracks) = match of(&["cue"]).as_slice() {
        [] => match of(IMAGES).as_slice() {
            [] => return None,
            [one] => (*one, Vec::new()),
            _ => return Some(Err(ArchivedDiscRefusal::SeveralDiscs)),
        },
        [cue] if of(&["chd", "pbp"]).is_empty() => match of(TRACKS) {
            tracks if tracks.is_empty() => return Some(Err(ArchivedDiscRefusal::NoTrack)),
            tracks => (*cue, tracks),
        },
        _ => return Some(Err(ArchivedDiscRefusal::SeveralDiscs)),
    };
    let mut names: Vec<&str> = std::iter::once(main)
        .chain(tracks.iter().copied())
        .map(|(_, name, _)| name.as_str())
        .collect();
    names.sort_unstable();
    if names.windows(2).any(|pair| pair[0] == pair[1]) {
        return Some(Err(ArchivedDiscRefusal::SameName));
    }
    let total = std::iter::once(main)
        .chain(tracks.iter().copied())
        .fold(0u64, |sum, (e, _, _)| sum.saturating_add(e.size));
    if total > MAX_DISC_BYTES {
        return Some(Err(ArchivedDiscRefusal::TooLarge));
    }
    let file = |e: &ArchiveEntryInfo| ArchivedFile {
        entry: e.name.clone(),
        size: e.size,
        crc32: e.crc32,
    };
    Some(Ok(ArchivedDisc {
        main: file(main.0),
        tracks: tracks.iter().map(|(e, _, _)| file(e)).collect(),
    }))
}

/// [`archived_disc`] of the file. Blocking: never on the UI thread.
pub fn read_archived_disc(
    archive: &Path,
    cancel: &AtomicBool,
) -> Result<Option<Result<ArchivedDisc, ArchivedDiscRefusal>>, LibraryError> {
    let path = || archive.to_path_buf();
    let format = format_of(archive).ok_or_else(|| LibraryError::Archive {
        path: path(),
        message: "unknown format".to_owned(),
    })?;
    if is_cancelled(cancel) {
        return Err(LibraryError::Cancelled);
    }
    let max = MAX_DISC_ARCHIVE_BYTES;
    let reader =
        ArchiveReader::open_bounded(archive, format, max, max, cancel).map_err(|fault| {
            match fault {
                _ if is_cancelled(cancel) => LibraryError::Cancelled,
                Fault::Io(source) => LibraryError::Io {
                    path: path(),
                    source,
                },
                Fault::FileTooLarge => LibraryError::TooLarge { path: path() },
                // `LibraryError::Archive` already says that the archive cannot be read.
                Fault::Zip(message) => LibraryError::Archive {
                    path: path(),
                    message,
                },
                other => LibraryError::Archive {
                    path: path(),
                    message: other.message(),
                },
            }
        })?;
    let entries: Vec<ArchiveEntryInfo> = reader.entries.into_iter().map(|e| e.info).collect();
    Ok(archived_disc(&entries))
}

/// The track that stands for the CD, and its Redump line: the data track the DAT knows, else the only track, else
/// the one named « Track 1 ». An image without `.cue` is its own track. `custom`: the CD of a machine added by the user,
/// whose DAT may list any track (often the second one, design v8.4 §3).
pub(crate) fn main_track<'d, 's>(
    disc: &'d ArchivedDisc,
    set: Option<&'s RedumpSet>,
    custom: bool,
) -> (Option<&'d ArchivedFile>, Option<&'s RedumpEntry>) {
    let line = |file: &ArchivedFile| set?.by_crc(file.size, file.crc32?);
    let name = |file: &ArchivedFile| entry_file_name(file.entry.as_bytes()).unwrap_or_default();
    let cue = lower_ext(Path::new(&name(&disc.main))).is_some_and(|e| e == "cue");
    if !cue {
        return (Some(&disc.main), line(&disc.main));
    }
    // An audio track is often shared by several games.
    let known = disc.tracks.iter().find_map(|t| {
        (custom || !audio_track_name(Path::new(&name(t))))
            .then(|| line(t))
            .flatten()
            .map(|found| (t, found))
    });
    if let Some((track, found)) = known {
        return (Some(track), Some(found));
    }
    let track = match disc.tracks.as_slice() {
        [one] => Some(one),
        tracks => tracks.iter().find(|t| is_track_one(&name(t))),
    };
    (track, track.and_then(line))
}

fn is_track_one(name: &str) -> bool {
    let name = name.to_lowercase();
    name.match_indices("track ").any(|(at, word)| {
        let digits: String = name[at + word.len()..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse::<u32>() == Ok(1)
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewrittenCue {
    pub text: Vec<u8>,
    /// Indexes in the given files, each once, in the order of the `.cue`.
    pub cited: Vec<usize>,
}

/// Replaces the names of the `FILE` lines only. `files`: (raw entry, name on disk). A line names a file by its last
/// component: the path written in the `.cue` is never followed. Err: English, without any path.
pub fn rewrite_cue(cue: &[u8], files: &[(String, String)]) -> Result<RewrittenCue, String> {
    if cue.len() as u64 > MAX_CUE_SIZE {
        return Err("the .cue file is too large".to_owned());
    }
    let (bom, body) = match cue.strip_prefix(UTF8_BOM) {
        Some(body) => (UTF8_BOM, body),
        None => (&[][..], cue),
    };
    // As for a `.cue` outside an archive: UTF-8, else Latin-1.
    let utf8 = std::str::from_utf8(body).is_ok();
    let decode = |bytes: &[u8]| -> String {
        match std::str::from_utf8(bytes) {
            Ok(s) if utf8 => s.to_owned(),
            _ => bytes.iter().map(|&b| char::from(b)).collect(),
        }
    };
    let mut cited: Vec<usize> = Vec::new();
    let mut file_lines = 0;
    // (bytes of the line with its end, new text of the line when it changes)
    let mut lines: Vec<(&[u8], Option<String>)> = Vec::new();
    for raw in body.split_inclusive(|&b| b == b'\n' || b == b'\r') {
        let text = decode(raw);
        let line = text.trim_end_matches(['\r', '\n']);
        let Some(name) = file_line_name(line) else {
            if is_file_line(line) {
                return Err("the .cue file has an unreadable FILE line".to_owned());
            }
            lines.push((raw, None));
            continue;
        };
        // Each line searches all the files of the archive, with nothing to cancel it.
        file_lines += 1;
        if file_lines > MAX_CUE_FILE_LINES {
            return Err(format!(
                "the .cue file has more than {MAX_CUE_FILE_LINES} FILE lines"
            ));
        }
        let index = cited_file(name, files)?;
        if !cited.contains(&index) {
            if cited.len() == MAX_CUE_REFERENCES {
                return Err(format!(
                    "the .cue file references more than {MAX_CUE_REFERENCES} tracks"
                ));
            }
            cited.push(index);
        }
        let disk = files[index].1.as_str();
        if disk == name {
            lines.push((raw, None));
            continue;
        }
        if disk.contains('"') || disk.chars().any(char::is_control) {
            return Err("track name cannot be written into the .cue file".to_owned());
        }
        // `name` is a slice of `line`, itself the start of `text`.
        let at = name.as_ptr() as usize - line.as_ptr() as usize;
        let quote = if text[..at].ends_with('"') { "" } else { "\"" };
        let new = format!(
            "{}{quote}{disk}{quote}{}",
            &text[..at],
            &text[at + name.len()..]
        );
        lines.push((raw, Some(new)));
    }
    if cited.is_empty() {
        return Err("the .cue file references no track".to_owned());
    }
    let latin1 = !utf8
        && lines
            .iter()
            .filter_map(|(_, new)| new.as_ref())
            .all(|new| new.chars().all(|c| u8::try_from(c).is_ok()));
    let to_utf8 = !utf8 && !latin1;
    let mut out = bom.to_vec();
    for (raw, new) in lines {
        match new {
            Some(new) if latin1 => out.extend(new.chars().filter_map(|c| u8::try_from(c).ok())),
            Some(new) => out.extend_from_slice(new.as_bytes()),
            None if to_utf8 => out.extend_from_slice(decode(raw).as_bytes()),
            None => out.extend_from_slice(raw),
        }
    }
    Ok(RewrittenCue { text: out, cited })
}

/// A line starting with the `FILE` keyword, readable or not.
fn is_file_line(line: &str) -> bool {
    let mut words = line.split_whitespace();
    words.next().is_some_and(|w| w.eq_ignore_ascii_case("FILE")) && words.next().is_some()
}

/// Stands for a run of non-ASCII characters in [`folded`].
const UNKNOWN: char = '\u{FFFD}';

/// `name` in lower case, every run of non-ASCII characters as one [`UNKNOWN`]. A `.zip` without the UTF-8 flag keeps
/// DOS bytes (cp437, cp850), listed as U+FFFD, and macOS writes an accented letter as the letter and a combining mark.
fn folded(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        // The letter before a combining mark is part of the accented letter.
        if matches!(c, '\u{300}'..='\u{36F}') && out.ends_with(|p: char| p.is_ascii_alphabetic()) {
            out.pop();
        }
        if !out.ends_with(UNKNOWN) {
            out.push(UNKNOWN);
        }
    }
    out
}

/// (combining mark, letters it goes on, the composed letters in the same order): the accented Latin letters. A name
/// decomposed beyond these is refused rather than guessed.
const ACCENTS: &[(char, &str, &str)] = &[
    ('\u{300}', "AEIOUaeiou", "ÀÈÌÒÙàèìòù"),
    (
        '\u{301}',
        "ACEINORSUYZaceinorsuyz",
        "ÁĆÉÍŃÓŔŚÚÝŹáćéíńóŕśúýź",
    ),
    ('\u{302}', "AEIOUaeiou", "ÂÊÎÔÛâêîôû"),
    ('\u{303}', "ANOano", "ÃÑÕãñõ"),
    ('\u{304}', "AEIOUaeiou", "ĀĒĪŌŪāēīōū"),
    ('\u{306}', "AGag", "ĂĞăğ"),
    ('\u{307}', "EIZez", "ĖİŻėż"),
    ('\u{308}', "AEIOUYaeiouy", "ÄËÏÖÜŸäëïöüÿ"),
    ('\u{30A}', "AUau", "ÅŮåů"),
    ('\u{30B}', "OUou", "ŐŰőű"),
    ('\u{30C}', "CDENRSTZcdenrstz", "ČĎĚŇŘŠŤŽčďěňřšťž"),
    ('\u{327}', "CSTcst", "ÇŞŢçşţ"),
    ('\u{328}', "AEae", "ĄĘąę"),
];

/// `name` with each letter of [`ACCENTS`] followed by its mark as one character, in lower case.
fn composed(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        let joined = ACCENTS
            .iter()
            .find(|a| a.0 == c)
            .and_then(|(_, plain, accented)| {
                let letter = out.chars().next_back()?;
                accented
                    .chars()
                    .nth(plain.chars().position(|p| p == letter)?)
            });
        match joined {
            Some(joined) => {
                out.pop();
                out.push(joined);
            }
            None => out.push(c),
        }
    }
    out.to_lowercase()
}

/// The file a `FILE` line names: same name, else same name whatever the case, else the only one that is it once
/// composed, or that lost bytes to U+FFFD and may be it when non-ASCII characters are taken as unknown.
fn cited_file(name: &str, files: &[(String, String)]) -> Result<usize, String> {
    fn base(path: &str) -> &str {
        path.rsplit(['/', '\\']).next().unwrap_or(path)
    }
    let wanted = base(name);
    let lower = wanted.to_lowercase();
    files
        .iter()
        .position(|(entry, _)| base(entry) == wanted)
        .or_else(|| {
            files
                .iter()
                .position(|(entry, _)| base(entry).to_lowercase() == lower)
        })
        .or_else(|| {
            let (lost, whole) = (folded(wanted), composed(wanted));
            let mut alike = files
                .iter()
                .enumerate()
                .filter(|(_, (entry, _))| {
                    let entry = base(entry);
                    // Two names read whole and different are two files.
                    composed(entry) == whole || (entry.contains(UNKNOWN) && folded(entry) == lost)
                })
                .map(|(index, _)| index);
            // Never a choice between two files.
            alike.next().filter(|_| alike.next().is_none())
        })
        .ok_or_else(|| {
            let shown: String = wanted
                .chars()
                .map(|c| if c.is_control() { '_' } else { c })
                .collect();
            format!("the .cue file references \"{shown}\", missing from the archive")
        })
}

// ---- the tidy: the console of a CD that neither its folder nor its first track names ----

/// Audio tracks of a `.cue`, in no DAT.
const AUDIO: &[&str] = &["wav", "mp3", "ogg", "flac", "ape", "raw"];
/// Images that emu-rust does not check: maybe another disc (`.chd` and `.pbp` too).
const UNCHECKED: &[&str] = &["img", "mdf", "nrg", "cdi", "ecm"];

/// `(system id, game)` of the DAT lines of one track, and whether it is the first track of that game.
type Lines = BTreeMap<(String, String), bool>;

/// What the DATs of the official systems say, each question asked once per plan: many discs share a silent track, and
/// no index covers the names.
pub(crate) struct Dats<'c> {
    cat: &'c Catalog,
    conn: &'c Connection,
    lines: RefCell<HashMap<(u32, u64), Rc<Lines>>>,
    names: RefCell<HashMap<String, HashSet<String>>>,
}

impl<'c> Dats<'c> {
    pub(crate) fn new(cat: &'c Catalog, conn: &'c Connection) -> Self {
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
        let files = entries
            .iter()
            .filter(|e| e.info.is_file && !is_mac_junk(&e.info.name));
        for entry in files {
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
                if size == 0
                    || !(is_archive_ext(&ext) || !cat.official_for_extension(&ext).is_empty())
                {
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
pub(crate) fn may_be_disc(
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
pub(crate) fn classify(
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
