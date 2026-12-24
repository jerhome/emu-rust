//! The copy handed to a DOS core: content, validity, refusals, kill at every step, locks of two windows (two handles
//! on one lock file exclude each other, even in one process). No core here: runs on every system.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use super::*;
use crate::archive::ArchiveError;
use crate::crash::{BETWEEN_LOCKS, stopped_at};
use crate::prepare::tests::support::{self, Entry, Kind, Method, RawArchive};
use crate::prepare::tests::test_dir::TestDir;
use crate::prepare::{PrepareProgress, UnprotectedCopy};
use crate::sevenz::test_point;

type Files<'a> = &'a [(&'a str, &'a [u8])];

/// Same sizes everywhere: only the bytes tell one version from the other.
const V1: Files<'_> = &[("GAME/START.BAT", b"echo 1"), ("GAME/DATA/L1.DAT", b"one")];
const V2: Files<'_> = &[("GAME/START.BAT", b"echo 2"), ("GAME/DATA/L1.DAT", b"two")];

struct Bench {
    root: TestDir,
    tmp: PathBuf,
    gate: Mutex<()>,
    gate_wait: Option<Duration>,
    cancel: AtomicBool,
    cache_bytes: u64,
    limits: SnapshotLimits,
}

impl Bench {
    fn new() -> Self {
        let root = TestDir::new();
        Self {
            tmp: root.private_tmp(),
            root,
            gate: Mutex::new(()),
            gate_wait: Some(Duration::from_millis(50)),
            cancel: AtomicBool::new(false),
            cache_bytes: u64::MAX,
            limits: SnapshotLimits::DEFAULT,
        }
    }

    fn core_dir(&self) -> PathBuf {
        self.root.path().join("cache").join("dosbox_pure")
    }

    fn copies(&self) -> PathBuf {
        self.core_dir().join("from-7z")
    }

    fn copy(&self) -> PathBuf {
        zip_copy_path(&self.core_dir(), "Game")
    }

    fn manifest(&self) -> PathBuf {
        self.copies().join("Game.zip.manifest")
    }

    fn lock(&self) -> PathBuf {
        self.copies().join(".Game.lock")
    }

    fn archive(&self) -> PathBuf {
        self.root.path().join("Game.7z")
    }

    /// The archive of the user, `day` days after the epoch.
    fn put(&self, bytes: &[u8], day: u64) {
        fs::write(self.archive(), bytes).unwrap();
        self.date(day);
    }

    fn date(&self, day: u64) {
        let file = File::options().write(true).open(self.archive()).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(day * 86_400))
            .unwrap();
    }

    fn launch_watched(
        &self,
        progress: &dyn Fn(PrepareProgress<'_>),
    ) -> Result<ReadyCopy, RuntimeError> {
        let means = Means {
            gate_wait: self.gate_wait,
            copies_wait: Duration::from_millis(250),
            unprotected: UnprotectedCopy::Refuse,
            cancel: &self.cancel,
            progress,
            ..Means::direct(&self.tmp, &self.gate)
        };
        Conversion {
            archive: &self.archive(),
            cache_core_dir: &self.core_dir(),
            save_name: "Game",
            cache_bytes: self.cache_bytes,
            limits: self.limits,
            means: &means,
        }
        .prepare()
    }

    fn launch(&self) -> Result<ReadyCopy, RuntimeError> {
        self.launch_watched(&|_| {})
    }

    /// Launches, checks where the copy is, reads it.
    fn play(&self) -> Tree {
        let copy = self.launch().unwrap();
        assert_eq!(copy.path, self.copy());
        assert!(!copy.lock.is_empty());
        tree(&copy.path)
    }

    /// Launches an archive that must be refused, without leaving a copy.
    fn refused(&self, bytes: &[u8]) -> RuntimeError {
        self.put(bytes, 1);
        let error = self.launch().unwrap_err();
        assert!(
            !error
                .to_string()
                .contains(&*self.root.path().to_string_lossy()),
            "{error}"
        );
        assert_eq!(visible(&self.copies()), [""; 0], "left after: {error}");
        assert_eq!(names(&self.tmp), [""; 0]);
        error
    }
}

/// Name in the zip ⇒ content, folders with a final `/`.
type Tree = BTreeMap<String, Vec<u8>>;

fn tree(zip: &Path) -> Tree {
    let mut zip = zip::ZipArchive::new(File::open(zip).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            assert_eq!(entry.compression(), zip::CompressionMethod::Stored);
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (entry.name().unwrap().into_owned(), data)
        })
        .collect()
}

fn expected(files: Files<'_>) -> Tree {
    files
        .iter()
        .map(|(n, d)| ((*n).to_owned(), d.to_vec()))
        .collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = match fs::read_dir(dir) {
        Ok(items) => items
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => Vec::new(),
    };
    names.sort();
    names
}

/// Everything but the locks, which are never deleted.
fn visible(dir: &Path) -> Vec<String> {
    let mut names = names(dir);
    names.retain(|n| !n.ends_with(".lock"));
    names
}

fn stored(files: Files<'_>) -> Vec<u8> {
    RawArchive::stored(files).build()
}

fn extraction(error: RuntimeError) -> ArchiveError {
    match error {
        RuntimeError::Extraction { archive, source } => {
            assert_eq!(archive, "Game.7z");
            source
        }
        other => panic!("{other}"),
    }
}

/// Another window.
fn holds(path: &Path, shared: bool) -> File {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .unwrap();
    if shared {
        file.try_lock_shared().unwrap();
    } else {
        file.try_lock().unwrap();
    }
    file
}

/// Ages the copy without changing its size, to tell it from one made again.
fn mark(copy: &Path) -> Vec<u8> {
    let mut bytes = fs::read(copy).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(copy, &bytes).unwrap();
    bytes
}

#[test]
fn copies_have_their_own_folder_named_after_the_saves() {
    let core = Path::new("cache").join("dosbox_pure");
    assert_eq!(
        zip_copy_path(&core, "Game (2)"),
        core.join("from-7z").join("Game (2).zip")
    );
    assert_ne!(
        zip_copy_path(&core, "Game"),
        crate::snapshot_path(&core, "Game")
    );
}

// ---- content -------------------------------------------------------------------------------------------------

#[test]
fn the_whole_archive_becomes_a_stored_zip() {
    for method in Method::ALL {
        for solid in [false, true] {
            let bench = Bench::new();
            let bytes = support::write(method, solid, V1, &["GAME/SAVES"]);
            bench.put(&bytes, 1);
            let mut wanted = expected(V1);
            wanted.insert("GAME/SAVES/".into(), Vec::new());
            assert_eq!(bench.play(), wanted, "{method:?} {solid}");
            assert_eq!(visible(&bench.copies()), ["Game.zip", "Game.zip.manifest"]);
            assert!(bench.lock().is_file());
            assert_eq!(fs::read(bench.archive()).unwrap(), bytes);
            assert_eq!(names(&bench.tmp), [""; 0]);
            assert_eq!(names(&bench.core_dir()), ["from-7z"]);
        }
    }
}

#[test]
fn empty_files_and_folders_are_kept_links_and_deletion_marks_are_not() {
    let bench = Bench::new();
    let mut raw = RawArchive::stored(&[("A.TXT", b"a"), ("LINK", b"A.TXT"), ("Z.TXT", b"z")]);
    raw.entries[1].attributes = Some(support::ATTR_UNIX_SYMLINK);
    let mut reparse = Entry::without_data("JUNCTION", Kind::Dir);
    reparse.attributes = Some(support::ATTR_WINDOWS_REPARSE_POINT);
    raw.entries.extend([
        Entry::without_data("EMPTY.CFG", Kind::EmptyFile),
        Entry::without_data("SAVES", Kind::Dir),
        Entry::without_data("OLD.TXT", Kind::Anti),
        reparse,
    ]);
    bench.put(&raw.build(), 1);
    assert_eq!(
        bench.play(),
        expected(&[
            ("A.TXT", b"a"),
            ("Z.TXT", b"z"),
            ("EMPTY.CFG", b""),
            ("SAVES/", b""),
        ])
    );
}

#[test]
fn a_dos_game_may_have_more_files_than_a_cartridge() {
    let bench = Bench::new();
    bench.put(&support::many_entries(5000, 12).build(), 1);
    assert_eq!(bench.play().len(), 5000);
}

// ---- refusals ------------------------------------------------------------------------------------------------

#[test]
fn names_a_dos_core_would_confuse_are_refused_without_writing() {
    let cases: &[&[&str]] = &[
        &["DIR\\FILE.TXT"],
        &["C:FILE.TXT"],
        &["DIR:X/FILE.TXT"],
        &["A//B"],
        &["/A"],
        &["../A"],
        &["DIR/./A"],
        &["TAB\t.TXT"],
        &["GAME.EXE", "game.exe"],
        &["DIR/É.TXT", "DIR/é.txt"],
        &["SAME", "SAME"],
        // A file and a folder at once, in both orders.
        &["DATA", "DATA/L1"],
        &["DATA/L1", "data"],
        // One folder in two spellings.
        &["DATA/L1", "data/L2"],
    ];
    for case in cases {
        let bench = Bench::new();
        let files: Vec<(&str, &[u8])> = case.iter().map(|n| (*n, &b"x"[..])).collect();
        let error = bench.refused(&stored(&files));
        assert!(
            matches!(error, RuntimeError::UnrepresentableName(_)),
            "{case:?}: {error}"
        );
    }
    for (kind, name) in [
        (Kind::Dir, "DATA"),
        (Kind::Dir, "data"),
        (Kind::EmptyFile, "Data"),
    ] {
        let bench = Bench::new();
        let mut raw = RawArchive::stored(&[("DATA/L1", b"x")]);
        raw.entries.push(Entry::without_data("DATA", Kind::Dir));
        raw.entries.push(Entry::without_data(name, kind));
        let error = bench.refused(&raw.build());
        assert!(matches!(error, RuntimeError::UnrepresentableName(_)));
    }
}

#[test]
fn an_unreadable_entry_fails_the_whole_conversion() {
    let mut last_is_bad = RawArchive::stored(V1);
    last_is_bad.entries[1].crc = Some(0);
    let error = extraction(Bench::new().refused(&last_is_bad.build()));
    assert!(matches!(error, ArchiveError::Corrupt), "{error}");
    let error = extraction(Bench::new().refused(&support::encrypted_data("A", b"x").build()));
    assert!(matches!(error, ArchiveError::Encrypted), "{error}");
    let error = extraction(Bench::new().refused(&support::zstd_method("A", b"x").build()));
    assert!(
        matches!(error, ArchiveError::UnsupportedMethod(_)),
        "{error}"
    );
}

#[test]
fn the_bounds_are_those_of_a_folder() {
    let mut bench = Bench::new();
    bench.limits.max_bytes = 8;
    let error = extraction(bench.refused(&stored(V1)));
    assert!(matches!(error, ArchiveError::ContentTooLarge), "{error}");
    bench.limits.max_bytes = 9;
    bench.launch().unwrap();

    let mut bench = Bench::new();
    bench.limits.max_files = 1;
    let error = extraction(bench.refused(&stored(V1)));
    assert!(matches!(error, ArchiveError::TooManyEntries), "{error}");
    bench.limits.max_files = 2;
    bench.launch().unwrap();

    let mut bench = Bench::new();
    bench.limits.max_depth = 1;
    let error = bench.refused(&stored(V1));
    assert!(matches!(error, RuntimeError::SnapshotTooLarge { limit: 1 }));
    bench.limits.max_depth = 2;
    bench.launch().unwrap();
}

/// Said before anything is decoded (this archive is damaged) or deleted.
#[test]
fn a_game_larger_than_the_whole_cache_is_refused_before_decoding() {
    let mut bench = Bench::new();
    bench.put(&stored(V1), 1);
    bench.play();
    let kept = fs::read(bench.copy()).unwrap();
    let mut damaged = RawArchive::stored(V2);
    damaged.entries[0].crc = Some(0);
    bench.put(&damaged.build(), 2);
    bench.cache_bytes = 8;
    match bench.launch().unwrap_err() {
        RuntimeError::CacheTooSmall {
            archive,
            needed: 9,
            limit: 8,
        } => assert_eq!(archive, "Game.7z"),
        other => panic!("{other}"),
    }
    assert_eq!(fs::read(bench.copy()).unwrap(), kept);
    bench.cache_bytes = 9;
    assert!(matches!(
        extraction(bench.launch().unwrap_err()),
        ArchiveError::Corrupt
    ));
}

#[test]
fn a_link_or_a_file_in_place_of_the_folder_is_refused() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    fs::create_dir_all(bench.core_dir()).unwrap();
    fs::write(bench.copies(), b"mine").unwrap();
    assert!(matches!(
        extraction(bench.launch().unwrap_err()),
        ArchiveError::Io(_)
    ));
    assert!(clear_zip_copies(&bench.core_dir()).is_err());
    assert_eq!(fs::read(bench.copies()).unwrap(), b"mine");
    #[cfg(unix)]
    {
        fs::remove_file(bench.copies()).unwrap();
        let target = bench.root.path().join("elsewhere");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("Game.zip"), b"mine").unwrap();
        std::os::unix::fs::symlink(&target, bench.copies()).unwrap();
        extraction(bench.launch().unwrap_err());
        assert!(clear_zip_copies(&bench.core_dir()).is_err());
        assert_eq!(names(&target), ["Game.zip"]);
        assert_eq!(fs::read(target.join("Game.zip")).unwrap(), b"mine");
    }
}

// ---- validity ------------------------------------------------------------------------------------------------

#[test]
fn a_copy_is_used_again_while_the_archive_is_the_same() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    bench.play();
    let marked = mark(&bench.copy());
    let text = fs::read_to_string(bench.manifest()).unwrap();
    assert!(text.starts_with("emu-rust 7z copy 1\n"), "{text}");
    assert!(!text.contains("Game.7z"), "no path: {text}");
    // An earlier use, to see it move.
    let (head, _) = text.trim_end().rsplit_once('\t').unwrap();
    fs::write(bench.manifest(), format!("{head}\t12\n")).unwrap();
    // Decoding nothing, it does not wait for the archive another task decodes.
    let held = bench.gate.lock().unwrap();
    bench.launch().unwrap();
    assert_eq!(fs::read(bench.copy()).unwrap(), marked, "not made again");
    let used = fs::read_to_string(bench.manifest()).unwrap();
    assert!(
        used.starts_with(head) && !used.ends_with("\t12\n"),
        "{used}"
    );
    // Another date, the same bytes.
    bench.date(2);
    bench.launch().unwrap();
    assert_eq!(fs::read(bench.copy()).unwrap(), marked, "not made again");
    let dated = fs::read_to_string(bench.manifest()).unwrap();
    assert!(!dated.starts_with(head), "the new date is noted: {dated}");
    drop(held);
}

#[test]
fn a_copy_that_is_not_that_of_the_archive_is_made_again() {
    let bench = Bench::new();
    let start = |bench: &Bench| {
        bench.put(&stored(V1), 1);
        assert_eq!(bench.play(), expected(V1));
    };
    start(&bench);
    // Same size, another date and other bytes.
    assert_eq!(stored(V1).len(), stored(V2).len());
    bench.put(&stored(V2), 2);
    assert_eq!(bench.play(), expected(V2));
    // Another size, the same date.
    let longer: Files<'_> = &[("LONGER.TXT", b"another game, with one more file in it")];
    bench.put(&stored(longer), 2);
    assert_eq!(bench.play(), expected(longer));

    type Damage = fn(&Bench);
    let damages: [(&str, Damage); 7] = [
        ("shorter", |b| {
            let bytes = fs::read(b.copy()).unwrap();
            fs::write(b.copy(), &bytes[1..]).unwrap();
        }),
        ("deleted", |b| fs::remove_file(b.copy()).unwrap()),
        ("no manifest", |b| fs::remove_file(b.manifest()).unwrap()),
        ("other version", |b| {
            let text = fs::read_to_string(b.manifest()).unwrap();
            fs::write(b.manifest(), text.replace("copy 1", "copy 2")).unwrap();
        }),
        ("cut manifest", |b| {
            let text = fs::read(b.manifest()).unwrap();
            fs::write(b.manifest(), &text[..text.len() - 1]).unwrap();
        }),
        ("more in the manifest", |b| {
            let mut text = fs::read(b.manifest()).unwrap();
            text.extend_from_slice(b"more\n");
            fs::write(b.manifest(), text).unwrap();
        }),
        ("not a text", |b| {
            fs::write(b.manifest(), [0xFF; 9]).unwrap()
        }),
    ];
    for (what, damage) in damages {
        start(&bench);
        mark(&bench.copy());
        damage(&bench);
        assert_eq!(bench.play(), expected(V1), "{what}");
        let good = fs::read(bench.copy()).unwrap();
        bench.launch().unwrap();
        assert_eq!(fs::read(bench.copy()).unwrap(), good, "{what}");
    }
    #[cfg(unix)]
    {
        start(&bench);
        let other = bench.root.path().join("other.zip");
        fs::rename(bench.copy(), &other).unwrap();
        let mine = fs::read(&other).unwrap();
        std::os::unix::fs::symlink(&other, bench.copy()).unwrap();
        assert_eq!(bench.play(), expected(V1));
        assert!(fs::symlink_metadata(bench.copy()).unwrap().is_file());
        assert_eq!(fs::read(&other).unwrap(), mine);
    }
}

/// The file read is the one that was opened, whatever is at its path since.
#[test]
fn an_archive_replaced_once_opened_does_not_pass_for_the_new_one() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    let new = bench.root.path().join("new.7z");
    fs::write(&new, stored(V2)).unwrap();
    let path = bench.archive();
    test_point::OPENED.set(Some(Box::new(move || fs::rename(new, path).unwrap())));
    let first = bench.play();
    assert!(test_point::OPENED.take().is_none(), "called");
    assert_eq!(first, expected(V2));
    assert_eq!(bench.play(), expected(V2));
}

#[test]
fn an_archive_that_keeps_changing_is_said() {
    fn change(path: PathBuf, day: u64) {
        fs::write(&path, stored(if day.is_multiple_of(2) { V1 } else { V2 })).unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(day * 86_400);
        let file = File::options().write(true).open(&path).unwrap();
        file.set_modified(time).unwrap();
        BETWEEN_LOCKS.set(Some(Box::new(move || change(path, day + 1))));
    }
    let bench = Bench::new();
    change(bench.archive(), 1);
    let error = extraction(bench.launch().unwrap_err());
    BETWEEN_LOCKS.take();
    assert!(matches!(error, ArchiveError::Changed), "{error}");
    bench.play();
}

#[test]
fn a_folder_in_place_of_the_copy_is_said_and_kept() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    fs::create_dir_all(bench.copy().join("mine")).unwrap();
    let error = extraction(bench.launch().unwrap_err());
    assert!(error.to_string().contains("dossier"), "{error}");
    assert!(bench.copy().join("mine").is_dir());
}

// ---- interruptions -------------------------------------------------------------------------------------------

/// The two versions have the same sizes, so do their copies: only the order of the writes tells them apart.
#[test]
fn a_kill_at_any_step_never_leaves_the_copy_of_another_version() {
    let mut at = 1;
    loop {
        let bench = Bench::new();
        bench.put(&stored(V1), 1);
        bench.play();
        bench.put(&stored(V2), 2);
        let (done, steps) = stopped_at(at, || bench.launch().map(|_| ()));
        // Back to the first version, or on with the second: each gets its own content.
        let (files, day) = if at % 2 == 0 { (V1, 1) } else { (V2, 2) };
        for (files, day) in [(files, day), (V1, 3), (V2, 4)] {
            bench.put(&stored(files), day);
            assert_eq!(bench.play(), expected(files), "killed at {at}");
            assert_eq!(
                visible(&bench.copies()),
                ["Game.zip", "Game.zip.manifest"],
                "killed at {at}"
            );
        }
        if let Some(result) = done {
            result.unwrap();
            assert!(steps >= 8, "{steps}");
            return;
        }
        at += 1;
    }
}

#[test]
fn both_versions_are_right_after_each_kill() {
    for (files, day) in [(V1, 1), (V2, 2)] {
        for at in 1..=12 {
            let bench = Bench::new();
            bench.put(&stored(V1), 1);
            bench.play();
            bench.put(&stored(V2), 2);
            let _ = stopped_at(at, || bench.launch().map(|_| ()));
            bench.put(&stored(files), day);
            assert_eq!(bench.play(), expected(files), "killed at {at}");
        }
    }
}

#[test]
fn temporary_files_of_dead_processes_are_taken_back_those_of_others_are_not() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    fs::create_dir_all(bench.copies()).unwrap();
    for name in [
        ".Game.zip.tmp-1",
        ".Game.zip.manifest.tmp-99999",
        ".Game (2).zip.tmp-1",
        ".Game.zip.tmp-x",
        "notes.txt",
    ] {
        fs::write(bench.copies().join(name), b"x").unwrap();
    }
    bench.play();
    assert_eq!(
        visible(&bench.copies()),
        [
            ".Game (2).zip.tmp-1",
            ".Game.zip.tmp-x",
            "Game.zip",
            "Game.zip.manifest",
            "notes.txt"
        ]
    );
}

#[test]
fn a_cancellation_at_any_time_leaves_no_copy() {
    let big = vec![7; 300 * 1024];
    let files: Files<'_> = &[("A.DAT", &big), ("B.DAT", b"b")];
    let bench = Bench::new();
    bench.put(&support::write(Method::Lzma2, true, files, &[]), 1);
    for at in 1.. {
        test_point::COUNT.set(0);
        test_point::CANCEL_AT.set(at);
        let result = bench.launch();
        test_point::CANCEL_AT.set(0);
        if test_point::COUNT.get() < at {
            assert!(at > 5, "{at}");
            result.unwrap();
            return;
        }
        assert!(result.unwrap_err().is_cancelled(), "at {at}");
        assert_eq!(visible(&bench.copies()), [""; 0], "at {at}");
        bench.cancel.store(false, Ordering::Relaxed);
    }
}

#[test]
fn a_full_disk_is_said_and_leaves_no_copy() {
    let bench = Bench::new();
    test_point::WRITES.set(0);
    test_point::WRITE_ERROR.set(Some(io::ErrorKind::StorageFull));
    let error = extraction(bench.refused(&stored(V1)));
    test_point::WRITE_ERROR.set(None);
    assert!(matches!(error, ArchiveError::DiskFull), "{error}");
}

#[test]
fn the_progress_goes_to_the_total_with_names_without_folders() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    let seen = RefCell::new(Vec::new());
    bench
        .launch_watched(&|p| {
            seen.borrow_mut()
                .push((p.done, p.total, p.entry.to_owned()));
        })
        .unwrap();
    let seen = seen.into_inner();
    assert!(seen.is_sorted_by_key(|(done, ..)| *done), "{seen:?}");
    assert!(seen.iter().all(|(_, total, _)| *total == 9), "{seen:?}");
    assert_eq!(seen[0], (0, 9, "START.BAT".into()));
    assert_eq!(seen.last(), Some(&(9, 9, "L1.DAT".into())));
}

// ---- two windows ---------------------------------------------------------------------------------------------

#[test]
fn a_copy_in_use_is_shared_but_never_made_again() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    let playing = bench.launch().unwrap();
    // A second window on the same game.
    drop(bench.launch().unwrap());
    let before = fs::read(bench.copy()).unwrap();
    bench.put(&stored(V2), 2);
    let error = bench.launch().unwrap_err();
    assert!(
        matches!(&error, RuntimeError::WorkingCopiesInUse { game } if game == "Game"),
        "{error}"
    );
    assert_eq!(fs::read(bench.copy()).unwrap(), before);
    assert!(bench.manifest().is_file());
    drop(playing);
    assert_eq!(bench.play(), expected(V2));
    // While another window makes it.
    let making = holds(&bench.lock(), false);
    assert!(matches!(
        bench.launch(),
        Err(RuntimeError::WorkingCopiesInUse { .. })
    ));
    drop(making);
    bench.play();
}

#[test]
fn a_copy_deleted_between_the_two_locks_is_made_again() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    let core_dir = bench.core_dir();
    BETWEEN_LOCKS.set(Some(Box::new(move || {
        assert_eq!(clear_zip_copies(&core_dir).unwrap().removed, 1);
    })));
    assert_eq!(bench.play(), expected(V1));
    assert!(BETWEEN_LOCKS.take().is_none(), "called");
}

#[test]
fn a_lock_taken_between_the_two_is_waited_for() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    let (path, other) = (bench.lock(), Rc::new(RefCell::new(None)));
    let taken = Rc::clone(&other);
    BETWEEN_LOCKS.set(Some(Box::new(move || {
        *taken.borrow_mut() = Some(holds(&path, false));
    })));
    assert!(matches!(
        bench.launch(),
        Err(RuntimeError::WorkingCopiesInUse { .. })
    ));
    assert!(other.borrow_mut().take().is_some());
    assert_eq!(bench.play(), expected(V1));
}

/// Nothing would be lost: no question to the user.
#[test]
fn without_a_lock_the_game_is_played_all_the_same() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    fs::create_dir_all(bench.lock()).unwrap();
    for _ in 0..2 {
        let copy = bench.launch().unwrap();
        assert!(copy.lock.is_empty());
        assert_eq!(tree(&copy.path), expected(V1));
    }
    bench.put(&stored(V2), 2);
    assert_eq!(tree(&bench.launch().unwrap().path), expected(V2));
    // Whether another window reads the copy cannot be known: kept, and said.
    assert!(clear_zip_copies(&bench.core_dir()).is_err());
    assert!(bench.copy().is_file());
}

#[test]
fn a_busy_gate_is_said_before_the_old_copy_is_deleted() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    bench.play();
    bench.put(&stored(V2), 2);
    let held = bench.gate.lock().unwrap();
    let error = extraction(bench.launch().unwrap_err());
    assert!(matches!(error, ArchiveError::Busy), "{error}");
    assert_eq!(tree(&bench.copy()), expected(V1));
    drop(held);
    assert_eq!(bench.play(), expected(V2));
}

// ---- clearing ------------------------------------------------------------------------------------------------

#[test]
fn nothing_to_clear_without_copies() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(
        clear_zip_copies(tmp.path()).unwrap(),
        ZipCopiesCleared::default()
    );
    assert_eq!(names(tmp.path()), [""; 0], "nothing created");
}

#[test]
fn clearing_spares_the_copies_in_use_the_snapshots_and_what_is_not_ours() {
    let bench = Bench::new();
    bench.put(&stored(V1), 1);
    // A game folder of the same name, and the progress of the game.
    let folder = bench.root.path().join("Game");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("A.BAT"), b"folder").unwrap();
    let snapshot = crate::snapshot_path(&bench.core_dir(), "Game");
    let limits = SnapshotLimits::DEFAULT;
    crate::snapshot_folder(&folder, &snapshot, &limits, &mut |_, _| {}, &bench.cancel).unwrap();
    let snapshot_bytes = fs::read(&snapshot).unwrap();
    let outside = names(&bench.core_dir());
    let playing = bench.launch().unwrap();
    for name in [
        "Other.zip",
        "Other.zip.manifest",
        ".Other.zip.tmp-12",
        // A manifest, a temporary file alone.
        "Gone.zip.manifest",
        ".Dead.zip.manifest.tmp-3",
        "notes.txt",
    ] {
        fs::write(bench.copies().join(name), b"x").unwrap();
    }
    fs::create_dir(bench.copies().join("Folder.zip")).unwrap();
    let cleared = clear_zip_copies(&bench.core_dir()).unwrap();
    assert_eq!(
        cleared,
        ZipCopiesCleared {
            removed: 1,
            in_use: 1
        }
    );
    assert_eq!(
        visible(&bench.copies()),
        ["Folder.zip", "Game.zip", "Game.zip.manifest", "notes.txt"]
    );
    assert_eq!(tree(&playing.path), expected(V1));
    drop(playing);
    let cleared = clear_zip_copies(&bench.core_dir()).unwrap();
    assert_eq!((cleared.removed, cleared.in_use), (1, 0));
    assert_eq!(visible(&bench.copies()), ["Folder.zip", "notes.txt"]);
    assert!(bench.lock().is_file(), "never deleted");
    assert_eq!(bench.play(), expected(V1));
    assert_eq!(fs::read(&snapshot).unwrap(), snapshot_bytes);
    let mut now = names(&bench.core_dir());
    now.retain(|n| n != "from-7z");
    assert_eq!(now, outside);
}

#[cfg(unix)]
#[test]
fn clearing_follows_no_link() {
    let bench = Bench::new();
    fs::create_dir_all(bench.copies()).unwrap();
    let mine = bench.root.path().join("mine.zip");
    fs::write(&mine, b"mine").unwrap();
    for name in ["Game.zip", "Game.zip.manifest"] {
        std::os::unix::fs::symlink(&mine, bench.copies().join(name)).unwrap();
    }
    clear_zip_copies(&bench.core_dir()).unwrap();
    assert_eq!(fs::read(&mine).unwrap(), b"mine");
}

#[test]
fn a_kill_while_clearing_leaves_no_manifest_without_its_copy() {
    for at in 1.. {
        let bench = Bench::new();
        bench.put(&stored(V1), 1);
        bench.play();
        let (done, _) = stopped_at(at, || clear_zip_copies(&bench.core_dir()));
        assert!(
            bench.copy().is_file() || !bench.manifest().is_file(),
            "killed at {at}"
        );
        assert_eq!(bench.play(), expected(V1), "killed at {at}");
        if done.is_some() {
            assert!(at > 2);
            return;
        }
    }
}
