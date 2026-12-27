//! Folder scan (ADR 0014 §1): walk, hash (zip entries included), identify, store.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

pub(crate) use crate::archive::is_cancelled;
use crate::archive::{
    ArchiveReader, CancelRead, Fault, Format, Listed, MAX_ARCHIVE_FILE_BYTES,
    MAX_DISC_ARCHIVE_BYTES, format_of, is_archive_ext, open_regular,
};
use crate::archived_disc::{
    ArchivedDisc, ArchivedDiscRefusal, archived_disc, is_mac_junk, main_track,
};
use crate::catalog::{Catalog, catalog};
use crate::custom::{ARCADE_ID, DISK_IMAGE_EXTENSIONS};
use crate::db::{
    DiscIndex, Identified, NameIndex, RedumpSet, SEGA_32X, dat_match, db_error, extension_of,
    identification_text, identify, identify_dos, load_media, sha1_from, to_i64,
};
use crate::disc::{
    BIN_PROBE_LEN, DataTrack, bin_kind, data_track, disc_header, first_track, serial_keys,
};
use crate::dos::DosFile;
use crate::media::{MAX_MEDIA_IMAGES, parse_m3u, strip_group_member_name, strip_media_marker};
#[cfg(test)]
use crate::systems::attribute;
use crate::systems::{Attribution, attribute_in};
use crate::{
    BinKind, DISC_EXTENSIONS, DiscFormat, DiscRegion, Hashes, Identification, LibraryError,
    MAX_HASH_SIZE, RomHashes, SystemInfo, SystemKind, cue_references, disc_info, disc_needs_32x,
    group_media, hash_reader, name_needs_32x, region_from_name,
};

mod arcade;

/// Folders are walked without following directory symlinks. A path component equal to a system `id`
/// (`roms/gb/…`) decides between systems sharing an extension.
#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub roots: Vec<PathBuf>,
    pub max_depth: usize,
    /// Files (or zip entries) above this size are recorded but not hashed. Data tracks of a disc are checked
    /// against a Redump DAT (size + CRC32) up to this size too, except 3DO tracks: the default bound is raised to
    /// 800 MiB for them (design v7.0 §3.4); PlayStation tracks never are (serial, then name).
    pub max_file_size: u64,
    /// Held while an entry of a `.7z` is decoded, one archive at a time: shared with whatever else decodes them, so
    /// that the memory of a decoder is taken once in the whole application (ADR 0027).
    pub decode_gate: Option<Arc<Mutex<()>>>,
    /// Folder of the arcade lists, `<core>.xml` (8.5); read only if the arcade machine exists.
    pub arcade_lists: Option<PathBuf>,
    /// `system/`, where FinalBurn Neo also finds BIOS archives.
    pub system_dir: Option<PathBuf>,
}

/// The same gate is the same mutex.
impl PartialEq for ScanOptions {
    fn eq(&self, other: &Self) -> bool {
        self.roots == other.roots
            && self.max_depth == other.max_depth
            && self.max_file_size == other.max_file_size
            && self.arcade_lists == other.arcade_lists
            && self.system_dir == other.system_dir
            && match (&self.decode_gate, &other.decode_gate) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

impl Eq for ScanOptions {}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            max_depth: 8,
            max_file_size: crate::MAX_HASH_SIZE,
            decode_gate: None,
            arcade_lists: None,
            system_dir: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanProgress {
    pub files_seen: u64,
    pub hashed: u64,
    pub identified: u64,
    pub current: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub added: u64,
    pub updated: u64,
    /// Unchanged path, size and mtime: not hashed again.
    pub unchanged: u64,
    pub removed: u64,
    /// Empty files (0 byte) and archives holding only empty entries: not listed, nothing to launch.
    pub ignored_empty: u64,
    /// Files of a shared extension (`.ipf`, `.m3u`…) that no rule attributes to a system (design v3.0 §3.5.2):
    /// not listed as games, reported with the advice to move them under `roms/<id>/`. Their paths are in
    /// `unclassified_paths`.
    pub unclassified: u64,
    /// At most `MAX_UNCLASSIFIED_PATHS` of them, in scan order.
    pub unclassified_paths: Vec<PathBuf>,
    /// In the folder of a machine with CDs added by the user: images in a format emu-rust does not read (`.ccd`,
    /// `.toc`, `.nrg`, `.mds`), unless the same CD is beside in one that it reads. At most `MAX_UNCLASSIFIED_PATHS`.
    pub unsupported_discs: Vec<PathBuf>,
    /// Roots that did not exist: their games are kept (unmounted drive), not removed.
    pub missing_roots: Vec<PathBuf>,
    /// Unreadable files and archives (path + English message), the scan goes on.
    pub errors: Vec<(PathBuf, String)>,
    /// Executables directly in a `folder_games` root (`roms/dos/`): not games (design v4.0 §3.4).
    pub ignored_loose_executables: u64,
    /// Files referenced by a `.cue` and hidden from every system (CD tracks).
    pub hidden_tracks: u64,
    /// Archives holding images of two different computers (`.dsk` and `.d64`): ignored (design v5.0 §3.4).
    pub ignored_mixed_archives: u64,
    /// 7.1 (ADR 0023 §4.5): files moved since the last scan whose row was kept (same `id`, favourite, history,
    /// covers) instead of being removed and added again. 8.0 (§4.5, design §2.1): also the rows merged into the
    /// row of the new path when both carried data (the old row is deleted after giving its data).
    pub moved: u64,
    /// 7.6: the previous scan was killed between two batches (its marker was left), so this one purged nothing:
    /// games whose file is missing stay listed until the next scan.
    pub cautious: bool,
    /// The legacy `.scanning` file of a 7.6 (8.0 no longer writes it, it only reads it) could not be removed after
    /// the scan. While it stays, every scan is cautious (nothing purged): the user should be told to check the
    /// folder of the database. Not about the `scan_pending` marks of the rows, which are always lifted.
    pub marker_failed: bool,
}

/// Bound of [`ScanReport::unclassified_paths`] (the count itself is not bounded).
pub const MAX_UNCLASSIFIED_PATHS: usize = 200;

/// Twice the hash limit: a stored entry right at the limit, plus headers, still fits (same rule as emu-runtime).
pub(crate) const MAX_ARCHIVE_SIZE: u64 = 2 * MAX_HASH_SIZE;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
/// Files hashed before their results are written. Hashing happens outside any transaction; the write transaction
/// only stores the results, so the UI connection is never blocked for the duration of a hash.
const BATCH: usize = 128;
/// Results are also written at least this often, so a cancellation keeps the work of a slow drive.
const BATCH_TIME: Duration = Duration::from_secs(2);

/// Largest plausible Mega Drive / 32X ROM; a bigger `.bin` without a Sega header is not a cartridge.
pub(crate) const MAX_CARTRIDGE_BIN: u64 = 8 * 1024 * 1024;

/// Result of the header probe of a `.bin`, kept for the duration of a scan.
#[derive(Clone, Copy)]
pub(crate) struct BinProbe {
    pub(crate) kind: BinKind,
    /// `SEGA` at 0x100 (cartridge header).
    pub(crate) sega_header: bool,
}

thread_local! {
    /// Probes of the running scan (the scan is single-threaded); cleared by [`run`].
    static PROBES: std::cell::RefCell<HashMap<PathBuf, Option<BinProbe>>> = Default::default();
    /// Number of files actually read by [`probe_cached`] (test instrumentation of the cache).
    static PROBE_READS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn has_sega_header(head: &[u8]) -> bool {
    head.get(0x100..0x104) == Some(b"SEGA".as_slice())
}

/// Empties the probe cache: a run (scan, tidy plan) never trusts the probes of an earlier one.
pub(crate) fn clear_probes() {
    PROBES.with(|p| p.borrow_mut().clear());
}

/// [`probe_bin`] at most once per file and scan (up to four callers per `.bin`); `None` if unreadable.
pub(crate) fn probe_cached(path: &Path) -> Option<BinProbe> {
    if let Some(hit) = PROBES.with(|p| p.borrow().get(path).copied()) {
        return hit;
    }
    PROBE_READS.with(|c| c.set(c.get() + 1));
    let probe = crate::disc::probe_bin_head(path).ok().map(|head| BinProbe {
        kind: bin_kind(&head),
        sega_header: has_sega_header(&head),
    });
    PROBES.with(|p| p.borrow_mut().insert(path.to_path_buf(), probe));
    probe
}

/// `Name (Track 02).bin`: an audio / secondary track of a multi-file disc (track 1 holds the data).
pub(crate) fn audio_track_name(path: &Path) -> bool {
    let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()) else {
        return false;
    };
    let Some(at) = stem.rfind("(track ") else {
        return false;
    };
    let rest = &stem[at + 7..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    rest[digits.len()..].starts_with(')') && digits.parse::<u32>().is_ok_and(|n| n >= 2)
}

#[derive(Default)]
pub(crate) struct Found {
    pub(crate) path: PathBuf,
    /// UTF-8 form of `path` (stored in the base).
    pub(crate) key: String,
    /// Path components (root folder name included) checked against system ids.
    pub(crate) folders: Vec<String>,
    pub(crate) file_size: u64,
    pub(crate) mtime: i64,
    /// Ordered disk images of a multi-disk game (a `(Disk N of M)` group or a `.m3u`); empty otherwise.
    pub(crate) media: Vec<String>,
    /// An unpacked game folder (`path` is the folder; `file_size` / `mtime` summarise its root).
    pub(crate) is_dir: bool,
}

/// Stored hashes of a content, compared by the cover invalidation and the moved-file check.
#[derive(Clone, Copy)]
struct ContentId {
    /// Size of the hashed content (the entry of an archive).
    size: i64,
    crc32: Option<i64>,
    /// `None` for a content known by its archive header only.
    sha1: Option<[u8; 20]>,
}

impl ContentId {
    /// Two SHA1 decide alone; when one is missing, CRC32 + size. `None`: neither side has any hash.
    fn same(&self, other: &ContentId) -> Option<bool> {
        match (self.sha1, other.sha1, self.crc32, other.crc32) {
            (Some(a), Some(b), _, _) => Some(a == b),
            (None, None, None, None) => None,
            (_, _, Some(a), Some(b)) => Some(a == b && self.size == other.size),
            _ => Some(false),
        }
    }
}

struct Existing {
    id: i64,
    file_size: i64,
    mtime: i64,
    content: ContentId,
    entry: Option<String>,
    system: String,
    pinned: bool,
    /// Stored identification name (`sha1`, `crc32_size`, `name`, `unknown`).
    identification: String,
    media: Vec<String>,
    is_dir: bool,
    title: String,
    /// Stored `game.region` (schema v6).
    region: Option<String>,
    /// Stored `game.needs_32x` (schema v7; `None`: never computed).
    needs_32x: Option<bool>,
}

/// How the system of an analysed file is decided once the DATs can be read (design v3.0 §3.5.2).
pub(crate) enum Rule {
    /// Identification among `candidates`, the first one when nothing matches. `pinned`: the folder rule chose.
    Identify {
        candidates: Vec<&'static SystemInfo>,
        pinned: bool,
    },
    /// Shared extension: a DAT hash match in exactly one candidate, else unclassified.
    ByDat(Vec<&'static SystemInfo>),
    /// `.m3u`: the system of its entries, else the folder rule of the playlist, else unclassified.
    Playlist {
        entries: Vec<EntryCheck>,
        folder: Option<&'static SystemInfo>,
    },
    /// Game of a `folder_games` system (DOS): identified from the lines of its file list, else by name.
    /// `files` is empty when only the name counts (disc images, big images).
    Dos {
        files: Vec<DosFile>,
        system: &'static SystemInfo,
        pinned: bool,
    },
    /// Image of a `disc` system (design v6.0 §3.4): `matched` by the Redump DAT during the analysis (track size +
    /// CRC32, header serial, name), else identified by name.
    Disc {
        system: &'static SystemInfo,
        pinned: bool,
        matched: Option<(String, Identification)>,
    },
}

/// One image listed by a `.m3u`, hashed only when the DATs may be needed to attribute it.
pub(crate) struct EntryCheck {
    pub(crate) attribution: Attribution,
    pub(crate) hashes: Option<RomHashes>,
}

pub(crate) struct Analysis {
    pub(crate) entry: Option<String>,
    pub(crate) size: u64,
    pub(crate) hashes: Option<RomHashes>,
    pub(crate) rule: Rule,
    pub(crate) stem: String,
    /// Region of a disc image or playlist (design v6.0 §2.2), stored only when the game lands in a `disc` system.
    region: Option<DiscRegion>,
    /// A zip of several disks of one computer: stored as `media = [the zip]` (see `zip_disk_order`).
    zip_disks: bool,
    /// Sega CD 32X boot program found in the data track (7.4; probe of a `megacd` image or playlist only). The
    /// Redump name tags are added when the row is stored.
    needs_32x: bool,
    /// `.bin` of an archive in which no cartridge header was seen (a `.7z` is not looked into by the tidy): maybe a
    /// disc track. Read by the tidy only.
    pub(crate) bare_bin: bool,
}

/// Whether the entries of a `.7z` may be decoded (a zip always is).
#[derive(Clone, Copy)]
pub(crate) enum Decode<'g> {
    /// The tidy: header only (ADR 0027, "Rangement"). The function tells from the listing whether the `.bin` files of
    /// an archive are, or may be, the tracks of a CD: it is then refused like any disc, even a zip, undecoded.
    Never(&'g dyn Fn(&[Listed]) -> bool),
    /// The scan, holding `ScanOptions::decode_gate`.
    Gated(Option<&'g Mutex<()>>),
}

pub(crate) enum Failure {
    Cancelled,
    /// Archive whose only recognised entries are empty: ignored, not an error.
    Empty,
    /// No system takes the file without a DAT match (folder-only extension outside its folder).
    Unclassified,
    /// Archive with images of two computers: ignored and counted, not an error.
    MixedArchive,
    /// The CD of an archive that cannot be taken.
    ArchivedDisc(ArchivedDiscRefusal),
    /// A CD in an archive whose console neither its folder nor the DATs give: unclassified for the scan, left to
    /// the content rules of the tidy.
    UnknownDisc,
    /// English message reported in `ScanReport::errors`.
    Message(String),
}

impl From<Fault> for Failure {
    fn from(fault: Fault) -> Self {
        Failure::Message(fault.message())
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure::Message(message)
    }
}

pub(crate) fn mtime_of(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Rebuilds the root from its components: stored paths (the game keys) then have one spelling per file whatever
/// the root's spelling (`/` on Windows, `.` components, trailing separator). Without it, a root typed
/// `C:\x\gb/roms` stores `C:\x\gb/roms\a.gb`, which a scan from `C:\x\gb` sees as another file.
pub(crate) fn normalize_root(root: &Path) -> PathBuf {
    root.components().collect()
}

pub(crate) fn lower_ext(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_ascii_lowercase())
}

pub(crate) fn is_candidate(cat: &Catalog, path: &Path) -> bool {
    lower_ext(path).is_some_and(|e| is_archive_ext(&e) || !cat.for_extension(&e).is_empty())
}

/// Extensions of the programs that make a folder a DOS game.
/// Computers whose extensions overlap enough (`.dsk`/`.d64`, `.tap`, `.prg`) for a zip holding both to be refused.
const AMBIGUOUS_COMPUTERS: &[&str] = &["cpc", "c64"];

/// The CPC / C64 system `attribute` gives to a file with this extension, when it is a single one.
fn ambiguous_computer(
    cat: &'static Catalog,
    ext: &str,
    folders: &[String],
) -> Option<&'static str> {
    let system = match attribute_in(cat, ext, folders) {
        Attribution::Folder(s) => s,
        Attribution::Candidates(c) if c.len() == 1 => c[0],
        _ => return None,
    };
    AMBIGUOUS_COMPUTERS
        .contains(&system.id.as_str())
        .then_some(system.id.as_str())
}

pub(crate) const EXECUTABLE_EXTENSIONS: &[&str] = &["exe", "com", "bat"];
/// Disc-like images of `dos` never hashed (like `DISC_EXTENSIONS`): identified by name.
const NAME_ONLY_EXTENSIONS: &[&str] = &["ins", "vhd", "jrc"];
/// Files of a game folder (or a lone image) hashed for the DOS DAT: bounds of design v4.0 §3.4.
const MAX_DOS_FILES: usize = 64;
const MAX_DOS_FILE_SIZE: u64 = 16 * 1024 * 1024;

pub(crate) fn is_executable(path: &Path) -> bool {
    lower_ext(path).is_some_and(|e| EXECUTABLE_EXTENSIONS.contains(&e.as_str()))
}

pub(crate) fn is_m3u(ext: &str) -> bool {
    ext == "m3u" || ext == "m3u8"
}

/// Path components of `dir` below `base` (the parent of the scan root, so the root's own name is included).
pub(crate) fn folders_of(base: &Path, dir: &Path) -> Vec<String> {
    dir.strip_prefix(base)
        .map(|rel| {
            rel.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The `folder_games` system whose id is a component of `folders` (any position).
fn folder_games_system(cat: &'static Catalog, folders: &[String]) -> Option<&'static SystemInfo> {
    cat.systems()
        .iter()
        .find(|s| s.folder_games && folders.contains(&s.id))
}

/// `Some(system)` when `folders` (those of a directory) end strictly below a `folder_games` folder: the
/// directory is then a game when it holds an executable.
fn game_folder_system(cat: &'static Catalog, folders: &[String]) -> Option<&'static SystemInfo> {
    let (_, parents) = folders.split_last()?;
    folder_games_system(cat, parents)
}

fn entries_have_executable(entries: &[fs::DirEntry]) -> bool {
    entries.iter().any(|e| {
        // Links are ignored (not followed), like the runtime snapshot.
        is_executable(&e.path()) && e.file_type().is_ok_and(|t| t.is_file())
    })
}

/// CD images that no core reads through emu-rust ([`ScanReport::unsupported_discs`]).
const UNSUPPORTED_DISCS: &[&str] = &["ccd", "toc", "nrg", "mds"];

fn is_unsupported_disc(path: &Path) -> bool {
    lower_ext(path).is_some_and(|e| UNSUPPORTED_DISCS.contains(&e.as_str()))
}

/// Names, without extension and in lower case, of the `.cue`, `.chd` and `.iso` of a folder.
fn readable_discs(entries: &[fs::DirEntry]) -> HashSet<String> {
    entries
        .iter()
        .map(fs::DirEntry::path)
        .filter(|p| lower_ext(p).is_some_and(|e| DISC_EXTENSIONS.contains(&e.as_str())))
        .map(|p| stem_of(&p).to_lowercase())
        .collect()
}

struct Walk<'a> {
    cat: &'static Catalog,
    report: &'a mut ScanReport,
    /// Prefixes whose stored games are kept even if not seen (missing root, unreadable folder).
    keep: &'a mut Vec<PathBuf>,
    seen: &'a mut HashSet<String>,
    found: &'a mut Vec<Found>,
}

impl Walk<'_> {
    // `self.cat`: the catalog snapshot of the scan.
    /// Records the folder `dir` as one game of `system` (its files are not walked). `entries` are its entries.
    fn game_folder(
        &mut self,
        dir: &Path,
        dir_folders: &[String],
        system: &'static SystemInfo,
        entries: &[fs::DirEntry],
    ) {
        let Some(key) = dir.to_str().map(str::to_owned) else {
            tracing::debug!("non UTF-8 path ignored: {}", dir.display());
            self.report
                .errors
                .push((dir.to_path_buf(), "non UTF-8 path ignored".to_owned()));
            return;
        };
        // The folder has no size of its own: the sum of the files of its root and the newest mtime stand for it,
        // which is enough to notice a replaced executable or data file (not a change deeper down).
        let mut file_size = 0u64;
        let mut mtime = fs::metadata(dir).map_or(0, |m| mtime_of(&m));
        for entry in entries {
            if entry.file_type().is_ok_and(|t| t.is_file())
                && let Ok(meta) = entry.metadata()
            {
                file_size = file_size.saturating_add(meta.len());
                mtime = mtime.max(mtime_of(&meta));
            }
        }
        if file_size == 0 {
            self.report.ignored_empty += 1;
            return;
        }
        if !self.seen.insert(key.clone()) {
            return;
        }
        debug_assert!(system.folder_games);
        self.found.push(Found {
            path: dir.to_path_buf(),
            key,
            // Like a file: the folders above it.
            folders: dir_folders[..dir_folders.len().saturating_sub(1)].to_vec(),
            file_size,
            mtime,
            media: Vec::new(),
            is_dir: true,
        });
    }

    fn root(
        &mut self,
        root: &Path,
        max_depth: usize,
        cancel: &AtomicBool,
    ) -> Result<(), LibraryError> {
        let cat = self.cat;
        let root = &normalize_root(root);
        // The root itself may be a symlink (a mounted drive): it is the only followed directory link.
        if !fs::metadata(root).is_ok_and(|m| m.is_dir()) {
            self.report.missing_roots.push(root.to_path_buf());
            self.keep.push(root.to_path_buf());
            return Ok(());
        }
        let base = root.parent().unwrap_or(root);
        let mut stack = vec![(root.to_path_buf(), 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            if is_cancelled(cancel) {
                return Err(LibraryError::Cancelled);
            }
            let entries = match fs::read_dir(&dir) {
                Ok(it) => it,
                Err(e) => {
                    self.report.errors.push((dir.clone(), e.to_string()));
                    self.keep.push(dir);
                    continue;
                }
            };
            let mut entries: Vec<_> = entries
                .filter_map(|e| match e {
                    Ok(e) => Some(e),
                    Err(err) => {
                        self.report.errors.push((dir.clone(), err.to_string()));
                        self.keep.push(dir.clone());
                        None
                    }
                })
                .collect();
            entries.sort_by_key(|e| e.file_name());
            let dir_folders = folders_of(base, &dir);
            if let Some(system) = game_folder_system(cat, &dir_folders)
                && entries_have_executable(&entries)
            {
                self.game_folder(&dir, &dir_folders, system, &entries);
                continue;
            }
            let games_root = dir_folders.last().is_some_and(|last| {
                cat.systems()
                    .iter()
                    .any(|s| s.folder_games && s.id == *last)
            });
            // Of the CDs in a format that is read (any case), in the folder of a machine with CDs only.
            let readable: Option<HashSet<String>> =
                cd_machine(cat, &dir_folders).map(|_| readable_discs(&entries));
            let mut subdirs = Vec::new();
            for entry in entries {
                let path = entry.path();
                let Ok(kind) = entry.file_type() else {
                    self.keep.push(path);
                    continue;
                };
                let meta = if kind.is_dir() {
                    if depth < max_depth {
                        subdirs.push(path);
                    }
                    continue;
                } else if let Some(readable) = &readable
                    && is_unsupported_disc(&path)
                {
                    let list = &mut self.report.unsupported_discs;
                    if list.len() < MAX_UNCLASSIFIED_PATHS
                        && !readable.contains(&stem_of(&path).to_lowercase())
                        && fs::metadata(&path).is_ok_and(|m| m.is_file())
                        && !list.contains(&path)
                    {
                        list.push(path);
                    }
                    continue;
                } else if !is_candidate(cat, &path) {
                    continue;
                } else if kind.is_symlink() {
                    // File links are followed; directory links never are (loops, escaping the root).
                    match fs::metadata(&path) {
                        Ok(m) if m.is_file() => m,
                        _ => continue,
                    }
                } else if kind.is_file() {
                    match entry.metadata() {
                        Ok(m) => m,
                        Err(e) => {
                            self.report.errors.push((path.clone(), e.to_string()));
                            self.keep.push(path);
                            continue;
                        }
                    }
                } else {
                    continue;
                };
                // Executables are games only as the root of a game folder: loose ones in the root of a
                // `folder_games` folder are counted, anywhere else they are not ours, except in the folder of an added
                // computer that takes them.
                if is_executable(&path)
                    && !lower_ext(&path).is_some_and(|e| of_added_computer(cat, &e, &dir_folders))
                {
                    if games_root {
                        self.report.ignored_loose_executables += 1;
                    }
                    continue;
                }
                let Some(key) = path.to_str().map(str::to_owned) else {
                    tracing::debug!("non UTF-8 path ignored: {}", path.display());
                    self.report
                        .errors
                        .push((path, "non UTF-8 path ignored".to_owned()));
                    continue;
                };
                if meta.len() == 0 {
                    self.report.ignored_empty += 1;
                    continue;
                }
                if !self.seen.insert(key.clone()) {
                    continue;
                }
                let folders = path
                    .parent()
                    .and_then(|p| p.strip_prefix(base).ok())
                    .map(|rel| {
                        rel.components()
                            .map(|c| c.as_os_str().to_string_lossy().into_owned())
                            .collect()
                    })
                    .unwrap_or_default();
                self.found.push(Found {
                    file_size: meta.len(),
                    mtime: mtime_of(&meta),
                    path,
                    key,
                    folders,
                    media: Vec::new(),
                    is_dir: false,
                });
            }
            // Reversed so the stack pops them in name order.
            stack.extend(subdirs.into_iter().rev().map(|d| (d, depth + 1)));
        }
        Ok(())
    }
}

fn hash_error_message(e: &LibraryError) -> String {
    match e {
        LibraryError::Io { source, .. } => source.to_string(),
        LibraryError::TooLarge { .. } => "size over the limit".to_owned(),
        other => other.to_string(),
    }
}

/// Largest `.m3u` read (a playlist is a few lines).
const MAX_M3U_SIZE: u64 = 64 * 1024;

/// Existing images listed by a `.m3u` (paths as the core reads them), in playlist order.
fn read_m3u(path: &Path) -> Result<Vec<String>, String> {
    let file = open_regular(path).map_err(|e| e.to_string())?;
    let mut text = Vec::new();
    file.take(MAX_M3U_SIZE + 1)
        .read_to_end(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() as u64 > MAX_M3U_SIZE {
        return Err(".m3u playlist too large".to_owned());
    }
    let text = String::from_utf8(text).map_err(|_| ".m3u playlist is not UTF-8".to_owned())?;
    let dir = path.parent().unwrap_or(Path::new(""));
    let listed = parse_m3u(&text, dir)?;
    let images: Vec<String> = listed
        .iter()
        .filter(|p| lower_ext(p).is_none_or(|e| !is_m3u(&e)))
        .filter(|p| fs::metadata(p).is_ok_and(|m| m.is_file()))
        .filter_map(|p| p.to_str().map(str::to_owned))
        .collect();
    if images.is_empty() {
        return Err(".m3u playlist with no image present".to_owned());
    }
    Ok(images)
}

/// Key used to match a `.m3u` entry with a scanned file: NTFS and APFS ignore case, so `DISK1.ST` names `disk1.st`.
pub(crate) fn norm_key(key: &str) -> String {
    if cfg!(windows) {
        // `.m3u` entries joined to the folder may mix `/` and `\`: compare with one separator, case-insensitively.
        key.replace('/', "\\").to_lowercase()
    } else if cfg!(target_os = "macos") {
        key.to_lowercase()
    } else {
        key.to_owned()
    }
}

/// Multi-disk games (design v2.0 §3.4): the files of a valid `.m3u` are listed under the playlist, and the
/// disks of a `(Disk N of M)` group of a computer system under their first disk. The other files of these
/// games are removed from `found` (and `seen`, so a row stored by an earlier scan goes away).
fn resolve_media(
    cat: &'static Catalog,
    found: &mut Vec<Found>,
    seen: &mut HashSet<String>,
    report: &mut ScanReport,
) {
    let mut hidden: HashSet<String> = HashSet::new();
    let mut by_norm: HashMap<String, Vec<String>> = HashMap::new();
    for f in found.iter() {
        by_norm
            .entry(norm_key(&f.key))
            .or_default()
            .push(f.key.clone());
    }
    hide_disc_tracks(found, &by_norm, &mut hidden, report);
    for f in found.iter_mut() {
        if !lower_ext(&f.path).is_some_and(|e| is_m3u(&e)) {
            continue;
        }
        match read_m3u(&f.path) {
            Ok(images) => {
                for image in &images {
                    if let Some(keys) = by_norm.get(&norm_key(image)) {
                        hidden.extend(keys.iter().cloned());
                    }
                }
                f.media = images;
            }
            Err(message) => {
                tracing::debug!("cannot read playlist {}: {message}", f.path.display());
                report.errors.push((f.path.clone(), message));
                hidden.insert(f.key.clone());
            }
        }
    }
    let by_path: HashMap<PathBuf, usize> = found
        .iter()
        .enumerate()
        .filter(|(_, f)| !hidden.contains(&f.key))
        .filter(|(_, f)| lower_ext(&f.path).is_some_and(|e| !is_stray(cat, &e, &f.folders)))
        .filter(|(_, f)| {
            lower_ext(&f.path).is_some_and(|e| groups_disks(cat, &e, &f.folders))
                || is_console_disc(cat, f)
        })
        .filter(|(_, f)| lower_ext(&f.path).is_some_and(|e| !is_m3u(&e)))
        .map(|(i, f)| (f.path.clone(), i))
        .collect();
    let files: Vec<PathBuf> = found
        .iter()
        .filter(|f| by_path.contains_key(&f.path))
        .map(|f| f.path.clone())
        .collect();
    let (groups, _) = group_media(&files);
    for group in groups {
        let keys: Vec<String> = group
            .members
            .iter()
            .filter_map(|m| m.to_str().map(str::to_owned))
            .collect();
        let Some(&first) = group.members.first().and_then(|m| by_path.get(m)) else {
            continue;
        };
        hidden.extend(keys.iter().skip(1).cloned());
        found[first].media = keys;
    }
    for f in found.iter().filter(|f| hidden.contains(&f.key)) {
        seen.remove(&f.key);
    }
    found.retain(|f| !hidden.contains(&f.key));
}

/// Whether the disks `(Disk N)` of extension `ext` in `folders` are one game: the one rule for loose files and for
/// archives (design v8.6 §6). In the folder of an added machine, that machine decides for its extensions; everywhere
/// else, the official systems alone.
fn groups_disks(cat: &'static Catalog, ext: &str, folders: &[String]) -> bool {
    if let Attribution::Folder(s) = attribute_in(cat, ext, folders)
        && s.is_custom()
    {
        return s.kind == SystemKind::Computer;
    }
    let systems = cat.official_for_extension(ext);
    !systems.is_empty() && systems.iter().all(|s| s.kind == SystemKind::Computer)
}

/// The machine with CDs added by the user whose folder holds a file: the innermost folder named after a system decides.
fn cd_machine(cat: &'static Catalog, folders: &[String]) -> Option<&'static SystemInfo> {
    folders
        .iter()
        .rev()
        .find_map(|f| cat.system(f).filter(|s| !s.is_arcade()))
        .filter(|s| s.is_custom() && s.disc)
}

fn takes(system: &SystemInfo, ext: &str) -> bool {
    system.extensions.iter().any(|e| e == ext)
}

/// A new file in the folder of a [`cd_machine`] that does not take its extension (a track without its `.cue`): never
/// the game of another system, unless the folder of an official one around takes it (`amiga/cd32/Game.adf`). A
/// playlist goes with its entries.
fn is_stray(cat: &'static Catalog, ext: &str, folders: &[String]) -> bool {
    !is_m3u(ext)
        && cd_machine(cat, folders).is_some_and(|s| !takes(s, ext))
        && !in_official_folder(cat, ext, folders)
}

/// The folder of an official system gives it this file (a PlayStation / 3DO track included).
fn in_official_folder(cat: &'static Catalog, ext: &str, folders: &[String]) -> bool {
    let track = || track_folder(folders).filter(|_| ext == "bin");
    matches!(attribute_in(cat, ext, folders), Attribution::Folder(s) if !s.is_custom())
        || track()
            .and_then(|id| cat.system(id))
            .is_some_and(|s| !s.is_custom())
}

/// `mtime_unix` of the rows that an import of a DAT sends to a new analysis; their files did not change.
const REANALYSE: i64 = -1;

impl Existing {
    fn same_file(&self, found: &Found) -> bool {
        self.file_size == to_i64(found.file_size)
            && (self.mtime == found.mtime || self.mtime == REANALYSE)
    }
}

/// Adding a machine with CDs takes no game from another system (favourite, history, covers): while a file is the one
/// stored under another system and is no CD of the machine, the folder of the machine does not count for it.
fn keep_other_systems(
    cat: &'static Catalog,
    existing: &HashMap<String, Existing>,
    found: &mut [Found],
) {
    let mut kept: HashSet<&str> = HashSet::new();
    for f in found.iter().filter(|f| !f.is_dir) {
        let (Some(machine), Some((key, old))) =
            (cd_machine(cat, &f.folders), existing.get_key_value(&f.key))
        else {
            continue;
        };
        if old.system == machine.id || !old.same_file(f) {
            continue;
        }
        let taken = |name: &str| lower_ext(Path::new(name)).is_some_and(|e| takes(machine, &e));
        let playlist = lower_ext(&f.path).is_some_and(|e| is_m3u(&e));
        let is_cd = match &old.entry {
            Some(entry) => taken(entry),
            None if playlist => old.media.iter().any(|m| taken(m)),
            // An archive without a launched entry is a DOS game, never a CD.
            None => taken(&f.key),
        };
        if !is_cd {
            kept.insert(key);
            if !playlist {
                kept.extend(old.media.iter().map(String::as_str));
            }
        }
    }
    for f in found.iter_mut().filter(|f| kept.contains(f.key.as_str())) {
        leave_cd_machines(cat, &mut f.folders);
    }
}

fn leave_cd_machines(cat: &'static Catalog, folders: &mut Vec<String>) {
    while let Some(machine) = cd_machine(cat, folders) {
        folders.retain(|name| *name != machine.id);
    }
}

/// The system that takes the discs of `format` outside its folder: never a machine added by the user.
fn header_system(cat: &'static Catalog, format: DiscFormat) -> Option<&'static SystemInfo> {
    cat.system(format.system_id())
        .filter(|s| !(s.is_custom() && s.disc))
}

/// A disc image that the analysis will give to a `disc` system grouping its discs (a folder named after it, a
/// disc header outside any system folder, a `.pbp`, a PlayStation track without `.cue`): its `(Disc N)` files are
/// grouped like disks (design v6.0 §3.4). DOS discs, and the discs of a system with `group_discs = false` (3DO),
/// are left as they are.
pub(crate) fn is_console_disc(cat: &'static Catalog, found: &Found) -> bool {
    let Some(ext) = lower_ext(&found.path) else {
        return false;
    };
    if found.is_dir {
        return false;
    }
    let system = if ext == "bin" {
        probe_cached(&found.path)
            .map(|p| p.kind)
            .and_then(track_format)
            .and_then(|f| header_system(cat, f))
    } else if is_disc_image(&ext) {
        match attribute_in(cat, &ext, &found.folders) {
            Attribution::Folder(s) => Some(s),
            Attribution::Unclassified if ext != "chd" => disc_info(&found.path)
                .ok()
                .flatten()
                .and_then(|i| header_system(cat, i.format)),
            Attribution::Candidates(c) if c.len() == 1 => Some(c[0]),
            _ => None,
        }
    } else {
        None
    };
    system.is_some_and(|s| s.disc && s.group_discs)
}

/// PlayStation EBOOT (`.pbp`): a disc image of `psx`, never read nor hashed (design v7.0 §3.4).
const PBP: &str = "pbp";

/// Disc images handed to the core in place: `DISC_EXTENSIONS` and `.pbp`.
pub(crate) fn is_disc_image(ext: &str) -> bool {
    DISC_EXTENSIONS.contains(&ext) || ext == PBP
}

/// Format of a `.bin` that is a game by itself when no `.cue` names it (design v7.0 §3.4): a PlayStation or 3DO
/// track (a Sega CD track never is).
pub(crate) fn track_format(kind: BinKind) -> Option<DiscFormat> {
    match kind {
        BinKind::PsxTrack => Some(DiscFormat::Psx),
        BinKind::OperaTrack => Some(DiscFormat::Opera),
        _ => None,
    }
}

/// System folder (`psx/`, `3do/`) under which a `.bin` that is not one of its tracks is ignored, not taken for a
/// Mega Drive ROM.
fn track_folder(folders: &[String]) -> Option<&'static str> {
    [DiscFormat::Psx, DiscFormat::Opera]
        .map(DiscFormat::system_id)
        .into_iter()
        .find(|id| folders.iter().any(|f| f == id))
}

/// Format of the discs of a `disc` system (`megacd` ⇒ `SegaCd`…).
fn format_of_system(id: &str) -> Option<DiscFormat> {
    [DiscFormat::SegaCd, DiscFormat::Psx, DiscFormat::Opera]
        .into_iter()
        .find(|f| f.system_id() == id)
}

/// 3DO data tracks are CRC-checked up to this size when the default bound applies (Redump tracks reach ~770 MB).
const MAX_OPERA_TRACK: u64 = 800 * 1024 * 1024;

/// Largest data track whose CRC32 is computed for a Redump match (design v7.0 §3.4): `max` (512 MiB by default),
/// 800 MiB for a 3DO track unless a smaller bound was asked, never for a PlayStation disc (serial, then name).
fn crc_limit(system: &SystemInfo, max: u64) -> Option<u64> {
    match format_of_system(&system.id) {
        Some(DiscFormat::Psx) => None,
        Some(DiscFormat::Opera) if max >= MAX_HASH_SIZE => Some(max.max(MAX_OPERA_TRACK)),
        _ => Some(max),
    }
}

/// Tracks of a disc are not games (design v2.1 Mega CD §3.2): the files named by a `.cue` are hidden (any
/// extension of the catalog, `.cue` excepted), and a `.bin` left alone whose header is a Sega CD one is a track
/// without its `.cue`, not a Mega Drive cartridge.
fn hide_disc_tracks(
    found: &[Found],
    by_norm: &HashMap<String, Vec<String>>,
    hidden: &mut HashSet<String>,
    report: &mut ScanReport,
) {
    for f in found {
        if lower_ext(&f.path).as_deref() != Some("cue") {
            continue;
        }
        match cue_references(&f.path) {
            Ok(tracks) => {
                for track in &tracks {
                    if lower_ext(track).as_deref() == Some("cue") {
                        continue;
                    }
                    if let Some(keys) = track.to_str().and_then(|t| by_norm.get(&norm_key(t))) {
                        for key in keys {
                            if hidden.insert(key.clone()) {
                                report.hidden_tracks += 1;
                            }
                        }
                    }
                }
            }
            // The `.cue` stays listed: the core reads it itself and decides.
            Err(e) => {
                let message = hash_error_message(&e);
                tracing::debug!("cannot read cue sheet {}: {message}", f.path.display());
                report.errors.push((f.path.clone(), message));
            }
        }
    }
    for f in found {
        if lower_ext(&f.path).as_deref() != Some("bin") || hidden.contains(&f.key) {
            continue;
        }
        if probe_cached(&f.path).is_some_and(|p| p.kind == BinKind::SegaCdTrack) {
            report
                .errors
                .push((f.path.clone(), SEGA_TRACK_ALONE.to_owned()));
            hidden.insert(f.key.clone());
        }
    }
}

fn header_of(candidates: &[&SystemInfo]) -> Option<crate::HeaderRule> {
    candidates.iter().find_map(|s| s.header)
}

fn rule_of(attribution: Attribution) -> Result<Rule, Failure> {
    match attribution {
        Attribution::Folder(s) => Ok(Rule::Identify {
            candidates: vec![s],
            pinned: true,
        }),
        Attribution::Candidates(candidates) => Ok(Rule::Identify {
            candidates,
            pinned: false,
        }),
        Attribution::ByDat(candidates) => Ok(Rule::ByDat(candidates)),
        Attribution::Unclassified => Err(Failure::Unclassified),
    }
}

/// The attribution needs the DATs (a shared extension, or consoles sharing one).
pub(crate) fn needs_hashes(attribution: &Attribution) -> bool {
    match attribution {
        Attribution::ByDat(_) => true,
        Attribution::Candidates(c) => c.len() > 1,
        Attribution::Folder(_) | Attribution::Unclassified => false,
    }
}

fn is_playlist(found: &Found) -> bool {
    !found.media.is_empty() && lower_ext(&found.path).is_some_and(|e| is_m3u(&e))
}

/// Folders of a playlist entry: those of the playlist, plus the sub-folders between it and the entry.
fn entry_folders(found: &Found, entry: &Path) -> Vec<String> {
    let mut folders = found.folders.clone();
    if let (Some(dir), Some(parent)) = (found.path.parent(), entry.parent())
        && let Ok(rel) = parent.strip_prefix(dir)
    {
        folders.extend(
            rel.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned()),
        );
    }
    folders
}

/// Attribution of a playlist entry; a disc image outside any system folder is attributed by its disc header
/// (same probe as a lone disc, design v6.0 §3.4: the system of a `.m3u` is the one of its entries).
/// `stored`: the system of the row of an unchanged playlist, kept as in [`keep_other_systems`].
fn entry_attribution(
    cat: &'static Catalog,
    found: &Found,
    entry: &Path,
    stored: Option<&str>,
) -> Option<Attribution> {
    let ext = lower_ext(entry)?;
    let mut folders = entry_folders(found, entry);
    if is_stray(cat, &ext, &folders) {
        let machine = cd_machine(cat, &folders).map(|m| m.id.as_str());
        if stored.is_none() || stored == machine {
            return Some(Attribution::Unclassified);
        }
        leave_cd_machines(cat, &mut folders);
    }
    let attribution = attribute_in(cat, &ext, &folders);
    if matches!(attribution, Attribution::Unclassified)
        && ext != "chd"
        && DISC_EXTENSIONS.contains(&ext.as_str())
        && let Ok(Some(info)) = disc_info(entry)
        && let Some(s) = header_system(cat, info.format)
    {
        return Some(Attribution::Candidates(vec![s]));
    }
    Some(attribution)
}

/// The system accepting `.m3u` named by a folder of the playlist.
fn playlist_folder(cat: &'static Catalog, found: &Found) -> Option<&'static SystemInfo> {
    match attribute_in(cat, &lower_ext(&found.path)?, &found.folders) {
        Attribution::Folder(s) => Some(s),
        _ => None,
    }
}

/// An unchanged file is not hashed again unless the attribution rules now give another answer (the roots
/// changed, a v1 row whose migrated flag was approximate, a 2.0 `.ipf` outside any folder): the stored system
/// and flag must match the rules.
fn pin_agrees(cat: &'static Catalog, old: &Existing, found: &Found) -> bool {
    if found.is_dir != old.is_dir {
        return false;
    }
    if found.is_dir {
        return old.pinned
            && folder_games_system(cat, &found.folders).is_some_and(|s| s.id == old.system);
    }
    if is_playlist(found) {
        return playlist_agrees(cat, old, found);
    }
    let Some(ext) = extension_of(&found.path, old.entry.as_deref()) else {
        return true;
    };
    // A game moved under the folder of an official system that a definition masks (a switch with move stopped
    // before its end, ADR 0025 §10): its row keeps its system, it is not re-attributed from the folder.
    if cat
        .masked_official()
        .iter()
        .any(|o| found.folders.contains(&o.id))
        && cat.system(&old.system).is_some_and(|s| {
            accepts_row(
                s,
                &found.path.to_string_lossy(),
                old.entry.as_deref(),
                false,
            )
        })
    {
        return true;
    }
    if is_archive_ext(&ext) {
        // A DOS archive (no launched entry): only the folder rule can have changed.
        return cat.system(&old.system).is_some_and(|s| s.folder_games)
            && old.pinned
                == folder_games_system(cat, &found.folders).is_some_and(|s| s.id == old.system);
    }
    if ext == "bin" && (old.system == SEGA_32X || cat.system(&old.system).is_some_and(|s| s.disc)) {
        // Kept as 32X, PlayStation or 3DO by its header (unchanged content): only the folder flag can have changed.
        return old.pinned == found.folders.contains(&old.system);
    }
    if ext == "bin"
        && old.entry.is_none()
        && (track_folder(&found.folders).is_some()
            || probe_cached(&found.path).is_some_and(|p| {
                matches!(
                    p.kind,
                    BinKind::Sega32x | BinKind::PsxTrack | BinKind::OperaTrack
                )
            }))
    {
        // A 32X `.bin` stored as Mega Drive before the 6.0, a PlayStation / 3DO track (or a `.bin` under `psx/`,
        // `3do/`) stored as Mega Drive before the 7.0.
        return false;
    }
    let accepts = |c: &[&SystemInfo]| c.iter().any(|s| s.id == old.system);
    match attribute_in(cat, &ext, &found.folders) {
        Attribution::Folder(s) => old.pinned && old.system == s.id,
        Attribution::Candidates(c) => !old.pinned && accepts(&c),
        // Kept only while the DATs still attribute it (a DAT import re-identifies and sets `unknown` otherwise).
        Attribution::ByDat(c) => {
            !old.pinned
                && accepts(&c)
                && matches!(old.identification.as_str(), "sha1" | "crc32_size")
        }
        // A disc outside a folder, kept in a disc system by its header at the last scan, or a `.chd` by its Redump
        // name (a Redump import sends these rows to a new analysis).
        Attribution::Unclassified => {
            !old.pinned
                && (ext != "chd" || old.identification == "name")
                && DISC_EXTENSIONS.contains(&ext.as_str())
                && cat.system(&old.system).is_some_and(|s| s.disc)
        }
    }
}

/// An archive stored with itself as only media (see `zip_disk_order`) is unchanged while the file is.
fn zip_media_agrees(old: &Existing, found: &Found) -> bool {
    found.media.is_empty()
        && lower_ext(&found.path).is_some_and(|e| is_archive_ext(&e))
        && old.media.len() == 1
        && old.media[0] == found.key
}

/// Without hashing: entries needing the DATs always send the playlist to a new analysis.
fn playlist_agrees(cat: &'static Catalog, old: &Existing, found: &Found) -> bool {
    let mut systems: Vec<&str> = Vec::new();
    for entry in &found.media {
        let path = Path::new(entry);
        let Some(attribution) = entry_attribution(cat, found, path, Some(&old.system)) else {
            continue;
        };
        if needs_hashes(&attribution) {
            return false;
        }
        if let Attribution::Folder(s) = &attribution {
            systems.push(&s.id);
        } else if let Attribution::Candidates(c) = &attribution {
            systems.extend(c.first().map(|s| s.id.as_str()));
        }
    }
    systems.sort_unstable();
    systems.dedup();
    let folder = playlist_folder(cat, found);
    let system = match systems.as_slice() {
        [one] => *one,
        _ => match folder {
            Some(f) => f.id.as_str(),
            None => return false,
        },
    };
    old.system == system && old.pinned == folder.is_some_and(|f| f.id == system)
}

/// The `folder_games` system of the catalog (DOS): where `.dosz` and zips holding programs go.
fn dos_system(cat: &'static Catalog) -> Option<&'static SystemInfo> {
    cat.systems().iter().find(|s| s.folder_games)
}

/// Sega CD track found without the `.cue` naming it (also reported this way inside an archive).
pub(crate) const SEGA_TRACK_ALONE: &str = "CD track without a .cue file: ignored";
/// `Name (Track 02).bin` without its `.cue`: not a game by itself.
pub(crate) const AUDIO_TRACK_ALONE: &str = "audio track of a disc: ignored";

/// CD in the folder of a machine with cartridges added by the user (design v8.1 §9.3.1).
const ZIPPED_DISC: &str = "CDs cannot be read from an archive: extract it or convert the CD to CHD";

/// An archive without anything to launch.
const NO_GAME: &str = "no game recognized in the archive";

/// A CD archive past [`MAX_DISC_ARCHIVE_BYTES`].
const CD_ARCHIVE_TOO_BIG: &str =
    "archive too large: 2 GiB at most; extract it, or convert the CD to CHD";

fn analyze_archive(
    cat: &'static Catalog,
    found: &Found,
    format: Format,
    max: u64,
    cancel: &AtomicBool,
    discs: &DiscIndex,
    decode: Decode<'_>,
) -> Result<Analysis, Failure> {
    // Under a DOS folder, or a `.dosz`: a DOS game whatever the archive holds (design v4.0 §3.4).
    let folder_dos = folder_games_system(cat, &found.folders);
    let dosz = lower_ext(&found.path).as_deref() == Some("dosz");
    // The content of a DOS archive is never read: only its central directory, so no size limit for a zip.
    let dos_zip = format == Format::Zip && (folder_dos.is_some() || dosz);
    let usual_max = match format {
        _ if dos_zip => u64::MAX,
        Format::Zip => MAX_ARCHIVE_SIZE,
        Format::SevenZ => MAX_ARCHIVE_FILE_BYTES,
    };
    // Past the usual bound, only an archive of a CD is taken.
    let oversized = found.file_size > usual_max;
    let max_file = usual_max.max(MAX_DISC_ARCHIVE_BYTES);
    // Past this bound the archive is not listed: only its folder says that it holds a CD, and that a CHD would do.
    let cd_folder = cat
        .systems()
        .iter()
        .any(|s| s.disc && found.folders.contains(&s.id));
    let mut archive = ArchiveReader::open_bounded(&found.path, format, max_file, max_file, cancel)
        .map_err(|fault| match fault {
            Fault::FileTooLarge if cd_folder => Failure::from(CD_ARCHIVE_TOO_BIG.to_owned()),
            other => other.into(),
        })?;
    let useful = game_files(cat, &archive.entries, &found.folders);
    let computer = added_computer_files(cat, found, &archive.entries);
    let computer_disks = computer.first().is_some_and(is_disk_image);
    let mut saw_empty = false;
    let mut saw_content = false;
    let mut saw_program = false;
    let mut saw_disc = false;
    // Why the first game entry that cannot be decoded cannot (`.7z`; a zip says it when it is read).
    let mut denied = None;
    // A game file only an added machine takes, outside its folder, and why it cannot be decoded.
    let mut foreign: Option<Option<Fault>> = None;
    // Whether such a file comes before every other game file.
    let mut foreign_first = None;
    let mut dos_files = Vec::new();
    // CPC / C64 systems that `attribute` really gives a non-empty entry here (`.dsk` = cpc, `.d64` = c64).
    // Other computers (`.st` + `.prg`) and folder-only extensions outside their folder (`.voc`) never count.
    let mut computers: HashSet<&'static str> = HashSet::new();
    for listed in &archive.entries {
        let entry = &listed.info;
        if !entry.is_file {
            continue;
        }
        let Some(name) = listed.file_name.clone() else {
            continue;
        };
        if entry.size == 0 {
            saw_empty = true;
        } else {
            saw_content = true;
            dos_files.extend(entry.crc32.map(|crc32| DosFile {
                name: name.clone(),
                crc32,
                size: entry.size,
            }));
        }
        let Some(ext) = lower_ext(Path::new(&name)) else {
            continue;
        };
        saw_program |= EXECUTABLE_EXTENSIONS.contains(&ext.as_str());
        saw_disc |= is_disc_image(&ext) && !is_mac_junk(&entry.name);
        let fault = || entry.access.fault().filter(|_| archive.is_7z());
        let game = !takers(cat, &ext, &found.folders, &entry.name).is_empty();
        if denied.is_none()
            && entry.size > 0
            && (game || EXECUTABLE_EXTENSIONS.contains(&ext.as_str()))
        {
            denied = fault();
        }
        let foreign_file = !game && !cat.for_extension(&ext).is_empty();
        if entry.size > 0 && (game || foreign_file) {
            foreign_first.get_or_insert(foreign_file);
        }
        if entry.size > 0 && foreign_file {
            let known = foreign.take().flatten();
            foreign = Some(known.or_else(fault));
        }
        if entry.size > 0
            && let Some(id) = ambiguous_computer(cat, &ext, &found.folders)
        {
            computers.insert(id);
        }
    }
    if !computer.is_empty() {
        // Only what is launched has to be read, and the folder has already told the machine.
        denied = computer
            .iter()
            .filter(|_| archive.is_7z())
            .find_map(|f| archive.entries[f.0].info.access.fault());
        computers.clear();
    }
    let machine = cd_machine(cat, &found.folders).filter(|_| {
        !useful
            .iter()
            .any(|(_, _, _, ext)| in_official_folder(cat, ext, &found.folders))
    });
    let program = machine.is_none() && computer.is_empty() && (dosz || saw_program);
    let dos = folder_dos.or_else(|| program.then(|| dos_system(cat)).flatten());
    // No CD in an archive for a machine with cartridges (design v8.1 §9.3.1).
    let custom = machine.is_none()
        && cat
            .customs()
            .filter(|c| cat.system(&c.id).is_some_and(|s| !s.disc && !s.is_arcade()))
            .any(|c| found.folders.contains(&c.id));
    let console_cd = (dos.is_none() && !custom)
        .then(|| {
            let entries: Vec<_> = archive.entries.iter().map(|e| e.info.clone()).collect();
            archived_disc(&entries)
        })
        .flatten();
    if oversized && console_cd.is_none() {
        return Err(Fault::FileTooLarge.into());
    }
    // A disc is refused for what it is, below, whatever its compression.
    if let Some(fault) = denied.filter(|_| dos.is_some() || !saw_disc || computer_disks) {
        return Err(fault.into());
    }
    if let Some(system) = dos {
        if !saw_content {
            return Err(if saw_empty {
                Failure::Empty
            } else {
                NO_GAME.to_owned().into()
            });
        }
        return Ok(Analysis {
            entry: None,
            size: found.file_size,
            hashes: None,
            rule: Rule::Dos {
                files: dos_files,
                system,
                pinned: folder_dos.is_some(),
            },
            stem: stem_of(&found.path),
            region: None,
            zip_disks: false,
            needs_32x: false,
            bare_bin: false,
        });
    }
    // In the folder of a machine with CDs, an archive is a CD or nothing: never the game of another system.
    if machine.is_some() && console_cd.is_none() {
        return Err(if saw_empty && !saw_content {
            Failure::Empty
        } else {
            NO_GAME.to_owned().into()
        });
    }
    if computers.len() > 1 {
        return Err(Failure::MixedArchive);
    }
    if let Some(cd) = console_cd {
        let disc = cd.map_err(Failure::ArchivedDisc)?;
        let needed = |name: &str| {
            std::iter::once(&disc.main)
                .chain(&disc.tracks)
                .any(|f| f.entry == name)
        };
        let locked = archive
            .entries
            .iter()
            .filter(|e| e.info.is_file && needed(&e.info.name))
            .find_map(|e| e.info.access.fault());
        if let Some(fault) = locked {
            return Err(fault.into());
        }
        let Some((system, pinned)) = archived_disc_system(cat, found, &disc, discs) else {
            return Err(Failure::UnknownDisc);
        };
        return Ok(archived_disc_analysis(found, system, pinned, disc, discs));
    }
    // What is left with a disc image is in the folder of a machine with cartridges (the tidy still says where it could
    // go).
    if saw_disc && !computer_disks {
        return Err(match decode {
            Decode::Never(_) => Failure::UnknownDisc,
            Decode::Gated(_) => ZIPPED_DISC.to_owned().into(),
        });
    }
    // Tracks a Redump DAT lists, without their `.cue`.
    if !custom && bare_tracks_listed(cat, &useful, &archive.entries, discs) {
        return Err(Failure::ArchivedDisc(ArchivedDiscRefusal::TrackWithoutCue));
    }
    // The tidy: several `.bin` that may be the tracks of a CD.
    let maybe_disc = matches!(decode, Decode::Never(is_disc) if is_disc(&archive.entries));
    // The tidy moves files: it leaves alone an archive that starts with the file of an added machine, unless everything in
    // it is of that machine.
    if matches!(decode, Decode::Never(_)) && computer.is_empty() && foreign_first == Some(true) {
        return Err(Failure::Unclassified);
    }
    // The first disk in disk order is the entry (identified and hashed), not the first in the archive; without disks, the
    // first file, as emu-runtime picks the first accepted entry.
    let (chosen, zip_disks) = if !computer.is_empty() {
        (computer.first(), computer.len() > 1)
    } else if let Some(order) = zip_disk_order(cat, &useful, &found.folders) {
        (Some(&useful[order[0]]), true)
    } else {
        (useful.first(), false)
    };
    let Some((index, name, declared, _)) = chosen.cloned() else {
        return Err(if let Some(fault) = foreign {
            fault.map_or(Failure::Unclassified, Failure::from)
        } else if saw_empty {
            Failure::Empty
        } else {
            NO_GAME.to_owned().into()
        });
    };
    let Some(ext) = lower_ext(Path::new(&name)) else {
        return Err("unknown extension".to_owned().into());
    };
    let mut rule = rule_of(attribute_in(cat, &ext, &found.folders))?;
    let is_bin = ext == "bin";
    // The header of a `.7z` gives the CRC32; that of a zip is computed along with the SHA1.
    let from_header = archive
        .entries
        .get(index)
        // The tidy never reads a `.bin` further than its first bytes: it may be a track of hundreds of MiB.
        .filter(|_| archive.is_7z() || (is_bin && matches!(decode, Decode::Never(_))))
        .and_then(|e| e.info.crc32)
        .map(|crc32| RomHashes {
            full: Hashes {
                size: declared,
                crc32,
                sha1: None,
            },
            headerless: None,
        });
    let header = header_of(rule_systems(&rule));
    let to_hash =
        declared <= max && (from_header.is_none() || header.is_some_and(|h| h.may_apply(declared)));
    let mut hashes = from_header.filter(|_| declared <= max);
    let (may_decode, gate) = match decode {
        Decode::Gated(gate) => (true, gate),
        Decode::Never(_) => (!archive.is_7z(), None),
    };
    let mut bare_bin = is_bin;
    // `._x.bin` of macOS may be listed before `x.bin`: the track check reads the real file too.
    let junk = |i: usize| {
        let entry = archive.entries.get(i);
        entry.is_some_and(|e| is_mac_junk(&e.info.name))
    };
    let behind_junk = (is_bin && junk(index))
        .then(|| useful.iter().find(|u| u.3 == "bin" && !junk(u.0)))
        .flatten()
        .map(|u| u.0);
    if may_decode && let Some(real) = behind_junk {
        let kind = archive.read_entry(real, gate, |entry| {
            let mut head = Vec::new();
            entry.take(BIN_PROBE_LEN as u64).read_to_end(&mut head)?;
            Ok(bin_kind(&head))
        })?;
        if matches!(
            kind,
            BinKind::SegaCdTrack | BinKind::PsxTrack | BinKind::OperaTrack
        ) {
            return Err(Failure::ArchivedDisc(ArchivedDiscRefusal::TrackWithoutCue));
        }
    }
    if may_decode && (is_bin || to_hash) {
        let (kind, sega_header, read) = archive.read_entry(index, gate, |entry| {
            let mut head = Vec::new();
            let kind = if is_bin {
                // The first bytes of a `.bin` decide (design v6.0 §3.4), bounded read.
                (&mut *entry)
                    .take(BIN_PROBE_LEN as u64)
                    .read_to_end(&mut head)?;
                Some(bin_kind(&head))
            } else {
                None
            };
            let sega_header = has_sega_header(&head);
            let track = matches!(
                kind,
                Some(BinKind::SegaCdTrack | BinKind::PsxTrack | BinKind::OperaTrack)
            );
            if track || !to_hash {
                return Ok((kind, sega_header, None));
            }
            let whole = head.as_slice().chain(entry);
            let hashes = hash_reader(whole, declared, header, max).map_err(|e| match e {
                LibraryError::Io { source, .. } => source,
                other => io::Error::other(hash_error_message(&other)),
            })?;
            Ok((kind, sega_header, Some(hashes)))
        })?;
        match kind {
            // Same rule as a track outside an archive (2.1): never a Mega Drive ROM.
            Some(BinKind::SegaCdTrack | BinKind::PsxTrack | BinKind::OperaTrack) => {
                return Err(Failure::ArchivedDisc(ArchivedDiscRefusal::TrackWithoutCue));
            }
            Some(BinKind::Sega32x) => {
                if let Some(r) = rule_32x(cat, found) {
                    rule = r;
                }
            }
            Some(BinKind::MegaDrive | BinKind::Unknown) | None => {}
        }
        bare_bin = is_bin && !sega_header && kind != Some(BinKind::Sega32x);
        hashes = read.or(hashes);
    }
    if maybe_disc {
        return Err(Failure::UnknownDisc);
    }
    Ok(Analysis {
        entry: Some(name),
        size: declared,
        hashes,
        rule,
        stem: stem_of(&found.path),
        region: None,
        zip_disks,
        needs_32x: false,
        bare_bin,
    })
}

/// Console of the CD of an archive and whether its folder chose it (design v8.1 §9.3.2): the folder, else the one
/// disc system whose Redump DAT lists the CRC32 and size of the main track. A name is not enough.
fn archived_disc_system(
    cat: &'static Catalog,
    found: &Found,
    disc: &ArchivedDisc,
    discs: &DiscIndex,
) -> Option<(&'static SystemInfo, bool)> {
    let ext = lower_ext(Path::new(&disc.main.entry))?;
    if let Attribution::Folder(s) = attribute_in(cat, &ext, &found.folders)
        && s.disc
    {
        return Some((s, true));
    }
    if cd_machine(cat, &found.folders).is_some() {
        return None;
    }
    let mut listed = cat.systems().iter().filter(|s| {
        s.disc
            && !s.is_custom()
            && s.extensions.contains(&ext)
            && main_track(disc, discs.get(&s.id), false).1.is_some()
    });
    match (listed.next(), listed.next()) {
        (Some(s), None) => Some((s, false)),
        _ => None,
    }
}

/// Whether the game files of an archive are `.bin` only, one of them in the Redump DAT of a console.
fn bare_tracks_listed(
    cat: &'static Catalog,
    useful: &[GameFile],
    entries: &[Listed],
    discs: &DiscIndex,
) -> bool {
    let real = || {
        useful.iter().filter(|u| {
            let entry = entries.get(u.0);
            !entry.is_some_and(|e| is_mac_junk(&e.info.name))
        })
    };
    real().all(|(_, _, _, ext)| ext == "bin")
        && real().any(|&(index, _, size, _)| {
            let crc = entries.get(index).and_then(|e| e.info.crc32);
            crc.is_some_and(|crc| {
                cat.systems()
                    .iter()
                    .filter(|s| s.disc && !s.is_custom())
                    .any(|s| {
                        discs
                            .get(&s.id)
                            .is_some_and(|set| set.by_crc(size, crc).is_some())
                    })
            })
        })
}

/// Row of the CD held by an archive (design v8.1 §9.3.2): identified from its main track as the header of the
/// archive describes it, nothing decoded. The 32X mark comes from names only.
fn archived_disc_analysis(
    found: &Found,
    system: &'static SystemInfo,
    pinned: bool,
    disc: ArchivedDisc,
    discs: &DiscIndex,
) -> Analysis {
    let stem = stem_of(&found.path);
    let set = discs.get(&system.id);
    let (track, line) = main_track(&disc, set, system.is_custom());
    let hashes = track.and_then(|t| {
        Some(RomHashes {
            full: Hashes {
                size: t.size,
                crc32: t.crc32?,
                sha1: None,
            },
            headerless: None,
        })
    });
    let size = track.map_or(disc.main.size, |t| t.size);
    let region = line
        .or_else(|| set?.by_name(&stem))
        .and_then(|e| e.region)
        .or_else(|| region_from_name(&stem));
    let matched = line.map(|e| (e.game.clone(), Identification::Crc32Size));
    Analysis {
        entry: Some(disc.main.entry),
        size,
        hashes,
        rule: Rule::Disc {
            system,
            pinned,
            matched,
        },
        stem,
        region,
        zip_disks: false,
        needs_32x: false,
        bare_bin: false,
    }
}

/// Disk extensions of the computers that load several floppies (a zip of them is one multi-disk game).
const DISK_EXTENSIONS: &[&str] = &[
    "dsk", "d64", "d71", "d81", "g64", "nib", "adf", "adz", "dms", "fdi", "ipf", "st", "msa",
    "dim", "stx",
];

/// A non-empty file of an archive with the extension of a game: (index of the entry, name, size, extension).
type GameFile = (usize, String, u64, String);

fn is_disk_image(file: &GameFile) -> bool {
    DISK_IMAGE_EXTENSIONS.contains(&file.3.as_str())
}

/// The systems that take the entry `entry` of an archive in `folders`. An added machine counts in its folder only: it
/// must not change what an archive is elsewhere. An added computer does not see what macOS adds.
fn takers(
    cat: &'static Catalog,
    ext: &str,
    folders: &[String],
    entry: &str,
) -> Vec<&'static SystemInfo> {
    let mut systems = cat.for_extension(ext);
    systems.retain(|s| {
        !s.is_custom()
            || (folders.contains(&s.id) && !(s.kind == SystemKind::Computer && is_mac_junk(entry)))
    });
    systems
}

/// A playlist in an archive is never a game in the folder of an added computer, which would otherwise take it.
fn game_files(cat: &'static Catalog, entries: &[Listed], folders: &[String]) -> Vec<GameFile> {
    let playlists = !in_added_computer(cat, folders);
    let files = entries.iter().enumerate();
    files
        .filter(|(_, e)| e.info.is_file && e.info.size > 0)
        .filter_map(|(index, e)| {
            let name = e.file_name.clone()?;
            let ext = lower_ext(Path::new(&name))?;
            let game = (playlists || !is_m3u(&ext))
                && !takers(cat, &ext, folders, &e.info.name).is_empty();
            game.then_some((index, name, e.info.size, ext))
        })
        .collect()
}

/// What an added computer launches of an archive in its folder (design v8.6 §5.3; emu-runtime has the same rule): every
/// disk image, in disk order, and nothing else; without any, its first file. Empty: the archive is not one of an added
/// computer.
fn added_computer_files(cat: &'static Catalog, found: &Found, entries: &[Listed]) -> Vec<GameFile> {
    let folders = &found.folders;
    if !in_added_computer(cat, folders)
        || cd_machine(cat, folders).is_some()
        || folder_games_system(cat, folders).is_some()
        || lower_ext(&found.path).as_deref() == Some("dosz")
    {
        return Vec::new();
    }
    let mut files = game_files(cat, entries, folders);
    if files.iter().any(|f| in_official_folder(cat, &f.3, folders)) {
        return Vec::new();
    }
    files
        .retain(|f| of_added_computer(cat, &f.3, folders) && !is_mac_junk(&entries[f.0].info.name));
    if !files.iter().any(is_disk_image) {
        files.truncate(1);
        return files;
    }
    files.retain(is_disk_image);
    let order = disk_order(&files);
    order.into_iter().map(|i| files[i].clone()).collect()
}

/// Whether a file with the extension `ext` in `folders` is of an added computer.
fn of_added_computer(cat: &'static Catalog, ext: &str, folders: &[String]) -> bool {
    matches!(attribute_in(cat, ext, folders),
        Attribution::Folder(s) if s.is_custom() && s.kind == SystemKind::Computer)
}

fn in_added_computer(cat: &Catalog, folders: &[String]) -> bool {
    let mut systems = folders.iter().filter_map(|f| cat.system(f));
    systems.any(|s| s.is_custom() && s.kind == SystemKind::Computer)
}

/// Whether the archive of an unchanged file still gives the game of its row. Adding a machine, or ticking its box
/// « computer », changes what is launched without touching the file. The names in the archive are read only where that
/// may be: in the folder of an added computer, or for a disk of an official one whose extension an added machine takes
/// too (8.5 did not group those).
fn archive_agrees(
    cat: &'static Catalog,
    old: &Existing,
    found: &Found,
    cancel: &AtomicBool,
) -> bool {
    let Some(format) = format_of(&found.path).filter(|_| !found.is_dir) else {
        return true;
    };
    let ext = old.entry.as_deref().and_then(|e| lower_ext(Path::new(e)));
    if !old.media.is_empty() {
        return ext.is_none_or(|e| groups_disks(cat, &e, &found.folders));
    }
    let shared = ext.is_some_and(|e| {
        DISK_EXTENSIONS.contains(&e.as_str())
            && cat.for_extension(&e).iter().any(|s| s.is_custom())
            && groups_disks(cat, &e, &found.folders)
    });
    if !shared && !in_added_computer(cat, &found.folders) {
        return true;
    }
    let max = MAX_DISC_ARCHIVE_BYTES.max(MAX_ARCHIVE_SIZE);
    let Ok(archive) = ArchiveReader::open_bounded(&found.path, format, max, max, cancel) else {
        return true;
    };
    let files = added_computer_files(cat, found, &archive.entries);
    match files.as_slice() {
        [] => {
            let useful = game_files(cat, &archive.entries, &found.folders);
            !shared || zip_disk_order(cat, &useful, &found.folders).is_none()
        }
        [one] => old.entry.as_ref() == Some(&one.1),
        _ => false,
    }
}

/// Indexes into `useful`, in disk order, when the archive holds two disks or more and nothing else of the catalog (a
/// `.prg` next to `.st` files leaves the 5.0 behaviour), all of them of one official computer.
fn zip_disk_order(
    cat: &'static Catalog,
    useful: &[GameFile],
    folders: &[String],
) -> Option<Vec<usize>> {
    if useful.len() < 2 || useful.len() > MAX_MEDIA_IMAGES {
        return None;
    }
    if !useful
        .iter()
        .all(|u| DISK_EXTENSIONS.contains(&u.3.as_str()))
    {
        return None;
    }
    let common = useful
        .iter()
        .skip(1)
        .fold(cat.official_for_extension(&useful[0].3), |acc, u| {
            let next = cat.official_for_extension(&u.3);
            acc.into_iter()
                .filter(|s| next.iter().any(|n| n.id == s.id))
                .collect()
        });
    if common.is_empty() || !useful.iter().all(|u| groups_disks(cat, &u.3, folders)) {
        return None;
    }
    Some(disk_order(useful))
}

/// Indexes into `files` by `Disk N` / `Side X`, else in alphabetical order.
fn disk_order(files: &[GameFile]) -> Vec<usize> {
    let names: Vec<PathBuf> = files.iter().map(|f| PathBuf::from(&f.1)).collect();
    let (groups, singles) = group_media(&names);
    let ordered: Vec<PathBuf> = match groups.as_slice() {
        [g] if singles.is_empty() && g.members.len() == names.len() => g.members.clone(),
        _ => {
            let mut sorted = names.clone();
            sorted.sort_by_key(|n| n.to_string_lossy().to_lowercase());
            sorted
        }
    };
    ordered
        .iter()
        .filter_map(|o| names.iter().position(|n| n == o))
        .collect()
}

fn rule_systems(rule: &Rule) -> &[&'static SystemInfo] {
    match rule {
        Rule::Identify { candidates, .. } | Rule::ByDat(candidates) => candidates,
        Rule::Playlist { .. } => &[],
        Rule::Dos { system, .. } | Rule::Disc { system, .. } => std::slice::from_ref(system),
    }
}

/// A `.bin` with the `SEGA 32X` signature: system `32x`, pinned when a folder is named after it.
fn rule_32x(cat: &'static Catalog, found: &Found) -> Option<Rule> {
    let system = cat.system(SEGA_32X)?;
    Some(Rule::Identify {
        candidates: vec![system],
        pinned: found.folders.contains(&system.id),
    })
}

/// Hashes of a file of `size` bytes (`None` above `max`).
fn hash_file(
    path: &Path,
    size: u64,
    header: Option<crate::HeaderRule>,
    max: u64,
    cancel: &AtomicBool,
) -> Result<Option<RomHashes>, String> {
    if size > max {
        return Ok(None);
    }
    let file = open_regular(path).map_err(|e| e.to_string())?;
    hash_reader(
        CancelRead {
            inner: file,
            cancel,
        },
        size,
        header,
        max,
    )
    .map(Some)
    .map_err(|e| hash_error_message(&e))
}

/// The entries of a playlist are hashed only when their attribution needs the DATs; an unreadable entry is
/// left unattributed (the playlist then follows its folder).
fn playlist_rule(
    cat: &'static Catalog,
    found: &Found,
    max: u64,
    cancel: &AtomicBool,
    stored: Option<&str>,
) -> Rule {
    let entries = found
        .media
        .iter()
        .filter_map(|entry| {
            let path = Path::new(entry);
            let attribution = entry_attribution(cat, found, path, stored)?;
            let hashes = if needs_hashes(&attribution) {
                let size = fs::metadata(path).map(|m| m.len()).ok()?;
                let header = match &attribution {
                    Attribution::ByDat(c) | Attribution::Candidates(c) => header_of(c),
                    _ => None,
                };
                hash_file(path, size, header, max, cancel).ok().flatten()
            } else {
                None
            };
            Some(EntryCheck {
                attribution,
                hashes,
            })
        })
        .collect();
    Rule::Playlist {
        entries,
        folder: playlist_folder(cat, found),
    }
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(crate) fn analyze_in(
    cat: &'static Catalog,
    found: &Found,
    max: u64,
    cancel: &AtomicBool,
    discs: &DiscIndex,
    decode: Decode<'_>,
) -> Result<Analysis, Failure> {
    analyze_stored(cat, found, max, cancel, discs, decode, None)
}

/// [`analyze_in`] of a file whose row, of the system `stored`, is still the one of its content.
fn analyze_stored(
    cat: &'static Catalog,
    found: &Found,
    max: u64,
    cancel: &AtomicBool,
    discs: &DiscIndex,
    decode: Decode<'_>,
    stored: Option<&str>,
) -> Result<Analysis, Failure> {
    let result = analyze_file(cat, found, max, cancel, discs, decode, stored);
    // A read failed by `CancelRead` surfaces as an I/O or archive error: the flag tells them apart.
    if result.is_err() && is_cancelled(cancel) {
        return Err(Failure::Cancelled);
    }
    result
}

fn analyze_file(
    cat: &'static Catalog,
    found: &Found,
    max: u64,
    cancel: &AtomicBool,
    discs: &DiscIndex,
    decode: Decode<'_>,
    stored: Option<&str>,
) -> Result<Analysis, Failure> {
    if found.is_dir {
        return analyze_dir(cat, found, max, cancel);
    }
    let Some(ext) = lower_ext(&found.path) else {
        return Err("unknown extension".to_owned().into());
    };
    if let Some(format) = format_of(&found.path) {
        return analyze_archive(cat, found, format, max, cancel, discs, decode);
    }
    if is_stray(cat, &ext, &found.folders) {
        return Err(Failure::Unclassified);
    }
    // Disc images first (never hashed, probed only), before the generic attribution of design v3.0 §3.5.2.
    if is_disc_image(&ext) {
        return analyze_disc(cat, found, &ext, max, cancel, discs);
    }
    let playlist = is_playlist(found);
    let mut rule = if playlist {
        playlist_rule(cat, found, max, cancel, stored)
    } else {
        rule_of(attribute_in(cat, &ext, &found.folders))?
    };
    if ext == "bin" && !playlist {
        let probe = probe_cached(&found.path);
        let kind = probe.map(|p| p.kind);
        // A PlayStation / 3DO track no `.cue` names is a game by itself (design v7.0 §3.4).
        if let Some(system) = kind
            .and_then(track_format)
            .and_then(|f| cat.system(f.system_id()))
        {
            if system.is_custom() && system.disc {
                return Err(Failure::Unclassified);
            }
            let pinned = found.folders.contains(&system.id);
            return disc_analysis(found, &ext, system, pinned, max, cancel, discs);
        }
        if kind == Some(BinKind::Sega32x)
            && let Some(r) = rule_32x(cat, found)
        {
            rule = r;
        } else if let Some(folder) = track_folder(&found.folders) {
            return Err(format!("unrecognized .bin file under {folder}/: ignored").into());
        } else if audio_track_name(&found.path) {
            return Err(AUDIO_TRACK_ALONE.to_owned().into());
        } else if found.file_size > MAX_CARTRIDGE_BIN && !probe.is_some_and(|p| p.sega_header) {
            // No Mega Drive / 32X ROM is this big: a disc track whose `.cue` is missing. Never hashed.
            return Err(Failure::Unclassified);
        }
    }
    let (region, needs_32x) = if playlist {
        (
            playlist_region(cat, found, discs),
            found.media.first().is_some_and(|m| probe_32x(Path::new(m))),
        )
    } else {
        (None, false)
    };
    // A lone DOS file: identified by its name and, for a small image, by its CRC32 (design v4.0 §3.4).
    let dos = match &rule {
        Rule::Identify { candidates, pinned }
            if candidates.len() == 1 && candidates[0].folder_games =>
        {
            Some((candidates[0], *pinned))
        }
        _ => None,
    };
    let limit = if dos.is_some() {
        max.min(MAX_DOS_FILE_SIZE)
    } else {
        max
    };
    let hashes = if NAME_ONLY_EXTENSIONS.contains(&ext.as_str()) {
        None
    } else {
        hash_file(
            &found.path,
            found.file_size,
            header_of(rule_systems(&rule)),
            limit,
            cancel,
        )?
    };
    if let Some((system, pinned)) = dos {
        let files = hashes
            .iter()
            .filter_map(|h| {
                Some(DosFile {
                    name: found.path.file_name()?.to_string_lossy().into_owned(),
                    crc32: h.full.crc32,
                    size: h.full.size,
                })
            })
            .collect();
        rule = Rule::Dos {
            files,
            system,
            pinned,
        };
    }
    Ok(Analysis {
        entry: None,
        size: found.file_size,
        hashes,
        rule,
        stem: stem_of(&found.path),
        region,
        zip_disks: false,
        needs_32x,
        bare_bin: false,
    })
}

/// A game folder: the DOS DAT is matched on the programs and data files of its root (at most `MAX_DOS_FILES`
/// files of at most `MAX_DOS_FILE_SIZE` bytes, their CRC32 computed here).
fn analyze_dir(
    cat: &'static Catalog,
    found: &Found,
    max: u64,
    cancel: &AtomicBool,
) -> Result<Analysis, Failure> {
    let Some(system) = folder_games_system(cat, &found.folders) else {
        return Err("folder outside a game folder".to_owned().into());
    };
    let mut names: Vec<(std::ffi::OsString, PathBuf)> = fs::read_dir(&found.path)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| (e.file_name(), e.path()))
        .filter(|(_, path)| {
            is_executable(path) || lower_ext(path).is_some_and(|e| e == "ima" || e == "img")
        })
        .collect();
    names.sort();
    let mut files = Vec::new();
    for (name, path) in names {
        if files.len() >= MAX_DOS_FILES {
            break;
        }
        if is_cancelled(cancel) {
            return Err(Failure::Cancelled);
        }
        let Some(size) = fs::symlink_metadata(&path)
            .ok()
            .filter(|m| m.is_file())
            .map(|m| m.len())
        else {
            continue;
        };
        if size == 0 || size > MAX_DOS_FILE_SIZE {
            continue;
        }
        if let Some(h) = hash_file(&path, size, None, max.min(MAX_DOS_FILE_SIZE), cancel)? {
            files.push(DosFile {
                name: name.to_string_lossy().into_owned(),
                crc32: h.full.crc32,
                size,
            });
        }
    }
    Ok(Analysis {
        entry: None,
        size: found.file_size,
        hashes: None,
        rule: Rule::Dos {
            files,
            system,
            pinned: true,
        },
        stem: found
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        region: None,
        zip_disks: false,
        needs_32x: false,
        bare_bin: false,
    })
}

/// Disc images are handed to the core in place: never hashed (hundreds of MiB), only probed (< 40 KiB read).
/// Under a system folder the folder decides. Elsewhere only a disc header (Sega CD, PlayStation, 3DO) classifies a
/// `.cue` / `.iso` (design v4.0 §10 #7: the extensions are shared with `dos`), a `.chd` (never read) only its name
/// in the Redump DAT of exactly one disc system (design v7.0 §3.4), a `.pbp` its only system; anything else is
/// unclassified.
fn analyze_disc(
    cat: &'static Catalog,
    found: &Found,
    ext: &str,
    max: u64,
    cancel: &AtomicBool,
    discs: &DiscIndex,
) -> Result<Analysis, Failure> {
    let stem = stem_of(&found.path);
    let analysis = |rule, region| Analysis {
        entry: None,
        size: found.file_size,
        hashes: None,
        rule,
        stem: stem.clone(),
        region,
        zip_disks: false,
        needs_32x: false,
        bare_bin: false,
    };
    let (system, pinned) = match attribute_in(cat, ext, &found.folders) {
        Attribution::Folder(s) if s.folder_games => {
            return Ok(analysis(
                Rule::Dos {
                    files: Vec::new(),
                    system: s,
                    pinned: true,
                },
                None,
            ));
        }
        Attribution::Folder(s) => (s, true),
        Attribution::Candidates(c) if c.len() == 1 && c[0].disc => (c[0], false),
        _ => {
            // An unreadable `.cue` is reported once, by `hide_disc_tracks`.
            let by_header = if ext == "chd" {
                None
            } else {
                disc_info(&found.path)
                    .ok()
                    .flatten()
                    .and_then(|i| header_system(cat, i.format))
            };
            // A title shared by several machines (« Road Rash (USA) ») attributes nothing.
            let by_name = || {
                if ext != "chd" {
                    return None;
                }
                let mut hits = cat.systems().iter().filter(|s| {
                    s.disc
                        && !s.is_custom()
                        && s.extensions.iter().any(|e| e == ext)
                        && discs
                            .get(&s.id)
                            .is_some_and(|set| set.by_name(&stem).is_some())
                });
                match (hits.next(), hits.next()) {
                    (Some(s), None) => Some(s),
                    _ => None,
                }
            };
            match by_header.or_else(by_name) {
                Some(s) => (s, false),
                None => return Err(Failure::Unclassified),
            }
        }
    };
    disc_analysis(found, ext, system, pinned, max, cancel, discs)
}

/// Analysis of a disc image (or a PlayStation / 3DO track) once its system is known.
fn disc_analysis(
    found: &Found,
    ext: &str,
    system: &'static SystemInfo,
    pinned: bool,
    max: u64,
    cancel: &AtomicBool,
    discs: &DiscIndex,
) -> Result<Analysis, Failure> {
    let stem = stem_of(&found.path);
    let analysis = |rule, region| Analysis {
        entry: None,
        size: found.file_size,
        hashes: None,
        rule,
        stem: stem.clone(),
        region,
        zip_disks: false,
        needs_32x: false,
        bare_bin: false,
    };
    if !system.disc {
        return Ok(analysis(
            Rule::Identify {
                candidates: vec![system],
                pinned,
            },
            None,
        ));
    }
    let set = discs.get(&system.id);
    let (matched, region) = if system.is_custom() {
        custom_disc_facts(&found.path, ext, &stem, set, max, cancel)?
    } else {
        let limit = crc_limit(system, max);
        disc_facts(&found.path, ext, &stem, set, limit, cancel)?
    };
    let mut analysis = analysis(
        Rule::Disc {
            system,
            pinned,
            matched,
        },
        region,
    );
    analysis.needs_32x = system.id == CD_32X_SYSTEM && probe_32x(&found.path);
    Ok(analysis)
}

/// System whose games may be Sega CD 32X discs (7.4: a variant of `megacd`, not a system of its own).
const CD_32X_SYSTEM: &str = "megacd";

/// Sega CD 32X probe of a disc image (`disc_needs_32x`); a `.chd` / `.pbp`, another file or a read error is `false`.
fn probe_32x(path: &Path) -> bool {
    lower_ext(path).is_some_and(|e| DISC_EXTENSIONS.contains(&e.as_str()) || e == "bin")
        && disc_needs_32x(path).unwrap_or(false)
}

/// `needs_32x` column of a game stored in `system`: `None` outside `megacd`; else the probe, then the Redump tags
/// of its title (DAT name), file stem or the file stem of any of its disks (a playlist whose title is untagged but
/// one of whose entries is).
fn needs_32x_of(
    system: &str,
    probed: bool,
    title: &str,
    stem: &str,
    media: &[String],
) -> Option<bool> {
    (system == CD_32X_SYSTEM).then(|| {
        probed
            || name_needs_32x(title)
            || name_needs_32x(stem)
            || media.iter().any(|m| {
                Path::new(m)
                    .file_stem()
                    .is_some_and(|s| name_needs_32x(&s.to_string_lossy()))
            })
    })
}

/// Redump match (DAT game name, how) and region of a disc image.
type DiscFacts = (Option<(String, Identification)>, Option<DiscRegion>);

/// Data track whose size and CRC32 a Redump DAT lists: the first file of a `.cue`, a `.iso` or `.bin` itself.
fn redump_track(path: &Path, ext: &str) -> Option<PathBuf> {
    match ext {
        "iso" | "bin" => Some(path.to_path_buf()),
        "cue" => first_track(path).ok().flatten(),
        _ => None,
    }
}

/// CRC32 of a file of `size` bytes, read once (cancellable); an error if its size changed meanwhile.
fn crc_file(path: &Path, size: u64, cancel: &AtomicBool) -> Result<u32, String> {
    let crc = crc_range(path, 0, size, cancel)?;
    if fs::metadata(path).map_err(|e| e.to_string())?.len() != size {
        return Err(MODIFIED.to_owned());
    }
    Ok(crc)
}

const MODIFIED: &str = "file modified while it was being read";

/// CRC32 of the `len` bytes at `offset`, read once (cancellable); an error if the file ends before.
fn crc_range(path: &Path, offset: u64, len: u64, cancel: &AtomicBool) -> Result<u32, String> {
    let mut file = open_regular(path).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| e.to_string())?;
    let mut reader = CancelRead {
        inner: file,
        cancel,
    }
    .take(len);
    let mut hasher = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    if total != len {
        return Err(MODIFIED.to_owned());
    }
    Ok(hasher.finalize())
}

/// [`disc_facts`] of a machine added by the user (design v8.4 §3): size + CRC32 of the first data track, wherever it is
/// on the disc, else the name. No header is read: the serial of these machines is not known.
fn custom_disc_facts(
    path: &Path,
    ext: &str,
    stem: &str,
    set: Option<&RedumpSet>,
    max: u64,
    cancel: &AtomicBool,
) -> Result<DiscFacts, Failure> {
    let track = match ext {
        "cue" => data_track(path).ok().flatten(),
        "iso" => fs::metadata(path).ok().map(|m| DataTrack {
            path: path.to_path_buf(),
            offset: 0,
            len: m.len(),
        }),
        _ => None,
    };
    let mut matched = None;
    if let (Some(set), Some(track)) = (set, track)
        && track.len <= max.min(MAX_HASH_SIZE)
        && set.has_size(track.len)
    {
        match crc_range(&track.path, track.offset, track.len, cancel) {
            Ok(crc) => {
                matched = set
                    .by_crc(track.len, crc)
                    .map(|e| (e, Identification::Crc32Size));
            }
            Err(_) if is_cancelled(cancel) => return Err(Failure::Cancelled),
            Err(message) => {
                tracing::warn!("cannot read disc track {}: {message}", track.path.display());
            }
        }
    }
    let matched = matched.or_else(|| Some((set?.by_name(stem)?, Identification::Name)));
    let region = matched
        .and_then(|(e, _)| e.region)
        .or_else(|| region_from_name(stem));
    Ok((matched.map(|(e, how)| (e.game.clone(), how)), region))
}

/// Redump identification and region of a disc image (design v6.0 §2.2, §3.4, v7.0 §3.4). Identification: size +
/// CRC32 of the data track, computed only when the DAT lists that size and it is at most `crc_limit` bytes (`None`:
/// never, PlayStation), else the header serial, else the name. Region: the header (Sega CD byte 0x20B, PlayStation
/// licence sector then serial prefix), else the Redump line, else the name tag. Without a listed size the reads
/// stay under 64 KiB of cue and the probe of the track (< 40 KiB and a few sectors); a `.chd` / `.pbp` is never
/// read.
fn disc_facts(
    path: &Path,
    ext: &str,
    stem: &str,
    set: Option<&RedumpSet>,
    crc_limit: Option<u64>,
    cancel: &AtomicBool,
) -> Result<DiscFacts, Failure> {
    let header = if ext == "chd" || ext == PBP {
        None
    } else {
        disc_header(path).ok().flatten()
    };
    let mut matched = None;
    if let Some(set) = set {
        if let Some(track) = redump_track(path, ext)
            && let Some(size) = fs::metadata(&track)
                .ok()
                .filter(|m| m.is_file())
                .map(|m| m.len())
            && crc_limit.is_some_and(|max| size <= max)
            && set.has_size(size)
        {
            match crc_file(&track, size, cancel) {
                Ok(crc) => {
                    matched = set
                        .by_crc(size, crc)
                        .map(|e| (e, Identification::Crc32Size));
                }
                Err(_) if is_cancelled(cancel) => return Err(Failure::Cancelled),
                Err(message) => {
                    tracing::warn!("cannot read disc track {}: {message}", track.display());
                }
            }
        }
        if matched.is_none()
            && let Some(field) = header.as_ref().and_then(|(_, f)| f.as_deref())
        {
            matched = set
                .by_serial(&serial_keys(field))
                .map(|e| (e, Identification::Serial));
        }
        if matched.is_none() {
            matched = set.by_name(stem).map(|e| (e, Identification::Name));
        }
    }
    let region = header
        .and_then(|(info, _)| info.region)
        .or_else(|| matched.and_then(|(e, _)| e.region))
        .or_else(|| region_from_name(stem));
    Ok((matched.map(|(e, how)| (e.game.clone(), how)), region))
}

/// Region of a game whose row the scan leaves unchanged (a v5 row of a disc system: `region` NULL). Reads at most
/// 64 KiB of cue and 0x220 bytes of track (no CRC): header, else the Redump line found by serial or by the stored
/// title, else the name tag. `custom`: a machine added by the user, whose header is not read ([`custom_disc_facts`]).
fn region_of_row(
    path: &Path,
    title: &str,
    set: Option<&RedumpSet>,
    custom: bool,
) -> Option<DiscRegion> {
    let ext = lower_ext(path)?;
    let header = if custom || ext == "chd" || ext == PBP {
        None
    } else {
        disc_header(path).ok().flatten()
    };
    let stem = stem_of(path);
    header
        .as_ref()
        .and_then(|(info, _)| info.region)
        .or_else(|| {
            let set = set?;
            header
                .as_ref()
                .and_then(|(_, f)| f.as_deref())
                .and_then(|f| set.by_serial(&serial_keys(f)))
                .or_else(|| set.by_name(title))
                .or_else(|| set.by_name(&stem))
                .and_then(|e| e.region)
        })
        .or_else(|| region_from_name(&stem))
        .or_else(|| region_from_name(title))
}

/// Region of a playlist (multi-CD): its first disc image, else its own name (Redump line, then tag).
fn playlist_region(cat: &'static Catalog, found: &Found, discs: &DiscIndex) -> Option<DiscRegion> {
    let stem = stem_of(&found.path);
    found
        .media
        .first()
        .and_then(|first| {
            let first = Path::new(first);
            let ext = lower_ext(first)?;
            if ext == "chd" || !(DISC_EXTENSIONS.contains(&ext.as_str()) || ext == "bin") {
                return None;
            }
            disc_header(first).ok().flatten()?.0.region
        })
        .or_else(|| {
            cat.systems()
                .iter()
                .filter(|s| s.disc && (!s.is_custom() || found.folders.contains(&s.id)))
                .filter_map(|s| discs.get(&s.id)?.by_name(&stem))
                .find_map(|e| e.region)
        })
        .or_else(|| region_from_name(&stem))
}

fn load_existing(conn: &Connection) -> Result<HashMap<String, Existing>, LibraryError> {
    let mut media = load_media(conn, None)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, path, file_size, mtime_unix, sha1, entry, system, pinned, identification, is_dir,
                    title, region, needs_32x, crc32, size
             FROM game",
        )
        .map_err(db_error)?;
    stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(1)?,
            Existing {
                id: r.get(0)?,
                file_size: r.get(2)?,
                mtime: r.get(3)?,
                content: ContentId {
                    size: r.get(14)?,
                    crc32: r.get(13)?,
                    sha1: sha1_from(r.get(4)?),
                },
                entry: r.get(5)?,
                system: r.get(6)?,
                pinned: r.get::<_, i64>(7)? != 0,
                identification: r.get(8)?,
                media: Vec::new(),
                is_dir: r.get::<_, i64>(9)? != 0,
                title: r.get(10)?,
                region: r.get(11)?,
                needs_32x: r.get::<_, Option<i64>>(12)?.map(|v| v != 0),
            },
        ))
    })
    .map_err(db_error)?
    .collect::<Result<HashMap<String, Existing>, _>>()
    .map_err(db_error)
    .map(|mut all| {
        for old in all.values_mut() {
            old.media = media
                .remove(&old.id)
                .unwrap_or_default()
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
        }
        all
    })
}

/// Replaces the disk list of the game stored at `key`.
fn store_media(conn: &Connection, key: &str, media: &[String]) -> Result<(), LibraryError> {
    let id: i64 = conn
        .query_row("SELECT id FROM game WHERE path = ?1", [key], |r| r.get(0))
        .map_err(db_error)?;
    conn.execute("DELETE FROM game_media WHERE game_id = ?1", [id])
        .map_err(db_error)?;
    for (idx, path) in media.iter().enumerate() {
        // A disk belongs to one game: it leaves the game that listed it before.
        conn.execute("DELETE FROM game_media WHERE path = ?1", [path])
            .map_err(db_error)?;
        conn.execute(
            "INSERT INTO game_media (game_id, idx, path) VALUES (?1, ?2, ?3)",
            params![id, to_i64(idx as u64), path],
        )
        .map_err(db_error)?;
    }
    Ok(())
}

/// The single system given by the classified entries of a playlist (design v3.0 §3.5.2).
fn playlist_system(
    conn: &Connection,
    names: &mut NameIndex,
    entries: &[EntryCheck],
) -> Result<Option<&'static SystemInfo>, LibraryError> {
    let mut systems: Vec<&'static SystemInfo> = Vec::new();
    for e in entries {
        let system = match &e.attribution {
            Attribution::Folder(s) => Some(*s),
            Attribution::Candidates(c) if c.len() == 1 => Some(c[0]),
            Attribution::Candidates(c) => {
                let id = identify(conn, names, c, e.hashes.as_ref(), "")?;
                c.iter().copied().find(|s| s.id == id.system)
            }
            Attribution::ByDat(c) => dat_match(conn, names, c, e.hashes.as_ref())?
                .and_then(|id| c.iter().copied().find(|s| s.id == id.system)),
            Attribution::Unclassified => None,
        };
        if let Some(s) = system
            && !systems.iter().any(|k| k.id == s.id)
        {
            systems.push(s);
        }
    }
    Ok(match systems.as_slice() {
        [one] => Some(*one),
        _ => None,
    })
}

/// Identification and folder flag of an analysed file; `None` when it is unclassified.
pub(crate) fn resolve(
    conn: &Connection,
    names: &mut NameIndex,
    analysis: &Analysis,
) -> Result<Option<(Identified, bool)>, LibraryError> {
    let hashes = analysis.hashes.as_ref();
    Ok(match &analysis.rule {
        Rule::Identify { candidates, pinned } => Some((
            identify(conn, names, candidates, hashes, &analysis.stem)?,
            *pinned,
        )),
        Rule::ByDat(candidates) => {
            dat_match(conn, names, candidates, hashes)?.map(|id| (id, false))
        }
        Rule::Dos {
            files,
            system,
            pinned,
        } => Some((
            identify_dos(conn, names, system, files, &analysis.stem)?,
            *pinned,
        )),
        Rule::Disc {
            system,
            pinned,
            matched,
        } => {
            let id = match matched {
                Some((title, how)) => Identified {
                    system: system.id.clone(),
                    title: title.clone(),
                    how: *how,
                },
                None => identify(conn, names, &[system], None, &analysis.stem)?,
            };
            Some((id, *pinned))
        }
        Rule::Playlist { entries, folder } => {
            let system = match playlist_system(conn, names, entries)? {
                Some(s) => Some(s),
                None => *folder,
            };
            match system {
                Some(s) => Some((
                    identify(conn, names, &[s], hashes, &analysis.stem)?,
                    folder.is_some_and(|f| f.id == s.id),
                )),
                None => None,
            }
        }
    })
}

enum Stored {
    Identified,
    Unknown,
    /// Not stored; a row of an earlier scan is removed, unless a machine with CDs is the cause.
    Unclassified,
}

/// Inserts or updates the row of `found`.
///
/// A scan never probes an archive, so for an archived CD (a row with an `entry`) a mark stored by
/// [`Library::set_needs_32x`] is kept while the first track keeps its CRC32 and size (design v8.1 §9.3.2). The date
/// cannot tell: a DAT import resets it. [`merge_moved`] applies the same rule. Any other CD is probed by the scan,
/// whose answer replaces the stored one.
fn store(
    cat: &'static Catalog,
    conn: &Connection,
    names: &mut NameIndex,
    found: &Found,
    analysis: &Analysis,
    existing: Option<&Existing>,
) -> Result<Stored, LibraryError> {
    let Some((id, pinned)) = resolve(conn, names, analysis)? else {
        // The folder of a machine with CDs never costs a stored game, even through the images of a playlist.
        let in_machine =
            |image: &String| cd_machine(cat, &entry_folders(found, Path::new(image))).is_some();
        if !(is_playlist(found) && found.media.iter().any(in_machine)) {
            conn.execute("DELETE FROM game WHERE path = ?1", [&found.key])
                .map_err(db_error)?;
        }
        return Ok(Stored::Unclassified);
    };
    let zip_media = analysis.zip_disks && found.media.is_empty();
    let title = if found.media.is_empty() && !zip_media {
        id.title
    } else {
        // The DAT names the first disk `Game (Disk 1 of 2)`: the game is the whole set.
        // A zip `Foo 2` keeps its digit: only a group of floppies loses their number.
        if zip_media || is_playlist(found) {
            strip_media_marker(&id.title)
        } else {
            strip_group_member_name(&id.title)
        }
    };
    let full = analysis.hashes.map(|h| h.full);
    let headerless = analysis.hashes.and_then(|h| h.headerless);
    let region = analysis
        .region
        .filter(|_| cat.system(&id.system).is_some_and(|s| s.disc))
        .map(DiscRegion::key);
    let needs_32x = needs_32x_of(
        &id.system,
        analysis.needs_32x,
        &title,
        &analysis.stem,
        &found.media,
    );
    conn.execute(
        "INSERT INTO game (path, entry, system, size, file_size, mtime_unix, crc32, sha1, crc32_nh, sha1_nh,
                           title, identification, pinned, is_dir, region, needs_32x, scan_pending)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, 1)
         ON CONFLICT(path) DO UPDATE SET entry = excluded.entry, system = excluded.system, size = excluded.size,
             file_size = excluded.file_size, mtime_unix = excluded.mtime_unix, crc32 = excluded.crc32,
             sha1 = excluded.sha1, crc32_nh = excluded.crc32_nh, sha1_nh = excluded.sha1_nh,
             title = excluded.title, identification = excluded.identification, pinned = excluded.pinned,
             is_dir = excluded.is_dir, region = excluded.region,
             needs_32x = CASE WHEN excluded.needs_32x = 0 AND game.needs_32x = 1 AND excluded.entry IS NOT NULL
                 AND excluded.crc32 = game.crc32 AND excluded.size = game.size THEN 1 ELSE excluded.needs_32x END,
             scan_pending = 1",
        params![
            found.key,
            analysis.entry,
            id.system,
            to_i64(analysis.size),
            to_i64(found.file_size),
            found.mtime,
            full.map(|h| i64::from(h.crc32)),
            full.as_ref().and_then(|h| h.sha1.as_ref().map(|s| &s[..])),
            headerless.map(|h| i64::from(h.crc32)),
            headerless.as_ref().and_then(|h| h.sha1.as_ref().map(|s| &s[..])),
            title,
            identification_text(id.how),
            pinned,
            found.is_dir,
            region,
            needs_32x,
        ],
    )
    .map_err(db_error)?;
    // A zip of disks lists itself: emu-runtime extracts every disk it holds, in archive order.
    if zip_media {
        store_media(conn, &found.key, std::slice::from_ref(&found.key))?;
    } else {
        store_media(conn, &found.key, &found.media)?;
    }
    let content = ContentId {
        size: to_i64(analysis.size),
        crc32: full.map(|h| i64::from(h.crc32)),
        sha1: full.and_then(|h| h.sha1),
    };
    // Covers are cached by content hash: a different content needs a new lookup. A game never hashed (disc, DOS)
    // keeps its cover.
    if let Some(old) = existing
        && old.content.same(&content) == Some(false)
    {
        conn.execute("DELETE FROM cover WHERE game = ?1", [old.id])
            .map_err(db_error)?;
    }
    Ok(if id.how == Identification::Unknown {
        Stored::Unknown
    } else {
        Stored::Identified
    })
}

/// Writes the analysed files of `pending` in one short transaction, then empties it. Returns the keys of the rows
/// it inserted (no row at that path before this scan): the candidates of the moved-file check.
// `cat` is the scan's catalog snapshot, one more argument than clippy allows; the rest are the batch's own state.
#[allow(clippy::too_many_arguments)]
fn store_batch(
    cat: &'static Catalog,
    conn: &mut Connection,
    names: &mut NameIndex,
    existing: &HashMap<String, Existing>,
    pending: &mut Vec<(usize, &Found, Analysis)>,
    state: &mut ScanProgress,
    report: &mut ScanReport,
    unclassified: &mut Vec<(usize, PathBuf)>,
) -> Result<Vec<String>, LibraryError> {
    if pending.is_empty() {
        return Ok(Vec::new());
    }
    let tx = conn.transaction().map_err(db_error)?;
    let mut added = 0;
    let mut updated = 0;
    let mut skipped = Vec::new();
    let mut inserted = Vec::new();
    for (index, f, analysis) in pending.iter() {
        let old = existing.get(&f.key);
        match store(cat, &tx, names, f, analysis, old)? {
            Stored::Unclassified => {
                skipped.push((*index, f.path.clone()));
                continue;
            }
            Stored::Identified => state.identified += 1,
            Stored::Unknown => {}
        }
        if old.is_some() {
            updated += 1;
        } else {
            added += 1;
            inserted.push(f.key.clone());
        }
    }
    tx.commit().map_err(db_error)?;
    // Counted after the commit: a failed batch reports nothing as stored.
    report.added += added;
    report.updated += updated;
    unclassified.extend(skipped);
    pending.clear();
    Ok(inserted)
}

/// Fields of a row compared by the moved-file check.
struct Twin {
    id: i64,
    system: String,
    file_size: i64,
    mtime: i64,
    content: ContentId,
    is_dir: bool,
    name: Option<std::ffi::OsString>,
}

impl Twin {
    fn of_existing(path: &str, old: &Existing) -> Self {
        Twin {
            id: old.id,
            system: old.system.clone(),
            file_size: old.file_size,
            mtime: old.mtime,
            content: old.content,
            is_dir: old.is_dir,
            name: Path::new(path).file_name().map(ToOwned::to_owned),
        }
    }

    /// Same system and size, then the same content ([`ContentId::same`]); without any hash on either side, the
    /// same file name and mtime (disc images, game folders, files above the hash bound). So too for an archive moved
    /// into the arcade folder or out of it: its system changes with the folder, and only one side has hashes.
    fn same_game(&self, other: &Twin) -> bool {
        let same_system = self.system == other.system;
        if !(same_system || self.system == ARCADE_ID || other.system == ARCADE_ID)
            || self.file_size != other.file_size
            || self.is_dir != other.is_dir
        {
            return false;
        }
        same_system
            .then(|| self.content.same(&other.content))
            .flatten()
            .unwrap_or_else(|| {
                self.name.is_some() && self.name == other.name && self.mtime == other.mtime
            })
    }
}

fn load_twins(conn: &Connection, keys: &[String]) -> Result<Vec<Twin>, LibraryError> {
    let mut stmt = conn
        .prepare_cached(
            "SELECT id, system, file_size, mtime_unix, sha1, crc32, is_dir, size FROM game WHERE path = ?1",
        )
        .map_err(db_error)?;
    let mut twins = Vec::new();
    for key in keys {
        let row = stmt
            .query_row([key], |r| {
                Ok(Twin {
                    id: r.get(0)?,
                    system: r.get(1)?,
                    file_size: r.get(2)?,
                    mtime: r.get(3)?,
                    content: ContentId {
                        size: r.get(7)?,
                        crc32: r.get(5)?,
                        sha1: sha1_from(r.get(4)?),
                    },
                    is_dir: r.get::<_, i64>(6)? != 0,
                    name: Path::new(key).file_name().map(ToOwned::to_owned),
                })
            })
            .optional()
            .map_err(db_error)?;
        twins.extend(row);
    }
    Ok(twins)
}

/// Moved-file check (ADR 0023 §4.5): a row whose file disappeared (`gone`, never a `keep` row) and a row inserted
/// by this scan (`fresh`) that are each other's only twin are one game. The fresh row is deleted first (`path` and
/// `game_media.path` are UNIQUE), then its fields and disks are carried over to the old row, which keeps its `id`
/// (favourite, history, covers). Returns the kept old row id -> the id of the fresh row it absorbed.
fn merge_moved(
    conn: &mut Connection,
    gone: &[Twin],
    fresh: &[Twin],
) -> Result<HashMap<i64, i64>, LibraryError> {
    let mut pairs = Vec::new();
    for old in gone {
        let mut hits = fresh.iter().filter(|new| old.same_game(new));
        let (Some(new), None) = (hits.next(), hits.next()) else {
            continue;
        };
        if gone.iter().filter(|o| o.same_game(new)).count() == 1 {
            pairs.push((old.id, new.id));
        }
    }
    let mut kept = HashMap::new();
    if pairs.is_empty() {
        return Ok(kept);
    }
    let tx = conn.transaction().map_err(db_error)?;
    for (old, new) in pairs {
        type Fields = (
            String,
            Option<String>,
            String,
            i64,
            i64,
            i64,
            Option<i64>,
            Option<Vec<u8>>,
            Option<i64>,
            Option<Vec<u8>>,
            String,
            String,
            i64,
            i64,
            Option<String>,
            Option<i64>,
        );
        let f: Fields = tx
            .query_row(
                "SELECT path, entry, system, size, file_size, mtime_unix, crc32, sha1, crc32_nh, sha1_nh, title,
                        identification, pinned, is_dir, region, needs_32x
                 FROM game WHERE id = ?1",
                [new],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                        r.get(11)?,
                        r.get(12)?,
                        r.get(13)?,
                        r.get(14)?,
                        r.get(15)?,
                    ))
                },
            )
            .map_err(db_error)?;
        let media: Vec<String> = {
            let mut stmt = tx
                .prepare_cached("SELECT path FROM game_media WHERE game_id = ?1 ORDER BY idx")
                .map_err(db_error)?;
            stmt.query_map([new], |r| r.get(0))
                .map_err(db_error)?
                .collect::<Result<_, _>>()
                .map_err(db_error)?
        };
        tx.execute(
            "DELETE FROM game_media WHERE game_id IN (?1, ?2)",
            [new, old],
        )
        .map_err(db_error)?;
        tx.execute("DELETE FROM game WHERE id = ?1", [new])
            .map_err(db_error)?;
        // A cover belongs to the system it was searched in.
        tx.execute(
            "DELETE FROM cover WHERE game = ?1 AND ?2 <> (SELECT system FROM game WHERE id = ?1)",
            params![old, f.2],
        )
        .map_err(db_error)?;
        tx.execute(
            "UPDATE game SET path = ?2, entry = ?3, system = ?4, size = ?5, file_size = ?6, mtime_unix = ?7,
                 crc32 = ?8, sha1 = ?9, crc32_nh = ?10, sha1_nh = ?11, title = ?12, identification = ?13,
                 pinned = ?14, is_dir = ?15, region = ?16,
                 needs_32x = CASE WHEN ?17 = 0 AND needs_32x = 1 AND ?3 IS NOT NULL AND crc32 = ?8 AND size = ?5
                     THEN 1 ELSE ?17 END
             WHERE id = ?1",
            params![
                old, f.0, f.1, f.2, f.3, f.4, f.5, f.6, f.7, f.8, f.9, f.10, f.11, f.12, f.13, f.14,
                f.15
            ],
        )
        .map_err(db_error)?;
        for (idx, path) in media.iter().enumerate() {
            tx.execute(
                "INSERT INTO game_media (game_id, idx, path) VALUES (?1, ?2, ?3)",
                params![old, to_i64(idx as u64), path],
            )
            .map_err(db_error)?;
        }
        kept.insert(old, new);
    }
    tx.commit().map_err(db_error)?;
    Ok(kept)
}

/// A vanished row and the marked row with user data that takes over its data (same game).
struct Heir {
    /// The vanished row: deleted once its data is given.
    old: i64,
    /// The row that stays.
    new: i64,
}

/// Pairs of a vanished row (not merged as a moved file) and a marked row with user data that are each other's only
/// twin. Ambiguous twins give no pair.
fn heirs_of(
    conn: &Connection,
    gone: &[Twin],
    moved: &HashMap<i64, i64>,
    with_data: &[String],
) -> Result<Vec<Heir>, LibraryError> {
    if with_data.is_empty() {
        return Ok(Vec::new());
    }
    let remaining: Vec<&Twin> = gone.iter().filter(|g| !moved.contains_key(&g.id)).collect();
    let stay = load_twins(conn, with_data)?;
    let mut pairs = Vec::new();
    for old in &remaining {
        let mut hits = stay.iter().filter(|new| old.same_game(new));
        let (Some(new), None) = (hits.next(), hits.next()) else {
            continue;
        };
        if remaining.iter().filter(|o| o.same_game(new)).count() == 1 {
            pairs.push(Heir {
                old: old.id,
                new: new.id,
            });
        }
    }
    Ok(pairs)
}

/// Carries the user data of row `old` to row `new` (same game): favourite if either has it, play counts added,
/// latest play date, the core kept for an arcade game if `new` has none, and the covers `new` does not have, unless
/// only one of the two is an arcade game: a cover belongs to the system it was searched in. `old` is deleted by the
/// caller (its other covers go with it). Saves and states live in files named after the game, not in the database.
fn give_data(tx: &Connection, old: i64, new: i64) -> Result<Vec<String>, LibraryError> {
    let other_system: bool = tx
        .prepare_cached(
            "SELECT o.system <> n.system AND ?3 IN (o.system, n.system) FROM game o, game n WHERE o.id = ?1 AND n.id = ?2",
        )
        .and_then(|mut stmt| stmt.query_row(params![old, new, ARCADE_ID], |r| r.get(0)))
        .optional()
        .map_err(db_error)?
        .unwrap_or(false);
    // Both rows have a cached cover of one kind: the staying row's is kept (below), so the file of the other one
    // loses its last row when `old` is deleted. Collected here, removed by the caller once the transaction is
    // committed.
    let orphans: Vec<String> = {
        let mut stmt = tx
            .prepare_cached(
                "SELECT o.path FROM cover o LEFT JOIN cover n
                     ON n.game = ?2 AND n.kind = o.kind AND n.state = 'cached'
                 WHERE o.game = ?1 AND o.state = 'cached' AND (?3 OR n.game IS NOT NULL)
                   AND o.path IS NOT NULL AND o.path IS NOT n.path",
            )
            .map_err(db_error)?;
        stmt.query_map(params![old, new, other_system], |r| r.get(0))
            .map_err(db_error)?
            .collect::<Result<_, _>>()
            .map_err(db_error)?
    };
    tx.execute(
        "UPDATE game SET
             favorite = MAX(favorite, (SELECT favorite FROM game WHERE id = ?1)),
             play_count = play_count + (SELECT play_count FROM game WHERE id = ?1),
             last_played_unix = CASE
                 WHEN last_played_unix IS NULL THEN (SELECT last_played_unix FROM game WHERE id = ?1)
                 WHEN (SELECT last_played_unix FROM game WHERE id = ?1) IS NULL THEN last_played_unix
                 ELSE MAX(last_played_unix, (SELECT last_played_unix FROM game WHERE id = ?1)) END
         WHERE id = ?2",
        params![old, new],
    )
    .map_err(db_error)?;
    tx.execute(
        "INSERT OR IGNORE INTO arcade_game (game, core) SELECT ?2, core FROM arcade_game WHERE game = ?1",
        params![old, new],
    )
    .map_err(db_error)?;
    if other_system {
        return Ok(orphans);
    }
    // A "missing" answer of the staying row gives way to a cached cover of the old one (a cached cover never does).
    tx.execute(
        "DELETE FROM cover WHERE game = ?2 AND state = 'missing'
         AND EXISTS (SELECT 1 FROM cover o WHERE o.game = ?1 AND o.kind = cover.kind AND o.state = 'cached')",
        params![old, new],
    )
    .map_err(db_error)?;
    tx.execute(
        "UPDATE OR IGNORE cover SET game = ?2 WHERE game = ?1",
        params![old, new],
    )
    .map_err(db_error)?;
    Ok(orphans)
}

/// Removes the cover files that no row points to any more, after the transaction that dropped their rows. Paths are
/// relative to `covers/` beside the database; anything else (absolute, `..`, links) is left alone. A failure is
/// only logged: a stray file costs a few Kio, a failed scan costs the user's patience.
fn remove_orphan_covers(conn: &Connection, orphans: &[String]) {
    let Some(root) = conn
        .path()
        .filter(|p| !p.is_empty())
        .and_then(|p| Path::new(p).parent().map(|d| d.join("covers")))
    else {
        return;
    };
    for rel in orphans {
        let relative = Path::new(rel);
        let plain = relative
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
        let in_use = conn
            .query_row("SELECT 1 FROM cover WHERE path = ?1", [rel], |_| Ok(()))
            .is_ok();
        if !plain || relative.as_os_str().is_empty() || in_use {
            continue;
        }
        let file = root.join(relative);
        if !fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_file()) {
            continue;
        }
        if let Err(e) = fs::remove_file(&file) {
            tracing::warn!("cannot remove the cover file {}: {e}", file.display());
        }
    }
}

/// Lifts the `scan_pending` marks at the end of a scan, except the ones of `keep` (rows of a killed scan that carry
/// user data and were not merged: the next scan must still see them to carry the data over). Callers run it in the
/// transaction that ends the scan, so a crash never leaves the marks half lifted.
fn lift_marks(conn: &Connection, keep: &[i64]) -> Result<(), LibraryError> {
    conn.execute(
        "UPDATE game SET scan_pending = NULL WHERE scan_pending IS NOT NULL",
        [],
    )
    .map_err(db_error)?;
    let mut remark = conn
        .prepare_cached("UPDATE game SET scan_pending = 1 WHERE id = ?1")
        .map_err(db_error)?;
    for id in keep {
        remark.execute([id]).map_err(db_error)?;
    }
    Ok(())
}

/// Rows of an earlier, killed scan that this scan may merge (see `select_candidates`).
#[derive(Default)]
struct Leftovers {
    /// Paths of rows without user data: candidates of the moved-file check, like the rows this scan stored.
    extra: Vec<String>,
    /// Paths of marked rows that carry user data: they stay and take over the data of their vanished twin.
    with_data: Vec<String>,
    /// Ids of every row marked at the start that carries user data (found or not): their mark survives a scan that
    /// ends without merging them (cancelled, or cautious).
    data_marks: Vec<i64>,
}

/// Sorts the rows marked at the start (and, in a cautious scan, every found row) into rows that can be absorbed
/// (no user data) and rows that must stay (a favourite, a play, a cover, a kept core). `has_gone`: without a vanished
/// row there is nothing to merge, only the marks to keep are computed.
fn select_candidates(
    conn: &Connection,
    existing: &HashMap<String, Existing>,
    seen: &HashSet<String>,
    marked_at_start: &HashSet<i64>,
    prudent: bool,
    has_gone: bool,
) -> Result<Leftovers, LibraryError> {
    let mut pristine = conn
        .prepare_cached(
            "SELECT 1 FROM game g WHERE id = ?1 AND favorite = 0 AND play_count = 0
             AND last_played_unix IS NULL AND NOT EXISTS (SELECT 1 FROM cover WHERE game = g.id)
             AND NOT EXISTS (SELECT 1 FROM arcade_game WHERE game = g.id)",
        )
        .map_err(db_error)?;
    let mut out = Leftovers::default();
    for (path, old) in existing {
        let marked = marked_at_start.contains(&old.id);
        let wanted = has_gone && seen.contains(path) && (prudent || marked);
        if !(marked || wanted) {
            continue;
        }
        let is_pristine = pristine.exists([old.id]).map_err(db_error)?;
        if marked && !is_pristine {
            out.data_marks.push(old.id);
        }
        if !wanted {
            continue;
        }
        if is_pristine {
            out.extra.push(path.clone());
        } else if marked && !prudent {
            out.with_data.push(path.clone());
        }
    }
    Ok(out)
}

/// Name of the "scan in progress" marker file of a 7.6: it is no longer written (8.0 marks the rows, `scan_pending`),
/// but one left behind by a 7.6 still makes the first scan cautious, then it is removed.
fn marker_path(conn: &Connection) -> Option<PathBuf> {
    let db = conn.path().filter(|p| !p.is_empty())?;
    let mut name = std::ffi::OsString::from(db);
    name.push(".scanning");
    Some(PathBuf::from(name))
}

/// `analyze_in` on the published catalog (tests, single files).
#[cfg(test)]
pub(crate) fn analyze(
    found: &Found,
    max: u64,
    cancel: &AtomicBool,
    discs: &DiscIndex,
) -> Result<Analysis, Failure> {
    analyze_in(catalog(), found, max, cancel, discs, Decode::Gated(None))
}

/// Every row a scan writes carries `scan_pending = 1` until the scan ends normally or is cancelled. Rows still
/// marked at the start belong to a scan killed between two batches: they may be the new side of a file moved by
/// hand whose old row is not merged yet, so they join the candidates of the moved-file check before the usual
/// purge. A marked row that carries user data takes the data of its unique vanished twin (merge, counted as
/// moved); when the scan is cancelled or cautious no merge happens, so such a row keeps its mark for the next scan
/// (rows without data are always unmarked). A `.scanning` file left by a 7.6 makes this scan cautious once (it
/// merges and never purges) and is removed only after a scan that ended normally, never after a cancelled or
/// failed one.
pub(crate) fn run(
    conn: &mut Connection,
    options: &ScanOptions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&ScanProgress),
) -> Result<ScanReport, LibraryError> {
    run_in(catalog(), conn, options, cancel, progress)
}

/// A row the scan leaves alone: its system is absent from the snapshot, or its id is in conflict (an official masked
/// by a definition of the same id, or whose definition is in error) and the active system of that id does not accept
/// its extension: the row belongs to the other half of the conflict, so it is neither purged nor reclassified.
fn is_frozen(cat: &Catalog, path: &str, old: &Existing) -> bool {
    row_is_frozen(cat, &old.system, path, old.entry.as_deref(), old.is_dir)
}

/// The predicate of [`is_frozen`], on the stored columns of a row: shared by the scan and by `Library::games`, which
/// hides the frozen rows (they stay in the base) so that the library never shows nor launches them with the core of
/// the definition (design v8.0 §0.9 point 11, ADR 0025 §13).
pub(crate) fn row_is_frozen(
    cat: &Catalog,
    system: &str,
    path: &str,
    entry: Option<&str>,
    is_dir: bool,
) -> bool {
    let Some(system) = cat.system(system) else {
        return true;
    };
    // A machine with CDs takes nothing outside its folder: such a row is the other half's, whatever its extension.
    let outside = || !is_below(path, &system.id);
    cat.is_conflicted(&system.id)
        && (!accepts_row(system, path, entry, is_dir)
            || (system.is_custom() && system.disc && outside()))
}

/// A folder of `path` is named `folder`.
fn is_below(path: &str, folder: &str) -> bool {
    let folders = Path::new(path).parent().map(Path::components);
    folders.is_some_and(|mut f| f.any(|c| c.as_os_str() == folder))
}

/// Whether `system` would have attributed the stored row (path, recorded zip entry, game folder) to itself, read
/// from the row alone, never from the disk: the test shared by the scan's frozen rows, the switch and « Oublier ses
/// jeux » (ADR 0025 §10, §13). A zip is judged by its entry, an unknown entry is not accepted; the arcade machine takes
/// any archive of its folder.
pub(crate) fn accepts_row(
    system: &SystemInfo,
    path: &str,
    entry: Option<&str>,
    is_dir: bool,
) -> bool {
    if is_dir {
        return system.folder_games;
    }
    if system.is_arcade() {
        return entry.is_none()
            && lower_ext(Path::new(path)).is_some_and(|e| is_archive_ext(&e))
            && is_below(path, &system.id);
    }
    let name = match lower_ext(Path::new(path)).as_deref() {
        Some(ext) if is_archive_ext(ext) => entry.map(Path::new),
        _ => Some(Path::new(path)),
    };
    name.and_then(lower_ext).is_some_and(|ext| {
        system
            .extensions
            .iter()
            .any(|e| e.eq_ignore_ascii_case(&ext))
    })
}

/// [`run`] on a given catalog snapshot (the public entry point captures the published one).
pub(crate) fn run_in(
    cat: &'static Catalog,
    conn: &mut Connection,
    options: &ScanOptions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&ScanProgress),
) -> Result<ScanReport, LibraryError> {
    let marker = marker_path(conn);
    let prudent = marker.as_deref().is_some_and(Path::exists);
    let mut marker_failed = false;
    let mut result = run_scan(cat, conn, options, cancel, progress, prudent);
    // Only a scan that ended normally removes the legacy file; a cancelled or failed one keeps it.
    if result.is_ok()
        && prudent
        && let Some(m) = &marker
        && let Err(e) = std::fs::remove_file(m)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(
            "cannot remove the scan marker {}: {e}; the next scan will be cautious",
            m.display()
        );
        marker_failed = true;
    }
    if let Ok(report) = &mut result {
        report.marker_failed = marker_failed;
    }
    result
}

fn run_scan(
    cat: &'static Catalog,
    conn: &mut Connection,
    options: &ScanOptions,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&ScanProgress),
    prudent: bool,
) -> Result<ScanReport, LibraryError> {
    let mut report = ScanReport {
        cautious: prudent,
        ..ScanReport::default()
    };
    clear_probes();
    let mut keep = Vec::new();
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    {
        let mut walk = Walk {
            cat,
            report: &mut report,
            keep: &mut keep,
            seen: &mut seen,
            found: &mut found,
        };
        for root in &options.roots {
            walk.root(root, options.max_depth, cancel)?;
        }
    }

    let mut existing = load_existing(conn)?;
    let arcade_files = arcade::split(cat, &existing, &mut found);
    keep_other_systems(cat, &existing, &mut found);
    resolve_media(cat, &mut found, &mut seen, &mut report);
    // Rows of a system absent from the snapshot (definition retired, in error or unreadable, official masked) are
    // neither modified nor purged, whatever the files say (ADR 0025 §13): they are out of this scan altogether.
    // Same for the rows of an id in conflict that the active system does not accept (see `is_frozen`).
    let frozen: HashSet<String> = existing
        .iter()
        .filter(|(path, old)| is_frozen(cat, path, old))
        .map(|(path, _)| path.clone())
        .collect();
    if !frozen.is_empty() {
        existing.retain(|path, _| !frozen.contains(path));
        found.retain(|f| !frozen.contains(&f.key));
        seen.retain(|key| !frozen.contains(key));
    }
    let discs = DiscIndex::load_in(cat, conn)?;
    let decode = Decode::Gated(options.decode_gate.as_deref());
    // Rows still marked now belong to a scan killed earlier: read before this scan's own batches mark theirs.
    let marked_at_start: HashSet<i64> = {
        let mut stmt = conn
            .prepare("SELECT id FROM game WHERE scan_pending = 1")
            .map_err(db_error)?;
        stmt.query_map([], |r| r.get(0))
            .map_err(db_error)?
            .collect::<Result<_, _>>()
            .map_err(db_error)?
    };
    // (row id, region key) of unchanged rows of a disc system whose region was never computed (v5 rows).
    let mut regions: Vec<(i64, &'static str)> = Vec::new();
    // (row id, flag) of unchanged `megacd` rows whose `needs_32x` was never computed (v6 rows) or is `false`
    // while the name rule says `true` (7.4 bases).
    let mut cd_32x: Vec<(i64, bool)> = Vec::new();
    let mut names = NameIndex::default();
    let mut state = ScanProgress::default();
    let mut last_emit: Option<Instant> = None;
    let mut pending: Vec<(usize, &Found, Analysis)> = Vec::new();
    // (scan order, path): sorted at the end, files rejected before hashing and after a DAT lookup mixed.
    let mut unclassified: Vec<(usize, PathBuf)> = Vec::new();
    let mut batch_start = Instant::now();
    let mut cancelled = false;
    let mut inserted: Vec<String> = Vec::new();
    for (index, f) in found.iter().enumerate() {
        if is_cancelled(cancel) {
            cancelled = true;
            break;
        }
        state.files_seen += 1;
        state.current = Some(f.path.clone());
        let old = existing.get(&f.key);
        if old.is_some_and(|o| {
            o.file_size == to_i64(f.file_size)
                && o.mtime == f.mtime
                && (o.media == f.media || zip_media_agrees(o, f))
                && pin_agrees(cat, o, f)
                && archive_agrees(cat, o, f, cancel)
        }) {
            report.unchanged += 1;
            if let Some(o) = old
                && o.region.is_none()
                && let Some(system) = cat.system(&o.system).filter(|s| s.disc)
            {
                let probe = f.media.first().map_or(f.path.as_path(), Path::new);
                if let Some(region) =
                    region_of_row(probe, &o.title, discs.get(&system.id), system.is_custom())
                {
                    regions.push((o.id, region.key()));
                }
            }
            if let Some(o) = old
                && o.needs_32x != Some(true)
                && o.system == CD_32X_SYSTEM
            {
                let probe = f.media.first().map_or(f.path.as_path(), Path::new);
                // A stored `false` (7.4 bases) was decided without the name rule: re-evaluate the name only,
                // the disc is not probed again. A stored `true` is never downgraded.
                let probed = o.needs_32x.is_none() && probe_32x(probe);
                let flag = needs_32x_of(&o.system, probed, &o.title, &stem_of(&f.path), &f.media);
                cd_32x.extend(
                    flag.filter(|flag| *flag || o.needs_32x.is_none())
                        .map(|flag| (o.id, flag)),
                );
            }
        } else {
            // No transaction is open here: a slow read never holds the write lock.
            let stored = old.filter(|o| o.same_file(f)).map(|o| o.system.as_str());
            let max = options.max_file_size;
            match analyze_stored(cat, f, max, cancel, &discs, decode, stored) {
                Ok(analysis) => {
                    if analysis.hashes.is_some() {
                        state.hashed += 1;
                    }
                    pending.push((index, f, analysis));
                }
                Err(Failure::Cancelled) => {
                    cancelled = true;
                    break;
                }
                Err(Failure::Unclassified | Failure::UnknownDisc) => {
                    unclassified.push((index, f.path.clone()));
                    // The folder of a machine with CDs never costs a stored game.
                    if old.is_none() || cd_machine(cat, &f.folders).is_none() {
                        seen.remove(&f.key);
                    }
                }
                Err(Failure::MixedArchive) => {
                    report.ignored_mixed_archives += 1;
                    seen.remove(&f.key);
                }
                Err(Failure::Empty) => {
                    report.ignored_empty += 1;
                    // Not seen: a row stored by an earlier scan is removed.
                    seen.remove(&f.key);
                }
                Err(Failure::ArchivedDisc(refusal)) => {
                    report
                        .errors
                        .push((f.path.clone(), refusal.message().to_owned()));
                }
                Err(Failure::Message(message)) => {
                    tracing::debug!("cannot scan {}: {message}", f.path.display());
                    report.errors.push((f.path.clone(), message));
                }
            }
        }
        if pending.len() >= BATCH || (!pending.is_empty() && batch_start.elapsed() >= BATCH_TIME) {
            inserted.extend(store_batch(
                cat,
                conn,
                &mut names,
                &existing,
                &mut pending,
                &mut state,
                &mut report,
                &mut unclassified,
            )?);
            batch_start = Instant::now();
        }
        if last_emit.is_none_or(|t| t.elapsed() >= PROGRESS_INTERVAL) {
            last_emit = Some(Instant::now());
            progress(&state);
        }
    }
    // Work done before a cancellation is kept: the next scan skips it as unchanged.
    inserted.extend(store_batch(
        cat,
        conn,
        &mut names,
        &existing,
        &mut pending,
        &mut state,
        &mut report,
        &mut unclassified,
    )?);
    // After the other systems: with or without this machine, they get the same rows in the same order.
    let mut arcade_games = arcade::Outcome::default();
    if !cancelled {
        let pass = arcade::Pass {
            options,
            cancel,
            existing: &existing,
            seen: &mut seen,
            state: &mut state,
            report: &mut report,
        };
        arcade_games = pass.run(conn, &arcade_files, progress)?;
        cancelled = arcade_games.cancelled;
        inserted.append(&mut arcade_games.inserted);
    }
    if !regions.is_empty() || !cd_32x.is_empty() {
        let tx = conn.transaction().map_err(db_error)?;
        for (id, region) in &regions {
            tx.execute(
                "UPDATE game SET region = ?2 WHERE id = ?1 AND region IS NULL",
                params![id, region],
            )
            .map_err(db_error)?;
        }
        for (id, flag) in &cd_32x {
            tx.execute(
                "UPDATE game SET needs_32x = ?2
                 WHERE id = ?1 AND (needs_32x IS NULL OR (needs_32x = 0 AND ?2 = 1))",
                params![id, flag],
            )
            .map_err(db_error)?;
        }
        tx.commit().map_err(db_error)?;
    }
    let cancelled = cancelled || is_cancelled(cancel);

    // `seen` is complete before the analysis (files that fail are only removed from it as they are reached), so
    // `gone` is exact even when the scan is cancelled. The moved-file check runs before the early return: the new
    // rows inserted by the batches already stored must not outlive their old row (the next scan would purge it
    // with its favourite, history and covers).
    let kept_rows = |path: &String| keep.iter().any(|k| Path::new(path).starts_with(k));
    let gone: Vec<Twin> = existing
        .iter()
        .filter(|(path, _)| !seen.contains(*path) && !kept_rows(path))
        .map(|(path, old)| Twin::of_existing(path, old))
        .collect();
    // Rows stored by this scan: the only ones counted in `report.added`.
    let own_ids: HashSet<i64> = load_twins(conn, &inserted)?.iter().map(|t| t.id).collect();
    // Rows of an interrupted scan (marked at the start, or any row after a 7.6 `.scanning` file) are candidates too,
    // but only the ones without user data: a merge deletes the fresh row without carrying its favourite, history
    // or covers. The marked ones that have data stay, and take over the data of their twin (see `heirs`).
    let Leftovers {
        extra,
        with_data,
        data_marks,
    } = select_candidates(
        conn,
        &existing,
        &seen,
        &marked_at_start,
        prudent,
        !gone.is_empty(),
    )?;
    inserted.extend(extra);
    let moved = if gone.is_empty() || inserted.is_empty() {
        HashMap::new()
    } else {
        let fresh = load_twins(conn, &inserted)?;
        merge_moved(conn, &gone, &fresh)?
    };
    report.moved = moved.len() as u64;
    // Only the rows this scan stored were counted as added: absorbing a row of the interrupted one changes nothing.
    let absorbed = moved.values().filter(|n| own_ids.contains(n)).count() as u64;
    report.added = report.added.saturating_sub(absorbed);
    if cancelled {
        // The twins of the rows kept marked are not merged: the next scan does it.
        let tx = conn.transaction().map_err(db_error)?;
        lift_marks(&tx, &data_marks)?;
        tx.commit().map_err(db_error)?;
        return Err(LibraryError::Cancelled);
    }

    // A marked row that carries user data is not absorbed, so the row of its vanished file must not be purged with
    // its own data: when they are each other's only twin, the old row's data goes to the row that stays.
    let heirs = heirs_of(conn, &gone, &moved, &with_data)?;
    let merged: HashSet<i64> = heirs.iter().map(|h| h.old).collect();
    let tx = conn.transaction().map_err(db_error)?;
    let mut orphan_covers: Vec<String> = Vec::new();
    for heir in &heirs {
        orphan_covers.extend(give_data(&tx, heir.old, heir.new)?);
    }
    // Disks that were games of their own before they were grouped (a machine with CDs added, the box « computer » ticked,
    // an official computer whose disks a machine of 8.5 kept apart): disk => first disk.
    let grouped: HashMap<&String, &String> = found
        .iter()
        .filter(|f| {
            !is_playlist(f)
                && (cd_machine(cat, &f.folders).is_some()
                    || lower_ext(&f.path).is_some_and(|e| groups_disks(cat, &e, &f.folders)))
        })
        .flat_map(|f| f.media.iter().skip(1).map(move |disc| (disc, &f.key)))
        .collect();
    for (path, old) in existing.iter().filter(|_| !prudent) {
        if seen.contains(path) || kept_rows(path) || moved.contains_key(&old.id) {
            continue;
        }
        let mut given = merged.contains(&old.id);
        if !given && let Some(first) = grouped.get(path) {
            let first = load_twins(&tx, std::slice::from_ref(*first))?;
            // The first disk could not be listed: this row stays, and joins it at the scan that lists it.
            let Some(first) = first.first() else {
                continue;
            };
            orphan_covers.extend(give_data(&tx, old.id, first.id)?);
            given = true;
        }
        let deleted = tx
            .execute("DELETE FROM game WHERE id = ?1", [old.id])
            .map_err(db_error)? as u64;
        // A row whose data went to its twin is a move, not a removal.
        if given {
            report.moved += deleted;
        } else {
            report.removed += deleted;
        }
    }
    arcade::store_checks(&tx, &arcade_games)?;
    // Same transaction as the purge: the scan has reached its end. A cautious scan merged nothing: the rows with
    // data keep their mark for the next one.
    lift_marks(&tx, if prudent { &data_marks } else { &[] })?;
    tx.commit().map_err(db_error)?;
    remove_orphan_covers(conn, &orphan_covers);
    unclassified.sort_by_key(|(index, _)| *index);
    report.unclassified = unclassified.len() as u64;
    report.unclassified_paths = unclassified
        .into_iter()
        .take(MAX_UNCLASSIFIED_PATHS)
        .map(|(_, path)| path)
        .collect();
    state.current = None;
    progress(&state);
    Ok(report)
}

#[cfg(test)]
mod custom_tests;
#[cfg(test)]
mod no_sha1_tests;

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::*;
    use crate::archive::entry_file_name;

    #[test]
    fn entry_names() {
        assert_eq!(
            entry_file_name(b"dir/sub/Game.gb").as_deref(),
            Some("Game.gb")
        );
        assert_eq!(
            entry_file_name(b"..\\..\\evil.gb").as_deref(),
            Some("evil.gb")
        );
        assert_eq!(entry_file_name(b"/abs/x.nes").as_deref(), Some("x.nes"));
        assert_eq!(entry_file_name(b"a\x01b.gb").as_deref(), Some("a_b.gb"));
        assert_eq!(entry_file_name(b"dir/.."), None);
        assert_eq!(entry_file_name(b"dir/"), None);
        assert_eq!(entry_file_name(&[b'a'; 300]), None);
    }

    #[cfg(unix)]
    #[test]
    fn fifo_is_not_opened_as_a_rom() {
        let tmp = tempfile::tempdir().unwrap();
        let fifo = tmp.path().join("swapped.gb");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|s| s.success());
        if !made {
            eprintln!("mkfifo unavailable: skipped");
            return;
        }
        // Without O_NONBLOCK this open would wait for a writer forever.
        assert_eq!(
            open_regular(&fifo).unwrap_err().to_string(),
            "not a regular file"
        );
        let file = tmp.path().join("ok.gb");
        fs::write(&file, b"x").unwrap();
        assert!(open_regular(&file).is_ok());
    }

    #[test]
    fn cancellation_stops_a_hash_in_progress() {
        /// An endless file whose first read is the moment the user presses "cancel".
        struct Endless<'c> {
            cancel: &'c AtomicBool,
            reads: usize,
        }
        impl Read for Endless<'_> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.reads += 1;
                self.cancel.store(true, Ordering::Relaxed);
                buf.fill(0);
                Ok(buf.len())
            }
        }
        let cancel = AtomicBool::new(false);
        let mut inner = Endless {
            cancel: &cancel,
            reads: 0,
        };
        let reader = CancelRead {
            inner: &mut inner,
            cancel: &cancel,
        };
        assert!(hash_reader(reader, MAX_HASH_SIZE, None, MAX_HASH_SIZE).is_err());
        assert_eq!(inner.reads, 1);

        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("big.gb");
        fs::write(&path, vec![0u8; 1 << 20]).unwrap();
        let found = Found {
            key: path.to_str().unwrap().to_owned(),
            path,
            folders: Vec::new(),
            file_size: 1 << 20,
            mtime: 0,
            media: Vec::new(),
            is_dir: false,
        };
        let cancel = AtomicBool::new(true);
        assert!(matches!(
            analyze(&found, MAX_HASH_SIZE, &cancel, &DiscIndex::default()),
            Err(Failure::Cancelled)
        ));
        assert!(
            analyze(
                &found,
                MAX_HASH_SIZE,
                &AtomicBool::new(false),
                &DiscIndex::default()
            )
            .is_ok()
        );
    }

    #[test]
    fn folder_rule() {
        let pinned = |ext: &str, folders: &[&str]| match rule_of(attribute(
            ext,
            &folders.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        )) {
            Ok(Rule::Identify { candidates, pinned }) => (candidates[0].id.clone(), pinned),
            _ => panic!("{ext}"),
        };
        assert_eq!(pinned("gb", &["roms", "gb"]), ("gb".into(), true));
        assert!(!pinned("gb", &["roms"]).1);
        // A folder naming a system that does not accept the extension does not pin.
        assert_eq!(pinned("sfc", &["gb"]), ("snes".into(), false));
    }

    #[test]
    fn root_spelling_is_normalized() {
        let canonical: PathBuf = ["base", "gb", "roms"].iter().collect();
        for spelling in ["base/gb/roms", "base/./gb/roms/", "base//gb/roms"] {
            assert_eq!(
                normalize_root(Path::new(spelling)).to_str(),
                canonical.to_str(),
                "{spelling}"
            );
        }
    }

    mod megacd {
        use super::*;
        use crate::{Game, Library};

        pub(super) fn write(path: &Path, data: &[u8]) {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }

        fn sector0(region: u8) -> Vec<u8> {
            let mut s = vec![0u8; 2048];
            s[..16].copy_from_slice(b"SEGADISCSYSTEM  ");
            s[0x20B] = region;
            s
        }

        /// A MODE1/2352 data track: sector 0 with its sync and header, then `extra` zero bytes.
        fn raw_track(region: u8, extra: usize) -> Vec<u8> {
            let mut s = vec![0x00u8];
            s.extend([0xFF; 10]);
            s.extend([0x00, 0x00, 0x02, 0x00, 0x01]);
            s.extend(sector0(region));
            s.resize(2352 + extra, 0);
            s
        }

        fn cartridge() -> Vec<u8> {
            let mut rom: Vec<u8> = (0..8192u32).map(|i| (i * 13 % 251) as u8).collect();
            rom[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
            rom
        }

        /// Stored (uncompressed) zip of `entries`.
        pub(super) fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
            let mut out = Vec::new();
            let mut central = Vec::new();
            for (name, data) in entries {
                let offset = out.len() as u32;
                let mut common = Vec::new();
                for v in [20u16, 0, 0, 0, 0] {
                    common.extend_from_slice(&v.to_le_bytes());
                }
                common.extend_from_slice(&crc32fast::hash(data).to_le_bytes());
                common.extend_from_slice(&(data.len() as u32).to_le_bytes());
                common.extend_from_slice(&(data.len() as u32).to_le_bytes());
                common.extend_from_slice(&(name.len() as u16).to_le_bytes());
                common.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
                out.extend_from_slice(&common);
                out.extend_from_slice(name.as_bytes());
                out.extend_from_slice(data);
                central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
                central.extend_from_slice(&20u16.to_le_bytes());
                central.extend_from_slice(&common);
                // Comment length, disk number, internal and external attributes.
                central.extend_from_slice(&[0u8; 10]);
                central.extend_from_slice(&offset.to_le_bytes());
                central.extend_from_slice(name.as_bytes());
            }
            let cd = out.len() as u32;
            out.extend_from_slice(&central);
            out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
            out.extend_from_slice(&[0u8; 4]);
            out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            out.extend_from_slice(&(central.len() as u32).to_le_bytes());
            out.extend_from_slice(&cd.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out
        }

        pub(super) fn scan(lib: &mut Library, root: &Path) -> (ScanReport, ScanProgress) {
            let mut last = ScanProgress::default();
            let opts = ScanOptions {
                roots: vec![root.to_path_buf()],
                ..Default::default()
            };
            let report = lib
                .scan(&opts, &AtomicBool::new(false), &mut |p| {
                    last = p.clone();
                })
                .unwrap();
            (report, last)
        }

        pub(super) fn names(games: &[Game]) -> Vec<(String, String)> {
            let mut v: Vec<_> = games
                .iter()
                .map(|g| {
                    (
                        g.system.clone(),
                        g.path.file_name().unwrap().to_string_lossy().into_owned(),
                    )
                })
                .collect();
            v.sort();
            v
        }

        pub(super) fn has_error(report: &ScanReport, file: &str, needle: &str) -> bool {
            report
                .errors
                .iter()
                .any(|(p, m)| p.file_name().is_some_and(|n| n == file) && m.contains(needle))
        }

        #[test]
        fn cue_with_bin_tracks_is_one_unhashed_game() {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("roms/megacd/Dune (Europe)");
            write(
                &dir.join("Dune (Europe) (Track 01).bin"),
                &raw_track(0x64, 4096),
            );
            write(&dir.join("Dune (Europe) (Track 02).bin"), &[1u8; 4096]);
            write(&dir.join("Dune (Europe) (Track 03).bin"), &[2u8; 4096]);
            write(
                &dir.join("Dune (Europe).cue"),
                b"FILE \"Dune (Europe) (Track 01).bin\" BINARY\r\n  TRACK 01 MODE1/2352\r\n\
                  FILE \"Dune (Europe) (Track 02).bin\" BINARY\r\n  TRACK 02 AUDIO\r\n\
                  FILE \"Dune (Europe) (Track 03).bin\" BINARY\r\n  TRACK 03 AUDIO\r\n",
            );
            let mut lib = Library::open_in_memory().unwrap();
            let (report, progress) = scan(&mut lib, &tmp.path().join("roms"));
            assert!(report.errors.is_empty(), "{report:?}");
            let games = lib.games().unwrap();
            assert_eq!(
                names(&games),
                [("megacd".to_owned(), "Dune (Europe).cue".to_owned())]
            );
            let g = &games[0];
            assert_eq!((g.sha1, g.crc32), (None, None));
            assert_eq!(g.title, "Dune (Europe)");
            assert!(g.media.is_empty());
            assert_eq!(progress.hashed, 0);
            let (again, _) = scan(&mut lib, &tmp.path().join("roms"));
            assert_eq!((again.unchanged, again.added, again.removed), (1, 0, 0));
        }

        #[test]
        fn cue_iso_wav_like_240p_outside_a_megacd_folder() {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("roms/240p");
            write(&dir.join("240p_SegaCD_USA.iso"), &sector0(0x7A));
            write(&dir.join("240p_SegaCD_Track-02.wav"), &[0u8; 512]);
            write(&dir.join("240p_SegaCD_Track-03.wav"), &[0u8; 512]);
            write(
                &dir.join("240pSuite_USA.cue"),
                b"FILE \"240p_SegaCD_USA.iso\" BINARY\n  TRACK 01 MODE1/2048\n    INDEX 01 00:00:00\n    POSTGAP 00:02:00\n\
                  FILE \"240p_SegaCD_Track-02.wav\" WAVE\n  TRACK 02 AUDIO\n    PREGAP 00:02:00\n    INDEX 01 00:00:00\n\
                  FILE \"240p_SegaCD_Track-03.wav\" WAVE\n  TRACK 03 AUDIO\n    INDEX 01 00:00:00\n",
            );
            let mut lib = Library::open_in_memory().unwrap();
            let (report, _) = scan(&mut lib, &tmp.path().join("roms"));
            assert!(report.errors.is_empty(), "{report:?}");
            assert_eq!(
                names(&lib.games().unwrap()),
                [("megacd".to_owned(), "240pSuite_USA.cue".to_owned())]
            );
        }

        #[test]
        fn orphan_sega_cd_bin_is_ignored_and_cartridges_are_unchanged() {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("roms");
            write(&root.join("Lost Track 01.bin"), &raw_track(0xA1, 0));
            write(&root.join("megadrive/Sonic.bin"), &cartridge());
            write(&root.join("Other.md"), &cartridge()[..4096]);
            let mut lib = Library::open_in_memory().unwrap();
            let (report, _) = scan(&mut lib, &root);
            assert!(
                has_error(&report, "Lost Track 01.bin", "CD track without a .cue file"),
                "{report:?}"
            );
            let games = lib.games().unwrap();
            assert_eq!(
                names(&games),
                [
                    ("megadrive".to_owned(), "Other.md".to_owned()),
                    ("megadrive".to_owned(), "Sonic.bin".to_owned()),
                ]
            );
            assert!(games.iter().all(|g| g.sha1.is_some()));
        }

        #[test]
        fn secondary_track_without_cue_is_not_a_game() {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("roms");
            write(&root.join("Game (Track 1).bin"), &raw_track(0x64, 0));
            write(&root.join("Game (Track 2).bin"), &[3u8; 2352]);
            let mut lib = Library::open_in_memory().unwrap();
            let (report, _) = scan(&mut lib, &root);
            assert!(names(&lib.games().unwrap()).is_empty(), "{report:?}");
            write(
                &root.join("Game.cue"),
                b"FILE \"Game (Track 1).bin\" BINARY\nFILE \"Game (Track 2).bin\" BINARY\n",
            );
            scan(&mut lib, &root);
            assert_eq!(
                names(&lib.games().unwrap()),
                [("megacd".to_owned(), "Game.cue".to_owned())]
            );
        }

        #[test]
        fn big_headerless_bin_is_unclassified_and_not_hashed() {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("roms");
            write(&root.join("Big.bin"), &vec![7u8; 9 * 1024 * 1024]);
            let mut md = vec![0u8; 0x200];
            md[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
            write(&root.join("Sonic.bin"), &md);
            let mut lib = Library::open_in_memory().unwrap();
            let (report, _) = scan(&mut lib, &root);
            assert_eq!(report.unclassified, 1, "{report:?}");
            assert_eq!(names(&lib.games().unwrap()).len(), 1);
        }

        #[test]
        fn each_bin_is_probed_once_per_scan() {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("roms");
            let mut md = vec![0u8; 0x200];
            md[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
            write(&root.join("Sonic.bin"), &md);
            let mut lib = Library::open_in_memory().unwrap();
            scan(&mut lib, &root);
            assert_eq!(PROBE_READS.with(|c| c.get()), 1);
            // Unchanged rescan goes through the old-row check: still one read.
            PROBE_READS.with(|c| c.set(0));
            scan(&mut lib, &root);
            assert_eq!(PROBE_READS.with(|c| c.get()), 1);
        }

        #[test]
        fn headerless_iso_and_cue_need_the_megacd_folder() {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("roms");
            write(&root.join("pc/Linux.iso"), &[0x20u8; 4096]);
            write(&root.join("pc/Audio.cue"), b"FILE \"a.wav\" WAVE\n");
            write(&root.join("pc/a.wav"), &[0u8; 64]);
            write(&root.join("megacd/Odd.iso"), &[0x20u8; 4096]);
            write(&root.join("megacd/Odd.cue"), b"FILE \"gone.bin\" BINARY\n");
            write(&root.join("any/Game.chd"), b"MComprHD");
            write(&root.join("any/Real (Japan).iso"), &sector0(0xA1));
            let mut lib = Library::open_in_memory().unwrap();
            let (report, _) = scan(&mut lib, &root);
            assert!(report.errors.is_empty(), "{report:?}");
            assert_eq!(report.ignored_empty, 0);
            // Design v4.0 §10 #7: outside a system folder a `.chd` (never read), a headerless `.iso` or a `.cue`
            // is unclassified, no longer silently ignored or listed.
            assert_eq!(report.unclassified, 3, "{report:?}");
            assert!(
                report
                    .unclassified_paths
                    .iter()
                    .any(|p| p.ends_with("Game.chd"))
            );
            assert_eq!(
                names(&lib.games().unwrap()),
                [
                    ("megacd".to_owned(), "Odd.cue".to_owned()),
                    ("megacd".to_owned(), "Odd.iso".to_owned()),
                    ("megacd".to_owned(), "Real (Japan).iso".to_owned()),
                ]
            );
        }

        #[test]
        fn unreadable_cue_is_reported_and_stays_listed_in_its_folder() {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("roms");
            write(&root.join("megacd/Big.cue"), &vec![b' '; 64 * 1024 + 1]);
            // Outside a folder nothing classifies it (no header to probe): reported, unclassified.
            write(&root.join("Lost.cue"), &vec![b' '; 64 * 1024 + 1]);
            let mut lib = Library::open_in_memory().unwrap();
            let (report, _) = scan(&mut lib, &root);
            assert_eq!(report.errors.len(), 2, "{report:?}");
            assert_eq!(
                names(&lib.games().unwrap()),
                [("megacd".to_owned(), "Big.cue".to_owned())]
            );
            assert_eq!(report.unclassified, 1);
        }

        #[test]
        fn hostile_cue_never_hides_files_outside_its_folder() {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("roms");
            write(&root.join("megadrive/Sonic.bin"), &cartridge());
            write(
                &root.join("megacd/x/Evil.cue"),
                b"FILE \"../../megadrive/Sonic.bin\" BINARY\nFILE \"/etc/passwd\" BINARY\n",
            );
            let mut lib = Library::open_in_memory().unwrap();
            scan(&mut lib, &root);
            assert_eq!(
                names(&lib.games().unwrap()),
                [
                    ("megacd".to_owned(), "Evil.cue".to_owned()),
                    ("megadrive".to_owned(), "Sonic.bin".to_owned()),
                ]
            );
        }

        #[test]
        fn zipped_discs_of_an_unknown_console_are_not_listed() {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("roms");
            // The `.bin` comes first: the refusal must not depend on entry order.
            write(
                &root.join("Disc.zip"),
                &zip_of(&[
                    ("Disc (Track 1).bin", &raw_track(0x64, 0)),
                    ("Disc.cue", b"FILE \"Disc (Track 1).bin\" BINARY\n"),
                ]),
            );
            write(
                &root.join("Iso.zip"),
                &zip_of(&[("Iso.iso", &sector0(0x64))]),
            );
            write(
                &root.join("Cart.zip"),
                &zip_of(&[("Cart.md", &cartridge())]),
            );
            let mut lib = Library::open_in_memory().unwrap();
            let (report, _) = scan(&mut lib, &root);
            // No folder and no DAT: the console is not known (design v8.1 §9.3.2).
            assert_eq!(
                (report.unclassified, report.errors.len()),
                (2, 0),
                "{report:?}"
            );
            assert_eq!(
                names(&lib.games().unwrap()),
                [("megadrive".to_owned(), "Cart.zip".to_owned())]
            );
        }

        #[test]
        fn large_track_is_never_read() {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("roms/megacd");
            write(&dir.join("Big (Track 1).bin"), &raw_track(0x64, 0));
            // Sparse 600 MiB audio track: hidden by the cue, so neither hashed nor probed.
            let big = dir.join("Big (Track 2).bin");
            fs::File::create(&big)
                .unwrap()
                .set_len(600 * 1024 * 1024)
                .unwrap();
            write(
                &dir.join("Big.cue"),
                b"FILE \"Big (Track 1).bin\" BINARY\nFILE \"Big (Track 2).bin\" BINARY\n",
            );
            let mut lib = Library::open_in_memory().unwrap();
            let start = Instant::now();
            let (_, progress) = scan(&mut lib, &tmp.path().join("roms"));
            assert_eq!(progress.hashed, 0);
            assert!(start.elapsed() < Duration::from_secs(5));
            assert_eq!(names(&lib.games().unwrap()).len(), 1);
        }

        /// The data track is read whole only when the Redump DAT lists its size (and it is under the hash limit):
        /// a set cancel flag makes any such read fail, so `Ok` proves that nothing past the probe was read.
        #[test]
        fn track_crc_only_when_the_size_is_listed() {
            let tmp = tempfile::tempdir().unwrap();
            let track = tmp.path().join("Big (Track 1).bin");
            write(&track, &raw_track(0x64, 0));
            let size = 32 * 1024 * 1024;
            fs::OpenOptions::new()
                .write(true)
                .open(&track)
                .unwrap()
                .set_len(size)
                .unwrap();
            let cue = tmp.path().join("Big.cue");
            write(&cue, b"FILE \"Big (Track 1).bin\" BINARY\n");
            let cancel = AtomicBool::new(true);
            let index_with = |sizes: &[u64]| {
                let mut lib = Library::open_in_memory().unwrap();
                let dat = crate::Dat {
                    name: "Sega - Mega-CD - Sega CD".into(),
                    version: None,
                    entries: sizes
                        .iter()
                        .map(|&size| crate::DatEntry {
                            game: format!("G{size} (Japan)"),
                            rom_name: "t.bin".into(),
                            size,
                            crc32: 1,
                            sha1: None,
                            serial: None,
                            region: Some("Japan".into()),
                        })
                        .collect(),
                };
                lib.import_dat_source("megacd", crate::DatSource::Redump, &dat, None)
                    .unwrap();
                DiscIndex::load(&lib.conn).unwrap()
            };
            let absent = index_with(&[2352, size + 1]);
            let (matched, region) = disc_facts(
                &cue,
                "cue",
                "Big",
                absent.get("megacd"),
                Some(MAX_HASH_SIZE),
                &cancel,
            )
            .ok()
            .unwrap();
            assert_eq!((matched, region), (None, Some(DiscRegion::Europe)));
            let listed = index_with(&[size]);
            assert!(matches!(
                disc_facts(
                    &cue,
                    "cue",
                    "Big",
                    listed.get("megacd"),
                    Some(MAX_HASH_SIZE),
                    &cancel
                ),
                Err(Failure::Cancelled)
            ));
            // Above the hash limit: never read either.
            assert!(
                disc_facts(
                    &cue,
                    "cue",
                    "Big",
                    listed.get("megacd"),
                    Some(size - 1),
                    &cancel
                )
                .is_ok()
            );
            // Listed and read: no CRC match, so the name decides (none here).
            let (matched, _) = disc_facts(
                &cue,
                "cue",
                "Big",
                listed.get("megacd"),
                Some(MAX_HASH_SIZE),
                &AtomicBool::new(false),
            )
            .ok()
            .unwrap();
            assert_eq!(matched, None);
        }

        #[cfg(any(windows, target_os = "macos"))]
        #[test]
        fn cue_names_match_tracks_case_insensitively() {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("roms/megacd");
            write(&dir.join("game (track 1).bin"), &raw_track(0x64, 0));
            write(
                &dir.join("Game.cue"),
                b"FILE \"GAME (TRACK 1).BIN\" BINARY\n",
            );
            let mut lib = Library::open_in_memory().unwrap();
            let (report, _) = scan(&mut lib, &tmp.path().join("roms"));
            assert!(report.errors.is_empty(), "{report:?}");
            assert_eq!(names(&lib.games().unwrap()).len(), 1);
        }
    }

    /// PlayStation and 3DO (design v7.0 §3.4).
    mod cd_32x {
        use super::megacd::{scan, write};
        use super::*;
        use crate::Library;
        use crate::disc::fixtures::{sega_cd_user, to_raw};

        const SIG_AT: usize = 45 * 2048 + 1198;

        fn cue_disc(dir: &Path, stem: &str, signature: bool) {
            let track = format!("{stem} (Track 1).bin");
            write(
                &dir.join(&track),
                &to_raw(&sega_cd_user(signature.then_some(SIG_AT)), 1),
            );
            write(
                &dir.join(format!("{stem}.cue")),
                format!("FILE \"{track}\" BINARY\n  TRACK 01 MODE1/2352\n").as_bytes(),
            );
        }

        fn flags(lib: &Library) -> Vec<(String, bool, usize)> {
            let mut v: Vec<_> = lib
                .games()
                .unwrap()
                .iter()
                .map(|g| {
                    (
                        g.path.file_name().unwrap().to_string_lossy().into_owned(),
                        g.needs_32x,
                        g.media.len(),
                    )
                })
                .collect();
            v.sort();
            v
        }

        #[test]
        fn cd_32x_discs_are_flagged_and_never_grouped_with_the_sega_cd_disc() {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("roms");
            let dir = root.join("megacd");
            // Same box, two editions: disc 1 is a plain Sega CD, disc 2 the 32X CD (one folder, as a user may do).
            cue_disc(
                &dir,
                "Fahrenheit (USA) (Disc 1) (Key Disc) (Sega CD)",
                false,
            );
            cue_disc(&dir, "Fahrenheit (USA) (Disc 2) (32X CD)", true);
            // Signature only (no tag), tag only (`.chd`, never read), neither.
            write(&dir.join("Probe Only.iso"), &sega_cd_user(Some(SIG_AT)));
            write(&dir.join("Night Trap (USA) (Sega CD 32X).chd"), b"not read");
            cue_disc(&dir, "Fahrenheit (Europe)", false);
            let mut lib = Library::open_in_memory().unwrap();
            scan(&mut lib, &root);
            let want = [
                ("Fahrenheit (Europe).cue".to_owned(), false, 0),
                (
                    "Fahrenheit (USA) (Disc 1) (Key Disc) (Sega CD).cue".to_owned(),
                    false,
                    0,
                ),
                ("Fahrenheit (USA) (Disc 2) (32X CD).cue".to_owned(), true, 0),
                ("Night Trap (USA) (Sega CD 32X).chd".to_owned(), true, 0),
                ("Probe Only.iso".to_owned(), true, 0),
            ];
            assert_eq!(flags(&lib), want);
            assert!(lib.games().unwrap().iter().all(|g| g.system == "megacd"));

            // A v6 row (flag never computed) left unchanged by the scan gets it; a stored flag is kept.
            lib.conn
                .execute("UPDATE game SET needs_32x = NULL", [])
                .unwrap();
            let (report, _) = scan(&mut lib, &root);
            assert_eq!(report.unchanged, 5);
            assert_eq!(flags(&lib), want);
            let nulls: i64 = lib
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM game WHERE needs_32x IS NULL",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(nulls, 0);
        }

        #[test]
        fn stored_false_is_reevaluated_by_name_without_probing() {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("roms");
            let dir = root.join("megacd");
            write(&dir.join("Night Trap (USA) (Sega CD 32X).chd"), b"not read");
            write(&dir.join("Plain (Europe).chd"), b"not read");
            // Probes true by content, but its name carries no tag: a stored `false` must not be touched.
            write(&dir.join("Probe Only.iso"), &sega_cd_user(Some(SIG_AT)));
            let mut lib = Library::open_in_memory().unwrap();
            scan(&mut lib, &root);
            // A 7.4 row: the flag was stored as 0 before the name rule existed.
            lib.conn
                .execute("UPDATE game SET needs_32x = 0", [])
                .unwrap();
            let (report, _) = scan(&mut lib, &root);
            assert_eq!(report.unchanged, 3);
            assert_eq!(
                flags(&lib),
                [
                    ("Night Trap (USA) (Sega CD 32X).chd".to_owned(), true, 0),
                    ("Plain (Europe).chd".to_owned(), false, 0),
                    ("Probe Only.iso".to_owned(), false, 0),
                ]
            );
            // A stored `true` is kept.
            lib.conn
                .execute("UPDATE game SET needs_32x = 1", [])
                .unwrap();
            scan(&mut lib, &root);
            assert!(flags(&lib).iter().all(|(_, flag, _)| *flag));
        }

        #[test]
        fn games_of_other_systems_have_no_32x_flag() {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path().join("roms");
            // A `32X CD` tag outside `megacd` means nothing.
            write(&root.join("gb/Odd (32X CD).gb"), &[0u8; 512]);
            let mut lib = Library::open_in_memory().unwrap();
            scan(&mut lib, &root);
            assert_eq!(flags(&lib), [("Odd (32X CD).gb".to_owned(), false, 0)]);
            let stored: Option<i64> = lib
                .conn
                .query_row("SELECT needs_32x FROM game", [], |r| r.get(0))
                .unwrap();
            assert_eq!(stored, None);
        }
    }

    mod ps_3do {
        use super::megacd::{has_error, names, scan, write, zip_of};
        use super::*;
        use crate::disc::fixtures::{opera_sector0, psx_iso, to_raw};
        use crate::{DatEntry, DatSource, Library};

        const CNF: &[u8] = b"BOOT = cdrom:\\SLES_000.32;1\r\n";
        const EUROPE: &str = "Sony Computer Entertainment Euro pe";

        fn psx_track() -> Vec<u8> {
            to_raw(&psx_iso(Some(EUROPE), Some(CNF)), 2)
        }

        fn opera_iso() -> Vec<u8> {
            let mut iso = opera_sector0();
            iso.resize(8 * 2048, 0x11);
            iso
        }

        fn cue(track: &str) -> Vec<u8> {
            format!("FILE \"{track}\" BINARY\n  TRACK 01 MODE2/2352\n").into_bytes()
        }

        fn entry(game: &str, size: u64, crc32: u32, serial: Option<&str>) -> DatEntry {
            DatEntry {
                game: game.into(),
                rom_name: format!("{game} (Track 01).bin"),
                size,
                crc32,
                sha1: None,
                serial: serial.map(str::to_owned),
                region: None,
            }
        }

        fn import(lib: &mut Library, system: &str, entries: Vec<DatEntry>) {
            let dat = crate::Dat {
                name: system.into(),
                version: None,
                entries,
            };
            lib.import_dat_source(system, DatSource::Redump, &dat, None)
                .unwrap();
        }

        fn game<'g>(games: &'g [crate::Game], file: &str) -> &'g crate::Game {
            games
                .iter()
                .find(|g| g.path.file_name().is_some_and(|n| n == file))
                .unwrap_or_else(|| panic!("{file} missing"))
        }

        #[test]
        fn psx_cue_outside_a_folder_is_identified_by_serial() {
            let tmp = tempfile::tempdir().unwrap();
            let dir = tmp.path().join("roms/misc");
            write(&dir.join("GTA (Track 01).bin"), &psx_track());
            write(&dir.join("GTA.cue"), &cue("GTA (Track 01).bin"));
            let mut lib = Library::open_in_memory().unwrap();
            // The DAT lists the track size: a PlayStation track is still never read whole.
            let size = psx_track().len() as u64;
            import(
                &mut lib,
                "psx",
                vec![entry(
                    "Grand Theft Auto (Europe)",
                    size,
                    0xDEAD_BEEF,
                    Some("SLES-00032"),
                )],
            );
            let (report, progress) = scan(&mut lib, &tmp.path().join("roms"));
            assert!(report.errors.is_empty(), "{report:?}");
            assert_eq!(progress.hashed, 0);
            let games = lib.games().unwrap();
            assert_eq!(names(&games), [("psx".to_owned(), "GTA.cue".to_owned())]);
            let g = game(&games, "GTA.cue");
            assert_eq!(g.title, "Grand Theft Auto (Europe)");
            assert_eq!(g.identification, Identification::Serial);
            assert_eq!(g.region, Some(DiscRegion::Europe));
            assert_eq!(report.hidden_tracks, 1);
            // A second scan keeps everything as it is.
            scan(&mut lib, &tmp.path().join("roms"));
            assert_eq!(lib.games().unwrap(), games);
        }

        #[test]
        fn psx_never_crc_and_3do_bound() {
            let psx = crate::system("psx").unwrap();
            let tdo = crate::system("3do").unwrap();
            let cd = crate::system("megacd").unwrap();
            assert_eq!(crc_limit(psx, MAX_HASH_SIZE), None);
            assert_eq!(crc_limit(tdo, MAX_HASH_SIZE), Some(800 * 1024 * 1024));
            assert_eq!(crc_limit(tdo, 1000), Some(1000));
            assert_eq!(crc_limit(cd, MAX_HASH_SIZE), Some(MAX_HASH_SIZE));
            // A PlayStation disc whose track size is listed: a set cancel flag would fail any whole read.
            let tmp = tempfile::tempdir().unwrap();
            let track = tmp.path().join("t.bin");
            write(&track, &psx_track());
            let mut lib = Library::open_in_memory().unwrap();
            let size = psx_track().len() as u64;
            import(&mut lib, "psx", vec![entry("X (Europe)", size, 1, None)]);
            let index = DiscIndex::load(&lib.conn).unwrap();
            let cancel = AtomicBool::new(true);
            assert!(
                disc_facts(
                    &track,
                    "bin",
                    "t",
                    index.get("psx"),
                    crc_limit(psx, MAX_HASH_SIZE),
                    &cancel
                )
                .is_ok()
            );
        }

        #[test]
        fn the_track_of_a_machine_with_cds_can_be_cancelled_while_it_is_read() {
            let tmp = tempfile::tempdir().unwrap();
            let data = vec![7u8; 3 * 2352];
            write(&tmp.path().join("t.bin"), &data);
            let text = b"FILE \"t.bin\" BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n\
                         TRACK 02 MODE1/2352\nINDEX 01 00:00:01\n";
            let cue = tmp.path().join("G.cue");
            write(&cue, text);
            let mut lib = Library::open_in_memory().unwrap();
            let slice = &data[2352..];
            let crc = crc32fast::hash(slice);
            let listed = entry("Real (Japan)", slice.len() as u64, crc, None);
            // The set of any system will do.
            import(&mut lib, "megacd", vec![listed]);
            let index = DiscIndex::load(&lib.conn).unwrap();
            let facts = |cancel: bool| {
                let cancel = AtomicBool::new(cancel);
                let set = index.get("megacd");
                custom_disc_facts(&cue, "cue", "G", set, MAX_HASH_SIZE, &cancel)
            };
            let (matched, _) = facts(false).ok().unwrap();
            let real = ("Real (Japan)".to_owned(), Identification::Crc32Size);
            assert_eq!(matched, Some(real));
            assert!(matches!(facts(true), Err(Failure::Cancelled)));
        }

        #[test]
        fn opera_track_crc_and_folder() {
            let tmp = tempfile::tempdir().unwrap();
            let roms = tmp.path().join("roms");
            write(&roms.join("3do/Road Rash (USA).iso"), &opera_iso());
            // Outside any folder: the header attributes it.
            write(&roms.join("x/Other (Europe).bin"), &to_raw(&opera_iso(), 1));
            write(
                &roms.join("x/Other (Europe).cue"),
                &cue("Other (Europe).bin"),
            );
            let mut lib = Library::open_in_memory().unwrap();
            let iso = opera_iso();
            import(
                &mut lib,
                "3do",
                vec![entry(
                    "Road Rash (USA) (Redump)",
                    iso.len() as u64,
                    crc32fast::hash(&iso),
                    None,
                )],
            );
            let (report, _) = scan(&mut lib, &roms);
            assert!(report.errors.is_empty(), "{report:?}");
            let games = lib.games().unwrap();
            assert_eq!(
                names(&games),
                [
                    ("3do".to_owned(), "Other (Europe).cue".to_owned()),
                    ("3do".to_owned(), "Road Rash (USA).iso".to_owned())
                ]
            );
            let rr = game(&games, "Road Rash (USA).iso");
            assert_eq!(rr.title, "Road Rash (USA) (Redump)");
            assert_eq!(rr.identification, Identification::Crc32Size);
            assert_eq!(rr.region, Some(DiscRegion::Usa));
            assert_eq!(
                game(&games, "Other (Europe).cue").region,
                Some(DiscRegion::Europe)
            );
        }

        #[test]
        fn chd_named_in_two_dats_stays_unclassified() {
            let tmp = tempfile::tempdir().unwrap();
            let roms = tmp.path().join("roms");
            write(&roms.join("Road Rash (USA).chd"), b"not read");
            write(&roms.join("Only PS (Europe).chd"), b"not read");
            write(&roms.join("3do/Road Rash (USA) [b].chd"), b"not read");
            let mut lib = Library::open_in_memory().unwrap();
            import(
                &mut lib,
                "megacd",
                vec![entry("Road Rash (USA)", 1, 1, None)],
            );
            let (report, _) = scan(&mut lib, &roms);
            // Only the Mega CD DAT lists it for now.
            let games = lib.games().unwrap();
            assert_eq!(game(&games, "Road Rash (USA).chd").system, "megacd");
            assert_eq!(report.unclassified, 1, "{report:?}");
            import(
                &mut lib,
                "psx",
                vec![
                    entry("Road Rash (USA)", 1, 1, None),
                    entry("Only PS (Europe)", 1, 1, None),
                ],
            );
            let (report, _) = scan(&mut lib, &roms);
            let games = lib.games().unwrap();
            assert_eq!(
                names(&games),
                [
                    ("3do".to_owned(), "Road Rash (USA) [b].chd".to_owned()),
                    ("psx".to_owned(), "Only PS (Europe).chd".to_owned())
                ]
            );
            assert_eq!(report.unclassified, 1, "{report:?}");
            assert!(
                report
                    .unclassified_paths
                    .iter()
                    .any(|p| p.ends_with("Road Rash (USA).chd"))
            );
        }

        #[test]
        fn lone_tracks_pbp_and_unknown_bins() {
            let tmp = tempfile::tempdir().unwrap();
            let roms = tmp.path().join("roms");
            write(&roms.join("GTA (Europe).bin"), &psx_track());
            write(&roms.join("3do/RR.bin"), &to_raw(&opera_iso(), 1));
            write(&roms.join("psx/Final Fantasy VII (USA).pbp"), &[7u8; 4096]);
            write(&roms.join("Crash (USA).pbp"), &[7u8; 4096]);
            write(&roms.join("psx/garbage.bin"), &[0x11u8; 4096]);
            let mut md: Vec<u8> = (0..8192u32).map(|i| (i * 13 % 251) as u8).collect();
            md[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
            write(&roms.join("Sonic.bin"), &md);
            let mut lib = Library::open_in_memory().unwrap();
            let (report, progress) = scan(&mut lib, &roms);
            let games = lib.games().unwrap();
            assert_eq!(
                names(&games),
                [
                    ("3do".to_owned(), "RR.bin".to_owned()),
                    ("megadrive".to_owned(), "Sonic.bin".to_owned()),
                    ("psx".to_owned(), "Crash (USA).pbp".to_owned()),
                    ("psx".to_owned(), "Final Fantasy VII (USA).pbp".to_owned()),
                    ("psx".to_owned(), "GTA (Europe).bin".to_owned()),
                ]
            );
            // Only the Mega Drive ROM is hashed.
            assert_eq!(progress.hashed, 1);
            assert!(has_error(&report, "garbage.bin", ".bin file under psx/"));
            let gta = game(&games, "GTA (Europe).bin");
            assert_eq!(gta.region, Some(DiscRegion::Europe));
            assert!(gta.crc32.is_none());
            assert_eq!(
                game(&games, "Crash (USA).pbp").region,
                Some(DiscRegion::Usa)
            );
            // Second scan: unchanged.
            scan(&mut lib, &roms);
            assert_eq!(lib.games().unwrap(), games);
        }

        #[test]
        fn zipped_playstation_discs_without_folder_nor_dat_are_not_listed() {
            let tmp = tempfile::tempdir().unwrap();
            let roms = tmp.path().join("roms");
            let track = psx_track();
            write(&roms.join("Ps.zip"), &zip_of(&[("Ps.bin", &track)]));
            write(
                &roms.join("Eboot.zip"),
                &zip_of(&[("EBOOT.pbp", &[1u8; 64])]),
            );
            let mut lib = Library::open_in_memory().unwrap();
            let (report, _) = scan(&mut lib, &roms);
            assert!(lib.games().unwrap().is_empty());
            assert!(
                has_error(&report, "Ps.zip", "without a .cue file"),
                "{report:?}"
            );
            assert_eq!(report.unclassified, 1, "{report:?}");
        }

        #[test]
        fn multi_disc_grouping_follows_group_discs() {
            let tmp = tempfile::tempdir().unwrap();
            let roms = tmp.path().join("roms");
            for n in [1, 2] {
                let base = format!("Final (USA) (Disc {n})");
                write(&roms.join(format!("psx/{base}.bin")), &psx_track());
                write(
                    &roms.join(format!("psx/{base}.cue")),
                    &cue(&format!("{base}.bin")),
                );
                write(
                    &roms.join(format!("3do/Two (USA) (Disc {n}).iso")),
                    &opera_iso(),
                );
                // Outside a folder: the header decides, the 3DO rule still applies.
                write(
                    &roms.join(format!("x/Three (USA) (Disc {n}).iso")),
                    &opera_iso(),
                );
            }
            let mut lib = Library::open_in_memory().unwrap();
            let (report, _) = scan(&mut lib, &roms);
            assert!(report.errors.is_empty(), "{report:?}");
            let games = lib.games().unwrap();
            assert_eq!(
                names(&games),
                [
                    ("3do".to_owned(), "Three (USA) (Disc 1).iso".to_owned()),
                    ("3do".to_owned(), "Three (USA) (Disc 2).iso".to_owned()),
                    ("3do".to_owned(), "Two (USA) (Disc 1).iso".to_owned()),
                    ("3do".to_owned(), "Two (USA) (Disc 2).iso".to_owned()),
                    ("psx".to_owned(), "Final (USA) (Disc 1).cue".to_owned()),
                ]
            );
            assert_eq!(game(&games, "Final (USA) (Disc 1).cue").media.len(), 2);
            assert!(game(&games, "Two (USA) (Disc 1).iso").media.is_empty());
            scan(&mut lib, &roms);
            assert_eq!(lib.games().unwrap(), games);
        }

        #[test]
        fn dos_and_megacd_folders_keep_their_discs() {
            let tmp = tempfile::tempdir().unwrap();
            let roms = tmp.path().join("roms");
            // A PlayStation image under `dos/` is a DOS CD (the folder decides).
            write(&roms.join("dos/Game/cd.iso"), &psx_iso(None, Some(CNF)));
            write(&roms.join("dos/Quake.iso"), &psx_iso(None, Some(CNF)));
            write(&roms.join("megacd/Odd.iso"), &opera_iso());
            let mut lib = Library::open_in_memory().unwrap();
            scan(&mut lib, &roms);
            let games = lib.games().unwrap();
            assert_eq!(game(&games, "Quake.iso").system, "dos");
            assert_eq!(game(&games, "Odd.iso").system, "megacd");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_root_with_forward_slashes_is_normalized() {
        for spelling in [r"C:\base\gb/roms", "C:/base/gb/roms", r"C:\base\gb\roms\"] {
            assert_eq!(
                normalize_root(Path::new(spelling)).to_str(),
                Some(r"C:\base\gb\roms"),
                "{spelling}"
            );
        }
    }
}
