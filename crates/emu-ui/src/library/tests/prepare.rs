//! The gate that extracts a `.7z` before its launch (design v8.1 §3.1), driven without a screen. A fake preparation
//! stands for the one of `emu-runtime`, which has its own tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use emu_runtime::{
    ArchiveError, ContentSpec, PrepareProgress, PreparedLaunch, RuntimeError, UnprotectedCopy,
};

use super::*;
use crate::gamepad::NavKey;
use crate::launch_prepare::{PrepareInput, Preparer};
use crate::library::host::egui_key;

const SNES: &str = "Nintendo - Super Nintendo Entertainment System";
const ROM: &[u8] = b"not a real game";

/// What the fake preparation does, one order at a time.
enum Order {
    Report(u64, u64, &'static str),
    /// Ends well, even after a cancellation (which then came too late).
    Finish,
    Fail(fn() -> ArchiveError),
    /// The working copy cannot be locked.
    Unprotected,
    /// Same, and disks were already saved for the game.
    UnprotectedSaved,
}

/// Core, content and extensions of a preparation.
type Started = (String, ContentSpec, Vec<String>);

struct Rig {
    h: Harness,
    orders: mpsc::Sender<Order>,
    /// Each preparation started.
    started: Arc<Mutex<Vec<Started>>>,
    /// What each of them was told about a copy that cannot be locked.
    unprotected: Arc<Mutex<Vec<UnprotectedCopy>>>,
    /// Preparations that are over.
    ended: Arc<AtomicUsize>,
}

/// A prepared launch of `emu-runtime`, whose content needs nothing.
fn passed_through(input: &PrepareInput) -> PreparedLaunch {
    emu_runtime::prepare_launch(
        &input.core_id,
        ContentSpec::File("plain.sfc".into()),
        &input.identity,
        &input.extensions,
        &input.options,
        &mut |_| {},
        &AtomicBool::new(false),
    )
    .unwrap()
}

fn is_7z(spec: &ContentSpec, extensions: &[String]) -> bool {
    match spec {
        ContentSpec::ZipCopy { .. } => true,
        ContentSpec::Media { set, .. } => {
            set.images.iter().any(|f| crate::content::has_7z_ext(f))
                && !extensions.iter().any(|e| e == "7z")
        }
        ContentSpec::File(p) => {
            crate::content::has_7z_ext(p) && !extensions.iter().any(|e| e == "7z")
        }
        _ => false,
    }
}

/// The library with the `.info` of two cores and the fake preparation.
fn rig() -> Rig {
    let mut h = harness(false);
    let info = h.ui.dirs.cores.join("info");
    std::fs::create_dir_all(&info).unwrap();
    for (core, extensions) in [("snes9x", "smc|sfc"), ("puae", "adf|zip|7z")] {
        std::fs::write(
            info.join(format!("{core}_libretro.info")),
            format!("display_name = \"{core}\"\nsupported_extensions = \"{extensions}\"\n"),
        )
        .unwrap();
    }
    h.ui = LibraryUi::open(h.ui.dirs.clone(), h.ui.config.clone(), false);
    let (orders, rx) = mpsc::channel();
    let rx = Mutex::new(rx);
    let started = Arc::new(Mutex::new(Vec::new()));
    let ended = Arc::new(AtomicUsize::new(0));
    let unprotected = Arc::new(Mutex::new(Vec::new()));
    let told = Arc::clone(&unprotected);
    let (seen, over) = (Arc::clone(&started), Arc::clone(&ended));
    h.ui.preparer = Preparer {
        needs: is_7z,
        run: Arc::new(move |input, progress, cancel| {
            seen.lock().unwrap().push((
                input.core_id.clone(),
                input.spec.clone(),
                input.extensions.clone(),
            ));
            told.lock().unwrap().push(input.options.unprotected);
            let failed = |source| {
                Err(RuntimeError::Extraction {
                    archive: "Zelda.7z".to_owned(),
                    source,
                })
            };
            let rx = rx.lock().unwrap();
            let result = loop {
                match rx.recv_timeout(Duration::from_millis(5)) {
                    Ok(Order::Report(done, total, entry)) => {
                        progress(PrepareProgress { done, total, entry });
                    }
                    Ok(Order::Finish) => break Ok(passed_through(&input)),
                    Ok(Order::Fail(why)) => break failed(why()),
                    Ok(Order::Unprotected) => break Err(RuntimeError::UnprotectedCopy),
                    Ok(Order::UnprotectedSaved) => {
                        break Err(RuntimeError::UnprotectedSavedCopy);
                    }
                    Err(_) if cancel.load(Ordering::Relaxed) => {
                        break failed(ArchiveError::Cancelled);
                    }
                    Err(_) => {}
                }
            };
            over.fetch_add(1, Ordering::SeqCst);
            result
        }),
    };
    h.frame(Vec::new());
    Rig {
        h,
        orders,
        started,
        unprotected,
        ended,
    }
}

impl Rig {
    fn archive(&self, name: &str, entry: &str) -> PathBuf {
        let dir = self.h.ui.dirs.root.join("roms").join("snes");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        crate::test_archive::write_7z(&path, &[(entry, ROM)]);
        path
    }

    fn request(&self, core: &str, file: &Path) -> LaunchRequest {
        LaunchRequest {
            game: None,
            title: "Zelda".to_owned(),
            core: CoreId::new(core).unwrap(),
            core_path: PathBuf::from(format!("{core}_libretro.so")),
            content: GameContent::Files(vec![file.to_owned()]),
            computer: false,
            warnings: Vec::new(),
            system: Some(SNES.to_owned()),
            region: None,
            spec: None,
            first_disk: None,
        }
    }

    /// Launches as a dialog does: the core is marked in use.
    fn launch(&mut self, request: LaunchRequest) -> Vec<LibraryEvent> {
        let manager = self.h.ui.cores.manager().unwrap();
        manager.set_in_use(Some(request.core.clone()));
        self.h
            .ui
            .events
            .push(LibraryEvent::Launch(Box::new(request)));
        self.h.frame(Vec::new())
    }

    /// Frames until `done`; the events seen meanwhile.
    fn until(&mut self, what: &str, done: impl Fn(&Rig) -> bool) -> Vec<LibraryEvent> {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut events = Vec::new();
        while !done(self) {
            assert!(Instant::now() < deadline, "never happened: {what}");
            events.extend(self.h.frame(Vec::new()));
            std::thread::sleep(Duration::from_millis(5));
        }
        events
    }

    fn started(&self) -> usize {
        self.started.lock().unwrap().len()
    }

    /// Launches `Zelda.7z` and waits for its extraction to start, window drawn.
    fn extracting(&mut self) {
        let path = self.archive("Zelda.7z", "Zelda.sfc");
        let request = self.request("snes9x", &path);
        assert!(self.launch(request).is_empty(), "held back");
        let before = self.started();
        self.until("the extraction starts", |r| r.started() > before);
        self.h.frame(Vec::new());
    }

    /// A core in use cannot be removed (it is not installed here: nothing is removed either way).
    fn core_in_use(&self) -> bool {
        let manager = self.h.ui.cores.manager().unwrap();
        matches!(
            manager.remove(&CoreId::new("snes9x").unwrap()),
            Err(emu_assets::cores::CoreError::InUse(_))
        )
    }

    fn message(&self) -> Option<&str> {
        match &self.h.ui.dialog {
            Some(Dialog::Message(m)) => Some(m.shown(Lang::Fr)),
            _ => None,
        }
    }

    fn status(&self) -> Option<(&str, Level)> {
        self.h.ui.status.as_ref().map(|(m, l)| (m.as_str(), *l))
    }

    fn assert_cancelled(&self) {
        assert_eq!(self.message(), None, "a cancellation is not an error");
        assert!(self.h.ui.dialog.is_none());
        assert_eq!(
            self.status(),
            Some((text::PREPARE_CANCELLED.get(Lang::Fr), Level::Info))
        );
        assert!(!self.core_in_use(), "core released");
        assert_eq!(self.h.ui.page, Page::Home);
    }

    /// Texts on screen.
    fn drawn(&mut self) -> String {
        self.h.drawn()
    }
}

#[test]
fn a_7z_is_extracted_with_its_progress_then_launched() {
    let mut r = rig();
    r.extracting();
    {
        let started = r.started.lock().unwrap();
        let (core, spec, extensions) = &started[0];
        assert_eq!(core, "snes9x");
        assert!(matches!(spec, ContentSpec::File(p) if p.ends_with("Zelda.7z")));
        assert_eq!(extensions, &["smc", "sfc"], "from the .info");
    }
    let waiting = r.drawn();
    assert!(
        waiting.contains(text::PREPARE_READING.get(Lang::Fr)),
        "{waiting}"
    );
    assert!(!waiting.contains("Mio"), "no figure yet: {waiting}");

    r.orders
        .send(Order::Report(1 << 20, 4 << 20, "Zel\u{202E}da\n.sfc"))
        .unwrap();
    let mut seen = String::new();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !seen.contains("1.0 Mio / 4.0 Mio") {
        assert!(Instant::now() < deadline, "no progress drawn: {seen}");
        std::thread::sleep(Duration::from_millis(5));
        seen = r.drawn();
    }
    assert!(seen.contains("Zel da .sfc"), "cleaned name: {seen}");

    r.orders.send(Order::Finish).unwrap();
    let events = r.until("the launch", |r| !r.h.ui.preparing());
    let events: Vec<_> = events.into_iter().chain(r.h.frame(Vec::new())).collect();
    assert!(
        matches!(events.as_slice(), [LibraryEvent::LaunchPrepared(q, _)] if q.title == "Zelda"),
        "{events:?}"
    );
    assert!(r.core_in_use(), "still in use");
}

/// The settings a switch wrote are still unread when the extraction ends.
#[test]
fn a_prepared_game_that_is_refused_releases_its_core() {
    let mut r = rig();
    r.extracting();
    let core = CoreId::new("snes9x").unwrap();
    r.h.ui.cores.set_in_use(Some(core));
    let config = r.h.ui.dirs.config_file.clone();
    let _ = std::fs::remove_file(&config);
    std::fs::create_dir(&config).unwrap();
    r.h.ui.tidy.unread_since = Some(Box::new(r.h.ui.config.clone()));
    r.orders.send(Order::Finish).unwrap();
    let events = r.until("the refusal", |r| r.h.ui.dialog.is_some());
    assert!(events.is_empty(), "{events:?}");
    let message = r.message().expect("said");
    assert!(message.contains("n'ont pas pu être relus"), "{message}");
    assert!(r.h.ui.cores.in_use().is_none() && !r.core_in_use());
}

#[test]
fn an_extraction_is_cancelled_with_the_keyboard_the_pad_or_the_mouse() {
    let mut r = rig();
    let keys = [
        Key::Escape,
        // « Annuler » has the focus.
        Key::Enter,
        egui_key(NavKey::Back),
        egui_key(NavKey::Activate),
    ];
    for (i, key) in keys.into_iter().enumerate() {
        r.extracting();
        let mut events = r.h.key(key);
        events.extend(r.until("the end", |r| !r.h.ui.preparing()));
        assert!(events.is_empty(), "{key:?}: {events:?}");
        assert_eq!(r.ended.load(Ordering::SeqCst), i + 1);
        r.assert_cancelled();
    }
    r.extracting();
    let cancel = button_center(&mut r, text::LAUNCH_CANCEL.get(Lang::Fr));
    click_at(&mut r.h, cancel);
    let events = r.until("the end", |r| !r.h.ui.preparing());
    assert!(events.is_empty(), "{events:?}");
    r.assert_cancelled();
}

/// Centre of the button showing `label`.
fn button_center(r: &mut Rig, label: &str) -> egui::Pos2 {
    fn find(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                Some(t.visual_bounding_rect().center())
            }
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, label)),
            _ => None,
        }
    }
    let raw = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 720.0),
        )),
        focused: true,
        ..RawInput::default()
    };
    let ui = &mut r.h.ui;
    let mut run = r.h.ctx.run_ui(raw, |root| {
        ui.show(root);
    });
    run.textures_delta.clear();
    run.shapes
        .iter()
        .find_map(|c| find(&c.shape, label))
        .expect("button drawn")
}

#[test]
fn a_cancellation_that_comes_too_late_still_launches_nothing() {
    let mut r = rig();
    r.extracting();
    // The task is over, the screen does not know yet.
    r.orders.send(Order::Finish).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while r.ended.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    r.h.ui.cancel_preparation();
    let events = r.until("the end", |r| !r.h.ui.preparing());
    assert!(events.is_empty(), "{events:?}");
    r.assert_cancelled();
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks that the real system temporary folder is hidden"
)]
fn a_refused_archive_is_explained_without_a_path() {
    let mut r = rig();
    r.extracting();
    r.orders
        .send(Order::Fail(|| {
            ArchiveError::Io(std::io::Error::other(format!(
                "denied in {}",
                std::env::temp_dir().join("secret").display()
            )))
        }))
        .unwrap();
    let events = r.until("the end", |r| !r.h.ui.preparing());
    assert!(events.is_empty(), "{events:?}");
    let message = r.message().expect("an error").to_owned();
    assert!(message.contains("« Zelda » : Zelda.7z : "), "{message}");
    assert!(
        !message.contains(text::LAUNCH_FIX.get(Lang::Fr)),
        "{message}"
    );
    let temp = std::env::temp_dir().display().to_string();
    assert!(!message.contains(&temp), "{message}");
    assert!(!r.core_in_use(), "core released");
    let shown = r.drawn();
    assert!(
        shown.contains(crate::ui::text::COPY.get(Lang::Fr)),
        "{shown}"
    );

    // « OK », then another launch works.
    r.h.key(Key::Escape);
    r.extracting();
    r.orders
        .send(Order::Fail(|| ArchiveError::DiskFull))
        .unwrap();
    r.until("the end", |r| !r.h.ui.preparing());
    let message = r.message().expect("an error");
    assert!(message.contains("disk full during extraction"), "{message}");
}

/// The witness of a launch is written by `App::build`, after the extraction: a process killed before leaves none.
#[test]
fn a_stop_during_an_extraction_is_not_a_crash_of_the_game() {
    let mut r = rig();
    r.extracting();
    let cache = r.h.ui.dirs.cache_dir();
    let witnesses = || {
        std::fs::read_dir(&cache)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("launch-"))
            .count()
    };
    assert_eq!(witnesses(), 0);
    r.orders.send(Order::Finish).unwrap();
    r.until("the launch", |r| !r.h.ui.preparing());
    assert_eq!(witnesses(), 0, "nor before the game itself is loaded");
}

#[test]
fn closing_the_window_waits_for_the_extraction_to_clean_up() {
    let mut r = rig();
    r.extracting();
    assert_eq!(r.ended.load(Ordering::SeqCst), 0);
    r.h.ui.finish_preparation_before_exit();
    assert_eq!(r.ended.load(Ordering::SeqCst), 1);
    assert!(!r.h.ui.preparing());
}

#[test]
fn a_second_launch_does_not_disturb_the_one_being_prepared() {
    let mut r = rig();
    r.extracting();
    let other = r.archive("Other.7z", "Other.sfc");
    let again = r.request("snes9x", &other);
    assert!(r.launch(again).is_empty());
    assert_eq!(
        r.status(),
        Some((text::PREPARE_BUSY.get(Lang::Fr), Level::Warn))
    );
    r.h.ui.launch_game(game(98, "snes", "Plain.sfc", None));
    assert!(r.h.ui.dialog.is_none());
    assert!(r.core_in_use());
    r.orders.send(Order::Finish).unwrap();
    r.until("the launch", |r| !r.h.ui.preparing());
    assert_eq!(r.started(), 1);
}

#[test]
fn a_zip_a_plain_file_and_an_archive_the_core_reads_go_straight_through() {
    let mut r = rig();
    let dir = r.h.ui.dirs.root.clone();
    let archive = r.archive("Game.7z", "Game.adf");
    for (core, file) in [
        ("snes9x", dir.join("Zelda.zip")),
        ("snes9x", dir.join("Zelda.sfc")),
        ("puae", archive.clone()),
    ] {
        // The archive is listed first, whatever the core.
        let request = r.request(core, &file);
        let mut events = r.launch(request);
        events.extend(r.until("the launch", |r| !r.h.ui.preparing()));
        events.extend(r.h.frame(Vec::new()));
        assert!(
            matches!(events.as_slice(), [LibraryEvent::Launch(q)] if q.core.as_str() == core),
            "{events:?}"
        );
        assert_eq!(r.started(), 0, "{core}");
    }
}

/// Without an `.info`, the extensions of the system of the game: the extraction still has its window.
#[test]
fn a_core_without_info_uses_the_extensions_of_the_system() {
    let mut r = rig();
    let path = r.archive("Zelda.7z", "Zelda.sfc");
    let request = r.request("mystery", &path);
    assert!(r.launch(request).is_empty());
    r.until("the extraction starts", |r| r.started() == 1);
    {
        let started = r.started.lock().unwrap();
        assert!(started[0].2.iter().any(|e| e == "sfc"), "{started:?}");
        assert!(!started[0].2.iter().any(|e| e == "7z" || e == "zip"));
    }
    r.orders.send(Order::Finish).unwrap();
    r.until("the launch", |r| !r.h.ui.preparing());
}

/// « Lancer quand même » of a BIOS dialog, and a game started again by the host.
#[test]
fn the_other_ways_to_launch_go_through_the_extraction() {
    let mut r = rig();
    let path = r.archive("Zelda.7z", "Zelda.sfc");
    let request = r.request("snes9x", &path);
    r.h.ui.open_dialog(Dialog::Firmware {
        request: request.clone(),
        missing: vec!["bios.bin".to_owned()],
    });
    r.h.frame(Vec::new());
    r.h.frame(Vec::new());
    let anyway = button_center(&mut r, text::LAUNCH_ANYWAY.get(Lang::Fr));
    click_at(&mut r.h, anyway);
    r.until("the extraction starts", |r| r.started() == 1);
    r.orders.send(Order::Finish).unwrap();
    r.until("the launch", |r| !r.h.ui.preparing());

    assert!(r.h.ui.must_prepare_again(&request));
    let zip = r.request("snes9x", Path::new("Zelda.zip"));
    assert!(!r.h.ui.must_prepare_again(&zip));
    r.h.ui.restart(request);
    assert!(r.h.frame(Vec::new()).is_empty());
    r.until("the extraction starts again", |r| r.started() == 2);
    // Cancelled: the core of the game that was running is released.
    r.h.key(Key::Escape);
    r.until("the end", |r| !r.h.ui.preparing());
    r.assert_cancelled();
}

/// A game of the grid: its archive is listed off the interface thread before anything is decided.
#[test]
fn the_archive_is_listed_before_the_core_is_chosen() {
    let mut r = rig();
    let path = r.archive("Zelda.7z", "Zelda.sfc");
    let entry = game(99, "snes", path.to_str().unwrap(), Some("Zelda.sfc"));
    r.h.ui.launch_game(entry.clone());
    assert!(r.h.ui.preparing());
    assert!(r.h.ui.dialog.is_none(), "nothing decided yet");
    r.until("the decision", |r| !r.h.ui.preparing());
    assert!(
        matches!(r.h.ui.dialog, Some(Dialog::Install { .. })),
        "no refusal of a cartridge: its core is to be installed"
    );
    // Listed once.
    r.h.ui.dialog = None;
    r.h.ui.launch_game(entry);
    assert!(!r.h.ui.preparing());
    assert!(matches!(r.h.ui.dialog, Some(Dialog::Install { .. })));
}

fn write_core_info(r: &mut Rig, core: &str, extensions: &str) {
    let info = r.h.ui.dirs.cores.join("info");
    std::fs::write(
        info.join(format!("{core}_libretro.info")),
        format!("display_name = \"{core}\"\nsupported_extensions = \"{extensions}\"\n"),
    )
    .unwrap();
}

#[test]
fn a_dos_game_is_converted_behind_the_same_window() {
    let mut r = rig();
    write_core_info(&mut r, "dosbox_pure", "zip|dosz|exe|bat");
    let path = r.archive("Keen.7z", "KEEN.EXE");
    let mut request = r.request("dosbox_pure", &path);
    request.title = "Keen".to_owned();
    assert!(r.launch(request).is_empty(), "held back");
    r.until("the conversion starts", |r| r.started() == 1);
    assert_eq!(
        r.started.lock().unwrap()[0].1,
        ContentSpec::ZipCopy {
            archive: path.clone()
        }
    );
    r.h.frame(Vec::new());
    let seen = r.drawn();
    assert!(
        seen.contains(&text::prepare_dos_body(Lang::Fr, "Keen")),
        "{seen}"
    );
    r.h.key(Key::Escape);
    let events = r.until("the end", |r| !r.h.ui.preparing());
    assert!(events.is_empty(), "{events:?}");
    r.assert_cancelled();
}

#[test]
fn disks_in_a_7z_are_prepared_not_refused() {
    let mut r = rig();
    write_core_info(&mut r, "hatari", "st|msa|zip");
    let path = r.archive("Nova.7z", "Nova.st");
    let request = r.request("hatari", &path);
    assert!(r.launch(request).is_empty());
    r.until("the extraction starts", |r| r.started() == 1);
    assert!(matches!(
        r.started.lock().unwrap()[0].1,
        ContentSpec::Media { .. }
    ));
    r.orders.send(Order::Finish).unwrap();
    r.until("the launch", |r| !r.h.ui.preparing());
    assert_eq!(r.message(), None);
}

/// A game of the grid, its core not installed yet: the install is offered, not a refusal.
#[test]
fn a_game_of_disks_or_dos_in_a_7z_is_not_refused_from_the_grid() {
    let mut r = rig();
    write_core_info(&mut r, "hatari", "st|msa|zip");
    write_core_info(&mut r, "dosbox_pure", "zip|dosz|exe|bat");
    r.h.ui = LibraryUi::open(r.h.ui.dirs.clone(), r.h.ui.config.clone(), true);
    r.h.frame(Vec::new());
    let playlist = r.h.ui.dirs.root.join("Nova.m3u");
    std::fs::write(&playlist, "Nova.7z\n").unwrap();
    for (system, path, entry) in [
        ("atarist", "Nova.7Z", "Nova.st"),
        ("atarist", playlist.to_str().unwrap(), "Nova.st"),
        ("dos", "Keen.7z", "KEEN.EXE"),
    ] {
        r.h.ui.dialog = None;
        r.h.ui.launch_game(game(99, system, path, Some(entry)));
        assert!(
            matches!(r.h.ui.dialog, Some(Dialog::Install { .. })),
            "{system} {path}"
        );
    }
}

/// The launch that follows the installation of its core.
#[test]
fn a_game_launched_after_an_install_is_extracted() {
    let mut r = rig();
    let core =
        r.h.ui
            .dirs
            .cores
            .join(format!("snes9x_libretro{}", std::env::consts::DLL_SUFFIX));
    std::fs::write(core, b"not loaded").unwrap();
    let path = r.archive("Zelda.7z", "Zelda.sfc");
    let entry = game(99, "snes", path.to_str().unwrap(), Some("Zelda.sfc"));
    r.h.ui.games.push(entry);
    let id = CoreId::new("snes9x").unwrap();
    r.h.ui.awaiting_core = Some((id.clone(), GameId(99)));
    r.h.ui.cores.push_completed(id, true);
    r.until("the extraction starts", |r| r.started() == 1);
    assert!(r.core_in_use());
    r.h.ui.finish_preparation_before_exit();
}

/// Only this test records in the Journal: a cancellation is no error there either.
#[test]
fn the_journal_keeps_the_errors_not_the_cancellations() {
    use crate::log::{LogBuffer, LogLevel, capture_layer};
    use tracing_subscriber::layer::SubscriberExt as _;
    let errors = || {
        LogBuffer::global()
            .snapshot(0)
            .into_iter()
            .filter(|l| l.level != LogLevel::Info && l.message.contains("Zelda"))
            .map(|l| (l.level, l.message))
            .collect::<Vec<_>>()
    };
    tracing::subscriber::with_default(tracing_subscriber::registry().with(capture_layer()), || {
        let mut r = rig();
        r.extracting();
        r.h.key(Key::Escape);
        r.until("the end", |r| !r.h.ui.preparing());
        assert_eq!(errors(), []);

        r.extracting();
        r.orders
            .send(Order::Fail(|| ArchiveError::Corrupt))
            .unwrap();
        r.until("the end", |r| !r.h.ui.preparing());
        let errors = errors();
        let [(LogLevel::Error, line)] = errors.as_slice() else {
            panic!("one error expected: {errors:?}");
        };
        assert!(line.contains("Zelda.7z: damaged archive"), "{line}");
    });
}

/// One `.7z` decoded at a time, scan included: with the gate taken, neither the scan nor the real extraction goes on,
/// and the window says what it waits for.
#[test]
fn the_scan_and_the_extraction_share_one_gate() {
    let mut r = rig();
    r.h.ui.preparer = Preparer::default();
    let path = r.archive("Zelda.7z", "Zelda.sfc");
    // The header of a NES dump has to be removed: the scan decodes this one.
    let mut rom = b"NES\x1a\x01\x01".to_vec();
    rom.resize(16 + 24 * 1024, 7);
    crate::test_archive::write_7z(&path.with_file_name("Other.7z"), &[("Other.nes", &rom)]);

    let gate = crate::library::decode_gate();
    let held = gate
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let ctx = r.h.ctx.clone();
    r.h.ui.start_scan(&ctx);
    let request = r.request("snes9x", &path);
    assert!(r.launch(request).is_empty());
    let end = Instant::now() + Duration::from_millis(700);
    let mut seen = String::new();
    while Instant::now() < end {
        seen = r.drawn();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(r.h.ui.scan.is_some(), "the scan decoded without the gate");
    assert!(r.h.ui.preparing(), "extracted without the gate");
    assert!(
        seen.contains(text::PREPARE_WAITS_SCAN.get(Lang::Fr)),
        "{seen}"
    );

    drop(held);
    let events = r.until("both end", |r| !r.h.ui.preparing() && r.h.ui.scan.is_none());
    assert!(r.message().is_none(), "{:?}", r.message());
    assert!(
        events
            .iter()
            .any(|e| matches!(e, LibraryEvent::LaunchPrepared(..))),
        "{events:?}"
    );
}

/// Enter launched the game and is still down: its repetition is not a press on « Annuler ».
#[test]
fn a_key_held_since_the_launch_does_not_cancel() {
    for key in [Key::Enter, Key::Space] {
        let mut r = rig();
        let event = |pressed, repeat| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers: Modifiers::NONE,
        };
        let path = r.archive("Zelda.7z", "Zelda.sfc");
        let request = r.request("snes9x", &path);
        // The press itself acts on the grid; only what it repeats matters here.
        r.h.frame(vec![event(true, false)]);
        r.h.ui.dialog = None;
        r.launch(request);
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut after = 0;
        // Listing, then a good while of the extraction.
        while after < 10 {
            assert!(Instant::now() < deadline, "the extraction never started");
            r.h.frame(vec![event(true, true)]);
            assert!(r.h.ui.preparing(), "{key:?}: canceled");
            after += r.started();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(r.ended.load(Ordering::SeqCst), 0, "{key:?}: canceled");
        r.h.frame(vec![event(false, false)]);
        r.h.key(key);
        r.until("the end", |r| !r.h.ui.preparing());
        r.assert_cancelled();
    }
}

impl Rig {
    /// An extraction that ends with « the working copy cannot be locked », its question drawn.
    fn asked(&mut self) {
        self.extracting();
        self.orders.send(Order::Unprotected).unwrap();
        self.until("the question", |r| r.h.ui.asking_unprotected());
        self.h.frame(Vec::new());
        self.h.frame(Vec::new());
    }
}

#[test]
fn a_copy_that_cannot_be_protected_is_asked_about() {
    let mut r = rig();
    r.asked();
    let seen = r.drawn();
    for wanted in [
        text::UNPROTECTED_TITLE.get(Lang::Fr),
        &text::unprotected_body(Lang::Fr, "Zelda"),
        text::UNPROTECTED_NO_STATES.get(Lang::Fr),
        text::UNPROTECTED_ANYWAY.get(Lang::Fr),
        text::LAUNCH_CANCEL.get(Lang::Fr),
    ] {
        assert!(seen.contains(wanted), "{wanted}: {seen}");
    }
    assert!(
        !seen.contains(text::UNPROTECTED_SAVED_KEPT.get(Lang::Fr)),
        "{seen}"
    );
    assert_eq!(r.message(), None);
    assert!(r.core_in_use(), "kept for the answer");
    assert!(r.h.ui.preparing(), "no other launch meanwhile");
}

/// « Annuler » has the focus: Enter alone cancels.
#[test]
fn the_question_is_cancelled_with_the_keyboard_the_pad_or_the_mouse() {
    let mut r = rig();
    let keys = [
        Key::Escape,
        Key::Enter,
        Key::Space,
        egui_key(NavKey::Back),
        egui_key(NavKey::Activate),
    ];
    for key in keys {
        r.asked();
        let before = r.started();
        let events = r.h.key(key);
        assert!(events.is_empty(), "{key:?}: {events:?}");
        assert!(!r.h.ui.preparing(), "{key:?}");
        assert_eq!(r.started(), before, "{key:?}");
        r.assert_cancelled();
    }
    r.asked();
    let cancel = button_center(&mut r, text::LAUNCH_CANCEL.get(Lang::Fr));
    click_at(&mut r.h, cancel);
    assert!(!r.h.ui.preparing());
    r.assert_cancelled();
}

#[test]
fn playing_anyway_prepares_again_with_a_temporary_copy() {
    let mut r = rig();
    // Mouse, then the arrows (those of the keyboard and of the pad), then Tab backwards.
    for way in 0..3 {
        r.asked();
        let before = r.started();
        match way {
            0 => {
                let anyway = button_center(&mut r, text::UNPROTECTED_ANYWAY.get(Lang::Fr));
                click_at(&mut r.h, anyway);
            }
            1 => {
                r.h.key(egui_key(NavKey::Left));
                r.h.key(egui_key(NavKey::Activate));
            }
            _ => {
                for pressed in [true, false] {
                    r.h.frame(vec![Event::Key {
                        key: Key::Tab,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::SHIFT,
                    }]);
                }
                r.h.key(Key::Enter);
            }
        }
        r.until("prepared again", |r| r.started() > before);
        {
            let started = r.started.lock().unwrap();
            assert_eq!(started[before], started[before - 1], "the same preparation");
            let told = r.unprotected.lock().unwrap();
            assert_eq!(
                told[before - 1..],
                [UnprotectedCopy::Refuse, UnprotectedCopy::UseTemporary]
            );
        }
        r.orders.send(Order::Finish).unwrap();
        let mut events = r.until("the launch", |r| !r.h.ui.preparing());
        events.extend(r.h.frame(Vec::new()));
        assert!(
            matches!(events.as_slice(), [LibraryEvent::LaunchPrepared(..)]),
            "way {way}: {events:?}"
        );
        assert!(r.core_in_use());
    }
}

/// The user already said yes: asking again would loop.
#[test]
fn a_refusal_after_the_answer_is_an_error() {
    let mut r = rig();
    r.asked();
    let anyway = button_center(&mut r, text::UNPROTECTED_ANYWAY.get(Lang::Fr));
    click_at(&mut r.h, anyway);
    r.until("prepared again", |r| r.started() == 2);
    r.orders.send(Order::Unprotected).unwrap();
    r.until("the end", |r| !r.h.ui.preparing());
    assert!(r.message().is_some_and(|m| m.contains("Zelda")));
    assert!(!r.core_in_use(), "core released");
}

/// Enter launched the game and is still down when the question appears: it answers nothing.
#[test]
fn a_key_held_since_the_launch_does_not_answer_the_question() {
    for key in [Key::Enter, Key::Space] {
        let mut r = rig();
        let event = |pressed, repeat| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers: Modifiers::NONE,
        };
        let path = r.archive("Zelda.7z", "Zelda.sfc");
        let request = r.request("snes9x", &path);
        // The press itself acts on the grid; only what it repeats matters here.
        r.h.frame(vec![event(true, false)]);
        r.h.ui.dialog = None;
        r.launch(request);
        r.orders.send(Order::Unprotected).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut after = 0;
        while after < 10 {
            assert!(Instant::now() < deadline, "the question never came");
            r.h.frame(vec![event(true, true)]);
            assert!(r.h.ui.preparing(), "{key:?}: answered");
            after += usize::from(r.h.ui.asking_unprotected());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(r.started(), 1, "{key:?}: answered");
        r.h.frame(vec![event(false, false)]);
        r.h.key(key);
        assert!(!r.h.ui.preparing(), "released, then pressed: « Annuler »");
        r.assert_cancelled();
    }
}

#[test]
fn the_question_says_that_saved_disks_are_kept() {
    let mut r = rig();
    r.extracting();
    r.orders.send(Order::UnprotectedSaved).unwrap();
    r.until("the question", |r| r.h.ui.asking_unprotected());
    r.h.frame(Vec::new());
    let seen = r.drawn();
    assert!(
        seen.contains(&text::unprotected_body(Lang::Fr, "Zelda")),
        "{seen}"
    );
    assert!(
        seen.contains(text::UNPROTECTED_SAVED_KEPT.get(Lang::Fr)),
        "{seen}"
    );

    let anyway = button_center(&mut r, text::UNPROTECTED_ANYWAY.get(Lang::Fr));
    click_at(&mut r.h, anyway);
    r.until("prepared again", |r| r.started() == 2);
    assert_eq!(
        r.unprotected.lock().unwrap()[1],
        UnprotectedCopy::UseTemporary
    );
    r.orders.send(Order::Finish).unwrap();
    r.until("the launch", |r| !r.h.ui.preparing());
}

impl Harness {
    /// Texts on screen (a new window is only measured by its first frame).
    pub(super) fn drawn(&mut self) -> String {
        self.frame(Vec::new());
        fn collect(shape: &egui::Shape, out: &mut String) {
            match shape {
                egui::Shape::Text(t) => {
                    out.push_str(t.galley.text());
                    out.push('\n');
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let raw = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            focused: true,
            ..RawInput::default()
        };
        let ui = &mut self.ui;
        let mut run = self.ctx.run_ui(raw, |root| {
            ui.show(root);
        });
        run.textures_delta.clear();
        let mut out = String::new();
        for clipped in &run.shapes {
            collect(&clipped.shape, &mut out);
        }
        out
    }
}
