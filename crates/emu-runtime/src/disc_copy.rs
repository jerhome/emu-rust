//! CDs taken out of a `.zip` or a `.7z` (design v8.1 §9.3): one folder for each, common to all cores, in
//! `<cache_dir>/archived.discs/`. The caller says which files make the CD; nothing it says is trusted.
//!
//! A folder is named after what it holds, never after the archive: a CD that was deleted comes back at the same path,
//! the one the savestates of some cores hold.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, UNIX_EPOCH};

use zip::result::ZipError;
use zip::{CompressionMethod, ZipArchive};

use crate::archive::{ArchiveError, MAX_7Z_ENTRIES};
use crate::content::{
    ArchiveEntry, Limits, MAX_ARCHIVE_ENTRIES, OpenFailure, entry_file_names, open_archive_file,
};
use crate::crash;
use crate::error::RuntimeError;
use crate::eviction::{Purpose, Room, size_of};
use crate::media::{has_ext, sweep};
use crate::prepare::{COPIES_WAIT, Means, PrepareOptions, PrepareProgress, extraction_error};
use crate::saves::{FileMode, read_bounded, sync_dir, write_atomic};
use crate::sevenz::{
    Bounds, ListedKind, SevenZ, is_cancelled, open_regular, read_error, test_point, write_error,
};
use crate::work_lock::{self, Attempt, GameLocks, Mode};
use crate::workcopy::now_seconds;
use crate::zip_copy::{Stat, check_folder, crc_of};

/// Largest archive of a CD. Same value as in `emu_library` (a test of `emu-ui` compares).
pub const MAX_DISC_ARCHIVE_BYTES: u64 = 2 << 30;
/// Largest CD once extracted, and largest file of one. Same value as in `emu_library`.
pub const MAX_DISC_BYTES: u64 = 2 << 30;

/// Sub-folder of `<cache_dir>`. No core can have it: a dot is not allowed in their identifiers.
pub(crate) const FOLDER: &str = "archived.discs";
const MANIFEST: &str = "manifest";
/// What the systems put by themselves in the folders they show.
const SYSTEM_FILES: [&str; 3] = [".DS_Store", "Thumbs.db", "desktop.ini"];
/// Of the files that make a CD. Only for a folder whose manifest cannot be read.
const DISC_EXTENSIONS: [&str; 12] = [
    "cue", "iso", "chd", "pbp", "bin", "img", "wav", "mp3", "ogg", "flac", "ape", "raw",
];
const HEADER: &str = "emu-rust extracted disc 1";
/// One line for each file of the archive, whose names take 120 bytes at most.
const MAX_MANIFEST_BYTES: usize = 1 << 20;
/// Same bounds as for a `.cue` outside an archive (`emu_library`).
const MAX_SHEET_BYTES: u64 = 64 * 1024;
const MAX_TRACKS: usize = 99;
/// Extractions of one call, when the folder disappears meanwhile.
const MAX_BUILDS: u32 = 3;
/// Folders being made or deleted for one CD, left by dead processes and that could not be removed.
const MAX_HIDDEN: u32 = 64;
const RENAME_TRIES: u32 = 10;
const RENAME_PAUSE: Duration = Duration::from_millis(100);

/// One file of the archive, as its list gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscEntry {
    /// Raw name in the archive.
    pub entry: String,
    pub size: u64,
    /// `None`: the archive gives none.
    pub crc32: Option<u32>,
}

/// What to put in the `.cue`, and the tracks to keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixedCue {
    pub text: Vec<u8>,
    /// Indexes in the tracks given.
    pub cited: Vec<usize>,
}

/// Given the `.cue` and, for each of [`DiscSource::tracks`], its raw name in the archive and its name on disk. An error is
/// in English, without any path.
pub type FixCue<'a> = dyn Fn(&[u8], &[(String, String)]) -> Result<FixedCue, String> + 'a;

/// The files that make a CD, in one archive.
pub struct DiscSource<'a> {
    pub archive: &'a Path,
    /// The `.cue`, `.iso`, `.chd` or `.pbp`.
    pub main: DiscEntry,
    pub tracks: Vec<DiscEntry>,
    /// For a `.cue` only, which is refused without it: the names it holds are not to be followed.
    pub fix_cue: Option<&'a FixCue<'a>>,
}

#[derive(Debug)]
pub enum DiscLookup {
    /// Already there, and locked from now on.
    Extracted(ExtractedDisc),
    Missing(DiscOffer),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscOffer {
    /// Exact size of the files to extract.
    pub bytes: u64,
    /// What the cache would hold, when that is more than its limit whatever is deleted. An estimate.
    pub over_limit: Option<u64>,
}

/// A CD of the cache. No window deletes it while a clone lives.
#[derive(Debug, Clone)]
pub struct ExtractedDisc {
    content: PathBuf,
    /// Shared. Empty when no lock is possible.
    _lock: Arc<GameLocks>,
}

impl ExtractedDisc {
    /// The `.cue`, `.iso`, `.chd` or `.pbp` to hand over.
    pub fn content(&self) -> &Path {
        &self.content
    }
}

impl PartialEq for ExtractedDisc {
    fn eq(&self, other: &Self) -> bool {
        self.content == other.content
    }
}

impl Eq for ExtractedDisc {}

#[derive(Debug)]
pub struct DiscExtraction {
    pub disc: ExtractedDisc,
    /// Same as in the offer, as it turned out.
    pub over_limit: Option<u64>,
}

/// Looks for the CD in the cache. Reads the list of the archive, or all of it when it gives no CRC32 for a file of the CD.
///
/// Blocks, first while a `.7z` is being decoded (`decode_gate`), then 10 s at most while another window extracts the
/// same CD ([`RuntimeError::WorkingCopiesInUse`]): call it from a worker thread. Nothing is written but the locks and
/// the date of the last use, nothing is deleted. A CD larger than the whole cache is refused here ([`RuntimeError::CacheTooSmall`]).
///
/// Set `cancel` from any thread: see [`RuntimeError::is_cancelled`].
pub fn find_disc(
    source: &DiscSource<'_>,
    options: &PrepareOptions,
    cancel: &AtomicBool,
) -> Result<DiscLookup, RuntimeError> {
    find_within(source, options, DiscLimits::DEFAULT, cancel)
}

/// Extracts the CD, unless another window just did. Blocks as [`find_disc`] does.
///
/// Every file is checked (size, CRC32) and the folder appears whole or not at all: after an error or a cancellation,
/// what this call wrote has been removed. Older copies may have been deleted to make room, as in
/// [`crate::prepare_launch`]; the older CDs are even when that is not enough.
pub fn extract_disc(
    source: &DiscSource<'_>,
    options: &PrepareOptions,
    progress: &mut dyn FnMut(PrepareProgress<'_>),
    cancel: &AtomicBool,
) -> Result<DiscExtraction, RuntimeError> {
    extract_within(source, options, DiscLimits::DEFAULT, progress, cancel)
}

/// Result of [`extracted_discs`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiscsUsage {
    pub discs: u32,
    /// What they take, with those being extracted or deleted.
    pub bytes: u64,
}

/// The CDs of the cache. Reads the folders only, but blocks: not for the interface thread.
pub fn extracted_discs(cache_dir: &Path) -> DiscsUsage {
    let mut usage = DiscsUsage::default();
    for (path, name) in our_folders(&cache_dir.join(FOLDER)).unwrap_or_default() {
        usage.discs += u32::from(is_key(&name));
        usage.bytes = usage.bytes.saturating_add(size_of(path));
    }
    usage
}

/// Result of [`clear_extracted_discs`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DiscsCleared {
    pub removed: u32,
    /// Bytes, those of what dead processes left included.
    pub freed: u64,
    /// Kept: played or being extracted, here or in another window, or a file is open in another program (Windows).
    pub in_use: u32,
    /// Kept: something that would not come back with the CD is in its folder, such as a file the user added.
    pub kept: u32,
}

/// Deletes the CDs of the cache, each one under its lock; those in use are kept and counted. They come back at the same
/// path when they are extracted again. Blocks: not for the interface thread.
///
/// A CD whose folder holds something else, such as a file the user added, is kept and counted: it would not come back.
///
/// An error about one CD (no lock possible: it may be in use; a folder that cannot be read) does not stop the others; the
/// first one is returned at the end.
pub fn clear_extracted_discs(cache_dir: &Path) -> io::Result<DiscsCleared> {
    let dir = cache_dir.join(FOLDER);
    let keys: BTreeSet<String> = our_folders(&dir)?
        .iter()
        .filter_map(|(_, name)| Some(key_of(name)?.to_owned()))
        .collect();
    let mut cleared = DiscsCleared::default();
    let mut failure = None;
    for key in keys {
        let folder = dir.join(&key);
        let before = occupied(&dir, &key);
        match GameLocks::try_acquire_files([lock_file(&dir, &key)], Mode::Exclusive) {
            Attempt::Held(_lock) => {
                sweep(&dir, |name| hidden_key(name) == Some(&key));
                match is_only_a_cd(&folder) {
                    Ok(false) => cleared.kept += 1,
                    Ok(true) if delete(&dir, &key).is_ok() => cleared.removed += 1,
                    Ok(true) => cleared.in_use += 1,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => {
                        failure.get_or_insert(e);
                    }
                }
            }
            Attempt::Busy => {
                sweep(&dir, |name| is_aside(name, &key));
                cleared.in_use += 1;
            }
            Attempt::Impossible(e) => {
                failure.get_or_insert(e);
            }
        }
        let freed = before.saturating_sub(occupied(&dir, &key));
        cleared.freed = cleared.freed.saturating_add(freed);
    }
    failure.map_or(Ok(cleared), Err)
}

/// A parameter, for the tests.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DiscLimits {
    /// The archive.
    pub archive: u64,
    /// The CD, each of its files, and what a solid `.7z` makes decode for them.
    pub disc: u64,
    /// For another window working on the same CD.
    pub wait: Duration,
}

impl DiscLimits {
    pub const DEFAULT: Self = Self {
        archive: MAX_DISC_ARCHIVE_BYTES,
        disc: MAX_DISC_BYTES,
        wait: COPIES_WAIT,
    };
}

pub(crate) fn find_within(
    source: &DiscSource<'_>,
    options: &PrepareOptions,
    limits: DiscLimits,
    cancel: &AtomicBool,
) -> Result<DiscLookup, RuntimeError> {
    Work::run(source, options, limits, &|_| {}, cancel, Work::find)
}

pub(crate) fn extract_within(
    source: &DiscSource<'_>,
    options: &PrepareOptions,
    limits: DiscLimits,
    progress: &mut dyn FnMut(PrepareProgress<'_>),
    cancel: &AtomicBool,
) -> Result<DiscExtraction, RuntimeError> {
    let progress = RefCell::new(progress);
    let report = |p: PrepareProgress<'_>| (progress.borrow_mut())(p);
    Work::run(source, options, limits, &report, cancel, Work::extract)
}

/// One call.
struct Work<'a> {
    source: &'a DiscSource<'a>,
    limits: DiscLimits,
    /// The whole cache.
    cache_bytes: u64,
    room: Room<'a>,
    means: Means<'a>,
    /// `<cache_dir>/archived.discs`.
    dir: PathBuf,
}

impl<'a> Work<'a> {
    fn run<T>(
        source: &'a DiscSource<'a>,
        options: &'a PrepareOptions,
        limits: DiscLimits,
        progress: &'a dyn Fn(PrepareProgress<'_>),
        cancel: &'a AtomicBool,
        call: impl FnOnce(&Self) -> Result<T, RuntimeError>,
    ) -> Result<T, RuntimeError> {
        let work = Self {
            source,
            limits,
            cache_bytes: options.archive_cache_bytes,
            room: Room {
                save_dir: &options.save_dir,
                cache_dir: &options.cache_dir,
                state_dir: &options.state_dir,
                bytes: options.archive_cache_bytes,
            },
            means: Means {
                gate_wait: None,
                copies_wait: limits.wait,
                cancel,
                progress,
                ..Means::direct(&options.cache_dir, &options.decode_gate)
            },
            dir: options.cache_dir.join(FOLDER),
        };
        // Whatever stopped first, the user asked to stop.
        call(&work).map_err(|e| {
            if is_cancelled(cancel) {
                work.error(ArchiveError::Cancelled)
            } else {
                e
            }
        })
    }

    fn error(&self, source: ArchiveError) -> RuntimeError {
        extraction_error(self.source.archive, source)
    }

    fn archive_name(&self) -> String {
        let name = self.source.archive.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    fn bad_sheet(&self, reason: impl Into<String>) -> RuntimeError {
        RuntimeError::DiscSheet {
            archive: self.archive_name(),
            reason: reason.into(),
        }
    }

    fn in_use(&self) -> RuntimeError {
        let name = self.source.archive.file_stem().unwrap_or_default();
        RuntimeError::WorkingCopiesInUse {
            game: name.to_string_lossy().into_owned(),
        }
    }

    fn find(&self) -> Result<DiscLookup, RuntimeError> {
        let plan = self.plan()?;
        match check_folder(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return self.offer(&plan),
            checked => checked.map_err(|e| self.error(folder_error(e)))?,
        }
        let deadline = Instant::now() + self.means.copies_wait;
        loop {
            let lock = match self.lock(&plan, Mode::Shared) {
                Attempt::Held(lock) => lock,
                Attempt::Impossible(e) => without_lock(&e),
                Attempt::Busy => {
                    self.wait(deadline)?;
                    continue;
                }
            };
            if let Some(manifest) = self.usable(&plan)? {
                return Ok(DiscLookup::Extracted(self.found(&plan, manifest, lock)));
            }
            // What is left of this CD is looked at with the rest.
            drop(lock);
            return self.offer(&plan);
        }
    }

    /// Everything that can be refused before the user is asked. Without any lock on the CD.
    fn offer(&self, plan: &Plan<'_>) -> Result<DiscLookup, RuntimeError> {
        self.check(plan)?;
        let folder = self.folder(plan);
        let replaced = self.replaced(plan);
        let over_limit = self
            .room
            .foresee(plan.total, replaced, Some(&folder), self.means.cancel)
            .map_err(|e| self.error(e))?;
        Ok(DiscLookup::Missing(DiscOffer {
            bytes: plan.total,
            over_limit,
        }))
    }

    fn check(&self, plan: &Plan<'_>) -> Result<(), RuntimeError> {
        plan.reader.check(plan).map_err(|e| self.error(e))?;
        if plan.total > self.cache_bytes {
            return Err(RuntimeError::CacheTooSmall {
                archive: self.archive_name(),
                needed: plan.total,
                limit: self.cache_bytes,
            });
        }
        Ok(())
    }

    fn extract(&self) -> Result<DiscExtraction, RuntimeError> {
        let mut plan = self.plan()?;
        fs::create_dir_all(self.room.cache_dir).map_err(|e| self.error(write_error(e)))?;
        match fs::create_dir(&self.dir) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
                return Err(self.error(write_error(e)));
            }
            _ => {}
        }
        check_folder(&self.dir).map_err(|e| self.error(folder_error(e)))?;
        sweep_dead(&self.dir);
        let mut deadline = Instant::now() + self.means.copies_wait;
        let mut builds = 0;
        let mut over_limit = None;
        let (manifest, lock) = loop {
            let attempt = match self.lock(&plan, Mode::Shared) {
                Attempt::Held(lock) => {
                    if let Some(manifest) = self.usable(&plan)? {
                        break (manifest, lock);
                    }
                    drop(lock);
                    self.lock(&plan, Mode::Exclusive)
                }
                other => other,
            };
            match attempt {
                // Looked at again under the shared lock: another process may come between the two.
                Attempt::Held(_) if builds == MAX_BUILDS => {
                    return Err(self.error(ArchiveError::Changed));
                }
                Attempt::Held(lock) => {
                    // Another window may just have made it.
                    if self.usable(&plan)?.is_none() {
                        sweep(&self.dir, |name| hidden_key(name) == Some(&plan.key));
                        over_limit = self.build(&mut plan)?;
                        sweep(&self.dir, |name| hidden_key(name) == Some(&plan.key));
                        builds += 1;
                        deadline = Instant::now() + self.means.copies_wait;
                    }
                    drop(lock);
                    crash::between_locks();
                }
                Attempt::Busy => self.wait(deadline)?,
                Attempt::Impossible(e) => {
                    let lock = without_lock(&e);
                    // Another window may be reading there: what is replaced is only renamed.
                    break loop {
                        if let Some(manifest) = self.usable(&plan)? {
                            break (manifest, lock);
                        }
                        if builds == MAX_BUILDS {
                            return Err(self.error(ArchiveError::Changed));
                        }
                        over_limit = self.build(&mut plan)?;
                        builds += 1;
                    };
                }
            }
        };
        Ok(DiscExtraction {
            disc: self.found(&plan, manifest, lock),
            over_limit,
        })
    }

    /// The file is never deleted: two processes would end up locking two different ones.
    fn lock(&self, plan: &Plan<'_>, mode: Mode) -> Attempt {
        GameLocks::try_acquire_files([lock_file(&self.dir, &plan.key)], mode)
    }

    fn wait(&self, deadline: Instant) -> Result<(), RuntimeError> {
        match self.means.pause(Some(deadline)) {
            Ok(true) => Ok(()),
            Ok(false) => Err(self.in_use()),
            Err(e) => Err(self.error(e)),
        }
    }

    fn folder(&self, plan: &Plan<'_>) -> PathBuf {
        self.dir.join(&plan.key)
    }

    /// The manifest of the CD if it is whole; its content is not read again. Under a lock.
    fn usable(&self, plan: &Plan<'_>) -> Result<Option<Manifest>, RuntimeError> {
        let folder = self.folder(plan);
        match check_folder(&folder) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            checked => checked.map_err(|e| self.error(folder_error(e)))?,
        }
        let is_whole = |manifest: &Manifest| {
            manifest.listing == plan.listing
                && manifest.files.len() == plan.files.len()
                // Both sorted by name.
                && manifest.files.iter().zip(plan.sorted()).all(|(noted, wanted)| {
                    (noted.size, noted.crc32, &noted.name)
                        == (wanted.size, wanted.crc32, &wanted.name)
                        && match noted.written {
                            Some(written) => fs::symlink_metadata(folder.join(&wanted.name))
                                .is_ok_and(|m| m.is_file() && m.len() == written),
                            None => wanted.name != plan.files[0].name,
                        }
                })
        };
        Ok(Manifest::read(&folder.join(MANIFEST)).filter(is_whole))
    }

    /// Notes the use of a CD that [`Self::usable`] accepted.
    fn found(&self, plan: &Plan<'_>, manifest: Manifest, lock: GameLocks) -> ExtractedDisc {
        let folder = self.folder(plan);
        let used = Manifest {
            last_used: now_seconds(),
            ..manifest
        };
        if let Err(e) = write_atomic(&folder.join(MANIFEST), &used.bytes(), FileMode::Default) {
            tracing::warn!("use of an extracted CD not noted: {}", e.kind());
        }
        ExtractedDisc {
            content: folder.join(&plan.files[0].name),
            _lock: Arc::new(lock),
        }
    }

    /// Opens the archive and finds the files of the CD in it.
    fn plan(&self) -> Result<Plan<'a>, RuntimeError> {
        let error = |e| self.error(e);
        if is_cancelled(self.means.cancel) {
            return Err(error(ArchiveError::Cancelled));
        }
        let source = self.source;
        let wanted = || std::iter::once(&source.main).chain(&source.tracks);
        let on_disk = entry_file_names(wanted().map(|entry| entry.entry.as_bytes()));
        // By the name it will have on disk: `Game.cue ` becomes `Game.cue`.
        let is_cue = on_disk[0]
            .as_ref()
            .is_some_and(|name| has_ext(Path::new(name), "cue"));
        if is_cue && source.fix_cue.is_none() {
            return Err(self.bad_sheet(".cue file not verified"));
        }
        // Whatever its name, it will be read whole.
        if source.fix_cue.is_some() && source.main.size > MAX_SHEET_BYTES {
            return Err(self.bad_sheet("the .cue file is too large"));
        }
        let (mut reader, listed) = self.open()?;
        let mut files = Vec::new();
        let mut names = HashSet::from([MANIFEST.to_owned()]);
        for (wanted, name) in wanted().zip(on_disk) {
            let index = listed
                .iter()
                .find(|(_, entry)| entry == wanted)
                .map(|(index, _)| *index)
                .ok_or_else(|| error(ArchiveError::Changed))?;
            let name = name
                .filter(|name| names.insert(name.to_lowercase()))
                .ok_or_else(|| RuntimeError::UnrepresentableName(PathBuf::from(&wanted.entry)))?;
            files.push(Wanted {
                index,
                name,
                size: wanted.size,
                crc32: wanted.crc32,
            });
        }
        let total = files.iter().fold(0u64, |sum, f| sum.saturating_add(f.size));
        if total > self.limits.disc {
            return Err(error(ArchiveError::ContentTooLarge));
        }
        let file = reader.file().map_err(|e| error(read_error(e)))?;
        let stat = Stat::of(&file.metadata().map_err(|e| error(read_error(e)))?);
        // Two CDs must never have one key for want of a CRC32.
        let whole = if files.iter().any(|f| f.crc32.is_none()) {
            Some(crc_of(file, self.means.cancel).map_err(error)?)
        } else {
            None
        };
        let mut plan = Plan {
            reader,
            files,
            total,
            stat,
            listing: 0,
            key: String::new(),
        };
        plan.listing = plan.listing_crc(whole);
        plan.key = format!("{:08x}-{total:x}", plan.listing);
        Ok(plan)
    }

    /// The archive and its files, without the folders, the links nor the deletion marks.
    fn open(&self) -> Result<(Reader<'a>, Vec<(usize, DiscEntry)>), RuntimeError> {
        let error = |e| self.error(e);
        let path = self.source.archive;
        if has_ext(path, "7z") {
            let bounds = Bounds {
                archive: self.limits.archive,
                entries: MAX_7Z_ENTRIES,
                entry: self.limits.disc,
                block: self.limits.disc,
            };
            let _held = self.means.hold_gate().map_err(error)?;
            let archive = SevenZ::open_within(path, self.means.cancel, bounds).map_err(error)?;
            let listed = archive
                .listed()
                .filter(|f| f.kind == ListedKind::File)
                .map(|f| {
                    let entry = DiscEntry {
                        entry: f.path.to_owned(),
                        size: f.size,
                        crc32: f.crc32,
                    };
                    (f.index, entry)
                })
                .collect();
            return Ok((Reader::SevenZ(Box::new(archive)), listed));
        }
        let limits = Limits {
            max_size: self.limits.disc,
            max_archive_size: self.limits.archive,
            max_entries: MAX_ARCHIVE_ENTRIES,
        };
        let file = open_regular(path).map_err(|e| error(read_error(e)))?;
        let handle = file.try_clone().map_err(|e| error(read_error(e)))?;
        let archive = open_archive_file(file, limits).map_err(|e| {
            error(match e {
                OpenFailure::TooLarge(_) => ArchiveError::FileTooLarge,
                OpenFailure::TooManyEntries(_) => ArchiveError::TooManyEntries,
                OpenFailure::Io(e) => read_error(e),
                OpenFailure::Zip(e) => zip_error(e),
            })
        })?;
        let mut listed = Vec::new();
        for index in 0..archive.len() {
            let entry = archive
                .by_index_data(index)
                .map_err(|e| error(zip_error(e)))?;
            if entry.is_file() {
                let file = DiscEntry {
                    entry: String::from_utf8_lossy(entry.name_raw()).into_owned(),
                    size: entry.size(),
                    crc32: Some(entry.crc32()),
                };
                listed.push((index, file));
            }
        }
        Ok((Reader::Zip { archive, handle }, listed))
    }

    /// Under the exclusive lock, unless there is none. Everything that can be refused is, before anything is deleted.
    /// Returns [`DiscExtraction::over_limit`].
    fn build(&self, plan: &mut Plan<'_>) -> Result<Option<u64>, RuntimeError> {
        let error = |e| self.error(e);
        self.check(plan)?;
        let folder = self.folder(plan);
        let replaced = self.replaced(plan);
        let over_limit = self
            .room
            .make_for_disc(plan.total, replaced, Some(&folder), self.means.cancel)
            .map_err(error)?;
        let hidden = self.new_hidden_dir(plan)?;
        crash::step();
        let made = self.fill(&hidden, plan).and_then(|()| {
            // Without a lock, another window may have made it meanwhile, and be playing it.
            if self.usable(plan)?.is_some() {
                return Ok(false);
            }
            self.publish(&hidden, plan).map_err(error)?;
            Ok(true)
        });
        if !matches!(made, Ok(true)) {
            sweep(&self.dir, |name| {
                hidden.file_name() == Some(OsStr::new(name))
            });
        }
        if made? {
            tracing::info!(
                files = plan.files.len(),
                bytes = plan.total,
                "CD extracted from an archive"
            );
        }
        Ok(over_limit)
    }

    fn new_hidden_dir(&self, plan: &Plan<'_>) -> Result<PathBuf, RuntimeError> {
        let mut n = 0;
        loop {
            let dir = self.dir.join(work_lock::new_dir_name(&plan.key, n));
            match fs::create_dir(&dir) {
                Ok(()) => return Ok(dir),
                // A leftover that could not be removed.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < MAX_HIDDEN => n += 1,
                Err(e) => return Err(self.error(write_error(e))),
            }
        }
    }

    /// The files of the CD, then the manifest.
    fn fill(&self, dir: &Path, plan: &mut Plan<'_>) -> Result<(), RuntimeError> {
        let error = |e| self.error(e);
        let sheet = self.source.fix_cue;
        let mut text = Vec::new();
        // The first one is the `.cue`: rewritten before it goes to the disk.
        plan.extract(&self.means, &mut |k, name, fill| {
            if k == 0 && sheet.is_some() {
                return fill(&mut text);
            }
            let mut out = create_new(&dir.join(name)).map_err(write_error)?;
            crash::step();
            fill(&mut out)?;
            out.sync_all().map_err(write_error)
        })
        .map_err(error)?;
        crash::step();
        let mut written: Vec<Option<u64>> = plan.files.iter().map(|f| Some(f.size)).collect();
        if let Some(fix) = sheet {
            let tracks: Vec<(String, String)> = self
                .source
                .tracks
                .iter()
                .zip(&plan.files[1..])
                .map(|(track, file)| (track.entry.clone(), file.name.clone()))
                .collect();
            let fixed = fix(&text, &tracks).map_err(|reason| self.bad_sheet(reason))?;
            let cited: BTreeSet<usize> = fixed.cited.into_iter().collect();
            if cited.is_empty() || cited.last() >= Some(&tracks.len()) {
                return Err(self.bad_sheet("the .cue file references no track"));
            }
            if cited.len() > MAX_TRACKS {
                return Err(self.bad_sheet("the .cue file references more than 99 tracks"));
            }
            create_new(&dir.join(&plan.files[0].name))
                .and_then(|mut out| {
                    out.write_all(&fixed.text)?;
                    out.sync_all()
                })
                .map_err(|e| error(write_error(e)))?;
            crash::step();
            written[0] = Some(fixed.text.len() as u64);
            for (k, (_, name)) in tracks.iter().enumerate() {
                if !cited.contains(&k) {
                    fs::remove_file(dir.join(name)).map_err(|e| error(write_error(e)))?;
                    crash::step();
                    written[k + 1] = None;
                    tracing::info!("not referenced by the .cue, left out of the CD: {name}");
                }
            }
        }
        // Read while it was being replaced or written: its list and its files may not go together.
        let now = fs::metadata(self.source.archive).map(|meta| Stat::of(&meta));
        if !now.is_ok_and(|now| now == plan.stat) {
            return Err(error(ArchiveError::Changed));
        }
        test_point::reached(self.means.cancel);
        if is_cancelled(self.means.cancel) {
            return Err(error(ArchiveError::Cancelled));
        }
        let mut files: Vec<Kept> = plan
            .files
            .iter()
            .zip(written)
            .map(|(file, written)| Kept {
                size: file.size,
                crc32: file.crc32,
                written,
                name: file.name.clone(),
            })
            .collect();
        files.sort_by(|a, b| a.name.cmp(&b.name));
        let manifest = Manifest {
            source: plan.stat,
            listing: plan.listing,
            files,
            last_used: now_seconds(),
        };
        write_atomic(&dir.join(MANIFEST), &manifest.bytes(), FileMode::Default)
            .map_err(|e| error(write_error(e)))?;
        crash::step();
        sync_dir(dir);
        Ok(())
    }

    /// What the user added to the folder of the CD, which cannot be used.
    fn added(&self, plan: &Plan<'_>) -> io::Result<Vec<PathBuf>> {
        added(&self.folder(plan), |name| {
            plan.files.iter().any(|file| file.name == name)
        })
    }

    /// Bytes of the folder that extracting the CD again gives back.
    fn replaced(&self, plan: &Plan<'_>) -> u64 {
        let size = |path: PathBuf| match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => size_of(path),
            Ok(meta) if meta.is_file() => meta.len(),
            _ => 0,
        };
        let kept = self.added(plan).unwrap_or_default().into_iter().map(size);
        size_of(self.folder(plan)).saturating_sub(kept.sum())
    }

    /// Gives the folder its name. One that cannot be used is there: it is renamed first, to be deleted by a sweep, unless
    /// the user added something to it.
    fn publish(&self, hidden: &Path, plan: &Plan<'_>) -> Result<(), ArchiveError> {
        let folder = self.folder(plan);
        if fs::symlink_metadata(&folder).is_ok() {
            let added = self.added(plan).map_err(read_error)?;
            // A folder or a link in place of a file of the CD: set aside, and no sweep deletes a folder that holds one.
            let in_the_way = |path: &PathBuf| {
                !fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
                    && path
                        .file_name()
                        .is_some_and(|name| fs::symlink_metadata(hidden.join(name)).is_ok())
            };
            if !added.is_empty() && !added.iter().any(in_the_way) {
                return replace_files(hidden, &folder).map_err(write_error);
            }
            set_aside(&self.dir, &plan.key).map_err(write_error)?;
        }
        rename(hidden, &folder).map_err(write_error)?;
        crash::step();
        sync_dir(&self.dir);
        Ok(())
    }
}

/// Moves the files of a CD just extracted to the folder it already has. What else is there never moves: a process that
/// dies would leave it in a hidden folder, soon deleted. The manifest goes last: until then, each file is either what it
/// was or what it must be, and the CD is extracted again.
fn replace_files(hidden: &Path, folder: &Path) -> io::Result<()> {
    let items: Vec<_> = fs::read_dir(hidden)?.collect::<io::Result<_>>()?;
    for name in items.iter().map(fs::DirEntry::file_name) {
        if name != MANIFEST {
            rename(&hidden.join(&name), &folder.join(&name))?;
            crash::step();
        }
    }
    sync_dir(folder);
    rename(&hidden.join(MANIFEST), &folder.join(MANIFEST))?;
    crash::step();
    sync_dir(folder);
    // Empty. If it stays, the next sweep takes it.
    let _ = fs::remove_dir(hidden);
    Ok(())
}

/// Renames the folder of a CD, to be deleted by a sweep. After an error, it is untouched.
fn set_aside(dir: &Path, key: &str) -> io::Result<()> {
    let aside = (0..MAX_HIDDEN)
        .map(|n| dir.join(work_lock::evicted_dir_name(key, n)))
        .find(|path| fs::symlink_metadata(path).is_err())
        .ok_or(io::ErrorKind::AlreadyExists)?;
    rename(&dir.join(key), &aside)?;
    crash::step();
    Ok(())
}

/// Windows refuses it while an antivirus reads one of the files.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut refusals = 0;
    loop {
        match crash::rename(from, to) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                refusals += 1;
                if refusals >= RENAME_TRIES {
                    return Err(e);
                }
                crash::pause(RENAME_PAUSE);
            }
            done => return done,
        }
    }
}

/// Never through a link, never over a file.
fn create_new(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// An error of [`check_folder`].
fn folder_error(error: io::Error) -> ArchiveError {
    if error.kind() != io::ErrorKind::NotADirectory {
        return read_error(error);
    }
    ArchiveError::Io(io::Error::other(
        "a file or a link is in the place of the CD in the cache",
    ))
}

/// Nothing would be lost: no question to the user.
fn without_lock(error: &io::Error) -> GameLocks {
    tracing::warn!("extracted CD used without a lock: {}", error.kind());
    GameLocks::default()
}

fn lock_file(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!(".{key}.lock"))
}

/// `<8 digits>-<digits>`, as [`Plan::key`].
fn is_key(name: &str) -> bool {
    let hex = |t: &str| t.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    name.split_once('-').is_some_and(|(listing, total)| {
        listing.len() == 8 && hex(listing) && !total.is_empty() && hex(total)
    })
}

/// The CD of a folder being made or deleted.
fn hidden_key(name: &str) -> Option<&str> {
    work_lock::game_of_new_dir(name)
        .or_else(|| work_lock::folder_of_evicted_dir(name))
        .filter(|key| is_key(key))
}

/// The CD a folder of ours is about, finished or not.
fn key_of(name: &str) -> Option<&str> {
    if is_key(name) {
        Some(name)
    } else {
        hidden_key(name)
    }
}

/// A folder of the CD `key` being deleted.
fn is_aside(name: &str, key: &str) -> bool {
    hidden_key(name) == Some(key) && work_lock::folder_of_evicted_dir(name).is_some()
}

/// The folders of `<cache_dir>/archived.discs` that have a [`key_of`], sorted. No link is followed. Nothing there: none.
fn our_folders(dir: &Path) -> io::Result<Vec<(PathBuf, String)>> {
    match check_folder(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        checked => checked?,
    }
    let mut folders = Vec::new();
    for item in fs::read_dir(dir)? {
        let item = item?;
        if item.file_type()?.is_dir()
            && let Ok(name) = item.file_name().into_string()
            && key_of(&name).is_some()
        {
            folders.push((item.path(), name));
        }
    }
    folders.sort();
    Ok(folders)
}

/// What the CD `key` takes now, with what is being made or deleted for it.
fn occupied(dir: &Path, key: &str) -> u64 {
    our_folders(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, name)| key_of(name) == Some(key))
        .fold(0, |sum, (path, _)| sum.saturating_add(size_of(path)))
}

/// Whether the folder holds only what comes back with the CD. Without a readable manifest, the extensions tell: a CD
/// that nothing could delete would hold its place for good, and a file such as an `.sbi` is still seen.
fn is_only_a_cd(folder: &Path) -> io::Result<bool> {
    let is_of_a_cd = |name: &str| DISC_EXTENSIONS.iter().any(|e| has_ext(Path::new(name), e));
    Ok(added(folder, is_of_a_cd)?.is_empty())
}

/// What is in the folder of a CD and that neither we nor the system put there. `is_ours`: when no manifest tells which
/// files are those of the CD.
fn added(folder: &Path, is_ours: impl Fn(&str) -> bool) -> io::Result<Vec<PathBuf>> {
    check_folder(folder)?;
    let manifest = Manifest::read(&folder.join(MANIFEST));
    let is_known = |name: &str| {
        name == MANIFEST
            || is_temporary(name)
            || is_system_file(name)
            || match &manifest {
                // A track that was left out is not ours.
                Some(manifest) => {
                    let mut files = manifest.files.iter();
                    files.any(|file| file.written.is_some() && file.name == name)
                }
                None => is_ours(name),
            }
    };
    let mut added = Vec::new();
    for item in fs::read_dir(folder)? {
        let item = item?;
        if !(item.file_type()?.is_file() && item.file_name().to_str().is_some_and(is_known)) {
            added.push(item.path());
        }
    }
    Ok(added)
}

pub(crate) fn is_system_file(name: &str) -> bool {
    SYSTEM_FILES.iter().any(|s| s.eq_ignore_ascii_case(name))
}

/// A manifest whose writing was cut ([`write_atomic`]).
fn is_temporary(name: &str) -> bool {
    name.strip_prefix('.')
        .and_then(|name| name.strip_prefix(MANIFEST)?.strip_prefix(".tmp-"))
        .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
}

/// Under the exclusive lock, once [`is_only_a_cd`] has accepted the folder. An error means that it is untouched; what
/// cannot be deleted after that waits, hidden, for the next sweep.
fn delete(dir: &Path, key: &str) -> io::Result<()> {
    set_aside(dir, key)?;
    sync_dir(dir);
    sweep(dir, |name| is_aside(name, key));
    Ok(())
}

/// A CD that can be extracted again, seen by who needs room (`eviction.rs`).
pub(crate) struct OldDisc {
    /// `<cache_dir>/archived.discs`.
    dir: PathBuf,
    key: String,
    folder: PathBuf,
    pub size: u64,
    /// Seconds since the Unix epoch.
    pub last_used: u64,
}

impl OldDisc {
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn lock_file(&self) -> PathBuf {
        lock_file(&self.dir, &self.key)
    }

    /// Under the exclusive lock: nobody played it, nor made it again, since it was listed.
    pub fn is_unused_since(&self) -> bool {
        last_used(&self.folder) == Some(self.last_used)
            && is_only_a_cd(&self.folder).unwrap_or(false)
    }

    /// Now.
    pub fn occupied(&self) -> u64 {
        occupied(&self.dir, &self.key)
    }

    /// Under the exclusive lock.
    pub fn delete(&self) -> io::Result<()> {
        delete(&self.dir, &self.key)
    }
}

/// Without a readable manifest, the date of the folder. `None`: there is no CD.
fn last_used(folder: &Path) -> Option<u64> {
    let meta = fs::symlink_metadata(folder).ok()?;
    if !meta.is_dir() {
        return None;
    }
    let modified = || {
        let since = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(since.as_secs())
    };
    let noted = Manifest::read(&folder.join(MANIFEST)).map(|m| m.last_used);
    Some(noted.or_else(modified).unwrap_or(0))
}

/// Size of all that `dir` holds, and each CD, without what dead processes left: it is deleted on the way, or only left
/// out.
pub(crate) fn old_discs(dir: &Path, purpose: Purpose) -> (u64, Vec<OldDisc>) {
    if purpose == Purpose::Delete {
        sweep_dead(dir);
    }
    let mut total = size_of(dir.to_owned());
    let mut discs = Vec::new();
    for (folder, name) in our_folders(dir).unwrap_or_default() {
        let size = size_of(folder.clone());
        if is_key(&name) {
            discs.extend(last_used(&folder).map(|last_used| OldDisc {
                dir: dir.to_owned(),
                key: name,
                folder,
                size,
                last_used,
            }));
        } else if purpose == Purpose::Foresee && is_leftover(dir, &name) {
            total = total.saturating_sub(size);
        }
    }
    (total, discs)
}

/// Whether [`sweep_dead`] would delete this hidden folder.
fn is_leftover(dir: &Path, name: &str) -> bool {
    hidden_key(name).is_some_and(|key| {
        let free = || GameLocks::try_acquire_files([lock_file(dir, key)], Mode::Exclusive);
        is_aside(name, key) || matches!(free(), Attempt::Held(_))
    })
}

/// Deletes what dead processes left. A folder being made may be that of a live one, unless its CD can be locked. Without
/// any lock possible, nothing goes.
fn sweep_dead(dir: &Path) {
    let keys: BTreeSet<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|item| Some(hidden_key(item.file_name().to_str()?)?.to_owned()))
        .collect();
    for key in keys {
        let of_key = |name: &str| hidden_key(name) == Some(&key);
        match GameLocks::try_acquire_files([lock_file(dir, &key)], Mode::Exclusive) {
            Attempt::Held(_lock) => sweep(dir, of_key),
            Attempt::Busy => sweep(dir, |name| is_aside(name, &key)),
            Attempt::Impossible(_) => {}
        }
    }
}

/// One file of the CD, found in the archive.
struct Wanted {
    index: usize,
    /// On disk.
    name: String,
    size: u64,
    crc32: Option<u32>,
}

/// The CD to look for or to extract.
struct Plan<'c> {
    reader: Reader<'c>,
    /// The one to hand over, then the tracks in the order of the caller.
    files: Vec<Wanted>,
    /// Sum of their sizes.
    total: u64,
    /// Of the file that was opened.
    stat: Stat,
    /// CRC32 of what the archive says of these files.
    listing: u32,
    /// Name of the folder.
    key: String,
}

/// Gives the output of file `k`, whose name on disk comes next, to the function that writes it.
type Output<'a> = dyn FnMut(
        usize,
        &str,
        &mut dyn FnMut(&mut dyn Write) -> Result<(), ArchiveError>,
    ) -> Result<(), ArchiveError>
    + 'a;

impl Plan<'_> {
    fn sorted(&self) -> Vec<&Wanted> {
        let mut files: Vec<&Wanted> = self.files.iter().collect();
        files.sort_by(|a, b| a.name.cmp(&b.name));
        files
    }

    /// `whole`: CRC32 of the archive, when a file has none.
    fn listing_crc(&self, whole: Option<u32>) -> u32 {
        let mut text = String::new();
        for file in self.sorted() {
            text += &format!("{}\t{}\t{}\n", file.name, file.size, crc_text(file.crc32));
        }
        if let Some(whole) = whole {
            text += &format!("{whole:08x}\n");
        }
        crc32fast::hash(text.as_bytes())
    }

    fn entries(&self) -> Vec<ArchiveEntry> {
        self.files
            .iter()
            .map(|file| ArchiveEntry {
                index: file.index,
                name: file.name.clone(),
                declared: file.size,
            })
            .collect()
    }

    /// Each file once, in any order, its size and its CRC32 checked. A `.7z` in one pass, under the gate.
    fn extract(&mut self, means: &Means<'_>, write: &mut Output<'_>) -> Result<(), ArchiveError> {
        let entries = self.entries();
        let wanted: Vec<&ArchiveEntry> = entries.iter().collect();
        let report = |done, total, k: usize| {
            (means.progress)(PrepareProgress {
                done,
                total,
                entry: &entries[k].name,
            });
        };
        let total = self.total;
        match &mut self.reader {
            Reader::SevenZ(archive) => {
                let _held = means.hold_gate()?;
                let total = archive.pass_size(&wanted)?;
                archive.extract_each(
                    &wanted,
                    &mut |k, fill| write(k, &wanted[k].name, fill),
                    &mut |done, k| report(done, total, k),
                )
            }
            Reader::Zip { archive, .. } => {
                let mut buf = vec![0; 64 * 1024];
                let mut done = 0;
                for (k, entry) in entries.iter().enumerate() {
                    report(done, total, k);
                    write(k, &entry.name, &mut |out| {
                        let stream = archive.by_index(entry.index).map_err(zip_error)?;
                        copy_zipped(
                            stream,
                            entry.declared,
                            &mut buf,
                            means.cancel,
                            &mut |chunk| {
                                test_point::written()
                                    .and_then(|()| out.write_all(chunk))
                                    .map_err(write_error)?;
                                done += chunk.len() as u64;
                                report(done, total, k);
                                Ok(())
                            },
                        )
                    })?;
                }
                Ok(())
            }
        }
    }
}

/// The `declared` bytes of an entry, neither more nor fewer. Read to its end, where the library checks the CRC32.
fn copy_zipped(
    stream: impl Read,
    declared: u64,
    buf: &mut [u8],
    cancel: &AtomicBool,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), ArchiveError>,
) -> Result<(), ArchiveError> {
    // One byte more: an entry that lies about its size is seen, however much would come out.
    let mut stream = stream.take(declared.saturating_add(1));
    let mut left = declared;
    loop {
        test_point::reached(cancel);
        if is_cancelled(cancel) {
            return Err(ArchiveError::Cancelled);
        }
        let n = match stream.read(buf) {
            Ok(0) if left == 0 => return Ok(()),
            Ok(0) => return Err(ArchiveError::Corrupt),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(zip_error(ZipError::Io(e))),
        };
        left = left.checked_sub(n as u64).ok_or(ArchiveError::Corrupt)?;
        sink(&buf[..n])?;
    }
}

/// An open archive: the file listed is the file extracted, whatever happens to its path meanwhile.
enum Reader<'c> {
    SevenZ(Box<SevenZ<'c>>),
    Zip {
        archive: ZipArchive<BufReader<File>>,
        /// On the same file.
        handle: File,
    },
}

impl Reader<'_> {
    /// Its position is shared, which neither reader minds: both seek before they read.
    fn file(&mut self) -> io::Result<File> {
        match self {
            Self::SevenZ(archive) => archive.file(),
            Self::Zip { handle, .. } => handle.try_clone(),
        }
    }

    /// What the archive declares of these files allows to extract them.
    fn check(&self, plan: &Plan<'_>) -> Result<(), ArchiveError> {
        match self {
            Self::SevenZ(archive) => {
                let entries = plan.entries();
                archive.pass_size(&entries.iter().collect::<Vec<_>>())?;
            }
            Self::Zip { archive, .. } => {
                for file in &plan.files {
                    let entry = archive.by_index_data(file.index).map_err(zip_error)?;
                    if entry.encrypted() {
                        return Err(ArchiveError::Encrypted);
                    }
                    let method = entry.compression();
                    if !matches!(
                        method,
                        CompressionMethod::Stored | CompressionMethod::Deflated
                    ) {
                        return Err(ArchiveError::UnsupportedMethod(method.to_string()));
                    }
                }
            }
        }
        Ok(())
    }
}

/// An error of the system is reported as it is; everything else was raised by what the archive holds.
fn zip_error(error: ZipError) -> ArchiveError {
    match error {
        ZipError::Io(e) if e.raw_os_error().is_some() => read_error(e),
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) | ZipError::InvalidPassword => {
            ArchiveError::Encrypted
        }
        ZipError::CompressionMethodNotSupported(id) => {
            ArchiveError::UnsupportedMethod(format!("method {id}"))
        }
        _ => ArchiveError::Corrupt,
    }
}

fn crc_text(crc: Option<u32>) -> String {
    crc.map_or("-".to_owned(), |crc| format!("{crc:08x}"))
}

/// `<key>/manifest`, written last: a line of header, then `source`, size and date (`-`: unknown) of the archive, CRC32 of
/// its list; `file`, size and CRC32 (`-`: none) in the archive, size on disk (`-`: not kept) and name of each file,
/// sorted by name; `last_used` and seconds since the Unix epoch. No path: the CD follows its archive wherever it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Manifest {
    source: Stat,
    listing: u32,
    files: Vec<Kept>,
    last_used: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    size: u64,
    crc32: Option<u32>,
    written: Option<u64>,
    name: String,
}

impl Manifest {
    fn bytes(&self) -> Vec<u8> {
        let or_dash = |n: Option<String>| n.unwrap_or_else(|| "-".to_owned());
        let mut text = format!(
            "{HEADER}\nsource\t{}\t{}\t{:08x}\n",
            self.source.size,
            or_dash(self.source.mtime.map(|t| t.to_string())),
            self.listing
        );
        for file in &self.files {
            text += &format!(
                "file\t{}\t{}\t{}\t{}\n",
                file.size,
                crc_text(file.crc32),
                or_dash(file.written.map(|n| n.to_string())),
                file.name
            );
        }
        text += &format!("last_used\t{}\n", self.last_used);
        text.into_bytes()
    }

    /// Anything unexpected: no manifest, so no CD.
    fn read(path: &Path) -> Option<Self> {
        if !fs::symlink_metadata(path).ok()?.is_file() {
            return None;
        }
        let bytes = read_bounded(path, MAX_MANIFEST_BYTES).ok()?;
        let text = std::str::from_utf8(&bytes).ok()?;
        let mut lines = text
            .strip_prefix(HEADER)?
            .strip_prefix('\n')?
            .strip_suffix('\n')?
            .split('\n')
            .map(|line| line.split('\t').collect::<Vec<_>>());
        let crc = |text: &str| u32::from_str_radix(text, 16).ok();
        let ["source", size, mtime, listing] = *lines.next()? else {
            return None;
        };
        let mut manifest = Self {
            source: Stat {
                size: size.parse().ok()?,
                mtime: optional(mtime, |t| t.parse().ok())?,
            },
            listing: crc(listing)?,
            files: Vec::new(),
            last_used: 0,
        };
        for line in lines {
            match *line {
                ["file", size, crc32, written, name] => manifest.files.push(Kept {
                    size: size.parse().ok()?,
                    crc32: optional(crc32, crc)?,
                    written: optional(written, |t| t.parse().ok())?,
                    name: name.to_owned(),
                }),
                ["last_used", seconds] => manifest.last_used = seconds.parse().ok()?,
                _ => return None,
            }
        }
        // One spelling, nothing missing, nothing after.
        (manifest.bytes() == bytes).then_some(manifest)
    }
}

/// `-`: `Some(None)`. `None`: malformed.
fn optional<T>(text: &str, parse: impl Fn(&str) -> Option<T>) -> Option<Option<T>> {
    if text == "-" {
        Some(None)
    } else {
        parse(text).map(Some)
    }
}

#[cfg(test)]
mod tests;
