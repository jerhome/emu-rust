//! Life of the working-copy folders `<saves>/<core_id>/<game>[ (n)].disks/` (ADR 0027, design v8.1 §3.2): which one
//! holds the copies of a set, how one is made, completed and deleted.
//!
//! A visible `.disks` folder always has its manifest: without one it would pass for a folder of the first versions, where
//! the search stops, hiding the progress kept in the next ones. So a folder is made under a hidden name then renamed, and
//! renamed to a hidden name before it is emptied. All of it under the lock of the game (`work_lock.rs`), which the
//! session then keeps, shared, for as long as the core may use the copies.

use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use super::{
    MAX_MEDIA_IMAGES, MediaPolicy, MediaRules, PreparedMedia, Shape, Stage, WorkDirNotice,
    check_chosen, copy_name, exists, file_size, is_disk_file_name, is_path_list, is_playlist,
    list_full, parse_playlist, remove_link, work_dir_candidate, work_dir_for,
};
use super::{changes_of, recover, remove_changes, take_back};
use crate::added::{self, OrphanKind};
use crate::content::{Limits, io_error};
use crate::content_dir::ContentDir;
use crate::crash;
use crate::error::{RuntimeError, file_name};
use crate::eviction::size_of;
use crate::free_space;
use crate::prepare::{Means, UnprotectedCopy, extraction_error};
use crate::saves::{game_name_from_str, sync_dir};
use crate::work_lock::{self, Attempt, GameLocks, Mode};
use crate::work_note::ResetMark;
use crate::workcopy::{
    self, DirState, MANIFEST_NAME, Manifest, ManifestEntry, Origin, Plan, SevenZipFolder,
};

/// Most `<game> (n).disks` folders tried for one game name.
const MAX_WORK_DIRS: u32 = 64;
/// A folder just made may be held for a moment by an antivirus (Windows): tries of its renaming.
const RENAME_TRIES: u32 = 10;
const RENAME_PAUSE: Duration = Duration::from_millis(100);

/// A folder of working copies, for the library to show its size and offer to delete it ([`reset_work_dir`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkFolder {
    pub dir: PathBuf,
    pub bytes: u64,
    /// Newest write among its copies: the manifest, which a launch writes again, does not count.
    pub written: Option<SystemTime>,
}

/// The files of the player the copies of a folder were made from, whether they are still there or not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderSources {
    /// Those of the game itself.
    pub game: Vec<PathBuf>,
    /// Those of the disks added from the menu.
    pub added: Vec<PathBuf>,
    /// Names of the copies whose source is not known, each maybe the only one: put back in the list
    /// ([`crate::Disks::adopt_orphan`]), or that the manifest does not name (removed from the list, their copy kept).
    pub unknown: Vec<String>,
}

/// The folders of `save_name` whose manifest names one of `sources`. Reads only: no lock, no change.
/// A disk added from the menu does not count: its folder is the one of another game. A `.m3u` stands for its disks.
pub fn work_folders(
    saves_core_dir: &Path,
    save_name: &str,
    sources: &[PathBuf],
) -> Result<Vec<WorkFolder>, RuntimeError> {
    let mut keys = Vec::new();
    for source in sources {
        let listed = match is_playlist(source) {
            true => parse_playlist(source).unwrap_or_default(),
            false => Vec::new(),
        };
        keys.extend(
            listed
                .iter()
                .chain([source])
                .map(|p| workcopy::source_key(p)),
        );
    }
    let game = game_name_from_str(save_name);
    let mut folders = Vec::new();
    for n in 1..=MAX_WORK_DIRS {
        let dir = work_dir_candidate(saves_core_dir, &game, n);
        let DirState::Manifest(manifest) = workcopy::inspect(&dir, is_disk_file_name)? else {
            continue;
        };
        let ours =
            |e: &ManifestEntry| e.origin == Origin::Set && keys.iter().any(|k| k == e.source_key());
        if manifest.entries.iter().any(ours) {
            folders.push(WorkFolder {
                bytes: size_of(dir.clone()),
                written: last_write(&dir),
                dir,
            });
        }
    }
    Ok(folders)
}

/// Every folder that may be one of `game`, there or not.
pub(super) fn folders_of(saves_core_dir: &Path, game: &str) -> impl Iterator<Item = PathBuf> {
    (1..=MAX_WORK_DIRS).map(move |n| work_dir_candidate(saves_core_dir, game, n))
}

fn last_write(folder: &Path) -> Option<SystemTime> {
    let entries = fs::read_dir(folder).ok()?;
    entries
        .flatten()
        .filter(|e| e.file_name() != MANIFEST_NAME)
        .filter_map(|e| {
            if e.file_type().ok()?.is_dir() {
                last_write(&e.path())
            } else {
                e.metadata().ok()?.modified().ok()
            }
        })
        .max()
}

/// A set whose sources are copied.
pub(super) struct Wanted<'a> {
    /// Sanitized.
    pub game: &'a str,
    pub sources: &'a [PathBuf],
    pub shape: Shape<'a>,
    pub rules: &'a MediaRules,
    pub exts: &'a [String],
    pub saves_core_dir: &'a Path,
    pub limits: Limits,
    pub means: &'a Means<'a>,
    /// The room on the disk is looked at before anything is copied (machines added by the user).
    pub check_space: bool,
}

/// Copies ready for the core, and what protects them.
pub(super) struct Prepared {
    pub media: PreparedMedia,
    /// Empty: no lock is possible.
    pub locks: GameLocks,
    /// Those of `locks`.
    pub games: Vec<String>,
    /// The folder was made by this preparation.
    pub made: bool,
}

/// What [`Wanted::update`] did.
struct Update {
    made: bool,
    notice: Option<WorkDirNotice>,
}

/// Folder holding the copies of a set.
struct Folder {
    dir: PathBuf,
    /// `None`: made before manifests existed, its copies are adopted by name.
    manifest: Option<Manifest>,
    present: Vec<bool>,
    /// Entry of the manifest holding the copy of each plan item.
    assignment: Vec<Option<usize>>,
}

impl Folder {
    fn seven_zip(&self) -> Option<&SevenZipFolder> {
        self.manifest.as_ref()?.seven_zip.as_ref()
    }

    /// The lock this folder needs besides those of `games`.
    fn missing_lock(&self, games: &[String]) -> Option<String> {
        self.seven_zip()
            .map(|f| &f.game)
            .filter(|game| !games.contains(game))
            .cloned()
    }
}

enum Choice {
    Existing(Folder),
    /// None yet. `changed`: a folder made from another content of one of the sources.
    New {
        changed: Option<PathBuf>,
    },
}

enum Step<T> {
    Done(T),
    /// The folder was made for a game of another name: its lock is needed too.
    NeedsLock(String),
    /// Something has to be written first.
    Incomplete,
}

/// Where a plan item goes.
enum Slot {
    /// Copy present, recorded by this entry.
    Kept(usize),
    /// Written by this job (`None`: a file of a folder without manifest, adopted).
    Written { copy: PathBuf, job: Option<usize> },
}

impl Wanted<'_> {
    pub fn prepare(&self) -> Result<(PreparedMedia, GameLocks), RuntimeError> {
        // Direct sources are referenced in place: neither planned, nor recorded in the manifest.
        let copied: Vec<PathBuf> = self
            .sources
            .iter()
            .filter(|s| !self.rules.is_direct(s))
            .cloned()
            .collect();
        let mut plan = Plan::new(
            &copied,
            self.exts,
            self.limits,
            MAX_MEDIA_IMAGES,
            self.rules.max_copy_bytes,
            self.rules.added.as_ref(),
            self.means,
        )?;
        self.check_name(&plan)?;
        let direct = self.sources.len() - copied.len();
        check_chosen(self.shape.one, plan.items.len() + direct)?;
        let ready = self.prepare_plan(&mut plan)?;
        Ok((ready.media, ready.locks))
    }

    /// [`MediaRules::one_name`].
    fn check_name(&self, plan: &Plan<'_>) -> Result<(), RuntimeError> {
        let (Some(index), Some(name)) = (self.shape.one, &self.rules.one_name) else {
            return Ok(());
        };
        let names: Vec<String> = plan
            .items
            .iter()
            .map(|item| match &item.entry {
                Some(entry) => entry.name.clone(),
                None => copy_name(&plan.sources[item.src].path),
            })
            .collect();
        if names.get(index) == Some(name) {
            Ok(())
        } else {
            Err(RuntimeError::DiskChanged { names })
        }
    }

    /// `plan`: of the sources that are copied, at least one.
    pub fn prepare_plan(&self, plan: &mut Plan<'_>) -> Result<Prepared, RuntimeError> {
        fs::create_dir_all(self.saves_core_dir).map_err(|e| io_error(self.saves_core_dir, e))?;
        if plan.has_unopened() {
            for n in 1..=MAX_WORK_DIRS {
                let dir = work_dir_candidate(self.saves_core_dir, self.game, n);
                if let DirState::Manifest(manifest) = workcopy::inspect(&dir, is_disk_file_name)? {
                    plan.check_unopened(&manifest.entries)?;
                }
            }
        }
        let deadline = Instant::now() + self.means.copies_wait;
        let mut games = vec![self.game.to_owned()];
        let mut notice = None;
        let mut made = false;
        loop {
            let locked = match self.lock(&games, Mode::Exclusive) {
                Attempt::Held(locks) => {
                    match self.update(plan, &games)? {
                        Step::Done(update) => {
                            made |= update.made;
                            notice = update.notice.or(notice);
                        }
                        Step::NeedsLock(game) => {
                            games.push(game);
                            continue;
                        }
                        Step::Incomplete => {}
                    }
                    locks.share()
                }
                // Another window plays, or prepares, this game.
                Attempt::Busy => self.lock(&games, Mode::Shared),
                impossible => impossible,
            };
            match locked {
                // Looked at again: another process may have come between the two locks.
                Attempt::Held(mut locks) => match self.ready(plan, &games)? {
                    Step::Done(media) => {
                        if let Some(dir) = &media.work_dir {
                            locks.play(dir);
                        }
                        return Ok(Prepared {
                            media: PreparedMedia { notice, ..media },
                            locks,
                            games,
                            made,
                        });
                    }
                    Step::NeedsLock(game) => {
                        games.push(game);
                        continue;
                    }
                    Step::Incomplete => {}
                },
                Attempt::Busy => {}
                Attempt::Impossible(e) => {
                    let (media, new) = self.prepare_without_lock(plan, &games, &e)?;
                    let notice = media.notice.clone().or(notice);
                    return Ok(Prepared {
                        media: PreparedMedia { notice, ..media },
                        locks: GameLocks::default(),
                        games,
                        made: made || new,
                    });
                }
            }
            if !self
                .means
                .pause(Some(deadline))
                .map_err(|e| extraction_error(&plan.sources[0].path, e))?
            {
                return Err(in_use(self.game));
            }
        }
    }

    fn lock(&self, games: &[String], mode: Mode) -> Attempt {
        GameLocks::try_acquire(self.saves_core_dir, games, mode)
    }

    /// Under the exclusive lock: makes the folder, or what it lacks.
    fn update(&self, plan: &mut Plan<'_>, games: &[String]) -> Result<Step<Update>, RuntimeError> {
        sweep(self.saves_core_dir, |name| {
            work_lock::is_new_dir_of(name, self.game)
        });
        let mut choice = choose(self.saves_core_dir, self.game, plan)?;
        if let Choice::Existing(folder) = &choice
            && folder.missing_lock(games).is_none()
            && recover(&folder.dir)?
        {
            choice = choose(self.saves_core_dir, self.game, plan)?;
        }
        match choice {
            Choice::Existing(folder) => {
                if let Some(game) = folder.missing_lock(games) {
                    return Ok(Step::NeedsLock(game));
                }
                self.complete(plan, &folder)?;
                Ok(Step::Done(Update {
                    made: false,
                    notice: None,
                }))
            }
            Choice::New { changed } => {
                let notice = self.create(plan, changed)?;
                Ok(Step::Done(Update { made: true, notice }))
            }
        }
    }

    /// The media, if the folder holds everything: writes nothing.
    fn ready(
        &self,
        plan: &mut Plan<'_>,
        games: &[String],
    ) -> Result<Step<PreparedMedia>, RuntimeError> {
        let Choice::Existing(folder) = choose(self.saves_core_dir, self.game, plan)? else {
            return Ok(Step::Incomplete);
        };
        if let Some(game) = folder.missing_lock(games) {
            return Ok(Step::NeedsLock(game));
        }
        let Some(manifest) = &folder.manifest else {
            return Ok(Step::Incomplete);
        };
        let mut stage = self.stage(&folder.dir);
        let mut copies = Vec::with_capacity(plan.items.len());
        for assigned in &folder.assignment {
            let Some(j) = *assigned else {
                return Ok(Step::Incomplete);
            };
            copies.push(folder.dir.join(&manifest.entries[j].copy));
        }
        let ranges = self.in_order(plan, &mut stage, |stage, i| stage.push(copies[i].clone()))?;
        let Some(content) = stage.content_in_place(self.game, self.shape, &ranges)? else {
            return Ok(Step::Incomplete);
        };
        Ok(Step::Done(PreparedMedia {
            work_dir: Some(folder.dir),
            ..stage.into_media(content)
        }))
    }

    fn stage(&self, dir: &Path) -> Stage<'_> {
        let mut stage = Stage::new(
            MediaPolicy::WorkingCopy,
            self.rules,
            self.exts,
            self.limits,
            self.means,
        );
        stage.work_dir = dir.to_path_buf();
        // Files of other sources stay out of reach: only a folder without manifest gives its copies by name.
        stage.fresh = true;
        stage.used.insert(MANIFEST_NAME.to_lowercase());
        stage
            .used
            .insert(format!("{}.m3u", self.game).to_lowercase());
        stage
    }

    /// Gives the images to `stage` in the order of the set; `copied` gives that of a plan item. Returns the images of
    /// each source.
    fn in_order<'s>(
        &self,
        plan: &Plan<'_>,
        stage: &mut Stage<'s>,
        mut copied: impl FnMut(&mut Stage<'s>, usize) -> Result<(), RuntimeError>,
    ) -> Result<Vec<Range<usize>>, RuntimeError> {
        let mut ranges = Vec::with_capacity(self.sources.len());
        let mut src = 0;
        for source in self.sources {
            let start = stage.images.len();
            if self.rules.is_direct(source) {
                stage.push_in_place(source)?;
            } else {
                for i in (0..plan.items.len()).filter(|&i| plan.items[i].src == src) {
                    copied(stage, i)?;
                }
                src += 1;
            }
            ranges.push(start..stage.images.len());
        }
        Ok(ranges)
    }

    /// Writes the copies `folder` lacks (all of them without one), then the playlist. The manifest is left to the
    /// caller: it gets the entries to record.
    fn fill(
        &self,
        plan: &mut Plan<'_>,
        stage: &mut Stage<'_>,
        folder: Option<&Folder>,
    ) -> Result<(PathBuf, Vec<ManifestEntry>), RuntimeError> {
        let (entries, present) = match folder {
            Some(Folder {
                manifest: Some(manifest),
                present,
                ..
            }) => (manifest.entries.as_slice(), present.as_slice()),
            _ => (&[][..], &[][..]),
        };
        for (entry, _) in entries.iter().zip(present).filter(|(_, p)| **p) {
            stage.used.insert(entry.copy.to_lowercase());
        }
        let mut consumed = vec![false; entries.len()];
        // The recorded names of the missing copies are given back before any new name.
        let mut again = vec![None; plan.items.len()];
        for (i, again) in again.iter_mut().enumerate() {
            match folder.and_then(|f| f.assignment.get(i).copied().flatten()) {
                Some(j) => consumed[j] = true,
                None => {
                    let lost = |j: usize| !present[j] && !consumed[j];
                    if let Some(j) = plan.missing_copy(i, entries, lost)? {
                        consumed[j] = true;
                        let copy = &entries[j].copy;
                        // Something else than a file may have taken its place.
                        if !exists(&stage.work_dir.join(copy))?
                            && stage.used.insert(copy.to_lowercase())
                        {
                            *again = Some(stage.work_dir.join(copy));
                        }
                    }
                }
            }
        }
        let mut slots = Vec::with_capacity(plan.items.len());
        let ranges = self.in_order(plan, stage, |stage, i| {
            if let Some(j) = folder.and_then(|f| f.assignment.get(i).copied().flatten()) {
                slots.push(Slot::Kept(j));
                return stage.push(stage.work_dir.join(&entries[j].copy));
            }
            let src = plan.items[i].src;
            let source = &plan.sources[src];
            let entry = plan.items[i].entry.as_ref();
            let (copy, job) = match again[i].take() {
                Some(copy) => {
                    let size = match entry {
                        Some(entry) => entry.declared,
                        None => file_size(&source.path)?,
                    };
                    let job = stage.queue(src, &source.path, entry, size, copy.clone())?;
                    stage.push(copy.clone())?;
                    (copy, Some(job))
                }
                None => stage.allocate(src, &source.path, entry)?,
            };
            slots.push(Slot::Written { copy, job });
            Ok(())
        })?;
        // Not for the temporary folder of an unprotected session.
        let kept = stage.work_dir.parent() == Some(self.saves_core_dir);
        if self.check_space {
            let place = if kept {
                self.saves_core_dir
            } else {
                &stage.work_dir
            };
            free_space::check(place, stage.reserved)?;
        }
        if kept {
            stage.make_room(&plan.archives)?;
        }
        let extracted = stage.run(&mut plan.archives)?;
        let content = stage.content(self.game, self.shape, &ranges)?;
        let mut recorded = Vec::with_capacity(slots.len());
        // `slots` follows the plan: sources in order, their items in order.
        for (i, slot) in slots.into_iter().enumerate() {
            let source = &mut plan.sources[plan.items[i].src];
            recorded.push(match slot {
                Slot::Kept(j) => {
                    let mut entry = entries[j].clone();
                    entry.origin = Origin::Set;
                    entry.refresh(source);
                    entry
                }
                Slot::Written { copy, job } => {
                    let name = plan.items[i].entry.as_ref().map(|e| e.name.clone());
                    let mut entry =
                        ManifestEntry::new(Origin::Set, copy_name(&copy), name, source)?;
                    entry.seven_zip = job.and_then(|job| extracted[job]);
                    entry
                }
            });
        }
        // Disks added from the menu stay available to later sessions (the newest within the manifest's bound, which
        // the core's 32-image list keeps out of reach); so do the other copies of a set only one file of which is played.
        let kept: Vec<&ManifestEntry> = entries
            .iter()
            .enumerate()
            .filter(|&(j, e)| {
                !consumed[j] && present[j] && (plan.one_of_set || e.origin == Origin::Added)
            })
            .map(|(_, e)| e)
            .collect();
        let room = workcopy::MAX_MANIFEST_ENTRIES.saturating_sub(recorded.len());
        let skip = kept.len().saturating_sub(room);
        recorded.extend(kept.into_iter().skip(skip).cloned());
        Ok((content, recorded))
    }

    /// Copies present are never touched. After an error, only what this call wrote is removed.
    fn complete(&self, plan: &mut Plan<'_>, folder: &Folder) -> Result<(), RuntimeError> {
        let mut stage = self.stage(&folder.dir);
        stage.fresh = folder.manifest.is_some();
        let done = self
            .fill(plan, &mut stage, Some(folder))
            .and_then(|(_, entries)| {
                // A v1 folder is never promoted: what it holds was not recorded as coming from a `.7z`.
                let seven_zip = folder
                    .seven_zip()
                    .filter(|_| Manifest::only_seven_zip(&entries))
                    .map(|f| SevenZipFolder {
                        game: f.game.clone(),
                        last_used: workcopy::now_seconds(),
                    });
                let manifest = Manifest { entries, seven_zip };
                let only_use = folder
                    .manifest
                    .as_ref()
                    .is_some_and(|old| old.is_but_for_its_use(&manifest));
                match workcopy::write(&folder.dir, &manifest) {
                    Err(e) if only_use => {
                        tracing::warn!("use of working copies not noted: {}", e.without_path());
                        Ok(())
                    }
                    written => written,
                }
            });
        if done.is_err() {
            remove_made(&stage.made);
        }
        done
    }

    fn create(
        &self,
        plan: &mut Plan<'_>,
        changed: Option<PathBuf>,
    ) -> Result<Option<WorkDirNotice>, RuntimeError> {
        let (dir, n) = make(self.saves_core_dir, self.game, MAX_WORK_DIRS, |hidden| {
            let mut stage = self.stage(hidden);
            let (_, entries) = self.fill(plan, &mut stage, None)?;
            let seven_zip = Manifest::only_seven_zip(&entries).then(|| SevenZipFolder {
                game: self.game.to_owned(),
                last_used: workcopy::now_seconds(),
            });
            Ok(Manifest { entries, seven_zip })
        })?
        .ok_or_else(|| too_many_folders(self.game))?;
        // Only a folder pushed aside by another one is news; the first folder of a game (or one reset) is not.
        let notice = (n > 1).then_some(match changed {
            Some(previous) => WorkDirNotice::SourceChanged { previous },
            None => WorkDirNotice::SameName,
        });
        if let Some(notice) = &notice {
            let changed = matches!(notice, WorkDirNotice::SourceChanged { .. });
            tracing::warn!(changed, "new working copies in {}", copy_name(&dir));
        }
        Ok(notice)
    }

    /// The lock file cannot be used (rights, file system without locks). A folder that may be deleted when room is
    /// needed is never used then; the others are, as before the locks existed.
    fn prepare_without_lock(
        &self,
        plan: &mut Plan<'_>,
        games: &[String],
        why: &io::Error,
    ) -> Result<(PreparedMedia, bool), RuntimeError> {
        let choice = choose(self.saves_core_dir, self.game, plan)?;
        let refusal = match &choice {
            Choice::Existing(folder) => folder
                .seven_zip()
                .map(|_| RuntimeError::UnprotectedSavedCopy),
            Choice::New { .. } => plan
                .only_seven_zip()
                .then_some(RuntimeError::UnprotectedCopy),
        };
        if let Some(refusal) = refusal {
            tracing::warn!("working copies not protected: {}", why.kind());
            return match self.means.unprotected {
                UnprotectedCopy::Refuse => Err(refusal),
                UnprotectedCopy::UseTemporary => self.temporary(plan).map(|media| (media, true)),
            };
        }
        tracing::warn!("working copies used without a lock: {}", why.kind());
        let choice = match choice {
            Choice::Existing(folder) if recover(&folder.dir)? => {
                choose(self.saves_core_dir, self.game, plan)?
            }
            choice => choice,
        };
        let (made, notice) = match choice {
            Choice::Existing(folder) => {
                self.complete(plan, &folder)?;
                (false, None)
            }
            Choice::New { changed } => (true, self.create(plan, changed)?),
        };
        match self.ready(plan, games)? {
            Step::Done(media) => Ok((PreparedMedia { notice, ..media }, made)),
            Step::NeedsLock(_) | Step::Incomplete => Err(in_use(self.game)),
        }
    }

    /// Copies in a private folder, lost at the end of the session: never the files of the user themselves.
    pub fn temporary(&self, plan: &mut Plan<'_>) -> Result<PreparedMedia, RuntimeError> {
        let parent = self.means.temp_root;
        let temp = ContentDir::new_in(parent).map_err(|e| io_error(parent, e))?;
        let mut stage = self.stage(temp.path());
        let (content, _) = self.fill(plan, &mut stage, None)?;
        Ok(PreparedMedia {
            temp_dir: Some(Arc::new(temp)),
            unprotected: true,
            ..stage.into_media(content)
        })
    }
}

/// The folder of the set: the first one whose manifest records copies of its sources.
fn choose(saves_core_dir: &Path, game: &str, plan: &mut Plan<'_>) -> Result<Choice, RuntimeError> {
    let mut changed = None;
    // Folders whose manifest does not obviously belong to this set: checked (possibly hashing sources) only
    // after the quick matches, so a game kept in `(n).disks` does not cost a full CRC at each launch.
    let mut deferred: Vec<(PathBuf, Manifest, Vec<bool>)> = Vec::new();
    let mut try_folder =
        |dir: PathBuf, manifest: Manifest, present: Vec<bool>, plan: &mut Plan<'_>| {
            Ok::<_, RuntimeError>(match workcopy::assign(&manifest.entries, &present, plan)? {
                Some(assignment) => Some(Folder {
                    dir,
                    manifest: Some(manifest),
                    present,
                    assignment,
                }),
                None => {
                    if changed.is_none() && plan.shares_path(&manifest.entries, &present) {
                        changed = Some(dir);
                    }
                    None
                }
            })
        };
    let mut legacy = None;
    for n in 1..=MAX_WORK_DIRS {
        let dir = work_dir_candidate(saves_core_dir, game, n);
        match workcopy::inspect(&dir, is_disk_file_name)? {
            DirState::Absent | DirState::NotDir | DirState::Unreadable => {}
            DirState::Legacy => {
                legacy = Some(dir);
                break;
            }
            DirState::Manifest(manifest) => {
                let mut present = workcopy::present(&dir, &manifest.entries)?;
                // A copy named like a file we generate in the folder is ignored, never handed to the core; so is one
                // that names other disks, which earlier versions took out of an archive with them.
                let playlist = format!("{game}.m3u").to_lowercase();
                for (p, e) in present.iter_mut().zip(&manifest.entries) {
                    *p &= e.copy.to_lowercase() != playlist && !is_path_list(&e.copy);
                }
                if plan.quick_match(&manifest.entries, &present) {
                    if let Some(folder) = try_folder(dir, manifest, present, plan)? {
                        return Ok(Choice::Existing(folder));
                    }
                } else {
                    deferred.push((dir, manifest, present));
                }
            }
        }
    }
    // A folder that lost all its copies fits any set: only when no other one holds something of this one.
    let mut emptied = None;
    for (dir, manifest, present) in deferred {
        if let Some(folder) = try_folder(dir, manifest, present, plan)? {
            if folder.assignment.iter().any(Option::is_some) {
                return Ok(Choice::Existing(folder));
            }
            emptied.get_or_insert(folder);
        }
    }
    Ok(match (emptied, legacy) {
        (Some(folder), _) => Choice::Existing(folder),
        (None, Some(dir)) => Choice::Existing(Folder {
            dir,
            manifest: None,
            present: Vec::new(),
            assignment: Vec::new(),
        }),
        (None, None) => Choice::New { changed },
    })
}

/// Makes a folder out of what `fill` writes in it and the manifest it returns, under the first free name up to
/// `max_n`; `None`: no free name. After an error, nothing is left.
fn make(
    saves_core_dir: &Path,
    game: &str,
    max_n: u32,
    fill: impl FnOnce(&Path) -> Result<Manifest, RuntimeError>,
) -> Result<Option<(PathBuf, u32)>, RuntimeError> {
    let hidden = new_hidden_dir(saves_core_dir, game)?;
    crash::step();
    let made = fill(&hidden)
        .and_then(|manifest| {
            workcopy::write(&hidden, &manifest)?;
            match workcopy::inspect(&hidden, is_disk_file_name)? {
                DirState::Manifest(read)
                    if workcopy::encode(&read) == workcopy::encode(&manifest) =>
                {
                    Ok(())
                }
                // Never a visible folder that the next launch could not read.
                _ => Err(io_error(
                    &hidden.join(MANIFEST_NAME),
                    io::ErrorKind::InvalidData.into(),
                )),
            }
        })
        .and_then(|()| {
            sync_dir(&hidden);
            place(&hidden, saves_core_dir, game, max_n)
        });
    if !matches!(made, Ok(Some(_)))
        && let Err(e) = remove_plain_dir(&hidden)
    {
        tracing::warn!("unfinished working copies not removed: {}", e.kind());
    }
    made
}

fn new_hidden_dir(saves_core_dir: &Path, game: &str) -> Result<PathBuf, RuntimeError> {
    let mut n = 0;
    loop {
        let dir = saves_core_dir.join(work_lock::new_dir_name(game, n));
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            // A leftover that could not be removed.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < MAX_WORK_DIRS => n += 1,
            Err(e) => return Err(io_error(&dir, e)),
        }
    }
}

fn place(
    hidden: &Path,
    saves_core_dir: &Path,
    game: &str,
    max_n: u32,
) -> Result<Option<(PathBuf, u32)>, RuntimeError> {
    let mut refusals = 0;
    let mut n = 1;
    while n <= max_n {
        let dir = work_dir_candidate(saves_core_dir, game, n);
        // Checked first: Unix would replace an empty folder.
        if exists(&dir)? {
            n += 1;
            continue;
        }
        match crash::rename(hidden, &dir) {
            Ok(()) => {
                crash::step();
                sync_dir(saves_core_dir);
                return Ok(Some((dir, n)));
            }
            // Taken meanwhile by a game of another lock.
            Err(_) if exists(&dir)? => {}
            Err(e) => {
                refusals += 1;
                if refusals >= RENAME_TRIES {
                    return Err(io_error(&dir, e));
                }
                crash::pause(RENAME_PAUSE);
            }
        }
    }
    Ok(None)
}

fn remove_made(made: &[PathBuf]) {
    for path in made {
        if let Err(e) = fs::remove_file(path)
            && e.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!("cannot remove {}: {e}", copy_name(path));
        }
    }
}

/// Removes the hidden folders of `saves_core_dir` whose name satisfies `ours`; best effort.
pub(crate) fn sweep(saves_core_dir: &Path, ours: impl Fn(&str) -> bool) {
    let Ok(list) = fs::read_dir(saves_core_dir) else {
        return;
    };
    for item in list.flatten() {
        if item.file_name().to_str().is_some_and(&ours)
            && item.file_type().is_ok_and(|t| t.is_dir())
            && let Err(e) = remove_plain_dir(&item.path())
        {
            tracing::warn!("{} kept: {e}", copy_name(&item.path()));
        }
    }
}

/// Removes a hidden folder of ours, unless it holds something we never put there (a link, a folder).
fn remove_plain_dir(dir: &Path) -> io::Result<()> {
    let mut files = Vec::new();
    for item in fs::read_dir(dir)? {
        let path = item?.path();
        if !fs::symlink_metadata(&path)?.is_file() {
            return Err(io::Error::other("unexpected content"));
        }
        files.push(path);
    }
    for path in files {
        crash::step();
        ignore_absent(fs::remove_file(&path))?;
    }
    crash::step();
    ignore_absent(fs::remove_dir(dir))
}

fn ignore_absent(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn in_use(game: &str) -> RuntimeError {
    RuntimeError::WorkingCopiesInUse {
        game: game.to_owned(),
    }
}

fn too_many_folders(game: &str) -> RuntimeError {
    RuntimeError::InvalidMediaSet(format!(
        "{MAX_WORK_DIRS} working-copy folders already exist for `{game}`"
    ))
}

/// A disk added from the menu.
pub(super) struct Added<'a> {
    pub image: &'a Path,
    pub rules: &'a MediaRules,
    pub exts: &'a [String],
    pub limits: Limits,
    /// Images already handed to the core this session.
    pub known: &'a [PathBuf],
    pub means: &'a Means<'a>,
    /// As [`Wanted::check_space`].
    pub check_space: bool,
}

impl Added<'_> {
    fn plan(&self) -> Result<Plan<'_>, RuntimeError> {
        Plan::new(
            &[self.image.to_path_buf()],
            self.exts,
            self.limits,
            1,
            self.rules.max_copy_bytes,
            self.rules.added.as_ref(),
            self.means,
        )
    }

    /// Writes the copy in `dir` under a free name, none of `reserved`; the entry to record.
    fn write(
        &self,
        dir: &Path,
        plan: &mut Plan<'_>,
        reserved: &[String],
    ) -> Result<(PathBuf, ManifestEntry), RuntimeError> {
        let mut stage = Stage::new(
            MediaPolicy::WorkingCopy,
            self.rules,
            self.exts,
            self.limits,
            self.means,
        );
        stage.work_dir = dir.to_path_buf();
        stage.fresh = true;
        stage.used.insert(MANIFEST_NAME.to_lowercase());
        for name in self.known.iter().filter_map(|k| k.file_name()) {
            stage.used.insert(name.to_string_lossy().to_lowercase());
        }
        stage.used.extend(reserved.iter().map(|n| n.to_lowercase()));
        let entry = plan.items[0].entry.clone();
        let (copy, _) = stage.allocate(0, self.image, entry.as_ref())?;
        if self.check_space {
            free_space::check(dir.parent().unwrap_or(dir), stage.reserved)?;
        }
        stage.make_room(&plan.archives)?;
        stage.run(&mut plan.archives)?;
        let entry = ManifestEntry::new(
            Origin::Added,
            copy_name(&copy),
            entry.map(|e| e.name),
            &mut plan.sources[0],
        );
        match entry {
            Ok(entry) => Ok((copy, entry)),
            Err(e) => {
                remove_made(&stage.made);
                Err(e)
            }
        }
    }

    /// Working copy in `dir`, whose lock the session holds. The folder's manifest remembers which source each
    /// added copy comes from, so adding the same source again (in a later session) gives back the same copy and its
    /// progress; a copy already handed to the core this session (`known`) is never given twice. Anything else gets
    /// a new copy under a free name: an added disk never adopts a file it did not record. A folder without a
    /// readable manifest (earlier version, damaged) still gets the copy but nothing is recorded there.
    ///
    /// The folder is then never deleted to make room (first format of the manifest): the list of its added disks would
    /// be lost.
    pub fn copy_to(&self, dir: &Path) -> Result<PathBuf, RuntimeError> {
        let mut entries = match workcopy::inspect(dir, is_disk_file_name)? {
            DirState::Absent => return self.copy_to_new(dir),
            DirState::Manifest(manifest) => Some(manifest.entries),
            DirState::Legacy | DirState::Unreadable => None,
            DirState::NotDir => {
                return Err(RuntimeError::InvalidMediaSet(format!(
                    "{} is not a folder",
                    file_name(dir)
                )));
            }
        };
        if entries
            .as_ref()
            .is_some_and(|m| m.len() >= workcopy::MAX_MANIFEST_ENTRIES)
        {
            return Err(list_full());
        }
        let mut plan = self.plan()?;
        let record = |entries: Vec<ManifestEntry>| {
            workcopy::write(
                dir,
                &Manifest {
                    entries,
                    seven_zip: None,
                },
            )
        };
        let mut reserved = Vec::new();
        if let Some(entries) = &mut entries {
            plan.check_unopened(entries)?;
            let present = workcopy::present(dir, entries)?;
            // The next launch makes the lost copies of the set again, under their names. A lost added disk is only
            // forgotten when this one takes its name.
            reserved.extend(
                entries
                    .iter()
                    .zip(&present)
                    .filter(|(e, present)| !**present && e.origin == Origin::Set)
                    .map(|(e, _)| e.copy.clone()),
            );
            let given = |e: &ManifestEntry| self.known.iter().any(|k| *k == dir.join(&e.copy));
            if let Some(j) = workcopy::find_added(entries, &present, &mut plan, given)? {
                entries[j].refresh(&plan.sources[0]);
                let path = dir.join(&entries[j].copy);
                record(std::mem::take(entries))?;
                tracing::info!("working copy {} reused", copy_name(&path));
                return Ok(path);
            }
        }
        let (path, entry) = self.write(dir, &mut plan, &reserved)?;
        if let Some(mut entries) = entries {
            entries.retain(|e| !e.is_named(&entry.copy));
            entries.push(entry);
            if let Err(e) = record(entries) {
                remove_made(std::slice::from_ref(&path));
                return Err(e);
            }
        }
        Ok(path)
    }

    /// The folder does not exist: made around this copy.
    fn copy_to_new(&self, dir: &Path) -> Result<PathBuf, RuntimeError> {
        let not_ours = || RuntimeError::InvalidMediaSet("not a working-copy folder".into());
        let game = dir
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".disks"))
            .ok_or_else(not_ours)?;
        let saves_core_dir = dir.parent().ok_or_else(not_ours)?;
        let mut plan = self.plan()?;
        let mut name = None;
        make(saves_core_dir, game, 1, |hidden| {
            let (copy, entry) = self.write(hidden, &mut plan, &[])?;
            name = Some(copy_name(&copy));
            Ok(Manifest {
                entries: vec![entry],
                seven_zip: None,
            })
        })?;
        match name {
            Some(name) if exists(&dir.join(&name))? => Ok(dir.join(name)),
            _ => Err(in_use(game)),
        }
    }

    /// Same in a session without copies of its own (`File`, `NoGame`): `<game>.disks`, whose lock joins `locks`.
    pub fn copy_alone(
        &self,
        saves_core_dir: &Path,
        game: &str,
        locks: &mut GameLocks,
    ) -> Result<PathBuf, RuntimeError> {
        let dir = work_dir_for(saves_core_dir, game);
        if !locks.is_empty() && exists(&dir)? {
            return self.copy_to(&dir);
        }
        // Without folder, no copy of it is in use.
        drop(std::mem::take(locks));
        let deadline = Instant::now() + self.means.copies_wait;
        loop {
            let new = !exists(&dir)?;
            let mode = if new { Mode::Exclusive } else { Mode::Shared };
            let held = lock_folder(saves_core_dir, game, &dir, mode, self.means, deadline)?;
            if new != !exists(&dir)? {
                continue;
            }
            let copy = self.copy_to(&dir)?;
            if !new {
                *locks = held;
                locks.play(&dir);
                return Ok(copy);
            }
            drop(held);
            *locks = lock_folder(
                saves_core_dir,
                game,
                &dir,
                Mode::Shared,
                self.means,
                deadline,
            )?;
            locks.play(&dir);
            return if exists(&copy)? {
                Ok(copy)
            } else {
                Err(in_use(game))
            };
        }
    }
}

/// [`recover`] for a session that did not prepare `<game>.disks`, before its core knows any copy of it. Nothing while
/// another window plays on them.
pub(crate) fn recover_alone(
    saves_core_dir: &Path,
    game: &str,
    dir: &Path,
) -> Result<(), RuntimeError> {
    if !exists(dir)? {
        return Ok(());
    }
    let mut games = vec![game.to_owned()];
    games.extend(owner_of(dir)?.filter(|owner| owner != game));
    match GameLocks::try_acquire(saves_core_dir, &games, Mode::Exclusive) {
        Attempt::Busy => Ok(()),
        Attempt::Held(_) | Attempt::Impossible(_) => recover(dir).map(|_| ()),
    }
}

/// The lock of `<game>.disks` for a session that did not prepare it. Empty when no lock is possible and the folder can
/// do without.
pub(crate) fn lock_folder(
    saves_core_dir: &Path,
    game: &str,
    dir: &Path,
    mode: Mode,
    means: &Means<'_>,
    deadline: Instant,
) -> Result<GameLocks, RuntimeError> {
    let mut games = vec![game.to_owned()];
    loop {
        let attempt = GameLocks::try_acquire(saves_core_dir, &games, mode);
        let seven_zip = match workcopy::inspect(dir, is_disk_file_name)? {
            DirState::Manifest(manifest) => manifest.seven_zip,
            _ => None,
        };
        match attempt {
            Attempt::Held(locks) => match seven_zip {
                Some(folder) if !games.contains(&folder.game) => {
                    games.push(folder.game);
                    continue;
                }
                _ => return Ok(locks),
            },
            Attempt::Busy => {}
            Attempt::Impossible(_) if seven_zip.is_some() => {
                return Err(RuntimeError::UnprotectedSavedCopy);
            }
            Attempt::Impossible(e) => {
                tracing::warn!("working copies used without a lock: {}", e.kind());
                return Ok(GameLocks::default());
            }
        }
        if !means
            .pause(Some(deadline))
            .map_err(|e| extraction_error(dir, e))?
        {
            return Err(in_use(game));
        }
    }
}

/// « Réinitialiser les disquettes… »: the savestates made with these copies are refused from then on
/// ([`RuntimeError::StateOfOtherWorkDir`]), although the new ones may take the same path.
///
/// Deletes one working-copy folder, normally [`PreparedMedia::work_dir`] of the game (the core must not be
/// running it, nor a [`crate::PreparedLaunch`] of it be alive). Refused unless `work_dir` is a `*.disks` entry directly
/// inside `saves_core_dir`. Returns `false` when there was nothing to delete.
///
/// [`RuntimeError::LastCopy`] when a copy may be the only one left ([`work_folder_sources`]) and is not in `told`, the
/// names the player gave up; nothing is touched then.
///
/// [`RuntimeError::WorkingCopiesInUse`] when another window still uses the copies after 2 s; nothing is touched then,
/// nor when the folder cannot be renamed (a file of it open in another program, on Windows).
pub fn reset_work_dir(
    saves_core_dir: &Path,
    work_dir: &Path,
    told: &[String],
) -> Result<bool, RuntimeError> {
    check_work_dir(saves_core_dir, work_dir)?;
    reset(saves_core_dir, work_dir, told, NoLock::GoOn)
}

/// A `*.disks` entry directly inside `saves_core_dir`: nothing else is ever deleted.
pub(crate) fn check_work_dir(saves_core_dir: &Path, work_dir: &Path) -> Result<(), RuntimeError> {
    let named_disks = work_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.len() > ".disks".len() && n.ends_with(".disks"));
    if work_dir.parent() != Some(saves_core_dir) || !named_disks {
        return Err(RuntimeError::RemovalRefused {
            path: work_dir.to_path_buf(),
            reason: "not a working-copy folder of the core's save folder".to_owned(),
        });
    }
    Ok(())
}

/// [`reset_work_dir`] from the library, where no session of the game has just been closed: refused with
/// [`RuntimeError::GameMayBeOpen`] when locks do not work there, instead of trusting that nobody plays.
pub fn delete_work_folder(
    saves_core_dir: &Path,
    work_dir: &Path,
    told: &[String],
) -> Result<bool, RuntimeError> {
    check_work_dir(saves_core_dir, work_dir)?;
    reset(saves_core_dir, work_dir, told, NoLock::Refuse)
}

/// Where the copies of a folder come from. `None`: cannot be told (manifest unreadable or missing, or a copy that
/// [`FolderSources::unknown`] cannot name); empty: no folder there. A copy that is gone has nothing left to lose: left
/// out. Reads only.
pub fn work_folder_sources(work_dir: &Path) -> Option<FolderSources> {
    match workcopy::inspect(work_dir, is_disk_file_name) {
        Ok(DirState::Manifest(manifest)) => {
            if added::has_unnamed_copy(work_dir, &manifest.entries).unwrap_or(true) {
                return None;
            }
            let mut found = FolderSources::default();
            for entry in manifest.entries {
                let copy = work_dir.join(&entry.copy);
                if !workcopy::is_regular_file(&copy).unwrap_or(true) {
                    continue;
                }
                match (entry.source_path(), entry.origin) {
                    (Some(source), Origin::Set) => found.game.push(source),
                    (Some(source), Origin::Added) => found.added.push(source),
                    (None, _) => found.unknown.push(entry.copy),
                }
            }
            let unused = added::scan(work_dir.parent()?, work_dir, false).ok()?;
            let copies = unused.into_iter().filter(|o| o.kind == OrphanKind::Copy);
            found.unknown.extend(copies.map(|o| o.name));
            Some(found)
        }
        Ok(DirState::Absent) => Some(FolderSources::default()),
        Ok(DirState::NotDir | DirState::Legacy | DirState::Unreadable) | Err(_) => None,
    }
}

/// What a deletion does where no lock is possible.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NoLock {
    /// The first format only, as before the locks.
    GoOn,
    Refuse,
}

fn reset(
    saves_core_dir: &Path,
    dir: &Path,
    told: &[String],
    no_lock: NoLock,
) -> Result<bool, RuntimeError> {
    let gate = Mutex::new(());
    let means = Means::direct(saves_core_dir, &gate);
    let deadline = Instant::now() + crash::patience(means.copies_wait);
    let folder = copy_name(dir);
    let stem = folder.strip_suffix(".disks").unwrap_or(&folder);
    loop {
        if !exists(dir)? {
            sweep(saves_core_dir, work_lock::is_evicted_dir);
            return Ok(false);
        }
        let owner = owner_of(dir)?;
        let games = owner
            .clone()
            .map_or_else(|| possible_games(stem), |g| vec![g]);
        match GameLocks::try_acquire(saves_core_dir, &games, Mode::Exclusive) {
            Attempt::Held(_locks) => {
                // The folder of the lock, not another one made meanwhile.
                if owner_of(dir)? == owner {
                    check_told(dir, told)?;
                    return start_over(saves_core_dir, dir, &folder);
                }
            }
            Attempt::Busy => {}
            Attempt::Impossible(e) if no_lock == NoLock::Refuse => {
                tracing::warn!("working copies not deleted without a lock: {}", e.kind());
                return Err(RuntimeError::GameMayBeOpen);
            }
            Attempt::Impossible(e) => {
                let Some(game) = owner else {
                    check_told(dir, told)?;
                    tracing::warn!("working copies deleted without a lock: {}", e.kind());
                    return start_over(saves_core_dir, dir, &folder);
                };
                return Err(io_error(&work_lock::lock_path(saves_core_dir, &game), e));
            }
        }
        if !means
            .pause(Some(deadline))
            .map_err(|e| extraction_error(dir, e))?
        {
            return Err(in_use(stem));
        }
    }
}

/// Every copy of the folder can be made again, or the player gave it up. Under the lock: another window may have changed
/// the folder since he was asked.
fn check_told(dir: &Path, told: &[String]) -> Result<(), RuntimeError> {
    let may_go = work_folder_sources(dir).is_some_and(|found| {
        let there = |path: &PathBuf| path.metadata().is_ok();
        found.game.iter().chain(&found.added).all(there)
            && found.unknown.iter().all(|name| told.contains(name))
    });
    if may_go {
        Ok(())
    } else {
        Err(RuntimeError::LastCopy)
    }
}

/// The mark goes first: a folder deleted without it would be made again at the same path, and the states of before
/// would pass for those of the new copies. Killed in between, the copies are kept but these states are refused.
fn start_over(saves_core_dir: &Path, dir: &Path, folder: &str) -> Result<bool, RuntimeError> {
    // With its copy, not after it: the core would find the old save again in the next copy made at this path.
    take_back(dir)?;
    let changes = changes_of(dir, |_| true)?;
    let mark = ResetMark::renew(saves_core_dir, folder)?;
    crash::step();
    let removed = remove_folder(saves_core_dir, dir, folder);
    match removed {
        Ok(_) => remove_changes(&changes),
        Err(_) => mark.put_back(),
    }
    removed
}

fn owner_of(dir: &Path) -> Result<Option<String>, RuntimeError> {
    Ok(match workcopy::inspect(dir, is_disk_file_name)? {
        DirState::Manifest(manifest) => manifest.seven_zip.map(|f| f.game),
        _ => None,
    })
}

/// `Foo (2).disks` is the folder of « Foo (2) », or the second one of « Foo ».
pub(crate) fn possible_games(stem: &str) -> Vec<String> {
    let mut games = vec![stem.to_owned()];
    if let Some((base, n)) = stem.strip_suffix(')').and_then(|s| s.rsplit_once(" ("))
        && !base.is_empty()
        && n.parse::<u32>().is_ok()
    {
        games.push(base.to_owned());
    }
    games
}

/// Under the exclusive lock of the folder. An error means that it is untouched.
pub(crate) fn remove_folder(
    saves_core_dir: &Path,
    dir: &Path,
    name: &str,
) -> Result<bool, RuntimeError> {
    let meta = match fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_error(dir, e)),
    };
    if !meta.is_dir() {
        // A link in place of the folder: remove the link, never what it points to.
        remove_link(dir).map_err(|e| io_error(dir, e))?;
        return Ok(true);
    }
    let mut n = 0;
    let hidden = loop {
        let hidden = saves_core_dir.join(work_lock::evicted_dir_name(name, n));
        if !exists(&hidden)? {
            break hidden;
        }
        n += 1;
    };
    crash::rename(dir, &hidden).map_err(|e| io_error(dir, e))?;
    crash::step();
    sync_dir(saves_core_dir);
    // The progress is gone for the player from here on: what cannot be removed waits for the next reset.
    if let Err(e) = empty(&hidden) {
        tracing::warn!("{} not completely removed: {e}", copy_name(&hidden));
    }
    sweep(saves_core_dir, work_lock::is_evicted_dir);
    tracing::info!("working copies removed: {name}");
    Ok(true)
}

/// First level only: links are removed themselves; a folder stays, and its parent with it.
fn empty(dir: &Path) -> io::Result<()> {
    for item in fs::read_dir(dir)? {
        let path = item?.path();
        if !fs::symlink_metadata(&path)?.is_dir() {
            crash::step();
            ignore_absent(remove_link(&path))?;
        }
    }
    crash::step();
    ignore_absent(fs::remove_dir(dir))
}

#[cfg(test)]
mod tests;
