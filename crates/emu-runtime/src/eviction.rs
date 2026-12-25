//! Keeps the copies taken out of `.7z` archives within `[library] archive_cache_mb` (ADR 0027, design v8.1 §3.2, §3.3):
//! before new ones are made, the least recently used are deleted, whatever their core.
//!
//! This is the only code that deletes copies without being asked to. A folder of floppies goes only when it can be made
//! again exactly as it was, all of it checked under the exclusive lock it is deleted under: every copy still as extracted
//! (size and CRC32), nothing else in the folder, no savestate that may hold its path, the name of the game in the
//! registry. In doubt, it stays. A copy made for a DOS game and a CD are only read by the cores and come back at the same
//! path: they go unless someone plays them.
//!
//! Nothing is deleted before enough has been found: when everything that may go would not do, all stays, and the new
//! copies are made all the same. For a new CD only, the older CDs then go: the cache would grow with each one.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::archive::ArchiveError;
use crate::crash;
use crate::disc_copy::{self, OldDisc, old_discs};
use crate::identity::is_registered;
use crate::media::{is_disk_file_name, remove_folder, sweep};
use crate::saves::{STATE_SLOTS, read_state_header};
use crate::sevenz::{is_cancelled, open_regular, test_point};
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

/// Why the copies are looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// To make room now. What dead processes left is deleted on the way.
    Delete,
    /// To tell what would happen: nothing is written but the locks, and no copy is read again.
    Foresee,
}

/// What the room is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    /// Floppies, or a DOS game.
    Copies,
    Disc,
}

impl Room<'_> {
    /// Called when `needed` bytes are about to be written, under the lock of the copies they are for. `replaced`: bytes
    /// in place that the caller deletes next; `own`: the folder it completes or replaces.
    ///
    /// Only a cancellation is an error: without enough room, the game is played all the same. Nothing is deleted before
    /// all has been chosen; from then on, a cancellation stops the work where it is, which costs no progress.
    ///
    /// Returns what stays whatever is deleted, with the new copies, when that is more than the cache.
    pub fn make(
        &self,
        needed: u64,
        replaced: u64,
        own: Option<&Path>,
        cancel: &AtomicBool,
    ) -> Result<Option<u64>, ArchiveError> {
        self.make_for(Need::Copies, needed, replaced, own, cancel)
    }

    /// [`Self::make`] for a CD: when there cannot be enough room, all the older CDs that may go do, and only them.
    ///
    /// Returns what the cache then holds, with the new CD, when that is more than its limit.
    pub fn make_for_disc(
        &self,
        needed: u64,
        replaced: u64,
        own: Option<&Path>,
        cancel: &AtomicBool,
    ) -> Result<Option<u64>, ArchiveError> {
        self.make_for(Need::Disc, needed, replaced, own, cancel)
    }

    fn make_for(
        &self,
        need: Need,
        needed: u64,
        replaced: u64,
        own: Option<&Path>,
        cancel: &AtomicBool,
    ) -> Result<Option<u64>, ArchiveError> {
        let mut search = Search::new(self, Purpose::Delete, need, needed, replaced, own);
        let last_call = || {
            test_point::reached(cancel);
            crash::between_locks();
            if is_cancelled(cancel) {
                return Err(ArchiveError::Cancelled);
            }
            Ok(())
        };
        // Again only when some of the chosen ones could not go after all: their size still counts.
        while search.total > self.bytes {
            let chosen = match self.choose(&mut search, cancel)? {
                Choice::Enough(chosen) => chosen,
                Choice::OverLimit(kept) => {
                    advise(kept, self.bytes);
                    return Ok(Some(kept));
                }
                Choice::OnlyDiscs(discs) => {
                    last_call()?;
                    self.let_discs_go(discs, &mut search, cancel)?;
                    advise(search.total, self.bytes);
                    return Ok(Some(search.total));
                }
            };
            last_call()?;
            self.delete(chosen, &mut search, cancel)?;
        }
        Ok(None)
    }

    /// What [`Self::make_for_disc`] would return, without deleting anything. An estimate: the floppies are not read
    /// again.
    pub fn foresee(
        &self,
        needed: u64,
        replaced: u64,
        own: Option<&Path>,
        cancel: &AtomicBool,
    ) -> Result<Option<u64>, ArchiveError> {
        let purpose = Purpose::Foresee;
        let mut search = Search::new(self, purpose, Need::Disc, needed, replaced, own);
        if search.total <= self.bytes {
            return Ok(None);
        }
        Ok(match self.choose(&mut search, cancel)? {
            Choice::Enough(_) => None,
            Choice::OverLimit(kept) => Some(kept),
            Choice::OnlyDiscs(discs) => {
                self.let_discs_go(discs, &mut search, cancel)?;
                Some(search.total)
            }
        })
    }

    /// One by one, each under its lock and checked again. To foresee, they are only taken off the total.
    fn let_discs_go(
        &self,
        discs: Vec<Candidate>,
        search: &mut Search,
        cancel: &AtomicBool,
    ) -> Result<(), ArchiveError> {
        for disc in discs {
            if is_cancelled(cancel) {
                return Err(ArchiveError::Cancelled);
            }
            let Taken::New(_lock) = Locks::default().take(&disc) else {
                continue;
            };
            if self.may_go(&disc, search.purpose, &mut search.unreadable, cancel)? {
                let freed = match search.purpose {
                    Purpose::Delete => disc.delete(),
                    Purpose::Foresee => disc.size,
                };
                search.total = search.total.saturating_sub(freed);
            }
        }
        Ok(())
    }

    /// The least recently used copies that make enough room. Deletes nothing.
    fn choose(&self, search: &mut Search, cancel: &AtomicBool) -> Result<Choice, ArchiveError> {
        let mut chosen = Chosen::default();
        let mut freed = 0;
        while search.total.saturating_sub(freed) > self.bytes {
            let kept = search.total.saturating_sub(freed + search.left);
            let next = if kept <= self.bytes {
                search.candidates.next()
            } else {
                None
            };
            let Some(candidate) = next else {
                if search.need == Need::Disc {
                    return Ok(Choice::OnlyDiscs(chosen.discs(&mut search.candidates)));
                }
                drop(chosen);
                return self.count_kept(kept, search, cancel);
            };
            search.left -= candidate.size;
            if is_cancelled(cancel) {
                return Err(ArchiveError::Cancelled);
            }
            let lock = match chosen.locks.take(&candidate) {
                Taken::Already => None,
                Taken::New(lock) => Some(lock),
                Taken::Refused => continue,
            };
            if !self.may_go(&candidate, search.purpose, &mut search.unreadable, cancel)? {
                continue;
            }
            freed += candidate.size;
            match lock {
                _ if search.purpose == Purpose::Foresee => chosen.let_go.push(candidate),
                Some(_) if chosen.locks.0.len() == MAX_LOCKS => chosen.let_go.push(candidate),
                lock => {
                    let lock = lock.map(|l| (candidate.lock_file(), l));
                    chosen.locks.0.extend(lock);
                    chosen.held.push(candidate);
                }
            }
        }
        Ok(Choice::Enough(chosen))
    }

    /// It is too much already: nothing goes. Those that were not looked at are, as for an estimate, for the total.
    fn count_kept(
        &self,
        mut kept: u64,
        search: &mut Search,
        cancel: &AtomicBool,
    ) -> Result<Choice, ArchiveError> {
        for candidate in search.candidates.by_ref() {
            if is_cancelled(cancel) {
                return Err(ArchiveError::Cancelled);
            }
            let goes = match Locks::default().take(&candidate) {
                Taken::New(_lock) => {
                    self.may_go(&candidate, Purpose::Foresee, &mut search.unreadable, cancel)?
                }
                _ => false,
            };
            if !goes {
                kept = kept.saturating_add(candidate.size);
            }
        }
        Ok(Choice::OverLimit(kept))
    }

    fn delete(
        &self,
        chosen: Chosen,
        search: &mut Search,
        cancel: &AtomicBool,
    ) -> Result<(), ArchiveError> {
        let Chosen {
            locks,
            held,
            let_go,
        } = chosen;
        for candidate in held {
            search.total = search.total.saturating_sub(candidate.delete());
        }
        drop(locks);
        // Another window may have played these since: all is checked again.
        for candidate in let_go {
            if let Taken::New(_lock) = Locks::default().take(&candidate)
                && self.may_go(&candidate, search.purpose, &mut search.unreadable, cancel)?
            {
                search.total = search.total.saturating_sub(candidate.delete());
            }
        }
        Ok(())
    }

    /// Under the exclusive lock of the candidate. `unreadable`: core folders whose states cannot be read, found on the way.
    fn may_go(
        &self,
        candidate: &Candidate,
        purpose: Purpose,
        unreadable: &mut Vec<PathBuf>,
        cancel: &AtomicBool,
    ) -> Result<bool, ArchiveError> {
        let (core_dir, name, folder) = match &candidate.copy {
            Copies::Dos(copy) => return Ok(copy.is_unused_since()),
            Copies::Disc(disc) => return Ok(disc.is_unused_since()),
            Copies::Floppies {
                core_dir,
                name,
                folder,
            } => (core_dir, name, folder),
        };
        if unreadable.contains(core_dir) || !is_registered(core_dir, &folder.game) {
            return Ok(false);
        }
        let dir = core_dir.join(name);
        match self.may_have_state(core_dir, &folder.game, &dir) {
            Ok(false) if purpose == Purpose::Foresee => Ok(true),
            Ok(false) => is_untouched(&dir, folder, cancel),
            Ok(true) => Ok(false),
            Err(what) => {
                if purpose == Purpose::Delete {
                    tracing::warn!(
                        "working copies kept, their savestates cannot be checked: {what}"
                    );
                }
                unreadable.push(core_dir.clone());
                Ok(false)
            }
        }
    }

    /// Whether a savestate may hold the path of the copies in `dir`, made for `game`. A session keeps its lock for as
    /// long as it can save one. Read again for each folder: a session that was there when the states were last read may
    /// have saved one and ended since, which leaves no trace in its copies.
    ///
    /// An error leaves the question open, for all the copies of the core; without any path.
    fn may_have_state(&self, core_dir: &Path, game: &str, dir: &Path) -> Result<bool, String> {
        // Empty: where the states are is not known.
        let Some(core_id) = core_dir
            .file_name()
            .filter(|_| !self.state_dir.as_os_str().is_empty())
        else {
            return Err("no folder of states".into());
        };
        let states = self.state_dir.join(core_id);
        let of_folder =
            |e: io::Error| format!("folder {}, {}", core_id.to_string_lossy(), e.kind());
        // Asked by name first: the file system may spell the names it lists otherwise (Unicode forms).
        for slot in 0..STATE_SLOTS {
            match fs::symlink_metadata(states.join(format!("{game}.state{slot}"))) {
                Ok(_) => return Ok(true),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(of_folder(e)),
            }
        }
        let items = match fs::read_dir(&states) {
            Ok(items) => items,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // No state was ever made, unless this is a link to a volume that is not there.
                let is_there = |path: &Path| fs::symlink_metadata(path).is_ok_and(|m| !m.is_dir());
                return if is_there(&states) || is_there(self.state_dir) {
                    Err(of_folder(e))
                } else {
                    Ok(false)
                };
            }
            Err(e) => return Err(of_folder(e)),
        };
        let of_game = format!("{game}.state").to_lowercase();
        for item in items {
            let item = item.map_err(of_folder)?;
            let file_name = item.file_name();
            let file_name = file_name.to_string_lossy();
            let name = file_name.to_lowercase();
            if name.starts_with(&of_game) {
                return Ok(true);
            }
            let slot = name.rsplit_once(".state").map(|(_, slot)| slot);
            if !slot.is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())) {
                continue;
            }
            let file = open_regular(&item.path())
                .map_err(|e| format!("file {file_name}, {}", e.kind()))?;
            let header = read_state_header(io::BufReader::new(file))
                .map_err(|_| format!("file {file_name}, not a readable state"))?;
            if header.work_dir.is_some_and(|note| designates(&note, dir)) {
                return Ok(true);
            }
        }
        Ok(false)
    }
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

/// The copies while they are gone through.
struct Search {
    purpose: Purpose,
    need: Need,
    /// What the cache would hold with the new copies, less what has been deleted.
    total: u64,
    /// Not looked at yet, the least recently used first.
    candidates: std::vec::IntoIter<Candidate>,
    /// Their size.
    left: u64,
    /// Core folders whose states cannot be read.
    unreadable: Vec<PathBuf>,
}

impl Search {
    fn new(
        room: &Room<'_>,
        purpose: Purpose,
        need: Need,
        needed: u64,
        replaced: u64,
        own: Option<&Path>,
    ) -> Self {
        let mut found = Found::new(room, purpose);
        let total = found.total.saturating_sub(replaced).saturating_add(needed);
        let candidates = if total > room.bytes {
            found.candidates(own)
        } else {
            Vec::new()
        };
        Self {
            purpose,
            need,
            total,
            left: candidates
                .iter()
                .fold(0u64, |s, c| s.saturating_add(c.size)),
            candidates: candidates.into_iter(),
            unreadable: Vec::new(),
        }
    }
}

enum Choice {
    Enough(Chosen),
    /// Whatever is deleted: what stays, with the new copies.
    OverLimit(u64),
    /// Same, for a CD: the older ones, to delete all the same. The least recently used first.
    OnlyDiscs(Vec<Candidate>),
}

/// Copies about to go.
#[derive(Default)]
struct Chosen {
    /// Of `held`.
    locks: Locks,
    held: Vec<Candidate>,
    /// Beyond [`MAX_LOCKS`], or only foreseen.
    let_go: Vec<Candidate>,
}

impl Chosen {
    /// The CDs among them, then among those not looked at yet. The locks are released.
    fn discs(self, next: &mut dyn Iterator<Item = Candidate>) -> Vec<Candidate> {
        let chosen = self.held.into_iter().chain(self.let_go);
        chosen
            .chain(next)
            .filter(|c| matches!(c.copy, Copies::Disc(_)))
            .collect()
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
    /// Only read by the cores, and extracted again at the same path: its game may have savestates.
    Disc(OldDisc),
}

impl Candidate {
    /// The game is the one of the manifest: `Foo (2).disks` may be the second folder of « Foo ».
    fn lock_file(&self) -> PathBuf {
        match &self.copy {
            Copies::Floppies {
                core_dir, folder, ..
            } => work_lock::lock_path(core_dir, &folder.game),
            Copies::Dos(copy) => copy.lock_file(),
            Copies::Disc(disc) => disc.lock_file(),
        }
    }

    /// Bytes given back: a hidden folder whose files cannot be removed still takes its place.
    fn delete(&self) -> u64 {
        let before = self.occupied();
        let deleted = match &self.copy {
            Copies::Floppies { core_dir, name, .. } => {
                remove_folder(core_dir, &core_dir.join(name), name)
                    .map(drop)
                    .map_err(|e| e.without_path())
            }
            Copies::Dos(copy) => copy.delete().map_err(|e| e.kind().to_string()),
            Copies::Disc(disc) => disc.delete().map_err(|e| e.kind().to_string()),
        };
        if let Err(e) = deleted {
            tracing::warn!("older copies kept, they cannot be deleted: {e}");
        }
        before.saturating_sub(self.occupied())
    }

    /// Now, with what is left of the same folder once hidden.
    fn occupied(&self) -> u64 {
        match &self.copy {
            Copies::Floppies { core_dir, name, .. } => {
                let hidden = format!(".{name}.evicted-");
                subfolders(core_dir)
                    .into_iter()
                    .filter(|(_, n)| n == name || n.starts_with(&hidden))
                    .fold(0, |sum, (dir, _)| sum.saturating_add(size_of(dir)))
            }
            Copies::Dos(copy) => copy.occupied(),
            Copies::Disc(disc) => disc.occupied(),
        }
    }
}

/// Each is an open file, and macOS gives a program 256 of them. Beyond, the copies are checked, let go, then checked
/// again just before they are deleted.
const MAX_LOCKS: usize = 64;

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
    discs: Vec<OldDisc>,
}

impl Found {
    /// Without what dead processes left, which is taken back on the way or only left out.
    fn new(room: &Room<'_>, purpose: Purpose) -> Self {
        let mut found = Self {
            total: 0,
            folders: Vec::new(),
            dos: Vec::new(),
            discs: Vec::new(),
        };
        for (core_dir, _) in subfolders(room.save_dir) {
            if purpose == Purpose::Delete {
                sweep_leftovers(&core_dir);
            }
            for (dir, name) in subfolders(&core_dir) {
                let hidden = work_lock::is_hidden_work_name(&name);
                if !hidden && !name.ends_with(".disks") {
                    continue;
                }
                if purpose == Purpose::Foresee && is_leftover(&core_dir, &name) {
                    continue;
                }
                let size = size_of(dir);
                found.total = found.total.saturating_add(size);
                if !hidden {
                    found.folders.push((core_dir.clone(), name, size));
                }
            }
        }
        for (core_dir, name) in subfolders(room.cache_dir) {
            // The CDs, common to all cores.
            if name == disc_copy::FOLDER {
                let (size, discs) = old_discs(&core_dir, purpose);
                found.total = found.total.saturating_add(size);
                found.discs = discs;
                continue;
            }
            let (size, copies) = old_copies(&core_dir, purpose);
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
        let discs = self
            .discs
            .drain(..)
            .filter(|disc| Some(disc.folder()) != own);
        candidates.extend(discs.map(|disc| Candidate {
            size: disc.size,
            last_used: disc.last_used,
            copy: Copies::Disc(disc),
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
    sweep(core_dir, work_lock::is_evicted_dir);
    let mut games: Vec<String> = subfolders(core_dir)
        .iter()
        .filter_map(|(_, name)| work_lock::game_of_new_dir(name).map(str::to_owned))
        .collect();
    games.dedup();
    for game in games {
        let made_for = |name: &str| work_lock::game_of_new_dir(name) == Some(&game);
        if let Attempt::Held(_lock) =
            GameLocks::try_acquire(core_dir, std::slice::from_ref(&game), Mode::Exclusive)
        {
            sweep(core_dir, made_for);
        }
    }
}

/// Whether [`sweep_leftovers`] would delete this folder.
fn is_leftover(core_dir: &Path, name: &str) -> bool {
    let is_free = |game: &str| {
        let game = [game.to_owned()];
        let attempt = GameLocks::try_acquire(core_dir, &game, Mode::Exclusive);
        matches!(attempt, Attempt::Held(_))
    };
    work_lock::is_evicted_dir(name) || work_lock::game_of_new_dir(name).is_some_and(is_free)
}

pub(crate) fn size_of(dir: PathBuf) -> u64 {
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
