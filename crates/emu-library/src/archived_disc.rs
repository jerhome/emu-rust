//! The CD of a console held by a `.zip` or `.7z` (ADR 0027 « 8.1.1 », design v8.1 §9.3.2): which files of the
//! archive make it, and the `.cue` rewritten for the names they have once extracted. The scan and the launch share
//! these rules. Every input is untrusted.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::LibraryError;
use crate::archive::{
    ArchiveEntryInfo, ArchiveReader, Fault, MAX_DISC_ARCHIVE_BYTES, MAX_DISC_BYTES,
    entry_file_name, format_of, is_cancelled,
};
use crate::db::{RedumpEntry, RedumpSet};
use crate::disc::{MAX_CUE_REFERENCES, MAX_CUE_SIZE, file_line_name};
use crate::scan::{EXECUTABLE_EXTENSIONS, audio_track_name, lower_ext};

/// Files that may go with a `.cue`.
const TRACKS: &[&str] = &[
    "bin", "iso", "img", "wav", "mp3", "ogg", "flac", "ape", "raw",
];
/// A CD by themselves, without a `.cue`.
const IMAGES: &[&str] = &["iso", "chd", "pbp"];
const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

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
    /// Two files that would have the same name once extracted (case ignored).
    SameName,
    /// Larger than [`MAX_DISC_BYTES`] once extracted.
    TooLarge,
}

impl ArchivedDiscRefusal {
    /// French, without any path.
    pub fn message(self) -> &'static str {
        match self {
            Self::SeveralDiscs => {
                "Plusieurs CD dans l'archive : décompressez-la, ou convertissez chaque CD en CHD."
            }
            Self::TrackWithoutCue => {
                "Piste de CD sans fichier .cue dans l'archive : ajoutez le .cue, ou décompressez-la."
            }
            Self::SameName => {
                "Deux fichiers du CD auraient le même nom une fois extraits : décompressez l'archive et \
                 renommez-les."
            }
            Self::TooLarge => "CD trop gros : 2 Gio au plus une fois extrait.",
        }
    }
}

/// `None`: no console CD here (cartridge, floppies, DOS game). Header only; nothing is decoded.
pub fn archived_disc(
    entries: &[ArchiveEntryInfo],
) -> Option<Result<ArchivedDisc, ArchivedDiscRefusal>> {
    // (entry, file name in lower case, extension)
    let files: Vec<(&ArchiveEntryInfo, String, String)> = entries
        .iter()
        .filter(|e| e.is_file && e.size > 0)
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
        [cue] if of(&["chd", "pbp"]).is_empty() => (*cue, of(TRACKS)),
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
        message: "format inconnu".to_owned(),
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
/// the one named « Track 1 ». An image without `.cue` is its own track.
pub(crate) fn main_track<'d, 's>(
    disc: &'d ArchivedDisc,
    set: Option<&'s RedumpSet>,
) -> (Option<&'d ArchivedFile>, Option<&'s RedumpEntry>) {
    let line = |file: &ArchivedFile| set?.by_crc(file.size, file.crc32?);
    let name = |file: &ArchivedFile| entry_file_name(file.entry.as_bytes()).unwrap_or_default();
    let cue = lower_ext(Path::new(&name(&disc.main))).is_some_and(|e| e == "cue");
    if !cue {
        return (Some(&disc.main), line(&disc.main));
    }
    // An audio track is often shared by several games.
    let known = disc.tracks.iter().find_map(|t| {
        (!audio_track_name(Path::new(&name(t))))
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
/// component: the path written in the `.cue` is never followed. Err: French, without any path.
pub fn rewrite_cue(cue: &[u8], files: &[(String, String)]) -> Result<RewrittenCue, String> {
    if cue.len() as u64 > MAX_CUE_SIZE {
        return Err("le fichier .cue est trop gros".to_owned());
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
    // (bytes of the line with its end, new text of the line when it changes)
    let mut lines: Vec<(&[u8], Option<String>)> = Vec::new();
    for raw in body.split_inclusive(|&b| b == b'\n' || b == b'\r') {
        let text = decode(raw);
        let line = text.trim_end_matches(['\r', '\n']);
        let Some(name) = file_line_name(line) else {
            if is_file_line(line) {
                return Err("le fichier .cue a une ligne FILE illisible".to_owned());
            }
            lines.push((raw, None));
            continue;
        };
        let index = cited_file(name, files)?;
        if !cited.contains(&index) {
            if cited.len() == MAX_CUE_REFERENCES {
                return Err(format!(
                    "le fichier .cue cite plus de {MAX_CUE_REFERENCES} pistes"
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
            return Err("nom de piste impossible à écrire dans le fichier .cue".to_owned());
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
        return Err("le fichier .cue ne cite aucune piste".to_owned());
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

/// The file a `FILE` line names: same name, else same name whatever the case.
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
        .ok_or_else(|| {
            let shown: String = wanted
                .chars()
                .map(|c| if c.is_control() { '_' } else { c })
                .collect();
            format!("le fichier .cue cite « {shown} », absent de l'archive")
        })
}
