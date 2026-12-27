//! 8.5: the arcade games in the tidy (design v8.5 section 11, ADR 0023): told by their name and their content, moved to
//! `roms/arcade/` under the same name, never over another file, and given back by the undo. Made-up lists.
//!
//! The catalog is process-wide: every test takes `LOCK` through `Env`, which puts the official one back.

mod common;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use common::*;
use emu_library::{
    Catalog, CustomSystemDraft, Dat, DatEntry, DefinitionOrigin, Library, ScanOptions, ScanReport,
    TidyBlock, TidyOptions, TidyPlan, TidyReason, TidyReport, TidyStatus, install_catalog,
    write_custom,
};

static LOCK: Mutex<()> = Mutex::new(());

const ARCADE: TidyStatus = TidyStatus::Sure(TidyReason::DatHash);

struct Env {
    _guard: MutexGuard<'static, ()>,
    fx: Fx,
    lib: Library,
    lists: PathBuf,
    /// Known BIOS names, as the application gives them.
    firmware: Vec<&'static str>,
}

impl Env {
    /// With the arcade machine and both lists.
    fn new() -> Self {
        let mut env = Env::without_machine();
        env.add_machine();
        env.list("fbneo", &fbneo());
        env.list("mame2003_plus", &mame());
        env
    }

    fn without_machine() -> Self {
        let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        install_catalog(Catalog::official());
        let fx = Fx::new();
        Env {
            _guard: guard,
            lib: Library::open_in_memory().unwrap(),
            lists: fx.tmp.path().join("lists"),
            firmware: vec!["board.zip"],
            fx,
        }
    }

    fn add_machine(&mut self) {
        let systems = self.fx.tmp.path().join("systems");
        write_custom(&systems, &arcade(), &Catalog::official()).unwrap();
        install_catalog(Catalog::load(&systems).catalog);
    }

    fn list(&self, core: &str, text: &str) {
        write(&self.lists.join(format!("{core}.xml")), text.as_bytes());
    }

    fn path(&self, path: &str) -> PathBuf {
        path.split('/').fold(self.fx.roms.clone(), |p, c| p.join(c))
    }

    fn put(&self, path: &str, files: &[&str]) {
        let data: Vec<Vec<u8>> = files.iter().map(|f| content(f)).collect();
        let entries: Vec<(&str, &[u8])> =
            files.iter().zip(&data).map(|(n, d)| (*n, &d[..])).collect();
        let bytes = if path.ends_with(".7z") {
            sevenz::write(sevenz::Method::Lzma2, true, &entries, &[])
        } else {
            zip_bytes(&entries)
        };
        write(&self.path(path), &bytes);
    }

    fn options(&self, root: &Path) -> TidyOptions {
        TidyOptions::new(root, &self.fx.journals)
            .unwrap()
            .with_firmware_names(&self.firmware)
            .with_arcade_lists(self.lists.clone())
    }

    fn plan_of(&self, options: &TidyOptions) -> TidyPlan {
        self.lib.plan_tidy(options, &never(), &mut |_| {}).unwrap()
    }

    fn plan(&self) -> TidyPlan {
        self.plan_of(&self.options(&self.fx.roms))
    }

    /// `(from, to, system)` of every unit with a move, whatever its status.
    fn moves(&self) -> Vec<(String, String, String)> {
        let mut all: Vec<_> = self
            .plan()
            .units
            .iter()
            .flat_map(|u| {
                u.moves
                    .iter()
                    .map(|m| (slashed(&m.from), slashed(&m.to), u.system.clone().unwrap()))
            })
            .collect();
        all.sort();
        all
    }

    fn apply(&mut self, plan: &TidyPlan) -> TidyReport {
        let options = self.options(&self.fx.roms);
        self.lib
            .apply_tidy(&options, plan, &sure_ids(plan), &never(), &mut |_| {})
            .unwrap()
    }

    fn undo(&mut self, journal: &Path) -> TidyReport {
        let options = self.options(&self.fx.roms);
        self.lib
            .undo_tidy(&options, journal, &never(), &mut |_| {})
            .unwrap()
    }

    fn scan(&mut self) -> ScanReport {
        let options = ScanOptions {
            roots: vec![self.fx.roms.clone()],
            arcade_lists: Some(self.lists.clone()),
            ..ScanOptions::default()
        };
        self.lib.scan(&options, &never(), &mut |_| {}).unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        install_catalog(Catalog::official());
    }
}

fn slashed(path: &Path) -> String {
    let parts: Vec<_> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}

fn mv(from: &str, to: &str, system: &str) -> (String, String, String) {
    (from.into(), to.into(), system.into())
}

fn arcade() -> CustomSystemDraft {
    CustomSystemDraft {
        id: "arcade".into(),
        name: "Arcade".into(),
        database: None,
        extensions: vec!["zip".into(), "7z".into()],
        dats: Vec::new(),
        screenscraper: None,
        igdb: None,
        cores: vec!["fbneo".into()],
        ignored_firmware: Vec::new(),
        computer: false,
        origin: DefinitionOrigin {
            core: "fbneo".into(),
            info_name: None,
            created_by: "8.5.0".into(),
            created_unix: 1_764_028_800,
        },
    }
}

fn content(file: &str) -> Vec<u8> {
    format!("content of {file}").into_bytes()
}

fn roms(files: &[&str], more: &str) -> String {
    let mut text = String::new();
    for file in files {
        let data = content(file);
        let (size, crc) = (data.len(), crc32fast::hash(&data));
        writeln!(
            text,
            "<rom name=\"{file}\" size=\"{size}\" crc=\"{crc:08x}\" {more}/>"
        )
        .unwrap();
    }
    text
}

fn list_of(games: &[(&str, String)]) -> String {
    let mut text = String::from("<datafile>\n");
    for (attributes, body) in games {
        writeln!(text, "<game {attributes}>{body}</game>").unwrap();
    }
    text + "</datafile>\n"
}

/// `tanks` and its clone, their BIOS, a clone without any file of its own.
fn fbneo() -> String {
    let title = |t: &str| format!("<description>{t}</description>");
    let bios = roms(&["bios-eu", "bios-us"], "merge=\"x\"");
    list_of(&[
        (
            "isbios=\"yes\" name=\"board\"",
            title("Board") + &roms(&["bios-eu", "bios-us"], ""),
        ),
        (
            "name=\"tanks\" romof=\"board\"",
            title("Tanks (World)") + &roms(&["t1", "t2.gba"], "") + &bios,
        ),
        (
            "name=\"tanksj\" cloneof=\"tanks\" romof=\"tanks\"",
            title("Tanks (Japan)")
                + &roms(&["tj1"], "")
                + &roms(&["t2.gba"], "merge=\"x\"")
                + &bios,
        ),
        (
            "name=\"same\" cloneof=\"tanks\" romof=\"tanks\"",
            title("Same") + &roms(&["t1"], "merge=\"x\""),
        ),
        (
            "name=\"nodump\"",
            title("No Dump") + "<rom name=\"n\" size=\"4\" status=\"nodump\"/>",
        ),
    ])
}

fn mame() -> String {
    let title = |t: &str| format!("<description>{t}</description>");
    list_of(&[
        ("name=\"tanks\"", title("Old Tanks") + &roms(&["o1"], "")),
        ("name=\"robots\"", title("Robots") + &roms(&["r1"], "")),
        ("name=\"tetris\"", title("Tetris") + &roms(&["te1"], "")),
    ])
}

/// The unit that moves this file.
fn unit_of<'p>(plan: &'p TidyPlan, from: &str) -> Option<&'p emu_library::TidyUnit> {
    plan.units
        .iter()
        .find(|u| u.moves.iter().any(|m| slashed(&m.from) == from))
}

#[test]
fn a_game_its_clone_and_their_bios_are_proposed() {
    let env = Env::new();
    env.put("tanks.zip", &["t1", "t2.gba"]);
    env.put("in/TanksJ.ZIP", &["tj1"]);
    env.put("in/board.zip", &["bios-us"]);
    // Known by the second list only; another version of a name of both.
    env.put("robots.7z", &["r1", "extra"]);
    env.put("old/tanks.7z", &["o1"]);
    let plan = env.plan();
    assert!(
        plan.units
            .iter()
            .all(|u| u.status == ARCADE && u.candidates.is_empty()),
        "{plan:#?}"
    );
    assert_eq!(
        env.moves(),
        [
            mv("in/TanksJ.ZIP", "arcade/TanksJ.ZIP", "arcade"),
            mv("in/board.zip", "arcade/board.zip", "arcade"),
            mv("old/tanks.7z", "arcade/tanks.7z", "arcade"),
            mv("robots.7z", "arcade/robots.7z", "arcade"),
            mv("tanks.zip", "arcade/tanks.zip", "arcade"),
        ]
    );
    assert_eq!(
        unit_of(&plan, "in/TanksJ.ZIP").unwrap().title,
        "Tanks (Japan)"
    );
    assert_eq!(unit_of(&plan, "in/board.zip").unwrap().title, "Board");
    assert_eq!(plan.ignored, 0);
}

/// The right name is not enough, nor the right content under another name.
#[test]
fn everything_else_follows_the_rules_of_before() {
    let mut env = Env::new();
    env.put("a/tanks.zip", &["t2.gba"]);
    env.put("b/robots.zip", &["other"]);
    env.put("c/board.zip", &["other"]);
    env.put("d/renamed.zip", &["t1", "t2.gba"]);
    // Nothing of its own to tell it by.
    env.put("e/same.zip", &["t1"]);
    env.put("e/nodump.zip", &["n"]);
    write(&env.path("f/robots.zip"), b"damaged");
    write(&env.path("f/robots.7z"), b"damaged");
    write(
        &env.path("g/tetris.zip"),
        &zip_bytes(&[("Tetris.gb", &noise(4096, 1))]),
    );
    let with = env.plan();
    assert_eq!(
        env.moves(),
        [
            mv("a/tanks.zip", "gba/tanks.zip", "gba"),
            mv("d/renamed.zip", "gba/renamed.zip", "gba"),
        ]
    );
    // A Game Boy game with the name of an arcade one: the choice of before.
    let tetris = with.units.iter().find(|u| u.title == "tetris").unwrap();
    assert_eq!(tetris.status, TidyStatus::Ambiguous);
    assert_eq!(tetris.candidates, ["gb", "gbc"]);
    assert!(
        with.ignored_paths
            .contains(&PathBuf::from("c").join("board.zip"))
    );

    env.lists = env.fx.tmp.path().join("no lists");
    let without_lists = env.plan();
    install_catalog(Catalog::official());
    let without = env.plan();
    for plan in [&without_lists, &without] {
        assert_eq!(plan.units, with.units);
        assert_eq!(
            (plan.ignored, &plan.ignored_paths),
            (with.ignored, &with.ignored_paths)
        );
    }
}

/// Even for true arcade games.
#[test]
fn without_the_machine_or_without_any_list_nothing_is_proposed() {
    let mut env = Env::without_machine();
    env.list("fbneo", &fbneo());
    env.put("robots.zip", &["r1"]);
    env.put("tanksj.zip", &["tj1"]);
    env.put("board.zip", &["bios-eu"]);
    assert!(env.moves().is_empty());
    let before = env.plan();
    env.add_machine();
    assert_eq!(env.moves().len(), 2);
    for text in ["", "<html>"] {
        env.list("fbneo", text);
        assert_eq!(env.plan().units, before.units);
        assert_eq!(env.plan().ignored_paths, before.ignored_paths);
    }
}

#[test]
fn what_is_in_the_arcade_folder_stays_there() {
    let mut env = Env::new();
    for path in [
        "arcade/tanks.zip",
        "arcade/sub/tanksj.zip",
        "arcade/board.zip",
        "set/arcade/board.zip",
    ] {
        env.put(path, &["t1", "t2.gba", "tj1", "bios-eu"]);
    }
    env.put("set/arcade/robots.zip", &["r1"]);
    write(&env.path("set/arcade/readme.txt"), b"text");
    for known in [false, true] {
        if known {
            env.scan();
        }
        let plan = env.plan();
        assert!(plan.units.is_empty(), "{:#?}", plan.units);
        assert_eq!((plan.ignored, plan.already_tidy), (0, 3 + 3));
    }
    // A root that is itself the folder of the machine.
    env.put("arcade/snes/tanks.zip", &["t1", "t2.gba"]);
    let plan = env.plan_of(&env.options(&env.path("arcade")));
    assert!(plan.units.is_empty(), "{:#?}", plan.units);
}

#[test]
fn a_taken_destination_is_never_overwritten() {
    let mut env = Env::new();
    env.put("a/tanks.zip", &["t1", "t2.gba"]);
    env.put("a/tanksj.zip", &["tj1"]);
    env.put("a/robots.zip", &["r1"]);
    env.put("b/robots.zip", &["r1", "more"]);
    env.put("arcade/tanks.zip", &["mine"]);
    env.put("arcade/TANKSJ.zip", &["tj1"]);
    let before = files(&env.fx.roms);
    let plan = env.plan();
    let status = |from: &str| unit_of(&plan, from).unwrap().status.clone();
    let existing = |name: &str| Path::new("arcade").join(name);
    assert_eq!(
        status("a/tanks.zip"),
        TidyStatus::Blocked(TidyBlock::Conflict {
            existing: existing("tanks.zip")
        })
    );
    assert_eq!(
        status("a/tanksj.zip"),
        TidyStatus::Blocked(TidyBlock::Duplicate {
            existing: existing("TANKSJ.zip")
        })
    );
    assert_eq!(status("a/robots.zip"), ARCADE);
    assert!(matches!(
        status("b/robots.zip"),
        TidyStatus::Blocked(TidyBlock::Conflict { .. })
    ));

    // Taken between the preview and the run.
    env.put("arcade/robots.zip", &["mine too"]);
    let report = env.apply(&plan);
    assert_eq!(
        (report.moved.len(), report.left.len()),
        (0, 1),
        "{report:?}"
    );
    fs::remove_file(env.path("arcade/robots.zip")).unwrap();
    assert_eq!(files(&env.fx.roms), before);
}

#[test]
fn the_run_and_the_undo_keep_every_file_and_the_data_of_the_games() {
    let mut env = Env::new();
    // A game the library has as a Game Boy Advance one, one it does not know, a BIOS.
    env.put("tanks.zip", &["t1", "t2.gba"]);
    env.put("sets/tanksj.zip", &["tj1"]);
    env.put("sets/board.zip", &["bios-eu"]);
    env.put("sets/notes.txt", &["n"]);
    env.scan();
    let game = |env: &Env| {
        let mut games = env.lib.games().unwrap();
        games.retain(|g| g.path.file_name().unwrap() == "tanks.zip");
        games.remove(0)
    };
    let id = game(&env).id;
    assert_eq!(game(&env).system, "gba");
    env.lib.set_favorite(id, true).unwrap();
    env.lib.record_played(id, 1_800_000_000).unwrap();
    let before = tree(&env.fx.roms);

    let plan = env.plan();
    let unit = unit_of(&plan, "tanks.zip").unwrap();
    assert_eq!((&unit.status, unit.known_game), (&ARCADE, Some(id)));
    // Told to the user: the saves of the other core stay behind.
    assert_eq!(
        unit.system_change,
        Some(("gba".to_owned(), "arcade".to_owned()))
    );
    let report = env.apply(&plan);
    assert_eq!(
        (report.moved.len(), report.left.len()),
        (3, 0),
        "{report:?}"
    );
    let after = files(&env.fx.roms);
    assert_eq!(
        after.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "arcade/board.zip",
            "arcade/tanks.zip",
            "arcade/tanksj.zip",
            "sets/notes.txt"
        ]
    );
    assert_eq!(after["arcade/tanks.zip"], before["tanks.zip"]);
    let kept = |env: &Env, path: &str| {
        let game = game(env);
        assert_eq!((game.id, game.favorite, game.play_count), (id, true, 1));
        assert_eq!(game.path, env.path(path));
        game.system
    };
    kept(&env, "arcade/tanks.zip");

    let journal = report.journal.unwrap();
    let report = env.undo(&journal);
    assert!(
        report.left.is_empty() && report.errors.is_empty(),
        "{report:?}"
    );
    assert_eq!(tree(&env.fx.roms), before);
    assert_eq!(kept(&env, "tanks.zip"), "gba");

    // Again, with a scan after the run, then one after the undo.
    let plan = env.plan();
    let journal = env.apply(&plan).journal.unwrap();
    let report = env.scan();
    assert_eq!((report.added, report.removed), (1, 0), "{report:?}");
    assert_eq!(kept(&env, "arcade/tanks.zip"), "arcade");
    assert_eq!(game(&env).title, "Tanks (World)");
    assert!(env.plan().units.is_empty());
    env.undo(&journal);
    assert_eq!(tree(&env.fx.roms), before);
    kept(&env, "tanks.zip");
    env.scan();
    kept(&env, "tanks.zip");
    // Proposed again, whatever the scan made of it.
    assert_eq!(unit_of(&env.plan(), "tanks.zip").unwrap().status, ARCADE);
}

/// Told by its content in a DAT: the scan would leave it in its system, even in the arcade folder.
#[test]
fn a_game_known_by_its_content_goes_to_its_own_system() {
    let mut env = Env::new();
    let rom = content("t2.gba");
    let dat = Dat {
        name: "test".into(),
        version: None,
        entries: vec![DatEntry {
            game: "Blocks (World)".into(),
            rom_name: "Blocks (World).gba".into(),
            size: rom.len() as u64,
            crc32: crc32fast::hash(&rom),
            sha1: None,
            serial: None,
            region: None,
        }],
    };
    env.lib.import_dat("gba", &dat, None).unwrap();
    env.put("tanks.zip", &["t1", "t2.gba"]);
    env.scan();
    assert_eq!(env.moves(), [mv("tanks.zip", "gba/tanks.zip", "gba")]);
}

/// A playlist keeps the files it names, a game folder everything below it.
#[test]
fn a_file_of_another_unit_is_not_taken_from_it() {
    let env = Env::new();
    env.put("dosgame/robots.zip", &["r1"]);
    write(&env.path("dosgame/GAME.EXE"), b"MZ");
    env.put("disks/robots.zip", &["r1"]);
    write(&env.path("disks/list.m3u"), b"robots.zip\n");
    let plan = env.plan();
    assert!(
        plan.units
            .iter()
            .all(|u| u.system.as_deref() != Some("arcade")),
        "{plan:#?}"
    );
}
