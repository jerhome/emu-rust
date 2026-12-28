//! Disks of a computer added by the user, without a core (design v8.6 §5.3, §5.5, §5.6): what comes out of an archive, the
//! folders of working copies of a game, the preparation of a dry run. Runs on every system.

#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use emu_runtime::{
    AddedRules, MAX_MEDIA_IMAGES, MediaPolicy, MediaRules, MediaSet, MultiDisc, PreparedMedia,
    RuntimeError, archived_disk_names, prepare_media, prepare_media_for_try, work_folders,
};
use test_dir::TestDir;

const EXTENSIONS: [&str; 6] = ["dim", "img", "sna", "tap", "dsk", "m3u"];

fn extensions() -> Vec<String> {
    EXTENSIONS.map(str::to_owned).to_vec()
}

fn added() -> AddedRules {
    AddedRules {
        extensions: extensions(),
        disk_images: ["dim", "img", "dsk"].map(str::to_owned).to_vec(),
    }
}

fn rules(multi_disc: MultiDisc) -> MediaRules {
    MediaRules {
        multi_disc,
        added: Some(added()),
        ..MediaRules::new(MediaPolicy::WorkingCopy)
    }
}

fn set(images: &[PathBuf]) -> MediaSet {
    MediaSet {
        name: "Game".into(),
        images: images.to_vec(),
        playlist: None,
        launch: None,
    }
}

/// `Game.<kind>`, made of `names`, each holding its own name.
fn archive(root: &Path, kind: &str, names: &[&str]) -> PathBuf {
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, n.as_bytes())).collect();
    archive_of(root, kind, &files)
}

fn archive_of(root: &Path, kind: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let bytes = if kind == "7z" {
        sevenz::write(sevenz::Method::Lzma2, true, files, &[])
    } else {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in files {
            let (name, data) = (*name, *data);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file(name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    };
    let path = root.join(format!("Game.{kind}"));
    fs::write(&path, bytes).unwrap();
    path
}

fn names_of(paths: &[PathBuf]) -> Vec<String> {
    let name = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
    paths.iter().map(name).collect()
}

fn listed(dir: &Path) -> Vec<String> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    names_of(&paths)
}

fn prepare(root: &Path, images: &[PathBuf], multi_disc: MultiDisc) -> PreparedMedia {
    let saves = root.join("saves");
    prepare_media(&set(images), &rules(multi_disc), &extensions(), &saves).unwrap()
}

/// The names given beforehand are those of the preparation, in the same order.
#[test]
fn an_archive_gives_its_disks_or_else_its_first_file() {
    let cases: [(&[&str], &[&str]); 6] = [
        (
            &["Game (Disk 2 of 2).dim", "Game (Disk 1 of 2).dim"],
            &["Game (Disk 1 of 2).dim", "Game (Disk 2 of 2).dim"],
        ),
        (&["System6.img", "__MACOSX/._System6.img"], &["System6.img"]),
        (
            &["._A.dsk", "a/.DS_Store", "__MACOSX/x/B.dsk", "C.dsk"],
            &["C.dsk"],
        ),
        (
            &["readme.txt", "Three.sna", "One.sna", "Two.sna"],
            &["Three.sna"],
        ),
        (&["Game.tap", "Game.dsk"], &["Game.dsk"]),
        // No order of their own: by name.
        (&["b.dsk", "Game.sna", "A.img"], &["A.img", "b.dsk"]),
    ];
    for kind in ["zip", "7z"] {
        for (files, expected) in cases {
            let tmp = TestDir::new();
            let path = archive(tmp.path(), kind, files);
            let before = fs::read(&path).unwrap();
            let names = archived_disk_names(&path, &extensions(), &added()).unwrap();
            assert_eq!(names, expected, "{kind}");
            assert_eq!(
                listed(tmp.path()),
                names_of(std::slice::from_ref(&path)),
                "only read"
            );
            let media = prepare(tmp.path(), std::slice::from_ref(&path), MultiDisc::Playlist);
            assert_eq!(names_of(&media.images), expected, "{kind}");
            for (image, name) in media.images.iter().zip(expected) {
                assert!(fs::read_to_string(image).unwrap().ends_with(name));
            }
            assert_eq!(fs::read(&path).unwrap(), before);
        }
    }
}

/// The library counts neither what the machine does not declare nor empty files: the chosen index would be off.
#[test]
fn an_archive_gives_only_what_the_library_counts() {
    // Extensions of the machine, files of the archive, what is started.
    type Case<'a> = (&'a [&'a str], &'a [(&'a str, &'a [u8])], &'a [&'a str]);
    let cases: [Case; 4] = [
        // Of the core, not of the machine.
        (
            &["tap"],
            &[("Game.tap", b"tape"), ("Bonus.trd", b"disk")],
            &["Game.tap"],
        ),
        (
            &["tap"],
            &[("Bonus.trd", b"disk"), ("Game.tap", b"tape")],
            &["Game.tap"],
        ),
        (
            &["DSK"],
            &[("Blank.dsk", b""), ("Game.dsk", b"disk")],
            &["Game.dsk"],
        ),
        // Without the empty disk, a tape is the game.
        (
            &["dsk", "tap"],
            &[("Blank.dsk", b""), ("Game.tap", b"tape")],
            &["Game.tap"],
        ),
    ];
    let core = ["tap", "trd", "dsk"].map(str::to_owned);
    for kind in ["zip", "7z"] {
        for (extensions, files, expected) in cases {
            let tmp = TestDir::new();
            let path = archive_of(tmp.path(), kind, files);
            let added = AddedRules {
                extensions: extensions.iter().map(|e| (*e).to_owned()).collect(),
                disk_images: ["trd", "dsk"].map(str::to_owned).to_vec(),
            };
            let names = archived_disk_names(&path, &core, &added).unwrap();
            assert_eq!(names, expected, "{kind}");
            let rules = MediaRules {
                added: Some(added),
                ..rules(MultiDisc::One { index: 0 })
            };
            let saves = tmp.path().join("saves");
            let media = prepare_media(&set(&[path]), &rules, &core, &saves).unwrap();
            assert_eq!(names_of(&media.images), expected, "{kind}");
            let copies = listed(&saves.join("Game.disks"));
            assert_eq!(copies.len(), 1 + expected.len(), "{copies:?}");
        }
    }
}

#[test]
fn an_archive_without_anything_to_start_is_refused() {
    let tmp = TestDir::new();
    let read = |path: &Path, exts: &[String]| archived_disk_names(path, exts, &added());
    for kind in ["zip", "7z"] {
        let path = archive(tmp.path(), kind, &["readme.txt", "._Game.dsk"]);
        let refused = read(&path, &extensions());
        assert!(matches!(refused, Err(RuntimeError::NoContentInArchive(p)) if p == path));
        // A core that reads the format gets it whole.
        assert_eq!(read(&path, &[kind.to_owned()]).unwrap(), [""; 0]);
        let many: Vec<String> = (0..=MAX_MEDIA_IMAGES).map(|i| format!("{i}.dsk")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let refused = read(&archive(tmp.path(), kind, &many), &extensions());
        assert!(matches!(refused, Err(RuntimeError::InvalidMediaSet(_))));
        fs::write(&path, b"not an archive").unwrap();
        assert!(read(&path, &extensions()).is_err());
    }
}

/// Every disk is copied, whichever is started; the folder is that of the game.
#[test]
fn the_chosen_disk_is_started_and_all_are_copied() {
    for kind in ["zip", "7z"] {
        let tmp = TestDir::new();
        let path = [archive(tmp.path(), kind, &["B.dsk", "A.dsk"])];
        for (index, name) in ["A.dsk", "B.dsk"].into_iter().enumerate() {
            let media = prepare(tmp.path(), &path, MultiDisc::One { index });
            let dir = tmp.path().join("saves").join("Game.disks");
            assert_eq!(media.work_dir.as_deref(), Some(dir.as_path()));
            assert_eq!(media.content, dir.join(name));
            assert_eq!(media.images, [dir.join(name)]);
            assert_eq!(listed(&dir), [".emu-rust-disks", "A.dsk", "B.dsk"]);
        }
        let other = TestDir::new();
        let saves = other.path().join("saves");
        let wrong = rules(MultiDisc::One { index: 2 });
        let refused = prepare_media(&set(&path), &wrong, &extensions(), &saves);
        assert!(matches!(refused, Err(RuntimeError::InvalidMediaSet(_))));
        assert_eq!(listed(other.path()), [""; 0], "nothing written");
    }
}

/// The core may accept more files than its `.info` says, and the archive may have been replaced since the question.
#[test]
fn a_disk_that_is_not_the_chosen_one_is_never_started() {
    for kind in ["zip", "7z"] {
        let tmp = TestDir::new();
        let path = [archive(tmp.path(), kind, &["A.dim", "B.dsk"])];
        let saves = tmp.path().join("saves");
        let start = |index, name: &str| {
            let rules = MediaRules {
                one_name: Some(name.to_owned()),
                ..rules(MultiDisc::One { index })
            };
            prepare_media(&set(&path), &rules, &extensions(), &saves)
        };
        for (index, name) in [(0, "B.dsk"), (2, "B.dsk")] {
            match start(index, name) {
                Err(RuntimeError::DiskChanged { names }) => assert_eq!(names, ["A.dim", "B.dsk"]),
                other => panic!("{other:?}"),
            }
        }
        assert!(!saves.exists(), "nothing written");
        let media = start(1, "B.dsk").unwrap();
        assert_eq!(names_of(&media.images), ["B.dsk"]);
    }
    let tmp = TestDir::new();
    let files = ["A.dsk", "B.dsk"].map(|n| tmp.path().join(n));
    for file in &files {
        fs::write(file, b"disk").unwrap();
    }
    let rules = MediaRules {
        one_name: Some("B.dsk".into()),
        ..rules(MultiDisc::One { index: 1 })
    };
    let saves = tmp.path().join("saves");
    let media = prepare_media(&set(&files), &rules, &extensions(), &saves).unwrap();
    assert_eq!(names_of(&media.images), ["B.dsk"]);
}

/// `media_direct` is for the machines of emu-rust.
#[test]
fn nothing_is_handed_over_in_place() {
    let tmp = TestDir::new();
    let image = tmp.path().join("Game.img");
    fs::write(&image, b"disk").unwrap();
    let rules = MediaRules {
        media_direct: vec!["img".into()],
        ..rules(MultiDisc::DiskControl)
    };
    let saves = tmp.path().join("saves");
    let media = prepare_media(&set(&[image]), &rules, &extensions(), &saves).unwrap();
    assert_eq!(media.content, saves.join("Game.disks").join("Game.img"));
}

#[test]
fn the_folders_of_a_game_are_found_by_its_files() {
    let tmp = TestDir::new();
    let saves = tmp.path().join("saves");
    let file = |dir: &str, name: &str, data: &[u8]| {
        let dir = tmp.path().join(dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(name), data).unwrap();
        dir.join(name)
    };
    let game = file("first", "Game.dsk", b"first game");
    let namesake = file("second", "Game.dsk", b"the second one");
    let found = |sources: &[&PathBuf]| {
        let sources: Vec<PathBuf> = sources.iter().map(|p| (*p).clone()).collect();
        let folders = work_folders(&saves, "Game", &sources).unwrap();
        let folder = |f: &emu_runtime::WorkFolder| {
            (names_of(std::slice::from_ref(&f.dir)).remove(0), f.bytes)
        };
        folders.iter().map(folder).collect::<Vec<_>>()
    };
    assert_eq!(found(&[&game]), []);
    assert!(!saves.exists(), "only read");

    for image in [&game, &namesake] {
        prepare(tmp.path(), std::slice::from_ref(image), MultiDisc::Playlist);
    }
    let size = |name: &str| {
        let sizes = listed(&saves.join(name)).into_iter();
        sizes
            .map(|n| fs::metadata(saves.join(name).join(n)).unwrap().len())
            .sum::<u64>()
    };
    let (first, second) = ("Game.disks", "Game (2).disks");
    let before = listed(&saves);
    assert_eq!(found(&[&game]), [(first.to_owned(), size(first))]);
    assert_eq!(found(&[&namesake]), [(second.to_owned(), size(second))]);
    assert_eq!(found(&[&game, &namesake]).len(), 2);
    let playlist = file("first", "Game.m3u", b"Game.dsk\n");
    assert_eq!(found(&[&playlist]), found(&[&game]));
    // Dated by its copy, not by its manifest.
    let day = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    let copy = fs::File::options()
        .write(true)
        .open(saves.join(first).join("Game.dsk"))
        .unwrap();
    copy.set_modified(day).unwrap();
    drop(copy);
    let folders = work_folders(&saves, "Game", std::slice::from_ref(&game)).unwrap();
    assert_eq!(folders[0].written, Some(day));
    let unknown = file("third", "Game.dsk", b"first game");
    assert_eq!(found(&[&unknown]), []);
    assert_eq!(listed(&saves), before);
    // The original is gone: its copy can still be deleted.
    fs::remove_file(&game).unwrap();
    assert_eq!(found(&[&game]), [(first.to_owned(), size(first))]);
}

#[test]
fn a_dry_run_prepares_the_whole_game_in_its_folder() {
    for kind in ["zip", "7z"] {
        let tmp = TestDir::new();
        let path = archive(tmp.path(), kind, &["B.dsk", "A.dsk"]);
        let plain = tmp.path().join("C.dsk");
        fs::write(&plain, b"C").unwrap();
        let list = tmp.path().join("Game.m3u");
        fs::write(&list, format!("{}\n{}\n", path.display(), plain.display())).unwrap();
        // The copies of the real sessions.
        let real = prepare(tmp.path(), std::slice::from_ref(&list), MultiDisc::Playlist);
        fs::write(&real.images[0], b"progress").unwrap();
        let files = [&path, &plain, &list, &real.images[0]];
        let before = files.map(|f| fs::read(f).unwrap());

        let scratch = tmp.path().join("scratch");
        let (gate, cancel) = (Mutex::new(()), AtomicBool::new(false));
        let attempt = || {
            let rules = rules(MultiDisc::Playlist);
            prepare_media_for_try(
                &set(std::slice::from_ref(&list)),
                &rules,
                &extensions(),
                &scratch,
                &gate,
                &cancel,
            )
        };
        let media = attempt().unwrap();
        assert!(media.images.iter().all(|i| i.starts_with(&scratch)));
        assert_eq!(names_of(&media.images), ["A.dsk", "B.dsk", "C.dsk"]);
        let text = fs::read_to_string(&media.content).unwrap();
        assert!(!text.contains(&plain.display().to_string()), "{text}");
        for image in &media.images {
            fs::write(image, b"written by the core").unwrap();
        }
        assert_eq!(files.map(|f| fs::read(f).unwrap()), before);

        fs::remove_dir_all(&scratch).unwrap();
        cancel.store(true, Ordering::Relaxed);
        assert!(attempt().unwrap_err().is_cancelled());
        assert_eq!(listed(&scratch), [""; 0]);
    }
}

/// The gate of the application is waited for, until the player cancels.
#[test]
fn a_dry_run_waits_for_the_shared_gate() {
    let tmp = TestDir::new();
    let path = archive(tmp.path(), "7z", &["A.dsk"]);
    let (gate, cancel) = (Mutex::new(()), AtomicBool::new(false));
    let held = gate.lock().unwrap();
    std::thread::scope(|scope| {
        let attempt = scope.spawn(|| {
            let rules = rules(MultiDisc::Playlist);
            let scratch = tmp.path().join("scratch");
            prepare_media_for_try(
                &set(&[path]),
                &rules,
                &extensions(),
                &scratch,
                &gate,
                &cancel,
            )
        });
        std::thread::sleep(Duration::from_millis(100));
        assert!(!attempt.is_finished());
        cancel.store(true, Ordering::Relaxed);
        assert!(attempt.join().unwrap().unwrap_err().is_cancelled());
    });
    drop(held);
}
