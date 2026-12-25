//! The CD of a console in a `.zip` or a `.7z` (design v8.1 §9.3.7). `emu-library` says which files of the archive make
//! it, `emu-runtime` extracts them to the cache: this is the only place that joins the two.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use emu_library::{
    DiscRegion, LibraryError, disc_info, disc_needs_32x, read_archived_disc, rewrite_cue,
};
use emu_runtime::{
    ArchiveError, DiscEntry, DiscLookup, DiscOffer, DiscSource, ExtractedDisc, FixedCue,
    PrepareOptions, PrepareProgress, RuntimeError, extract_disc, find_disc,
};

use crate::lang::Message;
use crate::ui::text;

/// What the archive of a game holds.
#[derive(Debug)]
pub(crate) enum FoundDisc {
    /// Not the CD of a console: the launch goes on as before.
    None,
    /// Already in the cache, and locked from now on.
    Extracted(ProbedDisc),
    Missing(DiscOffer),
}

/// A CD of the cache and what the launch has to know about it.
#[derive(Debug, Clone)]
pub(crate) struct ProbedDisc {
    pub disc: ExtractedDisc,
    /// The boot program of a Sega CD 32X disc is there.
    pub needs_32x: bool,
    /// From its header. `None`: it does not say, or cannot be read (`.chd`, `.pbp`).
    pub region: Option<DiscRegion>,
    /// Just extracted, and the cache now holds this much, more than its limit.
    pub over_limit: Option<u64>,
}

impl ProbedDisc {
    /// Reads the first sectors of the disc: never on the interface thread. What cannot be read stops nothing.
    fn new(disc: ExtractedDisc, over_limit: Option<u64>) -> Self {
        let content = disc.content();
        let folder = content.parent().unwrap_or(content);
        let unread = |e: LibraryError| {
            tracing::warn!(
                "unreadable header of the extracted CD: {}",
                e.relative_to(folder)
            );
        };
        let needs_32x = disc_needs_32x(content).map_err(unread).unwrap_or(false);
        let info = disc_info(content).map_err(unread).unwrap_or(None);
        Self {
            needs_32x,
            region: info.and_then(|i| i.region),
            over_limit,
            disc,
        }
    }
}

#[derive(Debug)]
pub(crate) enum DiscFailure {
    Cancelled,
    /// With file names but no folder. Untrusted text: clean it before display.
    Refused(Message),
}

impl From<RuntimeError> for DiscFailure {
    fn from(e: RuntimeError) -> Self {
        if e.is_cancelled() {
            Self::Cancelled
        } else {
            Self::Refused(text::preparation_error(&e))
        }
    }
}

type Find =
    dyn Fn(&Path, &PrepareOptions, &AtomicBool) -> Result<FoundDisc, DiscFailure> + Send + Sync;
type Extract = dyn Fn(
        &Path,
        &PrepareOptions,
        &mut dyn FnMut(PrepareProgress<'_>),
        &AtomicBool,
    ) -> Result<ProbedDisc, DiscFailure>
    + Send
    + Sync;

/// Both steps block: never on the interface thread. The tests of the screens put fake ones instead.
#[derive(Clone)]
pub(crate) struct DiscPreparer {
    pub find: Arc<Find>,
    pub extract: Arc<Extract>,
}

impl Default for DiscPreparer {
    fn default() -> Self {
        Self {
            find: Arc::new(find),
            extract: Arc::new(extract),
        }
    }
}

fn find(
    archive: &Path,
    options: &PrepareOptions,
    cancel: &AtomicBool,
) -> Result<FoundDisc, DiscFailure> {
    let found = with_source(archive, cancel, |source| find_disc(source, options, cancel))?;
    Ok(match found {
        None => FoundDisc::None,
        Some(DiscLookup::Extracted(disc)) => FoundDisc::Extracted(ProbedDisc::new(disc, None)),
        Some(DiscLookup::Missing(offer)) => FoundDisc::Missing(offer),
    })
}

fn extract(
    archive: &Path,
    options: &PrepareOptions,
    progress: &mut dyn FnMut(PrepareProgress<'_>),
    cancel: &AtomicBool,
) -> Result<ProbedDisc, DiscFailure> {
    let made = with_source(archive, cancel, |source| {
        extract_disc(source, options, progress, cancel)
    })?;
    match made {
        Some(made) => Ok(ProbedDisc::new(made.disc, made.over_limit)),
        // It held a CD when the question was asked.
        None => Err(RuntimeError::Extraction {
            archive: file_name(archive),
            source: ArchiveError::Changed,
        }
        .into()),
    }
}

fn file_name(archive: &Path) -> String {
    let name = archive.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Calls `work` with the CD of the archive; `None` when it holds none.
fn with_source<T>(
    archive: &Path,
    cancel: &AtomicBool,
    work: impl FnOnce(&DiscSource<'_>) -> Result<T, RuntimeError>,
) -> Result<Option<T>, DiscFailure> {
    let disc = match read_archived_disc(archive, cancel) {
        Ok(None) => return Ok(None),
        Ok(Some(Ok(disc))) => disc,
        Ok(Some(Err(refusal))) => return Err(DiscFailure::Refused(text::disc_refusal(refusal))),
        Err(LibraryError::Cancelled) => return Err(DiscFailure::Cancelled),
        Err(e) => {
            let folder = archive.parent().unwrap_or(archive);
            return Err(DiscFailure::Refused(Message::same(
                e.relative_to(folder).to_string(),
            )));
        }
    };
    let entry = |file: emu_library::ArchivedFile| DiscEntry {
        entry: file.entry,
        size: file.size,
        crc32: file.crc32,
    };
    let fix_cue = |cue: &[u8], files: &[(String, String)]| {
        rewrite_cue(cue, files).map(|fixed| FixedCue {
            text: fixed.text,
            cited: fixed.cited,
        })
    };
    let is_cue = disc.main.entry.to_ascii_lowercase().ends_with(".cue");
    let source = DiscSource {
        archive,
        main: entry(disc.main),
        tracks: disc.tracks.into_iter().map(entry).collect(),
        fix_cue: if is_cue { Some(&fix_cue) } else { None },
    };
    Ok(Some(work(&source)?))
}
