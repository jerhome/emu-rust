//! Copies handed to a DOS core in place of a `.7z` it does not read (ADR 0027, design v8.1 §3.3): the whole archive as a
//! stored `.zip`, in a folder of its own beside the snapshots of game folders.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Instant, UNIX_EPOCH};

use zip::result::ZipError;

use crate::archive::{ArchiveError, MAX_ARCHIVE_FILE_BYTES};
use crate::content::ArchiveEntry;
use crate::crash;
use crate::error::RuntimeError;
use crate::eviction::Purpose;
use crate::prepare::{Means, PrepareProgress, extraction_error};
use crate::saves::{FileMode, read_bounded, sync_dir, write_atomic, write_atomic_with};
use crate::sevenz::{
    Bounds, Listed, ListedKind, SevenZ, is_cancelled, open_regular, read_error, test_point,
    write_error,
};
use crate::snapshot::{SnapshotLimits, entry_component};
use crate::stored_zip::StoredZip;
use crate::work_lock::{Attempt, GameLocks, Mode};
use crate::workcopy::now_seconds;

/// Sub-folder of `<cache_dir>/<core_id>/`: a game folder of the same name has its snapshot outside it.
const FOLDER: &str = "from-7z";
const ZIP_SUFFIX: &str = ".zip";
/// After [`ZIP_SUFFIX`].
const MANIFEST_SUFFIX: &str = ".manifest";
const HEADER: &str = "emu-rust 7z copy 1";
const MAX_MANIFEST_BYTES: usize = 512;
/// Conversions of one launch, when the archive changes or the copy disappears meanwhile.
const MAX_BUILDS: u32 = 3;

/// Folder of the copies made from a `.7z` for one core, which may not exist. Only [`clear_zip_copies`] deletes in it.
pub fn zip_copies_dir(cache_core_dir: &Path) -> PathBuf {
    cache_core_dir.join(FOLDER)
}

/// `<cache_core_dir>/from-7z/<save_name>.zip`, with `cache_core_dir` = `<cache_dir>/<core_id>` and `save_name` =
/// `GameIdentity::save_name`: the core names its `.pure.zip` after this file.
pub fn zip_copy_path(cache_core_dir: &Path, save_name: &str) -> PathBuf {
    zip_copies_dir(cache_core_dir).join(format!("{save_name}.zip"))
}

/// Result of [`clear_zip_copies`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ZipCopiesCleared {
    pub removed: u64,
    /// Kept: another window is playing the game.
    pub in_use: u64,
}

/// « Vider le cache DOS », for the copies made from a `.7z`: each one under its lock, those of a game being played are
/// kept and counted. The progress of the games is elsewhere and is not touched, nor are the snapshots of game folders.
///
/// An error about one copy (its lock cannot be created, for instance: it may be in use) does not stop the others; the
/// first one is returned at the end.
pub fn clear_zip_copies(cache_core_dir: &Path) -> io::Result<ZipCopiesCleared> {
    let dir = zip_copies_dir(cache_core_dir);
    match check_folder(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(ZipCopiesCleared::default()),
        checked => checked?,
    }
    let mut games = BTreeSet::new();
    for item in fs::read_dir(&dir)? {
        let item = item?;
        if !item.file_type()?.is_dir()
            && let Some(game) = item.file_name().to_str().and_then(owner)
        {
            games.insert(game.to_owned());
        }
    }
    let mut cleared = ZipCopiesCleared::default();
    let mut failure = None;
    for game in games {
        let files = CopyFiles::new(&dir, &game);
        let deleted = match files.lock(Mode::Exclusive) {
            Attempt::Held(_lock) => {
                let there = fs::symlink_metadata(&files.zip).is_ok();
                files.delete().map(|()| cleared.removed += u64::from(there))
            }
            Attempt::Busy => {
                cleared.in_use += 1;
                Ok(())
            }
            Attempt::Impossible(e) => Err(e),
        };
        if let Err(e) = deleted {
            failure.get_or_insert(e);
        }
    }
    failure.map_or(Ok(cleared), Err)
}

/// A copy that can be made again, seen by who needs room (`eviction.rs`).
pub(crate) struct OldCopy {
    files: CopyFiles,
    /// With its manifest.
    pub size: u64,
    /// Seconds since the Unix epoch.
    pub last_used: u64,
}

impl OldCopy {
    pub fn lock_file(&self) -> PathBuf {
        self.files.lock_file()
    }

    /// Under the exclusive lock: nobody played it, nor made it again, since it was listed.
    pub fn is_unused_since(&self) -> bool {
        self.files.last_used() == Some(self.last_used)
    }

    /// Now.
    pub fn occupied(&self) -> u64 {
        self.files.size()
    }

    /// Under the exclusive lock.
    pub fn delete(&self) -> io::Result<()> {
        self.files.delete()
    }
}

/// Size of all the copies of one core, and each of them, without what dead processes were writing: it is deleted on the
/// way, or only left out.
pub(crate) fn old_copies(cache_core_dir: &Path, purpose: Purpose) -> (u64, Vec<OldCopy>) {
    let dir = zip_copies_dir(cache_core_dir);
    if check_folder(&dir).is_err() {
        return (0, Vec::new());
    }
    let unfinished: BTreeSet<String> = list(&dir)
        .iter()
        .filter(|(name, _)| is_temporary(name))
        .filter_map(|(name, _)| owner(name).map(str::to_owned))
        .collect();
    let mut dead = BTreeSet::new();
    for game in unfinished {
        let files = CopyFiles::new(&dir, &game);
        if let Attempt::Held(_lock) = files.lock(Mode::Exclusive) {
            if purpose == Purpose::Foresee {
                dead.insert(game);
            } else if let Err(e) = files.delete_temporary() {
                tracing::warn!("unfinished copy of a .7z kept: {}", e.kind());
            }
        }
    }
    let mut total = 0u64;
    let mut sizes: BTreeMap<String, u64> = BTreeMap::new();
    for (name, size) in list(&dir) {
        if is_temporary(&name) && owner(&name).is_some_and(|game| dead.contains(game)) {
            continue;
        }
        total = total.saturating_add(size);
        if let Some(game) = owner(&name) {
            let of_game = sizes.entry(game.to_owned()).or_default();
            *of_game = of_game.saturating_add(size);
        }
    }
    let copies = sizes.into_iter().filter_map(|(game, size)| {
        let files = CopyFiles::new(&dir, &game);
        let last_used = files.last_used()?;
        Some(OldCopy {
            files,
            size,
            last_used,
        })
    });
    (total, copies.collect())
}

/// A real folder: through a link, files that are not ours would be deleted or replaced.
pub(crate) fn check_folder(dir: &Path) -> io::Result<()> {
    if fs::symlink_metadata(dir)?.is_dir() {
        Ok(())
    } else {
        Err(io::ErrorKind::NotADirectory.into())
    }
}

/// The game a file of the folder belongs to, if it is one of ours.
fn owner(name: &str) -> Option<&str> {
    let finished = |name: &'_ str| -> Option<usize> {
        let stem = name
            .strip_suffix(MANIFEST_SUFFIX)
            .unwrap_or(name)
            .strip_suffix(ZIP_SUFFIX)?;
        (!stem.is_empty()).then_some(stem.len())
    };
    if let Some(name) = name.strip_prefix('.')
        && let Some((name, tail)) = name.rsplit_once(".tmp-")
        && !tail.is_empty()
        && tail.bytes().all(|b| b.is_ascii_digit())
        && let Some(len) = finished(name)
    {
        return Some(&name[..len]);
    }
    finished(name).map(|len| &name[..len])
}

/// Among the names that have an [`owner`].
fn is_temporary(name: &str) -> bool {
    name.starts_with('.') && !name.ends_with(ZIP_SUFFIX) && !name.ends_with(MANIFEST_SUFFIX)
}

/// Names and sizes of the regular files of the folder; what cannot be read is left out.
fn list(dir: &Path) -> Vec<(String, u64)> {
    let Ok(items) = fs::read_dir(dir) else {
        return Vec::new();
    };
    items
        .flatten()
        .filter_map(|item| {
            let meta = item.metadata().ok().filter(fs::Metadata::is_file)?;
            Some((item.file_name().to_str()?.to_owned(), meta.len()))
        })
        .collect()
}

/// The files of one game.
struct CopyFiles {
    dir: PathBuf,
    game: String,
    zip: PathBuf,
    manifest: PathBuf,
}

impl CopyFiles {
    fn new(dir: &Path, game: &str) -> Self {
        let zip = format!("{game}{ZIP_SUFFIX}");
        Self {
            manifest: dir.join(format!("{zip}{MANIFEST_SUFFIX}")),
            zip: dir.join(zip),
            dir: dir.to_owned(),
            game: game.to_owned(),
        }
    }

    /// The file is never deleted: two processes would end up locking two different ones.
    fn lock(&self, mode: Mode) -> Attempt {
        GameLocks::try_acquire_files([self.lock_file()], mode)
    }

    fn lock_file(&self) -> PathBuf {
        self.dir.join(format!(".{}.lock", self.game))
    }

    /// Without a readable manifest, the date of the file. `None`: there is no copy.
    fn last_used(&self) -> Option<u64> {
        let meta = fs::symlink_metadata(&self.zip).ok()?;
        if !meta.is_file() {
            return None;
        }
        let modified = || {
            let since = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some(since.as_secs())
        };
        let noted = Manifest::read(&self.manifest).map(|m| m.last_used);
        Some(noted.or_else(modified).unwrap_or(0))
    }

    /// Of all the files of the game, the temporary ones too.
    fn size(&self) -> u64 {
        list(&self.dir)
            .iter()
            .filter(|(name, _)| owner(name) == Some(&self.game))
            .fold(0, |sum, (_, size)| sum.saturating_add(*size))
    }

    /// The manifest first: it must never stand beside a copy that is not its own.
    fn delete(&self) -> io::Result<()> {
        for path in [&self.manifest, &self.zip] {
            remove(path)?;
            crash::step();
        }
        self.delete_temporary()?;
        crash::step();
        sync_dir(&self.dir);
        Ok(())
    }

    /// What a dead process was writing.
    fn delete_temporary(&self) -> io::Result<()> {
        for item in fs::read_dir(&self.dir)? {
            let item = item?;
            let name = item.file_name();
            if name
                .to_str()
                .is_some_and(|n| is_temporary(n) && owner(n) == Some(&self.game))
            {
                remove(&item.path())?;
            }
        }
        Ok(())
    }
}

/// A link is removed itself, not what it points to.
fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// The conversion of one archive, or the search of the copy it left.
pub(crate) struct Conversion<'a> {
    pub archive: &'a Path,
    /// `<cache_dir>/<core_id>`.
    pub cache_core_dir: &'a Path,
    pub save_name: &'a str,
    /// The whole cache.
    pub cache_bytes: u64,
    pub limits: SnapshotLimits,
    pub means: &'a Means<'a>,
}

/// A copy to hand to the core.
#[derive(Debug)]
pub(crate) struct ReadyCopy {
    pub path: PathBuf,
    /// Shared, for as long as the core may read the copy. Empty when no lock is possible.
    pub lock: GameLocks,
}

impl Conversion<'_> {
    /// The copy left by an earlier launch if it is still that of the archive, a new one otherwise. After any error, no
    /// copy or the earlier one.
    pub fn prepare(&self) -> Result<ReadyCopy, RuntimeError> {
        let dir = zip_copies_dir(self.cache_core_dir);
        self.make_folder(&dir)
            .map_err(|e| self.error(write_error(e)))?;
        let files = CopyFiles::new(&dir, self.save_name);
        let mut source = Source::new(self.archive, self.means.cancel);
        let mut deadline = Instant::now() + self.means.copies_wait;
        let mut builds = 0;
        loop {
            let attempt = match files.lock(Mode::Shared) {
                Attempt::Held(lock) => {
                    if self.is_current(&files, &mut source)? {
                        return Ok(ReadyCopy {
                            path: files.zip,
                            lock,
                        });
                    }
                    drop(lock);
                    files.lock(Mode::Exclusive)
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
                    if !self.is_current(&files, &mut source)? {
                        self.build(&files)?;
                        builds += 1;
                        deadline = Instant::now() + self.means.copies_wait;
                    }
                    drop(lock);
                    crash::between_locks();
                    continue;
                }
                Attempt::Busy => {}
                Attempt::Impossible(e) => {
                    // Nothing would be lost: no question to the user.
                    tracing::warn!("copy of a .7z used without a lock: {}", e.kind());
                    while !self.is_current(&files, &mut source)? {
                        if builds == MAX_BUILDS {
                            return Err(self.error(ArchiveError::Changed));
                        }
                        self.build(&files)?;
                        builds += 1;
                    }
                    return Ok(ReadyCopy {
                        path: files.zip,
                        lock: GameLocks::default(),
                    });
                }
            }
            if !self
                .means
                .pause(Some(deadline))
                .map_err(|e| self.error(e))?
            {
                return Err(self.in_use());
            }
        }
    }

    fn error(&self, source: ArchiveError) -> RuntimeError {
        extraction_error(self.archive, source)
    }

    fn in_use(&self) -> RuntimeError {
        RuntimeError::WorkingCopiesInUse {
            game: self.save_name.to_owned(),
        }
    }

    fn make_folder(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(self.cache_core_dir)?;
        match fs::create_dir(dir) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        check_folder(dir)
    }

    /// Whether the copy is that of the archive as it is now; its use is then noted. Under a lock.
    fn is_current(&self, files: &CopyFiles, source: &mut Source<'_>) -> Result<bool, RuntimeError> {
        let Some(noted) = Manifest::read(&files.manifest) else {
            return Ok(false);
        };
        let whole = fs::symlink_metadata(&files.zip)
            .is_ok_and(|m| m.is_file() && m.len() == noted.zip_size);
        if !whole {
            return Ok(false);
        }
        let mut stat = source.stat().map_err(|e| self.error(read_error(e)))?;
        if stat.size != noted.source.size {
            return Ok(false);
        }
        if stat.mtime.is_none() || stat.mtime != noted.source.mtime {
            let (read, crc) = source.stat_and_crc().map_err(|e| self.error(e))?;
            if (read.size, crc) != (noted.source.size, noted.crc) {
                return Ok(false);
            }
            stat = read;
        }
        let used = Manifest {
            source: stat,
            last_used: now_seconds(),
            ..noted
        };
        if let Err(e) = write_atomic(&files.manifest, &used.bytes(), FileMode::Default) {
            tracing::warn!("use of a DOS copy not noted: {}", e.kind());
        }
        Ok(true)
    }

    /// Under the exclusive lock, unless there is none. Everything that can be refused is, before the old copy goes.
    fn build(&self, files: &CopyFiles) -> Result<(), RuntimeError> {
        let error = |e| self.error(e);
        let _held = self.means.hold_gate().map_err(error)?;
        let bounds = Bounds {
            archive: MAX_ARCHIVE_FILE_BYTES,
            entries: self.limits.max_files as usize,
            entry: self.limits.max_bytes,
            block: self.limits.max_bytes,
        };
        let mut archive =
            SevenZ::open_within(self.archive, self.means.cancel, bounds).map_err(error)?;
        let plan = Plan::new(archive.listed(), self.limits.max_depth)?;
        let needed = plan
            .files
            .iter()
            .fold(0u64, |sum, f| sum.saturating_add(f.declared));
        if needed > self.limits.max_bytes {
            return Err(error(ArchiveError::ContentTooLarge));
        }
        if needed > self.cache_bytes {
            return Err(RuntimeError::CacheTooSmall {
                archive: self
                    .archive
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                needed,
                limit: self.cache_bytes,
            });
        }
        let wanted: Vec<&ArchiveEntry> = plan.files.iter().collect();
        let total = archive.pass_size(&wanted).map_err(error)?;
        // Of the file being decoded, and from before: one changed meanwhile will not match.
        let file = archive.file().map_err(|e| error(read_error(e)))?;
        let stat = Stat::of(&file.metadata().map_err(|e| error(read_error(e)))?);
        let crc = crc_of(file, self.means.cancel).map_err(error)?;

        if fs::symlink_metadata(&files.zip).is_ok_and(|m| m.is_dir()) {
            return Err(error(ArchiveError::Io(io::Error::other(
                "a folder is in the place of the copy in the cache",
            ))));
        }
        if let Some(room) = self.means.room {
            // The old copy goes in any case.
            let total = room
                .make(needed, files.size(), None, self.means.cancel)
                .map_err(error)?;
            self.means.note_over_limit(total);
        }
        files.delete().map_err(|e| error(write_error(e)))?;
        let mut failure = None;
        let written = write_atomic_with(&files.zip, FileMode::Default, |file| {
            self.write(file, &mut archive, &plan, &wanted, total)
                .map_err(|e| {
                    failure = Some(e);
                    io::Error::other("conversion failed")
                })
        });
        if let Some(e) = failure {
            return Err(error(e));
        }
        let zip_size = written
            .and_then(|()| fs::symlink_metadata(&files.zip))
            .map_err(|e| error(write_error(e)))?
            .len();
        if plan.links + plan.deletions > 0 {
            tracing::warn!(
                links = plan.links,
                deletions = plan.deletions,
                "links and deletion marks of a .7z left out of its copy"
            );
        }
        let manifest = Manifest {
            source: stat,
            crc,
            zip_size,
            last_used: now_seconds(),
        };
        write_atomic(&files.manifest, &manifest.bytes(), FileMode::Default)
            .map_err(|e| error(write_error(e)))?;
        tracing::info!(
            files = plan.files.len(),
            bytes = needed,
            ".7z copied to a stored .zip"
        );
        Ok(())
    }

    fn write(
        &self,
        file: &mut File,
        archive: &mut SevenZ<'_>,
        plan: &Plan,
        wanted: &[&ArchiveEntry],
        total: u64,
    ) -> Result<(), ArchiveError> {
        let refused = |e: ZipError| write_error(e.into());
        let mut zip = StoredZip::new(file);
        for folder in &plan.folders {
            zip.folder(folder).map_err(refused)?;
        }
        archive.extract_each(
            wanted,
            &mut |k, fill| {
                let entry = wanted[k];
                zip.file(&entry.name, entry.declared, plan.mtimes[k])
                    .map_err(refused)?;
                fill(&mut zip)
            },
            &mut |done, k| {
                let name = &wanted[k].name;
                (self.means.progress)(PrepareProgress {
                    done,
                    total,
                    entry: name.rsplit('/').next().unwrap_or(name),
                });
            },
        )?;
        zip.finish().map_err(refused)
    }
}

/// What goes in the zip, names checked.
#[derive(Default)]
struct Plan {
    /// With the final `/`.
    folders: Vec<String>,
    /// `name`: the whole path.
    files: Vec<ArchiveEntry>,
    /// Those of `files`.
    mtimes: Vec<Option<u128>>,
    links: usize,
    deletions: usize,
}

/// A path already taken.
struct Taken {
    /// As first written: the key ignores the case.
    path: String,
    folder: bool,
    /// Has an entry of its own, besides being the folder of others.
    listed: bool,
}

impl Plan {
    /// No name is ever changed: two files would become one, or the game would not find its own.
    fn new<'a>(
        entries: impl Iterator<Item = Listed<'a>>,
        max_depth: u32,
    ) -> Result<Self, RuntimeError> {
        let mut plan = Self::default();
        let mut taken: HashMap<String, Taken> = HashMap::new();
        for entry in entries {
            let folder = match entry.kind {
                ListedKind::File => false,
                ListedKind::Folder => true,
                ListedKind::Link => {
                    plan.links += 1;
                    continue;
                }
                ListedKind::Deletion => {
                    plan.deletions += 1;
                    continue;
                }
            };
            let refused = || RuntimeError::UnrepresentableName(PathBuf::from(entry.path));
            let path = if folder {
                entry.path.strip_suffix('/').unwrap_or(entry.path)
            } else {
                entry.path
            };
            let separators = path.bytes().filter(|&b| b == b'/').count();
            if separators + usize::from(folder) > max_depth as usize {
                return Err(RuntimeError::SnapshotTooLarge {
                    limit: u64::from(max_depth),
                });
            }
            let valid = |c: &str| entry_component(c.as_ref()).is_some() && !c.contains(':');
            if !path.split('/').all(valid) {
                return Err(refused());
            }
            // The folders it is in, then itself.
            for (end, _) in path.match_indices('/') {
                let parent = &path[..end];
                let known = taken.entry(parent.to_lowercase()).or_insert_with(|| Taken {
                    path: parent.to_owned(),
                    folder: true,
                    listed: false,
                });
                if !known.folder || known.path != parent {
                    return Err(refused());
                }
            }
            match taken.entry(path.to_lowercase()) {
                Entry::Vacant(free) => {
                    free.insert(Taken {
                        path: path.to_owned(),
                        folder,
                        listed: true,
                    });
                }
                Entry::Occupied(mut known) => {
                    let known = known.get_mut();
                    if !folder || !known.folder || known.listed || known.path != path {
                        return Err(refused());
                    }
                    known.listed = true;
                }
            }
            if folder {
                plan.folders.push(format!("{path}/"));
            } else {
                plan.files.push(ArchiveEntry {
                    index: entry.index,
                    name: path.to_owned(),
                    declared: entry.size,
                });
                plan.mtimes.push(entry.mtime);
            }
        }
        Ok(plan)
    }
}

/// Of an archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stat {
    pub size: u64,
    /// Nanoseconds since the Unix epoch.
    pub mtime: Option<u128>,
}

impl Stat {
    pub fn of(meta: &fs::Metadata) -> Self {
        Self {
            size: meta.len(),
            mtime: meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos()),
        }
    }
}

/// The archive of the user, read whole at most once per state of the file.
struct Source<'a> {
    path: &'a Path,
    cancel: &'a AtomicBool,
    known: Option<(Stat, u32)>,
}

impl<'a> Source<'a> {
    fn new(path: &'a Path, cancel: &'a AtomicBool) -> Self {
        Self {
            path,
            cancel,
            known: None,
        }
    }

    fn stat(&self) -> io::Result<Stat> {
        fs::metadata(self.path).map(|meta| Stat::of(&meta))
    }

    /// Of one file: another may take the path between two looks.
    fn stat_and_crc(&mut self) -> Result<(Stat, u32), ArchiveError> {
        let file = open_regular(self.path).map_err(read_error)?;
        let stat = Stat::of(&file.metadata().map_err(read_error)?);
        if let Some(known) = self.known.filter(|(s, _)| *s == stat && s.mtime.is_some()) {
            return Ok(known);
        }
        let known = (stat, crc_of(file, self.cancel)?);
        self.known = Some(known);
        Ok(known)
    }
}

/// From the start of `file`, wherever it is.
pub(crate) fn crc_of(mut file: File, cancel: &AtomicBool) -> Result<u32, ArchiveError> {
    file.rewind().map_err(read_error)?;
    let mut hasher = crc32fast::Hasher::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        test_point::reached(cancel);
        if is_cancelled(cancel) {
            return Err(ArchiveError::Cancelled);
        }
        match file.read(&mut buf) {
            Ok(0) => return Ok(hasher.finalize()),
            Ok(n) => hasher.update(&buf[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(read_error(e)),
        }
    }
}

/// `<save_name>.zip.manifest`: a line of header, then `source`, size, date (`-`: unknown) and CRC32 of the `.7z`; `zip`
/// and the size of the copy; `last_used` and seconds since the Unix epoch. No path: moving the archive keeps the copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Manifest {
    source: Stat,
    crc: u32,
    zip_size: u64,
    last_used: u64,
}

impl Manifest {
    fn bytes(&self) -> Vec<u8> {
        let mtime = self.source.mtime.map_or("-".to_owned(), |t| t.to_string());
        format!(
            "{HEADER}\nsource\t{}\t{mtime}\t{:08x}\nzip\t{}\nlast_used\t{}\n",
            self.source.size, self.crc, self.zip_size, self.last_used
        )
        .into_bytes()
    }

    /// Anything unexpected: no manifest, so no copy.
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
            .split('\n');
        let mut fields = |name: &str| {
            let line = lines.next()?.strip_prefix(name)?.strip_prefix('\t')?;
            Some(line.split('\t').collect::<Vec<_>>())
        };
        let (source, zip, used) = (fields("source")?, fields("zip")?, fields("last_used")?);
        let ([size, mtime, crc], [zip_size], [last_used]) =
            (source.as_slice(), zip.as_slice(), used.as_slice())
        else {
            return None;
        };
        let manifest = Self {
            source: Stat {
                size: size.parse().ok()?,
                mtime: match *mtime {
                    "-" => None,
                    text => Some(text.parse().ok()?),
                },
            },
            crc: u32::from_str_radix(crc, 16).ok()?,
            zip_size: zip_size.parse().ok()?,
            last_used: last_used.parse().ok()?,
        };
        // One spelling, nothing after.
        (manifest.bytes() == bytes).then_some(manifest)
    }
}

#[cfg(test)]
mod tests;
