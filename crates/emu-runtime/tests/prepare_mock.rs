// The mock core only builds on Unix.
#![cfg(unix)]
// `EnvGuard` calls `std::env::set_var`, which is `unsafe` (edition 2024).
#![allow(unsafe_code)]
//! `prepare_launch`, then `Emulator::load_prepared`, on a cartridge in a `.7z` (ADR 0027), with the mock core.
//! What needs no core is in `src/prepare/tests.rs`, which runs on every system.

#[path = "../../../tests/support/env_guard.rs"]
mod env_guard;
#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;
#[path = "../../../tests/support/zip.rs"]
mod zip;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use emu_runtime::{
    ArchiveError, CollectSink, ContentSpec, Emulator, EmulatorOptions, GameIdentity, JoypadButton,
    MediaPolicy, MediaRules, MediaSet, MemoryKind, NullInput, PrepareOptions, PreparedLaunch,
    RuntimeError, ScriptedInput, StateWorkDir, UnprotectedCopy, clear_zip_copies, decode_state,
    encode_state, identity_request_for, needs_preparation, prepare_launch, reset_work_dir,
    resolve_game_identity, sweep_stale_in, zip_copy_path,
};
use env_guard::EnvGuard;
use mock_core::Variant;
use sevenz::Method;
use test_dir::{TestDir, tmp_vars};

/// One libretro core per process (ADR 0008), and the environment is shared: tests must not overlap.
static LOCK: Mutex<()> = Mutex::new(());

const ROM: &[u8] = b"mock content: any bytes seed the image";
/// Extensions the mock core announces.
const EXTENSIONS: [&str; 3] = ["bin", "md", "mock"];

/// A folder of archives and data, with a temporary directory of its own (`TMPDIR`).
struct Bench {
    // Fields drop in this order: the environment is restored before the folder goes and the lock is released.
    _env: EnvGuard,
    tmp: PathBuf,
    root: TestDir,
    _lock: MutexGuard<'static, ()>,
}

impl Bench {
    fn new(env: &[(&str, &str)]) -> Self {
        let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = TestDir::new();
        let tmp = root.private_tmp();
        let mut vars = tmp_vars(&tmp);
        vars.extend_from_slice(env);
        let env = EnvGuard::set(&vars);
        Self {
            _env: env,
            tmp,
            root,
            _lock: lock,
        }
    }

    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    /// `Game (World).7z`: a text, the game, another game, in one solid block.
    fn archive(&self) -> PathBuf {
        let files = [
            ("readme.txt", &b"hello"[..]),
            ("roms/Inner.bin", ROM),
            ("second.bin", b"not this one"),
        ];
        let bytes = sevenz::write(Method::Lzma2, true, &files, &["roms"]);
        self.put("Game (World).7z", &bytes)
    }

    fn options(&self) -> EmulatorOptions {
        let data = self.root.path().join("data");
        EmulatorOptions {
            system_dir: data.join("system"),
            save_dir: data.join("saves"),
            cache_dir: data.join("cache"),
            state_dir: data.join("states"),
            assets_dir: data.join("assets"),
            ..EmulatorOptions::default()
        }
    }

    fn identity(&self, core: &Path, spec: &ContentSpec) -> GameIdentity {
        let id = emu_runtime::core_id_from_path(core);
        let options = self.options();
        let (saves, states) = (options.save_dir.join(&id), options.state_dir.join(&id));
        resolve_game_identity(&identity_request_for(spec, &saves, &states)).unwrap()
    }

    /// Like the application: prepared on another thread with the extensions of the `.info`.
    fn prepare(
        &self,
        core: &Path,
        rom: &Path,
        extensions: &[&str],
    ) -> (Result<PreparedLaunch, RuntimeError>, GameIdentity) {
        let spec = ContentSpec::File(rom.to_path_buf());
        self.prepare_spec(core, spec, extensions, UnprotectedCopy::Refuse)
    }

    fn prepare_spec(
        &self,
        core: &Path,
        spec: ContentSpec,
        extensions: &[&str],
        unprotected: UnprotectedCopy,
    ) -> (Result<PreparedLaunch, RuntimeError>, GameIdentity) {
        let identity = self.identity(core, &spec);
        let options = self.options();
        let options = PrepareOptions {
            save_dir: options.save_dir,
            cache_dir: options.cache_dir,
            state_dir: options.state_dir,
            archive_cache_bytes: options.archive_cache_bytes,
            unprotected,
            decode_gate: options.decode_gate,
        };
        let id = emu_runtime::core_id_from_path(core);
        let prepared = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    prepare_launch(
                        &id,
                        spec,
                        &identity,
                        &strings(extensions),
                        &options,
                        &mut |_| {},
                        &AtomicBool::new(false),
                    )
                })
                .join()
                .unwrap()
        });
        (prepared, identity)
    }

    fn launch(&self, core: &Path, rom: &Path) -> Result<Emulator, RuntimeError> {
        let (prepared, identity) = self.prepare(core, rom, &EXTENSIONS);
        Emulator::load_prepared(core, prepared?, identity, self.options())
    }

    fn launch_directly(&self, core: &Path, rom: &Path) -> Result<Emulator, RuntimeError> {
        let spec = ContentSpec::File(rom.to_path_buf());
        let identity = self.identity(core, &spec);
        Emulator::load_content_as(core, spec, identity, self.options())
    }

    fn relative(&self, path: &Path) -> PathBuf {
        path.strip_prefix(self.root.path()).unwrap().to_path_buf()
    }

    fn content_dirs(&self) -> Vec<PathBuf> {
        content_dirs(&self.tmp)
    }
}

fn content_dirs(tmp: &Path) -> Vec<PathBuf> {
    fs::read_dir(tmp)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect()
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn fingerprints(emu: &mut Emulator) -> Vec<u64> {
    let mut audio = CollectSink::default();
    (0..5)
        .map(|_| {
            emu.run_frame(&mut NullInput, &mut audio).unwrap();
            emu.frame().fingerprint()
        })
        .collect()
}

/// Everything a session shows of its game.
#[derive(Debug, PartialEq)]
struct Session {
    images: Vec<u64>,
    game_name: String,
    content_name: Option<String>,
    sram: PathBuf,
    state: PathBuf,
    work_dir: Option<PathBuf>,
}

/// Plays, checks that the game is one real file of a private folder, closes, checks that nothing is left.
fn play(bench: &Bench, mut emu: Emulator) -> Session {
    let dirs = bench.content_dirs();
    assert_eq!(dirs.len(), 1, "one private folder: {dirs:?}");
    assert_eq!(fs::read(dirs[0].join("Inner.bin")).unwrap(), ROM);
    let session = Session {
        images: fingerprints(&mut emu),
        game_name: emu.game_name().to_owned(),
        content_name: emu.content_name().map(str::to_owned),
        sram: bench.relative(&emu.sram_path()),
        state: bench.relative(&emu.state_path(0).unwrap()),
        work_dir: emu.work_dir().map(|d| bench.relative(&d)),
    };
    drop(emu);
    assert_eq!(bench.content_dirs(), [] as [PathBuf; 0], "left after close");
    session
}

/// Prepared then loaded, and loaded directly, each in a new installation: with both files in one, the second would be
/// the homonym of the first (`Game (World) (2)`).
fn sessions(variant: Variant, put: impl Fn(&Bench) -> PathBuf) -> Vec<Session> {
    let core = mock_core::build(variant);
    [Bench::launch, Bench::launch_directly]
        .iter()
        .map(|launch| {
            let bench = Bench::new(&[]);
            let rom = put(&bench);
            play(&bench, launch(&bench, &core, &rom).unwrap())
        })
        .collect()
}

fn put_zip(bench: &Bench) -> PathBuf {
    bench.put("Game (World).zip", &zip::build_zip("Inner.bin", ROM))
}

#[test]
fn a_7z_is_played_and_named_exactly_like_a_zip() {
    for variant in [Variant::Default, Variant::NeedFullpath] {
        let bench = Bench::new(&[]);
        let plain = bench.put("Plain.bin", ROM);
        let core = mock_core::build(variant);
        let images = fingerprints(&mut bench.launch_directly(&core, &plain).unwrap());
        drop(bench);
        // The zip goes through the preparation untouched.
        let zip = sessions(variant, put_zip);
        assert_eq!(zip[0].images, images);
        assert_eq!(zip[0].game_name, "Game (World)");
        assert_eq!(zip[0], zip[1]);
        assert_eq!(sessions(variant, Bench::archive), zip, "{variant:?}");
    }
}

fn sram(emu: &Emulator) -> Vec<u8> {
    emu.memory(MemoryKind::SaveRam).unwrap().to_vec()
}

/// The mock writes the number of the frame in its SRAM when Start is pressed.
fn write_sram(emu: &mut Emulator, frame: u64) {
    let mut start = ScriptedInput::new().press(0, JoypadButton::Start, frame..frame + 1);
    for _ in 0..5 {
        emu.run_frame(&mut start, &mut CollectSink::default())
            .unwrap();
    }
}

#[test]
fn saves_and_states_are_found_at_the_next_launch() {
    let bench = Bench::new(&[]);
    let archive = bench.archive();
    let core = mock_core::build(Variant::Default);
    let mut emu = bench.launch(&core, &archive).unwrap();
    let blank = sram(&emu);
    write_sram(&mut emu, 2);
    emu.save_state(3).unwrap();
    let (state, saved) = (emu.serialize_state().unwrap(), sram(&emu));
    assert_ne!(saved, blank);
    drop(emu);

    for launch in [Bench::launch, Bench::launch_directly] {
        let mut emu = launch(&bench, &core, &archive).unwrap();
        assert_eq!(sram(&emu), saved);
        emu.load_state(3).unwrap();
        assert_eq!(emu.serialize_state().unwrap(), state);
    }
}

/// Decision of 2026-12-23 (ADR 0027): another file of the same name is another game, whatever it holds. Its saves start
/// blank under `(2)` and those of the `.zip` are left alone, whether the `.zip` is still there or not.
#[test]
fn a_7z_launched_after_the_zip_of_the_same_name_is_its_homonym() {
    for zip_removed in [false, true] {
        let bench = Bench::new(&[]);
        let core = mock_core::build(Variant::Default);
        let zip = put_zip(&bench);
        let mut emu = bench.launch(&core, &zip).unwrap();
        let blank = sram(&emu);
        write_sram(&mut emu, 2);
        let state = emu.save_state(3).unwrap();
        let (srm, saved) = (emu.sram_path(), sram(&emu));
        assert_ne!(saved, blank);
        drop(emu);
        let state_bytes = fs::read(&state).unwrap();
        if zip_removed {
            fs::remove_file(&zip).unwrap();
        }

        let archive = bench.archive();
        let mut emu = bench.launch(&core, &archive).unwrap();
        assert_eq!(emu.game_name(), "Game (World) (2)", "{zip_removed}");
        assert_eq!(sram(&emu), blank);
        assert!(emu.load_state(3).is_err());
        write_sram(&mut emu, 4);
        emu.save_state(3).unwrap();
        let own = sram(&emu);
        assert_ne!(own, saved);
        drop(emu);
        assert_eq!(fs::read(&srm).unwrap(), saved);
        assert_eq!(fs::read(&state).unwrap(), state_bytes);

        // Each one finds its own again.
        let emu = bench.launch(&core, &archive).unwrap();
        assert_eq!(emu.game_name(), "Game (World) (2)");
        assert_eq!(sram(&emu), own);
        drop(emu);
        if !zip_removed {
            let emu = bench.launch(&core, &zip).unwrap();
            assert_eq!(emu.game_name(), "Game (World)");
            assert_eq!(sram(&emu), saved);
        }
    }
}

#[test]
fn a_core_that_reads_7z_gets_the_archive_itself() {
    let bench = Bench::new(&[("MOCK_EXTENSIONS", "bin|7z")]);
    let archive = bench.archive();
    let raw = bench.put("raw.bin", &fs::read(&archive).unwrap());
    let core = mock_core::build(Variant::Default);
    let expected = fingerprints(&mut bench.launch_directly(&core, &raw).unwrap());
    let spec = ContentSpec::File(archive.clone());
    assert!(!needs_preparation(&spec, &strings(&["bin", "7z"])));

    let (prepared, identity) = bench.prepare(&core, &archive, &["bin", "7z"]);
    let mut emu =
        Emulator::load_prepared(&core, prepared.unwrap(), identity, bench.options()).unwrap();
    assert!(bench.content_dirs().is_empty());
    assert_eq!(fingerprints(&mut emu), expected);
    drop(emu);
    let mut emu = bench.launch_directly(&core, &archive).unwrap();
    assert!(bench.content_dirs().is_empty());
    assert_eq!(fingerprints(&mut emu), expected);
}

/// The `.info` said `7z`, the binary does not: extracted while loading.
#[test]
fn a_7z_let_through_by_mistake_is_extracted_at_the_load() {
    let bench = Bench::new(&[]);
    let archive = bench.archive();
    let core = mock_core::build(Variant::Default);
    let (prepared, identity) = bench.prepare(&core, &archive, &["bin", "7z"]);
    let prepared = prepared.unwrap();
    assert!(bench.content_dirs().is_empty());
    let emu = Emulator::load_prepared(&core, prepared, identity, bench.options()).unwrap();
    assert_eq!(play(&bench, emu).game_name, "Game (World)");
}

#[test]
fn the_extensions_of_the_binary_have_the_last_word() {
    let bench = Bench::new(&[]);
    let archive = bench.archive();
    let core = mock_core::build(Variant::Default);
    let (prepared, identity) = bench.prepare(&core, &archive, &["txt"]);
    let prepared = prepared.unwrap();
    assert_eq!(bench.content_dirs().len(), 1);
    let error = Emulator::load_prepared(&core, prepared, identity, bench.options())
        .err()
        .expect("refused");
    assert!(
        matches!(&error, RuntimeError::PreparedFileRefused { name } if name == "readme.txt"),
        "{error}"
    );
    assert!(bench.content_dirs().is_empty());
}

#[test]
fn a_prepared_launch_given_up_leaves_nothing() {
    let bench = Bench::new(&[]);
    let core = mock_core::build(Variant::Default);
    let (prepared, _) = bench.prepare(&core, &bench.archive(), &EXTENSIONS);
    let prepared = prepared.unwrap();
    assert_eq!(bench.content_dirs().len(), 1);
    drop(prepared);
    assert!(bench.content_dirs().is_empty());
}

#[test]
fn an_archive_refused_at_a_direct_load_leaves_nothing() {
    let bench = Bench::new(&[]);
    let core = mock_core::build(Variant::Default);
    let bad = bench.put("Bad.7z", &sevenz::wrong_crc("a.bin", ROM).build());
    let error = bench.launch_directly(&core, &bad).err().expect("refused");
    assert_eq!(error.to_string(), "Bad.7z: damaged archive");
    assert!(bench.content_dirs().is_empty());
}

#[test]
fn a_direct_load_waits_for_the_gate_of_its_options() {
    let bench = Bench::new(&[]);
    let core = mock_core::build(Variant::Default);
    let archive = bench.archive();
    let spec = ContentSpec::File(archive);
    let identity = bench.identity(&core, &spec);
    let options = bench.options();
    assert_eq!(options, options.clone());
    assert_ne!(options, bench.options(), "another gate");
    let gate = Arc::clone(&options.decode_gate);
    let (released, held) = (AtomicBool::new(false), std::sync::Barrier::new(2));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let guard = gate.lock();
            held.wait();
            std::thread::sleep(Duration::from_millis(250));
            released.store(true, Ordering::SeqCst);
            drop(guard);
        });
        held.wait();
        let emu = Emulator::load_content_as(&core, spec, identity, options).unwrap();
        assert!(released.load(Ordering::SeqCst));
        assert!(gate.try_lock().is_ok(), "free while playing");
        drop(emu);
    });
}

/// What the session holds when a given message is logged.
#[derive(Debug, Clone)]
struct Seen {
    message: String,
    /// The folder of the game is there.
    there: bool,
    in_use: bool,
    /// Names of the lock files held.
    locked: Vec<String>,
}

struct Watch {
    root: PathBuf,
    tmp: PathBuf,
    seen: Arc<Mutex<Vec<Seen>>>,
}

/// Names of the lock files under `dir` that somebody holds.
fn locked(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for item in fs::read_dir(dir).into_iter().flatten() {
        let path = item.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            found.extend(locked(&path));
        } else if name.ends_with(".lock") && fs::File::open(&path).unwrap().try_lock().is_err() {
            found.push(name);
        }
    }
    found.sort();
    found
}

struct Message(String);

impl tracing::field::Visit for Message {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }
}

impl tracing::Subscriber for Watch {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        *m.level() <= tracing::Level::INFO
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, e: &tracing::Event<'_>) {
        let mut m = Message(String::new());
        e.record(&mut m);
        let dirs = content_dirs(&self.tmp);
        let there = dirs.iter().any(|d| d.join("Inner.bin").is_file());
        // A sweep would take the folder if it were not in use.
        let in_use = there && sweep_stale_in(&self.tmp, tomorrow()) == 0;
        self.seen.lock().unwrap().push(Seen {
            message: m.0,
            there,
            in_use,
            locked: locked(&self.root),
        });
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

fn tomorrow() -> SystemTime {
    SystemTime::now() + Duration::from_secs(25 * 3600)
}

/// Runs `f` and returns what the folder was at the only message containing `text`.
fn at_message(bench: &Bench, text: &str, f: impl FnOnce()) -> (bool, bool) {
    let seen = seen_at(bench, text, f);
    (seen.there, seen.in_use)
}

fn seen_at(bench: &Bench, text: &str, f: impl FnOnce()) -> Seen {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let watch = Watch {
        root: bench.root.path().join("data"),
        tmp: bench.tmp.clone(),
        seen: Arc::clone(&seen),
    };
    tracing::subscriber::with_default(watch, f);
    let seen = seen.lock().unwrap();
    let found: Vec<_> = seen.iter().filter(|s| s.message.contains(text)).collect();
    assert_eq!(found.len(), 1, "`{text}` in {seen:?}");
    found[0].clone()
}

/// This core says so once its library has been closed, and stays in memory (ADR 0022).
#[cfg(target_os = "linux")]
#[test]
fn the_folder_outlives_the_core_even_one_that_stays_in_memory() {
    let bench = Bench::new(&[]);
    let (archive, zip) = (
        bench.archive(),
        bench.put("Z.zip", &zip::build_zip("Inner.bin", ROM)),
    );
    let built = mock_core::build(Variant::NoDelete);
    for (n, rom) in [archive, zip].iter().enumerate() {
        // Said once per library.
        let core = bench.put(&format!("resident{n}.so"), &fs::read(&built).unwrap());
        let emu = bench.launch(&core, rom).unwrap();
        let state = at_message(&bench, "stayed in memory", || drop(emu));
        assert_eq!(state, (true, true), "{rom:?}");
        assert!(bench.content_dirs().is_empty());
        // A private copy of the library this time.
        play(&bench, bench.launch(&core, rom).unwrap());
    }
}

#[test]
fn the_folder_outlives_a_core_that_refuses_the_game() {
    let bench = Bench::new(&[("MOCK_LOAD_ERROR", "1")]);
    let core = mock_core::build(Variant::Default);
    let archive = bench.archive();
    // Said by `retro_deinit`.
    let state = at_message(&bench, "error after load", || {
        assert!(bench.launch(&core, &archive).is_err());
    });
    assert_eq!(state, (true, true));
    assert!(bench.content_dirs().is_empty());
}

#[test]
fn the_sweep_spares_a_game_being_played() {
    let bench = Bench::new(&[]);
    let core = mock_core::build(Variant::Default);
    let zip = bench.put("Z.zip", &zip::build_zip("Inner.bin", ROM));
    for rom in [bench.archive(), zip] {
        let emu = bench.launch(&core, &rom).unwrap();
        assert_eq!(sweep_stale_in(&bench.tmp, tomorrow()), 0, "{rom:?}");
        play(&bench, emu);
    }
}

const DISKS: [(&str, &str); 2] = [("MOCK_DISK", "ext"), ("MOCK_EXTENSIONS", "st|m3u")];

/// `Game.7z`: two disks, in one solid block.
fn disks(bench: &Bench) -> ContentSpec {
    let files = [("Game A.st", &b"disk a"[..]), ("Game B.st", b"disk b")];
    let bytes = sevenz::write(Method::Lzma2, true, &files, &[]);
    ContentSpec::Media {
        set: MediaSet {
            name: "Game".into(),
            images: vec![bench.put("Game.7z", &bytes)],
            playlist: None,
            launch: None,
        },
        rules: MediaRules::new(MediaPolicy::WorkingCopy),
    }
}

fn saves(bench: &Bench, core: &Path) -> PathBuf {
    let id = emu_runtime::core_id_from_path(core);
    bench.options().save_dir.join(id)
}

fn in_use(result: Result<bool, RuntimeError>) -> bool {
    matches!(result, Err(RuntimeError::WorkingCopiesInUse { game }) if game == "Game")
}

#[test]
fn disks_of_a_7z_are_locked_until_the_core_is_gone() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let spec = disks(&bench);
    assert!(needs_preparation(&spec, &strings(&["st", "m3u"])));
    let (prepared, identity) =
        bench.prepare_spec(&core, spec.clone(), &["st", "m3u"], UnprotectedCopy::Refuse);
    let work = saves(&bench, &core).join("Game.disks");
    // Held from the preparation, whatever thread it ran on.
    assert!(in_use(reset_work_dir(&saves(&bench, &core), &work, &[])));
    let options = bench.options();
    let emu = Emulator::load_prepared(&core, prepared.unwrap(), identity, options).unwrap();
    assert_eq!(emu.work_dir().as_deref(), Some(work.as_path()));
    let images = emu.prepared_media().unwrap().images.clone();
    assert_eq!(images, [work.join("Game A.st"), work.join("Game B.st")]);
    assert!(in_use(reset_work_dir(&saves(&bench, &core), &work, &[])));
    fs::write(&images[1], b"SAVED!").unwrap();
    drop(emu);
    // Without preparation, from the same copies.
    let identity = bench.identity(&core, &spec);
    let emu = Emulator::load_content_as(&core, spec, identity, bench.options()).unwrap();
    assert_eq!(fs::read(&images[1]).unwrap(), b"SAVED!");
    drop(emu);
    assert!(reset_work_dir(&saves(&bench, &core), &work, &[]).unwrap());
    assert!(bench.content_dirs().is_empty());
}

#[test]
fn a_refused_load_releases_the_copies() {
    let bench = Bench::new(&[DISKS[0], DISKS[1], ("MOCK_LOAD_ERROR", "1")]);
    let core = mock_core::build(Variant::Default);
    let (prepared, identity) = bench.prepare_spec(
        &core,
        disks(&bench),
        &["st", "m3u"],
        UnprotectedCopy::Refuse,
    );
    let options = bench.options();
    assert!(Emulator::load_prepared(&core, prepared.unwrap(), identity, options).is_err());
    let work = saves(&bench, &core).join("Game.disks");
    assert!(reset_work_dir(&saves(&bench, &core), &work, &[]).unwrap());
}

/// The `.info` said `dim`, the binary does not.
#[test]
fn disks_the_binary_does_not_take_are_refused() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let mut spec = disks(&bench);
    if let ContentSpec::Media { set, .. } = &mut spec {
        let bytes = sevenz::write(Method::Lzma2, true, &[("Game.dim", ROM)], &[]);
        set.images = vec![bench.put("Dim.7z", &bytes)];
    }
    let (prepared, identity) =
        bench.prepare_spec(&core, spec, &["dim", "m3u"], UnprotectedCopy::Refuse);
    let error = Emulator::load_prepared(&core, prepared.unwrap(), identity, bench.options())
        .err()
        .expect("refused");
    assert!(
        matches!(&error, RuntimeError::PreparedFileRefused { name } if name == "Game.dim"),
        "{error}"
    );
}

#[test]
fn a_7z_added_from_the_menu_waits_two_seconds_for_the_gate() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let spec = disks(&bench);
    let identity = bench.identity(&core, &spec);
    let options = bench.options();
    let gate = Arc::clone(&options.decode_gate);
    let mut emu = Emulator::load_content_as(&core, spec, identity, options).unwrap();
    let extra = sevenz::write(Method::Lzma2, true, &[("Extra.st", b"extra")], &[]);
    let extra = bench.put("Extra.7z", &extra);
    let before = emu.disks().unwrap().slots();
    let held = gate.lock().unwrap();
    let start = std::time::Instant::now();
    let error = emu.disks().unwrap().add(&extra).unwrap_err();
    assert!(start.elapsed() >= Duration::from_secs(2));
    assert!(
        matches!(
            &error,
            RuntimeError::Extraction {
                source: ArchiveError::Busy,
                ..
            }
        ),
        "{error}"
    );
    drop(held);
    assert_eq!(emu.disks().unwrap().slots(), before);
    assert_eq!(emu.disks().unwrap().added(), []);
    let index = emu.disks().unwrap().add(&extra).unwrap();
    let added = emu.disks().unwrap().added();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].index, Some(index));
    assert_eq!(fs::read(&added[0].copy).unwrap(), b"extra");
}

/// The user accepted to lose what is written: nothing goes to the folder of saves, the disks of the menu neither.
#[test]
fn an_unprotected_session_stays_in_its_temporary_folder() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let spec = disks(&bench);
    let folder = saves(&bench, &core);
    fs::create_dir_all(folder.join(".Game.disks.lock")).unwrap();
    let exts = ["st", "m3u"];
    let (refused, _) = bench.prepare_spec(&core, spec.clone(), &exts, UnprotectedCopy::Refuse);
    assert!(matches!(refused, Err(RuntimeError::UnprotectedCopy)));
    let (prepared, identity) =
        bench.prepare_spec(&core, spec, &exts, UnprotectedCopy::UseTemporary);
    let options = bench.options();
    let mut emu = Emulator::load_prepared(&core, prepared.unwrap(), identity, options).unwrap();
    assert_eq!(emu.work_dir(), None);
    let extra = bench.put("Extra.st", b"extra");
    emu.disks().unwrap().add(&extra).unwrap();
    let slots = emu.disks().unwrap().slots();
    let last = slots.last().unwrap().path.clone().unwrap();
    assert_ne!(last, extra);
    assert!(last.starts_with(&bench.tmp), "{last:?}");
    assert_eq!(fs::read(&last).unwrap(), b"extra");
    drop(emu);
    assert!(bench.content_dirs().is_empty());
    assert!(!folder.join("Game.disks").exists());
}

/// A state may hold the path of the working copies: the core would write to those of the other sessions.
#[test]
fn an_unprotected_session_has_neither_states_nor_reset() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let spec = disks(&bench);
    let work = saves(&bench, &core).join("Game.disks");
    let identity = bench.identity(&core, &spec);
    let mut emu =
        Emulator::load_content_as(&core, spec.clone(), identity, bench.options()).unwrap();
    assert!(!emu.is_unprotected());
    assert_eq!(emu.work_dir_to_reset().unwrap().as_deref(), Some(&*work));
    let state = emu.save_state(0).unwrap();
    emu.load_state(0).unwrap();
    drop(emu);
    let before = fs::read(&state).unwrap();

    let lock = saves(&bench, &core).join(".Game.disks.lock");
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    let (prepared, identity) =
        bench.prepare_spec(&core, spec, &["st", "m3u"], UnprotectedCopy::UseTemporary);
    let options = bench.options();
    let mut emu = Emulator::load_prepared(&core, prepared.unwrap(), identity, options).unwrap();
    assert!(emu.is_unprotected());
    let refused = |e: RuntimeError| matches!(e, RuntimeError::UnprotectedSession);
    assert!(refused(emu.load_state(0).unwrap_err()));
    for slot in [0, 1] {
        assert!(refused(emu.save_state(slot).unwrap_err()));
    }
    assert!(refused(emu.work_dir_to_reset().unwrap_err()));
    assert_eq!(fs::read(&state).unwrap(), before);
    assert!(!emu.state_path(1).unwrap().exists());
}

#[test]
fn added_disks_that_cannot_be_restored_are_said() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let spec = ContentSpec::File(bench.put("Solo.st", b"solo"));
    let load = || {
        let options = EmulatorOptions {
            restore_added_disks: true,
            ..bench.options()
        };
        let identity = bench.identity(&core, &spec);
        Emulator::load_content_as(&core, spec.clone(), identity, options).unwrap()
    };
    let mut emu = load();
    let extra = bench.put("Extra.st", b"extra");
    emu.disks().unwrap().add(&extra).unwrap();
    let slots = emu.disks().unwrap().slots().len();
    drop(emu);
    // Another window works on the folder.
    let lock = fs::File::open(saves(&bench, &core).join(".Solo.disks.lock")).unwrap();
    lock.try_lock().unwrap();
    let mut emu = load();
    assert!(emu.added_disks_not_restored());
    assert_eq!(emu.disks().unwrap().slots().len(), slots - 1);
    drop((emu, lock));
    let mut emu = load();
    assert!(!emu.added_disks_not_restored());
    assert_eq!(emu.disks().unwrap().slots().len(), slots);
}

// ---- savestates and working copies ---------------------------------------------------------------------------

/// Loads `spec` without preparation, with `data` as the folder of the application.
fn load_in(bench: &Bench, core: &Path, spec: &ContentSpec, data: &Path, restore: bool) -> Emulator {
    let options = EmulatorOptions {
        save_dir: data.join("saves"),
        state_dir: data.join("states"),
        restore_added_disks: restore,
        ..bench.options()
    };
    let id = emu_runtime::core_id_from_path(core);
    let (saves, states) = (options.save_dir.join(&id), options.state_dir.join(&id));
    let identity = resolve_game_identity(&identity_request_for(spec, &saves, &states)).unwrap();
    Emulator::load_content_as(core, spec.clone(), identity, options).unwrap()
}

/// Puts in `slot` the state of slot 0 with another note.
fn put_state(emu: &Emulator, slot: u8, work_dir: Option<&str>) {
    let bytes = fs::read(emu.state_path(0).unwrap()).unwrap();
    let (mut header, payload) = decode_state(&bytes).unwrap();
    header.work_dir = work_dir.map(str::to_owned);
    fs::write(
        emu.state_path(slot).unwrap(),
        encode_state(&header, payload),
    )
    .unwrap();
}

fn assert_refused(emu: &mut Emulator, slot: u8) {
    assert_eq!(emu.state_work_dir(slot), Some(StateWorkDir::Changed));
    let before = emu.serialize_state().unwrap();
    let error = emu.load_state(slot).unwrap_err();
    assert!(
        matches!(error, RuntimeError::StateOfOtherWorkDir),
        "{error}"
    );
    assert!(!error.to_string().contains(std::path::MAIN_SEPARATOR));
    assert_eq!(emu.serialize_state().unwrap(), before, "the game goes on");
}

fn assert_accepted(emu: &mut Emulator, slot: u8) {
    assert_eq!(emu.state_work_dir(slot), Some(StateWorkDir::Same));
    emu.load_state(slot).unwrap();
}

#[test]
fn a_state_is_only_loaded_with_the_disks_it_was_made_with() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let spec = disks(&bench);
    let data = bench.root.path().join("data");
    let mut emu = load_in(&bench, &core, &spec, &data, true);
    let work = emu.work_dir().unwrap();
    emu.save_state(0).unwrap();
    assert_accepted(&mut emu, 0);
    assert_eq!(emu.state_work_dir(5), None, "empty");
    fs::write(emu.state_path(6).unwrap(), b"not a state").unwrap();
    assert_eq!(emu.state_work_dir(6), None);
    // Made before 8.1: loaded when the caller says so.
    put_state(&emu, 1, None);
    assert_eq!(emu.state_work_dir(1), Some(StateWorkDir::Unrecorded));
    emu.load_state(1).unwrap();
    // Made without working copies.
    put_state(&emu, 2, Some("none"));
    assert_refused(&mut emu, 2);
    drop(emu);
    assert_accepted(&mut load_in(&bench, &core, &spec, &data, true), 0);

    // Started over: other copies, at the same path.
    assert!(reset_work_dir(&saves(&bench, &core), &work, &[]).unwrap());
    let mut emu = load_in(&bench, &core, &spec, &data, true);
    assert_eq!(emu.work_dir().as_deref(), Some(work.as_path()));
    assert_refused(&mut emu, 0);
    assert_eq!(emu.state_work_dir(1), Some(StateWorkDir::Unrecorded));
    emu.save_state(3).unwrap();
    drop(emu);
    let mut emu = load_in(&bench, &core, &spec, &data, true);
    assert_accepted(&mut emu, 3);
    drop(emu);

    // The folder of the saves goes elsewhere, with the states.
    let moved = bench.root.path().join("moved");
    fs::rename(&data, &moved).unwrap();
    let mut emu = load_in(&bench, &core, &spec, &moved, true);
    assert_eq!(emu.game_name(), "Game");
    assert_refused(&mut emu, 3);
}

/// A cartridge has no copies: nothing it saves depends on where the saves are.
#[test]
fn states_of_a_cartridge_follow_the_saves_anywhere() {
    let bench = Bench::new(&[]);
    let core = mock_core::build(Variant::Default);
    let spec = ContentSpec::File(bench.archive());
    let data = bench.root.path().join("data");
    let mut emu = load_in(&bench, &core, &spec, &data, true);
    emu.save_state(0).unwrap();
    put_state(&emu, 1, Some("0123456789abcdef"));
    drop(emu);
    let moved = bench.root.path().join("moved");
    fs::rename(&data, &moved).unwrap();
    let mut emu = load_in(&bench, &core, &spec, &moved, true);
    assert_accepted(&mut emu, 0);
    assert_refused(&mut emu, 1);
}

#[test]
fn a_disk_added_from_the_menu_is_part_of_the_later_states() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let spec = ContentSpec::File(bench.put("Solo.st", b"solo"));
    let data = bench.root.path().join("data");
    let mut emu = load_in(&bench, &core, &spec, &data, true);
    emu.save_state(0).unwrap();
    let extra = bench.put("Extra.st", b"extra");
    emu.disks().unwrap().add(&extra).unwrap();
    // From before: it knows no copy, it cannot write to one.
    assert_accepted(&mut emu, 0);
    emu.save_state(1).unwrap();
    assert_accepted(&mut emu, 1);
    drop(emu);
    let mut emu = load_in(&bench, &core, &spec, &data, true);
    assert_accepted(&mut emu, 0);
    assert_accepted(&mut emu, 1);
    drop(emu);
    // The copy is not the session's.
    assert_refused(&mut load_in(&bench, &core, &spec, &data, false), 1);
    let work = saves(&bench, &core).join("Solo.disks");
    assert!(reset_work_dir(&saves(&bench, &core), &work, &[]).unwrap());
    let mut emu = load_in(&bench, &core, &spec, &data, true);
    emu.disks().unwrap().add(&extra).unwrap();
    assert_accepted(&mut emu, 0);
    assert_refused(&mut emu, 1);
}

// ---- room in the cache ---------------------------------------------------------------------------------------

const DISK: usize = 5000;

/// `<name>.7z`: one disk full of `fill`.
fn one_disk(bench: &Bench, name: &str, fill: u8) -> ContentSpec {
    let bytes = sevenz::write(Method::Lzma2, true, &[("Disk.st", &[fill; DISK])], &[]);
    ContentSpec::Media {
        set: MediaSet {
            name: name.into(),
            images: vec![bench.put(&format!("{name}.7z"), &bytes)],
            playlist: None,
            launch: None,
        },
        rules: MediaRules::new(MediaPolicy::WorkingCopy),
    }
}

/// Without preparation, with a cache of `bytes`.
fn load_within(bench: &Bench, core: &Path, spec: &ContentSpec, bytes: u64) -> Emulator {
    let options = EmulatorOptions {
        archive_cache_bytes: bytes,
        ..bench.options()
    };
    let identity = bench.identity(core, spec);
    Emulator::load_content_as(core, spec.clone(), identity, options).unwrap()
}

#[test]
fn a_direct_load_and_a_disk_of_the_menu_make_room_too() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let games = [("A", 1), ("B", 2), ("C", 3)].map(|(name, fill)| one_disk(&bench, name, fill));
    let folder = |name: &str| saves(&bench, &core).join(format!("{name}.disks"));
    drop(load_within(&bench, &core, &games[0], u64::MAX));
    // Two games with their manifests, not three disks.
    let room = 3 * DISK as u64 - 1;
    let mut emu = load_within(&bench, &core, &games[1], room);
    assert!(folder("A").is_dir());
    let extra = sevenz::write(Method::Lzma2, true, &[("Extra.st", &[4; DISK])], &[]);
    emu.disks()
        .unwrap()
        .add(&bench.put("Extra.7z", &extra))
        .unwrap();
    assert!(!folder("A").exists());
    drop(emu);
    // With a disk of the menu, a folder is not one that can be made again.
    drop(load_within(&bench, &core, &games[0], u64::MAX));
    drop(load_within(&bench, &core, &games[2], 4 * DISK as u64 - 1));
    assert!(folder("B").is_dir() && !folder("A").exists() && folder("C").is_dir());
}

#[test]
fn a_load_that_made_the_copies_itself_says_when_they_exceed_the_cache() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let held = one_disk(&bench, "Held", 1);
    let emu = load_within(&bench, &core, &held, u64::MAX);
    assert_eq!(emu.cache_over_limit(), None);
    drop(emu);
    // Already copied: nothing was made.
    let emu = load_within(&bench, &core, &held, 1);
    assert_eq!(emu.cache_over_limit(), None);
    drop(emu);
    let emu = load_within(&bench, &core, &one_disk(&bench, "Over", 2), 1);
    assert!(
        emu.cache_over_limit()
            .is_some_and(|total| total >= DISK as u64)
    );
    drop(emu);
    let rom = ContentSpec::File(bench.put("Plain.st", &[3; DISK]));
    let emu = load_within(&bench, &core, &rom, 1);
    assert_eq!(emu.cache_over_limit(), None);
}

#[test]
fn a_disk_added_from_the_menu_says_when_it_exceeds_the_cache() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let held = one_disk(&bench, "Held", 1);
    let archived = |name: &str, fill: u8| {
        let disk = format!("{name}.st");
        let bytes = sevenz::write(Method::Lzma2, true, &[(&disk, &[fill; DISK])], &[]);
        bench.put(&format!("{name}.7z"), &bytes)
    };
    let mut emu = load_within(&bench, &core, &held, u64::MAX);
    emu.disks().unwrap().add(&archived("Fits", 2)).unwrap();
    assert_eq!(emu.cache_over_limit(), None);
    drop(emu);
    let mut emu = load_within(&bench, &core, &held, 1);
    assert_eq!(emu.cache_over_limit(), None);
    emu.disks().unwrap().add(&archived("Over", 3)).unwrap();
    let over = emu.cache_over_limit();
    assert!(over.is_some_and(|total| total >= DISK as u64), "{over:?}");
    // Nothing to make room for: the last overflow is still the one of the session.
    let plain = bench.put("Plain.st", &[4; DISK]);
    emu.disks().unwrap().add(&plain).unwrap();
    assert_eq!(emu.cache_over_limit(), over);
}

/// Playing without writing on the disks leaves them as they were: only the state says that the game needs them.
#[test]
fn a_state_keeps_the_disks_it_was_made_with() {
    for with_state in [false, true] {
        let bench = Bench::new(&DISKS);
        let core = mock_core::build(Variant::Default);
        let old = one_disk(&bench, "Old", 1);
        let mut emu = load_within(&bench, &core, &old, u64::MAX);
        fingerprints(&mut emu);
        if with_state {
            emu.save_state(4).unwrap();
        }
        drop(emu);
        drop(load_within(
            &bench,
            &core,
            &one_disk(&bench, "New", 2),
            2 * DISK as u64,
        ));
        let work = saves(&bench, &core).join("Old.disks");
        assert_eq!(work.is_dir(), with_state);
        if with_state {
            let mut emu = load_within(&bench, &core, &old, u64::MAX);
            assert_accepted(&mut emu, 4);
        }
    }
}

// ---- tidying -------------------------------------------------------------------------------------------------

/// « Ranger » then « Annuler »: the copies follow the archive, as if nothing had happened.
#[test]
fn the_disks_of_a_7z_follow_it_there_and_back() {
    let bench = Bench::new(&DISKS);
    let core = mock_core::build(Variant::Default);
    let spec = one_disk(&bench, "Game", 1);
    let ContentSpec::Media { set, rules } = spec.clone() else {
        unreachable!()
    };
    let here = set.images[0].clone();
    let tidy = bench.root.path().join("st");
    fs::create_dir(&tidy).unwrap();
    let there = tidy.join("Game.7z");
    let moved = ContentSpec::Media {
        set: MediaSet {
            images: vec![there.clone()],
            ..set
        },
        rules,
    };
    let emu = load_within(&bench, &core, &spec, u64::MAX);
    let work = emu.work_dir().unwrap();
    fs::write(work.join("Disk.st"), b"SAVED!").unwrap();
    let path = work.join(".emu-rust-disks");
    // Long ago: a launch would change it.
    let text = fs::read_to_string(&path).unwrap();
    let (head, tail) = text.split_once("folder\tGame\t").unwrap();
    let (_, tail) = tail.split_once('\n').unwrap();
    let before = format!("{head}folder\tGame\t42\n{tail}");
    assert!(before.starts_with("emu-rust working copies 2\n"));
    fs::write(&path, &before).unwrap();
    let relocate = |from: &Path, to: &Path| {
        fs::rename(from, to).unwrap();
        let moves = [(from.to_path_buf(), to.to_path_buf())];
        emu_runtime::relocate_identities(&bench.options().save_dir, &moves).unwrap()
    };

    // Being played: left as it is, and said.
    let report = relocate(&here, &there);
    assert_eq!((report.entries, report.manifests), (1, 0));
    assert_eq!(report.skipped.len(), 1, "{:?}", report.skipped);
    assert!(report.skipped[0].1.contains("another window"));
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    drop(emu);
    relocate(&there, &here);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);

    let report = relocate(&here, &there);
    assert_eq!((report.manifests, report.skipped.len()), (1, 0));
    let after = fs::read_to_string(&path).unwrap();
    assert_eq!(
        after,
        before.replace(here.to_str().unwrap(), there.to_str().unwrap())
    );
    assert_ne!(after, before);
    relocate(&there, &here);
    assert_eq!(fs::read_to_string(&path).unwrap(), before);

    // Found again at each place, even one the manifest was not told about.
    let emu = load_within(&bench, &core, &spec, u64::MAX);
    assert_eq!(emu.work_dir().as_deref(), Some(work.as_path()));
    relocate(&here, &there);
    drop(emu);
    let emu = load_within(&bench, &core, &moved, u64::MAX);
    assert_eq!(emu.game_name(), "Game");
    assert_eq!(emu.work_dir().as_deref(), Some(work.as_path()));
    assert_eq!(fs::read(work.join("Disk.st")).unwrap(), b"SAVED!");
}

// ---- DOS -----------------------------------------------------------------------------------------------------

const DOS: (&str, &str) = ("MOCK_EXTENSIONS", "zip|exe|bat|iso|img|m3u");
const DOS_EXTENSIONS: [&str; 6] = ["zip", "exe", "bat", "iso", "img", "m3u"];

/// `Doom.7z`, to convert.
fn dos(bench: &Bench) -> ContentSpec {
    let files = [("DOOM/DOOM.EXE", ROM), ("DOOM/DOOM.WAD", b"levels")];
    let bytes = sevenz::write(Method::Lzma2, true, &files, &["DOOM/SAVES"]);
    ContentSpec::ZipCopy {
        archive: bench.put("Doom.7z", &bytes),
    }
}

fn dos_cache(bench: &Bench, core: &Path) -> PathBuf {
    let id = emu_runtime::core_id_from_path(core);
    bench.options().cache_dir.join(id)
}

#[test]
fn a_dos_game_in_a_7z_is_played_from_its_copy() {
    let bench = Bench::new(&[DOS]);
    let core = mock_core::build(Variant::Default);
    let spec = dos(&bench);
    let cache = dos_cache(&bench, &core);
    let copy = zip_copy_path(&cache, "Doom");
    let (prepared, identity) = bench.prepare_spec(
        &core,
        spec.clone(),
        &DOS_EXTENSIONS,
        UnprotectedCopy::Refuse,
    );
    // Held from the preparation.
    assert_eq!(locked(&cache), [".Doom.lock"]);
    let made = fs::read(&copy).unwrap();
    let mut emu =
        Emulator::load_prepared(&core, prepared.unwrap(), identity, bench.options()).unwrap();
    // The core names its `.pure.zip` after the copy, the saves and states follow the archive.
    assert_eq!(emu.content_name(), Some("Doom"));
    assert_eq!(emu.game_name(), "Doom");
    assert!(emu.sram_path().ends_with(Path::new("Doom.srm")));
    let images = fingerprints(&mut emu);
    let cleared = clear_zip_copies(&cache).unwrap();
    assert_eq!((cleared.removed, cleared.in_use), (0, 1));
    assert_eq!(fs::read(&copy).unwrap(), made);
    drop(emu);
    assert_eq!(locked(&cache), [""; 0]);
    let cleared = clear_zip_copies(&cache).unwrap();
    assert_eq!((cleared.removed, cleared.in_use), (1, 0));
    // Without preparation; the copy is made again.
    let identity = bench.identity(&core, &spec);
    let mut emu = Emulator::load_content_as(&core, spec, identity, bench.options()).unwrap();
    assert_eq!(fingerprints(&mut emu), images);
    assert_eq!(locked(&cache), [".Doom.lock"]);
    drop(emu);
    assert!(bench.content_dirs().is_empty());
}

/// « Ranger » moves the archive and says so to the registry: same name of saves, and the copy is kept.
#[test]
fn a_dos_archive_that_was_moved_keeps_its_copy() {
    let bench = Bench::new(&[DOS]);
    let core = mock_core::build(Variant::Default);
    let play = |archive: &Path| {
        let spec = ContentSpec::ZipCopy {
            archive: archive.to_path_buf(),
        };
        let identity = bench.identity(&core, &spec);
        let emu = Emulator::load_content_as(&core, spec, identity, bench.options()).unwrap();
        emu.game_name().to_owned()
    };
    // Two games of one name: only the registry tells which one is « Doom (2) ».
    let other = bench.root.path().join("other");
    fs::create_dir(&other).unwrap();
    let ContentSpec::ZipCopy { archive: first } = dos(&bench) else {
        unreachable!()
    };
    let files = [("OTHER.EXE", &b"another game"[..])];
    let bytes = sevenz::write(Method::Lzma2, true, &files, &[]);
    let second = other.join("Doom.7z");
    fs::write(&second, bytes).unwrap();
    assert_eq!(play(&first), "Doom");
    let name = play(&second);
    assert_ne!(name, "Doom");
    let copy = zip_copy_path(&dos_cache(&bench, &core), &name);
    // To see whether it is made again.
    let made = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    let file = fs::File::options().write(true).open(&copy).unwrap();
    file.set_modified(made).unwrap();
    drop(file);

    let tidy = bench.root.path().join("dos");
    fs::create_dir(&tidy).unwrap();
    let moved = tidy.join("Doom.7z");
    fs::rename(&second, &moved).unwrap();
    let moves = [(second, moved.clone())];
    emu_runtime::relocate_identities(&bench.options().save_dir, &moves).unwrap();
    assert_eq!(play(&moved), name);
    assert_eq!(fs::metadata(&copy).unwrap().modified().unwrap(), made);
}

#[test]
fn a_direct_load_is_refused_by_a_cache_too_small() {
    let bench = Bench::new(&[DOS]);
    let core = mock_core::build(Variant::Default);
    let spec = dos(&bench);
    let identity = bench.identity(&core, &spec);
    let options = EmulatorOptions {
        archive_cache_bytes: 10,
        ..bench.options()
    };
    let error = Emulator::load_content_as(&core, spec, identity, options)
        .err()
        .expect("refused");
    assert!(
        matches!(error, RuntimeError::CacheTooSmall { limit: 10, .. }),
        "{error}"
    );
}

#[test]
fn a_core_whose_binary_takes_no_zip_is_not_given_the_copy() {
    let bench = Bench::new(&[]);
    let core = mock_core::build(Variant::Default);
    let (prepared, identity) =
        bench.prepare_spec(&core, dos(&bench), &DOS_EXTENSIONS, UnprotectedCopy::Refuse);
    let error = Emulator::load_prepared(&core, prepared.unwrap(), identity, bench.options())
        .err()
        .expect("refused");
    assert!(
        matches!(&error, RuntimeError::PreparedFileRefused { name } if name == "Doom.zip"),
        "{error}"
    );
    assert_eq!(locked(&dos_cache(&bench, &core)), [""; 0]);
}

/// A folder of the same name: another save name, and a snapshot the archive never touches.
#[test]
fn a_dos_folder_of_the_same_name_keeps_its_snapshot() {
    let bench = Bench::new(&[DOS]);
    let core = mock_core::build(Variant::Default);
    let cache = dos_cache(&bench, &core);
    let dir = bench.root.path().join("Doom");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("DOOM.EXE"), b"the folder").unwrap();
    let folder = ContentSpec::Folder {
        dir,
        name: "Doom".into(),
        start: None,
    };
    let play = |spec: ContentSpec| {
        let identity = bench.identity(&core, &spec);
        let emu = Emulator::load_content_as(&core, spec, identity, bench.options()).unwrap();
        emu.game_name().to_owned()
    };
    assert_eq!(play(folder.clone()), "Doom");
    let snapshot = emu_runtime::snapshot_path(&cache, "Doom");
    let before = fs::read(&snapshot).unwrap();
    let name = play(dos(&bench));
    assert_ne!(name, "Doom");
    assert!(zip_copy_path(&cache, &name).is_file());
    clear_zip_copies(&cache).unwrap();
    assert_eq!(fs::read(&snapshot).unwrap(), before);
    assert_eq!(play(folder), "Doom");
}

#[test]
fn a_7z_added_to_a_dos_game_is_refused_unless_the_core_reads_it() {
    let extra = sevenz::write(Method::Lzma2, true, &[("DISK2.IMG", b"disk")], &[]);
    for (extensions, reads) in [(DOS.1, false), ("zip|7z|exe|bat|iso|img|m3u", true)] {
        let bench = Bench::new(&[("MOCK_DISK", "ext"), ("MOCK_EXTENSIONS", extensions)]);
        let core = mock_core::build(Variant::Default);
        let extra_path = bench.put("Extra.7z", &extra);
        let spec = dos(&bench);
        let identity = bench.identity(&core, &spec);
        let mut emu = Emulator::load_content_as(&core, spec, identity, bench.options()).unwrap();
        let before = emu.disks().unwrap().slots();
        let added = emu.disks().unwrap().add(&extra_path);
        if reads {
            added.unwrap();
            let copy = emu.disks().unwrap().added()[0].copy.clone();
            assert_eq!(copy.file_name().unwrap(), "Extra.7z");
            assert_eq!(fs::read(&copy).unwrap(), extra, "whole");
        } else {
            let error = added.unwrap_err();
            assert!(matches!(error, RuntimeError::InvalidMediaSet(_)), "{error}");
            assert_eq!(emu.disks().unwrap().slots(), before);
            assert_eq!(emu.disks().unwrap().added(), []);
        }
    }
}

// ---- locks outlive the core ----------------------------------------------------------------------------------

fn game_and_its_lock(
    bench: &Bench,
    dos_game: bool,
) -> (ContentSpec, &'static [&'static str], &'static str) {
    if dos_game {
        (dos(bench), &DOS_EXTENSIONS, ".Doom.lock")
    } else {
        (disks(bench), &["st", "m3u"], ".Game.disks.lock")
    }
}

/// Said by `retro_deinit`: the core still has its files open.
#[test]
fn the_locks_outlive_a_core_that_refuses_the_game() {
    for dos_game in [false, true] {
        let extensions = if dos_game { DOS } else { DISKS[1] };
        let bench = Bench::new(&[DISKS[0], extensions, ("MOCK_LOAD_ERROR", "1")]);
        let core = mock_core::build(Variant::Default);
        let (spec, extensions, lock) = game_and_its_lock(&bench, dos_game);
        let (prepared, identity) =
            bench.prepare_spec(&core, spec.clone(), extensions, UnprotectedCopy::Refuse);
        let prepared = prepared.unwrap();
        let seen = seen_at(&bench, "error after load", || {
            assert!(Emulator::load_prepared(&core, prepared, identity, bench.options()).is_err());
        });
        assert_eq!(seen.locked, [lock]);
        assert_eq!(locked(&bench.root.path().join("data")), [""; 0]);
        // Without preparation.
        let identity = bench.identity(&core, &spec);
        let seen = seen_at(&bench, "error after load", || {
            assert!(Emulator::load_content_as(&core, spec, identity, bench.options()).is_err());
        });
        assert_eq!(seen.locked, [lock]);
        assert_eq!(locked(&bench.root.path().join("data")), [""; 0]);
    }
}

/// Said once the library has been closed, by a core that stays in memory.
#[cfg(target_os = "linux")]
#[test]
fn the_locks_outlive_the_core_at_the_end_of_a_game() {
    let built = mock_core::build(Variant::NoDelete);
    for dos_game in [false, true] {
        let extensions = if dos_game { DOS } else { DISKS[1] };
        let bench = Bench::new(&[DISKS[0], extensions]);
        let core = bench.put(
            &format!("locks{}.so", u8::from(dos_game)),
            &fs::read(&built).unwrap(),
        );
        let (spec, _, lock) = game_and_its_lock(&bench, dos_game);
        let identity = bench.identity(&core, &spec);
        let emu = Emulator::load_content_as(&core, spec, identity, bench.options()).unwrap();
        let seen = seen_at(&bench, "stayed in memory", || drop(emu));
        assert_eq!(seen.locked, [lock]);
        assert_eq!(locked(&bench.root.path().join("data")), [""; 0]);
    }
}
