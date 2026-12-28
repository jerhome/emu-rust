//! applewin never writes on the floppy it is given, but on its own copy in the save folder, made once and used again as
//! long as the path stays the same: `<stem>-<hash of the whole path>.<extension>` (`uniqueCopyName`, source 27fb3fb).
//! Left there, that save would outlive the working copy it belongs to. It takes the place of that copy as soon as no
//! core uses it. The hash covers the path of the working copy: such a file cannot be the one of another game.
//!
//! bluemsx keeps only what changed, in `<save folder>/<name of the copy>.sav` (`buildOverlayPath`, source 75de53a), with
//! one save folder for each game (`save_scope` of `cores.toml`). Only the core can read that file: it is deleted with the
//! copy, and no new copy takes a name that has one.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use super::copies::{folders_of, possible_games};
use super::core_path::{for_core, with_slashes};
use super::{exists, is_disk_file_name};
use crate::content::io_error;
use crate::error::{RuntimeError, file_name};
use crate::identity::game_of_folder;
use crate::saves::sync_dir;
use crate::work_lock::game_of_new_dir;
use crate::workcopy::{self, DirState, ManifestEntry, Source, is_regular_file};

/// The name given by the core to its copy of `path`. It takes a Windows path without `/`, as it was given before
/// 8.6.0, as a whole: the copy is then beside the file.
pub(super) fn name_of_copy(path: &str) -> String {
    let hash = path.bytes().fold(1_469_598_103_934_665_603_u64, |hash, b| {
        (hash ^ u64::from(b)).wrapping_mul(1_099_511_628_211)
    });
    let name = path.rsplit('/').next().unwrap_or(path);
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    format!("{stem}-{:08x}{ext}", hash >> 32)
}

/// Same for the file `name` of `dir` (`native` as a whole), however its path was given: as it is, or by
/// [`super::for_core`]. The core makes the path of a disk of a playlist itself, from that of the folder.
fn names_of_copies(native: &str, dir: &str, name: &str, windows: bool) -> Vec<String> {
    let mut names = vec![name_of_copy(native)];
    if windows {
        let listed = with_slashes(dir).map(|dir| format!("{}/{name}", dir.trim_end_matches('/')));
        for given in with_slashes(native).into_iter().chain(listed) {
            names.push(name_of_copy(&given));
        }
        names.sort();
        names.dedup();
    }
    names
}

/// A folder of working copies.
struct Folder {
    saves_core_dir: PathBuf,
    /// The game is one of them.
    games: Vec<String>,
    entries: Vec<ManifestEntry>,
    /// Of its files, and of the lost copies.
    names: Vec<String>,
}

fn look(dir: &Path) -> Result<Option<Folder>, RuntimeError> {
    let Some(saves_core_dir) = dir.parent() else {
        return Ok(None);
    };
    if !is_folder(dir)? {
        return Ok(None);
    }
    let folder = file_name(dir);
    let mut games = possible_games(folder.strip_suffix(".disks").unwrap_or(&folder));
    let mut entries = Vec::new();
    if let DirState::Manifest(manifest) = workcopy::inspect(dir, is_disk_file_name)? {
        if let Some(seven_zip) = manifest.seven_zip {
            games = vec![seven_zip.game];
        }
        entries = manifest.entries;
    }
    let mut names: Vec<String> = entries.iter().map(|e| e.copy.clone()).collect();
    for item in fs::read_dir(dir).map_err(|e| io_error(dir, e))? {
        let name = item.map_err(|e| io_error(dir, e))?.file_name();
        names.extend(name.into_string().ok());
    }
    names.sort();
    names.dedup();
    Ok(Some(Folder {
        saves_core_dir: saves_core_dir.to_path_buf(),
        games,
        entries,
        names,
    }))
}

/// (copy of the core, working copy) for the files of `dir`, a folder of working copies.
fn found(dir: &Path) -> Result<Vec<(PathBuf, PathBuf)>, RuntimeError> {
    let Some(Folder {
        saves_core_dir,
        games,
        names,
        ..
    }) = look(dir)?
    else {
        return Ok(Vec::new());
    };
    // The save folder of the core is the one of the game when two games have the same name. On Windows, the copy
    // may be beside the file ([`name_of_copy`]).
    let mut places = vec![saves_core_dir.clone(), dir.to_path_buf()];
    places.extend(games.iter().map(|game| saves_core_dir.join(game)));
    let mut spellings = vec![dir.to_path_buf()];
    for other in [std::path::absolute(dir), fs::canonicalize(dir)] {
        spellings.extend(other.ok().filter(|p| *p != dir));
    }
    let mut found = Vec::new();
    for name in names {
        let work = dir.join(&name);
        for spelling in &spellings {
            let path = spelling.join(&name);
            let (Some(path), Some(folder)) = (path.to_str(), spelling.to_str()) else {
                continue;
            };
            for copy in names_of_copies(path, folder, &name, cfg!(windows)) {
                for own in places.iter().map(|place| place.join(&copy)) {
                    let new = !found.iter().any(|(o, _)| *o == own);
                    if new && is_regular_file(&own)? {
                        found.push((own, work.clone()));
                    }
                }
            }
        }
    }
    Ok(found)
}

fn is_folder(dir: &Path) -> Result<bool, RuntimeError> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => Ok(meta.is_dir()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_error(dir, e)),
    }
}

/// The files of `dir` that are the copies made by a core from others: the saves of these, not disks left behind.
pub(crate) fn copies_of_the_core_in(dir: &Path) -> Result<Vec<String>, RuntimeError> {
    let inside = found(dir)?.into_iter().map(|(own, _)| own);
    Ok(inside
        .filter(|own| is_in(own, dir))
        .map(|own| file_name(&own).into_owned())
        .collect())
}

/// `own` may be spelled otherwise ([`found`]).
fn is_in(own: &Path, dir: &Path) -> bool {
    own.parent().is_some_and(|parent| {
        parent == dir
            || matches!((fs::canonicalize(parent), fs::canonicalize(dir)), (Ok(a), Ok(b)) if a == b)
    })
}

/// Whether a core left saves of this folder elsewhere. Whatever cannot be read says yes.
pub(crate) fn has_saves_elsewhere(dir: &Path) -> bool {
    let changes = || -> Result<bool, RuntimeError> {
        let Some(folder) = look(dir)? else {
            return Ok(false);
        };
        folder.has_changes()
    };
    found(dir).map_or(true, |found| !found.is_empty()) || changes().unwrap_or(true)
}

/// Where the core keeps what changed in the copy `name` of `game`.
fn changes_file(saves_core_dir: &Path, game: &str, name: &str) -> PathBuf {
    saves_core_dir.join(game).join(format!("{name}.sav"))
}

impl Folder {
    fn has_changes(&self) -> Result<bool, RuntimeError> {
        for game in &self.games {
            for name in &self.names {
                if is_regular_file(&changes_file(&self.saves_core_dir, game, name))? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

/// Whether a core would apply older changes to a new copy `name` of `dir`, a folder of working copies or one being made.
pub(super) fn has_older_changes(dir: &Path, name: &str) -> Result<bool, RuntimeError> {
    let Some(saves_core_dir) = dir.parent() else {
        return Ok(false);
    };
    let folder = file_name(dir);
    let games = match (game_of_new_dir(&folder), folder.strip_suffix(".disks")) {
        (Some(game), _) => vec![game.to_owned()],
        (None, Some(stem)) => possible_games(stem),
        (None, None) => return Ok(false),
    };
    for game in games {
        if exists(&changes_file(saves_core_dir, &game, name))? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The changes kept by the core for the copies `wanted` of `dir`, to be deleted with them. Left out, as they may be the
/// save of another copy: those of a folder whose game is not known for sure, and those shared with another folder of
/// the game when this one no longer matches its originals.
pub(crate) fn changes_of(
    dir: &Path,
    wanted: impl Fn(&str) -> bool,
) -> Result<Vec<PathBuf>, RuntimeError> {
    let Some(mut folder) = look(dir)? else {
        return Ok(Vec::new());
    };
    folder.names.retain(|name| wanted(name));
    if !folder.has_changes()? {
        return Ok(Vec::new());
    }
    let saves_core_dir = &folder.saves_core_dir;
    let Some(game) = game_of_folder(saves_core_dir, &folder.games, &folder.entries) else {
        tracing::warn!("saves of the core kept: which game has this folder is not known");
        return Ok(Vec::new());
    };
    let mut shared = Vec::new();
    for other in folders_of(saves_core_dir, &game).filter(|other| other != dir) {
        shared.extend(look(&other)?.into_iter().flat_map(|f| f.names));
    }
    let mut changes = Vec::new();
    for name in &folder.names {
        let path = changes_file(saves_core_dir, &game, name);
        if !is_regular_file(&path)? {
            continue;
        }
        if shared.iter().any(|s| s.eq_ignore_ascii_case(name)) && !folder.is_current(name) {
            tracing::warn!("save of the core kept, other copies use it: {name}");
            continue;
        }
        changes.push(path);
    }
    Ok(changes)
}

impl Folder {
    /// Whether the next launch would use this copy: its original did not change.
    fn is_current(&self, name: &str) -> bool {
        static NEVER: AtomicBool = AtomicBool::new(false);
        self.entries.iter().filter(|e| e.copy == name).any(|entry| {
            entry.source_path().is_some_and(|source| {
                Source::open(&source, u64::MAX, &NEVER)
                    .and_then(|mut source| source.matches(entry))
                    .unwrap_or(false)
            })
        })
    }
}

/// Once the copies are gone. What cannot be deleted is never applied to a new copy ([`has_older_changes`]).
pub(crate) fn remove_changes(changes: &[PathBuf]) {
    for path in changes {
        match fs::remove_file(path) {
            Ok(()) => tracing::info!("save of the core deleted: {}", file_name(path)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("save of the core not deleted: {}", e.kind()),
        }
    }
}

/// Before a core uses the copies of `dir`: what a session that was killed, or had no lock, left elsewhere comes back,
/// for the core may now give its own copy another name. Same conditions as [`take_back`]. Returns whether there was
/// something: the folder is then to be looked at again. Writes nothing otherwise.
///
/// An error when a save that this core would not find again could not come back: it must not start. One that it takes
/// again under the same name can wait for the end of the session.
pub(crate) fn recover(dir: &Path) -> Result<bool, RuntimeError> {
    if found(dir)?.is_empty() {
        return Ok(false);
    }
    let Err(e) = take_back(dir) else {
        return Ok(true);
    };
    let core_id = file_name(dir.parent().unwrap_or(dir));
    for (own, work) in found(dir)? {
        let given = for_core(&core_id, &work);
        let taken_again = given.to_str().map(name_of_copy).as_deref() == Some(&*file_name(&own));
        if !taken_again || is_in(&own, dir) {
            return Err(e);
        }
    }
    tracing::warn!("save of the core not moved yet: {}", e.without_path());
    Ok(true)
}

/// Each copy of the core replaces the working copy it was made from. No core may be using them: under the exclusive
/// lock, or where no lock is possible.
pub(crate) fn take_back(dir: &Path) -> Result<(), RuntimeError> {
    take_back_some(dir, |_| true)
}

/// Same for the working copies of these names.
pub(crate) fn take_back_some(
    dir: &Path,
    wanted: impl Fn(&str) -> bool,
) -> Result<(), RuntimeError> {
    let mut written = Vec::new();
    for (own, work) in found(dir)? {
        if !wanted(&file_name(&work)) {
            continue;
        }
        // Never through a link, nor in place of a folder.
        if exists(&work)? && !is_regular_file(&work)? {
            continue;
        }
        let failed = |e| io_error(&own, e);
        if is_start_of(&own, &work).map_err(failed)? {
            // Nothing written, or a core stopped while it was making it.
            fs::remove_file(&own).map_err(failed)?;
            continue;
        }
        let modified = fs::metadata(&own).and_then(|meta| meta.modified());
        written.push((modified.unwrap_or(SystemTime::UNIX_EPOCH), own, work));
    }
    // Two copies of one disk, its path given in two ways: the last one written stays.
    written.sort();
    let done = !written.is_empty();
    for (_, own, work) in written {
        let failed = |e| io_error(&own, e);
        // Windows refuses to flush a file open for reading only.
        OpenOptions::new()
            .write(true)
            .open(&own)
            .and_then(|file| file.sync_all())
            .map_err(failed)?;
        fs::rename(&own, &work).map_err(failed)?;
        tracing::info!(
            "save of the core moved to the working copy {}",
            file_name(&work)
        );
    }
    if done {
        sync_dir(dir);
    }
    Ok(())
}

/// Whether `a` holds nothing that `b` does not.
fn is_start_of(a: &Path, b: &Path) -> io::Result<bool> {
    let b = match File::open(b) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let mut b = BufReader::new(b).bytes();
    for byte in BufReader::new(File::open(a)?).bytes() {
        if b.next().transpose()? != Some(byte?) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::added::{orphan_copies, remove_orphan_copies};
    use crate::workcopy::{Manifest, Origin};

    #[test]
    fn the_name_is_the_one_of_the_core() {
        // FNV-1a, 64 bits with the offset basis of the core, first half.
        assert_eq!(name_of_copy(""), "-14650fb0");
        let name = name_of_copy("/saves/Game.disks/Foo.v1.dsk");
        assert!(
            name.starts_with("Foo.v1-") && name.ends_with(".dsk"),
            "{name}"
        );
        assert_eq!(name.len(), "Foo.v1-12345678.dsk".len());
        assert_ne!(name, name_of_copy("/saves/Game (2).disks/Foo.v1.dsk"));
        // Beside the file.
        let name = name_of_copy(r"C:\saves\Game.disks\Foo.dsk");
        assert!(name.starts_with(r"C:\saves\Game.disks\Foo-"), "{name}");
    }

    #[test]
    fn a_windows_copy_is_found_however_its_path_was_given() {
        let (dir, name) = (r"C:\saves\Game.disks", "Foo.dsk");
        let native = r"C:\saves\Game.disks\Foo.dsk";
        let names = names_of_copies(native, dir, name, true);
        // Up to 8.6.0-rc.2, then as the core joins the names of a playlist.
        let old = name_of_copy(native);
        let new = name_of_copy("C:/saves/Game.disks/Foo.dsk");
        assert!(old.starts_with(r"C:\saves\Game.disks\Foo-"), "{old}");
        assert!(new.starts_with("Foo-") && new.len() == "Foo-12345678.dsk".len());
        assert_eq!(names.len(), 2);
        assert!(names.contains(&old) && names.contains(&new), "{names:?}");
        // Verbatim: given as it is, or in its ordinary form.
        let verbatim = names_of_copies(
            &format!(r"\\?\{native}"),
            &format!(r"\\?\{dir}"),
            name,
            true,
        );
        assert!(
            verbatim.contains(&new) && verbatim.len() == 2,
            "{verbatim:?}"
        );
        // Elsewhere, "\" is part of a name.
        assert_eq!(names_of_copies(native, dir, name, false), [old]);
    }

    struct Bench {
        _tmp: tempfile::TempDir,
        saves: PathBuf,
        dir: PathBuf,
    }

    impl Bench {
        fn new(folder: &str) -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let saves = tmp.path().join("applewin");
            let dir = saves.join(folder);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("Foo.dsk"), b"original").unwrap();
            Self {
                _tmp: tmp,
                saves,
                dir,
            }
        }

        fn own(&self, place: &Path) -> PathBuf {
            let work = self.dir.join("Foo.dsk");
            let given = for_core("applewin", &work);
            place.join(name_of_copy(given.to_str().unwrap()))
        }

        /// Beside the copy: up to 8.6.0-rc.2 on Windows, where the name is then a whole path.
        fn own_beside(&self) -> PathBuf {
            let work = self.dir.join("Foo.dsk");
            self.dir.join(name_of_copy(work.to_str().unwrap()))
        }

        /// Records `Foo.dsk` as the copy of a file that holds `source`.
        fn record(&self, dir: &Path, source: &[u8]) {
            let rom = self.saves.join("rom.dsk");
            fs::write(&rom, source).unwrap();
            let never = AtomicBool::new(false);
            let mut source = Source::open(&rom, u64::MAX, &never).unwrap();
            let entry = ManifestEntry::new(Origin::Set, "Foo.dsk".into(), None, &mut source);
            let manifest = Manifest {
                entries: vec![entry.unwrap()],
                seven_zip: None,
            };
            workcopy::write(dir, &manifest).unwrap();
        }

        fn copy(&self) -> Vec<u8> {
            fs::read(self.dir.join("Foo.dsk")).unwrap()
        }
    }

    #[test]
    fn the_save_of_the_core_replaces_the_copy() {
        for (folder, place) in [
            ("Foo.disks", ""),
            ("Foo (2).disks", "Foo (2)"),
            ("Foo (2).disks", "Foo"),
        ] {
            let bench = Bench::new(folder);
            let place = bench.saves.join(place);
            fs::create_dir_all(&place).unwrap();
            let own = bench.own(&place);
            fs::write(&own, b"Sriginal").unwrap();
            assert!(has_saves_elsewhere(&bench.dir));
            take_back(&bench.dir).unwrap();
            assert_eq!(bench.copy(), b"Sriginal");
            assert!(!own.exists());
            assert!(!has_saves_elsewhere(&bench.dir));
        }
    }

    #[test]
    fn the_last_of_two_saves_stays_and_an_untouched_copy_never_wins() {
        let bench = Bench::new("Foo.disks");
        let (first, second) = (bench.own(&bench.saves), bench.own_beside());
        assert_ne!(first, second);
        assert_eq!(second.parent(), Some(&*bench.dir));
        let at = |secs| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        let save = |path: &Path, data: &[u8], secs| {
            fs::write(path, data).unwrap();
            let file = OpenOptions::new().write(true).open(path).unwrap();
            file.set_modified(at(secs)).unwrap();
        };
        for (a, b, kept) in [
            (&b"Sriginal"[..], &b"original"[..], &b"Sriginal"[..]),
            (b"1riginal", b"2riginal", b"2riginal"),
        ] {
            for (older, newer) in [(&first, &second), (&second, &first)] {
                fs::write(bench.dir.join("Foo.dsk"), b"original").unwrap();
                save(older, a, 1_000_000);
                save(newer, b, 2_000_000);
                take_back(&bench.dir).unwrap();
                assert_eq!(bench.copy(), kept);
                assert!(!first.exists() && !second.exists());
            }
        }
    }

    /// The save of 8.6.0-rc.2, beside the disk, and the one of a path given with "/".
    #[cfg(windows)]
    #[test]
    fn both_forms_of_the_path_come_back_on_windows() {
        for old in [true, false] {
            let bench = Bench::new("Foo.disks");
            let work = bench.dir.join("Foo.dsk");
            let given = super::super::for_core("applewin", &work).into_owned();
            let path = if old { &work } else { &given };
            let own = bench.saves.join(name_of_copy(path.to_str().unwrap()));
            assert_eq!(
                own.parent(),
                Some(if old { &*bench.dir } else { &*bench.saves })
            );
            fs::write(&own, b"Sriginal").unwrap();
            assert!(has_saves_elsewhere(&bench.dir));
            take_back(&bench.dir).unwrap();
            assert_eq!(bench.copy(), b"Sriginal");
            assert!(!own.exists() && !has_saves_elsewhere(&bench.dir));
        }
    }

    /// Where the core put it on Windows.
    #[test]
    fn a_save_beside_the_copy_is_no_disk_left_behind() {
        let bench = Bench::new("Foo.disks");
        bench.record(&bench.dir, b"original");
        let own = bench.own_beside();
        fs::write(&own, b"Sriginal").unwrap();
        fs::write(bench.dir.join("Left.dsk"), b"left").unwrap();
        let orphans = orphan_copies(&bench.saves, &bench.dir).unwrap();
        let names: Vec<&str> = orphans.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["Left.dsk"]);
        assert!(
            remove_orphan_copies(&bench.saves, &bench.dir, &[file_name(&own).into_owned()])
                .is_err()
        );
        assert_eq!(fs::read(&own).unwrap(), b"Sriginal");
        assert!(has_saves_elsewhere(&bench.dir));
        take_back(&bench.dir).unwrap();
        assert_eq!(bench.copy(), b"Sriginal");
        assert!(!own.exists());
    }

    #[test]
    fn a_file_the_core_did_not_finish_never_replaces_the_copy() {
        let bench = Bench::new("Foo.disks");
        for start in [&b""[..], b"orig", b"original"] {
            let own = bench.own(&bench.saves);
            fs::write(&own, start).unwrap();
            take_back(&bench.dir).unwrap();
            assert_eq!(bench.copy(), b"original");
            assert!(!own.exists());
        }
    }

    #[test]
    fn the_files_of_the_other_games_stay() {
        let bench = Bench::new("Foo.disks");
        let other = bench.saves.join("Bar.disks/Foo.dsk");
        let others = [
            bench.saves.join(name_of_copy(other.to_str().unwrap())),
            bench.saves.join("Foo-0123abcd.dsk"),
            bench.saves.join("Foo.dsk"),
        ];
        for other in &others {
            fs::write(other, b"other").unwrap();
        }
        assert!(!has_saves_elsewhere(&bench.dir));
        take_back(&bench.dir).unwrap();
        assert_eq!(bench.copy(), b"original");
        for other in &others {
            assert_eq!(fs::read(other).unwrap(), b"other");
        }
    }

    #[test]
    fn changes_shared_by_two_folders_go_with_the_one_in_use() {
        let bench = Bench::new("Foo.disks");
        let newer = bench.saves.join("Foo (2).disks");
        fs::create_dir(&newer).unwrap();
        let rom = bench.saves.join("rom.dsk");
        for (dir, content) in [(&bench.dir, &b"old"[..]), (&newer, b"newer")] {
            bench.record(dir, content);
        }
        let changes = changes_file(&bench.saves, "Foo", "Foo.dsk");
        fs::create_dir(bench.saves.join("Foo")).unwrap();
        fs::write(&changes, b"changes").unwrap();
        assert!(changes_of(&bench.dir, |_| true).unwrap().is_empty());
        // `Foo (2)` may be a game of its own: without the registry, nobody knows.
        assert!(changes_of(&newer, |_| true).unwrap().is_empty());
        fs::write(&rom, b"old").unwrap();
        assert_eq!(changes_of(&bench.dir, |_| true).unwrap(), [changes]);
        assert!(changes_of(&bench.dir, |_| false).unwrap().is_empty());
        for dir in [&bench.dir, &newer] {
            assert!(has_saves_elsewhere(dir));
            assert!(has_older_changes(dir, "Foo.dsk").unwrap());
            assert!(!has_older_changes(dir, "Bar.dsk").unwrap());
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_are_left_alone() {
        let bench = Bench::new("Foo.disks");
        let target = bench.saves.join("target");
        fs::write(&target, b"target").unwrap();
        std::os::unix::fs::symlink(&target, bench.own(&bench.saves)).unwrap();
        take_back(&bench.dir).unwrap();
        assert_eq!(bench.copy(), b"original");
        assert_eq!(fs::read(&target).unwrap(), b"target");
    }
}
