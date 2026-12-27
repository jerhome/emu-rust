//! Launching an arcade game (design v8.5 section 8). The arcade machine is published for the whole process: each test runs
//! itself again in a child process.

use std::io::{Cursor, Write as _};

use super::*;

const KEY: &str = "arcade";
/// What the archives of the games hold.
pub(super) const CHIP: &[u8] = b"the chip of an arcade board";

/// The arcade machine is published for the whole process: see [`super::in_child`].
fn in_child(test: &str) -> bool {
    super::in_child(
        module_path!(),
        test,
        &[
            ("MOCK_EXTENSIONS", "zip|7z"),
            // The core writes down the path it was given.
            ("MOCK_DISK", "ext"),
            ("MOCK_DISK_DUMP", "1"),
        ],
    )
}

pub(super) fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

pub(super) struct Room {
    pub(super) h: Harness,
    pub(super) dirs: DataDirs,
}

/// The arcade machine with `cores`, in this order, none of them installed.
pub(super) fn room(cores: &[&str]) -> Room {
    let mut h = harness(false);
    let root = std::fs::canonicalize(&h.ui.dirs.root).unwrap();
    let dirs = DataDirs::under(&root);
    let draft = emu_library::CustomSystemDraft {
        id: KEY.into(),
        name: "Arcade".into(),
        database: None,
        extensions: vec!["zip".into(), "7z".into()],
        dats: Vec::new(),
        screenscraper: None,
        igdb: None,
        cores: cores.iter().map(|c| (*c).to_owned()).collect(),
        ignored_firmware: Vec::new(),
        computer: false,
        origin: emu_library::DefinitionOrigin {
            core: cores[0].into(),
            info_name: None,
            created_by: "8.5.0".into(),
            created_unix: 1_764_028_800,
        },
    };
    std::fs::create_dir_all(&dirs.custom_systems).unwrap();
    let official = emu_library::Catalog::official();
    emu_library::write_custom(&dirs.custom_systems, &draft, &official).unwrap();
    let load = crate::publish_catalog(&dirs);
    assert!(load.problems.is_empty(), "{:?}", load.problems);
    let mut config = h.ui.config.clone();
    for core in cores {
        let known = format!("{core}@{KEY}");
        config.custom_systems.works_for_me.insert(known);
        let core = (*core).to_owned();
        config.custom_systems.content_accepted.insert(core);
    }
    h.ui = LibraryUi::open(dirs.clone(), config, false);
    Room { h, dirs }
}

impl Room {
    /// The core and its `.info`, whose lines are `info`. The library is opened again.
    pub(super) fn install(&mut self, core: &str, info: &str) {
        self.put_core(core);
        self.describe(core, info);
    }

    pub(super) fn put_core(&self, core: &str) {
        let library = format!("{core}_libretro{}", std::env::consts::DLL_SUFFIX);
        let library = self.dirs.cores.join(library);
        #[cfg(unix)]
        std::fs::copy(
            e2e::mock_core::build(e2e::mock_core::Variant::NeedFullpath),
            library,
        )
        .unwrap();
        #[cfg(not(unix))]
        std::fs::write(library, b"not loaded").unwrap();
    }

    /// The `.info` alone.
    pub(super) fn describe(&mut self, core: &str, info: &str) {
        let folder = self.dirs.cores.join("info");
        std::fs::create_dir_all(&folder).unwrap();
        let text = format!("display_name = \"{core}\"\n{info}\n");
        std::fs::write(folder.join(format!("{core}_libretro.info")), text).unwrap();
        self.h.ui = LibraryUi::open(self.dirs.clone(), self.h.ui.config.clone(), false);
        self.h.frame(Vec::new());
    }

    pub(super) fn games_folder(&self) -> PathBuf {
        self.dirs.root.join("roms").join(KEY)
    }

    /// `roms/arcade/<folder>/<file>`; an empty `folder` is none.
    pub(super) fn put(&self, folder: &str, file: &str, bytes: &[u8]) -> PathBuf {
        let folder = match folder {
            "" => self.games_folder(),
            folder => self.games_folder().join(folder),
        };
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(file);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    pub(super) fn put_7z(&self, file: &str) -> PathBuf {
        let path = self.put("", file, b"");
        crate::test_archive::write_7z(&path, &[("epr-10380b.133", CHIP)]);
        path
    }

    pub(super) fn scan(&mut self) {
        let options = ScanOptions {
            roots: vec![self.dirs.root.join("roms")],
            ..ScanOptions::default()
        };
        let db = self.h.ui.db.as_mut().unwrap();
        db.scan(&options, &AtomicBool::new(false), &mut |_| {})
            .unwrap();
        self.h.ui.reload_games();
    }

    /// Enter on the game of `archive`.
    pub(super) fn play(&mut self, archive: &Path) -> Option<LaunchRequest> {
        self.h.ui.dialog = None;
        self.h.ui.game_over(None, None);
        let game = self.h.ui.games.iter().find(|g| g.path == archive);
        let id = game.expect("in the library").id;
        self.h.ui.refilter(Some(id));
        self.h.ui.focus = Some(Focus::Grid);
        self.h.frame(Vec::new());
        let events = self.h.key(Key::Enter);
        let launched = one_launch(events);
        self.h.frame(Vec::new());
        launched
    }
}

pub(super) fn one_launch(events: Vec<LibraryEvent>) -> Option<LaunchRequest> {
    let mut requests = events.into_iter().map(|e| match e {
        LibraryEvent::Launch(request) => *request,
        other => panic!("only launches: {other:?}"),
    });
    let request = requests.next();
    assert!(requests.next().is_none());
    request
}

pub(super) const READS_ZIP: &str = "supported_extensions = \"zip\"";
pub(super) const READS_BOTH: &str = "supported_extensions = \"zip|7z\"";

/// `cores.toml` does not know this core: any other archive would be a working copy.
#[test]
fn a_core_absent_from_the_preferences_is_given_the_archive_itself() {
    if !in_child("a_core_absent_from_the_preferences_is_given_the_archive_itself") {
        return;
    }
    let mut r = room(&["acme_arcade"]);
    r.install("acme_arcade", READS_ZIP);
    let game = r.put("", "outrun.zip", &zip(&[("epr-10380b.133", CHIP)]));
    r.scan();
    let request = r.play(&game).expect("launched");
    assert_eq!(request.core.as_str(), "acme_arcade");
    assert_eq!(request.spec, Some(ContentSpec::File(game)));
}

#[test]
fn the_first_installed_core_of_the_definition_plays() {
    if !in_child("the_first_installed_core_of_the_definition_plays") {
        return;
    }
    let mut r = room(&["fbneo", "mame2003_plus", "acme_arcade"]);
    let game = r.put("", "outrun.zip", &zip(&[("epr-10380b.133", CHIP)]));
    r.scan();
    assert!(r.play(&game).is_none());
    let Some(Dialog::Install { core, .. }) = &r.h.ui.dialog else {
        panic!("an installation is offered");
    };
    assert_eq!(core.as_str(), "fbneo");
    let mut plays = |installed: &str| {
        r.install(installed, READS_ZIP);
        r.play(&game).expect("launched").core.to_string()
    };
    assert_eq!(plays("acme_arcade"), "acme_arcade");
    assert_eq!(plays("mame2003_plus"), "mame2003_plus");
    assert_eq!(plays("fbneo"), "fbneo");
}

/// Nothing read the names in this `.7z`.
fn never_listed(archive: &Path) -> bool {
    !crate::sevenz_names::to_list(&[archive.to_owned()]).is_empty()
}

#[test]
fn a_7z_goes_as_it_is_to_a_core_that_reads_them() {
    if !in_child("a_7z_goes_as_it_is_to_a_core_that_reads_them") {
        return;
    }
    let mut r = room(&["fbneo"]);
    r.install("fbneo", READS_BOTH);
    let game = r.put_7z("outrun.7z");
    r.scan();
    let request = r.play(&game).expect("launched at once");
    assert_eq!(request.spec, Some(ContentSpec::File(game.clone())));
    assert!(never_listed(&game));
    assert!(!r.h.ui.must_prepare_again(&request), "started again as is");
}

/// A core copied by hand comes without its `.info`.
#[test]
fn without_an_info_the_core_with_a_list_is_known_to_read_a_7z_or_not() {
    if !in_child("without_an_info_the_core_with_a_list_is_known_to_read_a_7z_or_not") {
        return;
    }
    for (core, reads) in [("fbneo", true), ("mame2003_plus", false)] {
        let mut r = room(&[core]);
        r.put_core(core);
        let game = r.put_7z("outrun.7z");
        r.scan();
        let spec = r.play(&game).map(|request| request.spec);
        assert_eq!(spec, reads.then(|| Some(ContentSpec::File(game))), "{core}");
    }
}

#[test]
fn a_7z_is_refused_before_anything_when_the_core_does_not_read_them() {
    if !in_child("a_7z_is_refused_before_anything_when_the_core_does_not_read_them") {
        return;
    }
    let mut r = room(&["mame2003_plus"]);
    // Every question of a first launch is still to be asked.
    r.h.ui.config.custom_systems = Default::default();
    let game = r.put_7z("outrun.7z");
    r.scan();
    assert!(r.play(&game).is_none());
    let offered = matches!(r.h.ui.dialog, Some(Dialog::Install { .. }));
    assert!(offered, "nothing is known of the core yet");

    let refused = |r: &mut Room| {
        assert!(r.play(&game).is_none());
        let Some(Dialog::Message(message)) = &r.h.ui.dialog else {
            panic!("refused");
        };
        assert_eq!(
            message.shown(Lang::Fr),
            "« outrun » : Ce core ne lit pas les .7z. Refaites un .zip du même nom."
        );
        assert_eq!(
            message.shown(Lang::En),
            "\"outrun\": This core cannot read .7z files. Make a .zip with the same name instead."
        );
        assert!(never_listed(&game));
    };
    r.describe("mame2003_plus", READS_ZIP);
    refused(&mut r);
    r.install("mame2003_plus", READS_ZIP);
    refused(&mut r);
    // Its `.info` does not say.
    r.install("mame2003_plus", "");
    refused(&mut r);
}

/// A core whose list is known announces the BIOS of every board; the player hears about none. The others keep the rule of
/// any added machine.
#[test]
fn the_bios_files_of_the_info_do_not_count_for_a_core_with_a_list() {
    if !in_child("the_bios_files_of_the_info_do_not_count_for_a_core_with_a_list") {
        return;
    }
    let announces = |optional: bool| {
        format!(
            "{READS_ZIP}\nfirmware_count = 1\nfirmware0_desc = \"Board\"\n\
             firmware0_path = \"board.zip\"\nfirmware0_opt = \"{optional}\""
        )
    };
    let mut r = room(&["fbneo", "mame2003_plus", "acme_arcade"]);
    let game = r.put("", "outrun.zip", &zip(&[("epr-10380b.133", CHIP)]));
    r.scan();
    r.install("acme_arcade", &announces(false));
    assert!(r.play(&game).is_none());
    let Some(Dialog::Firmware { missing, .. }) = &r.h.ui.dialog else {
        panic!("a missing BIOS is announced");
    };
    assert_eq!(missing, &["board.zip"]);
    r.install("acme_arcade", &announces(true));
    assert_eq!(r.play(&game).expect("launched").warnings.len(), 1);

    for core in ["mame2003_plus", "fbneo"] {
        for optional in [false, true] {
            r.install(core, &announces(optional));
            let request = r.play(&game).expect("launched");
            assert_eq!(request.core.as_str(), core);
            assert_eq!(request.warnings, Vec::<Message>::new());
        }
    }
}

/// Down to the core, which the mock is.
#[cfg(unix)]
mod played {
    use emu_runtime::{JoypadButton, MemoryKind, NullSink, ScriptedInput};

    use super::e2e::{build, options};
    use super::*;
    use crate::LaunchOptions;
    use crate::app::App;

    /// Set in the child that a dry run starts: where it says which file its core opened.
    const TRY: &str = "EMU_UI_TEST_ARCADE_TRY";

    /// The process of the dry run: this test binary instead of `emu-rust --dry-run-child`.
    #[test]
    fn child_of_a_dry_run() {
        let Some(report) = std::env::var_os(TRY) else {
            return;
        };
        let request = PathBuf::from(std::env::args_os().next_back().unwrap());
        assert_eq!(crate::dry_run_child_main(&request), 0);
        let opened = given(request.parent().unwrap());
        let [opened] = &opened[..] else {
            panic!("one game: {opened:?}");
        };
        std::fs::write(report, opened.to_str().unwrap()).unwrap();
    }

    /// Works for nobody yet: the warning, then the try.
    fn never_tried(r: &mut Room) -> PathBuf {
        r.h.ui.config.custom_systems.works_for_me.clear();
        let module = module_path!().split_once("::").unwrap().1;
        let test = format!("{module}::child_of_a_dry_run");
        let report = r.dirs.root.join("opened.txt");
        r.h.ui.custom.command = Some(crate::DryRunCommand {
            program: std::env::current_exe().unwrap(),
            args: ["--exact", &test, "--test-threads=1"]
                .map(std::ffi::OsString::from)
                .to_vec(),
            env: vec![(TRY.into(), report.clone().into())],
        });
        report
    }

    /// « Essayer puis lancer », then frames until the try is over.
    fn try_then_launch(r: &mut Room) -> Option<LaunchRequest> {
        let ctx = r.h.ctx.clone();
        r.h.ui.resolve_custom(custom_launch::Pick::Primary, &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
        let mut events = r.h.frame(Vec::new());
        while r.h.ui.custom_trying() {
            assert!(std::time::Instant::now() < deadline, "never over");
            std::thread::sleep(std::time::Duration::from_millis(10));
            events.extend(r.h.frame(Vec::new()));
        }
        events.extend(r.h.frame(Vec::new()));
        one_launch(events)
    }

    fn can_try(r: &Room) -> bool {
        matches!(
            &r.h.ui.dialog,
            Some(Dialog::Custom(CustomDialog::Untested { tried: Ok(_), .. }))
        )
    }

    #[test]
    fn the_archive_is_tried_in_place_then_launches_at_once() {
        if !in_child("played::the_archive_is_tried_in_place_then_launches_at_once") {
            return;
        }
        let mut r = room(&["fbneo"]);
        r.install("fbneo", READS_ZIP);
        let game = r.put("", "mslug.zip", &zip(&[("201-p1.p1", CHIP)]));
        r.put("", "neogeo.zip", &zip(&[("sp-s2.sp1", b"bios")]));
        let seven = r.put_7z("outrun.7z");
        r.scan();
        let before = tree(&r.games_folder());
        let report = never_tried(&mut r);
        assert!(r.play(&game).is_none());
        assert!(can_try(&r));
        let request = try_then_launch(&mut r).expect("launched");
        assert_eq!(request.warnings, Vec::<Message>::new());
        assert_eq!(request.spec, Some(ContentSpec::File(game.clone())));
        let opened = std::fs::read_to_string(&report).unwrap();
        assert_eq!(Path::new(&opened), game);
        assert_eq!(tree(&r.games_folder()), before);
        assert_eq!(copies(&r), Vec::<PathBuf>::new());

        std::fs::remove_file(&report).unwrap();
        assert!(r.play(&game).is_some(), "no question the second time");
        assert!(!report.exists(), "tried again");

        r.install("fbneo", READS_BOTH);
        let report = never_tried(&mut r);
        assert!(r.play(&seven).is_none());
        assert!(can_try(&r));
        let request = try_then_launch(&mut r).expect("launched");
        assert_eq!(Path::new(&std::fs::read_to_string(&report).unwrap()), seven);
        drop(start(&r, &request));
        assert_eq!(given(&r.dirs.saves), std::slice::from_ref(&seven));
        assert!(never_listed(&seven));
        assert_eq!(tree(&r.games_folder()), before);
        assert_eq!(copies(&r), Vec::<PathBuf>::new());
    }

    /// Every file under `dir` with its content, sorted.
    fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut all = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                all.extend(tree(&path));
            } else {
                let bytes = std::fs::read(&path).unwrap();
                all.push((path, bytes));
            }
        }
        all.sort();
        all
    }

    fn start(r: &Room, request: &LaunchRequest) -> App {
        let options = LaunchOptions {
            computer: request.computer,
            game_system: request.system.clone(),
            spec: request.spec.clone(),
            ..options(
                &r.dirs,
                &request.core_path,
                request.content.first().unwrap(),
            )
        };
        build(options, None)
    }

    /// The files the cores were given, from what the mock writes under `dir`.
    pub(super) fn given(dir: &Path) -> Vec<PathBuf> {
        tree(dir)
            .into_iter()
            .filter(|(path, _)| path.file_name().is_some_and(|n| n == "mock-disk.txt"))
            .map(|(_, text)| {
                let text = String::from_utf8(text).unwrap();
                let image = text.lines().find_map(|l| l.strip_prefix("image0="));
                image.unwrap().split('|').next().unwrap().into()
            })
            .collect()
    }

    /// The files under `root`, out of the folder of the games, that hold an archive of it or what is in it.
    pub(super) fn copies(r: &Room) -> Vec<PathBuf> {
        let games = r.games_folder();
        let archives = tree(&games);
        tree(&r.dirs.root)
            .into_iter()
            .filter(|(path, _)| !path.starts_with(&games))
            .filter(|(_, bytes)| bytes == CHIP || archives.iter().any(|(_, a)| a == bytes))
            .map(|(path, _)| path)
            .collect()
    }

    #[test]
    fn the_core_opens_the_archive_in_the_folder_of_the_games() {
        if !in_child("played::the_core_opens_the_archive_in_the_folder_of_the_games") {
            return;
        }
        let mut r = room(&["fbneo"]);
        r.install("fbneo", READS_ZIP);
        let game = r.put("", "mslug.zip", &zip(&[("201-p1.p1", CHIP)]));
        r.put("", "neogeo.zip", &zip(&[("sp-s2.sp1", b"bios")]));
        r.scan();
        let before = tree(&r.games_folder());
        let request = r.play(&game).expect("launched");
        let mut app = start(&r, &request);
        app.emulator()
            .run_frame(&mut ScriptedInput::new(), &mut NullSink)
            .unwrap();
        assert_eq!(app.emulator().game_name(), "mslug");
        assert_eq!(app.pad_style(), crate::PadStyle::Generic);
        drop(app);
        assert_eq!(given(&r.dirs.saves), [game]);
        assert_eq!(copies(&r), Vec::<PathBuf>::new());
        assert_eq!(tree(&r.games_folder()), before);
        assert!(!r.h.ui.must_prepare_again(&request), "started again as is");
    }

    /// The game saves `value` in its cartridge memory.
    fn save(app: &mut App, value: u8) {
        let at = u64::from(value);
        let mut start = ScriptedInput::new().press(0, JoypadButton::Start, at..at + 1);
        for _ in 0..=value {
            app.emulator().run_frame(&mut start, &mut NullSink).unwrap();
        }
        assert_eq!(saved(app), value);
        assert!(app.emulator().flush_sram().unwrap());
    }

    fn saved(app: &mut App) -> u8 {
        app.emulator().memory(MemoryKind::SaveRam).unwrap()[0]
    }

    #[test]
    fn archives_of_the_same_name_in_two_folders_have_their_own_saves() {
        if !in_child("played::archives_of_the_same_name_in_two_folders_have_their_own_saves") {
            return;
        }
        let mut r = room(&["fbneo"]);
        r.install("fbneo", READS_ZIP);
        let first = r.put("sega", "outrun.zip", &zip(&[("a.bin", CHIP)]));
        let second = r.put("other", "outrun.zip", &zip(&[("b.bin", b"other")]));
        r.scan();
        let request = r.play(&first).expect("launched");
        save(&mut start(&r, &request), 7);
        let request = r.play(&second).expect("launched");
        let mut app = start(&r, &request);
        assert_eq!(app.emulator().game_name(), "outrun (2)");
        assert_ne!(saved(&mut app), 7);
        save(&mut app, 20);
        drop(app);
        let request = r.play(&first).expect("launched");
        let mut app = start(&r, &request);
        assert_eq!(app.emulator().game_name(), "outrun");
        assert_eq!(saved(&mut app), 7);
    }
}
