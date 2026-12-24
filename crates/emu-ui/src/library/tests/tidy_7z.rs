//! « Ranger les ROMs… » and the `.7z` (ADR 0027): the room of the copies in the settings, a tidying and an extraction
//! that exclude each other, the CD in an archive. Driven with the keys a pad also sends, but for Tab.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use emu_runtime::{ArchiveError, ContentSpec, RuntimeError};

use super::*;
use crate::gamepad::NavKey;
use crate::launch_prepare::Preparer;
use crate::library::host::egui_key;
use crate::library::tidy::{Stage, exec, text as tidy_text};
use crate::library::worker::Task;

/// Tall enough for the whole settings page: what is scrolled out of view is not drawn.
const SCREEN: egui::Vec2 = egui::vec2(1280.0, 4000.0);

struct Rig {
    h: Harness,
    /// Lets the extraction under way end: cancelled, or on an error.
    end: mpsc::Sender<RuntimeError>,
    /// Room and folder of the states given to each extraction started.
    started: Arc<Mutex<Vec<(u64, PathBuf)>>>,
}

fn refused(source: ArchiveError) -> RuntimeError {
    RuntimeError::Extraction {
        archive: "Zelda.7z".to_owned(),
        source,
    }
}

/// An empty library; `roms/Zelda.7z` waits to be tidied, `roms/snes/Metroid.7z` is a game of the grid.
fn rig() -> Rig {
    let mut h = harness(false);
    let info = h.ui.dirs.cores.join("info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(
        info.join("snes9x_libretro.info"),
        "display_name = \"snes9x\"\nsupported_extensions = \"smc|sfc\"\n",
    )
    .unwrap();
    std::fs::write(
        h.ui.dirs
            .cores
            .join(format!("snes9x_libretro{}", std::env::consts::DLL_SUFFIX)),
        b"not loaded",
    )
    .unwrap();
    let snes = h.ui.dirs.root.join("roms").join("snes");
    std::fs::create_dir_all(&snes).unwrap();
    crate::test_archive::write_7z(&snes.join("Metroid.7z"), &[("Metroid.sfc", b"one")]);
    crate::test_archive::write_7z(
        &h.ui.dirs.root.join("roms").join("Zelda.7z"),
        &[("Zelda.sfc", b"two")],
    );
    h.ui = LibraryUi::open(h.ui.dirs.clone(), h.ui.config.clone(), false);
    let (end, rx) = mpsc::channel();
    let rx = Mutex::new(rx);
    let started = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&started);
    h.ui.preparer = Preparer {
        needs: |spec, _| matches!(spec, ContentSpec::File(p) if crate::content::has_7z_ext(p)),
        run: Arc::new(move |input, _, cancel| {
            let given = (input.options.archive_cache_bytes, input.options.state_dir);
            seen.lock().unwrap().push(given);
            let rx = rx.lock().unwrap();
            loop {
                if let Ok(error) = rx.recv_timeout(Duration::from_millis(5)) {
                    return Err(error);
                }
                if cancel.load(Ordering::Relaxed) {
                    return Err(refused(ArchiveError::Cancelled));
                }
            }
        }),
    };
    let mut r = Rig { h, end, started };
    r.frame(Vec::new());
    r
}

impl Rig {
    fn frame(&mut self, events: Vec<Event>) -> Vec<(String, egui::Rect)> {
        fn collect(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(t) => {
                    out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let raw = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            focused: true,
            time: Some(self.h.ctx.cumulative_pass_nr() as f64 * 0.016),
            events,
            ..RawInput::default()
        };
        let ui = &mut self.h.ui;
        let mut run = self.h.ctx.run_ui(raw, |root| {
            ui.show(root);
        });
        run.textures_delta.clear();
        let mut out = Vec::new();
        run.shapes.iter().for_each(|c| collect(&c.shape, &mut out));
        out
    }

    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    fn drawn(&mut self) -> String {
        self.frame(Vec::new());
        let texts = self.frame(Vec::new());
        texts.into_iter().map(|(t, _)| t + "\n").collect()
    }

    /// Goes to the button `label` with Tab.
    fn focus(&mut self, label: &str) {
        for _ in 0..400 {
            let texts = self.frame(Vec::new());
            // The first frame of a window only measures it.
            let Some((_, place)) = texts.iter().find(|(t, _)| t == label) else {
                continue;
            };
            let focused = self.h.ctx.memory(|m| m.focused());
            if focused
                .and_then(|id| self.h.ctx.read_response(id))
                .is_some_and(|r| r.rect.contains(place.center()) && r.rect.height() < 60.0)
            {
                return;
            }
            self.key(Key::Tab);
        }
        panic!("never focused: {label}\n{}", self.drawn());
    }

    fn press(&mut self, label: &str) {
        self.focus(label);
        self.key(egui_key(NavKey::Activate));
    }

    fn until(&mut self, what: &str, done: impl Fn(&Rig) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done(self) {
            assert!(Instant::now() < deadline, "never happened: {what}");
            self.frame(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn started(&self) -> usize {
        self.started.lock().unwrap().len()
    }

    fn metroid(&self) -> Game {
        let path = self.h.ui.dirs.root.join("roms").join("snes");
        let path = path.join("Metroid.7z");
        game(99, "snes", path.to_str().unwrap(), Some("Metroid.sfc"))
    }

    fn end_extraction(&mut self) {
        self.end.send(refused(ArchiveError::Cancelled)).unwrap();
        self.until("the end", |r| !r.h.ui.preparing());
        self.h.ui.dialog = None;
    }

    fn status(&self) -> &str {
        self.h.ui.status.as_ref().map_or("", |(m, _)| m)
    }

    fn message(&self) -> &str {
        match &self.h.ui.dialog {
            Some(Dialog::Message(m)) => m,
            _ => "",
        }
    }

    fn rom(&self, parts: &[&str]) -> bool {
        let mut path = self.h.ui.dirs.root.join("roms");
        path.extend(parts);
        path.is_file()
    }

    /// Settings, « Ranger les ROMs… », then the preview.
    fn preview(&mut self) {
        self.h.ui.set_page(Page::Settings);
        self.press(tidy_text::OPEN_TIDY);
        self.until("the preview", |r| {
            matches!(r.h.ui.tidy.stage, Stage::Preview(_))
        });
    }
}

/// Listed beforehand, off the thread of the interface: the launch goes straight to its extraction.
fn list(archive: &Path) {
    std::thread::scope(|s| {
        s.spawn(|| crate::sevenz_names::extensions(archive));
    });
}

const IN_PROGRESS: &str = "tâche en cours";

#[test]
fn a_tidying_and_its_undo_are_refused_during_an_extraction() {
    let mut r = rig();
    list(&r.metroid().path);
    r.h.ui.set_page(Page::Settings);
    r.focus(tidy_text::OPEN_TIDY);
    launch_then_enter(&mut r);
    assert!(r.status().contains(IN_PROGRESS), "{}", r.status());
    assert!(matches!(r.h.ui.tidy.stage, Stage::Idle));
    r.end_extraction();

    r.preview();
    let apply = tidy_text::apply(1);
    r.focus(&apply);
    launch_then_enter(&mut r);
    assert!(r.status().contains(IN_PROGRESS), "{}", r.status());
    assert!(matches!(r.h.ui.tidy.stage, Stage::Preview(_)));
    assert!(r.rom(&["Zelda.7z"]), "nothing moved");
    r.end_extraction();

    r.press(&apply);
    r.until("the report", |r| {
        matches!(r.h.ui.tidy.stage, Stage::Report(_)) && r.h.ui.scan.is_none()
    });
    assert!(r.rom(&["snes", "Zelda.7z"]) && !r.rom(&["Zelda.7z"]));
    // The first scan without a DAT offers to download one.
    r.h.ui.dialog = None;
    r.press(tidy_text::UNDO);
    r.focus(tidy_text::UNDO_CONFIRM_YES);
    launch_then_enter(&mut r);
    assert!(r.status().contains(IN_PROGRESS), "{}", r.status());
    assert!(r.rom(&["snes", "Zelda.7z"]), "not undone");
    r.end_extraction();

    r.press(tidy_text::UNDO);
    r.press(tidy_text::UNDO_CONFIRM_YES);
    r.until("the undo", |r| {
        matches!(r.h.ui.tidy.stage, Stage::Report(_)) && r.h.ui.scan.is_none()
    });
    assert!(r.rom(&["Zelda.7z"]) && !r.rom(&["snes", "Zelda.7z"]));
}

/// The launch starts its extraction at the end of a frame; the Enter of the next one still reaches the page.
fn launch_then_enter(r: &mut Rig) {
    let before = r.started();
    let request = launch_of(&r.metroid().path);
    r.h.ui.status = None;
    r.h.ui.events.push(LibraryEvent::Launch(Box::new(request)));
    r.frame(Vec::new());
    assert!(r.h.ui.preparing());
    r.key(egui_key(NavKey::Activate));
    r.until("the extraction starts", |r| r.started() > before);
}

fn launch_of(file: &Path) -> LaunchRequest {
    LaunchRequest {
        game: None,
        title: "Metroid".to_owned(),
        core: CoreId::new("snes9x").unwrap(),
        core_path: PathBuf::from("snes9x_libretro.so"),
        content: GameContent::Files(vec![file.to_owned()]),
        computer: false,
        warnings: Vec::new(),
        system: None,
        region: None,
        spec: None,
    }
}

/// Asked by removing the core, which is refused for a core in use.
fn in_use(r: &Rig) -> bool {
    let manager = r.h.ui.cores.manager().unwrap();
    let id = CoreId::new("snes9x").unwrap();
    matches!(
        manager.remove(&id),
        Err(emu_assets::cores::CoreError::InUse(_))
    )
}

#[test]
fn a_launch_that_extracts_is_refused_during_a_tidying() {
    let mut r = rig();
    let (free, held) = mpsc::channel::<()>();
    let task: exec::RunTask = Task::spawn("tidy-test", Arc::new(|| {}), move |_, _| {
        let _ = held.recv();
        exec::Outcome::new(exec::RunKind::Tidy)
    });
    r.h.ui.tidy.stage = Stage::Running {
        task,
        progress: None,
        undo: false,
    };
    let metroid = r.metroid();
    r.h.ui.games = vec![metroid.clone()];
    r.h.ui.refilter(None);
    r.h.ui.focus = Some(Focus::Grid);
    r.frame(Vec::new());
    // Not listed yet, then listed: refused either way, without any window.
    for listed in [false, true] {
        if listed {
            list(&metroid.path);
        }
        r.key(egui_key(NavKey::Activate));
        assert!(!r.h.ui.preparing(), "listed: {listed}");
        assert!(r.message().contains(IN_PROGRESS), "{}", r.message());
        assert!(r.message().contains("« "), "names the game");
        assert!(!r.message().contains(r.h.ui.dirs.root.to_str().unwrap()));
        r.key(egui_key(NavKey::Back));
        assert!(r.h.ui.dialog.is_none(), "closed with the keyboard");
    }
    assert_eq!(r.started(), 0);

    // Handed over whole, or extracted by `App::build` (nothing says what the core accepts): refused too, by itself or
    // in a list; another file is not.
    let playlist = r.h.ui.dirs.root.join("Metroid.m3u");
    std::fs::write(&playlist, "Metroid.7z\n").unwrap();
    for (file, refused) in [
        (metroid.path.clone(), true),
        (playlist, true),
        (PathBuf::from("Metroid.sfc"), false),
    ] {
        r.h.ui.dialog = None;
        let mut request = launch_of(&file);
        request.core = CoreId::new("mystery").unwrap();
        request.core_path = PathBuf::from("mystery_libretro.so");
        r.h.ui.events.push(LibraryEvent::Launch(Box::new(request)));
        let launched = !r.h.frame(Vec::new()).is_empty();
        assert_eq!(launched, !refused, "{}", file.display());
        assert_eq!(r.message().contains(IN_PROGRESS), refused);
        assert!(!r.h.ui.preparing());
    }
    r.h.ui.dialog = None;
    let core = r.h.ui.dirs.cores.clone();
    let core = core.join(format!("snes9x_libretro{}", std::env::consts::DLL_SUFFIX));
    assert!(!in_use(&r), "core released");
    // Removed by the question itself.
    std::fs::write(core, b"not loaded").unwrap();

    drop(free);
    r.h.ui.tidy.stage = Stage::Idle;
    r.key(egui_key(NavKey::Activate));
    r.until("the extraction starts", |r| r.started() == 1);
    r.end_extraction();
}

#[test]
fn the_room_of_the_copies_is_set_from_the_settings() {
    let mut r = rig();
    r.h.ui.set_page(Page::Settings);
    let seen = r.drawn();
    assert!(
        seen.contains("Cache d'extraction (place maximale des copies tirées des archives .7z)"),
        "{seen}"
    );
    assert!(seen.contains("2000 Mo"), "{seen}");
    assert!(seen.contains("ne sont jamais supprimées"), "{seen}");
    assert!(seen.contains("les moins récemment utilisées"), "{seen}");
    assert!(seen.contains("Minimum : 1000 Mo"), "{seen}");
    let room = |r: &Rig| {
        Config::load(&r.h.ui.dirs.config_file)
            .unwrap()
            .library
            .archive_cache_mb
    };
    let (less, more) = ("-", "+");
    r.press(more);
    assert!(r.drawn().contains("2500 Mo"));
    // The focus stays: Enter again, at the minimum too.
    for _ in 0..5 {
        r.press(less);
    }
    assert!(r.drawn().contains("1000 Mo"), "never under the minimum");
    r.key(egui_key(NavKey::Back));
    assert_eq!(r.h.ui.page, Page::Home);
    assert_eq!(room(&r), 1000, "saved when leaving");

    r.h.ui.set_page(Page::Settings);
    r.press(more);
    let metroid = r.metroid();
    list(&metroid.path);
    launch_then_enter(&mut r);
    let given = (1_500_000_000, r.h.ui.dirs.states.clone());
    assert_eq!(*r.started.lock().unwrap(), [given], "used at once");
    r.end_extraction();
}

/// The message about the room, in the figures of the settings, with « Copier », without a folder, in the Journal.
#[test]
fn a_cache_too_small_can_be_copied_and_is_in_the_journal() {
    use crate::log::{LogBuffer, LogLevel, capture_layer};
    use tracing_subscriber::layer::SubscriberExt as _;
    tracing::subscriber::with_default(tracing_subscriber::registry().with(capture_layer()), || {
        let mut r = rig();
        list(&r.metroid().path);
        launch_then_enter(&mut r);
        r.end
            .send(RuntimeError::CacheTooSmall {
                archive: "Metroid.7z".to_owned(),
                needed: 2_500_000_001,
                limit: 2_000_000_000,
            })
            .unwrap();
        r.until("the end", |r| !r.h.ui.preparing());
        let message = r.message().to_owned();
        assert!(
            message.contains("Metroid.7z : ")
                && message.contains("2501 Mo")
                && message.contains("2000 Mo")
                && message.contains("augmentez le cache dans les Réglages"),
            "{message}"
        );
        assert!(!message.contains(r.h.ui.dirs.root.to_str().unwrap()));
        let logged = LogBuffer::global()
            .snapshot(0)
            .into_iter()
            .any(|l| l.level == LogLevel::Error && l.message.contains(&message));
        assert!(logged, "in the Journal");
        r.press(crate::ui::text::COPY);
        assert_eq!(r.message(), message, "still open");
    });
}

/// A CD in an archive is tidied, but the preview says that it does not start.
#[test]
fn the_preview_says_that_a_cd_in_an_archive_is_not_launched() {
    let mut r = rig();
    let roms = r.h.ui.dirs.root.join("roms");
    crate::test_archive::write_7z(
        &roms.join("Sonic CD.7z"),
        &[
            (
                "Sonic CD.cue",
                b"FILE \"Sonic CD.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n",
            ),
            ("Sonic CD.bin", b"not a track"),
        ],
    );
    r.preview();
    assert!(
        !r.drawn().contains(tidy_text::ARCHIVED_DISC),
        "not chosen yet"
    );
    r.press(&tidy_text::system_name("megacd"));
    r.until(
        "the choice",
        |r| matches!(&r.h.ui.tidy.stage, Stage::Preview(p) if p.updating() == 0),
    );
    let seen = r.drawn();
    let said = seen.matches(tidy_text::ARCHIVED_DISC).count();
    assert_eq!(said, 1, "the CD, not the cartridge: {seen}");
}
