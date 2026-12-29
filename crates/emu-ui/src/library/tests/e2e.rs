//! A `.7z` down to the core (ADR 0027): the real preparation of `emu-runtime`, `App::build` and the mock core, which
//! takes its extensions and its disk control from the environment: each test runs itself again in a child process.

use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use emu_runtime::{Emulator, zip_copies_dir, zip_copy_path};

use super::*;
use crate::app::{App, CoreGameFiles, Restart};
use crate::gamepad::NavKey;
use crate::launch_prepare::Preparer;
use crate::library::host::egui_key;
use crate::{
    GamePreparation, LaunchOptions, PreparedGame, clear_dos_cache, prepare_dos_snapshot,
    prepare_game,
};

#[path = "../../../../../tests/support/mock_core.rs"]
pub(super) mod mock_core;

const CHILD: &str = "EMU_UI_TEST_7Z_CHILD";

/// `true` in the child, where the test goes on. `extensions`: those the binary announces.
fn in_child(test: &str, extensions: &str) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let module = module_path!().split_once("::").unwrap().1;
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("{module}::{test}"), "--test-threads=1"])
        .env(CHILD, "1")
        .env("MOCK_DISK", "ext")
        .env("MOCK_NO_GAME", "1")
        .env("MOCK_EXTENSIONS", extensions)
        .status()
        .unwrap();
    assert!(status.success(), "child test failed");
    false
}

struct Bench {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    dirs: DataDirs,
    /// The mock core under the file name of the real one.
    core: PathBuf,
}

impl Bench {
    /// `info`: extensions of the `.info`.
    fn new(id: &str, info: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap();
        let dirs = DataDirs::under(&root.join("data"));
        dirs.create_all().unwrap();
        write_info(&dirs, id, info);
        let core = root.join(format!("{id}_libretro{}", std::env::consts::DLL_SUFFIX));
        std::fs::copy(mock_core::build(mock_core::Variant::Default), &core).unwrap();
        Self {
            _tmp: tmp,
            root,
            dirs,
            core,
        }
    }

    fn archive(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let path = self.root.join(name);
        crate::test_archive::write_7z(&path, files);
        path
    }

    /// `Game.7z` with two floppies.
    fn disks(&self, ext: &str) -> PathBuf {
        let (a, b) = (
            format!("Game (Disk 1).{ext}"),
            format!("Game (Disk 2).{ext}"),
        );
        self.archive("Game.7z", &[(&a, b"disk a"), (&b, b"disk b")])
    }

    /// The command line: prepared, then loaded.
    fn play(&self, file: &Path) -> App {
        self.play_with(file, Config::default())
    }

    fn play_with(&self, file: &Path, config: Config) -> App {
        let options = LaunchOptions {
            config,
            ..options(&self.dirs, &self.core, file)
        };
        let prepared = match prepare_game(&options, &mut |_, _| {}).unwrap() {
            GamePreparation::Ready(game) => Some(*game),
            GamePreparation::NotNeeded => None,
            GamePreparation::Cancelled => panic!("canceled"),
        };
        build(options, prepared)
    }

    fn saves(&self) -> PathBuf {
        self.dirs
            .saves
            .join(emu_runtime::core_id_from_path(&self.core))
    }
}

fn write_info(dirs: &DataDirs, id: &str, extensions: &str) {
    let info = dirs.cores.join("info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(
        info.join(format!("{id}_libretro.info")),
        format!("display_name = \"{id}\"\nsupported_extensions = \"{extensions}\"\n"),
    )
    .unwrap();
}

pub(super) fn options(dirs: &DataDirs, core: &Path, file: &Path) -> LaunchOptions {
    LaunchOptions {
        core: core.to_owned(),
        content: GameContent::Files(vec![file.to_owned()]),
        computer: !core.to_string_lossy().contains("dosbox"),
        dirs: dirs.clone(),
        config: Config::default(),
        scale: None,
        audio: false,
        gamepad: false,
        exit_after_frames: None,
        dump_last_frame: None,
        screen: None,
        dump_window: None,
        launch: None,
        auto_fast_load: true,
        pad_device: None,
        game_system: None,
        region: None,
        spec: None,
        first_disk: None,
    }
}

pub(super) fn build(options: LaunchOptions, prepared: Option<PreparedGame>) -> App {
    App::build(options, prepared, true).unwrap_or_else(|e| panic!("load: {e}"))
}

/// The disks the core sees.
fn images(emu: &Emulator) -> Vec<PathBuf> {
    emu.prepared_media().expect("a set of disks").images.clone()
}

fn names(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

/// Both floppies reach the core in order, from the folder of the game, and what it writes is there the next time.
fn written_disks_are_kept(id: &str, info: &str, ext: &str) {
    let bench = Bench::new(id, info);
    let game = bench.disks(ext);
    let mut app = bench.play(&game);
    let disks = images(app.emulator());
    assert_eq!(
        names(&disks),
        [
            format!("Game (Disk 1).{ext}"),
            format!("Game (Disk 2).{ext}")
        ]
    );
    let folder = bench.saves().join("Game.disks");
    assert!(
        disks.iter().all(|d| d.parent() == Some(&*folder)),
        "{disks:?}"
    );
    std::fs::write(&disks[1], b"SAVED!").unwrap();
    drop(app);
    let mut app = bench.play(&game);
    assert_eq!(images(app.emulator()), disks);
    assert_eq!(std::fs::read(&disks[1]).unwrap(), b"SAVED!");
}

#[test]
fn hatari_keeps_what_is_written() {
    if in_child("hatari_keeps_what_is_written", "st|msa|dim|stx|ipf|m3u") {
        written_disks_are_kept("hatari", "st|msa|dim|stx|ipf|m3u|zip", "st");
    }
}

/// puae says it reads `.7z`: the floppies are extracted all the same.
#[test]
fn puae_keeps_what_is_written() {
    if in_child("puae_keeps_what_is_written", "adf|adz|dms|fdi|ipf|7z|m3u") {
        written_disks_are_kept("puae", "adf|adz|dms|fdi|ipf|zip|7z|m3u", "adf");
    }
}

#[test]
fn vice_keeps_what_is_written() {
    if in_child("vice_keeps_what_is_written", "d64|d71|d81|g64|m3u") {
        written_disks_are_kept("vice_x64", "d64|d71|d81|g64|crt|prg|m3u|zip", "d64");
    }
}

/// cap32 never writes its images: no working copy, but every floppy.
#[test]
fn cap32_receives_both_floppies() {
    if in_child("cap32_receives_both_floppies", "dsk|sna|cdt|voc|cpr|m3u") {
        let bench = Bench::new("cap32", "dsk|sna|zip|cdt|voc|cpr|m3u");
        let mut app = bench.play(&bench.disks("dsk"));
        let disks = images(app.emulator());
        assert_eq!(names(&disks), ["Game (Disk 1).dsk", "Game (Disk 2).dsk"]);
        assert_eq!(std::fs::read(&disks[1]).unwrap(), b"disk b");
    }
}

#[test]
fn a_playlist_of_a_7z_is_played() {
    if in_child("a_playlist_of_a_7z_is_played", "st|m3u") {
        let bench = Bench::new("hatari", "st|m3u|zip");
        bench.disks("st");
        let list = bench.root.join("Game.m3u");
        std::fs::write(&list, "Game.7z\n").unwrap();
        let mut app = bench.play(&list);
        assert_eq!(
            names(&images(app.emulator())),
            ["Game (Disk 1).st", "Game (Disk 2).st"]
        );
    }
}

#[test]
fn a_cartridge_of_a_computer_is_extracted_for_the_game_only() {
    if in_child(
        "a_cartridge_of_a_computer_is_extracted_for_the_game_only",
        "d64|crt|m3u",
    ) {
        let bench = Bench::new("vice_x64", "d64|crt|m3u|zip");
        let mut app = bench.play(&bench.archive("Cart.7z", &[("Cart.crt", b"cartridge")]));
        assert_eq!(app.emulator().game_name(), "Cart");
        assert!(app.emulator().prepared_media().is_none());
        assert!(!bench.saves().join("Cart.disks").exists());
    }
}

#[test]
fn a_reset_waits_for_the_other_window_and_says_so() {
    if in_child("a_reset_waits_for_the_other_window_and_says_so", "st|m3u") {
        let bench = Bench::new("hatari", "st|m3u|zip");
        let mut app = bench.play(&bench.disks("st"));
        let save = bench.saves().join("Game.save");
        std::fs::write(&save, b"core save").unwrap();
        let marker = bench.saves().join("Game.no-adopt");
        let reset = Restart::ResetDisks {
            saves_core_dir: bench.saves(),
            work_dir: app.emulator().work_dir(),
            core_files: Some(CoreGameFiles {
                dir: bench.saves(),
                content_name: "Game".to_owned(),
                patterns: vec!["{game}.save".to_owned()],
                adopt_marker: Some(marker.clone()),
            }),
            originals: Vec::new(),
            told: Vec::new(),
        };
        // This session plays the role of another window.
        let why = reset
            .reset_and_report("Game", Message::clone)
            .expect("refused");
        let why = why.shown(Lang::Fr);
        assert!(why.contains("utilisées par une autre fenêtre"), "{why}");
        let folder = bench.saves().join("Game.disks");
        assert!(folder.is_dir() && save.is_file(), "nothing deleted");
        assert!(!marker.exists());
        // The order of the menu: the game is closed, then reset.
        drop(app);
        assert_eq!(reset.reset_and_report("Game", Message::clone), None);
        assert!(!folder.exists() && !save.exists());
    }
}

/// A folder in place of the lock file: it cannot be created nor opened, on any system.
fn break_the_lock(saves: &Path) {
    let lock = saves.join(".Game.disks.lock");
    let _ = std::fs::remove_file(&lock);
    std::fs::create_dir_all(lock).unwrap();
}

/// The library up to « Jouer quand même », pressed from the keyboard or the pad.
fn play_anyway(h: &mut Harness, core: &Path, file: &Path, saved: bool) -> App {
    let request = LaunchRequest {
        game: None,
        title: "Game".to_owned(),
        core: CoreId::new("hatari").unwrap(),
        core_path: core.to_owned(),
        content: GameContent::Files(vec![file.to_owned()]),
        computer: true,
        warnings: Vec::new(),
        system: None,
        region: None,
        spec: None,
        first_disk: None,
    };
    h.ui.events.push(LibraryEvent::Launch(Box::new(request)));
    let deadline = Instant::now() + Duration::from_secs(30);
    let wait = |what: &str| {
        assert!(Instant::now() < deadline, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(5));
    };
    while !h.ui.asking_unprotected() {
        wait("the question");
        assert!(h.frame(Vec::new()).is_empty());
    }
    h.frame(Vec::new());
    h.frame(Vec::new());
    assert_eq!(
        h.drawn()
            .contains(text::UNPROTECTED_SAVED_KEPT.get(Lang::Fr)),
        saved
    );
    h.key(egui_key(NavKey::Left));
    let mut events = h.key(egui_key(NavKey::Activate));
    loop {
        for event in events {
            if let LibraryEvent::LaunchPrepared(request, game) = event {
                let options = options(&h.ui.dirs, &request.core_path, file);
                return build(options, Some(*game));
            }
        }
        wait("the launch");
        events = h.frame(Vec::new());
    }
}

#[test]
fn an_unprotected_copy_is_played_on_a_temporary_one() {
    if in_child("an_unprotected_copy_is_played_on_a_temporary_one", "st|m3u") {
        let bench = Bench::new("hatari", "st|m3u|zip");
        let file = bench.disks("st");
        let mut h = harness(false);
        let (dirs, config) = (h.ui.dirs.clone(), h.ui.config.clone());
        write_info(&dirs, "hatari", "st|m3u|zip");
        h.ui = LibraryUi::open(dirs.clone(), config, false);
        h.frame(Vec::new());
        let saves = dirs.saves.join("hatari");

        // Disks saved by a first session, then the lock cannot be made any more.
        let normal = options(&dirs, &bench.core, &file);
        let GamePreparation::Ready(game) = prepare_game(&normal, &mut |_, _| {}).unwrap() else {
            panic!("to prepare");
        };
        let mut app = build(normal.clone(), Some(*game));
        assert!(app.can_reset_disks());
        let kept = images(app.emulator())[1].clone();
        std::fs::write(&kept, b"SAVED!").unwrap();
        drop(app);
        break_the_lock(&saves);

        let refused = prepare_game(&normal, &mut |_, _| {}).unwrap_err();
        let refused = refused.shown(Lang::Fr);
        assert!(
            refused.contains(crate::ui::text::LAUNCH_UNPROTECTED.get(Lang::Fr)),
            "{refused}"
        );
        let mut app = play_anyway(&mut h, &bench.core, &file, true);
        assert!(!app.can_reset_disks(), "nothing of this game to reset");
        // Save, then load, from the keyboard or the pad.
        let said = app.try_states();
        let why = crate::ui::text::STATES_REFUSED.get(Lang::Fr);
        assert_eq!(said.iter().filter(|m| *m == why).count(), 2, "{said:?}");
        // The menu refuses too, without asking about the state it would replace.
        let state = app.emulator().state_path(0).unwrap();
        std::fs::create_dir_all(state.parent().unwrap()).unwrap();
        std::fs::write(&state, b"held").unwrap();
        app.open_menu();
        app.state_action(crate::ui::StateAction::Save);
        assert_eq!(app.messages().iter().filter(|m| *m == why).count(), 3);
        assert_eq!(std::fs::read(&state).unwrap(), b"held");
        app.press_in_menu(&crate::ui::tests::Fixture::new(), &[Key::Enter]);
        assert!(!app.overlay.is_open(), "« Reprendre », not a question");
        assert!(app.reset_restart().is_err());
        assert_eq!(app.emulator().work_dir(), None);
        let temporary = images(app.emulator());
        assert!(!temporary[1].starts_with(&saves), "{temporary:?}");
        drop(app);
        assert_eq!(std::fs::read(&kept).unwrap(), b"SAVED!");

        // A game never played: same question, without the sentence.
        std::fs::remove_dir_all(saves.join("Game.disks")).unwrap();
        let mut app = play_anyway(&mut h, &bench.core, &file, false);
        assert_eq!(images(app.emulator()).len(), 2);
        drop(app);
        assert!(!saves.join("Game.disks").exists());
    }
}

/// What the DOS cores of the tests say, in their `.info` and in their binary.
const DOS: &str = "zip|dosz|exe|bat|m3u";
const DOS_7Z: &str = "zip|dosz|exe|bat|m3u|7z";

fn keen(bench: &Bench, name: &str) -> PathBuf {
    bench.archive(name, &[("KEEN.EXE", b"MZ keen"), ("DATA/A.DAT", b"level")])
}

/// `<cache>/<core>/from-7z/`.
fn copies(dirs: &DataDirs) -> PathBuf {
    zip_copies_dir(&dirs.cache_dir().join("dosbox_pure"))
}

/// Names in `dir`, without the lock files.
fn left(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.ends_with(".lock"))
        .collect();
    names.sort();
    names
}

/// The copy made for the game `app` plays.
fn copy_of(dirs: &DataDirs, app: &mut App) -> PathBuf {
    let save_name = app.emulator().identity().save_name.clone();
    zip_copy_path(&dirs.cache_dir().join("dosbox_pure"), &save_name)
}

#[test]
fn a_dos_archive_is_converted_once() {
    if in_child("a_dos_archive_is_converted_once", DOS) {
        let bench = Bench::new("dosbox_pure", DOS);
        let archive = keen(&bench, "Keen.7z");
        let mut app = bench.play(&archive);
        let copy = copy_of(&bench.dirs, &mut app);
        drop(app);
        assert!(copy.is_file(), "{copy:?}");
        // An old date tells a copy made again.
        let old = std::time::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let file = std::fs::File::options().write(true).open(&copy).unwrap();
        file.set_modified(old).unwrap();
        drop(file);
        drop(bench.play(&archive));
        assert_eq!(std::fs::metadata(&copy).unwrap().modified().unwrap(), old);
    }
}

/// Design §3.3: as it is for a core that reads `.7z`, unless a save was made with the converted copy.
#[test]
fn a_core_that_reads_7z_gets_the_archive_unless_a_save_needs_the_copy() {
    if in_child(
        "a_core_that_reads_7z_gets_the_archive_unless_a_save_needs_the_copy",
        DOS_7Z,
    ) {
        let bench = Bench::new("dosbox_pure", DOS_7Z);
        let archive = keen(&bench, "Keen.7z");
        let mut app = bench.play(&archive);
        let identity = app.emulator().identity().clone();
        drop(app);
        assert_eq!(left(&copies(&bench.dirs)), Vec::<String>::new());

        std::fs::create_dir_all(&identity.core_save_dir).unwrap();
        let save = format!("{}.pure.zip", identity.save_name);
        std::fs::write(identity.core_save_dir.join(save), b"progress").unwrap();
        let mut app = bench.play(&archive);
        assert!(copy_of(&bench.dirs, &mut app).is_file());
    }
}

#[test]
fn a_dos_folder_of_the_same_name_keeps_its_snapshot() {
    if in_child("a_dos_folder_of_the_same_name_keeps_its_snapshot", DOS) {
        let bench = Bench::new("dosbox_pure", DOS);
        let folder = bench.root.join("folders").join("Keen");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("KEEN.EXE"), b"MZ folder").unwrap();
        let mut options = options(&bench.dirs, &bench.core, &folder);
        options.content = GameContent::Folder {
            dir: folder.clone(),
            start: None,
        };
        let built = prepare_dos_snapshot(
            &bench.core,
            &options.content,
            &bench.dirs,
            &options.config,
            &mut |_, _| {},
        );
        assert_eq!(built, Ok(true));
        drop(build(options, None));
        let cache = bench.dirs.cache_dir().join("dosbox_pure");
        let snapshot = std::fs::read(cache.join("Keen.zip")).unwrap();

        let mut app = bench.play(&keen(&bench, "Keen.7z"));
        let copy = copy_of(&bench.dirs, &mut app);
        drop(app);
        assert!(copy.is_file() && copy.parent() == Some(&*copies(&bench.dirs)));
        assert_eq!(std::fs::read(cache.join("Keen.zip")).unwrap(), snapshot);
    }
}

#[test]
fn clearing_the_dos_cache_keeps_the_copy_being_played() {
    if in_child("clearing_the_dos_cache_keeps_the_copy_being_played", DOS) {
        let bench = Bench::new("dosbox_pure", DOS);
        let mut other = bench.play(&keen(&bench, "Other.7z"));
        let unused = copy_of(&bench.dirs, &mut other);
        drop(other);
        let mut app = bench.play(&keen(&bench, "Keen.7z"));
        let played = copy_of(&bench.dirs, &mut app);

        // « Vider le cache DOS » of the settings page.
        let mut h = harness(false);
        let config = h.ui.config.clone();
        h.ui = LibraryUi::open(bench.dirs.clone(), config.clone(), false);
        h.ui.clear_dos_cache();
        assert_eq!(
            h.ui.dos_cache.message,
            Some(Message::new(|l| text::dos_cache_cleared(l, 1)))
        );
        assert!(played.is_file() && !unused.exists());

        // The command line.
        let cleared = clear_dos_cache(&bench.dirs, &config).unwrap();
        assert_eq!((cleared.in_use, cleared.freed), (1, 0));
        drop(app);
        let cleared = clear_dos_cache(&bench.dirs, &config).unwrap();
        assert_eq!(cleared.in_use, 0);
        assert!(cleared.freed > 0 && !played.exists());
    }
}

/// The library with the DOS core of `bench` and `preparer` around the real one.
fn dos_library(bench: &Bench, preparer: Preparer) -> Harness {
    let mut h = harness(false);
    let config = h.ui.config.clone();
    h.ui = LibraryUi::open(bench.dirs.clone(), config, false);
    h.ui.preparer = preparer;
    h.frame(Vec::new());
    h
}

fn launch_dos(h: &mut Harness, bench: &Bench, file: &Path) {
    launch(h, bench, "dosbox_pure", file);
}

fn launch(h: &mut Harness, bench: &Bench, core: &str, file: &Path) {
    let request = LaunchRequest {
        game: None,
        title: "Keen".to_owned(),
        core: CoreId::new(core).unwrap(),
        core_path: bench.core.clone(),
        content: GameContent::Files(vec![file.to_owned()]),
        computer: core != "dosbox_pure",
        warnings: Vec::new(),
        system: None,
        region: None,
        spec: None,
        first_disk: None,
    };
    h.ui.events.push(LibraryEvent::Launch(Box::new(request)));
    assert!(h.frame(Vec::new()).is_empty());
}

fn until(h: &mut Harness, what: &str, done: impl Fn(&Harness) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(h) {
        assert!(Instant::now() < deadline, "never happened: {what}");
        assert!(h.frame(Vec::new()).is_empty());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_cancelled_conversion_leaves_nothing() {
    if in_child("a_cancelled_conversion_leaves_nothing", DOS) {
        let bench = Bench::new("dosbox_pure", DOS);
        let archive = keen(&bench, "Keen.7z");
        // The real conversion, held at its first report until « Annuler ».
        let writing = Arc::new(AtomicBool::new(false));
        let reached = Arc::clone(&writing);
        let real = Preparer::default();
        let held = Preparer {
            needs: real.needs,
            run: Arc::new(move |input, progress, cancel| {
                let mut hold = |p: emu_runtime::PrepareProgress<'_>| {
                    progress(p);
                    reached.store(true, Ordering::SeqCst);
                    while !cancel.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                };
                (real.run)(input, &mut hold, cancel)
            }),
        };
        let mut h = dos_library(&bench, held);
        launch_dos(&mut h, &bench, &archive);
        until(&mut h, "the conversion", |_| writing.load(Ordering::SeqCst));
        h.frame(Vec::new());
        h.key(Key::Escape);
        until(&mut h, "the end", |h| !h.ui.preparing());
        assert!(h.ui.dialog.is_none());
        assert_eq!(left(&copies(&bench.dirs)), Vec::<String>::new());
    }
}

#[test]
fn a_dos_archive_too_large_for_the_cache_is_explained() {
    if in_child("a_dos_archive_too_large_for_the_cache_is_explained", DOS) {
        let bench = Bench::new("dosbox_pure", DOS);
        let real = Preparer::default();
        let small = Preparer {
            needs: real.needs,
            run: Arc::new(move |mut input, progress, cancel| {
                input.options.archive_cache_bytes = 4;
                (real.run)(input, progress, cancel)
            }),
        };
        let mut h = dos_library(&bench, small);
        launch_dos(&mut h, &bench, &keen(&bench, "Keen.7z"));
        until(&mut h, "the refusal", |h| !h.ui.preparing());
        let Some(Dialog::Message(message)) = &h.ui.dialog else {
            panic!("a message expected");
        };
        let message = message.shown(Lang::Fr);
        assert!(message.contains("« Keen » : Keen.7z : "), "{message}");
        assert!(
            message.contains("augmentez le cache dans les Réglages"),
            "{message}"
        );
        assert_eq!(left(&copies(&bench.dirs)), Vec::<String>::new());
    }
}

#[test]
fn a_dos_list_of_7z_is_refused_from_every_side() {
    if in_child("a_dos_list_of_7z_is_refused_from_every_side", DOS) {
        let bench = Bench::new("dosbox_pure", DOS);
        keen(&bench, "Keen.7z");
        let list = bench.root.join("Keen.m3u");
        std::fs::write(&list, "Keen.7z\n").unwrap();
        let why = crate::ui::text::DOS_7Z_IN_LIST.get(Lang::Fr);

        let options = options(&bench.dirs, &bench.core, &list);
        let error = prepare_game(&options, &mut |_, _| {}).unwrap_err();
        let error = error.shown(Lang::Fr);
        assert!(error.contains(why), "{error}");
        let mut h = dos_library(&bench, Preparer::default());
        launch_dos(&mut h, &bench, &list);
        assert!(
            matches!(&h.ui.dialog, Some(Dialog::Message(m)) if m.shown(Lang::Fr).contains(why)),
            "refused before anything"
        );
        assert_eq!(left(&copies(&bench.dirs)), Vec::<String>::new());

        // « Ajouter une image » during a DOS game.
        let zip = bench.root.join("Keen.zip");
        std::fs::write(&zip, b"content").unwrap();
        let mut app = bench.play(&zip);
        let before = app.emulator().disks().map(|mut d| d.slots());
        let added = keen(&bench, "Disk2.7z");
        assert_eq!(
            app.add_disk_from_menu(added),
            Some(crate::ui::text::DOS_7Z_ADDED.get(Lang::Fr))
        );
        assert_eq!(app.emulator().disks().map(|mut d| d.slots()), before);
    }
}

/// Disks added from the menu in a session without prepared floppies: reset as before, and said when another window
/// keeps them away.
fn added_disks_of(bench: &Bench, content: GameContent, extra: &str, offered: bool) {
    let play = || {
        let mut options = options(&bench.dirs, &bench.core, Path::new("unused"));
        options.content = content.clone();
        let prepared = match prepare_game(&options, &mut |_, _| {}).unwrap() {
            GamePreparation::Ready(game) => Some(*game),
            _ => None,
        };
        build(options, prepared)
    };
    let added = bench.root.join(extra);
    std::fs::write(&added, b"extra").unwrap();
    let mut app = play();
    app.add_disk_from_menu(added);
    let folder = app.emulator().work_dir().expect("a folder of copies");
    assert!(folder.join(extra).is_file());
    assert_eq!(app.can_reset_disks(), offered);
    let reset = app.reset_restart().unwrap();
    drop(app);

    let name = folder.file_name().unwrap().to_string_lossy();
    let lock = std::fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.with_file_name(format!(".{name}.lock")))
        .unwrap();
    lock.lock().unwrap();
    let app = play();
    let why = crate::ui::text::ADDED_DISKS_NOT_RESTORED.get(Lang::Fr);
    assert!(
        app.messages().iter().any(|m| m == why),
        "{:?}",
        app.messages()
    );
    drop(app);
    drop(lock);
    let app = play();
    assert!(!app.messages().iter().any(|m| m == why));
    drop(app);

    assert_eq!(reset.reset_and_report("Game", Message::clone), None);
    assert!(!folder.exists());
}

// The disk menu never offered the reset without prepared floppies; the folder of the added ones is still the one a
// reset deletes.
#[test]
fn a_session_without_a_game_resets_its_added_disks() {
    if in_child("a_session_without_a_game_resets_its_added_disks", "st|m3u") {
        let bench = Bench::new("hatari", "st|m3u|zip");
        added_disks_of(&bench, GameContent::NoGame, "Extra.st", false);
    }
}

#[test]
fn a_session_of_a_plain_file_resets_its_added_disks() {
    if in_child(
        "a_session_of_a_plain_file_resets_its_added_disks",
        "d64|crt|m3u",
    ) {
        let bench = Bench::new("vice_x64", "d64|crt|m3u|zip");
        // The cartridge of a `.7z` is a plain file for the runtime, with no floppy prepared.
        let file = bench.archive("Cart.7z", &[("Cart.crt", b"cartridge")]);
        let content = GameContent::Files(vec![file]);
        added_disks_of(&bench, content, "Extra.d64", false);
    }
}

/// An archive replaced under the same name by one only the core can read: refused, with what to do.
#[test]
fn a_replaced_archive_says_to_rename_it() {
    if in_child("a_replaced_archive_says_to_rename_it", "st|7z|m3u") {
        let bench = Bench::new("hatari", "st|7z|m3u|zip");
        let file = bench.disks("st");
        drop(bench.play(&file));
        std::fs::write(&file, b"7z of a kind only the core knows").unwrap();
        let advice = crate::ui::text::REPLACED_ARCHIVE.get(Lang::Fr);

        let cli = prepare_game(&options(&bench.dirs, &bench.core, &file), &mut |_, _| {});
        let error = cli.unwrap_err();
        let error = error.shown(Lang::Fr);
        assert!(error.starts_with("Game.7z : "), "{error}");
        assert!(error.ends_with(advice), "{error}");

        let mut h = dos_library(&bench, Preparer::default());
        launch(&mut h, &bench, "hatari", &file);
        until(&mut h, "the refusal", |h| !h.ui.preparing());
        let Some(Dialog::Message(message)) = &h.ui.dialog else {
            panic!("a message expected");
        };
        let message = message.shown(Lang::Fr);
        assert!(message.contains(advice), "{message}");

        // No floppy was ever taken out of it: nothing to rename.
        std::fs::remove_dir_all(bench.saves().join("Game.disks")).unwrap();
        let ready = prepare_game(&options(&bench.dirs, &bench.core, &file), &mut |_, _| {});
        assert!(ready.is_ok(), "{ready:?}");
    }
}

/// A passing error of the runtime, from the library: French, with the title and the name of the archive.
#[test]
fn an_archive_changed_during_the_conversion_is_said_in_the_library() {
    if in_child(
        "an_archive_changed_during_the_conversion_is_said_in_the_library",
        DOS,
    ) {
        let bench = Bench::new("dosbox_pure", DOS);
        let failing = Preparer {
            needs: Preparer::default().needs,
            run: Arc::new(|_, _, _| {
                Err(emu_runtime::RuntimeError::Extraction {
                    archive: "Ke\u{202E}en.7z".to_owned(),
                    source: emu_runtime::ArchiveError::Changed,
                })
            }),
        };
        let mut h = dos_library(&bench, failing);
        launch_dos(&mut h, &bench, &keen(&bench, "Keen.7z"));
        until(&mut h, "the refusal", |h| !h.ui.preparing());
        let Some(Dialog::Message(message)) = &h.ui.dialog else {
            panic!("a message expected");
        };
        let message = message.shown(Lang::Fr);
        assert!(
            message
                .contains("« Keen » : Ke en.7z : archive changed during the conversion: try again"),
            "{message}"
        );
    }
}

/// Archives a DOS game cannot be made of, and what is said of each.
fn unconvertible() -> [(&'static str, Vec<String>, String); 3] {
    let deep = format!("{}X.EXE", "d/".repeat(17));
    let why = |a: &str, rest: &str| format!("{a} : {rest} Rien n'a été converti.");
    [
        (
            "Double.7z",
            vec!["A.DAT".to_owned(), "a.dat".to_owned()],
            why(
                "Double.7z",
                "le fichier « a.dat » a le même nom qu'un autre, aux majuscules près.",
            ),
        ),
        (
            "Colon.7z",
            vec!["C:KEEN.EXE".to_owned()],
            why(
                "Colon.7z",
                "le fichier « C:KEEN.EXE » a un nom impossible (caractère comme « : »).",
            ),
        ),
        (
            "Deep.7z",
            vec![deep],
            why(
                "Deep.7z",
                "dossiers imbriqués trop profondément (16 niveaux au plus).",
            ),
        ),
    ]
}

#[test]
fn a_dos_archive_that_cannot_be_converted_is_explained_in_the_library() {
    if in_child(
        "a_dos_archive_that_cannot_be_converted_is_explained_in_the_library",
        DOS,
    ) {
        let bench = Bench::new("dosbox_pure", DOS);
        for (name, entries, expected) in unconvertible() {
            let entries: Vec<(&str, &[u8])> =
                entries.iter().map(|e| (e.as_str(), &b"MZ"[..])).collect();
            let file = bench.archive(name, &entries);
            let mut h = dos_library(&bench, Preparer::default());
            launch_dos(&mut h, &bench, &file);
            until(&mut h, "the refusal", |h| !h.ui.preparing());
            let Some(Dialog::Message(message)) = &h.ui.dialog else {
                panic!("a message expected");
            };
            let message = message.shown(Lang::Fr);
            assert!(
                message.contains(&format!("« Keen » : {expected}")),
                "{message}"
            );
            assert_eq!(left(&copies(&bench.dirs)), Vec::<String>::new());

            // The command line.
            let options = options(&bench.dirs, &bench.core, &file);
            let error = prepare_game(&options, &mut |_, _| {}).unwrap_err();
            assert_eq!(error.shown(Lang::Fr), expected);
        }
    }
}

/// A state that cannot be written or read is told without the folders of the player.
#[test]
fn a_state_error_shows_no_folder() {
    if in_child("a_state_error_shows_no_folder", "st|m3u") {
        let bench = Bench::new("hatari", "st|m3u|zip");
        let mut app = bench.play(&bench.disks("st"));
        // A file where the states folder should be.
        let _ = std::fs::remove_dir_all(&bench.dirs.states);
        std::fs::write(&bench.dirs.states, b"x").unwrap();
        let said = app.try_states();
        let root = bench.dirs.root.to_string_lossy().into_owned();
        assert!(said.iter().any(|m| m.contains("impossible")), "{said:?}");
        assert!(!said.iter().any(|m| m.contains(&root)), "{said:?}");
    }
}

/// The saves cannot be written: the journal names the file, never its folder.
#[test]
fn a_failed_write_of_the_sram_logs_no_folder() {
    if in_child("a_failed_write_of_the_sram_logs_no_folder", "st|m3u") {
        use crate::log::{LogBuffer, capture_layer};
        use tracing_subscriber::layer::SubscriberExt as _;
        let bench = Bench::new("hatari", "st|m3u|zip");
        let mut app = bench.play(&bench.disks("st"));
        // The mock writes its SRAM while Start is held.
        let mut start = emu_runtime::ScriptedInput::new().press(
            0,
            emu_runtime::JoypadButton::Start,
            0..u64::MAX,
        );
        app.emulator()
            .run_frame(&mut start, &mut emu_runtime::NullSink)
            .unwrap();
        let sram = app.emulator().sram_path();
        std::fs::create_dir_all(&sram).unwrap();
        tracing::subscriber::with_default(
            tracing_subscriber::registry().with(capture_layer()),
            || {
                app.flush_sram();
                app.emulator().save_state(0).unwrap();
                app.emulator().load_state(0).unwrap();
                // Tries again.
                drop(app);
            },
        );
        let lines = LogBuffer::global().snapshot(0);
        let said: Vec<_> = lines.into_iter().map(|l| l.message).collect();
        let name = sram.file_name().unwrap().to_string_lossy();
        let failed = |m: &String| m.contains("cannot write the SRAM") && m.contains(&*name);
        assert!(said.iter().any(failed), "{said:?}");
        for line in ["state saved", "state loaded", "SRAM not saved"] {
            assert!(said.iter().any(|m| m.contains(line)), "{line}: {said:?}");
        }
        let root = bench.root.to_string_lossy();
        assert!(!said.iter().any(|m| m.contains(&*root)), "{said:?}");
    }
}

/// What was said of the CD of a command line, then the advice about the cache: one message each.
#[test]
fn the_notices_of_a_cd_are_said_in_the_game_and_the_cache_once() {
    if in_child(
        "the_notices_of_a_cd_are_said_in_the_game_and_the_cache_once",
        "st|m3u",
    ) {
        use crate::launch_prepare::DiscNotice;
        let bench = Bench::new("hatari", "st|m3u|zip");
        let mut app = bench.play(&bench.disks("st"));
        let before = app.messages().len();
        let full = DiscNotice::OverLimit { bytes: 1_000_000 };
        app.say_disc_notices(&[full, DiscNotice::Cd32xOtherCore]);
        assert!(app.cache_advice_given);
        app.advise_cache();
        let said = app.messages();
        let shown = |n: DiscNotice| n.message().shown(Lang::Fr).to_owned();
        assert_eq!(
            said[..said.len() - before],
            [shown(DiscNotice::Cd32xOtherCore), shown(full)]
        );
    }
}

/// How many times the save and load keys said that a state does not hold the disks, in the language `l`: as launched,
/// then once `added` came from the menu.
fn disk_warnings(bench: &Bench, files: &[PathBuf], added: Option<&Path>, l: Lang) -> Vec<usize> {
    let mut options = LaunchOptions {
        content: GameContent::Files(files.to_vec()),
        ..options(&bench.dirs, &bench.core, &files[0])
    };
    options.config.ui.language = Some(l);
    let prepared = match prepare_game(&options, &mut |_, _| {}).unwrap() {
        GamePreparation::Ready(game) => Some(*game),
        GamePreparation::NotNeeded => None,
        GamePreparation::Cancelled => panic!("canceled"),
    };
    let mut app = build(options, prepared);
    let count = |app: &mut App| {
        app.try_states();
        let said = app.try_states();
        let loaded = crate::ui::text::state_loaded(l, 0);
        assert!(said.contains(&loaded), "{said:?}");
        let warning = crate::ui::text::STATES_DISKS_WARNING.get(l);
        said.iter().filter(|m| *m == warning).count()
    };
    assert_eq!(images(app.emulator()).len(), files.len());
    let mut warnings = vec![count(&mut app)];
    if let Some(added) = added {
        app.add_disk_from_menu(added.to_owned());
        assert_eq!(images(app.emulator()).len(), files.len() + 1);
        warnings.push(count(&mut app));
    }
    warnings
}

/// Said once, unless every image is a CD at that time; always for DOS, whose changed files no state holds.
#[test]
fn a_state_warns_about_the_disks_unless_they_are_all_cds() {
    if in_child(
        "a_state_warns_about_the_disks_unless_they_are_all_cds",
        "st|dsk|adf|ipf|zip|iso|chd|pbp|m3u",
    ) {
        for (id, launched, added, expected) in [
            ("pcsx_rearmed", &["a.chd", "b.CHD"][..], None, &[0][..]),
            ("pcsx_rearmed", &["a.pbp", "b.pbp"], None, &[0]),
            ("pcsx_rearmed", &["a.chd", "b.chd"], Some("c.st"), &[0, 1]),
            ("hatari", &["a.st", "b.st"], None, &[1]),
            ("cap32", &["a.dsk", "b.dsk"], None, &[1]),
            // Read in place: no working copy at the launch, nor in `PreparedMedia::work_dir` afterwards.
            ("puae", &["a.ipf"], Some("b.adf"), &[1, 1]),
            ("dosbox_pure", &["a.zip"], None, &[1]),
            ("dosbox_pure", &["a.iso"], None, &[1]),
        ] {
            for l in Lang::ALL {
                let bench = Bench::new(id, "st|dsk|adf|ipf|zip|iso|chd|pbp|m3u");
                let write = |name: &str| {
                    let file = bench.root.join(name);
                    std::fs::write(&file, name).unwrap();
                    file
                };
                let files: Vec<_> = launched.iter().map(|n| write(n)).collect();
                let added = added.map(write);
                assert_eq!(
                    disk_warnings(&bench, &files, added.as_deref(), l),
                    expected,
                    "{id} {launched:?} {l:?}"
                );
            }
        }
    }
}

/// Changes the header of the state of slot 0; its file.
fn edit_state(emu: &Emulator, edit: impl FnOnce(&mut emu_runtime::StateHeader)) -> PathBuf {
    let path = emu.state_path(0).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let (mut header, payload) = emu_runtime::decode_state(&bytes).unwrap();
    edit(&mut header);
    std::fs::write(&path, emu_runtime::encode_state(&header, payload)).unwrap();
    path
}

/// A state of before 8.1 is asked about for hatari (here without a menu to ask in: refused, with the reason), from the
/// keyboard as from the menu; vice keeps no path.
#[test]
fn a_state_of_before_the_note_is_asked_about_for_the_cores_that_keep_paths() {
    if in_child(
        "a_state_of_before_the_note_is_asked_about_for_the_cores_that_keep_paths",
        "st|d64|m3u",
    ) {
        for (id, ext, asked) in [("hatari", "st", true), ("vice_x64", "d64", false)] {
            let bench = Bench::new(id, &format!("{ext}|m3u|zip"));
            let mut app = bench.play(&bench.disks(ext));
            let said = app.try_states();
            assert!(
                said.iter()
                    .any(|m| m == &crate::ui::text::state_loaded(Lang::Fr, 0)),
                "{said:?}"
            );
            // As a version before 8.1 wrote it.
            edit_state(app.emulator(), |h| assert!(h.work_dir.take().is_some()));
            for from_menu in [true, false] {
                let before = app.messages().len();
                let (loaded, said) = app.ask_to_load(from_menu);
                assert_eq!(loaded, !asked, "{id}: {said:?}");
                // Newest first.
                let last = &said[..said.len() - before];
                let explained = matches!(last, [m] if m.contains("avant la version 8.1")
                    && m.contains("d'autres disquettes")
                    && !m.contains("même nom"));
                assert_eq!(explained, asked, "{last:?}");
            }
        }
    }
}

/// A state made before the player started over is refused at once, whatever else could be asked about it.
#[test]
fn a_state_of_before_starting_over_is_refused_without_a_question() {
    if in_child(
        "a_state_of_before_starting_over_is_refused_without_a_question",
        "st|m3u",
    ) {
        let bench = Bench::new("hatari", "st|m3u|zip");
        let file = bench.disks("st");
        let mut app = bench.play(&file);
        app.try_states();
        // Of another file of the same name too: that would be a question.
        let state = edit_state(app.emulator(), |h| {
            h.game_fp = Some("1:00000000".to_owned());
        });
        let reset = Restart::ResetDisks {
            saves_core_dir: bench.saves(),
            work_dir: app.emulator().work_dir(),
            core_files: None,
            originals: Vec::new(),
            told: Vec::new(),
        };
        drop(app);
        assert_eq!(reset.reset_and_report("Game", Message::clone), None);
        let mut app = bench.play(&file);
        for from_menu in [true, false] {
            let before = app.messages().len();
            let (loaded, said) = app.ask_to_load(from_menu);
            assert!(!loaded);
            let last = &said[..said.len() - before];
            assert!(
                matches!(last, [m] if m.contains("other copies of the floppy disks") && !m.contains("same name")),
                "explained, no question: {last:?}"
            );
        }
        assert!(state.is_file(), "kept");
    }
}

/// The shortcut asks in the menu; « Non » loads nothing and « Oui » loads. Without a window: the action of the shortcut
/// is given to the game, and the real screen of the question gets the keys.
#[test]
fn a_state_asked_about_is_loaded_on_yes_from_the_keyboard_or_the_pad() {
    use crate::gamepad::{GamepadInput, GamepadSource, PadButton};
    use crate::ui::{StateAction, UiAction, tests::Fixture};
    if in_child(
        "a_state_asked_about_is_loaded_on_yes_from_the_keyboard_or_the_pad",
        "st|m3u",
    ) {
        let bench = Bench::new("hatari", "st|m3u|zip");
        let mut app = bench.play(&bench.disks("st"));
        app.try_states();
        edit_state(app.emulator(), |h| h.work_dir = None);
        app.menu_without_window = true;
        let hotkeys = Config::default().hotkeys;
        let keyboard = hotkeys.action_for(hotkeys.load_state).unwrap();
        let pad =
            GamepadInput::<Box<dyn GamepadSource>>::hotkey_for(PadButton::Mode, PadButton::L1)
                .unwrap();
        let (down, enter) = (egui_key(NavKey::Down), egui_key(NavKey::Activate));
        for (what, shortcut, keys, loaded) in [
            ("keyboard, no", keyboard, vec![Key::Enter], false),
            ("keyboard, yes", keyboard, vec![Key::Tab, Key::Enter], true),
            ("pad, no", pad, vec![enter], false),
            ("pad, yes", pad, vec![down, enter], true),
        ] {
            let before = app.messages().len();
            app.state_hotkey(shortcut);
            assert_eq!(app.messages().len(), before, "{what}: only asked");
            let screen = Fixture::new();
            let actions = screen.answer(&mut app.overlay, &keys);
            match actions.as_slice() {
                [UiAction::Resume] => app.close_overlay(),
                [UiAction::State(StateAction::ConfirmLoad(slot))] => app.confirm_load_state(*slot),
                other => panic!("{what}: {other:?}"),
            }
            assert!(!app.overlay.is_open(), "{what}: back to the game");
            let said = app.messages();
            let expected = crate::ui::text::state_loaded(Lang::Fr, 0);
            let last = &said[..said.len() - before];
            assert_eq!(last.contains(&expected), loaded, "{what}: {last:?}");
            assert_eq!(last.len(), usize::from(loaded), "{what}: {last:?}");
        }
    }
}

/// The menu asks before it replaces what a slot holds, and « Non » or Esc write nothing. An empty slot and the shortcuts
/// ask nothing.
#[test]
fn the_menu_asks_before_it_replaces_a_state() {
    use crate::gamepad::{GamepadInput, GamepadSource, PadButton};
    use crate::ui::tests::Fixture;
    if in_child("the_menu_asks_before_it_replaces_a_state", "st|m3u") {
        const SAVE: [Key; 4] = [Key::Tab, Key::Tab, Key::Tab, Key::Enter];
        let bench = Bench::new("hatari", "st|m3u|zip");
        let mut app = bench.play(&bench.disks("st"));
        let state = app.emulator().state_path(0).unwrap();
        let saved = |app: &App| {
            let said = app.messages();
            said.iter().filter(|m| *m == "État 0 sauvegardé.").count()
        };
        let screen = Fixture::new();
        app.open_menu();
        app.press_in_menu(&screen, &SAVE);
        assert_eq!(saved(&app), 1, "nothing to lose");
        assert!(state.is_file());

        // As made long ago, then a file that is not a state.
        edit_state(app.emulator(), |h| h.created_unix = 1);
        let old = std::fs::read(&state).unwrap();
        for held in [old.as_slice(), b"not a state"] {
            std::fs::write(&state, held).unwrap();
            let before = saved(&app);
            for no in [Key::Enter, Key::Escape] {
                app.open_menu();
                app.press_in_menu(&screen, &SAVE);
                app.press_in_menu(&screen, &[no]);
                assert!(app.overlay.is_open(), "{no:?}: back to the menu");
                assert_eq!(std::fs::read(&state).unwrap(), held, "{no:?}");
                assert_eq!(saved(&app), before, "{no:?}");
            }
            app.open_menu();
            app.press_in_menu(&screen, &SAVE);
            app.press_in_menu(&screen, &[Key::Tab, Key::Enter]);
            assert!(app.overlay.is_open());
            assert_eq!(saved(&app), before + 1);
            let (header, _) = app.emulator().state_info(0).unwrap();
            assert!(header.created_unix > 1);
        }

        app.close_overlay();
        let hotkeys = Config::default().hotkeys;
        let keyboard = hotkeys.action_for(hotkeys.save_state).unwrap();
        let pad =
            GamepadInput::<Box<dyn GamepadSource>>::hotkey_for(PadButton::Mode, PadButton::R1)
                .unwrap();
        for shortcut in [keyboard, pad] {
            let before = saved(&app);
            app.state_hotkey(shortcut);
            assert_eq!(saved(&app), before + 1);
            assert!(!app.overlay.is_open());
        }
    }
}

/// Saved from the menu, a state shows its own picture at once, in the place of the one it replaced.
#[test]
fn a_state_saved_from_the_menu_shows_its_picture() {
    use crate::ui::tests::Fixture;
    if in_child("a_state_saved_from_the_menu_shows_its_picture", "st|m3u") {
        let bench = Bench::new("hatari", "st|m3u|zip");
        let mut app = bench.play(&bench.disks("st"));
        let screen = Fixture::new();
        // The image of the mock (64 x 48) in 320 x 160, and its last pixel, five bits for each color.
        let play = |app: &mut App, color: &str| {
            app.emulator().set_option("mock_color", color).unwrap();
            app.frame_with_keys(&[]);
            let [.., r, g, b, _] = *app.emulator().frame().pixels() else {
                panic!("no image");
            };
            let [r, g, b] = [r, g, b].map(|v| (v & 0xf8) | (v >> 5));
            (egui::vec2(213.0, 160.0), egui::Color32::from_rgb(r, g, b))
        };
        let red = play(&mut app, "red");
        app.open_menu();
        assert_eq!(app.press_in_menu(&screen, &[]), []);
        let save = [Key::Tab, Key::Tab, Key::Tab, Key::Enter];
        assert_eq!(app.press_in_menu(&screen, &save), [red]);
        app.close_overlay();

        let blue = play(&mut app, "blue");
        assert_ne!(red, blue);
        app.open_menu();
        assert_eq!(app.press_in_menu(&screen, &save), [red], "the question");
        let replace = [Key::Tab, Key::Enter];
        assert_eq!(app.press_in_menu(&screen, &replace), [blue]);
        // Another slot, and back.
        let next = [Key::Tab, Key::Tab, Key::ArrowRight];
        assert_eq!(app.press_in_menu(&screen, &next), []);
        assert_eq!(app.press_in_menu(&screen, &[Key::ArrowLeft]), [blue]);
    }
}

/// Each game has copies over the limit: said in the first one of the session only.
#[test]
fn a_cache_too_small_is_said_once_in_a_session() {
    if in_child("a_cache_too_small_is_said_once_in_a_session", "st|m3u") {
        let bench = Bench::new("hatari", "st|m3u|zip");
        let real = Preparer::default();
        let small = Preparer {
            needs: real.needs,
            run: Arc::new(move |mut input, progress, cancel| {
                input.options.archive_cache_bytes = 1;
                (real.run)(input, progress, cancel)
            }),
        };
        let mut h = dos_library(&bench, small);
        let advised = |h: &mut Harness, name: &str| {
            let (a, b) = (format!("{name} (Disk 1).st"), format!("{name} (Disk 2).st"));
            let archive = format!("{name}.7z");
            let file = bench.archive(&archive, &[(&a, b"disk a"), (&b, b"disk b")]);
            launch(h, &bench, "hatari", &file);
            let deadline = Instant::now() + Duration::from_secs(30);
            let game = loop {
                assert!(Instant::now() < deadline, "never launched");
                let mut events = h.frame(Vec::new()).into_iter();
                if let Some(LibraryEvent::LaunchPrepared(_, game)) = events.next() {
                    break game;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let mut app = build(options(&bench.dirs, &bench.core, &file), Some(*game));
            h.ui.advise_cache_in(&mut app);
            h.ui.cache_advice_from(&app);
            let said = app.messages();
            said.iter()
                .filter(|m| m.contains("augmentez le cache"))
                .count()
        };
        assert_eq!(advised(&mut h, "First"), 1);
        assert_eq!(advised(&mut h, "Second"), 0);
        h.ui.cache_advice_given = false;
        assert_eq!(
            advised(&mut h, "Third"),
            1,
            "the copies are over the limit each time"
        );
    }
}

/// The language is the one of the interface: the core keeps the options it was given.
#[test]
fn the_language_chosen_in_game_leaves_the_options_of_the_core() {
    if in_child(
        "the_language_chosen_in_game_leaves_the_options_of_the_core",
        "st|m3u",
    ) {
        let bench = Bench::new("hatari", "st|m3u|zip");
        let mut app = bench.play(&bench.disks("st"));
        let options = app.emulator().options();
        let (key, value) = options
            .iter()
            .find_map(|o| {
                let other = o.values.iter().find(|v| v.value != o.current)?;
                Some((o.key.clone(), other.value.clone()))
            })
            .expect("a core with options");
        app.emulator().set_option(&key, &value).unwrap();
        let before = app.emulator().options();
        assert_ne!(before, options);
        for lang in [Lang::En, Lang::Fr] {
            app.set_language(lang);
            assert_eq!(app.emulator().options(), before);
        }
    }
}

/// The choice made in the menu: saved at once, given back to the library; a locked file is not touched.
#[test]
fn the_language_chosen_in_game_is_saved_and_given_back() {
    if in_child(
        "the_language_chosen_in_game_is_saved_and_given_back",
        "st|m3u",
    ) {
        let bench = Bench::new("hatari", "st|m3u|zip");
        let game = bench.disks("st");
        let file = &bench.dirs.config_file;
        let mut app = bench.play(&game);
        app.set_language(Lang::En);
        assert_eq!(app.messages()[0], "Configuration saved.");
        assert_eq!(Config::load_or_default(file).language(), Lang::En);
        assert_eq!(app.detach().config.language(), Lang::En);
        drop(app);

        std::fs::write(file, "[ui").unwrap();
        let mut app = bench.play_with(&game, Config::load_or_default(file));
        app.set_language(Lang::En);
        assert_eq!(
            app.messages()[0],
            crate::ui::text::CONFIG_LOCKED.get(Lang::En)
        );
        assert_eq!(app.detach().config.language(), Lang::En);
        assert_eq!(std::fs::read_to_string(file).unwrap(), "[ui");
    }
}

/// A machine that imposes an option over the settings of the core: the value of the core chosen for the game is a
/// choice, and « Réglages par défaut » gives the imposed one back to the running core.
#[test]
fn an_imposed_option_is_what_the_game_goes_back_to() {
    if in_child("an_imposed_option_is_what_the_game_goes_back_to", "cue") {
        let bench = Bench::new("puae", "cue");
        std::fs::create_dir_all(&bench.dirs.custom_systems).unwrap();
        let draft = emu_library::CustomSystemDraft {
            id: "cd32".into(),
            name: "Amiga CD32".into(),
            database: Some("Commodore - CD32".into()),
            extensions: vec!["cue".into()],
            dats: Vec::new(),
            screenscraper: None,
            igdb: None,
            cores: vec!["puae".into()],
            ignored_firmware: Vec::new(),
            computer: false,
            origin: emu_library::DefinitionOrigin {
                core: "puae".into(),
                info_name: None,
                created_by: "8.4.0".into(),
                created_unix: 1_764_028_800,
            },
        };
        let official = emu_library::Catalog::official();
        emu_library::write_custom(&bench.dirs.custom_systems, &draft, &official).unwrap();
        crate::publish_catalog(&bench.dirs);
        let game = bench.root.join("Game.cue");
        std::fs::write(&game, b"FILE \"Game.bin\" BINARY\n").unwrap();
        let mut config = Config::default();
        config.core_options.insert(
            "puae".into(),
            [("puae_model", "A500"), ("mock_color", "green")]
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .into(),
        );
        let mut app = build(
            LaunchOptions {
                config,
                computer: false,
                game_system: Some("Commodore - CD32".into()),
                ..options(&bench.dirs, &bench.core, &game)
            },
            None,
        );
        let owned = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        assert_eq!(app.imposed_options, [owned("puae_model", "CD32")]);
        // Its Kickstart is named by the `.info`: no table, and never « built into the core » (AROS).
        let checked = crate::launch_firmware::check_launch_firmware(
            &bench.dirs.system,
            &crate::cores_ui::preferences(&Config::default().cores),
            &emu_assets::cores::CoreId::new("puae").unwrap(),
            Some(&game),
            crate::launch_firmware::GameFacts {
                database: Some("Commodore - CD32"),
                ..Default::default()
            },
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        assert_eq!(checked, None);
        // The mock core has no model: one of its own options stands for it.
        app.imposed_options = vec![owned("mock_color", "blue")];
        app.game_scope = true;
        app.set_option("mock_color", "green");
        assert_eq!(app.own_options().get("mock_color").unwrap(), "green");
        app.default_game_options();
        assert!(app.own_options().is_empty());
        let options = app.emulator().options();
        let color = options.iter().find(|o| o.key == "mock_color").unwrap();
        assert_eq!(color.current, "blue");
    }
}
