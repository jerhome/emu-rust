//! Preparation of a launch before the emulator exists (ADR 0027, design v8.1 §3.1): what is long (extracting a `.7z`)
//! happens here, with progress and cancellation. The interface does not depend on the archive format.

use std::cell::{Cell, RefCell};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use emu_libretro::GameSource;

use crate::archive::ArchiveError;
use crate::content::{Limits, accepts};
use crate::content_dir::ContentDir;
use crate::diskorder::is_disk;
use crate::error::RuntimeError;
use crate::eviction::Room;
use crate::identity::GameIdentity;
use crate::media::{
    self, ContentSpec, MAX_MEDIA_IMAGES, MediaPolicy, MediaRules, MediaSet, OneFile, PreparedMedia,
    has_ext,
};
use crate::saves::{FileMode, write_atomic_with};
use crate::sevenz::{self, SevenZ, is_cancelled, write_error};
use crate::snapshot::SnapshotLimits;
use crate::work_lock::GameLocks;
use crate::workcopy::archived_image_accepted;
use crate::zip_copy::{Conversion, ReadyCopy};

/// Between two tries of a lock.
const POLL: Duration = Duration::from_millis(100);
/// Longest wait for the gate on the interface thread, where nothing can cancel it (design v8.1 §3).
const DIRECT_GATE_WAIT: Duration = Duration::from_secs(2);
/// Longest wait for another window making or deleting the copies of the same game: on a worker thread, then where
/// nothing can cancel it.
pub(crate) const COPIES_WAIT: Duration = Duration::from_secs(10);
const DIRECT_COPIES_WAIT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct PrepareOptions {
    /// Same as `EmulatorOptions::save_dir`.
    pub save_dir: PathBuf,
    /// Same as `EmulatorOptions::cache_dir`.
    pub cache_dir: PathBuf,
    /// Same as `EmulatorOptions::state_dir`: the copies of a game that has a savestate are never deleted to make room.
    pub state_dir: PathBuf,
    /// `[library] archive_cache_mb` x 1_000_000.
    pub archive_cache_bytes: u64,
    pub unprotected: UnprotectedCopy,
    /// The one gate of the application, shared with the scan: a single `.7z` is decoded at a time.
    pub decode_gate: Arc<Mutex<()>>,
}

/// What to do with a working copy whose lock cannot be created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnprotectedCopy {
    /// [`RuntimeError::UnprotectedCopy`]: the caller asks the user.
    Refuse,
    /// The user accepted to lose what the game writes.
    UseTemporary,
}

/// Decoded bytes. Those of a solid archive before the wanted entry count too: they have to be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrepareProgress<'a> {
    pub done: u64,
    /// From the sizes the archive declares; may be 0.
    pub total: u64,
    /// File name of the wanted entry, without its folders. Untrusted text: clean it before display.
    pub entry: &'a str,
}

/// A content ready for [`crate::Emulator::load_prepared`]. Opaque and `Send`: made on a worker thread, then moved to
/// the thread of the emulator. It owns the temporary folder and the locks: dropping it instead of loading it deletes
/// that folder and releases the locks. Working copies already completed are kept, as after any launch.
#[derive(Debug)]
pub struct PreparedLaunch {
    ready: Ready,
    over_limit: Option<u64>,
    unprotected: UnprotectedCopy,
}

impl PreparedLaunch {
    /// What the cache holds with the copies just made, in bytes, when that is more than its limit whatever is deleted;
    /// same meaning as [`crate::DiscExtraction::over_limit`]. Nothing is logged to advise the user: that is up to the
    /// caller.
    pub fn over_limit(&self) -> Option<u64> {
        self.over_limit
    }

    pub(crate) fn into_ready(self) -> Ready {
        self.ready
    }

    /// The answer of the user, for a private copy made at the load.
    pub(crate) fn unprotected(&self) -> UnprotectedCopy {
        self.unprotected
    }
}

/// What the emulator loads.
#[derive(Debug)]
pub(crate) enum Ready {
    /// Nothing extracted: left to the rules of the load.
    Spec(ContentSpec),
    Extracted(Extracted),
    Media(ReadyMedia),
    /// A DOS game in a `.7z`, for a core that does not read it.
    Copy(ReadyCopy),
    /// `EmulatorOptions::private_content`: the core gets a copy.
    Private(OneFile),
}

impl Ready {
    /// Of a `ContentSpec::File` only.
    pub fn into_private(self) -> Self {
        match self {
            Self::Spec(ContentSpec::File(path)) => Self::Private(OneFile {
                path,
                extracted: None,
                floppies: false,
            }),
            Self::Extracted(extracted) => Self::Private(OneFile {
                path: extracted.archive.clone(),
                extracted: Some(extracted),
                floppies: false,
            }),
            Self::Media(ReadyMedia {
                floppies_of: Some(path),
                ..
            }) => Self::Private(OneFile {
                path,
                extracted: None,
                floppies: true,
            }),
            other => other,
        }
    }
}

#[derive(Debug)]
pub(crate) struct ReadyMedia {
    pub media: PreparedMedia,
    pub rules: MediaRules,
    pub locks: GameLocks,
    /// Those the images were chosen with.
    pub extensions: Vec<String>,
    /// The `.7z` of a `ContentSpec::File` that turned out to hold several floppies.
    pub floppies_of: Option<PathBuf>,
}

/// Only the `.info` was known when the images were chosen (`before`): the binary may accept fewer.
pub(crate) fn check_extensions(
    media: &PreparedMedia,
    before: &[String],
    binary: &[String],
) -> Result<(), RuntimeError> {
    let refused = media
        .images
        .iter()
        .chain([&media.content])
        .filter_map(|p| p.file_name())
        .map(|n| n.to_string_lossy())
        .find(|n| accepts(before, n) && !accepts(binary, n));
    match refused {
        Some(name) => Err(RuntimeError::PreparedFileRefused {
            name: name.into_owned(),
        }),
        None => Ok(()),
    }
}

/// The file of a cartridge, alone in a private folder.
#[derive(Debug)]
pub(crate) struct Extracted {
    pub archive: PathBuf,
    /// The archive as it was read: another file may have taken its place since.
    pub handle: File,
    pub name: String,
    pub dir: ContentDir,
}

impl Extracted {
    /// Same sources as for a `.zip`: the path names a real file even when the bytes are given too.
    pub fn source(&self, need_fullpath: bool) -> Result<GameSource, RuntimeError> {
        let path = self.dir.path().join(&self.name);
        if need_fullpath {
            return Ok(GameSource::Path(path));
        }
        match fs::read(&path) {
            Ok(data) => Ok(GameSource::Memory { path, data }),
            Err(e) => Err(extraction_error(&self.archive, sevenz::read_error(e))),
        }
    }
}

/// Whether `spec` has to go through [`prepare_launch`] on a worker thread. `extensions`: those the core accepts, without
/// the dot (`.info` file); when they are not known (empty), `false`: the load extracts by itself, with those of the
/// binary. Always `false` for a `.zip`. Never opens an archive, so it can be called from the interface thread; it may
/// read a short `.m3u`.
pub fn needs_preparation(spec: &ContentSpec, extensions: &[String]) -> bool {
    match spec {
        ContentSpec::ZipCopy { .. } => true,
        ContentSpec::Media { set, rules } => {
            !extensions.is_empty() && media::lists_7z(set, rules, extensions)
        }
        _ => cartridge(spec, extensions).is_some(),
    }
}

/// The `.7z` to open, if `spec` is one file: not when the core reads `.7z` itself (`block_extract` does not count, it
/// is about the `.zip`), unless it may hold the cartridge of a computer ([`Taken::Whole`] otherwise); nor for DOS, which
/// needs the whole archive ([`ContentSpec::ZipCopy`]).
fn cartridge<'a>(spec: &'a ContentSpec, extensions: &[String]) -> Option<&'a Path> {
    let ContentSpec::File(path) = spec else {
        return None;
    };
    let lists = |wanted: &str| media::accepts_ext(extensions, wanted);
    let opened = !lists("7z") || media::takes_computer_cartridges(extensions);
    (has_ext(path, "7z") && !extensions.is_empty() && opened && !is_dos(extensions)).then_some(path)
}

/// Only the DOS cores list `bat`.
pub(crate) fn is_dos(extensions: &[String]) -> bool {
    media::accepts_ext(extensions, "bat")
}

/// [`crate::prepare_media`] with the gate of the application and a cancellation, for the dry run of an added computer:
/// `saves_core_dir` is a folder of its scratch folder (design v8.6 §5.6). Blocks: call it from a worker thread. To be
/// kept until the core of the dry run is gone.
pub fn prepare_media_for_try(
    set: &MediaSet,
    rules: &MediaRules,
    accepted_extensions: &[String],
    saves_core_dir: &Path,
    gate: &Mutex<()>,
    cancel: &AtomicBool,
) -> Result<PreparedMedia, RuntimeError> {
    let temp_root = crate::content_dir::system_temp_dir();
    let means = Means {
        gate_wait: None,
        copies_wait: COPIES_WAIT,
        // Nothing written during a dry run is kept.
        unprotected: UnprotectedCopy::UseTemporary,
        cancel,
        ..Means::direct(&temp_root, gate)
    };
    let limits = Limits::DEFAULT;
    let exts = accepted_extensions;
    let result = if is_cancelled(cancel) {
        Err(extraction_error(
            Path::new(&set.name),
            ArchiveError::Cancelled,
        ))
    } else {
        media::prepare_media_with(set, rules, exts, saves_core_dir, limits, &means)
    };
    result.map(|(media, _)| media).map_err(|e| {
        if is_cancelled(cancel) {
            extraction_error(Path::new(&set.name), ArchiveError::Cancelled)
        } else {
            e
        }
    })
}

/// Extracts what `spec` needs. A `spec` that needs nothing passes through unchanged.
///
/// Blocks for as long as the extraction lasts, and first while another `.7z` is being decoded (`decode_gate`): call it
/// from a worker thread. `progress` runs on that same thread, often: it must return quickly. It is not called while
/// waiting for the gate nor while the archive is being listed (up to [`crate::MAX_7Z_LIST_TIME`]).
///
/// Floppies a core writes on go to the working copies of the game, as for a `.zip`: only those that are missing are
/// extracted. Another window making the copies of the same game is waited for, 10 s at most
/// ([`RuntimeError::WorkingCopiesInUse`]). Without any lock possible: `options.unprotected`.
///
/// Before anything comes out of a `.7z`, older copies made from other ones are deleted, the least recently used first, if
/// `options.archive_cache_bytes` would be exceeded: only those that can be made again as they were, never those of a
/// game being played, nor the floppies of one that has a savestate. The CDs ([`crate::extract_disc`]) are among them.
/// When that would not be enough, none is deleted, the game is prepared all
/// the same and [`PreparedLaunch::over_limit`] says so.
///
/// Set `cancel` from any thread; it is looked at between two chunks and while waiting. The call then returns an error
/// for which [`RuntimeError::is_cancelled`] is true. A cancellation that comes too late returns `Ok`: drop the result.
/// After any error, what this call wrote has been removed.
///
/// `extensions` as for [`needs_preparation`]; `Emulator::load_prepared` checks again with those of the core binary
/// ([`RuntimeError::PreparedFileRefused`]).
pub fn prepare_launch(
    core_id: &str,
    spec: ContentSpec,
    identity: &GameIdentity,
    extensions: &[String],
    options: &PrepareOptions,
    progress: &mut dyn FnMut(PrepareProgress<'_>),
    cancel: &AtomicBool,
) -> Result<PreparedLaunch, RuntimeError> {
    let temp_root = crate::content_dir::system_temp_dir();
    let saves_core_dir = options.save_dir.join(core_id);
    let cache_core_dir = options.cache_dir.join(core_id);
    let progress = RefCell::new(progress);
    let room = Room {
        save_dir: &options.save_dir,
        cache_dir: &options.cache_dir,
        state_dir: &options.state_dir,
        bytes: options.archive_cache_bytes,
    };
    let over_limit = Cell::new(None);
    let work = Work {
        means: Means {
            temp_root: &temp_root,
            room: Some(room),
            over_limit: Some(&over_limit),
            gate: &options.decode_gate,
            gate_wait: None,
            copies_wait: COPIES_WAIT,
            unprotected: options.unprotected,
            cancel,
            progress: &|p| (progress.borrow_mut())(p),
        },
        extensions,
        save_name: &identity.save_name,
        saves_core_dir: &saves_core_dir,
        cache: Cache {
            core_dir: &cache_core_dir,
            room,
        },
        limits: Limits::DEFAULT,
    };
    let ready = prepare_in(&work, spec)?;
    Ok(PreparedLaunch {
        ready,
        over_limit: over_limit.get(),
        unprotected: options.unprotected,
    })
}

/// The preparation of a content that reaches the load without one. It runs on the interface thread: a busy gate is
/// [`ArchiveError::Busy`] after [`DIRECT_GATE_WAIT`]. With what is ready, what [`PreparedLaunch::over_limit`] would
/// say of it.
pub(crate) fn prepare_unprepared(
    spec: ContentSpec,
    extensions: &[String],
    save_name: &str,
    saves_core_dir: &Path,
    cache: Cache<'_>,
    limits: Limits,
    gate: &Mutex<()>,
) -> Result<(Ready, Option<u64>), RuntimeError> {
    let temp_root = crate::content_dir::system_temp_dir();
    let over_limit = Cell::new(None);
    let work = Work {
        means: Means {
            room: Some(cache.room),
            over_limit: Some(&over_limit),
            ..Means::direct(&temp_root, gate)
        },
        extensions,
        save_name,
        saves_core_dir,
        cache,
        limits,
    };
    let ready = match spec {
        ContentSpec::Media { set, rules } => prepare_media(&work, set, rules).map(Ready::Media),
        spec => prepare_in(&work, spec),
    }?;
    Ok((ready, over_limit.get()))
}

/// What a preparation works with, whatever the content.
#[derive(Clone, Copy)]
pub(crate) struct Means<'a> {
    pub temp_root: &'a Path,
    /// Where older copies may be deleted before new ones are made; `None`: nowhere.
    pub room: Option<Room<'a>>,
    /// Gets what [`Room::make`] returns; `None`: nobody asks.
    pub over_limit: Option<&'a Cell<Option<u64>>>,
    pub gate: &'a Mutex<()>,
    /// `None`: as long as it takes, until `cancel`.
    pub gate_wait: Option<Duration>,
    /// For another window working on the copies of the same game.
    pub copies_wait: Duration,
    pub unprotected: UnprotectedCopy,
    pub cancel: &'a AtomicBool,
    pub progress: &'a dyn Fn(PrepareProgress<'_>),
}

static NEVER: AtomicBool = AtomicBool::new(false);

impl<'a> Means<'a> {
    /// On the interface thread: short waits, no progress, no cancellation, no question to the user.
    pub fn direct(temp_root: &'a Path, gate: &'a Mutex<()>) -> Self {
        Self {
            temp_root,
            room: None,
            over_limit: None,
            gate,
            gate_wait: Some(DIRECT_GATE_WAIT),
            copies_wait: DIRECT_COPIES_WAIT,
            unprotected: UnprotectedCopy::Refuse,
            cancel: &NEVER,
            progress: &|_| {},
        }
    }

    pub fn note_over_limit(&self, total: Option<u64>) {
        if let Some(noted) = self.over_limit {
            noted.set(total);
        }
    }

    /// The right to list or decode a `.7z`, for as long as the guard lives.
    pub fn hold_gate(&self) -> Result<MutexGuard<'a, ()>, ArchiveError> {
        let deadline = self.gate_wait.map(|wait| Instant::now() + wait);
        loop {
            match self.gate.try_lock() {
                Ok(guard) => return Ok(guard),
                // It guards no data: whoever panicked while holding it left nothing half done.
                Err(TryLockError::Poisoned(p)) => return Ok(p.into_inner()),
                Err(TryLockError::WouldBlock) => {}
            }
            if !self.pause(deadline)? {
                return Err(ArchiveError::Busy);
            }
        }
    }

    /// Sleeps before another try; `false` once `deadline` has passed.
    pub fn pause(&self, deadline: Option<Instant>) -> Result<bool, ArchiveError> {
        if is_cancelled(self.cancel) {
            return Err(ArchiveError::Cancelled);
        }
        let left = deadline.map_or(POLL, |d| d.saturating_duration_since(Instant::now()));
        if left.is_zero() {
            return Ok(false);
        }
        std::thread::sleep(left.min(POLL));
        Ok(true)
    }
}

/// `source` about the archive (or the file) `path`.
pub(crate) fn extraction_error(path: &Path, source: ArchiveError) -> RuntimeError {
    RuntimeError::Extraction {
        archive: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        source,
    }
}

/// An error that says nothing lasting about the archive: no other way to hand it over must be tried, the next launch
/// may read it.
pub(crate) fn must_stop(error: &RuntimeError) -> bool {
    matches!(
        error,
        RuntimeError::Extraction { source, .. } if source.is_transient()
    )
}

struct Work<'a> {
    means: Means<'a>,
    extensions: &'a [String],
    /// Name of the saves, of the working copies and of a generated playlist.
    save_name: &'a str,
    saves_core_dir: &'a Path,
    cache: Cache<'a>,
    limits: Limits,
}

/// Where the copies made from a `.7z` go.
#[derive(Clone, Copy)]
pub(crate) struct Cache<'a> {
    /// `<cache_dir>/<core_id>`.
    pub core_dir: &'a Path,
    pub room: Room<'a>,
}

fn prepare_in(work: &Work<'_>, spec: ContentSpec) -> Result<Ready, RuntimeError> {
    let first = first_file(&spec).to_path_buf();
    let result = match spec {
        _ if is_cancelled(work.means.cancel) => {
            Err(extraction_error(&first, ArchiveError::Cancelled))
        }
        ContentSpec::Media { set, rules }
            if !work.extensions.is_empty() && media::lists_7z(&set, &rules, work.extensions) =>
        {
            prepare_media(work, set, rules).map(Ready::Media)
        }
        ContentSpec::ZipCopy { archive } => Conversion {
            archive: &archive,
            cache_core_dir: work.cache.core_dir,
            save_name: work.save_name,
            cache_bytes: work.cache.room.bytes,
            limits: SnapshotLimits::DEFAULT,
            means: &work.means,
        }
        .prepare()
        .map(Ready::Copy),
        spec => match cartridge(&spec, work.extensions) {
            Some(path) => match extract(&work.means, path, work.extensions) {
                Ok(Taken::One(extracted)) => Ok(Ready::Extracted(extracted)),
                Ok(Taken::Floppies) => {
                    let set = MediaSet {
                        name: String::new(),
                        images: vec![path.to_path_buf()],
                        playlist: None,
                        launch: None,
                    };
                    let rules = MediaRules::new(MediaPolicy::Direct);
                    prepare_media(work, set, rules).map(|ready| {
                        Ready::Media(ReadyMedia {
                            floppies_of: Some(path.to_path_buf()),
                            ..ready
                        })
                    })
                }
                Ok(Taken::Whole) => Ok(Ready::Spec(spec)),
                Err(e) => Err(extraction_error(path, e)),
            },
            None => Ok(Ready::Spec(spec)),
        },
    };
    // Whatever stopped first, the user asked to stop.
    result.map_err(|e| {
        if is_cancelled(work.means.cancel) {
            extraction_error(&first, ArchiveError::Cancelled)
        } else {
            e
        }
    })
}

fn prepare_media(
    work: &Work<'_>,
    mut set: MediaSet,
    rules: MediaRules,
) -> Result<ReadyMedia, RuntimeError> {
    work.save_name.clone_into(&mut set.name);
    // Working copies stay flat under `<saves>/<core_id>/` (`<save_name>.disks`), whatever the save directory handed to
    // the core (2.1 identity design §2.1).
    let (media, locks) = media::prepare_media_with(
        &set,
        &rules,
        work.extensions,
        work.saves_core_dir,
        work.limits,
        &work.means,
    )?;
    Ok(ReadyMedia {
        media,
        rules,
        locks,
        extensions: work.extensions.to_vec(),
        floppies_of: None,
    })
}

enum Taken {
    One(Extracted),
    /// Several floppies, for a core that takes a playlist: nothing extracted, one file would lose the others.
    Floppies,
    /// No cartridge, for a core that reads `.7z` itself.
    Whole,
}

/// First entry the core accepts, written to a new private folder. The gate is held meanwhile.
fn extract(means: &Means<'_>, path: &Path, extensions: &[String]) -> Result<Taken, ArchiveError> {
    let _held = means.hold_gate()?;
    let reads_7z = media::accepts_ext(extensions, "7z");
    let mut archive = match SevenZ::open(path, means.cancel) {
        Err(e) if reads_7z && !e.is_transient() => {
            tracing::warn!("archive not inspected ({e}): handed over whole, the core reads it");
            return Ok(Taken::Whole);
        }
        opened => opened?,
    };
    if media::accepts_ext(extensions, "m3u") {
        let images = archive.accepted(
            |name| archived_image_accepted(extensions, name),
            MAX_MEDIA_IMAGES + 1,
        );
        if images.len() > 1 && images.iter().all(|e| is_disk(&e.name)) {
            return Ok(Taken::Floppies);
        }
    }
    let wanted =
        |name: &str| accepts(extensions, name) && (!reads_7z || media::is_computer_cartridge(name));
    let entry = match archive.accepted(wanted, 1).pop() {
        Some(entry) => entry,
        None if reads_7z => return Ok(Taken::Whole),
        None => return Err(ArchiveError::NoContent),
    };
    let handle = archive.file().map_err(sevenz::read_error)?;
    let dir = ContentDir::new_in(means.temp_root).map_err(write_error)?;
    let mut failure = None;
    let written = write_atomic_with(&dir.path().join(&entry.name), FileMode::Private, |file| {
        let mut report = |done, total| {
            (means.progress)(PrepareProgress {
                done,
                total,
                entry: &entry.name,
            });
        };
        archive.extract(&entry, file, &mut report).map_err(|e| {
            failure = Some(e);
            io::Error::other("extraction failed")
        })
    });
    match (written, failure) {
        (_, Some(e)) => Err(e),
        (Err(e), None) => Err(write_error(e)),
        (Ok(()), None) => {
            tracing::debug!(entry = %entry.name, "content extracted to a temporary file");
            Ok(Taken::One(Extracted {
                archive: path.to_path_buf(),
                handle,
                name: entry.name,
                dir,
            }))
        }
    }
}

/// File of the content that names it in messages.
fn first_file(spec: &ContentSpec) -> &Path {
    let path = match spec {
        ContentSpec::File(path)
        | ContentSpec::ZipCopy { archive: path }
        | ContentSpec::ArchivedDisc { archive: path, .. } => Some(path),
        ContentSpec::Media { set, .. } => set.images.first().or(set.playlist.as_ref()),
        ContentSpec::Folder { dir, .. } => Some(dir),
        ContentSpec::NoGame => None,
    };
    path.map_or(Path::new(""), PathBuf::as_path)
}

#[cfg(test)]
pub(crate) mod tests;
