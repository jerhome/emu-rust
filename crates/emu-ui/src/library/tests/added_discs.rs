//! A game on several CDs of a machine added by the user (design v8.4 section 6), from the grid to the core. The mock core
//! takes its disk control from the environment: each test runs itself again in a child process.

use std::process::Command;

use emu_runtime::{JoypadButton, MemoryKind, NullSink, ScriptedInput};

use super::e2e::{build, mock_core, options};
use super::*;
use crate::LaunchOptions;
use crate::app::App;

const CHILD: &str = "EMU_UI_TEST_ADDED_DISCS_CHILD";
const CORE: &str = "acme_core";
const MACHINE: &str = "acmecd";
const KEY: &str = "Acme - Fictional CD";

/// What the core really does when discs are added; its `.info` may say something else.
#[derive(Clone, Copy, PartialEq)]
enum Discs {
    Changed,
    NoInterface,
}

/// `true` in the child, where the test goes on.
fn in_child(test: &str, discs: Discs) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let module = module_path!().split_once("::").unwrap().1;
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args(["--exact", &format!("{module}::{test}"), "--test-threads=1"])
        .env(CHILD, "1")
        .env("MOCK_EXTENSIONS", "cue|chd|iso|m3u")
        .env("MOCK_DISK_REPLACE_CLOSED", "1");
    if discs == Discs::Changed {
        child.env("MOCK_DISK", "ext");
    }
    assert!(child.status().unwrap().success(), "child test failed");
    false
}

struct Table {
    h: Harness,
    dirs: DataDirs,
}

/// The machine, examined and known to work: no question but the one about the disc. `info`: lines of its `.info`.
fn table(info: &str) -> Table {
    let mut h = harness(false);
    let root = std::fs::canonicalize(&h.ui.dirs.root).unwrap();
    let dirs = DataDirs::under(&root);
    let draft = emu_library::CustomSystemDraft {
        id: MACHINE.into(),
        name: "Acme CD".into(),
        database: Some(KEY.into()),
        extensions: vec!["cue".into(), "chd".into(), "iso".into()],
        dats: Vec::new(),
        screenscraper: None,
        igdb: None,
        cores: vec![CORE.into()],
        ignored_firmware: Vec::new(),
        computer: false,
        origin: emu_library::DefinitionOrigin {
            core: CORE.into(),
            info_name: None,
            created_by: "8.4.0".into(),
            created_unix: 1_764_028_800,
        },
    };
    std::fs::create_dir_all(&dirs.custom_systems).unwrap();
    let official = emu_library::Catalog::official();
    emu_library::write_custom(&dirs.custom_systems, &draft, &official).unwrap();
    let load = crate::publish_catalog(&dirs);
    assert!(load.problems.is_empty(), "{:?}", load.problems);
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
    t.info(info);
    t
}

impl Table {
    fn info(&mut self, lines: &str) {
        let folder = self.dirs.cores.join("info");
        std::fs::create_dir_all(&folder).unwrap();
        let text = format!("display_name = \"Acme\"\n{lines}\n");
        std::fs::write(folder.join(format!("{CORE}_libretro.info")), text).unwrap();
        self.h.ui = LibraryUi::open(self.dirs.clone(), self.h.ui.config.clone(), false);
        self.h.frame(Vec::new());
    }

    /// `roms/acmecd/<file>`.
    fn put(&self, file: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dirs.root.join("roms").join(MACHINE).join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn cd(&self, name: &str) -> PathBuf {
        self.put(&format!("{name}.bin"), &[0; 4704]);
        let sheet = format!("FILE \"{name}.bin\" BINARY\n  TRACK 01 MODE1/2352\n");
        self.put(&format!("{name}.cue"), sheet.as_bytes())
    }

    /// The only game of the machine, selected.
    fn scan(&mut self) {
        let options = ScanOptions {
            roots: vec![self.dirs.root.join("roms")],
            ..ScanOptions::default()
        };
        let db = self.h.ui.db.as_mut().unwrap();
        db.scan(&options, &AtomicBool::new(false), &mut |_| {})
            .unwrap();
        self.h.ui.reload_games();
        let games = self.h.ui.games.iter().filter(|g| g.system == MACHINE);
        let ids: Vec<_> = games.map(|g| g.id).collect();
        let [id] = ids[..] else {
            panic!("one game expected: {:?}", self.h.ui.games);
        };
        self.h.ui.refilter(Some(id));
    }

    /// Enter on the game.
    fn play(&mut self) -> Option<LaunchRequest> {
        self.h.ui.dialog = None;
        self.h.ui.game_over(None, None);
        self.h.ui.focus = Some(Focus::Grid);
        self.h.frame(Vec::new());
        let events = self.h.key(Key::Enter);
        let launched = one_launch(events);
        // The first frame of a window only measures it.
        self.h.frame(Vec::new());
        launched
    }

    fn asks_which_disc(&self) -> bool {
        let dialog = &self.h.ui.dialog;
        matches!(dialog, Some(Dialog::Custom(CustomDialog::Disc { .. })))
    }

    /// Enter on the game, then on the disc `n` of the question.
    fn play_disc(&mut self, n: usize) -> LaunchRequest {
        assert!(self.play().is_none());
        assert!(self.asks_which_disc());
        self.choose(n)
    }

    fn choose(&mut self, n: usize) -> LaunchRequest {
        for _ in 1..n {
            self.h.key(Key::ArrowDown);
        }
        let events = self.h.key(Key::Enter);
        one_launch(events).expect("launched")
    }

    /// As the host does.
    fn options(&self, request: &LaunchRequest) -> LaunchOptions {
        LaunchOptions {
            content: request.content.clone(),
            computer: request.computer,
            game_system: request.system.clone(),
            region: request.region,
            spec: request.spec.clone(),
            ..options(&self.dirs, &request.core_path, Path::new(""))
        }
    }

    fn start(&self, request: &LaunchRequest) -> App {
        build(self.options(request), None)
    }

    /// The `.srm` of the core, with what they hold first.
    fn saves(&self) -> Vec<(String, u8)> {
        let files = std::fs::read_dir(self.dirs.saves.join(CORE)).unwrap();
        let mut saves: Vec<_> = files
            .map(|f| f.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "srm"))
            .map(|p| {
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                (name, std::fs::read(p).unwrap()[0])
            })
            .collect();
        saves.sort();
        saves
    }
}

fn one_launch(events: Vec<LibraryEvent>) -> Option<LaunchRequest> {
    let mut requests = events.into_iter().map(|e| match e {
        LibraryEvent::Launch(request) => *request,
        other => panic!("only launches: {other:?}"),
    });
    let request = requests.next();
    assert!(requests.next().is_none());
    request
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

/// What the running game finds in its save.
fn saved(app: &mut App) -> u8 {
    app.emulator().memory(MemoryKind::SaveRam).unwrap()[0]
}

/// The file the core was given.
fn played(app: &mut App) -> String {
    app.emulator().content_name().unwrap().to_owned()
}

/// As the FM Towns: its core reads its CDs through the VFS only.
#[test]
fn a_core_that_needs_the_vfs_has_it_in_the_try_too() {
    if !in_child(
        "a_core_that_needs_the_vfs_has_it_in_the_try_too",
        Discs::NoInterface,
    ) {
        return;
    }
    let mut t = table("supported_extensions = \"cue|chd|iso\"");
    t.cd("Game");
    t.scan();
    let seen = t.dirs.root.join("request.txt");
    // `$1`: the request of the dry run.
    let script = r#"cp "$1" "$SEEN"; echo 'outcome = "ran"' > "$(dirname "$1")/result.toml""#;
    for vfs in [false, true] {
        crate::cores_ui::test_machines::set(vec![emu_assets::cores::AddedMachine {
            core: CORE.into(),
            database: Some(KEY.into()),
            vfs,
            ..Default::default()
        }]);
        t.h.ui.config.custom_systems.works_for_me.clear();
        let _ = std::fs::remove_dir_all(t.dirs.cache_dir());
        t.h.ui.custom.command = Some(crate::DryRunCommand {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into(), "sh".into()],
            env: vec![("SEEN".into(), seen.clone().into())],
        });
        assert!(t.play().is_none(), "the question first");
        let mut events = t.h.key(Key::Enter);
        while t.h.ui.custom_trying() {
            std::thread::sleep(std::time::Duration::from_millis(10));
            events.extend(t.h.frame(Vec::new()));
        }
        events.extend(t.h.frame(Vec::new()));
        let request = one_launch(events).expect("launched after the try");
        assert_eq!(request.warnings, Vec::<Message>::new());
        let request = std::fs::read_to_string(&seen).expect("tried");
        assert!(
            request.contains(&format!("provide_vfs = {vfs}")),
            "{request}"
        );
        std::fs::remove_file(&seen).unwrap();
    }
}

#[test]
fn every_disc_chosen_at_the_launch_has_the_same_saves() {
    if !in_child(
        "every_disc_chosen_at_the_launch_has_the_same_saves",
        Discs::NoInterface,
    ) {
        return;
    }
    let mut t = table("supported_extensions = \"cue|chd|iso\"");
    t.cd("Game (Disc 1)");
    t.cd("Game (Disc 2)");
    t.scan();

    let request = t.play_disc(1);
    let mut app = t.start(&request);
    assert_eq!(played(&mut app), "Game (Disc 1)");
    save(&mut app, 7);
    app.emulator().save_state(1).unwrap();
    drop(app);
    assert_eq!(t.saves(), [("Game.srm".to_owned(), 7)]);

    let request = t.play_disc(2);
    let mut app = t.start(&request);
    assert_eq!(played(&mut app), "Game (Disc 2)");
    assert_eq!(app.emulator().game_name(), "Game");
    assert_eq!(saved(&mut app), 7, "what the disc 1 saved");
    let state = app.emulator().state_origin(1);
    assert_eq!(state, Some(emu_runtime::StateOrigin::Same));
    save(&mut app, 20);
    drop(app);
    assert_eq!(t.saves(), [("Game.srm".to_owned(), 20)]);

    let request = t.play_disc(1);
    let mut app = t.start(&request);
    assert_eq!(saved(&mut app), 20, "what the disc 2 saved");
    drop(app);
    assert_eq!(t.saves(), [("Game.srm".to_owned(), 20)]);
}

/// How many discs the « CD » menu has.
fn discs(app: &mut App) -> usize {
    app.emulator().disks().map_or(0, |mut d| d.slots().len())
}

/// The `.info` says that the core changes discs, not that it reads a playlist: it gets them one after the other.
#[test]
fn a_core_with_disk_control_gets_every_disc_without_a_question() {
    if !in_child(
        "a_core_with_disk_control_gets_every_disc_without_a_question",
        Discs::Changed,
    ) {
        return;
    }
    let mut t = table("supported_extensions = \"cue|chd|iso\"\ndisk_control = \"true\"");
    t.cd("Game (Disc 1)");
    t.cd("Game (Disc 2)");
    t.scan();
    let request = t.play().expect("no question");
    let mut app = t.start(&request);
    assert_eq!(played(&mut app), "Game (Disc 1)");
    assert_eq!(app.emulator().game_name(), "Game");
    assert_eq!(discs(&mut app), 2);
}

/// A core that reads a playlist gets both discs in one.
#[test]
fn a_core_that_reads_playlists_gets_one_without_a_question() {
    if !in_child(
        "a_core_that_reads_playlists_gets_one_without_a_question",
        Discs::NoInterface,
    ) {
        return;
    }
    // Both are announced: the playlist first.
    let mut t = table("supported_extensions = \"cue|chd|iso|m3u\"\ndisk_control = \"true\"");
    t.cd("Game (Disc 1)");
    t.cd("Game (Disc 2)");
    t.scan();
    let request = t.play().expect("no question");
    let mut app = t.start(&request);
    assert_eq!(app.emulator().game_name(), "Game");
    let media = app.emulator().prepared_media().unwrap();
    assert_eq!(media.images.len(), 2);
    assert!(media.content.extension().is_some_and(|e| e == "m3u"));
}

/// `Mine.m3u` of the user, with its two discs.
fn with_playlist(info: &str) -> Table {
    let mut t = table(info);
    t.cd("One");
    t.cd("Two");
    t.put("Mine.m3u", b"One.cue\nTwo.cue\n");
    t.scan();
    t
}

#[test]
fn the_playlist_of_the_user_reaches_a_core_that_reads_it() {
    if !in_child(
        "the_playlist_of_the_user_reaches_a_core_that_reads_it",
        Discs::NoInterface,
    ) {
        return;
    }
    let mut t = with_playlist("supported_extensions = \"cue|chd|iso|m3u\"");
    let request = t.play().expect("no question");
    let mut app = t.start(&request);
    assert_eq!(played(&mut app), "Mine");
    assert_eq!(app.emulator().game_name(), "Mine");
}

/// The core cannot read the playlist: it gets the discs, under the name and the saves of the playlist. Nothing is lost
/// when the core reads playlists later.
#[test]
fn the_playlist_of_the_user_is_replaced_by_its_discs_for_the_other_cores() {
    if !in_child(
        "the_playlist_of_the_user_is_replaced_by_its_discs_for_the_other_cores",
        Discs::Changed,
    ) {
        return;
    }
    let mut t = with_playlist("supported_extensions = \"cue|chd|iso\"\ndisk_control = \"true\"");
    let request = t.play().expect("no question");
    let mut app = t.start(&request);
    assert_eq!(played(&mut app), "One");
    assert_eq!(discs(&mut app), 2);
    save(&mut app, 5);
    drop(app);
    assert_eq!(t.saves(), [("Mine.srm".to_owned(), 5)]);

    t.info("supported_extensions = \"cue|chd|iso\"");
    t.scan();
    let request = t.play_disc(2);
    let mut app = t.start(&request);
    assert_eq!(played(&mut app), "Two");
    assert_eq!(saved(&mut app), 5);
    save(&mut app, 9);
    drop(app);

    t.info("supported_extensions = \"cue|chd|iso|m3u\"");
    t.scan();
    let request = t.play().expect("no question");
    let mut app = t.start(&request);
    assert_eq!(saved(&mut app), 9);
    drop(app);
    assert_eq!(t.saves(), [("Mine.srm".to_owned(), 9)]);
}

/// As the `.info` of yabause: it lists playlists, and says that the core does not change discs.
#[test]
fn a_core_that_says_it_cannot_change_discs_asks_even_if_it_reads_playlists() {
    if !in_child(
        "a_core_that_says_it_cannot_change_discs_asks_even_if_it_reads_playlists",
        Discs::NoInterface,
    ) {
        return;
    }
    let mut t =
        with_playlist("supported_extensions = \"cue|chd|iso|m3u\"\ndisk_control = \"false\"");
    let request = t.play_disc(2);
    let mut app = t.start(&request);
    assert_eq!(played(&mut app), "Two");
    assert_eq!(app.emulator().game_name(), "Mine");
}

/// The `.info` announces what the core does not do: the disc is asked for instead of the error, and nothing else is.
#[test]
fn a_core_without_the_announced_interface_asks_for_the_disc() {
    if !in_child(
        "a_core_without_the_announced_interface_asks_for_the_disc",
        Discs::NoInterface,
    ) {
        return;
    }
    let mut t = table("supported_extensions = \"cue|chd|iso\"\ndisk_control = \"true\"");
    t.cd("Game (Disc 1)");
    t.cd("Game (Disc 2)");
    t.scan();
    // A save made when the core changed discs.
    let saves = t.dirs.saves.join(CORE);
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(saves.join("Game.srm"), [33; 2048]).unwrap();

    // The second disc first: the save is the one of the game all the same.
    for n in [2, 1] {
        let request = t.play().expect("no question before the launch");
        let error = App::build(t.options(&request), None, true).err().unwrap();
        // The machine is not trusted any more: the questions were all answered before this launch.
        t.h.ui.config.custom_systems.works_for_me.clear();
        assert!(t.h.ui.ask_disc_after(&request, &error));
        t.h.frame(Vec::new());
        assert!(t.asks_which_disc());
        let request = t.choose(n);
        let mut app = t.start(&request);
        assert_eq!(played(&mut app), format!("Game (Disc {n})"));
        assert_eq!(saved(&mut app), 33);
        drop(app);
        assert_eq!(t.saves(), [("Game.srm".to_owned(), 33)]);
        let known = format!("{CORE}@{MACHINE}");
        t.h.ui.config.custom_systems.works_for_me.insert(known);
    }

    // Any other failure stays an error, as does the one of a disc already chosen.
    let request = t.play().expect("launched");
    let other = crate::UiError::Runtime(emu_runtime::RuntimeError::DiskInserted);
    assert!(!t.h.ui.ask_disc_after(&request, &other));
    let error = App::build(t.options(&request), None, true).err().unwrap();
    assert!(t.h.ui.ask_disc_after(&request, &error));
    t.h.frame(Vec::new());
    let alone = t.choose(1);
    assert!(!t.h.ui.ask_disc_after(&alone, &error));
}

/// The texts of the window, in this language.
fn shown(t: &mut Table, lang: Lang) -> String {
    fn collect(shape: &egui::Shape, out: &mut String) {
        match shape {
            egui::Shape::Text(t) => *out += &format!("{}\n", t.galley.text()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }
    t.h.ui.config.ui.language = Some(lang);
    let mut out = String::new();
    // The first frame of a window only measures it.
    for _ in 0..2 {
        let raw = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            focused: true,
            ..RawInput::default()
        };
        let ui = &mut t.h.ui;
        let mut run = t.h.ctx.run_ui(raw, |root| {
            ui.show(root);
        });
        run.textures_delta.clear();
        out.clear();
        run.shapes.iter().for_each(|s| collect(&s.shape, &mut out));
    }
    out
}

/// A core that changes discs may refuse a damaged one: the window says what happened, not that it cannot. « Annuler »
/// then ends the launch as any failure does, even when the game was being started again.
#[test]
fn a_disc_refused_by_the_core_is_explained_and_can_be_given_up() {
    if !in_child(
        "a_disc_refused_by_the_core_is_explained_and_can_be_given_up",
        Discs::Changed,
    ) {
        return;
    }
    let mut t = table("supported_extensions = \"cue|chd|iso\"\ndisk_control = \"true\"");
    t.cd("Game (Disc 1)");
    t.cd("Game (Disc 2)");
    t.scan();
    let request = t.play().expect("launched");
    // « Relancer »: the core is still the one of the running game.
    t.h.ui.game_started(&request);
    let refused = emu_runtime::LibretroError::DiskControlFailed("replace_image_index");
    let error = crate::UiError::Runtime(refused.into());
    assert!(t.h.ui.ask_disc_after(&request, &error));
    for (lang, why, cannot) in [
        (
            Lang::Fr,
            "Le core n'a pas accepté tous les disques du jeu. Cause : ",
            "ne sait pas changer",
        ),
        (
            Lang::En,
            "The core did not accept all the discs of the game. Cause: ",
            "cannot change",
        ),
    ] {
        let text = shown(&mut t, lang);
        assert!(text.contains(why), "{text}");
        assert!(text.contains("replace_image_index"), "{text}");
        assert!(!text.contains(cannot), "{text}");
    }
    t.h.key(Key::Escape);
    assert!(t.h.ui.dialog.is_none());
    assert!(t.h.ui.cores.in_use().is_none());
}

/// Only the machines added by the user name a game after its file: an official one keeps the identity of 8.3.0, the
/// first image it is given.
#[test]
fn an_official_game_keeps_the_identity_of_its_first_image() {
    if !in_child(
        "an_official_game_keeps_the_identity_of_its_first_image",
        Discs::Changed,
    ) {
        return;
    }
    let t = table("supported_extensions = \"cue\"");
    let core = format!("genesis_plus_gx_libretro{}", std::env::consts::DLL_SUFFIX);
    let core = t.dirs.cores.join(core);
    std::fs::copy(mock_core::build(mock_core::Variant::NeedFullpath), &core).unwrap();
    let first = t.cd("Game (Disc 1)");
    let listed = t.cd("Listed");
    let start = |content: &Path| {
        let spec = emu_runtime::ContentSpec::Media {
            set: emu_runtime::MediaSet {
                name: "Game".into(),
                images: vec![first.clone()],
                playlist: None,
                launch: None,
            },
            rules: emu_runtime::MediaRules::new(emu_runtime::MediaPolicy::Direct),
        };
        let options = LaunchOptions {
            computer: false,
            game_system: Some("Sega - Mega-CD - Sega CD".into()),
            spec: Some(spec),
            ..options(&t.dirs, &core, content)
        };
        build(options, None).emulator().game_name().to_owned()
    };
    assert_eq!(start(&first), "Game");
    assert_eq!(start(&listed), "Game");
}
