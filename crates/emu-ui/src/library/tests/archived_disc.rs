//! A CD of a console in a `.zip` or a `.7z` (design v8.1 §9.3.7), from the grid to its launch: read, asked for, extracted,
//! then played again without a question. The archives and their extraction are real, the CDs are not.

use std::io::{Cursor, Write as _};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use emu_runtime::{ContentSpec, PrepareOptions, PrepareProgress};

use super::*;
use crate::archived_disc::{DiscFailure, DiscPreparer};
use crate::gamepad::NavKey;
use crate::library::host::egui_key;
use crate::library::tidy;
use crate::library::worker::Task;
use crate::sevenz::{Method, write as pack_7z};

const FORMATS: [&str; 2] = ["zip", "7z"];
const CORE: &str = "genesis_plus_gx";
const CORE_32X: &str = "picodrive";
const QUESTION: &str = "est un CD dans une archive";

fn pack(format: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    if format == "7z" {
        return pack_7z(Method::Lzma2, true, files, &[]);
    }
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// Not a track of any game.
fn track(size: usize) -> Vec<u8> {
    (0..=250u8).cycle().take(size).collect()
}

/// The data track of a fake Mega CD disc. `region`: byte of its header (`JAPAN`, `EUROPE`).
fn mega_cd(region: u8, needs_32x: bool) -> Vec<u8> {
    let mut data = vec![0; 60 * 2048];
    data[..16].copy_from_slice(b"SEGADISCSYSTEM  ");
    data[0x100..0x110].copy_from_slice(b"SEGA GENESIS    ");
    data[0x20B] = region;
    if needs_32x {
        let boot = b"32X Initial Program";
        data[45 * 2048..][..boot.len()].copy_from_slice(boot);
    }
    data
}

const JAPAN: u8 = 0xA1;
const EUROPE: u8 = 0x64;

/// An `.iso` of a fake PlayStation disc.
fn playstation() -> Vec<u8> {
    let mut data = vec![0; 20 * 2048];
    let descriptor = &mut data[16 * 2048..];
    descriptor[..7].copy_from_slice(b"\x01CD001\x01");
    descriptor[8..40].copy_from_slice(b"PLAYSTATION                     ");
    data
}

/// `<inner>.cue` and its track.
fn pack_cd(format: &str, inner: &str, track: &[u8]) -> Vec<u8> {
    let (cue, bin) = (format!("{inner}.cue"), format!("{inner}.bin"));
    let sheet = format!("FILE \"{bin}\" BINARY\r\n  TRACK 01 MODE1/2352\r\n");
    pack(
        format,
        &[
            (&bin, track),
            (&cue, sheet.as_bytes()),
            ("readme.txt", b"hello"),
        ],
    )
}

struct Rig {
    h: Harness,
    launched: Vec<LaunchRequest>,
    /// Texts of the last frame.
    drawn: String,
    /// The same, one by one, with their centres.
    places: Vec<(String, egui::Pos2)>,
    height: f32,
}

/// The library with a core and a BIOS that are only files: nothing is loaded here.
fn rig() -> Rig {
    let mut h = harness(false);
    let dirs = h.ui.dirs.clone();
    let info = dirs.cores.join("info");
    std::fs::create_dir_all(&info).unwrap();
    for (core, name) in [(CORE, "GPGX"), (CORE_32X, "PicoDrive")] {
        std::fs::write(
            info.join(format!("{core}_libretro.info")),
            format!(
                "display_name = \"{name}\"\nsupported_extensions = \"md|bin|cue|iso|chd|m3u\"\n"
            ),
        )
        .unwrap();
    }
    std::fs::write(core_file(&dirs, CORE), b"not loaded").unwrap();
    std::fs::write(dirs.system.join("bios_CD_J.bin"), b"not a BIOS").unwrap();
    h.ui = LibraryUi::open(dirs, h.ui.config.clone(), false);
    let mut rig = Rig {
        h,
        launched: Vec::new(),
        drawn: String::new(),
        places: Vec::new(),
        height: 720.0,
    };
    rig.frame(Vec::new());
    rig
}

fn core_file(dirs: &DataDirs, core: &str) -> PathBuf {
    let name = format!("{core}_libretro{}", std::env::consts::DLL_SUFFIX);
    dirs.cores.join(name)
}

impl Rig {
    fn frame(&mut self, events: Vec<Event>) {
        fn collect(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Text(t) => {
                    let place = t.visual_bounding_rect().center();
                    out.push((t.galley.text().to_owned(), place));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let raw = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, self.height),
            )),
            focused: true,
            events,
            ..RawInput::default()
        };
        let mut out = Vec::new();
        let ui = &mut self.h.ui;
        let mut run = self.h.ctx.run_ui(raw, |root| out = ui.show(root));
        run.textures_delta.clear();
        self.places.clear();
        for clipped in &run.shapes {
            collect(&clipped.shape, &mut self.places);
        }
        self.drawn = self.places.iter().map(|(t, _)| format!("{t}\n")).collect();
        for event in out {
            match event {
                LibraryEvent::Launch(request) => self.launched.push(*request),
                other => panic!("only plain launches: {other:?}"),
            }
        }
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

    fn until(&mut self, what: &str, done: impl Fn(&Rig) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(self) {
            assert!(
                Instant::now() < deadline,
                "never happened: {what}\n{}",
                self.drawn
            );
            self.frame(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Puts the archive in the folder of the Mega CD, scans, and selects its game.
    fn add(&mut self, name: &str, archive: &[u8]) -> PathBuf {
        let roms = self.h.ui.dirs.root.join("roms");
        let path = roms.join("megacd").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, archive).unwrap();
        let options = ScanOptions {
            roots: vec![roms],
            ..ScanOptions::default()
        };
        let db = self.h.ui.db.as_mut().unwrap();
        db.scan(&options, &AtomicBool::new(false), &mut |_| {})
            .unwrap();
        self.h.ui.reload_games();
        self.select(&path);
        path
    }

    fn select(&mut self, archive: &Path) {
        let game = self.h.ui.games.iter().find(|g| g.path == archive);
        let id = game.expect("listed by the scan").id;
        self.h.ui.refilter(Some(id));
        assert_eq!(self.h.ui.selected_game().unwrap().id, id);
    }

    /// Enter on the selected game, as after another game.
    fn play(&mut self) {
        self.launched.clear();
        self.h.ui.dialog = None;
        self.h.ui.game_over(None, None);
        self.h.ui.focus = Some(Focus::Grid);
        self.frame(Vec::new());
        self.key(Key::Enter);
    }

    fn play_until_asked(&mut self) {
        self.play();
        self.until("the question", |r| r.drawn.contains(QUESTION));
        // The first frame of a window only measures it, the next one gives the focus.
        self.frame(Vec::new());
        assert!(self.launched.is_empty());
    }

    /// Enter on « Extraire », which has the focus.
    fn accept(&mut self) -> LaunchRequest {
        self.key(Key::Enter);
        self.until("the launch", |r| !r.launched.is_empty());
        self.launched.pop().unwrap()
    }

    /// Enter on « Extraire » or « Lancer quand même » after it: the BIOS here are not real ones.
    fn accept_any_bios(&mut self) -> LaunchRequest {
        self.key(Key::Enter);
        self.launch_with_any_bios()
    }

    fn launch_with_any_bios(&mut self) -> LaunchRequest {
        let asked = |r: &Rig| matches!(r.h.ui.dialog, Some(Dialog::Firmware3 { .. }));
        self.until("the launch or the BIOS dialog", |r| {
            assert!(!r.drawn.contains(QUESTION) || r.h.ui.preparing());
            !r.launched.is_empty() || asked(r)
        });
        if asked(self) {
            self.draw_dialog();
            self.click(crate::library::text::LAUNCH_ANYWAY.get(Lang::Fr));
        }
        self.launched.pop().expect("launched")
    }

    /// The launch of a CD that is in the cache.
    fn replay(&mut self) -> LaunchRequest {
        self.play();
        self.until("the launch without a question", |r| {
            assert!(!r.drawn.contains(QUESTION), "{}", r.drawn);
            !r.launched.is_empty() || r.h.ui.dialog.is_some()
        });
        self.launch_with_any_bios()
    }

    /// The first frame of a window only measures it.
    fn draw_dialog(&mut self) {
        self.frame(Vec::new());
        self.frame(Vec::new());
    }

    fn click(&mut self, label: &str) {
        let pos = self.button(label);
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(Vec::new());
    }

    /// The « Stockage » tab, whole, once the cache is measured.
    fn open_settings(&mut self) {
        self.height = 4000.0;
        self.h.ui.dialog = None;
        self.h.ui.open_settings(SettingsTab::Storage);
        self.frame(Vec::new());
        self.until("the size of the cache", |r| {
            let line = r.drawn.lines().find(|l| l.starts_with("CD extraits : "));
            line.is_some_and(|l| l.ends_with(')'))
        });
    }

    /// Folders of extracted CDs.
    fn extracted(&self) -> Vec<PathBuf> {
        let discs = self.h.ui.dirs.cache_dir().join("archived.discs");
        let items = std::fs::read_dir(discs).into_iter().flatten().flatten();
        items.map(|i| i.path()).filter(|p| p.is_dir()).collect()
    }

    /// « Installer », without the network.
    fn install(&mut self, core: &str) {
        self.h.ui.dialog = None;
        let id = CoreId::new(core).unwrap();
        let game = self.h.ui.selected_game().unwrap().id;
        self.h.ui.awaiting_core = Some((id.clone(), game));
        std::fs::write(core_file(&self.h.ui.dirs, core), b"not loaded").unwrap();
        self.h.ui.cores.push_completed(id, true);
    }

    fn message(&self) -> &str {
        match &self.h.ui.dialog {
            Some(Dialog::Message(m)) => m.shown(Lang::Fr),
            _ => panic!("a message expected\n{}", self.drawn),
        }
    }

    fn button(&self, label: &str) -> egui::Pos2 {
        let found = self.places.iter().find(|(text, _)| text == label);
        found.expect("button drawn").1
    }

    /// Back to the grid, without any error, with what to do instead.
    fn assert_cancelled(&self, how: &str) {
        assert!(self.launched.is_empty(), "{how}");
        assert!(self.h.ui.dialog.is_none(), "{how}: not an error");
        assert_eq!(
            self.h.ui.status.as_ref().map(|(m, l)| (m.as_str(), *l)),
            Some((
                "Extraction annulée. Vous pouvez aussi décompresser l'archive vous-même, puis relancer un scan.",
                Level::Info
            )),
            "{how}"
        );
    }
}

/// An extraction that waits: for `finish`, then it is the real one, or for its cancellation.
struct Slow {
    /// Lets it report its progress.
    begin: mpsc::Sender<()>,
    finish: mpsc::Sender<()>,
    started: Arc<AtomicUsize>,
    ended: Arc<AtomicUsize>,
}

impl Slow {
    fn put(r: &mut Rig) -> Self {
        let (finish, orders) = mpsc::channel();
        let orders = Mutex::new(orders);
        let (begin, begins) = mpsc::channel();
        let begins = Mutex::new(begins);
        let (started, ended) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (on_start, on_end) = (Arc::clone(&started), Arc::clone(&ended));
        let real = DiscPreparer::default().extract;
        r.h.ui.disc_preparer.extract = Arc::new(move |archive, options, progress, cancel| {
            begins.lock().unwrap().recv().unwrap();
            progress(PrepareProgress {
                done: 1 << 20,
                total: 4 << 20,
                entry: "Du\u{202E}ne\n.bin",
            });
            on_start.fetch_add(1, Ordering::SeqCst);
            let result = loop {
                if orders.lock().unwrap().try_recv().is_ok() {
                    break real(archive, options, &mut |_| {}, cancel);
                }
                if cancel.load(Ordering::Relaxed) {
                    // The time to remove what was written.
                    std::thread::sleep(Duration::from_millis(50));
                    break Err(DiscFailure::Cancelled);
                }
                std::thread::sleep(Duration::from_millis(2));
            };
            on_end.fetch_add(1, Ordering::SeqCst);
            result
        });
        Self {
            begin,
            finish,
            started,
            ended,
        }
    }

    /// Launches the selected game up to its extraction, window drawn.
    fn extracting(&self, r: &mut Rig) {
        let before = self.started.load(Ordering::SeqCst);
        r.play_until_asked();
        r.key(Key::Enter);
        // As with a real CD, the window is there before the first progress.
        r.until("the window", |r| {
            r.drawn
                .contains(crate::library::text::PREPARE_READING.get(Lang::Fr))
        });
        r.frame(Vec::new());
        self.begin.send(()).unwrap();
        r.until("the extraction", |r| {
            self.started.load(Ordering::SeqCst) > before && r.drawn.contains("Mio")
        });
        r.frame(Vec::new());
    }
}

/// Counts the searches of a CD in the cache.
fn count_searches(r: &mut Rig) -> Arc<AtomicUsize> {
    let searches = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&searches);
    let real = DiscPreparer::default().find;
    r.h.ui.disc_preparer.find = Arc::new(move |archive, options, cancel| {
        seen.fetch_add(1, Ordering::SeqCst);
        real(archive, options, cancel)
    });
    searches
}

/// Before the question, and for a CD that is already there: nothing is extracted, and nothing says so.
#[test]
fn looking_for_a_cd_is_not_called_an_extraction() {
    for format in FORMATS {
        let mut r = rig();
        r.add(
            &format!("Dune.{format}"),
            &pack_cd(format, "Dune", &track(4704)),
        );
        let (go, orders) = std::sync::mpsc::channel::<()>();
        let orders = Mutex::new(orders);
        let real = DiscPreparer::default().find;
        r.h.ui.disc_preparer.find = Arc::new(move |archive, options, cancel| {
            orders.lock().unwrap().recv().unwrap();
            real(archive, options, cancel)
        });
        for extracted in [false, true] {
            r.play();
            r.until("the window", |r| r.h.ui.preparing());
            r.draw_dialog();
            for part in ["Lecture de l'archive…", "« Dune »", "Annuler"] {
                assert!(r.drawn.contains(part), "{part}: {}", r.drawn);
            }
            assert!(
                !r.drawn.to_lowercase().contains("extraction"),
                "extracted: {extracted}\n{}",
                r.drawn
            );
            go.send(()).unwrap();
            if !extracted {
                r.until("the question", |r| r.drawn.contains(QUESTION));
                r.frame(Vec::new());
                r.accept();
            }
        }
        r.until("the launch", |r| !r.launched.is_empty());
    }
}

/// Only an extraction waits for the scan.
#[test]
fn looking_for_a_cd_does_not_wait_for_the_scan() {
    let mut r = rig();
    let archive = r.add("Dune.zip", &pack_cd("zip", "Dune", &track(4704)));
    // The header of a NES dump has to be removed: the scan decodes this one.
    let mut rom = b"NES\x1a\x01\x01".to_vec();
    rom.resize(16 + 24 * 1024, 7);
    let other = archive.with_file_name("Other.7z");
    std::fs::write(other, pack("7z", &[("Other.nes", &rom)])).unwrap();
    let (go, orders) = std::sync::mpsc::channel::<()>();
    let orders = Mutex::new(orders);
    let real = DiscPreparer::default().find;
    r.h.ui.disc_preparer.find = Arc::new(move |archive, options, cancel| {
        orders.lock().unwrap().recv().unwrap();
        real(archive, options, cancel)
    });

    let gate = crate::library::decode_gate();
    let held = gate
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let ctx = r.h.ctx.clone();
    r.h.ui.start_scan(&ctx);
    r.play();
    r.until("the window", |r| r.h.ui.preparing());
    r.draw_dialog();
    assert!(r.h.ui.scan.is_some(), "the scan decoded without the gate");
    assert!(r.drawn.contains("Lecture de l'archive…"), "{}", r.drawn);
    go.send(()).unwrap();
    r.until("the question", |r| r.drawn.contains(QUESTION));
    assert!(r.h.ui.scan.is_some(), "the search waited for the scan");
    drop(held);
    r.until("the end of the scan", |r| r.h.ui.scan.is_none());
}

/// The archive and the extracted `.cue`.
fn cd_of(request: &LaunchRequest) -> (PathBuf, PathBuf) {
    match &request.spec {
        Some(ContentSpec::ArchivedDisc { archive, disc }) => {
            (archive.clone(), disc.content().to_owned())
        }
        other => panic!("a CD out of an archive expected: {other:?}"),
    }
}

#[test]
fn a_cd_is_asked_for_once_then_played_from_the_cache() {
    for format in FORMATS {
        let mut r = rig();
        let data = track(1_200_000);
        let archive = r.add(&format!("Dune.{format}"), &pack_cd(format, "Dune", &data));
        r.play_until_asked();
        let asked = r.drawn.clone();
        for part in [
            "« Dune »",
            "(2 Mo)",
            "La première fois peut être longue",
            "Extraire",
            "Annuler",
        ] {
            assert!(asked.contains(part), "{part}: {asked}");
        }
        let root = r.h.ui.dirs.root.display().to_string();
        assert!(!asked.contains(&root), "{asked}");
        assert!(r.extracted().is_empty(), "nothing before the answer");

        let request = r.accept();
        assert_eq!(request.core.as_str(), CORE);
        assert_eq!(request.content.first(), Some(&*archive), "what is shown");
        let (from, cue) = cd_of(&request);
        assert_eq!(from, archive);
        assert_eq!(cue.file_name().unwrap(), "Dune.cue");
        assert_eq!(std::fs::read(cue.with_extension("bin")).unwrap(), data);
        assert!(!cue.with_file_name("readme.txt").exists());

        // Played again: no question.
        drop(request);
        assert_eq!(cd_of(&r.replay()).1, cue);

        // No longer in the cache: asked again, then back at the same place.
        std::fs::remove_dir_all(cue.parent().unwrap()).unwrap();
        r.play_until_asked();
        assert_eq!(cd_of(&r.accept()).1, cue);
    }
}

/// The `.cue` beside the files of CloneCD, its name in another case.
#[test]
fn a_cue_with_an_img_is_a_cd_like_the_others() {
    for format in FORMATS {
        let mut r = rig();
        let data = track(4704);
        let files: [(&str, &[u8]); 4] = [
            ("Dune (disc)/Dune.ccd", b"[CloneCD]"),
            ("Dune (disc)/Dune.img", &data),
            ("Dune (disc)/Dune.sub", b"subchannels"),
            (
                "Dune (disc)/Dune.cue",
                b"FILE \"DUNE.IMG\" BINARY\r\n  TRACK 01 MODE1/2352\r\n    INDEX 01 00:00:00\r\n",
            ),
        ];
        r.add(&format!("Dune.{format}"), &pack(format, &files));
        r.play_until_asked();
        let (_, cue) = cd_of(&r.accept());
        let sheet = std::fs::read_to_string(&cue).unwrap();
        assert!(sheet.starts_with("FILE \"Dune.img\" BINARY\r\n"), "{sheet}");
        assert_eq!(std::fs::read(cue.with_extension("img")).unwrap(), data);
        for unused in ["ccd", "sub"] {
            assert!(!cue.with_extension(unused).exists(), "{unused}");
        }
    }
}

/// The core names the memory of the Mega CD after the `.cue`.
#[test]
fn two_archives_holding_the_same_cue_do_not_share_their_saves() {
    let mut r = rig();
    let mut folders = Vec::new();
    for (name, data) in [("Dune.zip", track(4704)), ("Lunar.7z", track(2352))] {
        let format = name.rsplit('.').next().unwrap();
        r.add(name, &pack_cd(format, "disc", &data));
        r.play_until_asked();
        let request = r.accept();
        let dirs = r.h.ui.dirs.clone();
        let resolved = crate::resolve_game(CORE, request.spec.unwrap(), &dirs);
        assert!(!resolved.resolution_failed);
        folders.push(resolved.identity.core_save_dir);
    }
    let saves = r.h.ui.dirs.saves.join(CORE);
    assert_eq!(folders, [saves.join("Dune"), saves.join("Lunar")]);
}

#[test]
fn the_question_is_refused_with_the_keyboard_the_pad_or_the_mouse() {
    let mut r = rig();
    r.add("Dune.zip", &pack_cd("zip", "Dune", &track(4704)));
    type Refuse = fn(&mut Rig);
    let ways: [(&str, Refuse); 4] = [
        ("Escape", |r| r.key(Key::Escape)),
        ("Tab then Enter", |r| {
            r.key(Key::Tab);
            r.key(Key::Enter);
        }),
        ("pad", |r| r.key(egui_key(NavKey::Back))),
        ("mouse", |r| {
            let cancel = r.button("Annuler");
            click_at(&mut r.h, cancel);
            r.frame(Vec::new());
        }),
    ];
    for (how, refuse) in ways {
        r.play_until_asked();
        refuse(&mut r);
        assert!(!r.h.ui.preparing(), "{how}");
        r.assert_cancelled(how);
        assert!(r.extracted().is_empty(), "{how}");
    }
}

/// The pad moves between the two buttons and presses them.
#[test]
fn the_question_is_accepted_with_the_pad() {
    let mut r = rig();
    r.add("Dune.zip", &pack_cd("zip", "Dune", &track(4704)));
    r.play_until_asked();
    r.key(egui_key(NavKey::Activate));
    r.until("the launch", |r| !r.launched.is_empty());
}

#[test]
fn an_extraction_shows_its_progress_and_is_cancelled() {
    let mut r = rig();
    r.add("Dune.zip", &pack_cd("zip", "Dune", &track(4704)));
    let slow = Slow::put(&mut r);
    slow.extracting(&mut r);
    for part in ["1.0 Mio / 4.0 Mio", "Du ne .bin", "Annuler"] {
        assert!(r.drawn.contains(part), "{part}: {}", r.drawn);
    }
    let keys = [
        Key::Escape,
        // « Annuler » has the focus.
        Key::Enter,
        egui_key(NavKey::Back),
        egui_key(NavKey::Activate),
    ];
    for (i, key) in keys.into_iter().enumerate() {
        if i > 0 {
            slow.extracting(&mut r);
        }
        r.key(key);
        r.until(&format!("the end after {key:?}"), |r| !r.h.ui.preparing());
        assert_eq!(slow.ended.load(Ordering::SeqCst), i + 1, "waited for");
        r.assert_cancelled(&format!("{key:?}"));
    }
    slow.extracting(&mut r);
    let cancel = r.button("Annuler");
    click_at(&mut r.h, cancel);
    r.until("the end after a click", |r| !r.h.ui.preparing());
    r.assert_cancelled("mouse");
}

/// The extraction was over before « Annuler »: no launch, and the CD is not extracted twice.
#[test]
fn a_cancellation_that_comes_too_late_keeps_the_cd() {
    let mut r = rig();
    r.add("Dune.zip", &pack_cd("zip", "Dune", &track(4704)));
    let slow = Slow::put(&mut r);
    slow.extracting(&mut r);
    slow.finish.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while slow.ended.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    r.h.ui.cancel_preparation();
    r.until("the end", |r| !r.h.ui.preparing());
    r.assert_cancelled("too late");
    assert_eq!(r.extracted().len(), 1);
    r.play();
    r.until("the launch", |r| !r.launched.is_empty());
    assert_eq!(slow.started.load(Ordering::SeqCst), 1);
}

#[test]
fn closing_the_window_waits_for_the_extraction_to_clean_up() {
    let mut r = rig();
    r.add("Dune.zip", &pack_cd("zip", "Dune", &track(4704)));
    let slow = Slow::put(&mut r);
    slow.extracting(&mut r);
    r.h.ui.finish_preparation_before_exit();
    assert_eq!(slow.ended.load(Ordering::SeqCst), 1);
    assert!(!r.h.ui.preparing());
}

/// « Ranger mes jeux » may be moving the archive.
#[test]
fn a_cd_is_not_looked_for_during_a_tidying() {
    let mut r = rig();
    let archive = r.add("Dune.zip", &pack_cd("zip", "Dune", &track(4704)));
    let searches = count_searches(&mut r);
    let (free, held) = mpsc::channel::<()>();
    let task = Task::spawn("tidy-test", Arc::new(|| {}), move |_, _| {
        let _ = held.recv();
        tidy::exec::Outcome::new(tidy::exec::RunKind::Tidy)
    });
    r.h.ui.tidy.stage = tidy::Stage::Running {
        task,
        progress: None,
        undo: false,
    };
    r.play();
    assert!(!r.h.ui.preparing() && r.launched.is_empty());
    let message = r.message();
    assert!(
        message.contains(crate::library::text::PREPARE_DURING_TIDY.get(Lang::Fr)),
        "{message}"
    );
    assert!(!message.contains(archive.parent().unwrap().to_str().unwrap()));
    assert_eq!(searches.load(Ordering::SeqCst), 0);
    drop(free);
    r.h.ui.tidy.stage = tidy::Stage::Idle;
    r.play_until_asked();
}

/// The archive is not what the scan saw any more, or its CD cannot be used: said without any folder.
#[test]
fn a_refused_archive_is_explained_without_a_path() {
    for format in FORMATS {
        let mut r = rig();
        let name = format!("Dune.{format}");
        let whole = pack_cd(format, "Dune", &track(4704));
        let archive = r.add(&name, &whole);
        let root = r.h.ui.dirs.root.display().to_string();
        let two = pack(
            format,
            &[("a.cue", b"FILE"), ("b.cue", b"FILE"), ("a.bin", b"a")],
        );
        let cartridge = pack(format, &[("Dune.md", b"cartridge")]);
        let cases: [(Option<&[u8]>, String); 4] = [
            (Some(b"not an archive"), format!("« Dune » : {name}: ")),
            (None, format!("« Dune » : {name}: ")),
            (
                Some(&two),
                "« Dune » : Plusieurs CD dans l'archive : décompressez-la, ou convertissez chaque CD en CHD."
                    .to_owned(),
            ),
            (
                Some(&cartridge),
                format!(
                    "« Dune » : {}",
                    crate::LaunchRefusal::ArchivedDisc.message().get(Lang::Fr)
                ),
            ),
        ];
        for (content, expected) in cases {
            match content {
                Some(bytes) => std::fs::write(&archive, bytes).unwrap(),
                None => std::fs::remove_file(&archive).unwrap(),
            }
            r.play();
            r.until("the refusal", |r| r.h.ui.dialog.is_some());
            let message = r.message();
            assert!(message.starts_with(&expected), "{message}");
            assert!(!message.contains(&root), "{message}");
            assert!(!r.h.ui.preparing() && r.launched.is_empty());
        }

        // Seen once the `.cue` is out of the archive.
        let sheet: &[u8] = b"FILE \"C:\\cd\\gone.bin\" BINARY\r\n  TRACK 01 MODE1/2352\r\n";
        let bytes = pack(format, &[("Dune.cue", sheet), ("Dune.bin", b"track")]);
        std::fs::write(&archive, bytes).unwrap();
        r.play_until_asked();
        r.key(Key::Enter);
        r.until("the refusal", |r| r.h.ui.dialog.is_some());
        assert_eq!(
            r.message(),
            format!(
                "« Dune » : {name} : the .cue file references \"gone.bin\", missing from the archive."
            )
        );
        assert!(r.extracted().is_empty());

        // Put back: playable at once.
        std::fs::write(&archive, &whole).unwrap();
        r.play_until_asked();
        r.accept();
    }
}

/// The BIOS dialog comes after the extraction: neither « Réessayer » nor an import asks for the CD again.
#[test]
fn the_cd_is_kept_during_the_bios_dialog() {
    for imported in [false, true] {
        let mut r = rig();
        let bios = r.h.ui.dirs.system.join("bios_CD_J.bin");
        std::fs::remove_file(&bios).unwrap();
        let archive = r.add("Dune.7z", &pack_cd("7z", "Dune", &track(4704)));
        let searches = count_searches(&mut r);
        r.play_until_asked();
        r.key(Key::Enter);
        r.until("the BIOS dialog", |r| {
            matches!(r.h.ui.dialog, Some(Dialog::Firmware3 { .. }))
        });
        r.frame(Vec::new());
        std::fs::write(&bios, b"not a BIOS").unwrap();
        if imported {
            r.h.ui.import_closed(true);
        } else {
            r.key(Key::Enter);
        }
        r.until("the launch", |r| !r.launched.is_empty());
        assert_eq!(cd_of(&r.launched[0]).0, archive);
        assert_eq!(searches.load(Ordering::SeqCst), 1);
    }
}

/// So does the installation of the core.
#[test]
fn the_cd_is_kept_during_the_installation_of_the_core() {
    let mut r = rig();
    let core = core_file(&r.h.ui.dirs, CORE);
    std::fs::remove_file(&core).unwrap();
    r.add("Dune.7z", &pack_cd("7z", "Dune", &track(4704)));
    let searches = count_searches(&mut r);
    r.play_until_asked();
    r.key(Key::Enter);
    r.until("the offer", |r| {
        matches!(r.h.ui.dialog, Some(Dialog::Install { .. }))
    });
    r.install(CORE);
    r.until("the launch", |r| !r.launched.is_empty());
    cd_of(&r.launched[0]);
    assert_eq!(searches.load(Ordering::SeqCst), 1, "not looked for again");
}

/// « Redémarrer » from the menu of the game: the same CD, unless someone emptied the cache meanwhile.
#[test]
fn a_game_started_again_asks_only_when_its_cd_is_gone() {
    let mut r = rig();
    r.add("Dune.7z", &pack_cd("7z", "Dune", &track(4704)));
    r.play_until_asked();
    let request = r.accept();
    assert!(!r.h.ui.must_prepare_again(&request));
    let (_, cue) = cd_of(&request);
    std::fs::remove_dir_all(cue.parent().unwrap()).unwrap();
    assert!(r.h.ui.must_prepare_again(&request));
    r.h.ui.restart(request);
    r.until("the question", |r| r.drawn.contains(QUESTION));
    r.frame(Vec::new());
    assert!(r.launched.is_empty());
    assert_eq!(cd_of(&r.accept()).1, cue);
}

/// What the Journal gets on this thread.
pub(super) fn journal_of(work: impl FnOnce()) -> Vec<crate::log::LogRecord> {
    use crate::log::{LogBuffer, capture_layer};
    use tracing_subscriber::layer::SubscriberExt as _;
    let before = LogBuffer::global().snapshot(0).last().map_or(0, |l| l.seq);
    let subscriber = tracing_subscriber::registry().with(capture_layer());
    tracing::subscriber::with_default(subscriber, work);
    LogBuffer::global().snapshot(before)
}

/// Nothing says it but the disc itself: neither the name of the archive nor the scan.
#[test]
fn a_32x_cd_goes_to_picodrive_from_the_first_time() {
    for format in FORMATS {
        let mut r = rig();
        std::fs::write(core_file(&r.h.ui.dirs, CORE_32X), b"not loaded").unwrap();
        r.h.ui.cores.mark_dirty();
        let cd = pack_cd(format, "Trap", &mega_cd(JAPAN, true));
        let marked = |r: &Rig| r.h.ui.selected_game().unwrap().needs_32x;
        r.add(&format!("Trap.{format}"), &cd);
        assert!(!marked(&r), "not seen by the scan");
        r.play_until_asked();
        assert_eq!(r.accept_any_bios().core.as_str(), CORE_32X);
        assert!(marked(&r), "shown at once");
        r.h.ui.reload_games();
        assert!(marked(&r), "stored");
        assert_eq!(r.replay().core.as_str(), CORE_32X);

        // The same CD under another name is in the cache already: looked at all the same.
        r.add(&format!("Other.{format}"), &cd);
        assert!(!marked(&r));
        assert_eq!(r.replay().core.as_str(), CORE_32X);
        assert!(marked(&r));

        r.add(
            &format!("Plain.{format}"),
            &pack_cd(format, "Plain", &mega_cd(JAPAN, false)),
        );
        r.play_until_asked();
        assert_eq!(r.accept_any_bios().core.as_str(), CORE);
        assert!(!marked(&r));
    }
}

/// The mark cannot be stored, as the file has changed since the scan: said in the Journal, and the launch goes on, the
/// installation of picodrive included.
#[test]
fn a_32x_cd_whose_mark_is_not_stored_is_played_all_the_same() {
    let mut r = rig();
    let archive = r.add("Untold.7z", &pack_cd("7z", "Untold", &mega_cd(JAPAN, true)));
    let file = std::fs::File::options().write(true).open(&archive).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    drop(file);
    let searches = count_searches(&mut r);
    let journal = journal_of(|| {
        r.play_until_asked();
        r.key(Key::Enter);
        r.until("the offer", |r| r.h.ui.dialog.is_some());
        r.draw_dialog();
    });
    match &r.h.ui.dialog {
        Some(Dialog::Install {
            core, needs_32x, ..
        }) => assert_eq!((core.as_str(), *needs_32x), (CORE_32X, true)),
        _ => panic!("picodrive has to be offered\n{}", r.drawn),
    }
    assert!(r.drawn.contains("32X"), "{}", r.drawn);
    let told = journal
        .iter()
        .find(|l| l.message.contains("Untold") && l.message.contains("32X"));
    let told = &told.expect("in the Journal").message;
    assert!(!told.contains(r.h.ui.dirs.root.to_str().unwrap()), "{told}");
    r.h.ui.reload_games();
    assert!(!r.h.ui.selected_game().unwrap().needs_32x);

    r.install(CORE_32X);
    let request = r.launch_with_any_bios();
    assert_eq!(request.core.as_str(), CORE_32X);
    assert_eq!(searches.load(Ordering::SeqCst), 1, "not looked for again");
}

/// The header of the disc says which BIOS, not the name of the archive.
#[test]
fn the_bios_is_the_one_of_the_region_of_the_disc() {
    for format in FORMATS {
        let mut r = rig();
        let cd = pack_cd(format, "Dune", &mega_cd(EUROPE, false));
        r.add(&format!("Dune (Japan).{format}"), &cd);
        assert_eq!(
            r.h.ui.selected_game().unwrap().region,
            Some(DiscRegion::Japan)
        );
        r.play_until_asked();
        r.key(Key::Enter);
        r.until("the BIOS dialog", |r| {
            matches!(r.h.ui.dialog, Some(Dialog::Firmware3 { .. }))
        });
        r.draw_dialog();
        assert!(r.drawn.contains("bios_CD_E.bin"), "{}", r.drawn);
        r.click(crate::library::text::LAUNCH_ANYWAY.get(Lang::Fr));
        assert_eq!(r.launched[0].region, Some(DiscRegion::Europe));

        // Nothing to read in a `.chd`: the region of the game is kept.
        let chd = pack(format, &[("Lunar.chd", b"MComprHD")]);
        r.add(&format!("Lunar (Japan).{format}"), &chd);
        r.play_until_asked();
        assert_eq!(r.accept_any_bios().region, Some(DiscRegion::Japan));
    }
}

/// Refused with the message of a CD that is not in an archive, the first time and once it is in the cache.
#[test]
fn a_cd_of_another_system_is_refused() {
    for format in FORMATS {
        let mut r = rig();
        r.add(
            &format!("Dune.{format}"),
            &pack(format, &[("Dune.iso", &playstation())]),
        );
        r.play_until_asked();
        for first in [true, false] {
            if first {
                r.key(Key::Enter);
            } else {
                r.play();
            }
            r.until("the refusal", |r| r.h.ui.dialog.is_some());
            assert_eq!(
                r.message(),
                format!(
                    "« Dune » : {}",
                    crate::LaunchRefusal::ForeignDisc.message().get(Lang::Fr)
                )
            );
            assert!(r.launched.is_empty());
        }
    }
}

/// The real steps, with a cache of this size.
fn limit_cache(r: &mut Rig) -> Arc<AtomicU64> {
    let bytes = Arc::new(AtomicU64::new(u64::MAX));
    let within = |bytes: &AtomicU64, options: &PrepareOptions| PrepareOptions {
        archive_cache_bytes: bytes.load(Ordering::SeqCst),
        ..options.clone()
    };
    let (real, limit) = (DiscPreparer::default(), Arc::clone(&bytes));
    let find = real.find;
    r.h.ui.disc_preparer.find =
        Arc::new(move |archive, options, cancel| find(archive, &within(&limit, options), cancel));
    let (extract, limit) = (real.extract, Arc::clone(&bytes));
    r.h.ui.disc_preparer.extract = Arc::new(move |archive, options, progress, cancel| {
        extract(archive, &within(&limit, options), progress, cancel)
    });
    bytes
}

#[test]
fn a_cd_larger_than_the_cache_is_refused_without_a_question() {
    for format in FORMATS {
        let mut r = rig();
        let limit = limit_cache(&mut r);
        limit.store(1_000_000, Ordering::SeqCst);
        r.add(
            &format!("Dune.{format}"),
            &pack_cd(format, "Dune", &track(1_200_000)),
        );
        r.play();
        r.until("the refusal", |r| {
            assert!(!r.drawn.contains(QUESTION), "{}", r.drawn);
            r.h.ui.dialog.is_some()
        });
        let message = r.message();
        assert!(
            message.contains("augmentez le cache dans les Réglages"),
            "{message}"
        );
        assert!(message.contains("2 Mo") && message.contains("1 Mo"));
        assert!(r.extracted().is_empty());
    }
}

/// Another CD is being played: the cache goes over its limit, which is said before and after.
#[test]
fn going_over_the_limit_is_said_before_and_after() {
    let mut r = rig();
    let limit = limit_cache(&mut r);
    r.add("Kept.7z", &pack_cd("7z", "Kept", &track(1_200_000)));
    r.play_until_asked();
    assert!(!r.drawn.contains("limite"), "{}", r.drawn);
    let kept = r.accept();
    assert_eq!(kept.warnings, Vec::new());

    // 2.5 MB in all, 1.1 MB too many.
    assert!(!r.h.ui.cache_advice_given);
    limit.store(1_400_000, Ordering::SeqCst);
    r.add("Next.zip", &pack_cd("zip", "Next", &track(1_300_000)));
    r.play_until_asked();
    assert!(
        r.drawn.contains(
            "Le cache dépassera sa limite de 2000 Mo (3 Mo en tout) : les autres copies sont à garder."
        ),
        "{}",
        r.drawn
    );
    let mut next = None;
    let journal = journal_of(|| next = Some(r.accept()));
    let next = next.unwrap();
    let [warning] = next.warnings.as_slice() else {
        panic!("shown in the window of the game: {:?}", next.warnings);
    };
    let shown = warning.shown(Lang::Fr);
    assert!(
        shown.starts_with("Le cache dépasse sa limite de 2000 Mo (3 Mo en tout)")
            && r.h.ui.cache_advice_given,
        "{shown}"
    );
    let logged = warning.log();
    assert!(journal.iter().any(|l| l.message.contains(logged)));
    assert_eq!(r.extracted().len(), 2);

    // Said once: the CD is there now.
    drop(next);
    assert_eq!(r.replay().warnings, Vec::new());
}

/// The CD of `name`, extracted; the launch holds its lock.
fn extract_one(r: &mut Rig, name: &str, size: usize) -> LaunchRequest {
    r.height = 720.0;
    r.h.ui.set_page(Page::Home);
    r.add(&format!("{name}.7z"), &pack_cd("7z", name, &track(size)));
    r.play_until_asked();
    r.accept()
}

const CLEAR: &str = "Supprimer les CD extraits";

#[test]
fn the_extracted_cds_are_deleted_from_the_settings_after_a_confirmation() {
    let mut r = rig();
    r.open_settings();
    assert!(r.drawn.contains("CD extraits : 0 (0 Mo)"), "{}", r.drawn);
    for part in [
        "Archives\n",
        "des CD extraits",
        "un fichier ajouté à la main",
    ] {
        assert!(r.drawn.contains(part), "{part}: {}", r.drawn);
    }
    r.click(CLEAR);
    assert!(r.drawn.contains("Aucun CD extrait"), "{}", r.drawn);

    drop(extract_one(&mut r, "Dune", 1_200_000));
    drop(extract_one(&mut r, "Lunar", 2_100_000));
    r.open_settings();
    assert!(r.drawn.contains("CD extraits : 2 (4 Mo)"), "{}", r.drawn);
    let asked = |r: &Rig| {
        r.drawn
            .contains("Supprimer 2 CD extraits et libérer jusqu'à 4 Mo ?")
    };

    // « Annuler » has the focus, and Échap does the same without leaving the page. Then the button has it again.
    r.click(CLEAR);
    for refuse in [Key::Enter, Key::Escape, egui_key(NavKey::Back)] {
        assert!(asked(&r), "{}", r.drawn);
        r.key(refuse);
        r.frame(Vec::new());
        assert!(!asked(&r), "{refuse:?}");
        assert_eq!(r.h.ui.page, Page::Settings);
        assert_eq!(r.extracted().len(), 2);
        r.key(egui_key(NavKey::Activate));
        r.frame(Vec::new());
    }
    assert!(asked(&r), "{}", r.drawn);
    r.key(Key::Tab);
    r.key(Key::Enter);
    r.until("the result", |r| {
        r.drawn.contains("2 CD supprimés, 4 Mo libérés.")
    });
    assert!(r.drawn.contains("CD extraits : 0 (0 Mo)"), "{}", r.drawn);
    assert!(r.extracted().is_empty());

    // Not asked any more after another page.
    drop(extract_one(&mut r, "Dune", 1_200_000));
    r.open_settings();
    r.click(CLEAR);
    assert!(r.drawn.contains("Supprimer 1 CD extrait et"), "{}", r.drawn);
    r.h.ui.set_page(Page::Home);
    r.open_settings();
    assert!(!r.drawn.contains("Supprimer 1 CD extrait et"));
    assert_eq!(r.extracted().len(), 1);
}

#[test]
fn a_cd_in_use_is_kept_and_explained() {
    let mut r = rig();
    let played = extract_one(&mut r, "Dune", 1_200_000);
    drop(extract_one(&mut r, "Lunar", 2_100_000));
    r.open_settings();
    r.click(CLEAR);
    r.click("Supprimer");
    r.until("the result", |r| r.drawn.contains("1 CD supprimé, "));
    assert!(
        r.drawn
            .contains("1 CD gardé : partie en cours ou CD occupé."),
        "{}",
        r.drawn
    );
    assert!(r.drawn.contains("CD extraits : 1 (2 Mo)"), "{}", r.drawn);
    assert!(cd_of(&played).1.is_file());
}

/// Enter kept down on the button asks, and nothing more: its repetitions would press « Annuler », then ask again.
#[test]
fn a_held_key_does_not_answer_the_question_of_the_deletion() {
    let mut r = rig();
    drop(extract_one(&mut r, "Dune", 1_200_000));
    r.open_settings();
    // The focus is back on the button.
    r.click(CLEAR);
    r.key(Key::Escape);
    r.frame(Vec::new());
    let press = || Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    for held in 0..6 {
        r.frame(vec![press()]);
        r.frame(Vec::new());
        assert!(r.drawn.contains("libérer jusqu'à"), "{held}: {}", r.drawn);
    }
    r.frame(vec![Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    // Released, the same key answers: « Annuler » has the focus.
    r.key(Key::Enter);
    r.frame(Vec::new());
    assert!(!r.drawn.contains("libérer jusqu'à"), "{}", r.drawn);
    assert_eq!(r.extracted().len(), 1);
}

/// Not an error: the `.sbi` cannot be extracted again.
#[test]
fn a_cd_with_a_file_of_the_user_is_kept_and_explained() {
    let mut r = rig();
    let kept = cd_of(&extract_one(&mut r, "Dune", 1_200_000)).1;
    drop(extract_one(&mut r, "Lunar", 2_100_000));
    std::fs::write(kept.with_extension("sbi"), b"added by the user").unwrap();
    r.open_settings();
    r.click(CLEAR);
    r.click("Supprimer");
    r.until("the result", |r| r.drawn.contains("1 CD supprimé, "));
    assert!(
        r.drawn
            .contains("1 CD gardé : le dossier contient un fichier que vous avez ajouté."),
        "{}",
        r.drawn
    );
    assert!(kept.is_file());
}

/// One CD cannot be deleted: the others are, and what is left is counted again.
#[test]
fn what_is_left_after_an_error_is_counted_again() {
    let mut r = rig();
    let kept = cd_of(&extract_one(&mut r, "Dune", 1_200_000)).1;
    drop(extract_one(&mut r, "Lunar", 2_100_000));
    // No lock is possible.
    let folder = kept.parent().unwrap();
    let key = folder.file_name().unwrap().to_str().unwrap();
    let lock = folder.with_file_name(format!(".{key}.lock"));
    std::fs::remove_file(&lock).unwrap();
    std::fs::create_dir(&lock).unwrap();
    r.open_settings();
    r.click(CLEAR);
    let journal = journal_of(|| {
        r.click("Supprimer");
        r.until("the result", |r| {
            r.drawn.contains("n'ont pas tous été supprimés")
        });
    });
    assert!(r.drawn.contains("CD extraits : 1 (2 Mo)"), "{}", r.drawn);
    let cache = r.h.ui.dirs.cache_dir();
    assert!(!r.drawn.contains(cache.to_str().unwrap()), "{}", r.drawn);
    let told = "Some extracted CDs were not deleted";
    assert!(journal.iter().any(|l| l.message.contains(told)));
    assert!(kept.is_file());
}

// The mock core only builds on Unix.
#[cfg(unix)]
mod with_core {
    use std::process::Command;

    use super::super::e2e::{build, mock_core, options};
    use super::*;

    const CHILD: &str = "EMU_UI_TEST_CD_CHILD";

    /// The mock core takes its extensions from the environment: the test runs itself again in a child process.
    #[test]
    fn a_cd_goes_from_the_grid_to_the_core() {
        if std::env::var_os(CHILD).is_none() {
            let module = module_path!().split_once("::").unwrap().1;
            let test = format!("{module}::a_cd_goes_from_the_grid_to_the_core");
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &test, "--test-threads=1"])
                .env(CHILD, "1")
                .env("MOCK_EXTENSIONS", "cue|iso|chd|pbp")
                .status()
                .unwrap();
            assert!(status.success(), "child test failed");
            return;
        }
        for format in FORMATS {
            let mut r = rig();
            let dirs = r.h.ui.dirs.clone();
            let core = mock_core::build(mock_core::Variant::NeedFullpath);
            std::fs::copy(core, core_file(&dirs, CORE)).unwrap();
            let archive = r.add(
                &format!("Dune.{format}"),
                &pack_cd(format, "disc", &track(4704)),
            );
            r.play_until_asked();
            let request = r.accept();
            // As the host does.
            let mut launch = options(&dirs, &request.core_path, &archive);
            launch.computer = false;
            launch.game_system = request.system.clone();
            launch.region = request.region;
            launch.spec = request.spec.clone();
            drop(request);
            // The `.bin` of the archive does not make a Mega Drive game of the CD of another console.
            for (core, system, style) in [
                (
                    "mednafen_psx",
                    "Sony - PlayStation",
                    crate::PadStyle::PlayStation,
                ),
                (
                    "pcsx_rearmed",
                    "Sony - PlayStation",
                    crate::PadStyle::PlayStation,
                ),
                ("opera", "The 3DO Company - 3DO", crate::PadStyle::ThreeDo),
            ] {
                let mut other = options(&dirs, &core_file(&dirs, core), &archive);
                std::fs::copy(core_file(&dirs, CORE), &other.core).unwrap();
                other.computer = false;
                other.game_system = Some(system.to_owned());
                other.spec = launch.spec.clone();
                assert_eq!(build(other, None).pad_style(), style, "{core}");
            }
            let mut app = build(launch, None);
            assert_eq!(app.emulator().game_name(), "Dune");
            assert_eq!(app.emulator().content_name(), Some("disc"));
            assert_eq!(app.pad_style(), crate::PadStyle::MegaDrive);
        }
    }
}
