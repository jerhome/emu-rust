//! Making, completing and deleting the folders of working copies, killed at every step, for `.zip` and `.7z`; locks of
//! two windows (two handles on one lock file exclude each other, even in one process).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::archive::ArchiveError;
use crate::content::tests::build_zip;
use crate::crash::{BETWEEN_LOCKS, PATIENCE, REFUSED_RENAMES, SKIPPED_PAUSES, stopped_at};
use crate::media::{MediaSet, prepare_media_with};
use crate::prepare::tests::log::logged;
use crate::prepare::tests::support::{self, Method};
use crate::prepare::tests::test_dir::TestDir;
use crate::prepare::tests::write_dated;
use crate::sevenz::test_point;
use crate::work_note::{self, WorkNote};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Zip,
    SevenZ,
    /// The images themselves, in a folder that stands for them.
    Plain,
}

const KINDS: [Kind; 3] = [Kind::Zip, Kind::SevenZ, Kind::Plain];

type Files<'a> = &'a [(&'a str, &'a [u8])];

/// Two disks, stored out of order.
const GAME: Files<'_> = &[("d/Game B.st", b"disk b"), ("d/Game A.st", b"disk a")];
const OTHER: Files<'_> = &[("Other.st", b"other game")];

struct Bench {
    root: TestDir,
    tmp: PathBuf,
    gate: Mutex<()>,
    cancel: AtomicBool,
    wait: Duration,
    unprotected: UnprotectedCopy,
    exts: Vec<String>,
}

impl Bench {
    fn new() -> Self {
        let root = TestDir::new();
        let bench = Self {
            tmp: root.private_tmp(),
            root,
            gate: Mutex::new(()),
            cancel: AtomicBool::new(false),
            wait: Duration::from_millis(250),
            unprotected: UnprotectedCopy::Refuse,
            exts: exts(),
        };
        fs::create_dir_all(bench.saves()).unwrap();
        bench
    }

    fn saves(&self) -> PathBuf {
        self.root.path().join("saves").join("hatari")
    }

    fn folder(&self, name: &str) -> PathBuf {
        self.saves().join(name)
    }

    fn rom(&self, dir: &str, name: &str, data: &[u8]) -> PathBuf {
        let dir = self.root.path().join("roms").join(dir);
        fs::create_dir_all(&dir).unwrap();
        write_dated(&dir.join(name), data);
        dir.join(name)
    }

    fn archive(&self, kind: Kind, dir: &str, files: Files<'_>) -> PathBuf {
        match kind {
            Kind::Zip => {
                let entries: Vec<_> = files
                    .iter()
                    .map(|(n, d)| (n.as_bytes(), *d, None))
                    .collect();
                self.rom(dir, "Game.zip", &build_zip(&entries))
            }
            Kind::SevenZ => {
                let bytes = support::write(Method::Lzma2, true, files, &[]);
                self.rom(dir, "Game.7z", &bytes)
            }
            Kind::Plain => {
                for (name, data) in files {
                    self.rom(dir, name.rsplit('/').next().unwrap(), data);
                }
                self.root.path().join("roms").join(dir)
            }
        }
    }

    fn means(&self) -> Means<'_> {
        Means {
            // Only a test ever holds the gate: nothing to gain by waiting as long as the window does.
            gate_wait: Some(self.wait),
            copies_wait: self.wait,
            unprotected: self.unprotected,
            cancel: &self.cancel,
            ..Means::direct(&self.tmp, &self.gate)
        }
    }

    fn launch_as(
        &self,
        game: &str,
        images: &[PathBuf],
    ) -> Result<(PreparedMedia, GameLocks), RuntimeError> {
        self.launch_with(game, images, &self.means())
    }

    fn launch_with(
        &self,
        game: &str,
        images: &[PathBuf],
        means: &Means<'_>,
    ) -> Result<(PreparedMedia, GameLocks), RuntimeError> {
        let images = images.iter().flat_map(|image| match image.is_dir() {
            true => names(image).iter().map(|n| image.join(n)).collect(),
            false => vec![image.clone()],
        });
        let set = MediaSet {
            name: game.into(),
            images: images.collect(),
            playlist: None,
            launch: None,
        };
        let rules = MediaRules::new(MediaPolicy::WorkingCopy);
        let saves = self.saves();
        prepare_media_with(&set, &rules, &self.exts, &saves, Limits::DEFAULT, means)
    }

    fn launch(&self, image: &Path) -> Result<PreparedMedia, RuntimeError> {
        self.launch_as("Game", &[image.to_path_buf()])
            .map(|(media, _)| media)
    }

    fn add(&self, dir: &Path, image: &Path) -> Result<PathBuf, RuntimeError> {
        self.added(image, |added| added.copy_to(dir))
    }

    fn added<T>(&self, image: &Path, f: impl FnOnce(&Added<'_>) -> T) -> T {
        f(&Added {
            image,
            rules: &MediaRules::new(MediaPolicy::WorkingCopy),
            exts: &self.exts,
            limits: Limits::DEFAULT,
            known: &[],
            means: &self.means(),
            check_space: false,
        })
    }

    /// Names in the folder of saves, except the locks and the marks.
    fn listed(&self) -> Vec<String> {
        let mut names = names(&self.saves());
        names.retain(|n| !n.ends_with(".lock") && !n.contains(".disks.reset"));
        names
    }

    fn hold(&self, game: &str, mode: Mode) -> GameLocks {
        match GameLocks::try_acquire(&self.saves(), &[game.to_owned()], mode) {
            Attempt::Held(locks) => locks,
            _ => panic!("{game} not locked"),
        }
    }

    /// `Game (2).disks` with the progress of another game of the same name, `Game.disks` being free.
    fn second_with_progress(&self, kind: Kind) -> PathBuf {
        let first = self.archive(kind, "first", &[("First.st", b"first")]);
        let second = self.archive(kind, "second", OTHER);
        self.launch(&first).unwrap();
        let media = self.launch(&second).unwrap();
        assert_eq!(media.work_dir, Some(self.folder("Game (2).disks")));
        fs::write(&media.images[0], b"progress!!").unwrap();
        assert!(reset_work_dir(&self.saves(), &self.folder("Game.disks"), &[]).unwrap());
        second
    }

    fn assert_second_kept(&self, second: &Path, context: &str) {
        let media = self.launch(second).unwrap();
        assert_eq!(
            media.work_dir,
            Some(self.folder("Game (2).disks")),
            "{context}"
        );
        assert_eq!(
            fs::read(&media.images[0]).unwrap(),
            b"progress!!",
            "{context}"
        );
    }

    /// Every visible folder can be read back.
    fn assert_no_folder_without_manifest(&self, context: &str) {
        for name in self.listed().iter().filter(|n| n.ends_with(".disks")) {
            assert!(
                matches!(
                    workcopy::inspect(&self.folder(name), is_disk_file_name),
                    Ok(DirState::Manifest(_))
                ),
                "{context}: {name}"
            );
        }
    }

    fn manifest(&self, folder: &str) -> Manifest {
        match workcopy::inspect(&self.folder(folder), is_disk_file_name).unwrap() {
            DirState::Manifest(manifest) => manifest,
            _ => panic!("no manifest in {folder}"),
        }
    }

    fn manifest_text(&self, folder: &str) -> String {
        fs::read_to_string(self.folder(folder).join(MANIFEST_NAME)).unwrap()
    }
}

fn exts() -> Vec<String> {
    ["st", "msa", "m3u"].map(str::to_owned).to_vec()
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn contents(media: &PreparedMedia) -> Vec<Vec<u8>> {
    media.images.iter().map(|p| fs::read(p).unwrap()).collect()
}

fn is_busy(result: &Result<PreparedMedia, RuntimeError>) -> bool {
    matches!(result, Err(RuntimeError::WorkingCopiesInUse { game }) if game == "Game")
}

/// The line 8.0 wrote for a copy (first format).
fn v1_line(copy: &str, entry: &str, source: &Path) -> String {
    let meta = fs::metadata(source).unwrap();
    let mtime = meta
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let crc = crc32fast::hash(&fs::read(source).unwrap());
    let path = fs::canonicalize(source).unwrap();
    format!(
        "set\t{copy}\t{entry}\t{}\t{mtime}\t{crc:08x}\t{}\n",
        meta.len(),
        path.display()
    )
}

#[test]
fn folders_of_zips_and_plain_images_are_those_of_the_8_0() {
    let bench = Bench::new();
    let zip = bench.archive(Kind::Zip, "z", GAME);
    let plain = bench.rom("p", "Plain.st", b"plain");
    let media = bench
        .launch_as("Game", &[zip.clone(), plain.clone()])
        .unwrap()
        .0;
    let folder = bench.folder("Game.disks");
    assert_eq!(media.work_dir.as_deref(), Some(folder.as_path()));
    assert_eq!(
        bench.manifest_text("Game.disks"),
        format!(
            "emu-rust working copies 1\n{}{}{}",
            v1_line("Game A.st", "Game A.st", &zip),
            v1_line("Game B.st", "Game B.st", &zip),
            v1_line("Plain.st", "", &plain)
        )
    );
    assert_eq!(
        names(&folder),
        [
            MANIFEST_NAME,
            "Game A.st",
            "Game B.st",
            "Game.m3u",
            "Plain.st"
        ]
    );
    assert_eq!(media.content, folder.join("Game.m3u"));
    assert_eq!(
        fs::read(&media.content).unwrap(),
        b"Game A.st\nGame B.st\nPlain.st\n"
    );
    assert_eq!(bench.listed(), ["Game.disks"]);
}

#[test]
fn disks_of_a_7z_are_extracted_once_and_keep_what_is_written() {
    let bench = Bench::new();
    let archive = bench.archive(Kind::SevenZ, "a", GAME);
    let seen = RefCell::new(Vec::new());
    let progress = |p: crate::PrepareProgress<'_>| {
        assert!(bench.gate.try_lock().is_err(), "gate held");
        seen.borrow_mut()
            .push((p.done, p.total, p.entry.to_owned()));
    };
    let means = Means {
        progress: &progress,
        ..bench.means()
    };
    let (media, locks) = bench
        .launch_with("Game", std::slice::from_ref(&archive), &means)
        .unwrap();
    assert!(!locks.is_empty());
    assert_eq!(contents(&media), [b"disk a", b"disk b"], "logical order");
    assert_eq!(fs::read(&media.content).unwrap(), b"Game A.st\nGame B.st\n");
    let seen = seen.into_inner();
    // One pass: every byte counted once although both entries are in one block.
    assert_eq!(seen.last().map(|(d, t, _)| (*d, *t)), Some((12, 12)));
    assert!(seen.is_sorted_by_key(|(done, ..)| *done));
    let manifest = bench.manifest("Game.disks");
    let folder = manifest.seven_zip.as_ref().unwrap();
    assert_eq!(folder.game, "Game");
    assert!(folder.last_used > 1_700_000_000);
    let marks: Vec<_> = manifest
        .entries
        .iter()
        .map(|e| e.seven_zip.map(|z| (z.size, z.crc32)))
        .collect();
    assert_eq!(
        marks,
        [
            Some((6, crc32fast::hash(b"disk a"))),
            Some((6, crc32fast::hash(b"disk b")))
        ]
    );
    assert_eq!(
        names(&bench.tmp),
        [""; 0],
        "nothing in the temporary folder"
    );

    fs::write(&media.images[1], b"SAVED!").unwrap();
    drop(locks);
    // The last use is recorded again.
    let old = Manifest {
        seven_zip: Some(SevenZipFolder {
            game: "Game".into(),
            last_used: 5,
        }),
        ..manifest
    };
    workcopy::write(&bench.folder("Game.disks"), &old).unwrap();
    let again = bench.launch(&archive).unwrap();
    assert_eq!(contents(&again), [b"disk a", b"SAVED!"]);
    assert_eq!(again.notice, None);
    let manifest = bench.manifest("Game.disks");
    assert!(manifest.seven_zip.unwrap().last_used > 1_700_000_000);
}

#[test]
fn a_missing_crc_is_computed_and_a_wrong_one_leaves_nothing() {
    let bench = Bench::new();
    let good = support::missing_crc("a.st", b"content").build();
    let bad = support::wrong_crc("a.st", b"content").build();
    let bad = bench.rom("b", "Game.7z", &bad);
    assert!(matches!(
        bench.launch(&bad),
        Err(RuntimeError::Extraction { archive, .. }) if archive == "Game.7z"
    ));
    assert_eq!(bench.listed(), [""; 0]);
    bench.launch(&bench.rom("g", "Game.7z", &good)).unwrap();
    let mark = bench.manifest("Game.disks").entries[0].seven_zip.unwrap();
    assert_eq!((mark.size, mark.crc32), (7, crc32fast::hash(b"content")));
}

#[test]
fn only_a_new_folder_of_7z_files_gets_the_second_format() {
    let bench = Bench::new();
    let archive = bench.archive(Kind::SevenZ, "a", OTHER);
    let extra = bench.archive(Kind::SevenZ, "extra", &[("Extra.st", b"extra")]);
    let plain = bench.rom("p", "Plain.st", b"plain");
    // Mixed set.
    bench.launch_as("Mixed", &[archive.clone(), plain]).unwrap();
    assert_eq!(bench.manifest("Mixed.disks").seven_zip, None);
    // A disk added from the menu, from a `.7z` too.
    bench.launch(&archive).unwrap();
    assert!(bench.manifest("Game.disks").seven_zip.is_some());
    let added = bench.add(&bench.folder("Game.disks"), &extra).unwrap();
    assert_eq!(fs::read(&added).unwrap(), b"extra");
    let text = bench.manifest_text("Game.disks");
    assert!(
        text.starts_with("emu-rust working copies 1\nset\t"),
        "{text}"
    );
    // Added again: the same copy.
    assert_eq!(
        bench.add(&bench.folder("Game.disks"), &extra).unwrap(),
        added
    );
    bench.launch(&archive).unwrap();
    assert_eq!(bench.manifest_text("Game.disks"), text);
    // Never promoted, even once every entry comes from a `.7z` again.
    let mut manifest = bench.manifest("Game.disks");
    manifest.entries.truncate(1);
    workcopy::write(&bench.folder("Game.disks"), &manifest).unwrap();
    fs::remove_file(bench.folder("Game.disks").join("Other.st")).unwrap();
    assert_eq!(contents(&bench.launch(&archive).unwrap()), [b"other game"]);
    assert_eq!(bench.manifest("Game.disks").seven_zip, None);
}

/// The 8.0 copied a `.7z` as it was, for a core that reads them: the images go to a new folder, the old one stays.
#[test]
fn a_7z_copied_whole_by_the_8_0_is_kept_beside() {
    let bench = Bench::new();
    let archive = bench.archive(Kind::SevenZ, "a", OTHER);
    let old = bench.folder("Game.disks");
    fs::create_dir(&old).unwrap();
    fs::copy(&archive, old.join("Game.7z")).unwrap();
    let manifest = format!(
        "emu-rust working copies 1\n{}",
        v1_line("Game.7z", "", &archive)
    );
    fs::write(old.join(MANIFEST_NAME), &manifest).unwrap();
    let media = bench.launch(&archive).unwrap();
    assert_eq!(contents(&media), [b"other game"]);
    assert_eq!(media.work_dir, Some(bench.folder("Game (2).disks")));
    assert_eq!(
        media.notice,
        Some(WorkDirNotice::SourceChanged {
            previous: old.clone()
        })
    );
    assert_eq!(bench.manifest_text("Game.disks"), manifest);
    assert_eq!(names(&old), [MANIFEST_NAME, "Game.7z"]);
    let again = bench.launch(&archive).unwrap();
    assert_eq!((again.work_dir, again.notice), (media.work_dir, None));
}

/// The kinds have nothing in common (folders, locks, step counters): tried side by side, they wait for the disk
/// together.
/// The name of each thread says in every failure which kind it was.
fn each_kind_at_once(test: impl Fn(Kind) + Sync) {
    std::thread::scope(|scope| {
        for kind in KINDS {
            let test = &test;
            std::thread::Builder::new()
                .name(format!("{kind:?}"))
                .spawn_scoped(scope, move || test(kind))
                .unwrap();
        }
    });
}

/// Kills `action` at each of its steps in turn, in a new folder of saves each time; `check` then looks at what is left.
fn at_every_step<S>(
    prepare: impl Fn(&Bench) -> S,
    action: impl Fn(&Bench, &S),
    check: impl Fn(&Bench, &S, &str),
) {
    let mut at = 1;
    loop {
        let bench = Bench::new();
        let state = prepare(&bench);
        let (finished, steps) = stopped_at(at, || action(&bench, &state));
        let context = format!("stopped at {at} of {steps}");
        bench.assert_no_folder_without_manifest(&context);
        check(&bench, &state, &context);
        if finished.is_some() {
            assert!(at > 3, "{at} steps only");
            return;
        }
        at += 1;
    }
}

#[test]
fn a_creation_killed_at_any_step_hides_no_progress() {
    each_kind_at_once(|kind| {
        at_every_step(
            |bench| {
                (
                    bench.second_with_progress(kind),
                    bench.archive(kind, "game", GAME),
                )
            },
            |bench, (_, game)| {
                bench.launch(game).unwrap();
            },
            |bench, (second, game), context| {
                let context = format!("{kind:?} {context}");
                bench.assert_second_kept(second, &context);
                let media = bench.launch(game).unwrap();
                assert_eq!(
                    media.work_dir,
                    Some(bench.folder("Game.disks")),
                    "{context}"
                );
                assert_eq!(contents(&media), [b"disk a", b"disk b"], "{context}");
                assert_eq!(
                    bench.listed(),
                    ["Game (2).disks", "Game.disks"],
                    "{context}"
                );
            },
        );
    });
}

#[test]
fn a_missing_copy_is_made_again_whatever_step_it_is_killed_at() {
    each_kind_at_once(|kind| {
        at_every_step(
            |bench| {
                let second = bench.second_with_progress(kind);
                let game = bench.archive(kind, "game", GAME);
                let media = bench.launch(&game).unwrap();
                fs::write(&media.images[0], b"SAVED!").unwrap();
                fs::remove_file(&media.images[1]).unwrap();
                (second, game)
            },
            |bench, (_, game)| {
                bench.launch(game).unwrap();
            },
            |bench, (second, game), context| {
                let context = format!("{kind:?} {context}");
                bench.assert_second_kept(second, &context);
                let media = bench.launch(game).unwrap();
                assert_eq!(
                    media.work_dir,
                    Some(bench.folder("Game.disks")),
                    "{context}"
                );
                assert_eq!(contents(&media), [b"SAVED!", b"disk b"], "{context}");
                assert_eq!(
                    bench.manifest("Game.disks").seven_zip.is_some(),
                    kind == Kind::SevenZ
                );
            },
        );
    });
}

#[test]
fn a_reset_killed_at_any_step_hides_no_progress() {
    each_kind_at_once(|kind| {
        at_every_step(
            |bench| {
                let second = bench.second_with_progress(kind);
                let game = bench.archive(kind, "game", GAME);
                bench.launch(&game).unwrap();
                (second, game)
            },
            |bench, _| {
                assert!(reset_work_dir(&bench.saves(), &bench.folder("Game.disks"), &[]).unwrap());
            },
            |bench, (second, game), context| {
                let context = format!("{kind:?} {context}");
                bench.assert_second_kept(second, &context);
                reset_work_dir(&bench.saves(), &bench.folder("Game.disks"), &[]).unwrap();
                assert_eq!(bench.listed(), ["Game (2).disks"], "{context}");
                assert_eq!(
                    contents(&bench.launch(game).unwrap()),
                    [b"disk a", b"disk b"]
                );
            },
        );
    });
}

/// Otherwise they would pass for those of the new copies, made at the same path.
#[test]
fn states_of_before_are_refused_as_soon_as_a_reset_deletes_the_copies() {
    at_every_step(
        |bench| {
            let folder = bench.folder("Game.disks");
            let game = bench.archive(Kind::SevenZ, "game", GAME);
            // The second time, there is a mark to replace.
            bench.launch(&game).unwrap();
            assert!(reset_work_dir(&bench.saves(), &folder, &[]).unwrap());
            bench.launch(&game).unwrap();
            WorkNote::of(&folder)
        },
        |bench, _| {
            assert!(reset_work_dir(&bench.saves(), &bench.folder("Game.disks"), &[]).unwrap());
        },
        |bench, before, context| {
            let folder = bench.folder("Game.disks");
            if !folder.exists() {
                assert_ne!(WorkNote::of(&folder), *before, "{context}");
            }
            assert!(work_note::designates(before.as_str(), &folder));
            assert!(work_note::designates(
                WorkNote::of(&folder).as_str(),
                &folder
            ));
        },
    );
}

#[test]
fn a_refused_reset_keeps_the_states_good() {
    let bench = Bench::new();
    let game = bench.archive(Kind::Zip, "game", GAME);
    let folder = bench.folder("Game.disks");
    bench.launch(&game).unwrap();
    let mark = bench.folder(&work_lock::reset_mark_name("Game.disks"));
    for reset_before in [false, true] {
        if reset_before {
            assert!(reset_work_dir(&bench.saves(), &folder, &[]).unwrap());
            bench.launch(&game).unwrap();
        }
        let note = WorkNote::of(&folder);
        assert_eq!(mark.is_file(), reset_before);
        REFUSED_RENAMES.set(1);
        assert!(reset_work_dir(&bench.saves(), &folder, &[]).is_err());
        assert_eq!(WorkNote::of(&folder), note);
        assert_eq!(mark.is_file(), reset_before);
    }
    // No mark can be written: nothing is deleted.
    fs::remove_file(&mark).unwrap();
    fs::create_dir(&mark).unwrap();
    assert!(reset_work_dir(&bench.saves(), &folder, &[]).is_err());
    assert_eq!(names(&folder).len(), 4);
    // Unreadable: no note is ever the same again.
    assert_ne!(WorkNote::of(&folder), WorkNote::of(&folder));
}

/// Putting nothing back in its place would make the states of before the first reset good again.
#[test]
fn a_mark_that_cannot_be_read_is_not_taken_for_none() {
    let bench = Bench::new();
    let game = bench.archive(Kind::Zip, "game", GAME);
    let folder = bench.folder("Game.disks");
    bench.launch(&game).unwrap();
    let first = WorkNote::of(&folder);
    assert!(reset_work_dir(&bench.saves(), &folder, &[]).unwrap());
    bench.launch(&game).unwrap();
    let mark = bench.folder(&work_lock::reset_mark_name("Game.disks"));
    fs::write(&mark, [b'x'; 1000]).unwrap();
    REFUSED_RENAMES.set(1);
    assert!(reset_work_dir(&bench.saves(), &folder, &[]).is_err());
    assert!(mark.is_file());
    assert_ne!(WorkNote::of(&folder), first);
}

#[test]
fn cancelling_leaves_what_was_there() {
    for missing in [false, true] {
        let mut at = 1;
        loop {
            let bench = Bench::new();
            let second = bench.second_with_progress(Kind::SevenZ);
            let game = bench.archive(Kind::SevenZ, "game", GAME);
            if missing {
                let media = bench.launch(&game).unwrap();
                fs::write(&media.images[0], b"SAVED!").unwrap();
                fs::remove_file(&media.images[1]).unwrap();
            }
            let before: Vec<_> = bench
                .listed()
                .iter()
                .map(|n| names(&bench.folder(n)))
                .collect();
            test_point::COUNT.set(0);
            test_point::CANCEL_AT.set(at);
            let result = bench.launch(&game);
            test_point::CANCEL_AT.set(0);
            bench.cancel.store(false, Ordering::Relaxed);
            let cancelled = match result {
                Ok(_) => false,
                Err(e) => {
                    assert!(e.is_cancelled(), "{e}");
                    let after: Vec<_> = bench
                        .listed()
                        .iter()
                        .map(|n| names(&bench.folder(n)))
                        .collect();
                    assert_eq!(after, before, "cancelled at {at}");
                    true
                }
            };
            bench.assert_second_kept(&second, "cancelled");
            if !cancelled {
                assert!(at > 3, "{at}");
                break;
            }
            at += 1;
        }
    }
}

#[test]
fn a_refused_renaming_is_tried_again_then_leaves_nothing() {
    for kind in KINDS {
        let bench = Bench::new();
        let second = bench.second_with_progress(kind);
        let game = bench.archive(kind, "game", GAME);
        REFUSED_RENAMES.set(RENAME_TRIES);
        SKIPPED_PAUSES.set(Duration::ZERO);
        assert!(matches!(bench.launch(&game), Err(RuntimeError::Io { .. })));
        assert_eq!(SKIPPED_PAUSES.get(), RENAME_PAUSE * (RENAME_TRIES - 1));
        assert_eq!(bench.listed(), ["Game (2).disks"]);
        REFUSED_RENAMES.set(2);
        bench.launch(&game).unwrap();
        bench.assert_second_kept(&second, "renamed");
        // A reset touches nothing.
        let before = names(&bench.folder("Game.disks"));
        REFUSED_RENAMES.set(1);
        assert!(reset_work_dir(&bench.saves(), &bench.folder("Game.disks"), &[]).is_err());
        REFUSED_RENAMES.set(0);
        assert_eq!(names(&bench.folder("Game.disks")), before);
    }
}

#[test]
fn a_name_taken_meanwhile_is_not_replaced() {
    let bench = Bench::new();
    let hidden = bench.folder(".Game.new-1");
    fs::create_dir(&hidden).unwrap();
    fs::create_dir(bench.folder("Game.disks")).unwrap();
    fs::write(bench.folder("Game (2).disks"), b"a file").unwrap();
    let (dir, n) = place(&hidden, &bench.saves(), "Game", 64).unwrap().unwrap();
    assert_eq!((dir, n), (bench.folder("Game (3).disks"), 3));
}

#[test]
fn two_windows_share_complete_copies() {
    for kind in KINDS {
        let bench = Bench::new();
        let game = bench.archive(kind, "game", GAME);
        let (media, first) = bench
            .launch_as("Game", std::slice::from_ref(&game))
            .unwrap();
        let manifest = bench.manifest_text("Game.disks");
        let (again, second) = bench
            .launch_as("Game", std::slice::from_ref(&game))
            .unwrap();
        assert_eq!(again, media);
        assert_eq!(bench.manifest_text("Game.disks"), manifest);
        // Something to write: not under the feet of the others.
        fs::remove_file(&media.images[1]).unwrap();
        assert!(is_busy(&bench.launch(&game)));
        // Refused for good, the lock being held by this thread: no need to wait as long as the window does.
        PATIENCE.set(Some(Duration::from_millis(250)));
        assert!(matches!(
            reset_work_dir(&bench.saves(), &bench.folder("Game.disks"), &[]),
            Err(RuntimeError::WorkingCopiesInUse { .. })
        ));
        PATIENCE.set(None);
        drop(first);
        assert!(is_busy(&bench.launch(&game)));
        drop(second);
        assert_eq!(
            contents(&bench.launch(&game).unwrap()),
            [b"disk a", b"disk b"]
        );
        assert!(reset_work_dir(&bench.saves(), &bench.folder("Game.disks"), &[]).unwrap());
    }
}

#[test]
fn a_window_waits_for_the_one_preparing() {
    for kind in KINDS {
        let mut bench = Bench::new();
        let game = bench.archive(kind, "game", GAME);
        let making = bench.hold("Game", Mode::Exclusive);
        let start = Instant::now();
        let result = bench.launch(&game);
        assert!(is_busy(&result), "{result:?}");
        assert!(start.elapsed() >= bench.wait);
        assert!(!result.unwrap_err().to_string().contains("saves"));
        assert_eq!(bench.listed(), [""; 0]);
        bench.wait = Duration::from_secs(30);
        std::thread::scope(|scope| {
            // One gives up while the other one works.
            let waiting = scope.spawn(|| bench.launch(&game).map(drop));
            std::thread::sleep(Duration::from_millis(150));
            bench.cancel.store(true, Ordering::Relaxed);
            assert!(waiting.join().unwrap().unwrap_err().is_cancelled());
            bench.cancel.store(false, Ordering::Relaxed);
            // Then waits until it is done.
            let waiting = scope.spawn(|| bench.launch(&game).map(|m| contents(&m)));
            std::thread::sleep(Duration::from_millis(150));
            assert!(!waiting.is_finished());
            drop(making);
            assert_eq!(waiting.join().unwrap().unwrap(), [b"disk a", b"disk b"]);
        });
    }
}

#[test]
fn a_game_named_like_a_second_folder_has_its_own_lock() {
    let bench = Bench::new();
    let second = bench.second_with_progress(Kind::SevenZ);
    let game = bench.archive(Kind::SevenZ, "named", GAME);
    let lock = bench.hold("Game", Mode::Shared);
    // « Game (2) » finds its first folder taken by « Game », and does not wait for it.
    let (media, _locks) = bench.launch_as("Game (2)", &[game]).unwrap();
    assert_eq!(media.work_dir, Some(bench.folder("Game (2) (2).disks")));
    drop(lock);
    bench.assert_second_kept(&second, "named");
}

/// The registry of names was lost: the folder is still found by its content, under the lock it was made with.
#[test]
fn a_folder_made_for_another_name_is_used_with_its_own_lock() {
    let bench = Bench::new();
    let second = bench.second_with_progress(Kind::SevenZ);
    let launch = || bench.launch_as("Game (2)", std::slice::from_ref(&second));
    let owner = bench.hold("Game", Mode::Exclusive);
    assert!(matches!(
        launch(),
        Err(RuntimeError::WorkingCopiesInUse { .. })
    ));
    drop(owner);
    let (media, locks) = launch().unwrap();
    assert_eq!(media.work_dir, Some(bench.folder("Game (2).disks")));
    assert_eq!(fs::read(&media.images[0]).unwrap(), b"progress!!");
    let folder = bench.manifest("Game (2).disks").seven_zip.unwrap();
    assert_eq!(folder.game, "Game", "the lock does not change");
    // Both names are held.
    for game in ["Game", "Game (2)"] {
        assert!(matches!(
            GameLocks::try_acquire(&bench.saves(), &[game.to_owned()], Mode::Exclusive),
            Attempt::Busy
        ));
    }
    drop(locks);
    let owner = bench.hold("Game", Mode::Shared);
    let reset = || reset_work_dir(&bench.saves(), &bench.folder("Game (2).disks"), &[]);
    // Refused for good, as above.
    PATIENCE.set(Some(Duration::from_millis(250)));
    assert!(matches!(
        reset(),
        Err(RuntimeError::WorkingCopiesInUse { .. })
    ));
    PATIENCE.set(None);
    drop(owner);
    assert!(reset().unwrap());
}

/// A folder in place of the lock file: no lock possible, on every system.
fn without_lock(bench: &Bench) {
    let lock = work_lock::lock_path(&bench.saves(), "Game");
    if lock.is_file() {
        fs::remove_file(&lock).unwrap();
    }
    fs::create_dir(lock).unwrap();
}

#[test]
fn without_a_lock_the_first_format_works_as_before() {
    let bench = Bench::new();
    without_lock(&bench);
    let leftover = bench.folder(".Game.new-1");
    fs::create_dir(&leftover).unwrap();
    let game = bench.archive(Kind::Zip, "game", GAME);
    let (media, locks) = bench
        .launch_as("Game", std::slice::from_ref(&game))
        .unwrap();
    assert!(locks.is_empty() && !media.unprotected);
    fs::write(&media.images[0], b"SAVED!").unwrap();
    fs::remove_file(&media.images[1]).unwrap();
    assert_eq!(
        contents(&bench.launch(&game).unwrap()),
        [b"SAVED!", b"disk b"]
    );
    assert!(leftover.exists(), "maybe being made by another window");
    assert!(reset_work_dir(&bench.saves(), &bench.folder("Game.disks"), &[]).unwrap());
}

#[test]
fn without_a_lock_a_7z_is_refused_or_played_from_a_temporary_folder() {
    let mut bench = Bench::new();
    let game = bench.archive(Kind::SevenZ, "game", GAME);
    without_lock(&bench);
    assert!(matches!(
        bench.launch(&game),
        Err(RuntimeError::UnprotectedCopy)
    ));
    assert_eq!(bench.listed(), [""; 0]);
    fs::remove_dir(work_lock::lock_path(&bench.saves(), "Game")).unwrap();
    let media = bench.launch(&game).unwrap();
    fs::write(&media.images[0], b"SAVED!").unwrap();
    without_lock(&bench);
    assert!(matches!(
        bench.launch(&game),
        Err(RuntimeError::UnprotectedSavedCopy)
    ));
    assert!(reset_work_dir(&bench.saves(), &bench.folder("Game.disks"), &[]).is_err());
    let manifest = bench.manifest_text("Game.disks");
    bench.unprotected = UnprotectedCopy::UseTemporary;
    let (temporary, locks) = bench
        .launch_as("Game", std::slice::from_ref(&game))
        .unwrap();
    assert!(locks.is_empty() && temporary.unprotected);
    assert_eq!(temporary.work_dir, None);
    let dir = temporary.temp_dir().unwrap().to_path_buf();
    assert!(dir.starts_with(&bench.tmp));
    assert!(
        temporary
            .images
            .iter()
            .chain([&temporary.content])
            .all(|p| p.starts_with(&dir))
    );
    assert_eq!(contents(&temporary), [b"disk a", b"disk b"]);
    drop(temporary);
    assert_eq!(names(&bench.tmp), [""; 0]);
    assert_eq!(bench.manifest_text("Game.disks"), manifest);
    assert_eq!(fs::read(&media.images[0]).unwrap(), b"SAVED!");
}

#[test]
fn leftovers_go_only_when_they_are_ours() {
    let bench = Bench::new();
    let game = bench.archive(Kind::Zip, "game", GAME);
    let make = |name: &str| {
        let dir = bench.folder(name);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a.st"), b"half a cop").unwrap();
        dir
    };
    make(".Game.new-1");
    make(".Game.new-1-2");
    let strange = make(".Game.new-3");
    fs::create_dir(strange.join("folder")).unwrap();
    make(".Game (2).new-4");
    make(".Other.new-5");
    make(".Game.disks.evicted-6-0");
    bench.launch(&game).unwrap();
    assert_eq!(
        bench.listed(),
        [
            ".Game (2).new-4",
            ".Game.disks.evicted-6-0",
            ".Game.new-3",
            ".Other.new-5",
            "Game.disks"
        ]
    );
    assert_eq!(names(&strange), ["a.st", "folder"]);
    // What a reset could not finish is finished by the next one.
    assert!(!reset_work_dir(&bench.saves(), &bench.folder("None.disks"), &[]).unwrap());
    assert!(
        !bench
            .listed()
            .contains(&".Game.disks.evicted-6-0".to_owned())
    );
}

#[cfg(unix)]
#[test]
fn a_reset_removes_links_themselves() {
    let bench = Bench::new();
    let game = bench.archive(Kind::Zip, "game", GAME);
    let media = bench.launch(&game).unwrap();
    let outside = bench.root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep.st"), b"keep").unwrap();
    let work = media.work_dir.unwrap();
    std::os::unix::fs::symlink(&outside, work.join("link")).unwrap();
    std::os::unix::fs::symlink(outside.join("keep.st"), work.join("link.st")).unwrap();
    assert!(reset_work_dir(&bench.saves(), &work, &[]).unwrap());
    assert_eq!(bench.listed(), [""; 0]);
    assert_eq!(names(&outside), ["keep.st"]);
}

/// A session without disks of its own (`File`, `NoGame`) makes its folder the same way.
#[test]
fn a_disk_added_alone_makes_a_folder_and_takes_its_lock() {
    at_every_step(
        |bench| {
            let second = bench.second_with_progress(Kind::Zip);
            (
                second,
                bench.archive(Kind::SevenZ, "extra", &[("Extra.st", b"extra")]),
            )
        },
        |bench, (_, extra)| {
            let mut locks = GameLocks::default();
            let copy = bench
                .added(extra, |a| a.copy_alone(&bench.saves(), "Game", &mut locks))
                .unwrap();
            assert_eq!(copy, bench.folder("Game.disks").join("Extra.st"));
            assert!(!locks.is_empty());
            assert_eq!(bench.manifest("Game.disks").seven_zip, None);
        },
        |bench, (second, extra), context| {
            bench.assert_second_kept(second, context);
            let mut locks = GameLocks::default();
            let copy = bench
                .added(extra, |a| a.copy_alone(&bench.saves(), "Game", &mut locks))
                .unwrap();
            assert_eq!(fs::read(copy).unwrap(), b"extra");
            assert!(!locks.is_empty());
        },
    );
}

#[test]
fn a_disk_added_while_another_7z_is_decoded_is_refused_without_a_trace() {
    let bench = Bench::new();
    let game = bench.archive(Kind::SevenZ, "game", OTHER);
    let (_, _locks) = bench.launch_as("Game", &[game]).unwrap();
    let before = bench.manifest_text("Game.disks");
    let files = names(&bench.folder("Game.disks"));
    let extra = bench.archive(Kind::SevenZ, "extra", &[("Extra.st", b"extra")]);
    let held = bench.gate.lock().unwrap();
    let result = bench.add(&bench.folder("Game.disks"), &extra);
    assert!(matches!(
        result,
        Err(RuntimeError::Extraction {
            source: ArchiveError::Busy,
            ..
        })
    ));
    drop(held);
    assert_eq!(bench.manifest_text("Game.disks"), before);
    assert_eq!(names(&bench.folder("Game.disks")), files);
}

/// Copies all lost, but another folder still holds something of this set.
#[test]
fn an_emptied_folder_does_not_hide_the_progress_of_the_next_one() {
    let bench = Bench::new();
    let first = bench.rom("1", "Game.st", b"first");
    let second = bench.rom("2", "Game.st", b"second");
    let lost = bench.launch(&first).unwrap();
    let kept = bench.launch(&second).unwrap();
    fs::write(&kept.images[0], b"progress").unwrap();
    fs::remove_file(&lost.images[0]).unwrap();
    // Copied elsewhere: neither the path nor the date is the recorded one.
    let moved = bench.rom("3", "Game.st", b"second");
    let media = bench.launch(&moved).unwrap();
    assert_eq!(media.work_dir, kept.work_dir);
    assert_eq!(contents(&media), [b"progress"]);
}

#[test]
fn the_exact_steps_are_counted() {
    // Guards the tests above: without steps they would prove nothing.
    let bench = Bench::new();
    let game = bench.archive(Kind::SevenZ, "game", GAME);
    let calls = Cell::new(0);
    let (_, steps) = stopped_at(0, || {
        calls.set(calls.get() + 1);
        bench.launch(&game).unwrap();
    });
    assert_eq!(calls.get(), 1);
    assert!(steps >= 12, "{steps}");
}

#[test]
fn a_failed_completion_takes_back_only_its_own_copies() {
    let bench = Bench::new();
    let files: Files<'_> = &[("A.st", b"a"), ("B.st", b"b"), ("C.st", b"c")];
    let game = bench.archive(Kind::SevenZ, "game", files);
    let media = bench.launch(&game).unwrap();
    fs::write(&media.images[0], b"SAVED!").unwrap();
    for lost in &media.images[1..] {
        fs::remove_file(lost).unwrap();
    }
    let (before, manifest) = (
        names(&bench.folder("Game.disks")),
        bench.manifest_text("Game.disks"),
    );
    // The disk is full at the second copy.
    test_point::WRITES.set(0);
    test_point::WRITE_ERROR.set(Some(io::ErrorKind::StorageFull));
    let result = bench.launch(&game);
    test_point::WRITE_ERROR.set(None);
    assert!(matches!(
        result,
        Err(RuntimeError::Extraction {
            source: ArchiveError::DiskFull,
            ..
        })
    ));
    assert_eq!(names(&bench.folder("Game.disks")), before);
    assert_eq!(bench.manifest_text("Game.disks"), manifest);
    assert_eq!(
        contents(&bench.launch(&game).unwrap()),
        [&b"SAVED!"[..], b"b", b"c"]
    );
}

// ---- archives that cannot be read for now ---------------------------------------------------------------------

/// Like puae: it reads `.7z` itself, so an archive that is not opened may be handed over whole.
fn reads_7z() -> Bench {
    let mut bench = Bench::new();
    bench.exts.push("7z".into());
    bench
}

#[test]
fn disks_of_a_7z_are_extracted_for_a_core_that_reads_it() {
    let bench = reads_7z();
    let game = bench.archive(Kind::SevenZ, "game", GAME);
    let media = bench.launch(&game).unwrap();
    assert_eq!(contents(&media), [b"disk a", b"disk b"]);
    fs::write(&media.images[1], b"SAVED!").unwrap();
    assert_eq!(
        contents(&bench.launch(&game).unwrap()),
        [b"disk a", b"SAVED!"]
    );
}

/// A slow disk, for instance: the whole archive in new copies would hide the progress.
#[test]
fn a_list_too_long_to_read_stops_the_launch() {
    let bench = reads_7z();
    let game = bench.archive(Kind::SevenZ, "game", OTHER);
    let too_long = || {
        test_point::LIST_TIME.set(Duration::ZERO);
        let result = bench.launch(&game);
        test_point::LIST_TIME.set(crate::MAX_7Z_LIST_TIME);
        assert!(
            matches!(
                result,
                Err(RuntimeError::Extraction {
                    source: ArchiveError::ListTooLong,
                    ..
                })
            ),
            "{result:?}"
        );
    };
    too_long();
    assert_eq!(bench.listed(), [""; 0]);
    let media = bench.launch(&game).unwrap();
    fs::write(&media.images[0], b"progress!!").unwrap();
    too_long();
    assert_eq!(bench.listed(), ["Game.disks"]);
    assert_eq!(contents(&bench.launch(&game).unwrap()), [b"progress!!"]);
}

/// Damaged since its disks were extracted: not handed over whole, the progress would seem lost.
#[test]
fn an_archive_whose_disks_were_extracted_is_never_copied_whole() {
    let bench = reads_7z();
    let game = bench.archive(Kind::SevenZ, "game", OTHER);
    let media = bench.launch(&game).unwrap();
    fs::write(&media.images[0], b"progress!!").unwrap();
    let good = fs::read(&game).unwrap();
    fs::write(&game, support::truncated(&good, good.len() - 4)).unwrap();
    let is_corrupt = |result: Result<(), RuntimeError>| {
        matches!(
            result,
            Err(RuntimeError::Extraction {
                source: ArchiveError::Corrupt,
                ..
            })
        )
    };
    assert!(is_corrupt(bench.launch(&game).map(drop)));
    assert_eq!(bench.listed(), ["Game.disks"]);
    // One never seen is the business of the core, as before.
    let other = bench.rom("other", "Other.7z", b"7z of a kind only the core knows");
    let media = bench.launch_as("Other", &[other]).unwrap().0;
    assert_eq!(media.images, [bench.folder("Other.disks").join("Other.7z")]);

    // The same for a disk added from the menu.
    let folder = bench.folder("Other.disks");
    let extra = bench.archive(Kind::SevenZ, "extra", &[("Extra.st", b"extra")]);
    bench.add(&folder, &extra).unwrap();
    let good = fs::read(&extra).unwrap();
    fs::write(&extra, support::truncated(&good, good.len() - 4)).unwrap();
    let before = names(&folder);
    assert!(is_corrupt(bench.add(&folder, &extra).map(drop)));
    assert_eq!(names(&folder), before);
}

// ---- names of the copies --------------------------------------------------------------------------------------

#[test]
fn a_disk_added_again_after_its_copy_was_deleted_keeps_the_manifest_readable() {
    let bench = Bench::new();
    let game = bench.archive(Kind::SevenZ, "game", OTHER);
    let media = bench.launch(&game).unwrap();
    fs::write(&media.images[0], b"progress!!").unwrap();
    let folder = bench.folder("Game.disks");
    let extra = bench.rom("extra", "Extra.st", b"extra");
    let copy = bench.add(&folder, &extra).unwrap();
    fs::remove_file(&copy).unwrap();
    assert_eq!(bench.add(&folder, &extra).unwrap(), copy);
    assert_eq!(fs::read(&copy).unwrap(), b"extra");
    let manifest = bench.manifest("Game.disks");
    let copies: Vec<_> = manifest.entries.iter().map(|e| e.copy.as_str()).collect();
    assert_eq!(copies, ["Other.st", "Extra.st"]);
    assert_eq!(contents(&bench.launch(&game).unwrap()), [b"progress!!"]);
}

/// The name of a lost copy of the set stays its own: the next launch makes it again.
#[test]
fn an_added_disk_does_not_take_the_name_of_a_lost_copy() {
    let bench = Bench::new();
    let game = bench.archive(Kind::Zip, "game", GAME);
    let media = bench.launch(&game).unwrap();
    fs::remove_file(&media.images[0]).unwrap();
    let same_name = bench.rom("extra", "game a.st", b"extra");
    let folder = bench.folder("Game.disks");
    let copy = bench.add(&folder, &same_name).unwrap();
    assert_ne!(copy.file_name().unwrap().to_ascii_lowercase(), "game a.st");
    assert_eq!(
        contents(&bench.launch(&game).unwrap()),
        [b"disk a", b"disk b"]
    );
    assert_eq!(fs::read(&copy).unwrap(), b"extra");
}

#[test]
fn a_date_of_use_that_cannot_be_written_does_not_stop_the_launch() {
    let bench = Bench::new();
    let game = bench.archive(Kind::SevenZ, "game", GAME);
    bench.launch(&game).unwrap();
    let folder = bench.folder("Game.disks");
    let text = bench.manifest_text("Game.disks");
    let used = bench.manifest("Game.disks").seven_zip.unwrap().last_used;
    let old = text.replacen(&used.to_string(), "12", 1);
    fs::write(folder.join(MANIFEST_NAME), &old).unwrap();
    // No temporary file can be written, on any system.
    let tmp = folder.join(format!("{MANIFEST_NAME}.tmp-{}", std::process::id()));
    let tmp = tmp.with_file_name(format!(".{}", tmp.file_name().unwrap().to_str().unwrap()));
    fs::create_dir(&tmp).unwrap();
    assert_eq!(
        contents(&bench.launch(&game).unwrap()),
        [b"disk a", b"disk b"]
    );
    assert_eq!(bench.manifest_text("Game.disks"), old);
    // Anything else to record is still an error.
    fs::remove_file(folder.join("Game B.st")).unwrap();
    fs::write(
        folder.join(MANIFEST_NAME),
        old.replace("Game B.st", "Lost.st"),
    )
    .unwrap();
    assert!(bench.launch(&game).is_err());
}

// ---- another process between the exclusive lock and the shared one -------------------------------------------

#[test]
fn a_folder_deleted_between_the_two_locks_is_made_again() {
    for kind in KINDS {
        let mut bench = Bench::new();
        // The second round must not depend on how long the first one took.
        bench.wait = Duration::from_secs(30);
        let game = bench.archive(kind, "game", GAME);
        let (saves, folder) = (bench.saves(), bench.folder("Game.disks"));
        BETWEEN_LOCKS.set(Some(Box::new(move || {
            assert!(reset_work_dir(&saves, &folder, &[]).unwrap());
        })));
        let (media, locks) = bench.launch_as("Game", &[game]).unwrap();
        assert!(BETWEEN_LOCKS.take().is_none(), "called");
        assert!(!locks.is_empty());
        assert_eq!(contents(&media), [b"disk a", b"disk b"]);
    }
}

#[test]
fn a_lock_taken_between_the_two_is_waited_for() {
    let bench = Bench::new();
    let game = bench.archive(Kind::SevenZ, "game", GAME);
    let other = Rc::new(RefCell::new(None));
    let (saves, taken) = (bench.saves(), Rc::clone(&other));
    BETWEEN_LOCKS.set(Some(Box::new(move || {
        match GameLocks::try_acquire(&saves, &["Game".to_owned()], Mode::Exclusive) {
            Attempt::Held(locks) => *taken.borrow_mut() = Some(locks),
            _ => panic!("not free"),
        }
    })));
    assert!(is_busy(&bench.launch(&game)));
    assert!(other.borrow_mut().take().is_some());
    assert_eq!(
        contents(&bench.launch(&game).unwrap()),
        [b"disk a", b"disk b"]
    );
}

/// Renames `new` over `path` when an archive has just been opened for the `n`-th time.
fn replace_at(n: u32, new: PathBuf, path: PathBuf) {
    test_point::OPENED.set(Some(Box::new(move || match n {
        1 => fs::rename(new, path).unwrap(),
        _ => replace_at(n - 1, new, path),
    })));
}

/// What is recorded is the file the disks came from, not the one now at its path.
#[test]
fn a_7z_replaced_once_opened_does_not_pass_for_the_new_one() {
    let mut old_ones = 0;
    for menu in [false, true] {
        for n in 1.. {
            let bench = Bench::new();
            let other = bench.archive(Kind::SevenZ, "other", OTHER);
            let folder = bench.launch(&other).unwrap().work_dir.unwrap();
            let game = bench.archive(Kind::SevenZ, "game", &[("Game.st", b"disk 1")]);
            let new = bench.archive(Kind::SevenZ, "new", &[("Game.st", b"disk 2")]);
            let read = || {
                if menu {
                    fs::read(bench.add(&folder, &game).unwrap()).unwrap()
                } else {
                    contents(&bench.launch(&game).unwrap()).remove(0)
                }
            };
            replace_at(n, new, game.clone());
            let first = read();
            if test_point::OPENED.take().is_some() {
                assert!(n > 1);
                break;
            }
            old_ones += u32::from(first == b"disk 1");
            assert_eq!(read(), b"disk 2", "menu {menu}, replaced at {n}");
        }
    }
    assert!(old_ones >= 2, "{old_ones}");
}

// ---- log ------------------------------------------------------------------------------------------------------

#[test]
fn no_full_path_in_the_log() {
    let mut bench = Bench::new();
    // A core that reads archives gets the damaged ones whole.
    bench.exts.push("zip".into());
    let lines = logged(|| {
        // What cannot be removed: leftovers holding a folder.
        for name in [".Game.new-1", ".Game.disks.evicted-1-0"] {
            fs::create_dir_all(bench.folder(name).join("folder").join("full")).unwrap();
        }
        let first = bench.archive(Kind::SevenZ, "1", GAME);
        let second = bench.archive(Kind::SevenZ, "2", OTHER);
        bench.launch(&first).unwrap();
        bench.launch(&second).unwrap();
        let folder = bench.folder("Game.disks");
        let extra = bench.rom("extra", "Extra.st", b"extra");
        bench.add(&folder, &extra).unwrap();
        bench.add(&folder, &extra).unwrap();
        fs::create_dir_all(folder.join("folder").join("full")).unwrap();
        reset_work_dir(&bench.saves(), &folder, &[]).unwrap();
        let damaged = bench.rom("3", "Game.zip", b"not a zip");
        bench.launch(&damaged).unwrap();
    });
    assert!(lines.len() >= 4, "{lines:?}");
    let root = bench.root.path().to_string_lossy().into_owned();
    for line in lines.iter() {
        assert!(!line.contains(&root), "{line}");
    }
}

#[test]
fn a_folder_tells_what_its_copies_were_made_from() {
    let bench = Bench::new();
    let folder = bench.folder("Game.disks");
    let nothing = Some(FolderSources::default());
    assert_eq!(work_folder_sources(&folder), nothing, "no folder");
    let real = |path: &Path| fs::canonicalize(path).unwrap();
    let extra = bench.archive(Kind::Zip, "extra", &[("Extra.st", b"extra")]);
    let mut locks = GameLocks::default();
    bench
        .added(&extra, |a| a.copy_alone(&bench.saves(), "Game", &mut locks))
        .unwrap();
    assert_eq!(
        work_folder_sources(&folder),
        Some(FolderSources {
            added: vec![real(&extra)],
            ..FolderSources::default()
        })
    );
    // Gone or not, it is told.
    let gone = real(&extra);
    fs::remove_file(&extra).unwrap();
    assert_eq!(work_folder_sources(&folder).unwrap().added, [gone]);
    // Taken back without its source: told apart. A copy that is gone is not told.
    let line = b"added\tBack.st\t\t4\t-\t00000000\t\nadded\tLost.st\t\t4\t-\t00000000\t\n";
    let mut manifest = fs::read(folder.join(MANIFEST_NAME)).unwrap();
    manifest.extend_from_slice(line);
    fs::write(folder.join(MANIFEST_NAME), manifest).unwrap();
    fs::write(folder.join("Back.st"), b"back").unwrap();
    // Removed from the list, its copy kept. Not a list, nor a file being written.
    for name in ["Removed.st", "Old.m3u", ".Back.st.tmp-1", ".DS_Store"] {
        fs::write(folder.join(name), b"x").unwrap();
    }
    let sources = work_folder_sources(&folder).expect("readable");
    assert_eq!(sources.unknown, ["Back.st", "Removed.st"]);
    assert_eq!(sources.added.len(), 1);

    let game = bench.archive(Kind::Zip, "game", GAME);
    let set = bench.launch_as("Set", std::slice::from_ref(&game));
    let work = set.unwrap().0.work_dir.unwrap();
    let sources = work_folder_sources(&work).unwrap();
    assert!(
        !sources.game.is_empty() && sources.game.iter().all(|s| *s == real(&game)),
        "{sources:?}"
    );
    fs::write(work.join(MANIFEST_NAME), b"garbage").unwrap();
    assert_eq!(work_folder_sources(&work), None, "unreadable");
    fs::remove_file(work.join(MANIFEST_NAME)).unwrap();
    assert_eq!(work_folder_sources(&work), None, "missing");
}

/// Two files that a list of names would not tell apart, or that it could not hold.
#[cfg(target_os = "linux")]
#[test]
fn a_folder_with_a_copy_that_cannot_be_named_is_not_told() {
    use std::os::unix::ffi::OsStrExt as _;
    let bench = Bench::new();
    let game = bench.archive(Kind::Zip, "game", GAME);
    let work = bench.launch(&game).unwrap().work_dir.unwrap();
    let known = bench.manifest("Game.disks").entries[0].copy.clone();
    let not_utf8 = std::ffi::OsStr::from_bytes(b"\xff.st").to_owned();
    for name in [known.to_uppercase().into(), not_utf8] {
        let copy = work.join(&name);
        assert!(!copy.exists() && work_folder_sources(&work).is_some());
        fs::write(&copy, b"the only one").unwrap();
        assert_eq!(work_folder_sources(&work), None, "{name:?}");
        let refused = delete_work_folder(&bench.saves(), &work, &[]);
        assert!(
            matches!(refused, Err(RuntimeError::LastCopy)),
            "{refused:?}"
        );
        assert!(copy.is_file());
        fs::remove_file(copy).unwrap();
    }
    // The copy itself, whose name the disk gives back in another case.
    let copy = work.join(&known);
    fs::rename(&copy, work.join(known.to_uppercase())).unwrap();
    assert_eq!(work_folder_sources(&work), None, "not the file of the list");
}

/// The other window removes a disk from its list, keeping the copy, then closes; or the original goes away.
#[test]
fn what_changes_while_a_deletion_waits_is_not_lost() {
    type Delete = fn(&Path, &Path, &[String]) -> Result<bool, RuntimeError>;
    for delete in [reset_work_dir as Delete, delete_work_folder] {
        for original_gone in [false, true] {
            let bench = Bench::new();
            let game = bench.archive(Kind::Zip, "game", GAME);
            let work = bench.launch(&game).unwrap().work_dir.unwrap();
            let playing = bench.hold("Game", Mode::Shared);
            let result = std::thread::scope(|scope| {
                let waiting = scope.spawn(|| delete(&bench.saves(), &work, &[]));
                std::thread::sleep(Duration::from_millis(150));
                assert!(!waiting.is_finished());
                match original_gone {
                    true => fs::remove_file(&game).unwrap(),
                    false => fs::write(work.join("Extra.st"), b"the only one").unwrap(),
                }
                drop(playing);
                waiting.join().unwrap()
            });
            assert!(matches!(result, Err(RuntimeError::LastCopy)), "{result:?}");
            assert_eq!(names(&work).len(), if original_gone { 4 } else { 5 });
            assert_eq!(bench.listed(), ["Game.disks"]);
            if !original_gone {
                let told = ["Extra.st".to_owned()];
                assert!(delete(&bench.saves(), &work, &told).unwrap());
                assert!(!work.exists());
            }
        }
    }
}

/// In the game, the player has just closed the only session he knows of; from the library, nothing says so.
#[test]
fn without_a_lock_only_a_reset_deletes_the_copies() {
    let bench = Bench::new();
    let game = bench.archive(Kind::Zip, "game", GAME);
    let work = bench.launch(&game).unwrap().work_dir.unwrap();
    let lock = work_lock::lock_path(&bench.saves(), "Game");
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    let before = names(&work);
    let refused = delete_work_folder(&bench.saves(), &work, &[]);
    assert!(
        matches!(refused, Err(RuntimeError::GameMayBeOpen)),
        "{refused:?}"
    );
    assert_eq!(names(&work), before);
    assert!(reset_work_dir(&bench.saves(), &work, &[]).unwrap());
    // With a lock, the library deletes too, but only a folder of copies.
    fs::remove_dir(&lock).unwrap();
    let work = bench.launch(&game).unwrap().work_dir.unwrap();
    assert!(delete_work_folder(&bench.saves(), &bench.saves(), &[]).is_err());
    assert!(delete_work_folder(&bench.saves(), &work, &[]).unwrap());
    assert!(!work.exists());
}

/// The save of a core that was killed, beside the copy: where 8.6.0-rc.2 made applewin leave it on Windows.
fn left_by_a_core(copy: &Path, data: &[u8]) -> PathBuf {
    let name = crate::media::core_copies::name_of_copy(copy.to_str().unwrap());
    let own = copy.parent().unwrap().join(name);
    fs::write(&own, data).unwrap();
    own
}

#[test]
fn a_save_left_by_a_killed_core_is_there_at_the_next_launch() {
    for (locks, copy_lost) in [(true, false), (true, true), (false, false), (false, true)] {
        let bench = Bench::new();
        let game = bench.archive(Kind::Zip, "game", GAME);
        let media = bench.launch(&game).unwrap();
        if !locks {
            without_lock(&bench);
        }
        let own = left_by_a_core(&media.images[0], b"SAVED!");
        if copy_lost {
            fs::remove_file(&media.images[0]).unwrap();
        }
        let again = bench.launch(&game).unwrap();
        assert_eq!(again.images, media.images);
        assert_eq!(contents(&again), [b"SAVED!", b"disk b"]);
        assert!(!own.exists());
    }
}

#[test]
fn a_save_that_cannot_come_back_stops_the_launch_and_stays() {
    for locks in [true, false] {
        let bench = Bench::new();
        let game = bench.archive(Kind::Zip, "game", GAME);
        let media = bench.launch(&game).unwrap();
        if !locks {
            without_lock(&bench);
        }
        let own = left_by_a_core(&media.images[0], b"SAVED!");
        let writable = fs::metadata(&own).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        fs::set_permissions(&own, read_only).unwrap();
        if fs::OpenOptions::new().write(true).open(&own).is_ok() {
            return; // root
        }
        assert!(matches!(bench.launch(&game), Err(RuntimeError::Io { .. })));
        assert_eq!(fs::read(&own).unwrap(), b"SAVED!");
        assert_eq!(contents(&media), [b"disk a", b"disk b"]);
        fs::set_permissions(&own, writable).unwrap();
        assert_eq!(
            contents(&bench.launch(&game).unwrap()),
            [b"SAVED!", b"disk b"]
        );
    }
}

#[test]
fn a_save_comes_back_before_a_disk_is_added_unless_another_window_plays() {
    let bench = Bench::new();
    let game = bench.archive(Kind::Zip, "game", GAME);
    let media = bench.launch(&game).unwrap();
    let own = left_by_a_core(&media.images[0], b"SAVED!");
    let recover = || recover_alone(&bench.saves(), "Game", &bench.folder("Game.disks")).unwrap();
    let playing = bench.hold("Game", Mode::Shared);
    recover();
    assert!(own.exists());
    drop(playing);
    recover();
    assert!(!own.exists());
    assert_eq!(contents(&media), [b"SAVED!", b"disk b"]);
}
