//! Preparation of a launch before the emulator exists (ADR 0027, design v8.1 §3.1): what is long (extracting a `.7z`)
//! happens here, with progress and cancellation. The interface does not depend on the archive format.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::archive::ArchiveError;
use crate::error::RuntimeError;
use crate::identity::GameIdentity;
use crate::media::ContentSpec;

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

/// Decoded bytes, over all the wanted entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrepareProgress<'a> {
    pub done: u64,
    /// From the sizes the archive declares; may be 0.
    pub total: u64,
    /// File name of the current entry, without its folders. Untrusted text: clean it before display.
    pub entry: &'a str,
}

/// A content ready for [`crate::Emulator::load_prepared`]. Opaque and `Send`: made on a worker thread, then moved to
/// the thread of the emulator. It owns the temporary folder and the locks: dropping it instead of loading it deletes
/// that folder and releases the locks. Working copies already completed are kept, as after any launch.
#[derive(Debug)]
pub struct PreparedLaunch {
    spec: ContentSpec,
}

impl PreparedLaunch {
    pub(crate) fn into_spec(self) -> ContentSpec {
        self.spec
    }
}

/// Whether `spec` has to go through [`prepare_launch`] on a worker thread. `extensions`: those the core accepts, lower
/// case, without the dot (`.info` file). Always `false` for a `.zip`. Never opens an archive, so it can be called from
/// the interface thread; it may read a short `.m3u`.
pub fn needs_preparation(spec: &ContentSpec, extensions: &[String]) -> bool {
    // TODO(#16): `true` for a `.7z` to extract.
    let _ = (spec, extensions);
    false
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
    // TODO(#16): extraction.
    let _ = (core_id, identity, extensions, options, progress);
    if cancel.load(Ordering::Relaxed) {
        return Err(RuntimeError::Extraction {
            archive: archive_name(&spec),
            source: ArchiveError::Cancelled,
        });
    }
    Ok(PreparedLaunch { spec })
}

/// File name of the content, for messages.
fn archive_name(spec: &ContentSpec) -> String {
    let path = match spec {
        ContentSpec::File(path) => Some(path),
        ContentSpec::Media { set, .. } => set.images.first().or(set.playlist.as_ref()),
        ContentSpec::Folder { dir, .. } => Some(dir),
        ContentSpec::NoGame => None,
    };
    path.and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prepared_launch_can_change_thread() {
        fn is_send<T: Send>() {}
        is_send::<PreparedLaunch>();
    }

    #[test]
    fn a_cancelled_extraction_is_told_apart_and_names_no_folder() {
        let spec = ContentSpec::File(PathBuf::from("secret").join("Game.7z"));
        let error = |source| RuntimeError::Extraction {
            archive: archive_name(&spec),
            source,
        };
        assert!(error(ArchiveError::Cancelled).is_cancelled());
        assert!(!error(ArchiveError::Corrupt).is_cancelled());
        assert_eq!(
            error(ArchiveError::Corrupt).to_string(),
            "Game.7z : archive abîmée"
        );
    }
}
