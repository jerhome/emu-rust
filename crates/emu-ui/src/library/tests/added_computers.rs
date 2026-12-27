//! A game of a computer or of a cartridge machine added by the user (design v8.6 section 5), from the grid to the core.
//! The mock core takes its behavior from the environment: each test runs itself again in a child process.

use emu_library::{CustomSystemDraft, DefinitionOrigin};
use emu_runtime::{NullInput, NullSink};

use super::e2e::{build, mock_core, options};
use super::*;
use crate::LaunchOptions;
use crate::app::App;
use crate::test_archive::write_7z;

const CORE: &str = "acme_core";
const MACHINE: &str = "acme";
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

struct Table {
    h: Harness,
    dirs: DataDirs,
}

/// The machine, examined and known to work. `info`: lines of the `.info` of its core.
fn table(extensions: &[&str], computer: bool, info: &str) -> Table {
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
    fn define(&mut self, extensions: &[&str], computer: bool) {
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

    fn info(&mut self, lines: &str) {
        let folder = self.dirs.cores.join("info");
        std::fs::create_dir_all(&folder).unwrap();
        let text = format!("display_name = \"Acme\"\n{lines}\n");
        std::fs::write(folder.join(format!("{CORE}_libretro.info")), text).unwrap();
        self.h.ui = LibraryUi::open(self.dirs.clone(), self.h.ui.config.clone(), false);
        self.h.frame(Vec::new());
    }

    /// `roms/acme/<file>`.
    fn put(&self, file: &str, bytes: &[u8]) -> PathBuf {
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
    fn originals(&self) -> Vec<(PathBuf, Vec<u8>)> {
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
    fn scan(&mut self) -> Game {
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
    fn play(&mut self) -> Option<Launched> {
        self.h.ui.dialog = None;
        self.h.ui.game_over(None, None);
        self.h.ui.focus = Some(Focus::Grid);
        self.h.frame(Vec::new());
        let events = self.h.key(Key::Enter);
        self.go_on(events)
    }

    /// Frames until a launch, a dialog or a question.
    fn go_on(&mut self, mut events: Vec<LibraryEvent>) -> Option<Launched> {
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
    fn options(&self, request: &LaunchRequest) -> LaunchOptions {
        LaunchOptions {
            content: request.content.clone(),
            computer: request.computer,
            game_system: request.system.clone(),
            region: request.region,
            spec: request.spec.clone(),
            first_disk: request.first_disk,
            ..options(&self.dirs, &request.core_path, Path::new(""))
        }
    }

    fn start(&self, launched: Launched) -> App {
        build(self.options(&launched.0), launched.1)
    }

    /// Played for a few frames, long enough for the core to write everywhere it can.
    fn session(&mut self) -> App {
        let launched = self.play().expect("launched");
        let mut app = self.start(launched);
        for _ in 0..3 {
            let emulator = app.emulator();
            emulator.run_frame(&mut NullInput, &mut NullSink).unwrap();
        }
        app
    }

    /// The files of `<saves>/<core>/Game.disks` that the core wrote to.
    fn written_copies(&self) -> Vec<(String, usize)> {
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

fn files_under(folder: &Path) -> Vec<PathBuf> {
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
        assert_eq!(launched.0.first_disk, Some(1), "{form}");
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
    if std::fs::write(saves.join("probe"), b"").is_ok() {
        return; // running as root: permissions do not apply
    }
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
