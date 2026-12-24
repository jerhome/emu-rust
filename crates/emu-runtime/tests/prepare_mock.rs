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
    RuntimeError, ScriptedInput, UnprotectedCopy, identity_request_for, needs_preparation,
    prepare_launch, reset_work_dir, resolve_game_identity, sweep_stale_in,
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
    assert_eq!(error.to_string(), "Bad.7z : archive abîmée");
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

/// What the folder of the game is when a given message is logged: `(message, folder there, in use)`.
struct Watch {
    tmp: PathBuf,
    seen: Arc<Mutex<Vec<(String, bool, bool)>>>,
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
        self.seen.lock().unwrap().push((m.0, there, in_use));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

fn tomorrow() -> SystemTime {
    SystemTime::now() + Duration::from_secs(25 * 3600)
}

/// Runs `f` and returns what the folder was at the only message containing `text`.
fn at_message(bench: &Bench, text: &str, f: impl FnOnce()) -> (bool, bool) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let watch = Watch {
        tmp: bench.tmp.clone(),
        seen: Arc::clone(&seen),
    };
    tracing::subscriber::with_default(watch, f);
    let seen = seen.lock().unwrap();
    let found: Vec<_> = seen.iter().filter(|(m, ..)| m.contains(text)).collect();
    assert_eq!(found.len(), 1, "`{text}` in {seen:?}");
    (found[0].1, found[0].2)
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
    assert!(in_use(reset_work_dir(&saves(&bench, &core), &work)));
    let options = bench.options();
    let emu = Emulator::load_prepared(&core, prepared.unwrap(), identity, options).unwrap();
    assert_eq!(emu.work_dir().as_deref(), Some(work.as_path()));
    let images = emu.prepared_media().unwrap().images.clone();
    assert_eq!(images, [work.join("Game A.st"), work.join("Game B.st")]);
    assert!(in_use(reset_work_dir(&saves(&bench, &core), &work)));
    fs::write(&images[1], b"SAVED!").unwrap();
    drop(emu);
    // Without preparation, from the same copies.
    let identity = bench.identity(&core, &spec);
    let emu = Emulator::load_content_as(&core, spec, identity, bench.options()).unwrap();
    assert_eq!(fs::read(&images[1]).unwrap(), b"SAVED!");
    drop(emu);
    assert!(reset_work_dir(&saves(&bench, &core), &work).unwrap());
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
    assert!(reset_work_dir(&saves(&bench, &core), &work).unwrap());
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
