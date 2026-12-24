//! A `.7z` down to the core (ADR 0027): the real preparation of `emu-runtime`, `App::build` and the mock core, which
//! takes its extensions and its disk control from the environment: each test runs itself again in a child process.

use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use emu_runtime::{Emulator, zip_copy_path};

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
mod mock_core;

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
        let options = options(&self.dirs, &self.core, file);
        let prepared = match prepare_game(&options, &mut |_, _| {}).unwrap() {
            GamePreparation::Ready(game) => Some(*game),
            GamePreparation::NotNeeded => None,
            GamePreparation::Cancelled => panic!("cancelled"),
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

fn options(dirs: &DataDirs, core: &Path, file: &Path) -> LaunchOptions {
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
    }
}

fn build(options: LaunchOptions, prepared: Option<PreparedGame>) -> App {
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
        };
        // This session plays the role of another window.
        let why = reset.reset_refusal("Game").expect("refused");
        assert!(why.contains("utilisées par une autre fenêtre"), "{why}");
        let folder = bench.saves().join("Game.disks");
        assert!(folder.is_dir() && save.is_file(), "nothing deleted");
        assert!(!marker.exists());
        // The order of the menu: the game is closed, then reset.
        drop(app);
        assert_eq!(reset.reset_refusal("Game"), None);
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
    assert_eq!(h.drawn().contains(text::UNPROTECTED_SAVED_KEPT), saved);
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
        assert!(!app.has_temporary_copies());
        let kept = images(app.emulator())[1].clone();
        std::fs::write(&kept, b"SAVED!").unwrap();
        drop(app);
        break_the_lock(&saves);

        let refused = prepare_game(&normal, &mut |_, _| {}).unwrap_err();
        assert!(
            refused.contains(crate::ui::text::LAUNCH_UNPROTECTED),
            "{refused}"
        );
        let mut app = play_anyway(&mut h, &bench.core, &file, true);
        assert!(app.has_temporary_copies(), "nothing to reset");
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
    zip_copy_path(&dirs.cache_dir().join("dosbox_pure"), "any")
        .parent()
        .unwrap()
        .to_owned()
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
        assert_eq!(h.ui.dos_cache.message, Some(text::dos_cache_cleared(1)));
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
    let request = LaunchRequest {
        game: None,
        title: "Keen".to_owned(),
        core: CoreId::new("dosbox_pure").unwrap(),
        core_path: bench.core.clone(),
        content: GameContent::Files(vec![file.to_owned()]),
        computer: false,
        warnings: Vec::new(),
        system: None,
        region: None,
        spec: None,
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
        let why = crate::ui::text::DOS_7Z_IN_LIST;

        let options = options(&bench.dirs, &bench.core, &list);
        let error = prepare_game(&options, &mut |_, _| {}).unwrap_err();
        assert!(error.contains(why), "{error}");
        let mut h = dos_library(&bench, Preparer::default());
        launch_dos(&mut h, &bench, &list);
        assert!(
            matches!(&h.ui.dialog, Some(Dialog::Message(m)) if m.contains(why)),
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
            Some(crate::ui::text::DOS_7Z_ADDED)
        );
        assert_eq!(app.emulator().disks().map(|mut d| d.slots()), before);
    }
}
