//! Identity of working copies (`<saves>/<core_id>/<game>[ (n)].disks/`, see `media.rs`). A manifest in the folder
//! records, for each copy, the source it was made from, so that two games with the same name, or a source
//! replaced by another version, never reuse (and keep writing into) the progress held by another source's copy.
//!
//! Source identity = content: size + CRC32 of the whole source file (for a zip entry: of the zip, plus the entry
//! name). The canonical path and the mtime are recorded too: when path, size and mtime are all unchanged the
//! recorded CRC32 is trusted and the file is not read (a normal launch only `stat`s its sources); otherwise the
//! source is hashed once. A moved or touched source with the same content keeps its copies; a source whose
//! content changed gets new ones. CRC32 is not collision resistant, which is fine here: the threat is an honest
//! mix-up between two images, not a forged one.

use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::archive::ArchiveError;
use crate::content::{self, ArchiveEntry, Limits, accepts, io_error};
use crate::error::{RuntimeError, file_name};
use crate::media::{
    AddedRules, MAX_MEDIA_IMAGES, OpenArchive, accepts_ext, archive_images, archive_kind, has_ext,
    is_playlist, too_many,
};
use crate::prepare::{Extracted, Means, extraction_error, must_stop};
use crate::saves::{FileMode, game_name_from_str, read_bounded, write_atomic_with};
use crate::sevenz::is_cancelled;

/// Hidden file in each working-copy folder.
pub(crate) const MANIFEST_NAME: &str = ".emu-rust-disks";
const HEADER: &[u8] = b"emu-rust working copies 1";
/// Every copy comes from a `.7z` ([`SevenZipFolder`]); unreadable for the versions before 8.1, which leave it alone.
const HEADER_SEVEN_ZIP: &[u8] = b"emu-rust working copies 2";
const MAX_MANIFEST_BYTES: usize = 256 * 1024;
/// Set entries (≤ 32) + disks added from the menu (the core's list holds at most 32 images, so this bound is never
/// reached in practice); anything longer was not written by us.
pub(crate) const MAX_MANIFEST_ENTRIES: usize = 4 * MAX_MEDIA_IMAGES;

/// Why a copy is in the folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    /// Part of the disk set the folder was prepared for.
    Set,
    /// Added from the disk menu during a session; reused when the same source is added again.
    Added,
}

/// What a folder records. One type for every reader and writer, so that none of them loses the format.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub entries: Vec<ManifestEntry>,
    /// `Some` = format v2; never set when an entry is `Added` or does not come from a `.7z`.
    pub seven_zip: Option<SevenZipFolder>,
}

/// A folder made only of files taken out of `.7z` archives: its untouched copies can be made again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SevenZipFolder {
    /// `save_name` at the creation; never changes, it names the lock (`work_lock.rs`).
    pub game: String,
    /// Seconds since 1970 (UTC).
    pub last_used: u64,
}

/// An entry of a `.7z` as extracted, to tell later whether its copy was written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SevenZipEntry {
    pub size: u64,
    pub crc32: u32,
}

impl Manifest {
    /// Same folder, used at another time.
    pub fn is_but_for_its_use(&self, other: &Self) -> bool {
        let without = |m: &Self| {
            let mut m = m.clone();
            if let Some(folder) = &mut m.seven_zip {
                folder.last_used = 0;
            }
            encode(&m)
        };
        without(self) == without(other)
    }

    /// Whether the entries allow the format v2.
    pub fn only_seven_zip(entries: &[ManifestEntry]) -> bool {
        !entries.is_empty()
            && entries
                .iter()
                .all(|e| e.origin == Origin::Set && e.seven_zip.is_some())
    }
}

pub(crate) fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// One working copy and the identity of its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ManifestEntry {
    pub origin: Origin,
    /// File name in the folder (a `disk_file_name`, checked when read back).
    pub copy: String,
    /// Archive entry the copy was extracted from.
    pub entry: Option<String>,
    /// Only written in a v2 manifest.
    pub seven_zip: Option<SevenZipEntry>,
    path: Vec<u8>,
    size: u64,
    mtime: Option<u128>,
    crc: u32,
}

impl ManifestEntry {
    pub fn new(
        origin: Origin,
        copy: String,
        entry: Option<String>,
        source: &mut Source<'_>,
    ) -> Result<Self, RuntimeError> {
        let crc = source.crc()?;
        Ok(Self {
            origin,
            copy,
            entry,
            seven_zip: None,
            path: source.key.clone(),
            size: source.size,
            mtime: source.mtime,
            crc,
        })
    }

    /// « Reprendre » (2.1): an orphan copy becomes an added disk without a recorded source. Such an entry never
    /// matches a source (`Source::matches`), so it is only reached through the disk menu.
    pub fn adopted(copy: String, size: u64) -> Self {
        Self {
            origin: Origin::Added,
            copy,
            entry: None,
            seven_zip: None,
            path: Vec::new(),
            size,
            mtime: None,
            crc: 0,
        }
    }

    /// Same file, as on a file system that ignores the case.
    pub fn is_named(&self, copy: &str) -> bool {
        self.copy.eq_ignore_ascii_case(copy)
    }

    /// Recorded source path; `None` for an adopted orphan.
    pub fn source_path(&self) -> Option<PathBuf> {
        (!self.path.is_empty()).then(|| path_from_key(&self.path))
    }

    /// Replaces the recorded source path (`relocate_identities`); size, date and CRC32 stay valid for a moved file.
    pub fn set_source_key(&mut self, key: Vec<u8>) {
        self.path = key;
    }

    /// Size and CRC32 of the recorded source (rule 3 of the game identity, `identity.rs`).
    pub fn source_size_crc(&self) -> (u64, u32) {
        (self.size, self.crc)
    }

    /// Raw path key of the recorded source (empty for an adopted orphan).
    pub fn source_key(&self) -> &[u8] {
        &self.path
    }

    /// Records the current path / mtime of a source found identical, so the next launch takes the fast path.
    pub fn refresh(&mut self, source: &Source<'_>) {
        self.path.clone_from(&source.key);
        self.size = source.size;
        self.mtime = source.mtime;
        if let Some(crc) = source.crc {
            self.crc = crc;
        }
    }
}

/// A user file a copy is made from (only ever read).
#[derive(Debug)]
pub(crate) struct Source<'c> {
    pub path: PathBuf,
    key: Vec<u8>,
    pub size: u64,
    mtime: Option<u128>,
    crc: Option<u32>,
    max_read: u64,
    /// Read instead of `path`, which another file may have taken since.
    file: Option<File>,
    cancel: &'c AtomicBool,
}

impl<'c> Source<'c> {
    pub fn open(path: &Path, max_read: u64, cancel: &'c AtomicBool) -> Result<Self, RuntimeError> {
        let meta = fs::metadata(path).map_err(|e| io_error(path, e))?;
        if !meta.is_file() {
            return Err(RuntimeError::InvalidMediaSet(format!(
                "{} is not a file",
                file_name(path)
            )));
        }
        Ok(Self::new(path, &meta, None, max_read, cancel))
    }

    /// The source is `file`, open since before anything was read in it.
    fn opened(
        path: &Path,
        file: File,
        max_read: u64,
        cancel: &'c AtomicBool,
    ) -> Result<Self, RuntimeError> {
        let meta = file.metadata().map_err(|e| io_error(path, e))?;
        Ok(Self::new(path, &meta, Some(file), max_read, cancel))
    }

    fn new(
        path: &Path,
        meta: &fs::Metadata,
        file: Option<File>,
        max_read: u64,
        cancel: &'c AtomicBool,
    ) -> Self {
        Self {
            path: path.to_path_buf(),
            key: source_key(path),
            size: meta.len(),
            mtime: meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos()),
            crc: None,
            max_read,
            file,
            cancel,
        }
    }

    fn crc(&mut self) -> Result<u32, RuntimeError> {
        if let Some(crc) = self.crc {
            return Ok(crc);
        }
        let file = match &self.file {
            Some(file) => file.try_clone().and_then(|mut file| {
                file.rewind()?;
                Ok(file)
            }),
            None => File::open(&self.path),
        }
        .map_err(|e| io_error(&self.path, e))?;
        let mut reader = file.take(self.max_read);
        let mut hasher = crc32fast::Hasher::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            if is_cancelled(self.cancel) {
                return Err(extraction_error(&self.path, ArchiveError::Cancelled));
            }
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => hasher.update(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(io_error(&self.path, e)),
            }
        }
        let crc = hasher.finalize();
        self.crc = Some(crc);
        Ok(crc)
    }

    /// Same content as the source recorded in `entry` (see the module docs for when the file is read).
    pub fn matches(&mut self, entry: &ManifestEntry) -> Result<bool, RuntimeError> {
        // An adopted orphan has no source: never reused for one, whatever its CRC field says.
        if entry.size != self.size || entry.path.is_empty() {
            return Ok(false);
        }
        if entry.path == self.key && entry.mtime.is_some() && entry.mtime == self.mtime {
            return Ok(true);
        }
        Ok(self.crc()? == entry.crc)
    }
}

/// [`path_key`] of a source, as its copies record it.
pub(crate) fn source_key(path: &Path) -> Vec<u8> {
    let canonical = fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf());
    path_key(&canonical)
}

/// Bytes of a (canonical) path as recorded in manifests: exact on Unix, UTF-8 (lossy) elsewhere.
#[cfg(unix)]
pub(crate) fn path_key(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
pub(crate) fn path_key(path: &Path) -> Vec<u8> {
    path.to_string_lossy().as_bytes().to_vec()
}

/// Inverse of [`path_key`].
#[cfg(unix)]
pub(crate) fn path_from_key(key: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(key))
}

#[cfg(not(unix))]
pub(crate) fn path_from_key(key: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(key).into_owned())
}

/// One image to stage: a whole source file, or one entry of an archive source.
pub(crate) struct PlanItem {
    pub src: usize,
    pub entry: Option<ArchiveEntry>,
}

/// Sources of a set, opened and listed (archive entries) before anything is written.
pub(crate) struct Plan<'c> {
    pub sources: Vec<Source<'c>>,
    pub archives: Vec<Option<OpenArchive<'c>>>,
    /// Why each source, an archive, could not be opened and is copied whole.
    unopened: Vec<Option<RuntimeError>>,
    pub items: Vec<PlanItem>,
    /// One file out of an archive that may hold a set: a folder with the copies of the whole set fits too, when it has
    /// this one, and keeps the others.
    pub one_of_set: bool,
}

/// An archive entry worth extracting: an image the core accepts, never a playlist nor another archive.
pub(crate) fn archived_image_accepted(exts: &[String], name: &str) -> bool {
    match name.rsplit_once('.') {
        Some((_, ext)) => {
            !["m3u", "m3u8", "zip", "7z"]
                .iter()
                .any(|x| ext.eq_ignore_ascii_case(x))
                && accepts_ext(exts, ext)
        }
        None => false,
    }
}

impl<'c> Plan<'c> {
    /// Same rules as `Stage::add_source` (design v3.0 §3.5.1, direct sources excluded by the caller): an archive
    /// holding images the core accepts gives up to `max_per_archive` of them (more than [`MAX_MEDIA_IMAGES`] in a set
    /// is an error); an archive without any is copied whole when the core reads its format, refused otherwise; any
    /// other file is copied whole, at most `max_copy` bytes. `added`: archive rules of an added computer.
    pub fn new(
        paths: &[PathBuf],
        exts: &[String],
        limits: Limits,
        max_per_archive: usize,
        max_copy: u64,
        added: Option<&AddedRules>,
        means: &Means<'c>,
    ) -> Result<Self, RuntimeError> {
        let mut plan = Self {
            sources: Vec::new(),
            archives: Vec::new(),
            unopened: Vec::new(),
            items: Vec::new(),
            one_of_set: false,
        };
        for path in paths {
            let mut unopened = None;
            let src = plan.sources.len();
            if let Some(kind) = archive_kind(path) {
                let room = MAX_MEDIA_IMAGES
                    .saturating_sub(plan.items.len())
                    .min(max_per_archive);
                match archive_images(path, exts, limits, room, added, means) {
                    Ok(Some((archive, entries))) => {
                        if entries.len() > room && max_per_archive == MAX_MEDIA_IMAGES {
                            return Err(too_many());
                        }
                        let max = limits.max_archive_size;
                        plan.sources.push(match &archive {
                            OpenArchive::SevenZ(archive) => {
                                let file = archive.file().map_err(|e| io_error(path, e))?;
                                Source::opened(path, file, max, means.cancel)?
                            }
                            OpenArchive::Zip(_) | OpenArchive::Extracted(_) => {
                                Source::open(path, max, means.cancel)?
                            }
                        });
                        plan.archives.push(Some(archive));
                        plan.unopened.push(None);
                        plan.items
                            .extend(entries.into_iter().take(room).map(|entry| PlanItem {
                                src,
                                entry: Some(entry),
                            }));
                        continue;
                    }
                    Ok(None) if accepts_ext(exts, kind) => {}
                    Ok(None) => return Err(RuntimeError::NoContentInArchive(path.clone())),
                    Err(e) if must_stop(&e) => return Err(e),
                    // Invariant (2.0 behaviour kept): an archive refused by the inspection (too many entries, too
                    // large, corrupt) is still copied whole when the core reads its format.
                    Err(e) if accepts_ext(exts, kind) => {
                        tracing::warn!(
                            "archive not inspected ({}): copied whole, the core reads it",
                            e.without_path()
                        );
                        unopened = Some(e);
                    }
                    Err(e) => return Err(e),
                }
            }
            if plan.items.len() >= MAX_MEDIA_IMAGES {
                return Err(too_many());
            }
            plan.sources.push(whole(path, max_copy, means.cancel)?);
            plan.archives.push(None);
            plan.unopened.push(unopened);
            plan.items.push(PlanItem { src, entry: None });
        }
        Ok(plan)
    }

    /// The one file a console core gets: `path` whole, or the first entry of a `.zip` the core does not read
    /// (`opened`), in the order of the archive as in `content.rs`; playlists excepted, useless without their files.
    pub fn one_file(
        path: &Path,
        exts: &[String],
        opened: bool,
        limits: Limits,
        max_copy: u64,
        means: &Means<'c>,
    ) -> Result<Self, RuntimeError> {
        if !opened {
            let source = whole(path, max_copy, means.cancel)?;
            return Ok(Self::single(source, None, None));
        }
        let mut archive = content::open_archive(path, limits)?;
        let accept = |name: &str| accepts(exts, name) && !is_playlist(Path::new(name));
        let entry = content::accepted_entries(&mut archive, path, accept, 1)?
            .pop()
            .ok_or_else(|| RuntimeError::NoContentInArchive(path.to_path_buf()))?;
        let source = Source::open(path, limits.max_archive_size, means.cancel)?;
        Ok(Self::single(
            source,
            Some(OpenArchive::Zip(archive)),
            Some(entry),
        ))
    }

    /// Same for a file already taken out of a `.7z`.
    pub fn extracted(
        extracted: &Extracted,
        limits: Limits,
        means: &Means<'c>,
    ) -> Result<Self, RuntimeError> {
        if is_playlist(Path::new(&extracted.name)) {
            return Err(RuntimeError::NoContentInArchive(extracted.archive.clone()));
        }
        let file = extracted.dir.path().join(&extracted.name);
        let declared = fs::metadata(&file).map_err(|e| io_error(&file, e))?.len();
        let handle = extracted
            .handle
            .try_clone()
            .map_err(|e| io_error(&extracted.archive, e))?;
        let source = Source::opened(
            &extracted.archive,
            handle,
            limits.max_archive_size,
            means.cancel,
        )?;
        let entry = ArchiveEntry {
            index: 0,
            name: extracted.name.clone(),
            declared,
        };
        Ok(Self::single(
            source,
            Some(OpenArchive::Extracted(file)),
            Some(entry),
        ))
    }

    fn single(
        source: Source<'c>,
        archive: Option<OpenArchive<'c>>,
        entry: Option<ArchiveEntry>,
    ) -> Self {
        Self {
            sources: vec![source],
            archives: vec![archive],
            unopened: vec![None],
            one_of_set: entry.is_some(),
            items: vec![PlanItem { src: 0, entry }],
        }
    }

    pub fn has_unopened(&self) -> bool {
        self.unopened.iter().any(Option::is_some)
    }

    /// An archive that could not be opened, although `entries` holds what an earlier launch extracted from it: a whole
    /// copy beside would hide that progress, so the launch stops with the error of the archive.
    pub fn check_unopened(&mut self, entries: &[ManifestEntry]) -> Result<(), RuntimeError> {
        for (source, error) in self.sources.iter_mut().zip(&mut self.unopened) {
            if error.is_none() {
                continue;
            }
            for entry in entries.iter().filter(|e| e.entry.is_some()) {
                if entry.path == source.key || source.matches(entry)? {
                    return error.take().map_or(Ok(()), Err);
                }
            }
        }
        Ok(())
    }

    /// Every image comes out of a `.7z`: a new folder for them is a v2 one.
    pub fn only_seven_zip(&self) -> bool {
        !self.items.is_empty()
            && self.items.iter().all(|i| {
                self.archives[i.src]
                    .as_ref()
                    .is_some_and(OpenArchive::is_7z)
            })
    }

    /// The set entry of the folder that recorded the copy of item `i`, now missing: the new copy takes its name.
    pub fn missing_copy(
        &mut self,
        i: usize,
        entries: &[ManifestEntry],
        available: impl Fn(usize) -> bool,
    ) -> Result<Option<usize>, RuntimeError> {
        for (j, entry) in entries.iter().enumerate() {
            if available(j) && entry.origin == Origin::Set && self.item_matches(i, entry)? {
                return Ok(Some(j));
            }
        }
        Ok(None)
    }

    fn item_matches(&mut self, i: usize, entry: &ManifestEntry) -> Result<bool, RuntimeError> {
        let item = &self.items[i];
        if entry.entry.as_deref() != item.entry.as_ref().map(|e| e.name.as_str()) {
            return Ok(false);
        }
        self.sources[item.src].matches(entry)
    }

    /// A present set entry of the folder was recorded for a source that has not changed since (same path, size
    /// and mtime): the folder is almost certainly this set's, and checking it costs no file read.
    pub fn quick_match(&self, entries: &[ManifestEntry], present: &[bool]) -> bool {
        entries.iter().zip(present).any(|(e, &p)| {
            p && e.origin == Origin::Set
                && e.mtime.is_some()
                && self.items.iter().any(|it| {
                    let s = &self.sources[it.src];
                    e.entry.as_deref() == it.entry.as_ref().map(|a| a.name.as_str())
                        && e.path == s.key
                        && e.size == s.size
                        && e.mtime == s.mtime
                })
        })
    }

    /// One of the sources is at the path recorded by a set entry of the folder.
    pub fn shares_path(&self, entries: &[ManifestEntry], present: &[bool]) -> bool {
        entries.iter().zip(present).any(|(e, &p)| {
            p && e.origin == Origin::Set && self.sources.iter().any(|s| s.key == e.path)
        })
    }
}

/// Manifest entry holding the copy of each plan item. `None` when a recorded copy of the folder's set (still
/// present) has no identical source here: the folder belongs to other files and must not be used.
/// Matching order: same path first (keeps two identical disks of one set on their own copies), then same
/// content, then a disk previously added from the menu (it joins the set).
pub(crate) fn assign(
    entries: &[ManifestEntry],
    present: &[bool],
    plan: &mut Plan<'_>,
) -> Result<Option<Vec<Option<usize>>>, RuntimeError> {
    let mut taken = vec![false; entries.len()];
    let mut out = vec![None; plan.items.len()];
    for pass in 0..3 {
        for i in 0..plan.items.len() {
            if out[i].is_some() {
                continue;
            }
            for (j, entry) in entries.iter().enumerate() {
                if taken[j] || !present[j] {
                    continue;
                }
                let eligible = match pass {
                    0 => {
                        entry.origin == Origin::Set
                            && entry.path == plan.sources[plan.items[i].src].key
                    }
                    1 => entry.origin == Origin::Set,
                    _ => entry.origin == Origin::Added,
                };
                if eligible && plan.item_matches(i, entry)? {
                    taken[j] = true;
                    out[i] = Some(j);
                    break;
                }
            }
        }
    }
    let found = out.iter().all(Option::is_some);
    for (j, entry) in entries.iter().enumerate() {
        if entry.origin != Origin::Set || !present[j] || taken[j] {
            continue;
        }
        if !(plan.one_of_set && found && plan.sources[0].matches(entry)?) {
            return Ok(None);
        }
    }
    Ok(Some(out))
}

/// A previously added disk (`Origin::Added`, copy present, not `excluded`) made from the same source as item 0.
pub(crate) fn find_added(
    entries: &[ManifestEntry],
    present: &[bool],
    plan: &mut Plan<'_>,
    excluded: impl Fn(&ManifestEntry) -> bool,
) -> Result<Option<usize>, RuntimeError> {
    let mut fallback = None;
    for (j, entry) in entries.iter().enumerate() {
        if entry.origin != Origin::Added || !present[j] || excluded(entry) {
            continue;
        }
        if plan.item_matches(0, entry)? {
            if entry.path == plan.sources[plan.items[0].src].key {
                return Ok(Some(j));
            }
            fallback.get_or_insert(j);
        }
    }
    Ok(fallback)
}

fn whole<'c>(
    path: &Path,
    max_copy: u64,
    cancel: &'c AtomicBool,
) -> Result<Source<'c>, RuntimeError> {
    let source = Source::open(path, max_copy, cancel)?;
    if source.size > max_copy {
        return Err(RuntimeError::InvalidMediaSet(format!(
            "{} is too large to be copied ({} bytes, at most {max_copy})",
            file_name(path),
            source.size
        )));
    }
    Ok(source)
}

/// What is at a working-copy folder candidate.
pub(crate) enum DirState {
    Absent,
    /// A file or a link: never used (nor followed).
    NotDir,
    /// A folder made before manifests existed: adopted by the first set prepared into it.
    Legacy,
    /// A manifest we cannot read: the folder is left alone.
    Unreadable,
    Manifest(Manifest),
}

pub(crate) fn inspect(
    dir: &Path,
    is_copy_name: fn(&str) -> bool,
) -> Result<DirState, RuntimeError> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Ok(DirState::NotDir),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(DirState::Absent),
        Err(e) => return Err(io_error(dir, e)),
    }
    let path = dir.join(MANIFEST_NAME);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Ok(unreadable(&path)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(DirState::Legacy),
        Err(e) => return Err(io_error(&path, e)),
    }
    let bytes = read_bounded(&path, MAX_MANIFEST_BYTES).map_err(|e| io_error(&path, e))?;
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Ok(unreadable(&path));
    }
    Ok(decode(&bytes, is_copy_name).map_or_else(|| unreadable(&path), DirState::Manifest))
}

fn unreadable(path: &Path) -> DirState {
    let folder = path.parent().and_then(Path::file_name).unwrap_or_default();
    tracing::warn!(
        "no valid manifest in {}: folder left alone",
        folder.to_string_lossy()
    );
    DirState::Unreadable
}

/// Copy of each entry is a regular file (a link or a folder in its place holds no progress of ours).
pub(crate) fn present(dir: &Path, entries: &[ManifestEntry]) -> Result<Vec<bool>, RuntimeError> {
    entries
        .iter()
        .map(|e| is_regular_file(&dir.join(&e.copy)))
        .collect()
}

pub(crate) fn is_regular_file(path: &Path) -> Result<bool, RuntimeError> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(meta.is_file()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_error(path, e)),
    }
}

/// Atomic, and only when the content changes. Two instances running the same game may both add disks: the last write
/// wins; copies are never deleted here.
pub(crate) fn write(dir: &Path, manifest: &Manifest) -> Result<(), RuntimeError> {
    let path = dir.join(MANIFEST_NAME);
    let bytes = encode(manifest).ok_or_else(|| {
        io_error(
            &path,
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "manifest that cannot be read back",
            ),
        )
    })?;
    // Never made again here: without its copies, the folder would only hide the next ones.
    if !fs::symlink_metadata(dir)
        .map_err(|e| io_error(dir, e))?
        .is_dir()
    {
        return Err(io_error(dir, io::ErrorKind::NotADirectory.into()));
    }
    if read_bounded(&path, bytes.len()).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    write_atomic_with(&path, FileMode::Default, |f| {
        io::Write::write_all(f, &bytes)
    })
    .map_err(|e| io_error(&path, e))
}

// Format: a header line, then one line per copy, tab-separated:
// `set|added`, copy, zip entry (empty if none), size, mtime in ns (`-` if unknown), crc32 (8 hex), source path.
// v2: another header, a second line `folder`, game, last use (s); then the same seven fields per copy (always `set`) and
// size, crc32 of the `.7z` entry (after the source path).
// Text fields escape `%`, control bytes and DEL as `%XX`; the path is kept byte-exact (Unix paths need not be UTF-8).

/// `None`: marked v2 with an entry that forbids it (writing it would let a folder holding something else than intact
/// `.7z` files be deleted later), or two copies of one name, which the reader refuses.
pub(crate) fn encode(manifest: &Manifest) -> Option<Vec<u8>> {
    let entries = &manifest.entries;
    let repeated =
        |(i, e): (usize, &ManifestEntry)| entries[..i].iter().any(|o| o.is_named(&e.copy));
    if entries.iter().enumerate().any(repeated) {
        return None;
    }
    let mut out = Vec::new();
    match &manifest.seven_zip {
        Some(_) if !Manifest::only_seven_zip(&manifest.entries) => return None,
        Some(folder) => {
            out.extend_from_slice(HEADER_SEVEN_ZIP);
            out.extend_from_slice(b"\nfolder\t");
            escape(folder.game.as_bytes(), &mut out);
            out.extend_from_slice(format!("\t{}", folder.last_used).as_bytes());
        }
        None => out.extend_from_slice(HEADER),
    }
    out.push(b'\n');
    for e in &manifest.entries {
        out.extend_from_slice(match e.origin {
            Origin::Set => b"set",
            Origin::Added => b"added",
        });
        out.push(b'\t');
        escape(e.copy.as_bytes(), &mut out);
        out.push(b'\t');
        escape(e.entry.as_deref().unwrap_or("").as_bytes(), &mut out);
        let mtime = e.mtime.map_or_else(|| "-".to_owned(), |m| m.to_string());
        out.extend_from_slice(format!("\t{}\t{mtime}\t{:08x}\t", e.size, e.crc).as_bytes());
        escape(&e.path, &mut out);
        if let (Some(_), Some(entry)) = (&manifest.seven_zip, e.seven_zip) {
            out.extend_from_slice(format!("\t{}\t{:08x}", entry.size, entry.crc32).as_bytes());
        }
        out.push(b'\n');
    }
    Some(out)
}

pub(crate) fn escape(bytes: &[u8], out: &mut Vec<u8>) {
    for &b in bytes {
        if b < 0x20 || b == 0x7f || b == b'%' {
            out.extend_from_slice(format!("%{b:02X}").as_bytes());
        } else {
            out.push(b);
        }
    }
}

pub(crate) fn unescape(field: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(field.len());
    let mut i = 0;
    while i < field.len() {
        if field[i] == b'%' {
            let hex = std::str::from_utf8(field.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(field[i]);
            i += 1;
        }
    }
    Some(out)
}

fn text(field: &[u8]) -> Option<&str> {
    std::str::from_utf8(field).ok()
}

fn crc_field(field: &[u8]) -> Option<u32> {
    (field.len() == 8).then_some(())?;
    u32::from_str_radix(text(field)?, 16).ok()
}

/// The second line of a v2 manifest. The game names a file: only what `game_name_from_str` gives is taken.
fn decode_folder(line: &[u8]) -> Option<SevenZipFolder> {
    let fields: Vec<&[u8]> = line.split(|&b| b == b'\t').collect();
    let [b"folder", game, last_used] = fields.as_slice() else {
        return None;
    };
    let game = String::from_utf8(unescape(game)?).ok()?;
    (game_name_from_str(&game) == game).then_some(())?;
    Some(SevenZipFolder {
        game,
        last_used: text(last_used)?.parse().ok()?,
    })
}

pub(crate) fn decode(bytes: &[u8], is_copy_name: fn(&str) -> bool) -> Option<Manifest> {
    let body = bytes.strip_suffix(b"\n")?;
    let mut lines = body.split(|&b| b == b'\n');
    let seven_zip = match lines.next()? {
        HEADER => None,
        HEADER_SEVEN_ZIP => Some(decode_folder(lines.next()?)?),
        _ => return None,
    };
    let mut out: Vec<ManifestEntry> = Vec::new();
    for line in lines {
        if out.len() >= MAX_MANIFEST_ENTRIES {
            return None;
        }
        let fields: Vec<&[u8]> = line.split(|&b| b == b'\t').collect();
        let (fields, extracted) = match (&seven_zip, fields.as_slice()) {
            (None, fields) => (fields, None),
            (Some(_), [fields @ .., size, crc]) => {
                let entry = SevenZipEntry {
                    size: text(size)?.parse().ok()?,
                    crc32: crc_field(crc)?,
                };
                (fields, Some(entry))
            }
            _ => return None,
        };
        let [origin, copy, entry, size, mtime, crc, path] = fields else {
            return None;
        };
        let origin = match *origin {
            b"set" => Origin::Set,
            b"added" => Origin::Added,
            _ => return None,
        };
        let copy = String::from_utf8(unescape(copy)?).ok()?;
        // The generated playlist is `<game>.m3u`: no copy may take an `.m3u` name, nor repeat a name (case-insensitive
        // filesystems would make both entries the same file).
        if !is_copy_name(&copy)
            || copy == MANIFEST_NAME
            || has_ext(Path::new(&copy), "m3u")
            || out.iter().any(|e| e.is_named(&copy))
        {
            return None;
        }
        let entry = String::from_utf8(unescape(entry)?).ok()?;
        let mtime = match *mtime {
            b"-" => None,
            m => Some(text(m)?.parse().ok()?),
        };
        out.push(ManifestEntry {
            origin,
            copy,
            entry: (!entry.is_empty()).then_some(entry),
            seven_zip: extracted,
            path: unescape(path)?,
            size: text(size)?.parse().ok()?,
            mtime,
            crc: crc_field(crc)?,
        });
    }
    (seven_zip.is_none() || Manifest::only_seven_zip(&out)).then_some(Manifest {
        entries: out,
        seven_zip,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn any_name(name: &str) -> bool {
        !name.contains(['/', '\\'])
    }

    fn v1(entries: Vec<ManifestEntry>) -> Manifest {
        Manifest {
            entries,
            seven_zip: None,
        }
    }

    fn from_7z(copy: &str) -> ManifestEntry {
        ManifestEntry {
            origin: Origin::Set,
            copy: copy.into(),
            entry: Some("a\tb.adf".into()),
            seven_zip: Some(SevenZipEntry {
                size: 901_120,
                crc32: 0xab,
            }),
            path: b"/roms/G.7z".to_vec(),
            size: 7,
            mtime: None,
            crc: 0xcd,
        }
    }

    fn v2(entries: Vec<ManifestEntry>) -> Manifest {
        Manifest {
            entries,
            seven_zip: Some(SevenZipFolder {
                game: "Foo (2)".into(),
                last_used: 1_800_000_000,
            }),
        }
    }

    const V2: &str = "emu-rust working copies 2\nfolder\tFoo (2)\t1800000000\n\
        set\ta.adf\ta%09b.adf\t7\t-\t000000cd\t/roms/G.7z\t901120\t000000ab\n";

    /// The reader refuses it: every copy of the folder would be out of reach.
    #[test]
    fn two_copies_of_one_name_are_not_written() {
        let entry = |copy: &str| ManifestEntry::adopted(copy.to_owned(), 1);
        let manifest = |copies: [&str; 2]| Manifest {
            entries: copies.map(entry).to_vec(),
            seven_zip: None,
        };
        assert!(encode(&manifest(["a.st", "b.st"])).is_some());
        assert!(encode(&manifest(["a.st", "A.ST"])).is_none());
    }

    #[test]
    fn a_folder_that_is_gone_is_not_made_again() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("Game.disks");
        let manifest = Manifest {
            entries: vec![ManifestEntry::adopted("a.st".into(), 1)],
            seven_zip: None,
        };
        assert!(write(&dir, &manifest).is_err());
        assert!(!dir.exists());
    }

    #[test]
    fn a_folder_made_from_7z_only_has_its_own_format() {
        let manifest = v2(vec![from_7z("a.adf")]);
        assert_eq!(encode(&manifest).unwrap(), V2.as_bytes());
        assert_eq!(decode(V2.as_bytes(), any_name), Some(manifest.clone()));
        // Back to the first format: nothing of the second is left.
        let bytes = encode(&v1(manifest.entries)).unwrap();
        assert_eq!(
            bytes,
            b"emu-rust working copies 1\nset\ta.adf\ta%09b.adf\t7\t-\t000000cd\t/roms/G.7z\n"
        );
    }

    #[test]
    fn a_folder_holding_anything_else_is_never_written_as_made_from_7z() {
        let mut added = from_7z("b.adf");
        added.origin = Origin::Added;
        let mut plain = from_7z("b.adf");
        plain.seven_zip = None;
        let tmp = tempfile::tempdir().unwrap();
        for entries in [
            Vec::new(),
            vec![from_7z("a.adf"), added],
            vec![from_7z("a.adf"), plain],
        ] {
            assert_eq!(encode(&v2(entries.clone())), None);
            assert!(write(tmp.path(), &v2(entries)).is_err());
            assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
        }
        for bad in [
            V2.replace("folder\tFoo (2)\t1800000000\n", ""),
            V2.replace("Foo (2)", ""),
            V2.replace("Foo (2)", "../Foo"),
            V2.replace("1800000000", "-1"),
            V2.replace("\t000000ab", ""),
            V2.replace("\t901120\t000000ab", ""),
            V2.replace("set\t", "added\t"),
            V2.replace("working copies 2", "working copies 3"),
            V2.split_inclusive('\n').take(2).collect(),
        ] {
            assert_eq!(decode(bad.as_bytes(), any_name), None, "{bad:?}");
        }
    }

    #[test]
    fn manifest_round_trip_with_hostile_bytes() {
        let entries = vec![
            ManifestEntry {
                origin: Origin::Set,
                copy: "Disk 1.st".into(),
                entry: None,
                seven_zip: None,
                path: b"/roms/a\tb\nc%d\xff".to_vec(),
                size: 737_280,
                mtime: Some(1_700_000_000_123_456_789),
                crc: 0xdead_beef,
            },
            ManifestEntry {
                origin: Origin::Added,
                copy: "02 x.msa".into(),
                entry: Some("inner.msa".into()),
                seven_zip: None,
                path: b"C:\\roms\\x.zip".to_vec(),
                size: 1,
                mtime: None,
                crc: 0,
            },
        ];
        let manifest = v1(entries);
        let bytes = encode(&manifest).unwrap();
        assert_eq!(
            bytes,
            b"emu-rust working copies 1\n\
              set\tDisk 1.st\t\t737280\t1700000000123456789\tdeadbeef\t/roms/a%09b%0Ac%25d\xff\n\
              added\t02 x.msa\tinner.msa\t1\t-\t00000000\tC:\\roms\\x.zip\n"
        );
        assert_eq!(decode(&bytes, any_name), Some(manifest));
        let empty = Manifest::default();
        assert_eq!(decode(&encode(&empty).unwrap(), any_name), Some(empty));
    }

    #[test]
    fn malformed_manifests_are_refused() {
        let ok = "emu-rust working copies 1\nset\ta.st\t\t1\t-\t00000001\t/a\n";
        assert!(decode(ok.as_bytes(), any_name).is_some());
        for bad in [
            "",
            "emu-rust working copies 2\n",
            "emu-rust working copies 1\nset\ta.st\t\t1\t-\t00000001\n",
            "emu-rust working copies 1\nset\t../x\t\t1\t-\t00000001\t/a\n",
            "emu-rust working copies 1\nset\t.emu-rust-disks\t\t1\t-\t00000001\t/a\n",
            "emu-rust working copies 1\nother\ta.st\t\t1\t-\t00000001\t/a\n",
            "emu-rust working copies 1\nset\ta.st\t\tx\t-\t00000001\t/a\n",
            "emu-rust working copies 1\nset\ta.st\t\t1\t-\t1\t/a\n",
            "emu-rust working copies 1\nset\ta%2\t\t1\t-\t00000001\t/a\n",
            "emu-rust working copies 1\nset\ta.st\t\t1\t-\t00000001\t/a",
            "emu-rust working copies 1\nset\ta.st\t\t1\t-\t00000001\t/a\nset\tA.ST\t\t1\t-\t00000001\t/b\n",
            "emu-rust working copies 1\nset\tGame.M3U\t\t1\t-\t00000001\t/a\n",
        ] {
            assert_eq!(decode(bad.as_bytes(), any_name), None, "{bad:?}");
        }
    }

    #[test]
    fn adopted_entries_have_no_source_and_never_match_one() {
        let adopted = ManifestEntry::adopted("02 X.st".into(), 4);
        assert_eq!(adopted.source_path(), None);
        let manifest = v1(vec![adopted.clone()]);
        assert_eq!(
            decode(&encode(&manifest).unwrap(), any_name),
            Some(manifest)
        );
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("x.st");
        fs::write(&path, b"abcd").unwrap();
        let never = AtomicBool::new(false);
        let mut source = Source::open(&path, 1024, &never).unwrap();
        // Same size, and a CRC field that happens to match: still not this source's copy.
        let mut forged = adopted;
        forged.crc = source.crc().unwrap();
        assert!(!source.matches(&forged).unwrap());
    }
}
