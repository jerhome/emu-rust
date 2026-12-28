//! Locks of the working copies and of the DOS copies between two real processes (design v8.1 §3.2, §3.3). No core: runs
//! on every system. The second window is this binary, started again.

#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard};

use emu_runtime::{
    ContentSpec, DiscEntry, DiscLookup, DiscSource, ExtractedDisc, FixedCue, MediaPolicy,
    MediaRules, MediaSet, PrepareOptions, PreparedLaunch, RuntimeError, UnprotectedCopy,
    clear_extracted_discs, clear_zip_copies, extract_disc, find_disc, identity_request_for,
    prepare_launch, reset_work_dir, resolve_game_identity, zip_copy_path,
};
use test_dir::TestDir;

const ROOT: &str = "EMU_TEST_SECOND_WINDOW";
/// Format of the archive.
const CD_KIND: &str = "EMU_TEST_CD_KIND";
const HALFWAY: &str = "EMU_TEST_CD_HALFWAY";
const CORE: &str = "core";
const EXTENSIONS: [&str; 5] = ["st", "m3u", "zip", "exe", "msa"];

fn floppies(root: &Path) -> ContentSpec {
    ContentSpec::Media {
        set: MediaSet {
            name: "Game".into(),
            images: vec![root.join("Game.7z")],
            playlist: None,
            launch: None,
        },
        rules: MediaRules::new(MediaPolicy::WorkingCopy),
    }
}

fn dos(root: &Path) -> ContentSpec {
    ContentSpec::ZipCopy {
        archive: root.join("Dos.7z"),
    }
}

fn launch(root: &Path, spec: ContentSpec) -> Result<PreparedLaunch, RuntimeError> {
    launch_within(root, spec, 1_000_000_000)
}

fn launch_within(
    root: &Path,
    spec: ContentSpec,
    archive_cache_bytes: u64,
) -> Result<PreparedLaunch, RuntimeError> {
    let (saves, states) = (root.join("saves"), root.join("states"));
    let (saves_core, states_core) = (saves.join(CORE), states.join(CORE));
    let identity = resolve_game_identity(&identity_request_for(&spec, &saves_core, &states_core))?;
    let options = PrepareOptions {
        save_dir: saves,
        cache_dir: root.join("cache"),
        state_dir: states,
        archive_cache_bytes,
        unprotected: UnprotectedCopy::Refuse,
        decode_gate: Arc::new(Mutex::new(())),
    };
    let extensions = EXTENSIONS.map(str::to_owned);
    let never = AtomicBool::new(false);
    prepare_launch(
        CORE,
        spec,
        &identity,
        &extensions,
        &options,
        &mut |_| {},
        &never,
    )
}

/// A CD of one file. `making`: called when all of it has been written, before it gets its place.
fn play_cd(root: &Path, kind: &str, making: &dyn Fn()) -> Result<ExtractedDisc, RuntimeError> {
    let options = PrepareOptions {
        save_dir: root.join("saves"),
        cache_dir: root.join("cache"),
        state_dir: root.join("states"),
        archive_cache_bytes: 1_000_000_000,
        unprotected: UnprotectedCopy::Refuse,
        decode_gate: Arc::new(Mutex::new(())),
    };
    let entry = |(name, data): (&str, &[u8])| DiscEntry {
        entry: name.into(),
        size: data.len() as u64,
        crc32: Some(crc32fast::hash(data)),
    };
    let fix = |cue: &[u8], _: &[(String, String)]| {
        making();
        Ok(FixedCue {
            text: cue.to_vec(),
            cited: vec![0],
        })
    };
    let source = DiscSource {
        archive: &root.join(format!("Cd.{kind}")),
        main: entry(CD[0]),
        tracks: vec![entry(CD[1])],
        fix_cue: Some(&fix),
    };
    let never = AtomicBool::new(false);
    match find_disc(&source, &options, &never)? {
        DiscLookup::Extracted(disc) => Ok(disc),
        DiscLookup::Missing(_) => {
            extract_disc(&source, &options, &mut |_| {}, &never).map(|made| made.disc)
        }
    }
}

const CD: [(&str, &[u8]); 2] = [("Cd.cue", b"a sheet"), ("Cd.bin", b"a track")];

fn put_cd(root: &Path, kind: &str) {
    let bytes = if kind == "7z" {
        sevenz::write(sevenz::Method::Lzma2, true, &CD, &[])
    } else {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in CD {
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file(name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    };
    fs::write(root.join(format!("Cd.{kind}")), bytes).unwrap();
}

/// The second window: extracts a CD, then plays it. Asked to stop in the middle, it waits there.
#[test]
fn zz_second_window_with_a_cd() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    let kind = std::env::var(CD_KIND).unwrap();
    let stay = || {
        println!("\nready");
        let _ = std::io::stdin().read_line(&mut String::new());
    };
    let halfway = std::env::var_os(HALFWAY).is_some();
    let disc = play_cd(&root, &kind, &|| {
        if halfway {
            stay();
        }
    });
    let disc = disc.unwrap();
    if !halfway {
        stay();
    }
    drop(disc);
}

/// The second window: prepares both games, says so, then plays until it is killed or its input closes.
#[test]
fn zz_second_window() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    let playing = [floppies(&root), dos(&root)].map(|spec| launch(&root, spec).unwrap());
    println!("\nready");
    let _ = std::io::stdin().read_line(&mut String::new());
    drop(playing);
}

/// One test at a time. A process being started holds, until it becomes the other program, copies of all the files open
/// here: the locks another test has just released would still be taken.
fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(|e| e.into_inner())
}

struct Window {
    child: Child,
    /// Closed, it ends the session.
    input: Option<ChildStdin>,
}

impl Window {
    fn open(root: &Path) -> Self {
        Self::run(root, "zz_second_window", &[])
    }

    fn run(root: &Path, test: &str, env: &[(&str, &str)]) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env(ROOT, root)
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(
            output.any(|line| line.unwrap() == "ready"),
            "the second window failed"
        );
        // Read to the end: the child must not block on a full pipe, nor fail on a closed one.
        std::thread::spawn(move || output.for_each(drop));
        Self { child, input }
    }

    fn close(mut self) {
        drop(self.input.take());
        assert!(self.child.wait().unwrap().success());
    }

    fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn two_windows_share_the_copies_and_neither_deletes_those_of_the_other() {
    let _alone = alone();
    let root = TestDir::new();
    let root = root.path();
    let disks = [("A.st", &b"disk a"[..]), ("B.st", b"disk b")];
    let archive = sevenz::write(sevenz::Method::Lzma2, true, &disks, &[]);
    fs::write(root.join("Game.7z"), archive).unwrap();
    // Dates of their own: the versions have the same size.
    let put_dos = |program: &[u8], day: u64| {
        let bytes = sevenz::write(sevenz::Method::Copy, true, &[("GAME.EXE", program)], &[]);
        fs::write(root.join("Dos.7z"), bytes).unwrap();
        let file = fs::File::options().write(true).open(root.join("Dos.7z"));
        let date = std::time::UNIX_EPOCH + std::time::Duration::from_secs(day * 86_400);
        file.unwrap().set_modified(date).unwrap();
    };
    put_dos(b"version 1", 1);
    let (saves, cache) = (root.join("saves").join(CORE), root.join("cache").join(CORE));
    let work = saves.join("Game.disks");
    let copy = zip_copy_path(&cache, "Dos");
    let reset = || reset_work_dir(&saves, &work, &[]);
    let in_use = |result: Result<bool, RuntimeError>| {
        matches!(result, Err(RuntimeError::WorkingCopiesInUse { .. }))
    };

    let other = Window::open(root);
    let made = fs::read(&copy).unwrap();
    assert!(in_use(reset()));
    let cleared = clear_zip_copies(&cache).unwrap();
    assert_eq!((cleared.removed, cleared.in_use), (0, 1));
    // Both play the same games.
    drop([floppies(root), dos(root)].map(|spec| launch(root, spec).unwrap()));
    // The archive changes: its copy is not replaced under the feet of the other window.
    put_dos(b"version 2", 2);
    assert!(matches!(
        launch(root, dos(root)),
        Err(RuntimeError::WorkingCopiesInUse { .. })
    ));
    assert_eq!(fs::read(&copy).unwrap(), made);
    assert_eq!(fs::read(work.join("A.st")).unwrap(), b"disk a");
    other.close();
    drop(launch(root, dos(root)).unwrap());
    assert_ne!(fs::read(&copy).unwrap(), made);

    // A window that dies releases everything.
    Window::open(root).kill();
    assert!(reset().unwrap());
    let cleared = clear_zip_copies(&cache).unwrap();
    assert_eq!((cleared.removed, cleared.in_use), (1, 0));
}

/// Room is needed: the copies of the game played in the other window are intact and the oldest ones.
#[test]
fn a_window_does_not_make_room_with_the_copies_of_the_other() {
    let _alone = alone();
    let root = TestDir::new();
    let root = root.path();
    let disk = [7; 5000];
    for (name, file) in [
        ("Game.7z", "A.st"),
        ("Dos.7z", "GAME.EXE"),
        ("New.7z", "N.st"),
    ] {
        let bytes = sevenz::write(sevenz::Method::Lzma2, true, &[(file, &disk)], &[]);
        fs::write(root.join(name), bytes).unwrap();
    }
    let (saves, cache) = (root.join("saves").join(CORE), root.join("cache").join(CORE));
    let copies = [saves.join("Game.disks"), zip_copy_path(&cache, "Dos")];
    let new = || {
        let mut spec = floppies(root);
        if let ContentSpec::Media { set, .. } = &mut spec {
            set.name = "New".into();
            set.images = vec![root.join("New.7z")];
        }
        // This one alone.
        drop(launch_within(root, spec, 6000).unwrap());
        fs::remove_dir_all(saves.join("New.disks")).unwrap();
    };
    let other = Window::open(root);
    new();
    assert!(copies.iter().all(|copy| copy.exists()));
    other.close();
    new();
    assert!(!copies.iter().any(|copy| copy.exists()));
}

/// Folders of CDs, being made or finished.
fn cd_folders(root: &Path) -> Vec<String> {
    let items = fs::read_dir(root.join("cache").join("archived.discs")).into_iter();
    let mut names: Vec<String> = items
        .flatten()
        .map(|item| item.unwrap().file_name().into_string().unwrap())
        .filter(|name| !name.ends_with(".lock"))
        .collect();
    names.sort();
    names
}

#[test]
fn two_windows_play_the_same_cd() {
    let _alone = alone();
    for kind in ["zip", "7z"] {
        let root = TestDir::new();
        let root = root.path();
        put_cd(root, kind);
        let other = Window::run(root, "zz_second_window_with_a_cd", &[(CD_KIND, kind)]);
        let disc = play_cd(root, kind, &|| panic!("already extracted")).unwrap();
        assert_eq!(fs::read(disc.content()).unwrap(), CD[0].1);
        let folder = disc.content().parent().unwrap().to_owned();
        drop(disc);
        // Damaged meanwhile: not replaced as long as the other one plays, even if it dies without a word.
        fs::remove_file(folder.join("manifest")).unwrap();
        let lock = folder.file_name().unwrap().to_str().unwrap();
        let lock = folder.with_file_name(format!(".{lock}.lock"));
        let is_free = || fs::File::open(&lock).unwrap().try_lock().is_ok();
        assert!(!is_free());
        other.kill();
        assert!(is_free());
        play_cd(root, kind, &|| {}).unwrap();
        assert_eq!(cd_folders(root).len(), 1);
    }
}

/// Neither to make room nor on request.
#[test]
fn a_window_does_not_delete_the_cd_of_the_other() {
    let _alone = alone();
    for kind in ["zip", "7z"] {
        let root = TestDir::new();
        let root = root.path();
        put_cd(root, kind);
        let image = [7u8; 5000];
        let bytes = sevenz::write(sevenz::Method::Lzma2, true, &[("New.iso", &image[..])], &[]);
        let archive = root.join("New.7z");
        fs::write(&archive, bytes).unwrap();
        let options = PrepareOptions {
            save_dir: root.join("saves"),
            cache_dir: root.join("cache"),
            state_dir: root.join("states"),
            archive_cache_bytes: 5000,
            unprotected: UnprotectedCopy::Refuse,
            decode_gate: Arc::new(Mutex::new(())),
        };
        let source = DiscSource {
            archive: &archive,
            main: DiscEntry {
                entry: "New.iso".into(),
                size: 5000,
                crc32: Some(crc32fast::hash(&image)),
            },
            tracks: Vec::new(),
            fix_cue: None,
        };
        let never = AtomicBool::new(false);
        // The size announced, then the one found out.
        let extract_new = || {
            let DiscLookup::Missing(offer) = find_disc(&source, &options, &never).unwrap() else {
                panic!("already there");
            };
            let made = extract_disc(&source, &options, &mut |_| {}, &never).unwrap();
            (offer.over_limit, made.over_limit)
        };
        let clear = || {
            let cleared = clear_extracted_discs(&options.cache_dir).unwrap();
            (cleared.removed, cleared.in_use)
        };
        let other = Window::run(root, "zz_second_window_with_a_cd", &[(CD_KIND, kind)]);
        let played = cd_folders(root);
        assert_eq!(played.len(), 1);
        let (offered, found_out) = extract_new();
        assert!(offered.is_some_and(|bytes| bytes > 5000));
        assert_eq!(offered, found_out);
        assert_eq!(cd_folders(root).len(), 2);
        assert_eq!(clear(), (1, 1));
        assert_eq!(cd_folders(root), played);
        // Dead, it holds nothing any more.
        other.kill();
        assert_eq!(extract_new(), (None, None));
        assert!(!cd_folders(root).contains(&played[0]));
        assert_eq!(clear(), (1, 0));
    }
}

/// The other window is extracting the CD: it is waited for, then found. Killed, it is replaced.
#[test]
fn a_cd_being_extracted_by_another_window_is_waited_for() {
    let _alone = alone();
    for (kind, killed) in [("zip", false), ("zip", true), ("7z", false), ("7z", true)] {
        let root = TestDir::new();
        let root = root.path();
        put_cd(root, kind);
        let env = [(CD_KIND, kind), (HALFWAY, "1")];
        let other = Window::run(root, "zz_second_window_with_a_cd", &env);
        let left = cd_folders(root);
        assert!(left.len() == 1 && left[0].contains(".new-"), "{left:?}");
        let made_here = AtomicBool::new(false);
        let disc = std::thread::scope(|scope| {
            let waiting = scope.spawn(|| {
                play_cd(root, kind, &|| {
                    made_here.store(true, std::sync::atomic::Ordering::Relaxed);
                })
            });
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert!(!waiting.is_finished());
            assert_eq!(cd_folders(root), left);
            if killed {
                other.kill();
            } else {
                other.close();
            }
            waiting.join().unwrap().unwrap()
        });
        assert_eq!(made_here.into_inner(), killed, "{kind}");
        assert_eq!(fs::read(disc.content()).unwrap(), CD[0].1);
        let folder = disc.content().parent().unwrap();
        assert_eq!(
            cd_folders(root),
            [folder.file_name().unwrap().to_str().unwrap()]
        );
    }
}
