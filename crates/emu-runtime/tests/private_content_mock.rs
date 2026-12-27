// The mock core only builds on Unix.
#![cfg(unix)]
// `EnvGuard` calls `std::env::set_var`, which is `unsafe` (edition 2024).
#![allow(unsafe_code)]
//! The files of the player under a machine they added (design v8.6 §5): the core only ever gets copies, what it writes is
//! there at the next session, and an untouched copy leaves nothing behind.

#[path = "../../../tests/support/env_guard.rs"]
mod env_guard;
#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard};

use emu_runtime::{
    AddedRules, ContentSpec, Emulator, EmulatorOptions, MediaPolicy, MediaRules, MediaSet,
    MultiDisc, NullInput, NullSink, PrepareOptions, RuntimeError, StateWorkDir, UnprotectedCopy,
    WorkDirNotice, decode_state, identity_request_for, prepare_launch, reset_work_dir,
    resolve_game_identity,
};
use env_guard::EnvGuard;
use mock_core::Variant;
use sevenz::Method;
use test_dir::{TestDir, tmp_vars};

/// One libretro core per process (ADR 0008), and the environment is shared: tests must not overlap.
static LOCK: Mutex<()> = Mutex::new(());

const ROM: &[u8] = b"mock content: any bytes seed the image";
/// What `MOCK_WRITE_CONTENT` adds to the file.
const WROTE: &[u8] = b"mock-wrote\n";

struct Bench {
    // Fields drop in this order: the environment is restored before the folder goes and the lock is released.
    _env: EnvGuard,
    root: TestDir,
    core: PathBuf,
    _lock: MutexGuard<'static, ()>,
}

impl Bench {
    fn new(env: &[(&str, &str)]) -> Self {
        let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let core = mock_core::build(Variant::NeedFullpath);
        let root = TestDir::new();
        let tmp = root.private_tmp();
        let mut vars = tmp_vars(&tmp);
        vars.extend_from_slice(env);
        let env = EnvGuard::set(&vars);
        Self {
            _env: env,
            root,
            core,
            _lock: lock,
        }
    }

    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn put_zip(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in files {
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        self.put(name, writer.finish().unwrap().get_ref())
    }

    fn put_7z(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        self.put(name, &sevenz::write(Method::Lzma2, true, files, &[]))
    }

    fn options(&self) -> EmulatorOptions {
        options_in(self.root.path())
    }

    fn game_dir(&self) -> PathBuf {
        self.saves().join("Game.disks")
    }

    fn saves(&self) -> PathBuf {
        let id = emu_runtime::core_id_from_path(&self.core);
        self.options().save_dir.join(id)
    }

    fn load(&self, rom: &Path) -> Result<Emulator, RuntimeError> {
        let spec = ContentSpec::File(rom.to_path_buf());
        Emulator::load_content(&self.core, spec, self.options())
    }

    /// As a console of the 8.5: the core gets the file itself.
    fn load_in_place(&self, rom: &Path) -> Emulator {
        let options = EmulatorOptions {
            private_content: false,
            ..self.options()
        };
        Emulator::load_content(&self.core, ContentSpec::File(rom.to_path_buf()), options).unwrap()
    }

    fn load_computer(
        &self,
        images: &[PathBuf],
        multi_disc: MultiDisc,
    ) -> Result<Emulator, RuntimeError> {
        let set = MediaSet {
            name: "Game".into(),
            images: images.to_vec(),
            playlist: None,
            launch: None,
        };
        let rules = MediaRules {
            multi_disc,
            added: Some(AddedRules {
                extensions: vec!["st".into(), "img".into(), "bin".into()],
                disk_images: vec!["st".into(), "img".into()],
            }),
            ..MediaRules::new(MediaPolicy::WorkingCopy)
        };
        let spec = ContentSpec::Media { set, rules };
        Emulator::load_content(&self.core, spec, self.options())
    }

    /// Like the application: prepared first, then loaded.
    fn launch(
        &self,
        rom: &Path,
        extensions: &[&str],
        unprotected: UnprotectedCopy,
    ) -> Result<Emulator, RuntimeError> {
        self.launch_within(rom, extensions, unprotected, 1_000_000_000)
    }

    fn launch_within(
        &self,
        rom: &Path,
        extensions: &[&str],
        unprotected: UnprotectedCopy,
        archive_cache_bytes: u64,
    ) -> Result<Emulator, RuntimeError> {
        let spec = ContentSpec::File(rom.to_path_buf());
        let id = emu_runtime::core_id_from_path(&self.core);
        let options = EmulatorOptions {
            archive_cache_bytes,
            ..self.options()
        };
        let states = options.state_dir.join(&id);
        let saves = self.saves();
        let request = identity_request_for(&spec, &saves, &states);
        let identity =
            resolve_game_identity(&request).unwrap_or_else(|_| request.fallback_identity());
        let prepared = prepare_launch(
            &id,
            spec,
            &identity,
            &extensions
                .iter()
                .map(|e| (*e).to_owned())
                .collect::<Vec<_>>(),
            &PrepareOptions {
                save_dir: options.save_dir.clone(),
                cache_dir: options.cache_dir.clone(),
                state_dir: options.state_dir.clone(),
                archive_cache_bytes,
                unprotected,
                decode_gate: options.decode_gate.clone(),
            },
            &mut |_| {},
            &AtomicBool::new(false),
        )?;
        Emulator::load_prepared(&self.core, prepared, identity, options)
    }

    /// Nothing of the session is left but the locks, the names of the games and what the mock core writes itself.
    fn assert_nothing_left(&self, context: &str) {
        let left: Vec<String> = names(&self.saves())
            .into_iter()
            .filter(|n| !n.ends_with(".lock") && !n.starts_with("mock-") && n != ".emu-rust-games")
            .collect();
        assert_eq!(left, [""; 0], "{context}");
        let tmp = names(&self.root.private_tmp());
        assert_eq!(tmp, [""; 0], "{context}");
    }
}

fn options_in(root: &Path) -> EmulatorOptions {
    let data = root.join("data");
    EmulatorOptions {
        system_dir: data.join("system"),
        save_dir: data.join("saves"),
        cache_dir: data.join("cache"),
        state_dir: data.join("states"),
        assets_dir: data.join("assets"),
        private_content: true,
        ..EmulatorOptions::default()
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn play(emu: &mut Emulator) {
    for _ in 0..3 {
        emu.run_frame(&mut NullInput, &mut NullSink).unwrap();
    }
}

fn written(data: &[u8], times: usize) -> Vec<u8> {
    [data, &WROTE.repeat(times)].concat()
}

/// The core announces nothing: neither a disk interface nor a save.
#[test]
fn what_a_silent_core_wrote_is_there_at_the_next_session() {
    let bench = Bench::new(&[("MOCK_WRITE_CONTENT", "1")]);
    let rom = bench.put("Game.bin", ROM);
    let copy = bench.saves().join("Game.disks").join("Game.bin");
    for session in 1..=2 {
        let mut emu = bench.load(&rom).unwrap();
        play(&mut emu);
        drop(emu);
        assert_eq!(fs::read(&rom).unwrap(), ROM, "session {session}");
        assert_eq!(fs::read(&copy).unwrap(), written(ROM, session));
    }
}

const ROOT: &str = "EMU_TEST_SECOND_WINDOW";

/// The second window: plays `Game.bin` until it is killed or its input closes.
#[test]
fn zz_second_window() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
        return;
    };
    let core = mock_core::build(Variant::NeedFullpath);
    let spec = ContentSpec::File(root.join("Game.bin"));
    let mut emu = Emulator::load_content(&core, spec, options_in(&root)).unwrap();
    play(&mut emu);
    println!("\nready");
    let _ = std::io::stdin().read_line(&mut String::new());
    drop(emu);
}

struct Window {
    child: Child,
    /// Closed, it ends the session.
    input: Option<ChildStdin>,
}

impl Window {
    fn open(bench: &Bench) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "zz_second_window", "--nocapture"])
            .env(ROOT, bench.root.path())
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

type Load = fn(&Bench, &Path) -> Result<Emulator, RuntimeError>;

fn prepared_first(bench: &Bench, rom: &Path) -> Result<Emulator, RuntimeError> {
    bench.launch(rom, &["bin", "st", "m3u"], UnprotectedCopy::Refuse)
}

/// Whatever holds the game: the core writes on a copy, which is there at the next session.
#[test]
fn no_shape_of_the_game_is_ever_written_on() {
    const DISKS: [(&str, &[u8]); 2] = [("Game B.st", b"disk b"), ("Game A.st", b"disk a")];
    let in_archive = [
        ("readme.txt", &b"hello"[..]),
        ("roms/Inner.bin", ROM),
        ("Other.bin", b"no"),
    ];
    type Put = Box<dyn Fn(&Bench) -> Vec<PathBuf>>;
    // Extensions of the core; what is put, the content first; how it is loaded; the copies and what they start with.
    type Case = (&'static str, Put, Load, Vec<(&'static str, &'static [u8])>);
    let disks = vec![("Game A.st", DISKS[1].1), ("Game B.st", DISKS[0].1)];
    let cases: Vec<Case> = vec![
        (
            "bin",
            Box::new(|b| vec![b.put("Game.bin", ROM)]),
            Bench::load,
            vec![("Game.bin", ROM)],
        ),
        (
            "bin",
            Box::new(move |b| vec![b.put_zip("Game.zip", &in_archive)]),
            Bench::load,
            vec![("Inner.bin", ROM)],
        ),
        (
            "bin",
            Box::new(move |b| vec![b.put_7z("Game.7z", &in_archive)]),
            Bench::load,
            vec![("Inner.bin", ROM)],
        ),
        (
            "bin",
            Box::new(move |b| vec![b.put_7z("Game.7z", &in_archive)]),
            prepared_first,
            vec![("Inner.bin", ROM)],
        ),
        // Several floppies, for a core that takes a playlist.
        (
            "bin|st|m3u",
            Box::new(|b| vec![b.put_7z("Game.7z", &DISKS)]),
            prepared_first,
            disks.clone(),
        ),
        (
            "st|m3u",
            Box::new(|b| {
                let disks = DISKS.map(|(name, data)| b.put(name, data));
                let list = format!("{}\n{}\n", disks[1].display(), disks[0].display());
                let mut all = vec![b.put("Game.m3u", list.as_bytes())];
                all.extend(disks);
                all
            }),
            Bench::load,
            disks,
        ),
    ];
    for (i, (extensions, put, load, copies)) in cases.into_iter().enumerate() {
        let write = if copies.len() > 1 {
            "MOCK_WRITE_ENTRIES"
        } else {
            "MOCK_WRITE_CONTENT"
        };
        let bench = Bench::new(&[(write, "1"), ("MOCK_EXTENSIONS", extensions)]);
        let files = put(&bench);
        let before: Vec<Vec<u8>> = files.iter().map(|f| fs::read(f).unwrap()).collect();
        for session in 1..=2 {
            let mut emu = load(&bench, &files[0]).unwrap();
            play(&mut emu);
            assert_eq!(emu.has_kept_copy(), session == 2, "case {i}");
            drop(emu);
            for (file, before) in files.iter().zip(&before) {
                assert_eq!(
                    &fs::read(file).unwrap(),
                    before,
                    "case {i}: {}",
                    file.display()
                );
            }
            for (name, data) in &copies {
                let copy = fs::read(bench.game_dir().join(name)).unwrap();
                assert_eq!(copy, written(data, session), "case {i}: {name}");
            }
        }
        assert_eq!(names(&bench.root.private_tmp()), [""; 0], "case {i}");
    }
}

/// The core reads `.zip` itself: it gets the archive, whole.
#[test]
fn an_archive_the_core_reads_is_copied_whole() {
    let bench = Bench::new(&[("MOCK_WRITE_CONTENT", "1"), ("MOCK_EXTENSIONS", "bin|zip")]);
    let rom = bench.put_zip("Game.zip", &[("Inner.bin", ROM)]);
    let before = fs::read(&rom).unwrap();
    drop(bench.load(&rom).unwrap());
    assert_eq!(fs::read(&rom).unwrap(), before);
    let copy = fs::read(bench.game_dir().join("Game.zip")).unwrap();
    assert_eq!(copy, written(&before, 1));
}

#[test]
fn a_copy_nothing_was_written_on_leaves_no_trace() {
    type Put = fn(&Bench) -> PathBuf;
    const GAME: [(&str, &[u8]); 2] = [("readme.txt", b"hello"), ("Inner.bin", ROM)];
    const DISKS: [(&str, &[u8]); 2] = [("Game B.st", b"disk b"), ("Game A.st", b"disk a")];
    let cases: [(Put, Load); 6] = [
        (|b| b.put("Game.bin", ROM), Bench::load),
        (|b| b.put_zip("Game.zip", &GAME), Bench::load),
        (|b| b.put_7z("Game.7z", &GAME), Bench::load),
        (|b| b.put_7z("Game.7z", &GAME), prepared_first),
        (|b| b.put_7z("Game.7z", &DISKS), prepared_first),
        (
            |b| {
                b.put("Disk.st", b"disk");
                b.put("Other.st", b"other disk");
                b.put("Game.m3u", b"Disk.st\nOther.st\n")
            },
            Bench::load,
        ),
    ];
    for (i, (put, load)) in cases.into_iter().enumerate() {
        let context = format!("case {i}");
        let bench = Bench::new(&[("MOCK_EXTENSIONS", "bin|st|m3u")]);
        let mut emu = load(&bench, &put(&bench)).unwrap();
        assert!(bench.game_dir().is_dir(), "{context}");
        play(&mut emu);
        assert!(!emu.has_kept_copy() && emu.prepared_media().is_none());
        drop(emu);
        bench.assert_nothing_left(&context);
    }
}

#[test]
fn a_file_written_beside_the_copy_keeps_the_folder() {
    let bench = Bench::new(&[]);
    let rom = bench.put("Game.bin", ROM);
    let emu = bench.load(&rom).unwrap();
    fs::write(bench.game_dir().join("Game.nv"), b"high scores").unwrap();
    drop(emu);
    assert_eq!(
        fs::read(bench.game_dir().join("Game.nv")).unwrap(),
        b"high scores"
    );
    assert!(bench.load(&rom).unwrap().has_kept_copy());
}

#[test]
fn a_game_the_core_refuses_leaves_no_copy() {
    let bench = Bench::new(&[]);
    let rom = bench.put("Game.bin", ROM);
    let refuse = EnvGuard::set(&[("MOCK_ROTATION", "fail")]);
    assert!(bench.load(&rom).is_err());
    drop(refuse);
    bench.assert_nothing_left("refused");
}

#[test]
fn a_killed_session_is_taken_up_again() {
    let bench = Bench::new(&[]);
    let rom = bench.put("Game.bin", ROM);
    let copy = bench.game_dir().join("Game.bin");
    {
        let _write = EnvGuard::set(&[("MOCK_WRITE_CONTENT", "1")]);
        Window::open(&bench).kill();
    }
    assert_eq!(fs::read(&copy).unwrap(), written(ROM, 1));
    let emu = bench.load(&rom).unwrap();
    assert!(emu.has_kept_copy());
    drop(emu);
    assert_eq!(fs::read(&copy).unwrap(), written(ROM, 1), "kept as it was");
    // The other way round: killed before anything was written, compared at the end of the next session.
    assert!(reset_work_dir(&bench.saves(), &bench.game_dir(), &[]).unwrap());
    Window::open(&bench).kill();
    assert!(copy.is_file());
    drop(bench.load(&rom).unwrap());
    assert!(!bench.game_dir().exists());
}

#[test]
fn the_first_of_two_sessions_to_end_leaves_the_copy() {
    let bench = Bench::new(&[]);
    let rom = bench.put("Game.bin", ROM);
    let other = Window::open(&bench);
    drop(bench.load(&rom).unwrap());
    assert_eq!(fs::read(bench.game_dir().join("Game.bin")).unwrap(), ROM);
    other.close();
    assert!(!bench.game_dir().exists(), "the last one deletes it");
}

#[test]
fn an_archive_replaced_during_the_game_keeps_the_copy() {
    let bench = Bench::new(&[]);
    let rom = bench.put_zip("Game.zip", &[("Inner.bin", ROM)]);
    let emu = bench.load(&rom).unwrap();
    bench.put_zip("Game.zip", &[("Inner.bin", b"another version")]);
    drop(emu);
    assert_eq!(fs::read(bench.game_dir().join("Inner.bin")).unwrap(), ROM);
}

#[test]
fn a_game_replaced_after_a_write_says_so() {
    let bench = Bench::new(&[("MOCK_WRITE_CONTENT", "1")]);
    let rom = bench.put("Game.bin", ROM);
    let emu = bench.load(&rom).unwrap();
    assert_eq!(emu.work_dir_notice(), None);
    drop(emu);
    bench.put("Game.bin", b"another version of the game");
    let emu = bench.load(&rom).unwrap();
    assert_eq!(
        emu.work_dir().unwrap(),
        bench.saves().join("Game (2).disks")
    );
    let notice = emu.work_dir_notice();
    assert!(
        matches!(notice, Some(WorkDirNotice::SourceChanged { .. })),
        "{notice:?}"
    );
    drop(emu);
    let first = fs::read(bench.game_dir().join("Game.bin")).unwrap();
    assert_eq!(first, written(ROM, 1), "the older progress stays");
    let emu = bench.load(&rom).unwrap();
    assert_eq!(emu.work_dir_notice(), None, "said once");
}

/// The lock file cannot be opened: a folder has its place.
#[test]
fn without_a_lock_the_copy_is_played_and_never_deleted() {
    let bench = Bench::new(&[]);
    let rom = bench.put("Game.bin", ROM);
    fs::create_dir_all(bench.saves().join(".Game.disks.lock")).unwrap();
    let emu = bench.load(&rom).unwrap();
    assert!(!emu.is_unprotected());
    drop(emu);
    assert_eq!(fs::read(bench.game_dir().join("Game.bin")).unwrap(), ROM);
    let _write = EnvGuard::set(&[("MOCK_WRITE_CONTENT", "1")]);
    drop(bench.load(&rom).unwrap());
    assert_eq!(
        fs::read(bench.game_dir().join("Game.bin")).unwrap(),
        written(ROM, 1)
    );
    assert_eq!(fs::read(&rom).unwrap(), ROM);
}

/// A folder of saves that cannot be written, or an archive whose copy cannot be locked: the player is asked, then plays
/// on a temporary copy.
#[test]
fn a_copy_that_cannot_be_kept_is_asked_about() {
    use std::os::unix::fs::PermissionsExt;
    let bench = Bench::new(&[("MOCK_WRITE_CONTENT", "1")]);
    let rom = bench.put("Game.bin", ROM);
    let archive = bench.put_7z("Packed.7z", &[("Inner.bin", ROM)]);
    fs::create_dir_all(bench.saves().join(".Packed.disks.lock")).unwrap();
    let may_write = |mode| fs::set_permissions(bench.saves(), fs::Permissions::from_mode(mode));
    may_write(0o555).unwrap();
    if fs::write(bench.saves().join("root"), b"").is_ok() {
        eprintln!("SKIPPED a_copy_that_cannot_be_kept_is_asked_about: rights do not stop root");
        return;
    }
    for file in [&rom, &archive] {
        let before = fs::read(file).unwrap();
        let refused = bench.launch(file, &["bin"], UnprotectedCopy::Refuse);
        assert!(
            matches!(refused, Err(RuntimeError::UnprotectedCopy)),
            "{file:?}: {:?}",
            refused.err()
        );
        let mut emu = bench
            .launch(file, &["bin"], UnprotectedCopy::UseTemporary)
            .unwrap();
        play(&mut emu);
        assert!(emu.is_unprotected() && !emu.has_kept_copy());
        assert!(matches!(
            emu.save_state(0),
            Err(RuntimeError::UnprotectedSession)
        ));
        drop(emu);
        assert_eq!(fs::read(file).unwrap(), before);
    }
    may_write(0o755).unwrap();
    assert!(!bench.game_dir().exists());
    assert_eq!(names(&bench.root.private_tmp()), [""; 0]);
}

/// The box « C'est un ordinateur » ticked, then unticked: one copy, whatever the machine is.
#[test]
fn a_cartridge_and_a_computer_share_their_copy() {
    for zip in [false, true] {
        let bench = Bench::new(&[("MOCK_WRITE_CONTENT", "1"), ("MOCK_EXTENSIONS", "bin|st")]);
        // As a computer: both disks. As a cartridge: the first file.
        let (rom, copy) = if zip {
            let disks = [("Game A.st", ROM), ("Game B.st", b"disk b")];
            (bench.put_zip("Game.zip", &disks), "Game A.st")
        } else {
            (bench.put("Game.bin", ROM), "Game.bin")
        };
        let copy = bench.game_dir().join(copy);
        drop(bench.load(&rom).unwrap());
        assert_eq!(fs::read(&copy).unwrap(), written(ROM, 1));
        let one = MultiDisc::One { index: 0 };
        let emu = bench
            .load_computer(std::slice::from_ref(&rom), one)
            .unwrap();
        assert!(emu.has_kept_copy());
        drop(emu);
        assert_eq!(fs::read(&copy).unwrap(), written(ROM, 2), "ticked");
        drop(bench.load(&rom).unwrap());
        assert_eq!(fs::read(&copy).unwrap(), written(ROM, 3), "unticked");
        let second = MultiDisc::One {
            index: usize::from(zip),
        };
        drop(bench.load_computer(&[rom], second).unwrap());
        let folders: Vec<String> = names(&bench.saves())
            .into_iter()
            .filter(|n| n.ends_with(".disks"))
            .collect();
        assert_eq!(folders, ["Game.disks"]);
        if zip {
            let other = fs::read(bench.game_dir().join("Game B.st")).unwrap();
            assert_eq!(other, written(b"disk b", 1));
        }
    }
}

#[test]
fn states_follow_the_cartridge_and_not_its_copy() {
    let bench = Bench::new(&[]);
    let rom = bench.put("Game.bin", ROM);
    let computer = |rom: &Path| {
        let one = MultiDisc::One { index: 0 };
        bench.load_computer(&[rom.to_path_buf()], one).unwrap()
    };
    let mut emu = bench.load_in_place(&rom);
    emu.save_state(0).unwrap();
    drop(emu);
    let mut emu = computer(&rom);
    emu.save_state(1).unwrap();
    assert_eq!(emu.state_work_dir(0), Some(StateWorkDir::Changed));
    drop(emu);

    let mut emu = bench.load(&rom).unwrap();
    emu.load_state(0).unwrap();
    emu.load_state(1).unwrap();
    let state = emu.save_state(2).unwrap();
    let bytes = fs::read(state).unwrap();
    let (header, _) = decode_state(&bytes).unwrap();
    assert_eq!(header.work_dir.as_deref(), Some("none"));
    fs::write(bench.game_dir().join("Game.bin"), b"progress").unwrap();
    let dir = emu.work_dir_to_reset().unwrap().unwrap();
    drop(emu);

    bench.load_in_place(&rom).load_state(2).unwrap();
    let refused = computer(&rom).load_state(2);
    assert!(matches!(refused, Err(RuntimeError::StateOfOtherWorkDir)));

    assert!(reset_work_dir(&bench.saves(), &dir, &[]).unwrap());
    let mut emu = bench.load(&rom).unwrap();
    assert!(!emu.has_kept_copy());
    assert_eq!(fs::read(bench.game_dir().join("Game.bin")).unwrap(), ROM);
    emu.load_state(0).unwrap();
    emu.load_state(2).unwrap();
    // It holds the path of copies that are gone.
    let refused = emu.load_state(1);
    assert!(matches!(refused, Err(RuntimeError::StateOfOtherWorkDir)));
}

#[test]
fn making_room_never_deletes_a_written_copy() {
    let bench = Bench::new(&[]);
    let game = bench.put_7z("Game.7z", &[("Inner.bin", ROM)]);
    {
        let _write = EnvGuard::set(&[("MOCK_WRITE_CONTENT", "1")]);
        drop(bench.load(&game).unwrap());
    }
    let other = bench.put_7z("Other.7z", &[("Second.bin", b"another game")]);
    let emu = bench.launch_within(&other, &["bin"], UnprotectedCopy::Refuse, 1);
    drop(emu.unwrap());
    let copy = fs::read(bench.game_dir().join("Inner.bin")).unwrap();
    assert_eq!(copy, written(ROM, 1));
}

/// Every way an added computer gets its disks. `Game B` is found first in the folder of the player.
#[test]
fn an_added_computer_writes_on_the_copies_of_every_disk() {
    let cases = [
        ("st|m3u", "", MultiDisc::Playlist, "Game.m3u", 2),
        ("st", "ext", MultiDisc::DiskControl, "Game A.st", 2),
        ("st", "basic", MultiDisc::DiskControl, "Game A.st", 2),
        ("st", "", MultiDisc::One { index: 1 }, "Game B.st", 1),
    ];
    for (extensions, disk, multi_disc, content, known) in cases {
        let mut env = vec![("MOCK_EXTENSIONS", extensions), ("MOCK_WRITE_ENTRIES", "1")];
        if known == 1 {
            env.push(("MOCK_WRITE_CONTENT", "1"));
        }
        if !disk.is_empty() {
            env.extend([("MOCK_DISK", disk), ("MOCK_DISK_REPLACE_CLOSED", "1")]);
        }
        let bench = Bench::new(&env);
        let images = [
            bench.put("Game A.st", b"disk a"),
            bench.put("Game B.st", b"disk b"),
        ];
        for session in 1..=2 {
            let mut emu = bench.load_computer(&images, multi_disc).unwrap();
            play(&mut emu);
            let media = emu.prepared_media().unwrap();
            assert_eq!(
                media.content,
                bench.game_dir().join(content),
                "{multi_disc:?}"
            );
            assert_eq!(media.images.len(), known, "{multi_disc:?}");
            assert!(emu.has_kept_copy());
            assert_eq!(emu.game_name(), "Game");
            if let Some(mut disks) = emu.disks() {
                let paths = disks.slots().into_iter().map(|s| s.path.unwrap());
                let expected = ["Game A.st", "Game B.st"].map(|n| bench.game_dir().join(n));
                assert_eq!(paths.collect::<Vec<_>>(), expected, "{multi_disc:?}");
            }
            drop(emu);
            for (image, data) in images.iter().zip([b"disk a", b"disk b"]) {
                assert_eq!(fs::read(image).unwrap(), data, "{multi_disc:?}");
                let copy = bench.game_dir().join(image.file_name().unwrap());
                let times = if known == 1 && data == b"disk a" {
                    0
                } else {
                    session
                };
                assert_eq!(
                    fs::read(copy).unwrap(),
                    written(data, times),
                    "{multi_disc:?}"
                );
            }
        }
    }
}

#[test]
fn a_hard_disk_and_the_absolute_disks_of_a_playlist_are_copied() {
    let bench = Bench::new(&[
        ("MOCK_EXTENSIONS", "img|m3u"),
        ("MOCK_WRITE_ENTRIES", "1"),
        ("MOCK_WRITE_CONTENT", "1"),
    ]);
    let hard = bench.put("System.img", &[7; 300_000]);
    drop(
        bench
            .load_computer(std::slice::from_ref(&hard), MultiDisc::Playlist)
            .unwrap(),
    );
    assert_eq!(fs::read(&hard).unwrap(), [7; 300_000]);
    let copy = bench.game_dir().join("System.img");
    assert_eq!(fs::read(copy).unwrap(), written(&[7; 300_000], 1));

    assert!(reset_work_dir(&bench.saves(), &bench.game_dir(), &[]).unwrap());
    let other = bench.put("Other.img", b"second disk");
    let list = format!("{}\n{}\n", hard.display(), other.display());
    let list = bench.put("Game.m3u", list.as_bytes());
    let emu = bench.load_computer(&[list], MultiDisc::Playlist).unwrap();
    let copy = emu.work_dir().unwrap().join("Other.img");
    drop(emu);
    assert_eq!(fs::read(&hard).unwrap(), [7; 300_000]);
    assert_eq!(fs::read(&other).unwrap(), b"second disk");
    assert_eq!(fs::read(copy).unwrap(), written(b"second disk", 1));
}

/// The sheet of the core was wrong: said at the load, for the interface to ask which disk to start.
#[test]
fn a_core_without_a_disk_interface_is_told_apart() {
    let bench = Bench::new(&[("MOCK_EXTENSIONS", "st")]);
    let images = ["Game A.st", "Game B.st"].map(|n| bench.put(n, n.as_bytes()));
    let refused = bench.load_computer(&images, MultiDisc::DiskControl);
    assert!(matches!(refused, Err(RuntimeError::NoDiskControl)));
}
