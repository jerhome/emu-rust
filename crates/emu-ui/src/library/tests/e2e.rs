//! A `.7z` down to the core (ADR 0027): the real preparation of `emu-runtime`, `App::build` and the mock core, which
//! takes its extensions and its disk control from the environment: each test runs itself again in a child process.

use std::process::Command;
use std::time::{Duration, Instant};

use emu_runtime::Emulator;

use super::*;
use crate::app::{App, CoreGameFiles, Restart};
use crate::gamepad::NavKey;
use crate::library::host::egui_key;
use crate::{GamePreparation, LaunchOptions, PreparedGame, prepare_game};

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
        computer: true,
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
            game: app.emulator().game_name().to_owned(),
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
