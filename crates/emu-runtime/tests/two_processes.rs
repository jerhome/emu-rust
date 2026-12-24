//! Locks of the working copies and of the DOS copies between two real processes (design v8.1 §3.2, §3.3). No core: runs
//! on every system. The second window is this binary, started again.

#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use emu_runtime::{
    ContentSpec, MediaPolicy, MediaRules, MediaSet, PrepareOptions, PreparedLaunch, RuntimeError,
    UnprotectedCopy, clear_zip_copies, identity_request_for, prepare_launch, reset_work_dir,
    resolve_game_identity, zip_copy_path,
};
use test_dir::TestDir;

const ROOT: &str = "EMU_TEST_SECOND_WINDOW";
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

struct Window {
    child: Child,
    /// Closed, it ends the session.
    input: Option<ChildStdin>,
}

impl Window {
    fn open(root: &Path) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "zz_second_window", "--nocapture"])
            .env(ROOT, root)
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
    let reset = || reset_work_dir(&saves, &work);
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
