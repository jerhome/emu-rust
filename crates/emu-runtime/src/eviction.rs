//! Keeps the copies taken out of `.7z` archives within `[library] archive_cache_mb` (ADR 0027, design v8.1 §3.2, §3.3):
//! before new ones are made, the least recently used are deleted, whatever their core.
//!
//! This is the only code that deletes copies without being asked to. A folder of floppies goes only when it can be made
//! again exactly as it was, all of it checked under its exclusive lock, which is kept until it is gone: every copy still
//! as extracted (size and CRC32), nothing else in the folder, no savestate that may hold its path. In doubt, it stays.
//! Nothing is deleted before enough has been found: when everything that may go would not do, all stays, and the new
//! copies are made all the same.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::archive::ArchiveError;
use crate::media::{is_disk_file_name, remove_folder, sweep};
use crate::saves::{STATE_SLOTS, read_state_header};
use crate::sevenz::{is_cancelled, open_regular};
use crate::work_lock::{self, Attempt, GameLocks, Mode};
use crate::work_note::designates;
use crate::workcopy::{self, DirState, MANIFEST_NAME, SevenZipEntry, SevenZipFolder};
use crate::zip_copy::{OldCopy, crc_of, old_copies};

/// The folders of the application, all cores together, and what the copies may take there.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Room<'a> {
    pub save_dir: &'a Path,
    pub cache_dir: &'a Path,
    pub state_dir: &'a Path,
    pub bytes: u64,
}

impl Room<'_> {
    /// Called just before `needed` bytes are written, by the holder of the lock of the copies being made. `replaced`:
    /// bytes in place that the caller is about to delete itself; `own`: the folder it completes.
    ///
    /// Only a cancellation is an error, and nothing is deleted then: without enough room, the game is played all the same.
    pub fn make(
        &self,
        needed: u64,
        replaced: u64,
        own: Option<&Path>,
        cancel: &AtomicBool,
    ) -> Result<(), ArchiveError> {
        let mut found = Found::new(self);
        let mut total = found.total.saturating_sub(replaced).saturating_add(needed);
        if total <= self.bytes {
            return Ok(());
        }
        let candidates = found.candidates(own);
        // Not looked at yet.
        let mut left = candidates
            .iter()
            .fold(0u64, |s, c| s.saturating_add(c.size));
        let mut candidates = candidates.into_iter();
        let mut locks = Locks::default();
        // Again only after a refused deletion, whose size still counts.
        while total > self.bytes {
            let mut chosen = Vec::new();
            let mut freed = 0;
            while total - freed > self.bytes {
                let kept = total.saturating_sub(freed + left);
                let candidate = match candidates.next() {
                    Some(candidate) if kept <= self.bytes => candidate,
                    _ => {
                        advise(kept, self.bytes);
                        return Ok(());
                    }
                };
                left -= candidate.size;
                if is_cancelled(cancel) {
                    return Err(ArchiveError::Cancelled);
                }
                if self.may_go(&candidate, &mut locks, cancel)? {
                    freed += candidate.size;
                    chosen.push(candidate);
                }
            }
            if is_cancelled(cancel) {
                return Err(ArchiveError::Cancelled);
            }
            for candidate in chosen {
                if candidate.delete() {
                    total -= candidate.size;
                }
            }
        }
        Ok(())
    }

    /// Everything is checked under the exclusive lock, which joins `locks` when the answer is yes.
    fn may_go(
        &self,
        candidate: &Candidate,
        locks: &mut Locks,
        cancel: &AtomicBool,
    ) -> Result<bool, ArchiveError> {
        let lock = match locks.take(candidate) {
            Taken::Already => None,
            Taken::New(lock) => Some(lock),
            Taken::Refused => return Ok(false),
        };
        let may_go = match &candidate.copy {
            Copies::Dos(copy) => copy.is_unused_since(),
            Copies::Floppies {
                core_dir,
                name,
                folder,
            } => {
                let dir = core_dir.join(name);
                !self.may_have_state(core_dir, &folder.game, &dir)
                    && is_untouched(&dir, folder, cancel)?
            }
        };
        if let (true, Some(lock)) = (may_go, lock) {
            locks.0.push((candidate.lock_file(), lock));
        }
        Ok(may_go)
    }

    /// Whether a savestate may hold the path of the copies in `dir`, made for `game`. A session keeps its lock for as
    /// long as it can save one.
    fn may_have_state(&self, core_dir: &Path, game: &str, dir: &Path) -> bool {
        let Some(core_id) = core_dir.file_name() else {
            return true;
        };
        // Not given: where the states are is not known.
        if self.state_dir.as_os_str().is_empty() {
            return true;
        }
        let states = self.state_dir.join(core_id);
        find_state(self.state_dir, &states, game, dir).unwrap_or_else(|e| {
            tracing::warn!(
                "savestates of {} not readable ({}): copies kept",
                core_id.to_string_lossy(),
                e.kind()
            );
            true
        })
    }
}

/// An error leaves the question open.
fn find_state(state_dir: &Path, states: &Path, game: &str, dir: &Path) -> io::Result<bool> {
    // Asked by name first: the file system may spell the names it lists otherwise (Unicode forms).
    for slot in 0..STATE_SLOTS {
        match fs::symlink_metadata(states.join(format!("{game}.state{slot}"))) {
            Ok(_) => return Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    let items = match fs::read_dir(states) {
        Ok(items) => items,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // No state was ever made, unless this is a link to a volume that is not there.
            let is_there = |path: &Path| fs::symlink_metadata(path).is_ok_and(|m| !m.is_dir());
            return if is_there(states) || is_there(state_dir) {
                Err(e)
            } else {
                Ok(false)
            };
        }
        Err(e) => return Err(e),
    };
    let of_game = format!("{game}.state").to_lowercase();
    for item in items {
        let item = item?;
        let name = item.file_name().to_string_lossy().to_lowercase();
        if name.starts_with(&of_game) {
            return Ok(true);
        }
        let slot = name.rsplit_once(".state").map(|(_, slot)| slot);
        if !slot.is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        let file = open_regular(&item.path())?;
        let header = read_state_header(io::BufReader::new(file)).map_err(io::Error::other)?;
        if header.work_dir.is_some_and(|note| designates(&note, dir)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the folder still holds what was extracted, and only that. Whatever cannot be read says no.
fn is_untouched(
    dir: &Path,
    seen: &SevenZipFolder,
    cancel: &AtomicBool,
) -> Result<bool, ArchiveError> {
    let Ok(DirState::Manifest(manifest)) = workcopy::inspect(dir, is_disk_file_name) else {
        return Ok(false);
    };
    // Used, or made again, since it was listed.
    if manifest.seven_zip.as_ref() != Some(seen) {
        return Ok(false);
    }
    let playlist = format!("{}.m3u", seen.game);
    let ours = |item: &fs::DirEntry| {
        item.file_type().is_ok_and(|t| t.is_file())
            && item.file_name().to_str().is_some_and(|name| {
                name == MANIFEST_NAME
                    || name == playlist
                    || manifest.entries.iter().any(|e| e.copy == name)
            })
    };
    let Ok(mut items) = fs::read_dir(dir) else {
        return Ok(false);
    };
    if !items.all(|item| item.is_ok_and(|item| ours(&item))) {
        return Ok(false);
    }
    for entry in &manifest.entries {
        let Some(extracted) = entry.seven_zip else {
            return Ok(false);
        };
        if !is_as_extracted(&dir.join(&entry.copy), extracted, cancel)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn is_as_extracted(
    copy: &Path,
    extracted: SevenZipEntry,
    cancel: &AtomicBool,
) -> Result<bool, ArchiveError> {
    let same_size = |meta: io::Result<fs::Metadata>| {
        meta.is_ok_and(|m| m.is_file() && m.len() == extracted.size)
    };
    if !same_size(fs::symlink_metadata(copy)) {
        return Ok(false);
    }
    let Ok(file) = open_regular(copy) else {
        return Ok(false);
    };
    if !same_size(file.metadata()) {
        return Ok(false);
    }
    match crc_of(file, cancel) {
        Ok(crc) => Ok(crc == extracted.crc32),
        Err(ArchiveError::Cancelled) => Err(ArchiveError::Cancelled),
        Err(_) => Ok(false),
    }
}

/// Copies that may be made again, to be checked.
struct Candidate {
    copy: Copies,
    size: u64,
    last_used: u64,
}

enum Copies {
    Floppies {
        /// `<save_dir>/<core_id>`.
        core_dir: PathBuf,
        /// Of the folder.
        name: String,
        folder: SevenZipFolder,
    },
    Dos(OldCopy),
}

impl Candidate {
    /// The game is the one of the manifest: `Foo (2).disks` may be the second folder of « Foo ».
    fn lock_file(&self) -> PathBuf {
        match &self.copy {
            Copies::Floppies {
                core_dir, folder, ..
            } => work_lock::lock_path(core_dir, &folder.game),
            Copies::Dos(copy) => copy.lock_file(),
        }
    }

    /// `false`: all or part of it is still there; what is left of a DOS copy is never taken for a good one.
    fn delete(&self) -> bool {
        let deleted = match &self.copy {
            Copies::Floppies { core_dir, name, .. } => {
                remove_folder(core_dir, &core_dir.join(name), name).map_err(|e| e.without_path())
            }
            Copies::Dos(copy) => copy
                .delete()
                .map(|()| true)
                .map_err(|e| e.kind().to_string()),
        };
        match deleted {
            Ok(_) => true,
            Err(e) => {
                tracing::warn!("older copies kept, they cannot be deleted: {e}");
                false
            }
        }
    }
}

/// Exclusive locks of the copies about to go; two folders of one game share theirs.
#[derive(Default)]
struct Locks(Vec<(PathBuf, GameLocks)>);

enum Taken {
    New(GameLocks),
    Already,
    /// Being played or made, here or in another window, or no lock possible.
    Refused,
}

impl Locks {
    fn take(&self, candidate: &Candidate) -> Taken {
        let file = candidate.lock_file();
        if self.0.iter().any(|(held, _)| *held == file) {
            return Taken::Already;
        }
        match GameLocks::try_acquire_files([file], Mode::Exclusive) {
            Attempt::Held(lock) => Taken::New(lock),
            Attempt::Busy | Attempt::Impossible(_) => Taken::Refused,
        }
    }
}

/// What the copies take now, all cores together. Links are neither followed nor counted; what cannot be read counts for
/// nothing.
struct Found {
    total: u64,
    /// Every visible folder: core folder, name, size.
    folders: Vec<(PathBuf, String, u64)>,
    dos: Vec<OldCopy>,
}

impl Found {
    /// Takes back on the way what dead processes left.
    fn new(room: &Room<'_>) -> Self {
        let mut found = Self {
            total: 0,
            folders: Vec::new(),
            dos: Vec::new(),
        };
        for (core_dir, _) in subfolders(room.save_dir) {
            sweep_leftovers(&core_dir);
            for (dir, name) in subfolders(&core_dir) {
                let hidden = work_lock::is_hidden_work_name(&name);
                if !hidden && !name.ends_with(".disks") {
                    continue;
                }
                let size = size_of(dir);
                found.total = found.total.saturating_add(size);
                if !hidden {
                    found.folders.push((core_dir.clone(), name, size));
                }
            }
        }
        for (core_dir, _) in subfolders(room.cache_dir) {
            let (size, copies) = old_copies(&core_dir);
            found.total = found.total.saturating_add(size);
            found.dos.extend(copies);
        }
        found
    }

    /// The least recently used first.
    fn candidates(&mut self, own: Option<&Path>) -> Vec<Candidate> {
        let mut candidates = Vec::new();
        for (core_dir, name, size) in self.folders.drain(..) {
            let dir = core_dir.join(&name);
            if Some(dir.as_path()) == own {
                continue;
            }
            if let Ok(DirState::Manifest(manifest)) = workcopy::inspect(&dir, is_disk_file_name)
                && let Some(folder) = manifest.seven_zip
            {
                candidates.push(Candidate {
                    size,
                    last_used: folder.last_used,
                    copy: Copies::Floppies {
                        core_dir,
                        name,
                        folder,
                    },
                });
            }
        }
        candidates.extend(self.dos.drain(..).map(|copy| Candidate {
            size: copy.size,
            last_used: copy.last_used,
            copy: Copies::Dos(copy),
        }));
        // Stable: those of one second stay in the order they were found in.
        candidates.sort_by_key(|c| c.last_used);
        candidates
    }
}

/// Real folders in `dir`, sorted; the names that are not UTF-8 are not ours.
fn subfolders(dir: &Path) -> Vec<(PathBuf, String)> {
    let Ok(items) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<_> = items
        .flatten()
        .filter(|item| item.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|item| Some((item.path(), item.file_name().into_string().ok()?)))
        .collect();
    found.sort();
    found
}

/// A folder being made is one of a dead process only if its game can be locked.
fn sweep_leftovers(core_dir: &Path) {
    let mut games: Vec<String> = subfolders(core_dir)
        .iter()
        .filter_map(|(_, name)| work_lock::game_of_new_dir(name).map(str::to_owned))
        .collect();
    games.dedup();
    let mut locks = Vec::new();
    games.retain(|game| {
        match GameLocks::try_acquire(core_dir, std::slice::from_ref(game), Mode::Exclusive) {
            Attempt::Held(lock) => {
                locks.push(lock);
                true
            }
            Attempt::Busy | Attempt::Impossible(_) => false,
        }
    });
    sweep(core_dir, |name| {
        work_lock::is_evicted_dir(name)
            || work_lock::game_of_new_dir(name).is_some_and(|g| games.iter().any(|h| h == g))
    });
}

fn size_of(dir: PathBuf) -> u64 {
    let mut size = 0u64;
    let mut dirs = vec![dir];
    while let Some(dir) = dirs.pop() {
        for item in fs::read_dir(dir).into_iter().flatten().flatten() {
            // Of a link itself.
            match item.metadata() {
                Ok(meta) if meta.is_dir() => dirs.push(item.path()),
                Ok(meta) if meta.is_file() => size = size.saturating_add(meta.len()),
                _ => {}
            }
        }
    }
    size
}

/// `kept`: what stays whatever is deleted, with the new copies. Once per session.
fn advise(kept: u64, limit: u64) {
    if !first_advice() {
        return;
    }
    const MB: u64 = 1_000_000;
    tracing::warn!(
        "Les copies à garder dépassent la place prévue ({} Mo sur {} Mo) : augmentez le cache dans les Réglages.",
        kept.div_ceil(MB),
        limit / MB
    );
}

#[cfg(not(test))]
fn first_advice() -> bool {
    static GIVEN: AtomicBool = AtomicBool::new(false);
    !GIVEN.swap(true, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
thread_local! {
    static WARNED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn first_advice() -> bool {
    !WARNED.replace(true)
}

#[cfg(test)]
mod tests;
