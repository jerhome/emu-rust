//! CDs of the cache, from hostile archives to two windows (two handles on one lock file exclude each other, even in one
//! process), killed at every step. No core: runs on every system.

use std::cell::{Cell, RefCell};
use std::io::Cursor;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::SystemTime;

use zip::write::SimpleFileOptions;

use super::*;
use crate::crash::{BETWEEN_LOCKS, REFUSED_RENAMES, SKIPPED_PAUSES, stopped_at};
use crate::prepare::UnprotectedCopy;
use crate::prepare::tests::log::logged;
use crate::prepare::tests::support::{self, Entry, Kind as Data, Method, RawArchive};
use crate::prepare::tests::test_dir::TestDir;

type Files<'a> = &'a [(&'a str, &'a [u8])];

const CUE: &[u8] = b"FILE \"Track 1.bin\" BINARY\r\nFILE \"Track 2.bin\" BINARY\r\n";
const FIXED: &[u8] = b"[Track 1.bin][Track 2.bin]";
/// The second track is stored first; one is not cited; a text is not part of the CD.
const CD: Files<'_> = &[
    ("CD/Track 2.bin", b"second track"),
    ("CD/Game.cue", CUE),
    ("readme.txt", b"hello"),
    ("CD/Track 1.bin", b"first"),
    ("CD/Track 3.bin", b"never cited"),
];
/// Same sizes, other bytes.
const OTHER: Files<'_> = &[
    ("CD/Track 2.bin", b"SECOND TRACK"),
    ("CD/Game.cue", CUE),
    ("CD/Track 1.bin", b"FIRST"),
    ("CD/Track 3.bin", b"NEVER CITED"),
];
const CD_BYTES: u64 = 12 + CUE.len() as u64 + 5 + 11;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Zip,
    SevenZ,
}

const KINDS: [Kind; 2] = [Kind::Zip, Kind::SevenZ];

fn zipped(files: Files<'_>, method: CompressionMethod) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(method);
    for (name, data) in files {
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

impl Kind {
    fn pack(self, files: Files<'_>) -> Vec<u8> {
        match self {
            Kind::Zip => zipped(files, CompressionMethod::Deflated),
            Kind::SevenZ => support::write(Method::Lzma2, true, files, &["CD"]),
        }
    }

    fn file(self) -> &'static str {
        match self {
            Kind::Zip => "Game.zip",
            Kind::SevenZ => "Game.7z",
        }
    }
}

/// Cites the tracks that the `.cue` names, by their names on disk.
fn fix(cue: &[u8], tracks: &[(String, String)]) -> Result<FixedCue, String> {
    let cue = std::str::from_utf8(cue).unwrap();
    let mut fixed = FixedCue {
        text: Vec::new(),
        cited: Vec::new(),
    };
    for name in cue.lines().map(|line| line.split('"').nth(1).unwrap()) {
        let k = tracks
            .iter()
            .position(|(entry, _)| entry.rsplit('/').next() == Some(name))
            .ok_or(format!(
                "the .cue file references \"{name}\", which the archive does not hold"
            ))?;
        fixed.text.extend(format!("[{}]", tracks[k].1).bytes());
        fixed.cited.push(k);
    }
    Ok(fixed)
}

/// What the library would ask for: the `.cue` (or the `.iso`), then every `.bin`.
fn wanted(files: Files<'_>) -> (DiscEntry, Vec<DiscEntry>) {
    let of = |ends: &[&str]| -> Vec<DiscEntry> {
        files
            .iter()
            .filter(|(name, _)| ends.iter().any(|e| name.to_lowercase().ends_with(e)))
            .map(|(name, data)| DiscEntry {
                entry: (*name).to_owned(),
                size: data.len() as u64,
                crc32: Some(crc32fast::hash(data)),
            })
            .collect()
    };
    (of(&[".cue", ".iso"]).remove(0), of(&[".bin", "manifest"]))
}

struct Bench {
    root: TestDir,
    options: PrepareOptions,
    limits: DiscLimits,
    cancel: AtomicBool,
}

impl Bench {
    fn new() -> Self {
        let root = TestDir::new();
        let data = root.path().join("data");
        Self {
            options: PrepareOptions {
                save_dir: data.join("saves"),
                cache_dir: data.join("cache"),
                state_dir: data.join("states"),
                archive_cache_bytes: 1_000_000,
                unprotected: UnprotectedCopy::Refuse,
                decode_gate: Arc::new(Mutex::new(())),
            },
            limits: DiscLimits {
                wait: Duration::from_millis(250),
                ..DiscLimits::DEFAULT
            },
            cancel: AtomicBool::new(false),
            root,
        }
    }

    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn put_cd(&self, kind: Kind, files: Files<'_>) -> PathBuf {
        self.put(kind.file(), &kind.pack(files))
    }

    fn dir(&self) -> PathBuf {
        self.options.cache_dir.join("archived.discs")
    }

    fn find_as(&self, source: &DiscSource<'_>) -> Result<DiscLookup, RuntimeError> {
        let found = find_within(source, &self.options, self.limits, &self.cancel);
        self.check(found)
    }

    fn extract_as(&self, source: &DiscSource<'_>) -> Result<ExtractedDisc, RuntimeError> {
        let (options, limits) = (&self.options, self.limits);
        let made = extract_within(source, options, limits, &mut |_| {}, &self.cancel);
        self.check(made.map(|made| made.disc))
    }

    /// No message shows where the archive is. The interface ends the sentence itself.
    fn check<T>(&self, result: Result<T, RuntimeError>) -> Result<T, RuntimeError> {
        result.inspect_err(|e| {
            if let RuntimeError::DiscSheet { reason, .. } = e {
                assert!(!reason.ends_with('.'), "{reason}");
            }
            let (text, root) = (e.to_string(), self.root.path().to_string_lossy());
            assert!(!text.contains(&*root), "{text}");
        })
    }

    fn find(&self, archive: &Path, files: Files<'_>) -> Result<DiscLookup, RuntimeError> {
        let (main, tracks) = wanted(files);
        self.find_as(&source(archive, main, tracks))
    }

    fn extract(&self, archive: &Path, files: Files<'_>) -> Result<ExtractedDisc, RuntimeError> {
        let (main, tracks) = wanted(files);
        self.extract_as(&source(archive, main, tracks))
    }

    fn found(&self, archive: &Path, files: Files<'_>) -> Option<ExtractedDisc> {
        match self.find(archive, files).unwrap() {
            DiscLookup::Extracted(disc) => Some(disc),
            DiscLookup::Missing(_) => None,
        }
    }

    /// Refused before anything is written, by both calls.
    fn refused(&self, archive: &Path, files: Files<'_>) -> RuntimeError {
        let (main, tracks) = wanted(files);
        self.refused_as(&source(archive, main, tracks))
    }

    fn refused_as(&self, source: &DiscSource<'_>) -> RuntimeError {
        let was_there = self.dir().exists();
        let error = self.find_as(source).unwrap_err();
        assert_eq!(self.dir().exists(), was_there, "after: {error}");
        let again = self.extract_as(source).unwrap_err();
        assert_eq!(again.to_string(), error.to_string());
        assert_eq!(visible(&self.dir()), [""; 0], "after: {error}");
        error
    }
}

fn source<'a>(archive: &'a Path, main: DiscEntry, tracks: Vec<DiscEntry>) -> DiscSource<'a> {
    let is_cue = main.entry.to_lowercase().ends_with(".cue");
    DiscSource {
        archive,
        main,
        tracks,
        fix_cue: is_cue.then_some(&fix),
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Everything but the locks, which are never deleted.
fn visible(dir: &Path) -> Vec<String> {
    let mut names = names(dir);
    names.retain(|n| !n.ends_with(".lock"));
    names
}

fn folder(disc: &ExtractedDisc) -> PathBuf {
    disc.content().parent().unwrap().to_owned()
}

fn key(disc: &ExtractedDisc) -> String {
    folder(disc).file_name().unwrap().to_str().unwrap().into()
}

fn assert_is_cd(disc: &ExtractedDisc) {
    let dir = folder(disc);
    assert_eq!(disc.content().file_name().unwrap(), "Game.cue");
    assert_eq!(
        names(&dir),
        ["Game.cue", "Track 1.bin", "Track 2.bin", "manifest"]
    );
    assert_eq!(fs::read(disc.content()).unwrap(), FIXED);
    assert_eq!(fs::read(dir.join("Track 1.bin")).unwrap(), b"first");
    assert_eq!(fs::read(dir.join("Track 2.bin")).unwrap(), b"second track");
}

fn archive_error(error: RuntimeError) -> ArchiveError {
    match error {
        RuntimeError::Extraction { source, .. } => source,
        other => panic!("{other}"),
    }
}

/// Another window.
fn holds(path: &Path, shared: bool) -> File {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(false);
    let file = options.open(path).unwrap();
    if shared {
        file.try_lock_shared().unwrap();
    } else {
        file.try_lock().unwrap();
    }
    file
}

fn is_in_use<T>(result: Result<T, RuntimeError>) -> bool {
    matches!(result, Err(RuntimeError::WorkingCopiesInUse { game }) if game == "Game")
}

// ---- extracted, then found -----------------------------------------------------------------------------------

#[test]
fn a_cd_is_extracted_once_then_found() {
    for kind in KINDS {
        let bench = Bench::new();
        let archive = bench.put_cd(kind, CD);
        let DiscLookup::Missing(offer) = bench.find(&archive, CD).unwrap() else {
            panic!("nothing there yet");
        };
        assert_eq!(
            offer,
            DiscOffer {
                bytes: CD_BYTES,
                over_limit: None
            }
        );
        assert!(!bench.options.cache_dir.exists(), "nothing written");

        let disc = bench.extract(&archive, CD).unwrap();
        assert_is_cd(&disc);
        assert_eq!(folder(&disc).parent().unwrap(), bench.dir());
        assert_eq!(visible(&bench.dir()), [key(&disc)]);
        let manifest = folder(&disc).join("manifest");
        let text = fs::read_to_string(&manifest).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "emu-rust extracted disc 1");
        assert!(lines[1].starts_with("source\t"), "{text}");
        assert!(lines[2].ends_with("\t26\tGame.cue"), "{text}");
        assert!(lines[3].starts_with("file\t5\t"), "{text}");
        assert!(lines[5].ends_with("\t-\tTrack 3.bin"), "{text}");
        assert!(
            !text.contains("Game.zip") && !text.contains("Game.7z"),
            "{text}"
        );

        // An earlier use, to see it move; a mark, to see that nothing is extracted again.
        let (head, _) = text.trim_end().rsplit_once('\t').unwrap();
        fs::write(&manifest, format!("{head}\t12\n")).unwrap();
        let track = folder(&disc).join("Track 1.bin");
        fs::write(&track, b"MARK!").unwrap();
        assert_eq!(bench.found(&archive, CD).as_ref(), Some(&disc));
        let used = fs::read_to_string(&manifest).unwrap();
        assert!(
            used.starts_with(head) && !used.ends_with("\t12\n"),
            "{used}"
        );
        assert_eq!(bench.extract(&archive, CD).unwrap(), disc);
        assert_eq!(fs::read(&track).unwrap(), b"MARK!");
    }
}

/// The path is in the savestates of some cores.
#[test]
fn a_cd_comes_back_at_the_same_path_whatever_became_of_its_archive() {
    let bench = Bench::new();
    let archive = bench.put_cd(Kind::Zip, CD);
    let path = bench.extract(&archive, CD).unwrap().content().to_owned();
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
    assert!(bench.found(&archive, CD).is_none());
    let moved = bench.root.path().join("Elsewhere.zip");
    fs::rename(&archive, &moved).unwrap();
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(86_400);
    let file = File::options().write(true).open(&moved).unwrap();
    file.set_modified(time).unwrap();
    drop(file);
    let again = bench.extract(&moved, CD).unwrap();
    assert_eq!(again.content(), path);
    assert_is_cd(&again);
    // The same files in another archive.
    let archive = bench.put_cd(Kind::SevenZ, CD);
    assert_eq!(bench.found(&archive, CD), Some(again));
}

#[test]
fn other_bytes_are_another_cd() {
    for kind in KINDS {
        let bench = Bench::new();
        let archive = bench.put_cd(kind, CD);
        let disc = bench.extract(&archive, CD).unwrap();
        bench.put_cd(kind, OTHER);
        // The caller still has the old list.
        for result in [
            bench.find(&archive, CD).map(drop),
            bench.extract(&archive, CD).map(drop),
        ] {
            let error = archive_error(result.unwrap_err());
            assert!(matches!(error, ArchiveError::Changed), "{error}");
        }
        assert!(bench.found(&archive, OTHER).is_none());
        let other = bench.extract(&archive, OTHER).unwrap();
        assert_ne!(other, disc);
        assert_is_cd(&disc);
        assert_eq!(
            fs::read(folder(&other).join("Track 1.bin")).unwrap(),
            b"FIRST"
        );
    }
}

/// Without a CRC32, only the whole archive tells one CD from another.
#[test]
fn two_cds_without_crc32_do_not_share_a_folder() {
    let bench = Bench::new();
    let without = |files: Files<'_>| {
        let mut raw = RawArchive::stored(files);
        raw.entries
            .iter_mut()
            .for_each(|e: &mut Entry| e.crc = None);
        raw.build()
    };
    let (mut main, mut tracks) = wanted(CD);
    main.crc32 = None;
    tracks.iter_mut().for_each(|t| t.crc32 = None);
    let mut discs = Vec::new();
    for files in [CD, &[OTHER, &[("readme.txt", b"hello")]].concat()] {
        let archive = bench.put("Game.7z", &without(files));
        let source = source(&archive, main.clone(), tracks.clone());
        discs.push(bench.extract_as(&source).unwrap());
        let DiscLookup::Extracted(found) = bench.find_as(&source).unwrap() else {
            panic!("not found again");
        };
        assert_eq!(found, discs[discs.len() - 1]);
    }
    assert_ne!(discs[0], discs[1]);
    assert_is_cd(&discs[0]);
}

#[test]
fn a_single_file_needs_no_cue() {
    let files: Files<'_> = &[("Sub/My Game.ISO", b"an image"), ("notes.txt", b"x")];
    for kind in KINDS {
        let bench = Bench::new();
        let archive = bench.put_cd(kind, files);
        let disc = bench.extract(&archive, files).unwrap();
        assert_eq!(disc.content().file_name().unwrap(), "My Game.ISO");
        assert_eq!(fs::read(disc.content()).unwrap(), b"an image");
        assert_eq!(names(&folder(&disc)), ["My Game.ISO", "manifest"]);
        assert_eq!(bench.found(&archive, files), Some(disc));
    }
}

#[test]
fn a_damaged_cd_is_extracted_again() {
    type Damage = fn(&Path);
    let damages: [(&str, Damage); 9] = [
        ("shorter", |d| {
            fs::write(d.join("Track 1.bin"), b"firs").unwrap()
        }),
        ("deleted", |d| {
            fs::remove_file(d.join("Track 2.bin")).unwrap()
        }),
        ("other cue", |d| fs::write(d.join("Game.cue"), CUE).unwrap()),
        ("no manifest", |d| {
            fs::remove_file(d.join("manifest")).unwrap()
        }),
        ("other version", |d| {
            let text = fs::read_to_string(d.join("manifest")).unwrap();
            fs::write(d.join("manifest"), text.replace("disc 1", "disc 2")).unwrap();
        }),
        ("cut manifest", |d| {
            let text = fs::read(d.join("manifest")).unwrap();
            fs::write(d.join("manifest"), &text[..text.len() - 1]).unwrap();
        }),
        ("one file less in the manifest", |d| {
            let text = fs::read_to_string(d.join("manifest")).unwrap();
            let lines = text
                .split_inclusive('\n')
                .filter(|l| !l.contains("Track 3"));
            fs::write(d.join("manifest"), lines.collect::<String>()).unwrap();
        }),
        ("other file in the manifest", |d| {
            let text = fs::read_to_string(d.join("manifest")).unwrap();
            let text = text.replace("file\t5\t", "file\t6\t");
            fs::write(d.join("manifest"), text).unwrap();
        }),
        ("not a text", |d| {
            fs::write(d.join("manifest"), [0xFF; 9]).unwrap()
        }),
    ];
    for (what, damage) in damages {
        let bench = Bench::new();
        let archive = bench.put_cd(Kind::Zip, CD);
        let disc = bench.extract(&archive, CD).unwrap();
        let dir = folder(&disc);
        drop(disc);
        damage(&dir);
        assert!(bench.found(&archive, CD).is_none(), "{what}");
        assert_is_cd(&bench.extract(&archive, CD).unwrap());
        assert_eq!(visible(&bench.dir()).len(), 1, "{what}");
    }
}

/// Damaged, with a file and a folder of the user in it.
fn damaged_with_a_file_of_the_user(bench: &Bench, manifest: bool) -> (PathBuf, PathBuf) {
    let archive = bench.put_cd(Kind::Zip, CD);
    let dir = folder(&bench.extract(&archive, CD).unwrap());
    fs::write(dir.join("Game.sbi"), b"mine").unwrap();
    fs::create_dir(dir.join("folder")).unwrap();
    fs::write(dir.join("folder").join("Track 1.bin"), b"mine too").unwrap();
    fs::write(dir.join("Track 1.bin"), b"firs").unwrap();
    if !manifest {
        fs::remove_file(dir.join("manifest")).unwrap();
    }
    (archive, dir)
}

fn has_the_files_of_the_user(dir: &Path) -> bool {
    let read = |path: PathBuf| fs::read(path).unwrap_or_default();
    read(dir.join("Game.sbi")) == b"mine"
        && read(dir.join("folder").join("Track 1.bin")) == b"mine too"
}

/// Made again around them, whatever stops it: nobody looks for a file in a hidden folder.
#[test]
fn what_the_user_added_survives_a_cd_extracted_again() {
    let whole = |dir: &Path| {
        assert!(has_the_files_of_the_user(dir));
        assert_eq!(fs::read(dir.join("Game.cue")).unwrap(), FIXED);
        assert_eq!(fs::read(dir.join("Track 1.bin")).unwrap(), b"first");
        assert_eq!(names(dir).len(), 4 + 2);
    };
    let survives = |manifest: bool| {
        for at in 1.. {
            let bench = Bench::new();
            let (archive, dir) = damaged_with_a_file_of_the_user(&bench, manifest);
            assert!(bench.found(&archive, CD).is_none());
            let (done, _) = stopped_at(at, || drop(bench.extract(&archive, CD).unwrap()));
            assert!(has_the_files_of_the_user(&dir), "killed at {at}");
            if bench.found(&archive, CD).is_some() {
                whole(&dir);
            }
            bench.extract(&archive, CD).unwrap();
            whole(&dir);
            assert_eq!(visible(&bench.dir()).len(), 1, "killed at {at}");
            if done.is_some() {
                break;
            }
        }
        let bench = Bench::new();
        let (archive, dir) = damaged_with_a_file_of_the_user(&bench, manifest);
        REFUSED_RENAMES.set(u32::MAX);
        let refused = bench.extract(&archive, CD);
        REFUSED_RENAMES.set(0);
        refused.unwrap_err();
        assert!(has_the_files_of_the_user(&dir));
        assert_eq!(visible(&bench.dir()).len(), 1);
    };
    std::thread::scope(|scope| {
        for manifest in [true, false] {
            let survives = &survives;
            // Its name says in every failure which variant it was.
            std::thread::Builder::new()
                .name(format!("manifest {manifest}"))
                .spawn_scoped(scope, move || survives(manifest))
                .unwrap();
        }
    });
}

/// The `.cue` cites one track more than when the CD was extracted: the user had put a file there.
#[test]
fn a_track_takes_its_place_back_without_the_other_files_of_the_user() {
    let bench = Bench::new();
    let (archive, dir) = damaged_with_a_file_of_the_user(&bench, true);
    fs::write(dir.join("Track 3.bin"), b"mine").unwrap();
    let all = |_: &[u8], _: &[(String, String)]| {
        Ok(FixedCue {
            text: FIXED.to_vec(),
            cited: vec![0, 1, 2],
        })
    };
    let (main, tracks) = wanted(CD);
    let source = DiscSource {
        archive: &archive,
        main,
        tracks,
        fix_cue: Some(&all),
    };
    bench.extract_as(&source).unwrap();
    assert!(has_the_files_of_the_user(&dir));
    assert_eq!(fs::read(dir.join("Track 3.bin")).unwrap(), b"never cited");
}

/// Nothing can be extracted over a folder: it goes aside with the rest, and nobody deletes it.
#[test]
fn a_folder_in_place_of_a_track_is_not_deleted() {
    let bench = Bench::new();
    let (archive, dir) = damaged_with_a_file_of_the_user(&bench, true);
    fs::remove_file(dir.join("Track 1.bin")).unwrap();
    fs::rename(dir.join("folder"), dir.join("Track 1.bin")).unwrap();
    let disc = bench.extract(&archive, CD).unwrap();
    assert_is_cd(&disc);
    let aside = bench
        .dir()
        .join(work_lock::evicted_dir_name(&key(&disc), 0));
    drop(disc);
    let _ = clear_extracted_discs(&bench.options.cache_dir);
    let mine = aside.join("Track 1.bin").join("Track 1.bin");
    assert_eq!(fs::read(mine).unwrap(), b"mine too");
    assert_eq!(fs::read(aside.join("Game.sbi")).unwrap(), b"mine");
}

// ---- what is not ours ----------------------------------------------------------------------------------------

#[test]
fn a_file_in_place_of_a_folder_is_said_and_kept() {
    let bench = Bench::new();
    let archive = bench.put_cd(Kind::Zip, CD);
    let dir = folder(&bench.extract(&archive, CD).unwrap());
    fs::remove_dir_all(&dir).unwrap();
    fs::write(&dir, b"mine").unwrap();
    for result in [
        bench.find(&archive, CD).map(drop),
        bench.extract(&archive, CD).map(drop),
    ] {
        let error = result.unwrap_err().to_string();
        assert!(error.contains("is in the place of"), "{error}");
    }
    assert_eq!(fs::read(&dir).unwrap(), b"mine");
}

#[cfg(unix)]
#[test]
fn no_link_is_followed() {
    use std::os::unix::fs::symlink;
    let bench = Bench::new();
    let archive = bench.put_cd(Kind::SevenZ, CD);
    let dir = folder(&bench.extract(&archive, CD).unwrap());
    let refused = || {
        for result in [
            bench.find(&archive, CD).map(drop),
            bench.extract(&archive, CD).map(drop),
        ] {
            let error = result.unwrap_err().to_string();
            assert!(error.contains("is in the place of"), "{error}");
        }
    };
    let mine = bench.root.path().join("mine");
    // The CD itself, whole, elsewhere.
    fs::rename(&dir, &mine).unwrap();
    symlink(&mine, &dir).unwrap();
    refused();
    fs::remove_file(&dir).unwrap();
    // The folder of all of them.
    fs::remove_dir_all(bench.dir()).unwrap();
    symlink(&mine, bench.dir()).unwrap();
    refused();
    assert_eq!(names(&mine).len(), 4);
    fs::remove_file(bench.dir()).unwrap();
    // One track: what it points to has the right size.
    let disc = bench.extract(&archive, CD).unwrap();
    let track = folder(&disc).join("Track 1.bin");
    drop(disc);
    fs::remove_file(&track).unwrap();
    symlink(mine.join("Track 1.bin"), &track).unwrap();
    assert!(bench.found(&archive, CD).is_none());
    assert_is_cd(&bench.extract(&archive, CD).unwrap());
    assert_eq!(fs::read(mine.join("Track 1.bin")).unwrap(), b"first");
}

#[test]
fn names_cannot_leave_the_folder_nor_replace_one_another() {
    for kind in KINDS {
        let files: Files<'_> = &[
            ("../../Game.cue", b"FILE \"evil.bin\" BINARY"),
            ("/../../../evil.bin", b"x"),
        ];
        let bench = Bench::new();
        let archive = bench.put_cd(kind, files);
        let disc = bench.extract(&archive, files).unwrap();
        assert_eq!(names(&folder(&disc)), ["Game.cue", "evil.bin", "manifest"]);
        assert_eq!(folder(&disc).parent().unwrap(), bench.dir());
        assert_eq!(names(&bench.options.cache_dir), ["archived.discs"]);

        for tracks in [["a/One.bin", "b/ONE.BIN"], ["a/One.bin", "b/Manifest"]] {
            let files: Files<'_> = &[("Game.cue", CUE), (tracks[0], b"1"), (tracks[1], b"2")];
            let bench = Bench::new();
            let archive = bench.put_cd(kind, files);
            let error = bench.refused(&archive, files);
            assert!(
                matches!(error, RuntimeError::UnrepresentableName(_)),
                "{error}"
            );
        }
    }
}

// ---- refusals ------------------------------------------------------------------------------------------------

#[test]
fn what_the_archive_does_not_list_is_refused() {
    for kind in KINDS {
        let bench = Bench::new();
        let archive = bench.put_cd(kind, CD);
        type Change = fn(&mut DiscEntry);
        let changes: [Change; 4] = [
            |t| t.entry = "CD/Track 9.bin".into(),
            |t| t.size += 1,
            |t| t.crc32 = t.crc32.map(|crc| !crc),
            |t| t.crc32 = None,
        ];
        for change in changes {
            let (main, mut tracks) = wanted(CD);
            change(&mut tracks[1]);
            let error = archive_error(bench.refused_as(&source(&archive, main, tracks)));
            assert!(matches!(error, ArchiveError::Changed), "{error}");
        }
        // A folder is no file.
        let (main, mut tracks) = wanted(CD);
        tracks[0].entry = "CD".into();
        bench.refused_as(&source(&archive, main, tracks));
    }
}

#[test]
fn the_bounds_are_those_of_a_cd() {
    for kind in KINDS {
        let archive_size = kind.pack(CD).len() as u64;
        let limited = |limits: DiscLimits| {
            let mut bench = Bench::new();
            bench.limits = DiscLimits {
                wait: bench.limits.wait,
                ..limits
            };
            let archive = bench.put_cd(kind, CD);
            (bench, archive)
        };
        // What a solid `.7z` decodes for nothing counts too.
        let decoded = if kind == Kind::Zip {
            CD_BYTES
        } else {
            CD_BYTES + 5
        };
        let limits = DiscLimits {
            archive: archive_size,
            disc: decoded,
            ..DiscLimits::DEFAULT
        };
        let (bench, archive) = limited(limits);
        bench.extract(&archive, CD).unwrap();
        let (bench, archive) = limited(DiscLimits {
            archive: archive_size - 1,
            ..limits
        });
        let error = archive_error(bench.refused(&archive, CD));
        assert!(matches!(error, ArchiveError::FileTooLarge), "{error}");
        let (bench, archive) = limited(DiscLimits {
            disc: decoded - 1,
            ..limits
        });
        let error = archive_error(bench.refused(&archive, CD));
        assert!(matches!(error, ArchiveError::ContentTooLarge), "{error}");

        // The whole cache.
        let mut bench = Bench::new();
        let archive = bench.put_cd(kind, CD);
        bench.options.archive_cache_bytes = CD_BYTES - 1;
        let error = bench.refused(&archive, CD);
        assert!(
            matches!(&error, RuntimeError::CacheTooSmall { archive, needed, limit }
                if archive == kind.file() && *needed == CD_BYTES && *limit == CD_BYTES - 1),
            "{error}"
        );
        bench.options.archive_cache_bytes = CD_BYTES;
        bench.extract(&archive, CD).unwrap();
        // Already there: it takes no more room.
        bench.options.archive_cache_bytes = 1;
        assert!(bench.found(&archive, CD).is_some());
    }
}

#[test]
fn an_archive_that_cannot_be_read_is_said() {
    let bench = Bench::new();
    let reason = |name: &str, bytes: &[u8], files: Files<'_>| {
        archive_error(bench.refused(&bench.put(name, bytes), files))
    };
    let iso: Files<'_> = &[("Game.iso", b"some content")];
    let encrypted = support::encrypted_data("Game.iso", iso[0].1).build();
    let error = reason("Game.7z", &encrypted, iso);
    assert!(matches!(error, ArchiveError::Encrypted), "{error}");
    let mut encrypted = zipped(iso, CompressionMethod::Stored);
    let list = encrypted
        .windows(4)
        .position(|w| w == b"PK\x01\x02")
        .unwrap();
    encrypted[6] |= 1;
    encrypted[list + 8] |= 1;
    let error = reason("Game.zip", &encrypted, iso);
    assert!(matches!(error, ArchiveError::Encrypted), "{error}");
    let mut unknown = zipped(iso, CompressionMethod::Stored);
    unknown[8] = 95;
    unknown[list + 10] = 95;
    let error = reason("Game.zip", &unknown, iso);
    assert!(
        matches!(error, ArchiveError::UnsupportedMethod(_)),
        "{error}"
    );
    let zstd = support::zstd_method("Game.iso", iso[0].1).build();
    let error = reason("Game.7z", &zstd, iso);
    assert!(
        matches!(error, ArchiveError::UnsupportedMethod(_)),
        "{error}"
    );
    for name in ["Game.zip", "Game.7z"] {
        let error = reason(name, b"not an archive at all", iso);
        assert!(matches!(error, ArchiveError::Corrupt), "{error}");
    }
    fs::remove_file(bench.root.path().join("Game.zip")).unwrap();
    let gone = bench.find(&bench.root.path().join("Game.zip"), iso);
    let gone = archive_error(gone.unwrap_err());
    assert!(matches!(gone, ArchiveError::Io(_)), "{gone}");
}

#[test]
fn damaged_data_leaves_nothing() {
    let iso: Files<'_> = &[("Game.iso", b"some content")];
    let bench = Bench::new();
    let mut zip = zipped(iso, CompressionMethod::Stored);
    let at = zip.windows(12).position(|w| w == iso[0].1).unwrap();
    zip[at] ^= 1;
    let mut seven_zip = RawArchive::stored(iso);
    seven_zip.folders[0].packed[0][0] ^= 1;
    for (name, bytes) in [("Game.zip", zip), ("Game.7z", seven_zip.build())] {
        let archive = bench.put(name, &bytes);
        let error = archive_error(bench.extract(&archive, iso).unwrap_err());
        assert!(matches!(error, ArchiveError::Corrupt), "{name}: {error}");
        assert_eq!(visible(&bench.dir()), [""; 0], "{name}");
    }
}

/// The list of a `.zip` may announce fewer bytes than come out.
#[test]
fn an_entry_that_lies_about_its_size_is_refused() {
    let data = vec![7; 200 * 1024];
    let files: Files<'_> = &[("Game.iso", &data)];
    let mut zip = zipped(files, CompressionMethod::Deflated);
    let list = zip.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    for at in [22, list + 24] {
        zip[at..at + 4].copy_from_slice(&100u32.to_le_bytes());
    }
    let bench = Bench::new();
    let archive = bench.put("Game.zip", &zip);
    let (mut main, tracks) = wanted(files);
    main.size = 100;
    let error = bench.extract_as(&source(&archive, main, tracks));
    let error = archive_error(error.unwrap_err());
    assert!(matches!(error, ArchiveError::Corrupt), "{error}");
    assert_eq!(visible(&bench.dir()), [""; 0]);
}

#[test]
fn a_cue_that_cannot_be_used_is_said_with_its_archive() {
    for kind in KINDS {
        let bench = Bench::new();
        let archive = bench.put_cd(kind, CD);
        let says = |fix: Option<&FixCue<'_>>| {
            let (main, tracks) = wanted(CD);
            let source = DiscSource {
                archive: &archive,
                main,
                tracks,
                fix_cue: fix,
            };
            let error = bench.extract_as(&source).unwrap_err();
            assert_eq!(visible(&bench.dir()), [""; 0], "{error}");
            match error {
                RuntimeError::DiscSheet { archive, reason } => {
                    assert_eq!(archive, kind.file());
                    reason
                }
                other => panic!("{other}"),
            }
        };
        assert_eq!(says(Some(&|_, _| Err("pas bon".into()))), "pas bon");
        for cited in [vec![], vec![3], vec![0, usize::MAX]] {
            says(Some(&move |_, _| {
                Ok(FixedCue {
                    text: Vec::new(),
                    cited: cited.clone(),
                })
            }));
        }
        says(None);

        let missing: Files<'_> = &[("Game.cue", CUE), ("Track 1.bin", b"first")];
        let archive = bench.put_cd(kind, missing);
        let error = bench.extract(&archive, missing).unwrap_err().to_string();
        let name = kind.file();
        assert_eq!(
            error,
            format!(
                "{name}: the .cue file references \"Track 2.bin\", which the archive does not hold"
            )
        );
        let big = vec![b' '; 64 * 1024 + 1];
        let big: Files<'_> = &[("Game.cue", &big), ("Track 1.bin", b"first")];
        let archive = bench.put_cd(kind, big);
        let error = bench.extract(&archive, big).unwrap_err();
        assert!(matches!(error, RuntimeError::DiscSheet { .. }), "{error}");
    }
}

/// Windows and the names on disk ignore spaces and dots at the end.
#[test]
fn a_cue_is_known_by_its_name_on_disk() {
    let big = vec![b' '; 64 * 1024 + 1];
    let track = ("Track 1.bin", &b"first"[..]);
    let any = |_: &[u8], _: &[(String, String)]| {
        Ok(FixedCue {
            text: b"fixed".to_vec(),
            cited: vec![0],
        })
    };
    for kind in KINDS {
        let bench = Bench::new();
        let refused = |cue: (&str, &[u8]), fix: Option<&FixCue<'_>>| {
            let archive = bench.put_cd(kind, &[cue, track]);
            let entry = |(name, data): (&str, &[u8])| DiscEntry {
                entry: name.to_owned(),
                size: data.len() as u64,
                crc32: Some(crc32fast::hash(data)),
            };
            let error = bench.refused_as(&DiscSource {
                archive: &archive,
                main: entry(cue),
                tracks: vec![entry(track)],
                fix_cue: fix,
            });
            assert!(matches!(error, RuntimeError::DiscSheet { .. }), "{error}");
        };
        for name in ["Game.cue ", "Game.cue.", "CD/Game.CUE. ."] {
            refused((name, CUE), None);
            refused((name, &big), Some(&any));
        }
        // Whatever its name, it is read whole.
        refused(("Game.txt", &big), Some(&any));
    }
}

/// Cut at the end, they would all have one name.
#[test]
fn long_names_stay_distinct_and_do_not_change() {
    let title = "A very long title, ".repeat(8);
    let [cue, first, second] = [".cue", " (Track 1).bin", " (Track 2).bin"]
        .map(|end| format!("{}{end}", title.trim_end_matches([' ', ','])));
    let sheet = format!("FILE \"{first}\" BINARY\nFILE \"{second}\" BINARY\n");
    let in_folder = format!("CD/{first}");
    let files: Files<'_> = &[
        (&cue, sheet.as_bytes()),
        (&in_folder, b"first"),
        (&second, b"second track"),
    ];
    for kind in KINDS {
        let bench = Bench::new();
        let archive = bench.put_cd(kind, files);
        let disc = bench.extract(&archive, files).unwrap();
        let (dir, path) = (folder(&disc), disc.content().to_owned());
        let made = names(&dir);
        assert_eq!(made.len(), 4, "{made:?}");
        assert!(made.iter().all(|name| name.len() <= 120), "{made:?}");
        assert_eq!(path.extension().unwrap(), "cue");
        let mut tracks: Vec<Vec<u8>> = made
            .iter()
            .filter(|name| name.ends_with(".bin"))
            .map(|name| fs::read(dir.join(name)).unwrap())
            .collect();
        tracks.sort();
        assert_eq!(tracks, [&b"first"[..], b"second track"]);
        drop(disc);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(bench.extract(&archive, files).unwrap().content(), path);
        assert_eq!(names(&dir), made);

        // One long name in two folders is still one name.
        let twice = format!("Other/{first}");
        let files: Files<'_> = &[("Game.cue", CUE), (&in_folder, b"1"), (&twice, b"2")];
        let bench = Bench::new();
        let archive = bench.put_cd(kind, files);
        let error = bench.refused(&archive, files);
        assert!(
            matches!(error, RuntimeError::UnrepresentableName(_)),
            "{error}"
        );
    }
}

/// Names written by a DOS or an old Windows program: the archive does not say how to read them (no UTF-8 flag). No core
/// is handed a name with a replacement character.
#[test]
fn unreadable_letters_become_underscores_on_disk() {
    let put = |bench: &Bench, names: [&[u8]; 3]| {
        let data: [&[u8]; 3] = [b"any", b"first", b"second track"];
        let entries = [0, 1, 2].map(|k| (names[k], data[k], None));
        let archive = bench.put("Game.zip", &crate::content::tests::build_zip(&entries));
        let [main, first, second] = [0, 1, 2].map(|k| DiscEntry {
            entry: String::from_utf8_lossy(names[k]).into_owned(),
            size: data[k].len() as u64,
            crc32: Some(crc32fast::hash(data[k])),
        });
        (archive, main, vec![first, second])
    };
    // The names on disk, once extracted, deleted, then extracted again.
    let extracted = |names_in: [&[u8]; 3]| {
        let bench = Bench::new();
        let (archive, main, tracks) = put(&bench, names_in);
        let given = RefCell::new(Vec::new());
        let fix = |_: &[u8], tracks: &[(String, String)]| {
            *given.borrow_mut() = tracks.to_vec();
            Ok(FixedCue {
                text: b"fixed".to_vec(),
                cited: vec![0, 1],
            })
        };
        let entries: Vec<String> = tracks.iter().map(|t| t.entry.clone()).collect();
        let source = DiscSource {
            archive: &archive,
            main,
            tracks,
            fix_cue: Some(&fix),
        };
        let disc = bench.extract_as(&source).unwrap();
        let (dir, path) = (folder(&disc), disc.content().to_owned());
        let made = names(&dir);
        assert!(!made.iter().any(|n| n.contains('\u{FFFD}')), "{made:?}");
        drop(disc);
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(bench.extract_as(&source).unwrap().content(), path);
        assert_eq!(names(&dir), made);
        // The caller still gets the names of the archive.
        let given = given.into_inner();
        assert!(given.iter().map(|(entry, _)| entry).eq(&entries));
        let [first, second] = [0, 1].map(|k| given[k].1.clone());
        assert_eq!(fs::read(dir.join(&first)).unwrap(), b"first");
        assert_eq!(fs::read(dir.join(&second)).unwrap(), b"second track");
        [
            path.file_name().unwrap().to_str().unwrap().into(),
            first,
            second,
        ]
    };
    assert_eq!(
        extracted([
            b"CD/\x90t\x82.cue",
            b"CD/Piste \x82 1.bin",
            b"Piste \x82 2.bin"
        ]),
        ["_t_.cue", "Piste _ 1.bin", "Piste _ 2.bin"]
    );
    // One name for two: the one that was changed is marked, whichever comes first.
    let [_, plain, marked] = extracted([b"Game.cue", b"Piste _.bin", b"PISTE \x82.bin"]);
    assert_eq!(plain, "Piste _.bin");
    assert!(marked.starts_with("PISTE _~") && marked.ends_with(".bin"));
    let [_, first, second] = extracted([b"Game.cue", b"PISTE \x82.bin", b"Piste _.bin"]);
    assert_eq!([&first, &second], [&marked, &plain]);
    let [_, first, second] = extracted([b"Game.cue", b"Piste _\x82.bin", b"Piste \x82_.bin"]);
    assert_ne!(first, second);

    // The archive itself has one name for both: nothing tells them apart.
    let bench = Bench::new();
    let (archive, main, tracks) = put(&bench, [b"Game.cue", b"Piste \x82.bin", b"Piste \x8A.bin"]);
    let error = bench.refused_as(&source(&archive, main, tracks));
    assert!(
        matches!(error, RuntimeError::UnrepresentableName(_)),
        "{error}"
    );
}

// ---- interruptions -------------------------------------------------------------------------------------------

#[test]
fn an_archive_changed_meanwhile_is_not_kept() {
    for kind in KINDS {
        let bench = Bench::new();
        let archive = bench.put_cd(kind, CD);
        let (main, tracks) = wanted(CD);
        let change = |cue: &[u8], tracks: &[(String, String)]| {
            // Another program saves it again, in place.
            fs::write(&archive, b"other").unwrap();
            fix(cue, tracks)
        };
        let source = DiscSource {
            archive: &archive,
            main,
            tracks,
            fix_cue: Some(&change),
        };
        let error = archive_error(bench.extract_as(&source).unwrap_err());
        assert!(matches!(error, ArchiveError::Changed), "{error}");
        assert_eq!(visible(&bench.dir()), [""; 0]);
        // Then it is gone.
        bench.put_cd(kind, CD);
        let (main, tracks) = wanted(CD);
        let gone = |cue: &[u8], tracks: &[(String, String)]| {
            let _ = fs::rename(&archive, archive.with_extension("old"));
            fix(cue, tracks)
        };
        if cfg!(unix) {
            let source = DiscSource {
                archive: &archive,
                main,
                tracks,
                fix_cue: Some(&gone),
            };
            let error = archive_error(bench.extract_as(&source).unwrap_err());
            assert!(matches!(error, ArchiveError::Changed), "{error}");
        }
    }
}

#[test]
fn a_cancellation_at_any_time_leaves_what_was_there() {
    let big = vec![7; 300 * 1024];
    let files: Files<'_> = &[
        ("Game.cue", b"FILE \"A.bin\" BINARY"),
        ("A.bin", &big),
        ("B.bin", b"b"),
    ];
    for kind in KINDS {
        let bench = Bench::new();
        let archive = bench.put_cd(kind, files);
        // An unusable folder is there: it stays until the new one is ready.
        let disc = bench.extract(&archive, files).unwrap();
        let (dir, name) = (folder(&disc), key(&disc));
        drop(disc);
        fs::remove_file(dir.join("manifest")).unwrap();
        for at in 1.. {
            test_point::COUNT.set(0);
            test_point::CANCEL_AT.set(at);
            let result = bench.extract(&archive, files);
            test_point::CANCEL_AT.set(0);
            if test_point::COUNT.get() < at {
                assert!(at > 7, "{at}");
                result.unwrap();
                break;
            }
            assert!(result.unwrap_err().is_cancelled(), "{kind:?} at {at}");
            assert_eq!(visible(&bench.dir()), [&*name], "{kind:?} at {at}");
            assert_eq!(names(&dir), ["A.bin", "Game.cue"], "{kind:?} at {at}");
            bench.cancel.store(false, Ordering::Relaxed);
        }
        bench.cancel.store(true, Ordering::Relaxed);
        assert!(bench.find(&archive, files).unwrap_err().is_cancelled());
    }
}

#[test]
fn a_full_disk_is_said_and_leaves_nothing() {
    for kind in KINDS {
        let bench = Bench::new();
        let archive = bench.put_cd(kind, CD);
        test_point::WRITES.set(0);
        test_point::WRITE_ERROR.set(Some(io::ErrorKind::StorageFull));
        let result = bench.extract(&archive, CD);
        test_point::WRITE_ERROR.set(None);
        let error = archive_error(result.unwrap_err());
        assert!(matches!(error, ArchiveError::DiskFull), "{error}");
        assert_eq!(visible(&bench.dir()), [""; 0]);
    }
}

#[test]
fn a_kill_at_any_step_leaves_a_whole_cd_or_none() {
    // Side by side: the four have nothing in common, and wait for the disk together.
    let kill = |kind, damaged: bool| {
        for at in 1.. {
            let bench = Bench::new();
            let archive = bench.put_cd(kind, CD);
            if damaged {
                let dir = folder(&bench.extract(&archive, CD).unwrap());
                fs::write(dir.join("Track 1.bin"), b"").unwrap();
            }
            let (done, steps) = stopped_at(at, || bench.extract(&archive, CD).map(drop));
            if let Some(disc) = bench.found(&archive, CD) {
                assert_is_cd(&disc);
            }
            let disc = bench.extract(&archive, CD).unwrap();
            assert_is_cd(&disc);
            assert_eq!(visible(&bench.dir()), [key(&disc)], "{kind:?} at {at}");
            if let Some(result) = done {
                result.unwrap();
                assert!(steps >= 10, "{steps}");
                break;
            }
        }
    };
    std::thread::scope(|scope| {
        for (kind, damaged) in KINDS.into_iter().flat_map(|k| [(k, false), (k, true)]) {
            let kill = &kill;
            std::thread::Builder::new()
                .name(format!("{kind:?} damaged {damaged}"))
                .spawn_scoped(scope, move || kill(kind, damaged))
                .unwrap();
        }
    });
}

/// Windows refuses a rename while an antivirus reads the files.
#[test]
fn a_refused_rename_is_tried_again() {
    let bench = Bench::new();
    let archive = bench.put_cd(Kind::Zip, CD);
    REFUSED_RENAMES.set(2);
    SKIPPED_PAUSES.set(Duration::ZERO);
    assert_is_cd(&bench.extract(&archive, CD).unwrap());
    assert_eq!(REFUSED_RENAMES.get(), 0);
    assert_eq!(SKIPPED_PAUSES.get(), RENAME_PAUSE * 2);
    fs::remove_dir_all(bench.dir()).unwrap();
    REFUSED_RENAMES.set(u32::MAX);
    SKIPPED_PAUSES.set(Duration::ZERO);
    let result = bench.extract(&archive, CD);
    let tries = u32::MAX - REFUSED_RENAMES.replace(0);
    assert_eq!(tries, RENAME_TRIES);
    assert_eq!(SKIPPED_PAUSES.get(), RENAME_PAUSE * (RENAME_TRIES - 1));
    let error = archive_error(result.unwrap_err());
    assert!(matches!(error, ArchiveError::Io(_)), "{error}");
    assert_eq!(visible(&bench.dir()), [""; 0]);
}

#[test]
fn what_dead_processes_left_goes_the_rest_stays() {
    let bench = Bench::new();
    let archive = bench.put_cd(Kind::Zip, CD);
    let dir = bench.dir();
    let leave = |name: &str| {
        fs::create_dir_all(dir.join(name)).unwrap();
        fs::write(dir.join(name).join("Track 1.bin"), b"x").unwrap();
    };
    let live = "0a0a0a0a-5";
    let kept = [
        ".0a0a0a0a-5.new-7",
        ".Game.new-1",
        ".0b0b0b0b-6.new-x",
        ".0B0B0B0B-6.new-1",
        "0b0b0b0b-6",
        "notes",
    ];
    for name in kept {
        leave(name);
    }
    for name in [
        ".0a0a0a0a-5.evicted-7-0",
        ".0b0b0b0b-6.new-7",
        ".0b0b0b0b-6.new-7-3",
        ".0b0b0b0b-6.evicted-7-0",
    ] {
        leave(name);
    }
    // Being extracted by another window.
    let making = holds(&lock_file(&dir, live), false);
    let disc = bench.extract(&archive, CD).unwrap();
    let mut expected: Vec<String> = kept.iter().map(|n| (*n).to_owned()).collect();
    expected.push(key(&disc));
    expected.sort();
    assert_eq!(visible(&dir), expected);
    drop(making);
}

#[test]
fn the_progress_goes_to_the_total_with_names_without_folders() {
    for (kind, total) in [(Kind::Zip, CD_BYTES), (Kind::SevenZ, CD_BYTES + 5)] {
        let bench = Bench::new();
        let archive = bench.put_cd(kind, CD);
        let (main, tracks) = wanted(CD);
        let mut seen = Vec::new();
        let source = source(&archive, main, tracks);
        let mut progress =
            |p: PrepareProgress<'_>| seen.push((p.done, p.total, p.entry.to_owned()));
        let (options, cancel) = (&bench.options, &bench.cancel);
        extract_within(&source, options, bench.limits, &mut progress, cancel).unwrap();
        assert!(seen.is_sorted_by_key(|(done, ..)| *done), "{seen:?}");
        assert!(seen.iter().all(|(_, t, _)| *t == total), "{seen:?}");
        assert_eq!(seen[0].0, 0);
        assert_eq!(seen[seen.len() - 1], (total, total, "Track 3.bin".into()));
    }
}

// ---- two windows ---------------------------------------------------------------------------------------------

#[test]
fn a_cd_is_shared_by_those_who_play_and_kept_for_them() {
    let bench = Bench::new();
    let archive = bench.put_cd(Kind::Zip, CD);
    let playing = bench.extract(&archive, CD).unwrap();
    let clone = playing.clone();
    let lock = lock_file(&bench.dir(), &key(&playing));
    let free = || File::open(&lock).unwrap().try_lock().is_ok();
    assert_eq!(bench.found(&archive, CD).as_ref(), Some(&playing));
    drop(playing);
    assert!(!free(), "a clone lives");
    // Damaged while it is played: not replaced under the feet of the other window.
    let track = folder(&clone).join("Track 1.bin");
    fs::write(&track, b"").unwrap();
    assert!(is_in_use(bench.extract(&archive, CD)));
    assert!(track.exists());
    drop(clone);
    assert!(free());
    // Being extracted by another window.
    let making = holds(&lock, false);
    assert!(is_in_use(bench.find(&archive, CD)));
    assert!(is_in_use(bench.extract(&archive, CD)));
    drop(making);
    assert_is_cd(&bench.extract(&archive, CD).unwrap());
}

#[test]
fn a_cd_deleted_between_the_two_locks_is_extracted_again() {
    fn delete(dir: PathBuf, left: u32) {
        for name in visible(&dir) {
            fs::remove_dir_all(dir.join(name)).unwrap();
        }
        if left > 1 {
            BETWEEN_LOCKS.set(Some(Box::new(move || delete(dir, left - 1))));
        }
    }
    let bench = Bench::new();
    let archive = bench.put_cd(Kind::SevenZ, CD);
    for (times, works) in [(1, true), (2, true), (3, false)] {
        let dir = bench.dir();
        BETWEEN_LOCKS.set(Some(Box::new(move || delete(dir, times))));
        let result = bench.extract(&archive, CD);
        assert!(BETWEEN_LOCKS.take().is_none(), "called");
        match result {
            Ok(disc) => {
                assert!(works, "{times}");
                assert_is_cd(&disc);
            }
            Err(e) => {
                assert!(!works, "{times}");
                assert!(matches!(archive_error(e), ArchiveError::Changed));
            }
        }
        fs::remove_dir_all(bench.dir()).unwrap();
    }
}

#[test]
fn a_lock_taken_between_the_two_is_waited_for() {
    let bench = Bench::new();
    let archive = bench.put_cd(Kind::Zip, CD);
    let disc = bench.extract(&archive, CD).unwrap();
    let (dir, path) = (folder(&disc), lock_file(&bench.dir(), &key(&disc)));
    drop(disc);
    fs::remove_dir_all(dir).unwrap();
    let other = Rc::new(RefCell::new(None));
    let taken = Rc::clone(&other);
    BETWEEN_LOCKS.set(Some(Box::new(move || {
        *taken.borrow_mut() = Some(holds(&path, false));
    })));
    assert!(is_in_use(bench.extract(&archive, CD)));
    assert!(other.borrow_mut().take().is_some());
    assert_is_cd(&bench.extract(&archive, CD).unwrap());
}

/// A network share: played all the same, and nothing is deleted there.
#[test]
fn without_a_lock_the_cd_is_played_and_nothing_is_deleted() {
    let bench = Bench::new();
    let archive = bench.put_cd(Kind::Zip, CD);
    let disc = bench.extract(&archive, CD).unwrap();
    let (dir, name) = (folder(&disc), key(&disc));
    drop(disc);
    let lock = lock_file(&bench.dir(), &name);
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    let lines = logged(|| assert_is_cd(&bench.found(&archive, CD).unwrap()));
    assert!(
        lines.iter().any(|l| l.contains("without a lock")),
        "{lines:?}"
    );
    let left = format!(".{name}.new-7");
    fs::create_dir(bench.dir().join(&left)).unwrap();
    fs::write(dir.join("Track 1.bin"), b"").unwrap();
    assert_is_cd(&bench.extract(&archive, CD).unwrap());
    let aside = work_lock::evicted_dir_name(&name, 0);
    let mut expected = [name, left, aside.clone()];
    expected.sort();
    assert_eq!(visible(&bench.dir()), expected);
    assert_eq!(
        fs::read(bench.dir().join(aside).join("Track 2.bin")).unwrap(),
        b"second track"
    );
}

/// Another window extracts the same CD and plays it, while this one was still extracting.
#[test]
fn without_a_lock_a_cd_made_meanwhile_is_not_replaced() {
    let bench = Bench::new();
    let archive = bench.put_cd(Kind::Zip, CD);
    let disc = bench.extract(&archive, CD).unwrap();
    let (dir, name) = (folder(&disc), key(&disc));
    drop(disc);
    fs::remove_dir_all(&dir).unwrap();
    let lock = lock_file(&bench.dir(), &name);
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    let other = |cue: &[u8], tracks: &[(String, String)]| {
        assert_is_cd(&bench.extract(&archive, CD).unwrap());
        fs::write(dir.join("Track 1.bin"), b"MARK!").unwrap();
        fix(cue, tracks)
    };
    let (main, tracks) = wanted(CD);
    let source = DiscSource {
        archive: &archive,
        main,
        tracks,
        fix_cue: Some(&other),
    };
    let disc = bench.extract_as(&source).unwrap();
    assert_eq!(folder(&disc), dir);
    assert_eq!(fs::read(dir.join("Track 1.bin")).unwrap(), b"MARK!");
    assert_eq!(visible(&bench.dir()), [name]);
}

// ---- deleted on request --------------------------------------------------------------------------------------

/// What a process that is no more, or another one, has there.
fn leave(bench: &Bench, name: &str) -> PathBuf {
    let dir = bench.dir().join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Track 1.bin"), [1; 100]).unwrap();
    dir
}

#[test]
fn all_the_cds_go_except_those_in_use() {
    let bench = Bench::new();
    let cache = &bench.options.cache_dir;
    assert_eq!(extracted_discs(cache), DiscsUsage::default());
    assert_eq!(
        clear_extracted_discs(cache).unwrap(),
        DiscsCleared::default()
    );
    assert!(!cache.exists());
    let playing = bench.extract(&bench.put_cd(Kind::Zip, CD), CD).unwrap();
    let idle = bench.extract(&bench.put_cd(Kind::Zip, OTHER), OTHER);
    let idle = folder(&idle.unwrap());
    for name in [
        "notes",
        ".0A0A0A0A-5.new-7",
        // Not `0a0a0a0a`: where the case is ignored, it would be the folder above.
        ".0d0d0d0d-5.new-7",
        ".0a0a0a0a-5.evicted-7-0",
        ".0b0b0b0b-6.new-7",
    ] {
        leave(&bench, name);
    }
    fs::write(bench.dir().join("0c0c0c0c-7"), b"mine").unwrap();
    let making = holds(&lock_file(&bench.dir(), "0b0b0b0b-6"), false);
    let size = |dir: &Path| size_of(dir.to_owned());
    let (played, freed) = (size(&folder(&playing)), size(&idle));
    let usage = extracted_discs(cache);
    assert_eq!((usage.discs, usage.bytes), (2, played + freed + 300));

    let cleared = clear_extracted_discs(cache).unwrap();
    assert_eq!((cleared.removed, cleared.in_use), (1, 2));
    assert_eq!(cleared.freed, freed + 200);
    assert_is_cd(&playing);
    let name = key(&playing);
    let mut left = vec![&*name, ".0A0A0A0A-5.new-7", ".0b0b0b0b-6.new-7"];
    left.extend(["0c0c0c0c-7", "notes"]);
    left.sort();
    assert_eq!(visible(&bench.dir()), left);

    drop((playing, making));
    let cleared = clear_extracted_discs(cache).unwrap();
    assert_eq!((cleared.removed, cleared.in_use), (1, 0));
    assert_eq!(cleared.freed, played + 100);
    assert_eq!(extracted_discs(cache), DiscsUsage::default());
    assert_eq!(
        visible(&bench.dir()),
        [".0A0A0A0A-5.new-7", "0c0c0c0c-7", "notes"]
    );
    assert!(lock_file(&bench.dir(), &name).is_file(), "never deleted");
}

#[test]
fn a_cd_that_cannot_go_does_not_stop_the_others() {
    let bench = Bench::new();
    let cache = &bench.options.cache_dir;
    let stuck = folder(&bench.extract(&bench.put_cd(Kind::Zip, CD), CD).unwrap());
    let name = stuck.file_name().unwrap().to_str().unwrap().to_owned();
    let other = || {
        let made = bench.extract(&bench.put_cd(Kind::Zip, OTHER), OTHER);
        folder(&made.unwrap())
    };
    // No lock: another window may be playing it.
    let lock = lock_file(&bench.dir(), &name);
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    let gone = other();
    clear_extracted_discs(cache).unwrap_err();
    assert!(!gone.exists());
    assert_eq!(names(&stuck).len(), 4);
    fs::remove_dir(&lock).unwrap();
    // Something nobody of us put there.
    fs::create_dir(stuck.join("folder")).unwrap();
    let gone = other();
    let freed = size_of(gone.clone());
    let expected = DiscsCleared {
        removed: 1,
        freed,
        in_use: 0,
        kept: 1,
    };
    assert_eq!(clear_extracted_discs(cache).unwrap(), expected);
    assert!(!gone.exists());
    assert_eq!(names(&stuck).len(), 5);
    fs::remove_dir(stuck.join("folder")).unwrap();
    // A file open in another program, on Windows.
    REFUSED_RENAMES.set(u32::MAX);
    let cleared = clear_extracted_discs(cache);
    REFUSED_RENAMES.set(0);
    let expected = DiscsCleared {
        in_use: 1,
        ..DiscsCleared::default()
    };
    assert_eq!(cleared.unwrap(), expected);
    let archive = bench.put_cd(Kind::Zip, CD);
    assert_is_cd(&bench.found(&archive, CD).unwrap());
}

/// An `.sbi`, or a track the `.cue` does not cite: nobody could make it again.
#[test]
fn a_cd_with_a_file_of_the_user_is_not_cleared() {
    for (added, manifest) in [
        ("Game.sbi", true),
        ("Track 3.bin", true),
        ("Game.SBI", false),
    ] {
        let bench = Bench::new();
        let cache = &bench.options.cache_dir;
        let held = folder(&bench.extract(&bench.put_cd(Kind::Zip, CD), CD).unwrap());
        fs::write(held.join(added), b"mine").unwrap();
        if !manifest {
            fs::write(held.join("manifest"), b"x").unwrap();
        }
        let made = bench.extract(&bench.put_cd(Kind::Zip, OTHER), OTHER);
        let other = folder(&made.unwrap());
        let before = names(&held);
        let expected = DiscsCleared {
            removed: 1,
            freed: size_of(other.clone()),
            in_use: 0,
            kept: 1,
        };
        assert_eq!(clear_extracted_discs(cache).unwrap(), expected, "{added}");
        assert!(!other.exists(), "{added}");
        assert_eq!(names(&held), before, "{added}");
        let expected = DiscsUsage {
            discs: 1,
            bytes: size_of(held.clone()),
        };
        assert_eq!(extracted_discs(cache), expected);
        // Taken back by the user.
        fs::remove_file(held.join(added)).unwrap();
        let cleared = clear_extracted_discs(cache).unwrap();
        assert_eq!((cleared.removed, cleared.kept), (1, 0));
        assert_eq!(visible(&bench.dir()), [""; 0]);
    }
}

/// Neither the files of the system nor a manifest whose writing was cut.
#[test]
fn what_nobody_put_there_goes_with_the_cd() {
    for manifest in [true, false] {
        let bench = Bench::new();
        let dir = folder(&bench.extract(&bench.put_cd(Kind::Zip, CD), CD).unwrap());
        for name in [".DS_Store", "Thumbs.db", "Desktop.ini", ".manifest.tmp-42"] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        if !manifest {
            fs::remove_file(dir.join("manifest")).unwrap();
        }
        let cleared = clear_extracted_discs(&bench.options.cache_dir).unwrap();
        assert_eq!((cleared.removed, cleared.in_use), (1, 0));
        assert_eq!(visible(&bench.dir()), [""; 0]);
    }
}

#[cfg(unix)]
#[test]
fn nothing_goes_through_a_link() {
    use std::os::unix::fs::symlink;
    let bench = Bench::new();
    let cache = &bench.options.cache_dir;
    let dir = folder(&bench.extract(&bench.put_cd(Kind::Zip, CD), CD).unwrap());
    let mine = bench.root.path().join("mine");
    // In the folder of a CD.
    symlink(&mine, dir.join("link")).unwrap();
    let expected = DiscsCleared {
        kept: 1,
        ..DiscsCleared::default()
    };
    assert_eq!(clear_extracted_discs(cache).unwrap(), expected);
    fs::remove_file(dir.join("link")).unwrap();
    // In place of it.
    fs::rename(&dir, &mine).unwrap();
    symlink(&mine, &dir).unwrap();
    let cleared = clear_extracted_discs(cache).unwrap();
    assert_eq!(cleared, DiscsCleared::default());
    assert_eq!(extracted_discs(cache), DiscsUsage::default());
    // The folder of all of them.
    let away = bench.root.path().join("away");
    fs::remove_file(&dir).unwrap();
    fs::rename(&mine, &dir).unwrap();
    fs::rename(bench.dir(), &away).unwrap();
    symlink(&away, bench.dir()).unwrap();
    clear_extracted_discs(cache).unwrap_err();
    assert_eq!(extracted_discs(cache), DiscsUsage::default());
    assert_eq!(names(&away.join(dir.file_name().unwrap())).len(), 4);
}

#[test]
fn a_kill_while_deleting_hides_nothing_for_good() {
    for at in 1.. {
        let bench = Bench::new();
        let archive = bench.put_cd(Kind::Zip, CD);
        drop(bench.extract(&archive, CD).unwrap());
        let cache = &bench.options.cache_dir;
        let (done, steps) = stopped_at(at, || clear_extracted_discs(cache).unwrap());
        if let Some(disc) = bench.found(&archive, CD) {
            assert_is_cd(&disc);
        }
        clear_extracted_discs(cache).unwrap();
        assert_eq!(visible(&bench.dir()), [""; 0], "killed at {at}");
        if done.is_some() {
            assert!(steps >= 5, "{steps}");
            break;
        }
    }
}

/// A `.zip` does not wait for the `.7z` that the scan reads.
#[test]
fn only_a_7z_waits_for_the_gate() {
    let bench = Bench::new();
    let zip = bench.put_cd(Kind::Zip, CD);
    let gate = Arc::clone(&bench.options.decode_gate);
    let held = gate.lock().unwrap();
    bench.extract(&zip, CD).unwrap();
    let seven_zip = bench.put_cd(Kind::SevenZ, CD);
    let done = Cell::new(false);
    std::thread::scope(|scope| {
        let cancel = &bench.cancel;
        scope.spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            cancel.store(true, Ordering::Relaxed);
        });
        done.set(bench.find(&seven_zip, CD).unwrap_err().is_cancelled());
    });
    assert!(done.get());
    drop(held);
}

#[test]
fn an_empty_entry_is_extracted() {
    let mut raw = RawArchive::stored(&[("Game.cue", CUE), ("Track 1.bin", b"first")]);
    raw.entries
        .push(Entry::without_data("Track 2.bin", Data::EmptyFile));
    let files: Files<'_> = &[
        ("Game.cue", CUE),
        ("Track 1.bin", b"first"),
        ("Track 2.bin", b""),
    ];
    let bench = Bench::new();
    let archive = bench.put("Game.7z", &raw.build());
    let (main, mut tracks) = wanted(files);
    tracks[1].crc32 = None;
    let disc = bench.extract_as(&source(&archive, main, tracks)).unwrap();
    assert_eq!(fs::read(folder(&disc).join("Track 2.bin")).unwrap(), b"");
}

/// Those deleted to make room for other copies are in `eviction/tests.rs`.
#[test]
fn a_cd_makes_older_copies_go() {
    let mut bench = Bench::new();
    let archive = bench.put_cd(Kind::Zip, CD);
    let copies = bench.options.cache_dir.join("dosbox_pure").join("from-7z");
    fs::create_dir_all(&copies).unwrap();
    let put = |name: &str| {
        fs::write(copies.join(name), [0; 100]).unwrap();
        copies.join(name)
    };
    let old = put("Old.zip");
    bench.options.archive_cache_bytes = CD_BYTES + 99;
    let disc = bench.extract(&archive, CD).unwrap();
    assert!(!old.exists());
    // Now for a DOS game.
    let old = put("Old.zip");
    let options = &bench.options;
    let room = |bytes| Room {
        save_dir: &options.save_dir,
        cache_dir: &options.cache_dir,
        state_dir: &options.state_dir,
        bytes,
    };
    let taken = size_of(folder(&disc)) + 100;
    room(taken + 10).make(10, 0, None, &bench.cancel).unwrap();
    assert!(old.exists());
    room(taken + 9).make(10, 0, None, &bench.cancel).unwrap();
    assert!(!old.exists());
    assert_is_cd(&disc);
}
