//! Preparation of a launch before the emulator exists (ADR 0027, design v8.1 §3.1): what is long (extracting a `.7z`)
//! happens here, with progress and cancellation. The interface does not depend on the archive format.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use emu_libretro::GameSource;

use crate::archive::ArchiveError;
use crate::content::accepts;
use crate::content_dir::ContentDir;
use crate::error::RuntimeError;
use crate::identity::GameIdentity;
use crate::media::ContentSpec;
use crate::saves::{FileMode, write_atomic_with};
use crate::sevenz::{self, SevenZ, is_cancelled, write_error};

const GATE_POLL: Duration = Duration::from_millis(100);
/// Longest wait for the gate on the interface thread, where nothing can cancel it (design v8.1 §3).
const DIRECT_GATE_WAIT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct PrepareOptions {
    /// Same as `EmulatorOptions::save_dir`.
    pub save_dir: PathBuf,
    /// Same as `EmulatorOptions::cache_dir`.
    pub cache_dir: PathBuf,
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
pub struct PreparedLaunch(Ready);

impl PreparedLaunch {
    pub(crate) fn into_ready(self) -> Ready {
        self.0
    }
}

/// What the emulator loads.
#[derive(Debug)]
pub(crate) enum Ready {
    /// Nothing extracted: left to the rules of the load.
    Spec(ContentSpec),
    Extracted(Extracted),
}

/// The file of a cartridge, alone in a private folder.
#[derive(Debug)]
pub(crate) struct Extracted {
    archive: String,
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
            Err(e) => Err(RuntimeError::Extraction {
                archive: self.archive.clone(),
                source: sevenz::read_error(e),
            }),
        }
    }
}

/// Whether `spec` has to go through [`prepare_launch`] on a worker thread. `extensions`: those the core accepts, without
/// the dot (`.info` file); when they are not known (empty), `false`: the load extracts by itself, with those of the
/// binary. Always `false` for a `.zip`. Never opens an archive, so it can be called from the interface thread; it may
/// read a short `.m3u`.
pub fn needs_preparation(spec: &ContentSpec, extensions: &[String]) -> bool {
    matches!(spec, ContentSpec::ZipCopy { .. }) || cartridge(spec, extensions).is_some()
}

/// The `.7z` to extract, if `spec` is one: not when the core reads `.7z` itself (`block_extract` does not count, it is
/// about the `.zip`), nor for DOS, which needs the whole archive.
// TODO(#17): disk sets and DOS.
fn cartridge<'a>(spec: &'a ContentSpec, extensions: &[String]) -> Option<&'a Path> {
    let ContentSpec::File(path) = spec else {
        return None;
    };
    let lists = |wanted: &str| extensions.iter().any(|e| e.eq_ignore_ascii_case(wanted));
    let is_7z = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("7z"));
    // Only the DOS cores list `bat`.
    (is_7z && !extensions.is_empty() && !lists("7z") && !lists("bat")).then_some(path)
}

/// Extracts what `spec` needs. A `spec` that needs nothing passes through unchanged.
///
/// Blocks for as long as the extraction lasts, and first while another `.7z` is being decoded (`decode_gate`): call it
/// from a worker thread. `progress` runs on that same thread, often: it must return quickly. It is not called while
/// waiting for the gate nor while the archive is being listed (up to [`crate::MAX_7Z_LIST_TIME`]).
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
    if matches!(spec, ContentSpec::ZipCopy { .. }) {
        return Err(crate::zip_copy::not_supported_yet());
    }
    // For the working copies and the DOS cache (#17).
    let _ = (core_id, identity);
    let work = Work {
        temp_root: &std::env::temp_dir(),
        extensions,
        gate: &options.decode_gate,
        gate_wait: None,
        cancel,
    };
    prepare_in(&work, spec, progress).map(PreparedLaunch)
}

/// The preparation of a content that reaches the load without one. It runs on the interface thread: a busy gate is
/// [`ArchiveError::Busy`] after [`DIRECT_GATE_WAIT`].
pub(crate) fn extract_unprepared(
    spec: ContentSpec,
    extensions: &[String],
    gate: &Mutex<()>,
) -> Result<Ready, RuntimeError> {
    let work = Work {
        temp_root: &std::env::temp_dir(),
        extensions,
        gate,
        gate_wait: Some(DIRECT_GATE_WAIT),
        cancel: &AtomicBool::new(false),
    };
    prepare_in(&work, spec, &mut |_| {})
}

struct Work<'a> {
    temp_root: &'a Path,
    extensions: &'a [String],
    gate: &'a Mutex<()>,
    /// `None`: as long as it takes, until `cancel`.
    gate_wait: Option<Duration>,
    cancel: &'a AtomicBool,
}

fn prepare_in(
    work: &Work<'_>,
    spec: ContentSpec,
    progress: &mut dyn FnMut(PrepareProgress<'_>),
) -> Result<Ready, RuntimeError> {
    let archive = archive_name(&spec);
    let result = match cartridge(&spec, work.extensions) {
        _ if is_cancelled(work.cancel) => Err(ArchiveError::Cancelled),
        Some(path) => extract(work, path, progress).map(|(name, dir)| {
            Ready::Extracted(Extracted {
                archive: archive.clone(),
                name,
                dir,
            })
        }),
        None => Ok(Ready::Spec(spec)),
    };
    result.map_err(|source| RuntimeError::Extraction {
        archive,
        // Whatever stopped first, the user asked to stop.
        source: if is_cancelled(work.cancel) {
            ArchiveError::Cancelled
        } else {
            source
        },
    })
}

/// First entry the core accepts, written to a new private folder. The gate is held meanwhile.
fn extract(
    work: &Work<'_>,
    path: &Path,
    progress: &mut dyn FnMut(PrepareProgress<'_>),
) -> Result<(String, ContentDir), ArchiveError> {
    let _held = wait_for(work)?;
    let mut archive = SevenZ::open(path, work.cancel)?;
    let entry = archive
        .first_accepted(|name| accepts(work.extensions, name))
        .ok_or(ArchiveError::NoContent)?;
    let dir = ContentDir::new_in(work.temp_root).map_err(write_error)?;
    let mut failure = None;
    let written = write_atomic_with(&dir.path().join(&entry.name), FileMode::Private, |file| {
        let mut report = |done, total| {
            progress(PrepareProgress {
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
            Ok((entry.name, dir))
        }
    }
}

fn wait_for<'a>(work: &Work<'a>) -> Result<MutexGuard<'a, ()>, ArchiveError> {
    let deadline = work.gate_wait.map(|wait| Instant::now() + wait);
    loop {
        match work.gate.try_lock() {
            Ok(guard) => return Ok(guard),
            // It guards no data: whoever panicked while holding it left nothing half done.
            Err(TryLockError::Poisoned(p)) => return Ok(p.into_inner()),
            Err(TryLockError::WouldBlock) => {}
        }
        if is_cancelled(work.cancel) {
            return Err(ArchiveError::Cancelled);
        }
        let pause = match deadline {
            Some(deadline) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(ArchiveError::Busy);
                }
                left.min(GATE_POLL)
            }
            None => GATE_POLL,
        };
        std::thread::sleep(pause);
    }
}

/// File name of the content, for messages.
fn archive_name(spec: &ContentSpec) -> String {
    let path = match spec {
        ContentSpec::File(path) | ContentSpec::ZipCopy { archive: path } => Some(path),
        ContentSpec::Media { set, .. } => set.images.first().or(set.playlist.as_ref()),
        ContentSpec::Folder { dir, .. } => Some(dir),
        ContentSpec::NoGame => None,
    };
    path.and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests;
