//! A CD of a console in a `.zip` or a `.7z` (design v8.1 §9.3.7), from the grid to its launch: read, asked for, extracted,
//! then played again without a question. The archives and their extraction are real, the CDs are not.

use std::io::{Cursor, Write as _};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use emu_runtime::{ContentSpec, PrepareProgress};

use super::*;
use crate::archived_disc::{DiscFailure, DiscPreparer};
use crate::gamepad::NavKey;
use crate::library::host::egui_key;
use crate::library::tidy;
use crate::library::worker::Task;
use crate::sevenz::{Method, write as pack_7z};

const FORMATS: [&str; 2] = ["zip", "7z"];
const CORE: &str = "genesis_plus_gx";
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
}

/// The library with a core and a BIOS that are only files: nothing is loaded here.
fn rig() -> Rig {
    let mut h = harness(false);
    let dirs = h.ui.dirs.clone();
    let info = dirs.cores.join("info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(
        info.join(format!("{CORE}_libretro.info")),
        "display_name = \"GPGX\"\nsupported_extensions = \"md|bin|cue|iso|chd|m3u\"\n",
    )
    .unwrap();
    std::fs::write(core_file(&dirs), b"not loaded").unwrap();
    std::fs::write(dirs.system.join("bios_CD_J.bin"), b"not a BIOS").unwrap();
    h.ui = LibraryUi::open(dirs, h.ui.config.clone(), false);
    let mut rig = Rig {
        h,
        launched: Vec::new(),
        drawn: String::new(),
        places: Vec::new(),
    };
    rig.frame(Vec::new());
    rig
}

fn core_file(dirs: &DataDirs) -> PathBuf {
    let name = format!("{CORE}_libretro{}", std::env::consts::DLL_SUFFIX);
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
                egui::vec2(1280.0, 720.0),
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

    /// Folders of extracted CDs.
    fn extracted(&self) -> Vec<PathBuf> {
        let discs = self.h.ui.dirs.cache_dir().join("archived.discs");
        let items = std::fs::read_dir(discs).into_iter().flatten().flatten();
        items.map(|i| i.path()).filter(|p| p.is_dir()).collect()
    }

    fn message(&self) -> &str {
        match &self.h.ui.dialog {
            Some(Dialog::Message(m)) => m,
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
            r.drawn.contains(crate::library::text::PREPARE_READING)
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
        r.play();
        let deadline = Instant::now() + Duration::from_secs(60);
        while r.launched.is_empty() {
            assert!(Instant::now() < deadline, "never launched\n{}", r.drawn);
            assert!(!r.drawn.contains(QUESTION), "{}", r.drawn);
            r.frame(Vec::new());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(cd_of(&r.launched[0]).1, cue);

        // No longer in the cache: asked again, then back at the same place.
        r.launched.clear();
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
        message.contains(crate::library::text::PREPARE_DURING_TIDY),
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
            (Some(b"not an archive"), format!("« Dune » : {name} : ")),
            (None, format!("« Dune » : {name} : ")),
            (
                Some(&two),
                "« Dune » : Plusieurs CD dans l'archive : décompressez-la, ou convertissez chaque CD en CHD."
                    .to_owned(),
            ),
            (
                Some(&cartridge),
                format!("« Dune » : {}", crate::LaunchRefusal::ArchivedDisc.message()),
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
            format!("« Dune » : {name} : le fichier .cue cite « gone.bin », absent de l'archive.")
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
    let core = core_file(&r.h.ui.dirs);
    std::fs::remove_file(&core).unwrap();
    r.add("Dune.7z", &pack_cd("7z", "Dune", &track(4704)));
    let searches = count_searches(&mut r);
    r.play_until_asked();
    r.key(Key::Enter);
    r.until("the offer", |r| {
        matches!(r.h.ui.dialog, Some(Dialog::Install { .. }))
    });
    // « Installer », without the network.
    r.h.ui.dialog = None;
    let id = CoreId::new(CORE).unwrap();
    let game = r.h.ui.selected_game().unwrap().id;
    r.h.ui.awaiting_core = Some((id.clone(), game));
    std::fs::write(&core, b"not loaded").unwrap();
    r.h.ui.cores.push_completed(id, true);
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
            std::fs::copy(core, core_file(&dirs)).unwrap();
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
            let mut app = build(launch, None);
            assert_eq!(app.emulator().game_name(), "Dune");
            assert_eq!(app.emulator().content_name(), Some("disc"));
        }
    }
}
