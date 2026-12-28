//! The copy a cartridge of an added machine is played on (design v8.6 §5.2). A core may write into its file without a
//! word: the player's own is never handed over. The copy is a working copy like the others (same folder, manifest and
//! lock); at the end of the session it is deleted if it still is what it was made from, kept otherwise.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use emu_libretro::SystemInfo;

use super::copies::{Prepared, Wanted, remove_folder};
use super::{
    M3uLaunch, MAX_MEDIA_IMAGES, MediaPolicy, MediaRules, PreparedMedia, Shape, archive_kind,
    check_no_path_list_in, copy_name, disk_full, exists, has_saves_elsewhere, is_disk_file_name,
    is_playlist, read_playlist_for, work_dir_candidate,
};
use crate::content::{self, Limits, io_error};
use crate::crash;
use crate::error::RuntimeError;
use crate::prepare::{Extracted, Means, UnprotectedCopy};
use crate::saves::{game_name_from_str, read_bounded};
use crate::sevenz::open_regular;
use crate::work_lock::{Attempt, GameLocks, Mode};
use crate::work_note::WorkNote;
use crate::workcopy::{self, DirState, MANIFEST_NAME, ManifestEntry, Origin, Plan, Source};
use crate::zip_copy::crc_of;

/// More than any playlist generated for [`MAX_MEDIA_IMAGES`] images.
const MAX_GENERATED_PLAYLIST: usize = 1 << 20;

/// The content of a `ContentSpec::File`.
#[derive(Debug)]
pub(crate) struct OneFile {
    pub path: PathBuf,
    /// What was taken out of `path`, a `.7z`.
    pub extracted: Option<Extracted>,
    /// `path` is a `.7z` of several floppies, for a core that takes a playlist.
    pub floppies: bool,
}

/// Where the copy goes, and for which core.
pub(crate) struct PrivateTarget<'a> {
    pub info: &'a SystemInfo,
    pub save_name: &'a str,
    pub saves_core_dir: &'a Path,
    pub limits: Limits,
    pub means: &'a Means<'a>,
}

impl OneFile {
    /// The copy is `None` when it is a temporary one ([`UnprotectedCopy::UseTemporary`]).
    pub fn copy(
        self,
        to: &PrivateTarget<'_>,
    ) -> Result<(PreparedMedia, GameLocks, Option<PrivateCopy>), RuntimeError> {
        self.copy_inner(to).map_err(disk_full)
    }

    fn copy_inner(
        self,
        to: &PrivateTarget<'_>,
    ) -> Result<(PreparedMedia, GameLocks, Option<PrivateCopy>), RuntimeError> {
        let (path, limits, means) = (&self.path, to.limits, to.means);
        let exts = &to.info.valid_extensions;
        let game = game_name_from_str(to.save_name);
        let rules = MediaRules::new(MediaPolicy::WorkingCopy);
        let max = rules.max_copy_bytes;
        // Alone, a copied playlist would lead to the files of the player, or to none.
        let layout = is_playlist(path)
            .then(|| read_playlist_for(path, M3uLaunch::None, false))
            .transpose()?;
        let sources = match &layout {
            Some(layout) => layout.entries(),
            None => vec![path.clone()],
        };
        check_no_path_list_in(&sources)?;
        if sources.is_empty() {
            return Err(RuntimeError::InvalidMediaSet("no disk image".into()));
        }
        let mut plan = match &self.extracted {
            _ if layout.is_some() || self.floppies => {
                Plan::new(&sources, exts, limits, MAX_MEDIA_IMAGES, max, None, means)?
            }
            Some(extracted) => Plan::extracted(extracted, limits, means)?,
            None => {
                let opened = content::is_extracted(path, to.info);
                Plan::one_file(path, exts, opened, limits, max, means)?
            }
        };
        let wanted = Wanted {
            game: &game,
            sources: &sources,
            shape: Shape {
                layout: layout.as_ref(),
                launch: None,
                one: None,
            },
            rules: &rules,
            exts,
            saves_core_dir: to.saves_core_dir,
            limits,
            means,
            check_space: true,
        };
        let ready = match wanted.prepare_plan(&mut plan) {
            Err(e) if is_refused_in(&e, to.saves_core_dir) => {
                tracing::warn!("private copy not possible: {}", e.without_path());
                if means.unprotected == UnprotectedCopy::Refuse {
                    let first = work_dir_candidate(to.saves_core_dir, &game, 1);
                    return Err(if exists(&first).unwrap_or(true) {
                        RuntimeError::UnprotectedSavedCopy
                    } else {
                        RuntimeError::UnprotectedCopy
                    });
                }
                Prepared {
                    media: wanted.temporary(&mut plan)?,
                    locks: GameLocks::default(),
                    games: Vec::new(),
                    made: true,
                }
            }
            ready => ready?,
        };
        let media = PreparedMedia {
            dropped_lines: layout.as_ref().map_or(0, |l| l.dropped),
            ..ready.media
        };
        let copy = media.work_dir.clone().map(|dir| PrivateCopy {
            saves_core_dir: to.saves_core_dir.to_path_buf(),
            playlist: is_playlist(&media.content)
                .then(|| read_bounded(&media.content, MAX_GENERATED_PLAYLIST).ok())
                .flatten()
                .map(|text| (copy_name(&media.content), text)),
            note: WorkNote::of(&dir),
            dir,
            games: ready.games,
            found: !ready.made,
            locked: !ready.locks.is_empty(),
        });
        Ok((media, ready.locks, copy))
    }
}

/// The folder of the saves cannot be written.
fn is_refused_in(error: &RuntimeError, saves_core_dir: &Path) -> bool {
    matches!(
        error,
        RuntimeError::Io { path, source }
            if path.starts_with(saves_core_dir)
                && matches!(
                    source.kind(),
                    io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
                )
    )
}

/// The folder a cartridge is played in. To be dropped once the core is unloaded and the shared lock released: that is
/// when an untouched copy goes.
#[derive(Debug)]
pub(crate) struct PrivateCopy {
    saves_core_dir: PathBuf,
    dir: PathBuf,
    games: Vec<String>,
    /// Name and text of the generated playlist.
    playlist: Option<(String, Vec<u8>)>,
    /// Of the states made on the same copies by a computer.
    pub note: WorkNote,
    /// The folder was there before the session.
    pub found: bool,
    locked: bool,
}

impl Drop for PrivateCopy {
    fn drop(&mut self) {
        let name = copy_name(&self.dir);
        if !self.locked {
            return;
        }
        // Without waiting: whoever holds it plays on this copy, and deletes it later if it can.
        let taken = GameLocks::try_acquire(&self.saves_core_dir, &self.games, Mode::Exclusive);
        let Attempt::Held(_locks) = taken else {
            tracing::debug!("private copy {name} kept: in use");
            return;
        };
        crash::step();
        match self.is_untouched() {
            Ok(true) => {
                if let Err(e) = remove_folder(&self.saves_core_dir, &self.dir, &name) {
                    tracing::warn!("private copy {name} kept: {}", e.without_path());
                }
            }
            Ok(false) => tracing::info!("private copy {name} kept: the game wrote on it"),
            Err(e) => tracing::warn!("private copy {name} kept: {}", e.without_path()),
        }
    }
}

impl PrivateCopy {
    /// Whether the folder holds copies identical to their sources and nothing else. Under the exclusive lock: nothing
    /// read before counts.
    fn is_untouched(&self) -> Result<bool, RuntimeError> {
        if has_saves_elsewhere(&self.dir) {
            return Ok(false);
        }
        let DirState::Manifest(manifest) = workcopy::inspect(&self.dir, is_disk_file_name)? else {
            return Ok(false);
        };
        let owner = manifest.seven_zip.as_ref().map(|f| &f.game);
        if owner.is_some_and(|game| !self.games.contains(game)) {
            return Ok(false);
        }
        for item in fs::read_dir(&self.dir).map_err(|e| io_error(&self.dir, e))? {
            let item = item.map_err(|e| io_error(&self.dir, e))?;
            let name = item.file_name();
            let known = name == MANIFEST_NAME
                || manifest.entries.iter().any(|e| name == e.copy.as_str())
                || self.is_playlist(&item);
            if !known {
                return Ok(false);
            }
        }
        for entry in &manifest.entries {
            crash::step();
            if entry.origin != Origin::Set || !self.is_as_made(entry)? {
                return Ok(false);
            }
        }
        Ok(!manifest.entries.is_empty())
    }

    fn is_playlist(&self, item: &fs::DirEntry) -> bool {
        self.playlist.as_ref().is_some_and(|(name, text)| {
            item.file_name() == name.as_str()
                && item.file_type().is_ok_and(|t| t.is_file())
                && read_bounded(&item.path(), text.len()).is_ok_and(|now| now == *text)
        })
    }

    /// Whether the copy of `entry` is what a new one would be.
    fn is_as_made(&self, entry: &ManifestEntry) -> Result<bool, RuntimeError> {
        static NEVER: AtomicBool = AtomicBool::new(false);
        let copy = self.dir.join(&entry.copy);
        if !workcopy::is_regular_file(&copy)? {
            return Ok(false);
        }
        let open = |path: &Path| open_regular(path).map_err(|e| io_error(path, e));
        let holds = |size: u64, crc32: u32| {
            let file = open(&copy)?;
            let now = file.metadata().map_err(|e| io_error(&copy, e))?.len();
            Ok(now == size
                && crc_of(file, &NEVER).map_err(|e| crate::prepare::extraction_error(&copy, e))?
                    == crc32)
        };
        if let Some(extracted) = entry.seven_zip {
            return holds(extracted.size, extracted.crc32);
        }
        let Some(source) = entry.source_path() else {
            return Ok(false);
        };
        // Replaced since: what the copy was made from is gone.
        if !Source::open(&source, u64::MAX, &NEVER)?.matches(entry)? {
            return Ok(false);
        }
        match &entry.entry {
            None => same_bytes(open(&copy)?, open(&source)?).map_err(|e| io_error(&copy, e)),
            Some(name) if archive_kind(&source) == Some("zip") => {
                match content::announced(&source, name, Limits::DEFAULT)? {
                    Some((size, crc32)) => holds(size, crc32),
                    None => Ok(false),
                }
            }
            // A `.7z` in a folder of the first format: what came out of it was not recorded.
            Some(_) => Ok(false),
        }
    }
}

fn same_bytes(a: File, b: File) -> io::Result<bool> {
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let reader = |file| BufReader::with_capacity(1 << 16, file);
    let (mut a, mut b) = (reader(a), reader(b));
    loop {
        let (x, y) = (a.fill_buf()?, b.fill_buf()?);
        let n = x.len().min(y.len());
        if x[..n] != y[..n] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(x.is_empty() && y.is_empty());
        }
        a.consume(n);
        b.consume(n);
    }
}

#[cfg(test)]
mod tests;
