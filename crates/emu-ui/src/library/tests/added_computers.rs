//! A game of a computer or of a cartridge machine added by the user (design v8.6 section 5), from the grid to the core.
//! The mock core takes its behavior from the environment: each test runs itself again in a child process.

use emu_library::{CustomSystemDraft, DefinitionOrigin};
use emu_runtime::{NullInput, NullSink, RuntimeError};

use super::e2e::{build, mock_core, options};
use super::*;
use crate::LaunchOptions;
use crate::app::App;
use crate::test_archive::write_7z;

pub(super) const CORE: &str = "acme_core";
pub(super) const MACHINE: &str = "acme";
/// The mock core appends it to every file it is given.
const WRITTEN: &[u8] = b"mock-wrote\n";

/// What the core announces; `also`: other variables of the mock core.
fn in_child(test: &str, extensions: &str, also: &[(&str, &str)]) -> bool {
    let mut envs = vec![
        ("MOCK_EXTENSIONS", extensions),
        ("MOCK_WRITE_CONTENT", "1"),
        ("MOCK_WRITE_ENTRIES", "1"),
    ];
    envs.extend(also);
    super::in_child(module_path!(), test, &envs)
}

pub(super) struct Table {
    pub(super) h: Harness,
    pub(super) dirs: DataDirs,
}

/// The machine, examined and known to work. `info`: lines of the `.info` of its core.
pub(super) fn table(extensions: &[&str], computer: bool, info: &str) -> Table {
    let mut h = harness(false);
    let root = std::fs::canonicalize(&h.ui.dirs.root).unwrap();
    let dirs = DataDirs::under(&root);
    let core = format!("{CORE}_libretro{}", std::env::consts::DLL_SUFFIX);
    std::fs::copy(
        mock_core::build(mock_core::Variant::NeedFullpath),
        dirs.cores.join(core),
    )
    .unwrap();
    let mut config = h.ui.config.clone();
    config.custom_systems.content_accepted.insert(CORE.into());
    let known = format!("{CORE}@{MACHINE}");
    config.custom_systems.works_for_me.insert(known);
    h.ui = LibraryUi::open(dirs.clone(), config, false);
    let mut t = Table { h, dirs };
    t.define(extensions, computer);
    t.info(info);
    t
}

impl Table {
    pub(super) fn define(&mut self, extensions: &[&str], computer: bool) {
        let draft = CustomSystemDraft {
            id: MACHINE.into(),
            name: "Acme".into(),
            database: None,
            extensions: extensions.iter().map(|e| (*e).to_owned()).collect(),
            dats: Vec::new(),
            screenscraper: None,
            igdb: None,
            cores: vec![CORE.into()],
            ignored_firmware: Vec::new(),
            computer,
            origin: DefinitionOrigin {
                core: CORE.into(),
                info_name: None,
                created_by: "8.6.0".into(),
                created_unix: 1_764_028_800,
            },
        };
        let folder = &self.dirs.custom_systems;
        std::fs::create_dir_all(folder).unwrap();
        let _ = std::fs::remove_file(folder.join(format!("{MACHINE}.toml")));
        let official = emu_library::Catalog::official();
        emu_library::write_custom(folder, &draft, &official).unwrap();
        let load = crate::publish_catalog(&self.dirs);
        assert!(load.problems.is_empty(), "{:?}", load.problems);
    }

    pub(super) fn info(&mut self, lines: &str) {
        let folder = self.dirs.cores.join("info");
        std::fs::create_dir_all(&folder).unwrap();
        let text = format!("display_name = \"Acme\"\n{lines}\n");
        std::fs::write(folder.join(format!("{CORE}_libretro.info")), text).unwrap();
        self.h.ui = LibraryUi::open(self.dirs.clone(), self.h.ui.config.clone(), false);
        self.h.frame(Vec::new());
    }

    /// `roms/acme/<file>`.
    pub(super) fn put(&self, file: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dirs.root.join("roms").join(MACHINE).join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// `Game.zip` or `Game.7z`, each file holding its own name.
    fn archive(&self, kind: &str, names: &[&str]) -> PathBuf {
        let path = self.put(&format!("Game.{kind}"), b"");
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, n.as_bytes())).collect();
        if kind == "7z" {
            write_7z(&path, &files);
        } else {
            use std::io::Write as _;
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            for (name, data) in files {
                let options = zip::write::SimpleFileOptions::default();
                zip.start_file(name, options).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap();
        }
        path
    }

    fn clear(&self) {
        std::fs::remove_dir_all(self.dirs.root.join("roms").join(MACHINE)).unwrap();
        let _ = std::fs::remove_dir_all(self.dirs.saves.join(CORE));
    }

    /// Every file of the machine, with what it holds.
    pub(super) fn originals(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let folder = self.dirs.root.join("roms").join(MACHINE);
        let mut files: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|f| f.unwrap().path())
            .map(|p| (p.clone(), std::fs::read(p).unwrap()))
            .collect();
        files.sort();
        files
    }

    /// The only game of the machine, or its playlist, selected.
    pub(super) fn scan(&mut self) -> Game {
        let options = ScanOptions {
            roots: vec![self.dirs.root.join("roms")],
            ..ScanOptions::default()
        };
        let db = self.h.ui.db.as_mut().unwrap();
        db.scan(&options, &AtomicBool::new(false), &mut |_| {})
            .unwrap();
        self.h.ui.reload_games();
        let games = self.h.ui.games.iter().filter(|g| g.system == MACHINE);
        let mut games: Vec<_> = games.cloned().collect();
        if games.iter().any(|g| crate::content::is_m3u(&g.path)) {
            games.retain(|g| crate::content::is_m3u(&g.path));
        }
        let [game] = &games[..] else {
            panic!("one game expected: {:?}", self.h.ui.games);
        };
        self.h.ui.refilter(Some(game.id));
        game.clone()
    }

    /// Enter on the game, until it is launched or something is asked.
    pub(super) fn play(&mut self) -> Option<Launched> {
        self.h.ui.dialog = None;
        self.h.ui.game_over(None, None);
        self.h.ui.focus = Some(Focus::Grid);
        self.h.frame(Vec::new());
        let events = self.h.key(Key::Enter);
        self.go_on(events)
    }

    /// Frames until a launch, a dialog or a question.
    pub(super) fn go_on(&mut self, mut events: Vec<LibraryEvent>) -> Option<Launched> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            if let Some(event) = events.pop() {
                assert!(events.is_empty(), "one launch");
                return Some(match event {
                    LibraryEvent::Launch(request) => (*request, None),
                    LibraryEvent::LaunchPrepared(request, game) => (*request, Some(*game)),
                    LibraryEvent::Quit => panic!("only launches"),
                });
            }
            let working = self.h.ui.preparing() || self.h.ui.custom_trying();
            if (!working || self.h.ui.asking_unprotected()) && self.h.ui.events.is_empty() {
                // The first frame of a window only measures it.
                self.h.frame(Vec::new());
                return None;
            }
            assert!(std::time::Instant::now() < deadline, "never over");
            std::thread::sleep(std::time::Duration::from_millis(5));
            events = self.h.frame(Vec::new());
        }
    }

    /// As the host does.
    pub(super) fn options(&self, request: &LaunchRequest) -> LaunchOptions {
        LaunchOptions {
            content: request.content.clone(),
            computer: request.computer,
            game_system: request.system.clone(),
            region: request.region,
            spec: request.spec.clone(),
            first_disk: request.first_disk.clone(),
            ..options(&self.dirs, &request.core_path, Path::new(""))
        }
    }

    fn start(&self, launched: Launched) -> App {
        build(self.options(&launched.0), launched.1)
    }

    /// Played for a few frames, long enough for the core to write everywhere it can.
    pub(super) fn session(&mut self) -> App {
        let launched = self.play().expect("launched");
        let mut app = self.start(launched);
        for _ in 0..3 {
            let emulator = app.emulator();
            emulator.run_frame(&mut NullInput, &mut NullSink).unwrap();
        }
        app
    }

    /// The files of `<saves>/<core>/Game.disks` that the core wrote to.
    pub(super) fn written_copies(&self) -> Vec<(String, usize)> {
        let folder = self.dirs.saves.join(CORE).join("Game.disks");
        let mut found: Vec<(String, usize)> = files_under(&folder)
            .into_iter()
            .map(|p| {
                let bytes = std::fs::read(&p).unwrap();
                let times = bytes.windows(WRITTEN.len()).filter(|w| *w == WRITTEN);
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                (name, times.count())
            })
            .filter(|(name, times)| *times > 0 && !name.ends_with(".m3u"))
            .collect();
        found.sort();
        found
    }

    fn asks_which_disk(&self) -> Option<&[String]> {
        match &self.h.ui.dialog {
            Some(Dialog::Custom(CustomDialog::Disc { names, .. })) => Some(names),
            _ => None,
        }
    }

    /// The question about a core never tried, and whether its game can be tried.
    fn asks_to_try(&self) -> Option<bool> {
        match &self.h.ui.dialog {
            Some(Dialog::Custom(CustomDialog::Untested { tried, .. })) => Some(tried.is_ok()),
            _ => None,
        }
    }

    /// The game does not start, as the host does; `true`: a question replaces the error.
    fn asks_instead_of(&mut self, launched: Launched) -> bool {
        let (request, prepared) = launched;
        let error = App::build(self.options(&request), prepared, true).err();
        let error = error.expect("the game started");
        let asked = self.h.ui.ask_unprotected_after(&request, &error)
            || self.h.ui.ask_disc_after(&request, &error);
        // The first frame of a window only measures it.
        self.h.frame(Vec::new());
        self.h.frame(Vec::new());
        asked
    }

    /// The button `n` of the question about the disk, from 0.
    fn choose(&mut self, n: usize) -> Option<Launched> {
        for _ in 0..n {
            self.h.key(Key::ArrowDown);
        }
        let events = self.h.key(Key::Enter);
        self.go_on(events)
    }

    /// What is in the image the core is started with.
    fn starts_on(&mut self, launched: Launched) -> String {
        let mut app = self.start(launched);
        let bytes = std::fs::read(started_on(&mut app)).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        text.replace("mock-wrote\n", "")
    }

    fn never_tried(&mut self) {
        self.h.ui.config.custom_systems.works_for_me.clear();
    }

    fn shows(&mut self, text: &str) -> bool {
        self.h.drawn().contains(text)
    }
}

/// Puts the files of a game.
type Put<'a> = &'a dyn Fn(&Table);
type Launched = (LaunchRequest, Option<crate::PreparedGame>);

pub(super) fn files_under(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for path in entries.map(|e| e.unwrap().path()) {
        if path.is_dir() {
            files.extend(files_under(&path));
        } else {
            files.push(path);
        }
    }
    files
}

/// What the core was started with.
fn started_on(app: &mut App) -> PathBuf {
    app.emulator().prepared_media().unwrap().content.clone()
}

/// Not `eprintln!`, which the test harness keeps for itself when the test passes.
fn skipped(test: &str, why: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "SKIPPED {test}: {why}");
}

#[test]
fn a_disk_of_an_added_machine_is_never_handed_over() {
    if !in_child(
        "a_disk_of_an_added_machine_is_never_handed_over",
        "dsk",
        &[],
    ) {
        return;
    }
    let mut t = table(&["dsk"], false, "supported_extensions = \"dsk\"");
    t.put("Game.dsk", b"disk");
    t.scan();
    let before = t.originals();
    drop(t.session());
    assert_eq!(t.originals(), before);
    assert_eq!(t.written_copies(), [("Game.dsk".to_owned(), 1)]);
}

const READS_M3U: &str = "supported_extensions = \"dsk|hdf|m3u\"";
const CHANGES_NOTHING: &str = "supported_extensions = \"dsk\"";
const TWO: [&str; 2] = ["Game (Disk 1).dsk", "Game (Disk 2).dsk"];

#[test]
fn a_computer_only_ever_writes_on_its_working_copies() {
    let test = "a_computer_only_ever_writes_on_its_working_copies";
    if !in_child(test, "dsk|hdf|m3u", &[]) {
        return;
    }
    let mut t = table(&["dsk", "hdf"], true, READS_M3U);
    let absolute = t.dirs.root.join("roms").join(MACHINE).join(TWO[1]);
    let list = format!("{}\n{}\n", TWO[0], absolute.display());
    let forms: [(&str, Put<'_>); 6] = [
        ("one disk", &|t| drop(t.put("Game.dsk", b"disk"))),
        ("a hard disk", &|t| drop(t.put("Game.hdf", b"disk"))),
        ("a .zip", &|t| drop(t.archive("zip", &TWO))),
        ("a .7z", &|t| drop(t.archive("7z", &TWO))),
        ("two files", &|t| {
            t.put(TWO[0], b"one");
            t.put(TWO[1], b"two");
        }),
        ("a playlist", &|t| {
            t.put(TWO[0], b"one");
            t.put(TWO[1], b"two");
            t.put("Game.m3u", list.as_bytes());
        }),
    ];
    for (form, put) in forms {
        put(&t);
        t.scan();
        let before = t.originals();
        drop(t.session());
        let first = t.written_copies();
        assert!(!first.is_empty(), "{form}");
        drop(t.session());
        let second = t.written_copies();
        assert_eq!(first.len(), second.len(), "{form}");
        assert!(second > first, "{form}: not resumed: {first:?} {second:?}");
        assert_eq!(t.originals(), before, "{form}");
        t.clear();
    }
}

/// « Cette machine est un ordinateur » ticked, then unticked.
#[test]
fn a_machine_that_is_no_longer_a_computer_keeps_its_copy() {
    let test = "a_machine_that_is_no_longer_a_computer_keeps_its_copy";
    if !in_child(test, "dsk|m3u", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, READS_M3U);
    t.put("Game.dsk", b"disk");
    t.scan();
    let before = t.originals();
    for (computer, times) in [(true, 1), (false, 2), (true, 3)] {
        t.define(&["dsk"], computer);
        t.info(READS_M3U);
        t.scan();
        drop(t.session());
        let copies = t.written_copies();
        assert_eq!(copies, [("Game.dsk".to_owned(), times)], "{computer}");
    }
    assert_eq!(t.originals(), before);
}

#[test]
fn a_cartridge_is_a_copy_even_beside_a_text_in_its_archive() {
    let test = "a_cartridge_is_a_copy_even_beside_a_text_in_its_archive";
    if !in_child(test, "lnx|pce", &[]) {
        return;
    }
    let mut t = table(&["lnx", "pce"], false, "supported_extensions = \"lnx|pce\"");
    for kind in ["zip", "7z"] {
        for game in ["Game.lnx", "Game.pce"] {
            t.archive(kind, &[game, "readme.txt"]);
            t.scan();
            let before = t.originals();
            let launched = t.play().expect("launched");
            let mut app = t.start(launched);
            assert_eq!(app.emulator().prepared_media(), None, "not a set of disks");
            drop(app);
            assert_eq!(t.written_copies(), [(game.to_owned(), 1)], "{kind}");
            assert_eq!(t.originals(), before, "{kind} {game}");
            t.clear();
        }
    }
}

#[test]
fn a_core_that_changes_no_disk_is_started_on_the_one_that_was_chosen() {
    let test = "a_core_that_changes_no_disk_is_started_on_the_one_that_was_chosen";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, CHANGES_NOTHING);
    for form in ["zip", "7z", "m3u"] {
        if form == "m3u" {
            for name in TWO {
                t.put(name, name.as_bytes());
            }
            t.put("Game.m3u", TWO.join("\n").as_bytes());
        } else {
            t.archive(form, &TWO);
        }
        t.scan();
        let before = t.originals();
        assert!(t.play().is_none(), "{form}: asked first");
        assert_eq!(t.asks_which_disk().expect(form), TWO, "{form}");
        assert!(t.shows(crate::ui::text::WHICH_DISK.get(Lang::Fr)));
        t.h.key(Key::ArrowDown);
        let events = t.h.key(Key::Enter);
        let launched = t.go_on(events).expect("launched");
        let chosen = crate::FirstDisk {
            index: 1,
            name: Some(TWO[1].to_owned()),
        };
        assert_eq!(launched.0.first_disk, Some(chosen), "{form}");
        let mut app = t.start(launched);
        let bytes = std::fs::read(started_on(&mut app)).unwrap();
        assert!(bytes.starts_with(TWO[1].as_bytes()), "{form}");
        drop(app);
        assert_eq!(t.originals(), before, "{form}");
        t.clear();
    }
}

/// The definition decides what is a disk of the machine, not the core: the tile and the launch agree.
#[test]
fn the_file_launched_is_the_one_of_the_tile() {
    let test = "the_file_launched_is_the_one_of_the_tile";
    if !in_child(test, "tap|trd", &[]) {
        return;
    }
    let mut t = table(&["tap"], true, "supported_extensions = \"tap|trd\"");
    for kind in ["zip", "7z"] {
        t.archive(kind, &["Bonus.trd", "Game.tap"]);
        let game = t.scan();
        assert_eq!(game.title, "Game", "{kind}");
        let mut app = t.session();
        assert_eq!(started_on(&mut app).file_name().unwrap(), "Game.tap");
        assert_eq!(app.emulator().prepared_media().unwrap().images.len(), 1);
        drop(app);
        t.clear();
    }
}

#[test]
fn the_disks_menu_changes_the_disks_of_an_added_computer() {
    let test = "the_disks_menu_changes_the_disks_of_an_added_computer";
    if !in_child(
        test,
        "dsk",
        &[("MOCK_DISK", "ext"), ("MOCK_DISK_REPLACE_CLOSED", "1")],
    ) {
        return;
    }
    let info = "supported_extensions = \"dsk\"\ndisk_control = \"true\"";
    let mut t = table(&["dsk"], true, info);
    for name in TWO {
        t.put(name, name.as_bytes());
    }
    // The core takes no playlist: it gets its disks, under its name.
    for playlist in [false, true] {
        if playlist {
            t.put("Quest.m3u", TWO.join("\n").as_bytes());
        }
        t.scan();
        let before = t.originals();
        let mut app = t.session();
        let folder = app.emulator().work_dir().unwrap().to_owned();
        let name = if playlist {
            "Quest.disks"
        } else {
            "Game.disks"
        };
        assert_eq!(folder.file_name().unwrap(), name);
        let mut disks = app.emulator().disks().expect("a drive");
        assert_eq!(disks.slots().len(), 2);
        assert_eq!(disks.insert_next().unwrap(), 1);
        drop(app);
        assert_eq!(t.originals(), before);
    }
}

#[test]
fn a_playlist_of_too_many_disks_is_refused_whole() {
    let test = "a_playlist_of_too_many_disks_is_refused_whole";
    if !in_child(test, "dsk|m3u", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, READS_M3U);
    // The scan refuses a playlist of 33 files itself: here the archives hold too much.
    for (n, archive) in ["A.zip", "B.7z"].into_iter().enumerate() {
        let names: Vec<String> = (0..17).map(|i| format!("Side {n}-{i}.dsk")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let kind = archive.rsplit('.').next().unwrap();
        std::fs::rename(t.archive(kind, &names), t.put(archive, b"")).unwrap();
    }
    t.put("Game.m3u", b"A.zip\nB.7z\n");
    t.scan();
    let before = t.originals();
    assert!(t.play().is_none());
    let why = crate::ui::text::too_many_disks(34);
    assert!(t.shows(why.shown(Lang::Fr)));
    assert_eq!(t.written_copies(), []);
    assert_eq!(t.originals(), before);
}

/// The folder of the saves cannot be written: a cartridge may still be played, without anything kept.
#[test]
fn an_unprotected_copy_is_asked_about_at_the_load() {
    use std::os::unix::fs::PermissionsExt as _;

    let test = "an_unprotected_copy_is_asked_about_at_the_load";
    let probe = tempfile::tempdir().unwrap();
    std::fs::set_permissions(probe.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(probe.path().join("probe"), b"").is_ok() {
        return skipped(test, "running as root, permissions do not apply");
    }
    if !in_child(test, "dsk|m3u", &[]) {
        return;
    }
    let mut t = table(&["dsk"], false, READS_M3U);
    t.put("Game.dsk", b"disk");
    let before = t.originals();
    let saves = t.dirs.saves.join(CORE);
    std::fs::create_dir_all(&saves).unwrap();
    let rights = |mode| std::fs::Permissions::from_mode(mode);
    std::fs::set_permissions(&saves, rights(0o555)).unwrap();
    for computer in [true, false] {
        t.define(&["dsk"], computer);
        t.info(READS_M3U);
        t.scan();
        let (request, _) = t.play().expect("launched");
        let error = App::build(t.options(&request), None, true).err();
        let error = error.expect("no copy, no game");
        let asked = t.h.ui.ask_unprotected_after(&request, &error);
        assert_eq!(asked, !computer, "{error}");
        assert_eq!(t.originals(), before);
        if !asked {
            continue;
        }
        t.h.frame(Vec::new());
        t.h.frame(Vec::new());
        assert!(t.h.ui.asking_unprotected());
        assert!(t.shows(&crate::ui::text::unprotected_game(Lang::Fr, &request.title)));
        t.h.key(Key::ArrowLeft);
        let events = t.h.key(Key::Enter);
        let (request, game) = t.go_on(events).expect("launched");
        assert!(game.is_some(), "prepared for a temporary copy");
        drop(t.start((request, game)));
        assert_eq!(t.originals(), before);
    }
    std::fs::set_permissions(&saves, rights(0o755)).unwrap();
    assert_eq!(t.written_copies(), []);
}

#[test]
fn a_game_engine_reads_the_files_of_the_player_and_says_so_once() {
    let test = "a_game_engine_reads_the_files_of_the_player_and_says_so_once";
    if !in_child(test, "wad", &[]) {
        return;
    }
    let engine = "supported_extensions = \"wad\"\ncategories = \"Game engine\"";
    let mut t = table(&["wad"], false, engine);
    let wad = t.put("Game.wad", b"wad");
    t.scan();
    t.never_tried();
    assert!(t.play().is_none());
    assert_eq!(t.asks_to_try(), Some(false));
    assert!(t.shows(crate::ui::text::ENGINE_IN_PLACE.get(Lang::Fr)));
    let known = format!("{CORE}@{MACHINE}");
    t.h.ui.config.custom_systems.works_for_me.insert(known);
    let launched = t.play().expect("no question the second time");
    assert_eq!(launched.0.warnings, Vec::<Message>::new());
    drop(t.start(launched));
    assert_ne!(std::fs::read(&wad).unwrap(), b"wad", "read in place");

    // The same files, for a computer: the category of its core changes nothing.
    std::fs::write(&wad, b"wad").unwrap();
    t.define(&["wad"], true);
    t.info(engine);
    t.scan();
    t.never_tried();
    assert!(t.play().is_none());
    assert_eq!(t.asks_to_try(), Some(true));
    assert!(!t.shows(crate::ui::text::ENGINE_IN_PLACE.get(Lang::Fr)));
    let known = format!("{CORE}@{MACHINE}");
    t.h.ui.config.custom_systems.works_for_me.insert(known);
    drop(t.session());
    assert_eq!(std::fs::read(&wad).unwrap(), b"wad");
}

/// Set in the child that a dry run starts.
const TRY: &str = "EMU_UI_TEST_COMPUTER_TRY";

/// The process of the dry run: this test binary instead of `emu-rust --dry-run-child`.
#[test]
fn child_of_a_dry_run() {
    if std::env::var_os(TRY).is_some() {
        let request = PathBuf::from(std::env::args_os().next_back().unwrap());
        assert_eq!(crate::dry_run_child_main(&request), 0);
    }
}

fn dry_run_command() -> crate::DryRunCommand {
    let module = module_path!().split_once("::").unwrap().1;
    let test = format!("{module}::child_of_a_dry_run");
    crate::DryRunCommand {
        program: std::env::current_exe().unwrap(),
        args: ["--exact", &test, "--test-threads=1"]
            .map(std::ffi::OsString::from)
            .to_vec(),
        env: vec![(TRY.into(), "1".into())],
    }
}

#[test]
fn a_try_writes_neither_on_the_disks_nor_on_their_copies() {
    let test = "a_try_writes_neither_on_the_disks_nor_on_their_copies";
    if !in_child(test, "dsk|m3u", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, READS_M3U);
    let folder = t.dirs.root.join("roms").join(MACHINE);
    let list: String = TWO
        .map(|n| format!("{}\n", folder.join(n).display()))
        .concat();
    for form in ["zip", "7z", "m3u", "dsk"] {
        match form {
            "dsk" => drop(t.put("Game.dsk", b"disk")),
            "m3u" => {
                t.put(TWO[0], b"one");
                t.put(TWO[1], b"two");
                t.put("Game.m3u", list.as_bytes());
            }
            kind => drop(t.archive(kind, &TWO)),
        }
        t.scan();
        // Copies of a game already played.
        drop(t.session());
        let (before, copies) = (t.originals(), t.written_copies());
        t.never_tried();
        t.h.ui.custom.command = Some(dry_run_command());
        assert!(t.play().is_none(), "{form}");
        assert_eq!(t.asks_to_try(), Some(true), "{form}");
        let ctx = t.h.ctx.clone();
        t.h.ui.resolve_custom(custom_launch::Pick::Primary, &ctx);
        let events = t.h.frame(Vec::new());
        let (request, _) = t.go_on(events).expect("tried, then launched");
        // Not only launched: tried.
        assert_eq!(request.warnings, Vec::<Message>::new(), "{form}");
        assert_eq!(t.originals(), before, "{form}");
        assert_eq!(t.written_copies(), copies, "{form}");
        let known = format!("{CORE}@{MACHINE}");
        t.h.ui.config.custom_systems.works_for_me.insert(known);
        t.clear();
    }
}

#[test]
fn a_try_is_given_up_or_left_out_without_touching_the_disks() {
    let test = "a_try_is_given_up_or_left_out_without_touching_the_disks";
    if !in_child(test, "dsk|m3u", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, READS_M3U);
    t.put("Game.dsk", b"disk");
    t.scan();
    t.never_tried();
    let before = t.originals();
    let mut command = dry_run_command();
    command.env.push(("MOCK_HANG_AT_FRAME".into(), "0".into()));
    t.h.ui.custom.command = Some(command);
    let ctx = t.h.ctx.clone();
    assert!(t.play().is_none());
    t.h.ui.resolve_custom(custom_launch::Pick::Primary, &ctx);
    t.h.frame(Vec::new());
    assert!(t.h.ui.custom_trying());
    std::thread::sleep(std::time::Duration::from_millis(300));
    let events = t.h.key(Key::Escape);
    assert!(t.go_on(events).is_none(), "given up: no launch");
    assert_eq!(t.originals(), before);

    let disk = t.put("Game.dsk", b"disk");
    let file = std::fs::File::options().write(true).open(disk).unwrap();
    file.set_len(crate::dry_run::MAX_DISKS_COPY_BYTES + 1)
        .unwrap();
    t.scan();
    assert!(t.play().is_none());
    assert_eq!(t.asks_to_try(), Some(true));
    t.h.ui.resolve_custom(custom_launch::Pick::Primary, &ctx);
    let events = t.h.frame(Vec::new());
    let (request, _) = t.go_on(events).expect("launched without a try");
    let why = text::custom_not_tried(Lang::Fr, text::NOT_TRIED_TOO_BIG);
    assert_eq!(request.warnings.len(), 1);
    assert_eq!(request.warnings[0].shown(Lang::Fr), why);
}

/// `--core` with one that emu-rust knows nothing about.
#[test]
fn an_unknown_core_of_the_command_line_never_writes_on_the_files() {
    let test = "an_unknown_core_of_the_command_line_never_writes_on_the_files";
    if !in_child(test, "sfc|dsk|wad", &[]) {
        return;
    }
    let mut t = table(&["dsk"], false, "supported_extensions = \"sfc|dsk|wad\"");
    let core = t
        .dirs
        .cores
        .join(format!("{CORE}_libretro{}", std::env::consts::DLL_SUFFIX));
    let (a, b) = (t.put("A.sfc", b"a"), t.put("B.sfc", b"b"));
    let (disk, wad) = (t.put("C.dsk", b"c"), t.put("D.wad", b"d"));
    let before = t.originals();
    let start = |t: &Table, files: &[&PathBuf]| {
        let content = GameContent::Files(files.iter().map(|f| (*f).clone()).collect());
        let options = LaunchOptions {
            content,
            ..options(&t.dirs, &core, Path::new(""))
        };
        let info = crate::launch_prepare::launch_info(&options);
        let input = crate::launch_prepare::ContentInput {
            info: info.as_ref(),
            ..(&options).into()
        };
        let resolved = crate::launch_prepare::resolve_launch(&input).unwrap();
        let mut app = build(options, None);
        let emulator = app.emulator();
        emulator.run_frame(&mut NullInput, &mut NullSink).unwrap();
        resolved
            .launch_warning
            .map(|w| w.shown(Lang::Fr).to_owned())
    };
    for files in [&[&a][..], &[&a, &b], &[&disk]] {
        assert_eq!(start(&t, files), None);
        assert_eq!(t.originals(), before, "{files:?}");
    }
    // What is beside the file of a game engine is part of the game.
    t.info("supported_extensions = \"wad\"\ncategories = \"Game engine\"");
    let said = start(&t, &[&wad]);
    let warning = crate::ui::text::ENGINE_IN_PLACE.get(Lang::Fr);
    assert_eq!(said.as_deref(), Some(warning));
    assert_ne!(std::fs::read(&wad).unwrap(), b"d");
}

/// The `.info` says less than the core accepts: the question first counts without the `.fdi`.
#[test]
fn the_disk_started_is_the_one_whose_name_was_chosen() {
    let test = "the_disk_started_is_the_one_whose_name_was_chosen";
    if !in_child(test, "fdi|dsk", &[]) {
        return;
    }
    let mut t = table(&["fdi", "dsk"], true, CHANGES_NOTHING);
    t.archive("zip", &["A.fdi", "B.dsk", "C.dsk"]);
    t.scan();
    assert!(t.play().is_none());
    assert_eq!(t.asks_which_disk().unwrap(), ["B.dsk", "C.dsk"]);
    let launched = t.choose(0).expect("launched");
    assert!(t.asks_instead_of(launched), "A.fdi was started");
    assert_eq!(t.asks_which_disk().unwrap(), ["A.fdi", "B.dsk", "C.dsk"]);
    assert!(t.shows(disc_text::DISKS_CHANGED.get(Lang::Fr)));
    let launched = t.choose(1).expect("launched");
    assert_eq!(t.starts_on(launched), "B.dsk");
    t.clear();

    // Only one disk by the `.info`: nothing is asked first.
    for list in [false, true] {
        let archive = t.archive("zip", &["A.fdi", "B.dsk"]);
        if list {
            std::fs::rename(archive, t.put("Disks.zip", b"")).unwrap();
            t.put("Game.m3u", b"Disks.zip\n");
        }
        t.scan();
        let launched = t.play().expect("launched");
        assert!(t.asks_instead_of(launched), "{list}");
        assert_eq!(t.asks_which_disk().unwrap(), ["A.fdi", "B.dsk"]);
        let launched = t.choose(1).expect("launched");
        assert_eq!(t.starts_on(launched), "B.dsk");
        t.clear();
    }
}

/// Between the question and the launch, then before « Réinitialiser ».
#[test]
fn an_archive_replaced_since_the_question_is_asked_about_again() {
    let test = "an_archive_replaced_since_the_question_is_asked_about_again";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, CHANGES_NOTHING);
    for kind in ["zip", "7z"] {
        t.archive(kind, &TWO);
        t.scan();
        assert!(t.play().is_none());
        t.archive(kind, &["Another.dsk", TWO[0], TWO[1]]);
        if let Some(launched) = t.choose(1) {
            assert!(t.asks_instead_of(launched), "{kind}: another disk");
        }
        let names = t.asks_which_disk().expect("asked again");
        assert_eq!(names, ["Another.dsk", TWO[0], TWO[1]], "{kind}");
        let launched = t.choose(2).expect("launched");
        let request = launched.0.clone();
        assert_eq!(t.starts_on(launched), TWO[1], "{kind}");

        t.archive(kind, &["Again.dsk", "Another.dsk", TWO[0], TWO[1]]);
        t.h.ui.restart(request);
        let events = t.h.frame(Vec::new());
        if let Some(launched) = t.go_on(events) {
            assert!(t.asks_instead_of(launched), "{kind}: another disk");
        }
        assert_eq!(t.asks_which_disk().expect("asked again").len(), 4);
        t.clear();
    }
}

/// The game does not start with all its disks: one is asked for, and starts.
fn one_disk_after_a_refusal(kind: &str, info: &str) {
    let mut t = table(&["dsk"], true, info);
    t.archive(kind, &TWO);
    t.scan();
    let launched = t.play().expect("launched");
    assert!(t.asks_instead_of(launched));
    assert_eq!(t.asks_which_disk().unwrap(), TWO);
    assert!(t.shows(disc_text::NOT_STARTED_WITH_ALL_DISKS.get(Lang::Fr)));
    let launched = t.choose(1).expect("launched");
    assert_eq!(t.starts_on(launched), TWO[1]);
}

const CHANGES_DISKS: &str = "supported_extensions = \"dsk\"\ndisk_control = \"true\"";

#[test]
fn a_core_without_the_drive_its_info_promises_starts_on_one_disk() {
    let test = "a_core_without_the_drive_its_info_promises_starts_on_one_disk";
    if in_child(test, "dsk", &[]) {
        one_disk_after_a_refusal("zip", CHANGES_DISKS);
    }
}

#[test]
fn a_core_that_wants_its_drive_open_starts_on_one_disk() {
    let test = "a_core_that_wants_its_drive_open_starts_on_one_disk";
    if in_child(test, "dsk", &[("MOCK_DISK", "ext")]) {
        one_disk_after_a_refusal("zip", CHANGES_DISKS);
    }
}

#[test]
fn a_core_that_refuses_the_playlist_starts_on_one_disk() {
    let test = "a_core_that_refuses_the_playlist_starts_on_one_disk";
    if in_child(test, "dsk", &[]) {
        one_disk_after_a_refusal("7z", READS_M3U);
    }
}

#[test]
fn a_second_failure_is_an_error_and_not_the_same_question() {
    let test = "a_second_failure_is_an_error_and_not_the_same_question";
    if !in_child(test, "dsk|m3u", &[("MOCK_ROTATION", "fail")]) {
        return;
    }
    let mut t = table(&["dsk"], true, READS_M3U);
    t.archive("zip", &TWO);
    t.scan();
    let launched = t.play().expect("launched");
    assert!(t.asks_instead_of(launched));
    let launched = t.choose(1).expect("launched");
    assert!(!t.asks_instead_of(launched));
    assert_eq!(t.asks_which_disk(), None);
}

/// Another disk would change nothing.
#[test]
fn no_disk_is_asked_for_when_the_disks_are_not_the_reason() {
    let test = "no_disk_is_asked_for_when_the_disks_are_not_the_reason";
    if !in_child(test, "dsk|m3u", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, READS_M3U);
    t.archive("zip", &TWO);
    t.scan();
    let (request, _) = t.play().expect("launched");
    for error in [
        RuntimeError::InvalidMediaSet("larger than 2147483648 bytes".into()),
        RuntimeError::NotEnoughSpace {
            path: "saves".into(),
            needed: 2,
            free: 1,
        },
        RuntimeError::DiskFull {
            path: "saves".into(),
        },
        RuntimeError::ContentTooLarge {
            path: "Game.zip".into(),
            size: 1 << 40,
        },
    ] {
        let error = crate::UiError::Runtime(error);
        assert!(!t.h.ui.ask_disc_after(&request, &error), "{error}");
    }
}

/// Nobody could be asked: the first one, and the player is told.
#[test]
fn the_first_disk_is_started_with_a_notice_when_nothing_was_chosen() {
    let test = "the_first_disk_is_started_with_a_notice_when_nothing_was_chosen";
    if !in_child(test, "dsk", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, CHANGES_NOTHING);
    t.archive("zip", &TWO);
    t.scan();
    assert!(t.play().is_none());
    let Some(Dialog::Custom(CustomDialog::Disc { request, .. })) = t.h.ui.dialog.take() else {
        panic!("asked first");
    };
    let options = t.options(&request);
    let info = crate::launch_prepare::launch_info(&options);
    let input = crate::launch_prepare::ContentInput {
        info: info.as_ref(),
        ..(&options).into()
    };
    let resolved = crate::launch_prepare::resolve_launch(&input).unwrap();
    let said = resolved.launch_warning.expect("said");
    let expected = crate::ui::text::FIRST_DISK_STARTED;
    assert_eq!(said.shown(Lang::Fr), expected.get(Lang::Fr));
    assert_eq!(t.starts_on((request, None)), TWO[0]);
}

/// An archive of the playlist is damaged once the question is there: the playlist alone would lead the core of the try to
/// the disks of the player.
#[test]
fn a_game_whose_disks_cannot_be_prepared_is_not_tried() {
    let test = "a_game_whose_disks_cannot_be_prepared_is_not_tried";
    if !in_child(test, "dsk|m3u", &[]) {
        return;
    }
    let mut t = table(&["dsk"], true, READS_M3U);
    let disk = t.put("One.dsk", b"one");
    let archive = t.archive("zip", &["Two.dsk"]);
    let list = format!("{}\n{}\n", disk.display(), archive.display());
    t.put("List.m3u", list.as_bytes());
    t.scan();
    t.never_tried();
    t.h.ui.custom.command = Some(dry_run_command());
    assert!(t.play().is_none());
    assert_eq!(t.asks_to_try(), Some(true));
    std::fs::write(&archive, b"damaged").unwrap();
    let before = t.originals();
    let ctx = t.h.ctx.clone();
    t.h.ui.resolve_custom(custom_launch::Pick::Primary, &ctx);
    let events = t.h.frame(Vec::new());
    assert!(t.go_on(events).is_none());
    assert_eq!(t.originals(), before);
}

/// On a real file system with little room: the folder of the locks of Debian and Ubuntu.
#[test]
fn a_game_that_does_not_fit_is_refused_and_nothing_is_written() {
    let test = "a_game_that_does_not_fit_is_refused_and_nothing_is_written";
    let free = |dir: &Path| {
        let out = std::process::Command::new("df")
            .arg("-Pk")
            .arg(dir)
            .output();
        let out = String::from_utf8(out.ok()?.stdout).ok()?;
        let kib: u64 = out
            .lines()
            .nth(1)?
            .split_whitespace()
            .nth(3)?
            .parse()
            .ok()?;
        Some(kib * 1024)
    };
    let small = Path::new("/run/lock");
    let place = tempfile::tempdir_in(small).ok();
    let (Some(place), Some(free)) = (place, free(small).filter(|f| *f < 64 << 20)) else {
        return skipped(test, "no small file system to write to");
    };
    if !in_child(test, "dsk|m3u", &[]) {
        return;
    }
    // Whatever another program frees there meanwhile.
    let size = free + (64 << 20);
    let mut t = table(&["dsk"], true, READS_M3U);
    t.dirs.saves = place.path().to_owned();
    let disk = t.put("Game.dsk", b"disk");
    let file = std::fs::File::options().write(true).open(&disk).unwrap();
    file.set_len(size).unwrap();
    t.scan();
    let (request, _) = t.play().expect("launched");
    let error = App::build(t.options(&request), None, true).err();
    let error = error.expect("no room, no game");
    let missing = matches!(
        &error,
        crate::UiError::Runtime(RuntimeError::NotEnoughSpace { .. })
    );
    assert!(missing, "{error}");
    assert!(!t.h.ui.ask_disc_after(&request, &error));
    let copied = files_under(place.path());
    let written: u64 = copied.iter().map(|f| f.metadata().unwrap().len()).sum();
    assert!(written < 4096, "{copied:?}");
    assert_eq!(std::fs::metadata(disk).unwrap().len(), size);
}

/// `--core` and a CD: what 8.5 gave the core is `content_spec`, in place.
#[test]
fn a_state_of_the_8_5_is_loaded_again_for_a_cd_of_the_command_line() {
    let test = "a_state_of_the_8_5_is_loaded_again_for_a_cd_of_the_command_line";
    if !super::in_child(module_path!(), test, &[("MOCK_EXTENSIONS", "cue")]) {
        return;
    }
    let t = table(&["dsk"], false, "supported_extensions = \"cue\"");
    let core = t
        .dirs
        .cores
        .join(format!("{CORE}_libretro{}", std::env::consts::DLL_SUFFIX));
    t.put("Game.bin", b"track");
    let cue = t.put("Game.cue", b"FILE \"Game.bin\" BINARY\n");
    let before = t.originals();
    let new = options(&t.dirs, &core, &cue);
    let prefs = cores_ui::preferences(&new.config.cores);
    let old = LaunchOptions {
        spec: Some(crate::content::content_spec(CORE, &new.content, &prefs)),
        ..new.clone()
    };
    let mut app = build(old, None);
    for _ in 0..5 {
        let emulator = app.emulator();
        emulator.run_frame(&mut NullInput, &mut NullSink).unwrap();
    }
    let path = app.emulator().save_state(1).unwrap();
    let state = app.emulator().serialize_state().unwrap();
    drop(app);

    let mut app = build(new, None);
    let emulator = app.emulator();
    assert_eq!(emulator.state_path(1).unwrap(), path);
    assert_ne!(emulator.serialize_state().unwrap(), state);
    emulator.load_state(1).unwrap();
    assert_eq!(emulator.serialize_state().unwrap(), state);
    drop(app);
    assert_eq!(t.originals(), before, "in place, and read only");
}
