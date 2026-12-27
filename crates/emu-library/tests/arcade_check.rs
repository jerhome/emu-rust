//! 8.5: the check of the arcade archives against the list of each core (design v8.5 section 6) and the core kept for a
//! game (section 5), through the scan of small archives. Made-up lists in the two shapes of libretro-database.
//!
//! The catalog is process-wide: every test takes `LOCK` through `Env`, which puts the official one back.

mod common;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use common::{TestDir, zip_bytes};
use emu_library::ArcadeStatus::{
    BadName, BiosMissing, Complete, HardDisk, OtherVersion, ParentMissing, Unchecked, Unknown,
};
use emu_library::{
    ArcadeCheck, ArcadeGame, ArcadeStatus, Catalog, CustomSystemDraft, DefinitionOrigin, GameId,
    Library, ScanOptions, ScanReport, install_catalog, write_custom,
};

static LOCK: Mutex<()> = Mutex::new(());

struct Env {
    _guard: MutexGuard<'static, ()>,
    dir: TestDir,
    lib: Library,
}

impl Env {
    /// With the arcade machine and both lists.
    fn new() -> Self {
        let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        install_catalog(Catalog::official());
        let dir = TestDir::new();
        fs::create_dir(dir.path().join("roms")).unwrap();
        let systems = dir.path().join("systems");
        write_custom(&systems, &arcade(), &Catalog::official()).unwrap();
        install_catalog(Catalog::load(&systems).catalog);
        let env = Env {
            _guard: guard,
            lib: Library::open(&dir.path().join("library.sqlite")).unwrap().0,
            dir,
        };
        env.list("fbneo", &fbneo());
        env.list("mame2003_plus", &mame());
        env
    }

    fn path(&self, path: &str) -> PathBuf {
        path.split('/')
            .fold(self.dir.path().to_path_buf(), |p, c| p.join(c))
    }

    fn list(&self, core: &str, text: &str) {
        common::write(&self.path(&format!("lists/{core}.xml")), text.as_bytes());
    }

    /// An archive (`path` below the data folder) holding these files.
    fn put(&self, path: &str, files: &[&str]) {
        let data: Vec<Vec<u8>> = files.iter().map(|f| content(f)).collect();
        // Another name than in the list: only the content counts.
        let names: Vec<String> = files.iter().map(|f| format!("{f}.other")).collect();
        let entries: Vec<(&str, &[u8])> = names
            .iter()
            .zip(&data)
            .map(|(n, d)| (n.as_str(), &d[..]))
            .collect();
        let bytes = if path.ends_with(".7z") {
            sevenz::write(sevenz::Method::Lzma2, true, &entries, &[])
        } else {
            zip_bytes(&entries)
        };
        common::write(&self.path(path), &bytes);
    }

    fn remove(&self, path: &str) {
        fs::remove_file(self.path(path)).unwrap();
    }

    fn scan(&mut self) -> ScanReport {
        let options = ScanOptions {
            roots: vec![self.path("roms")],
            arcade_lists: Some(self.path("lists")),
            system_dir: Some(self.path("system")),
            ..ScanOptions::default()
        };
        self.lib
            .scan(&options, &common::never(), &mut |_| {})
            .unwrap()
    }

    fn id(&self, path: &str) -> GameId {
        let path = self.path(path);
        let games = self.lib.games().unwrap();
        games.iter().find(|g| g.path == path).expect("a game").id
    }

    fn game(&self, path: &str) -> ArcadeGame {
        self.lib
            .arcade_games()
            .unwrap()
            .remove(&self.id(path))
            .unwrap()
    }

    fn check(&self, path: &str, core: &str) -> ArcadeCheck {
        let mut checks = self.game(path).checks;
        checks.retain(|c| c.core == core);
        assert_eq!(checks.len(), 1, "{path}, {core}");
        checks.remove(0)
    }

    /// Scans, then the result for fbneo and for mame2003_plus: the status and what is missing.
    fn results(&mut self, path: &str) -> [Result_; 2] {
        self.scan();
        ["fbneo", "mame2003_plus"].map(|core| {
            let check = self.check(path, core);
            (check.status, check.missing)
        })
    }
}

type Result_ = (ArcadeStatus, Vec<String>);

fn is(status: ArcadeStatus, missing: &[&str]) -> Result_ {
    (status, missing.iter().map(|m| (*m).to_owned()).collect())
}

impl Drop for Env {
    fn drop(&mut self) {
        install_catalog(Catalog::official());
    }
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

/// `<rom>` of these files, with more attributes.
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

const GOOD: &str = "<driver status=\"good\"/>";

fn list_of(games: &[(&str, String)]) -> String {
    let mut text = String::from("<?xml version=\"1.0\"?>\n<datafile>\n");
    for (attributes, body) in games {
        writeln!(text, "<game {attributes}>{body}</game>").unwrap();
    }
    text + "</datafile>\n"
}

/// Tanks, its Japanese version, and Robots: three games of the same board, whose BIOS has several revisions.
fn fbneo() -> String {
    let own = |f: &[&str]| roms(f, "");
    let merged = |f: &[&str]| roms(f, "merge=\"x\"");
    let bios = ["bios-eu", "bios-us", "bios-fixed"];
    list_of(&[
        ("isbios=\"yes\" name=\"board\"", own(&bios)),
        (
            "name=\"tanks\" romof=\"board\"",
            own(&["t1", "t2"])
                + &merged(&bios)
                + "<rom name=\"pal\" size=\"4\" status=\"nodump\"/>"
                + GOOD,
        ),
        (
            "name=\"tanksj\" cloneof=\"tanks\" romof=\"tanks\"",
            own(&["tj1"]) + &merged(&["t2"]) + &merged(&bios) + GOOD,
        ),
        ("name=\"alone\"", own(&["a1"]) + GOOD),
    ])
}

/// The same games: the revisions of the BIOS carry `bios`, the fixed file does not.
fn mame() -> String {
    let own = |f: &[&str]| roms(f, "status=\"good\"");
    let merged = |f: &[&str]| roms(f, "merge=\"x\" status=\"good\"");
    let bios = roms(&["bios-eu"], "merge=\"x\" bios=\"euro\"")
        + &roms(&["bios-us"], "merge=\"x\" bios=\"us\"")
        + &merged(&["bios-fixed"]);
    list_of(&[
        (
            "runnable=\"no\" name=\"board\"",
            bios.replace("merge=\"x\"", ""),
        ),
        (
            "name=\"tanks\" romof=\"board\"",
            own(&["t1", "t2"]) + &bios + GOOD,
        ),
        (
            "name=\"tanksj\" cloneof=\"tanks\" romof=\"tanks\"",
            own(&["tj1"]) + &merged(&["t2"]) + &bios + GOOD,
        ),
        ("name=\"alone\"", own(&["a1"]) + GOOD),
    ])
}

const BIOS: &[&str] = &["bios-eu", "bios-fixed"];

#[test]
fn a_game_is_complete_with_its_parent_and_its_bios_beside_it() {
    let mut env = Env::new();
    env.put("roms/arcade/tanks.zip", &["t1", "t2"]);
    env.put("roms/arcade/tanksj.zip", &["tj1"]);
    env.put("roms/arcade/board.zip", BIOS);
    for game in ["roms/arcade/tanks.zip", "roms/arcade/tanksj.zip"] {
        assert_eq!(env.results(game), [is(Complete, &[]), is(Complete, &[])]);
    }
}

#[test]
fn what_is_missing_is_named_and_the_mark_goes_when_it_comes() {
    let mut env = Env::new();
    let game = "roms/arcade/tanksj.zip";
    env.put(game, &["tj1"]);
    // Every cause is named, the status is the first one.
    let both = is(ParentMissing, &["tanks.zip", "board.zip"]);
    assert_eq!(env.results(game), [both.clone(), both]);
    env.put("roms/arcade/tanks.zip", &["t1", "t2"]);
    let bios = is(BiosMissing, &["board.zip"]);
    assert_eq!(env.results(game), [bios.clone(), bios]);
    assert_eq!(env.scan().unchanged, 2);
    // Only another file came.
    env.put("roms/arcade/board.zip", BIOS);
    let report = env.scan();
    assert_eq!((report.unchanged, report.updated), (2, 0));
    assert_eq!(env.check(game, "fbneo").status, Complete);
    env.remove("roms/arcade/board.zip");
    assert_eq!(env.results(game)[0], is(BiosMissing, &["board.zip"]));
}

#[test]
fn an_archive_of_another_version_is_named_file_by_file() {
    let mut env = Env::new();
    env.put("roms/arcade/board.zip", BIOS);
    env.put("roms/arcade/tanks.zip", &["t1", "old t2"]);
    env.put("roms/arcade/tanksj.zip", &["tj1"]);
    let t2 = is(OtherVersion, &["t2"]);
    assert_eq!(
        env.results("roms/arcade/tanks.zip"),
        [t2.clone(), t2.clone()]
    );
    // The parent is there, without the file the clone takes from it.
    assert_eq!(env.results("roms/arcade/tanksj.zip"), [t2.clone(), t2]);
    env.put("roms/arcade/tanksj.zip", &["old"]);
    env.remove("roms/arcade/board.zip");
    let all = is(OtherVersion, &["board.zip", "tj1", "t2"]);
    assert_eq!(env.results("roms/arcade/tanksj.zip"), [all.clone(), all]);
}

#[test]
fn an_archive_that_holds_everything_needs_no_other() {
    let mut env = Env::new();
    let game = "roms/arcade/tanksj.zip";
    env.put(game, &["tj1", "t2", "bios-us", "bios-fixed"]);
    assert_eq!(env.results(game), [is(Complete, &[]), is(Complete, &[])]);
}

/// The lists name every revision of a BIOS, one is enough; only the one of MAME 2003-Plus tells the fixed files.
#[test]
fn one_revision_of_the_bios_is_enough() {
    let mut env = Env::new();
    let game = "roms/arcade/tanks.zip";
    env.put(game, &["t1", "t2"]);
    let missing = is(BiosMissing, &["board.zip"]);
    let complete = is(Complete, &[]);
    for (bios, expected) in [
        (&["bios-us", "bios-fixed"][..], [&complete, &complete]),
        (&["bios-eu"], [&complete, &missing]),
        (&["bios-fixed"], [&complete, &missing]),
        (&["other"], [&missing, &missing]),
    ] {
        env.put("roms/arcade/board.zip", bios);
        assert_eq!(env.results(game).each_ref(), expected, "{bios:?}");
    }
}

#[test]
fn the_folder_system_counts_for_finalburn_neo_only() {
    let mut env = Env::new();
    let game = "roms/arcade/tanksj.zip";
    env.put(game, &["tj1"]);
    env.put("roms/arcade/tanks.zip", &["t2"]);
    for (bios, found) in [
        ("system/board.zip", true),
        ("system/fbneo/board.zip", true),
        ("system/fbneo/board.7z", true),
        ("system/other/board.zip", false),
        ("roms/arcade/sub/board.zip", false),
    ] {
        env.put(bios, BIOS);
        let missing = is(BiosMissing, &["board.zip"]);
        let fbneo = if found {
            is(Complete, &[])
        } else {
            missing.clone()
        };
        assert_eq!(env.results(game), [fbneo, missing], "{bios}");
        env.remove(bios);
    }
    env.remove("roms/arcade/tanks.zip");
    env.put("system/fbneo/tanks.zip", &["t2"]);
    env.put("system/board.zip", BIOS);
    let [fbneo, mame] = env.results(game);
    assert_eq!((fbneo.0, mame.0), (Complete, ParentMissing));
}

#[test]
fn a_7z_counts_only_for_a_core_that_reads_it() {
    let mut env = Env::new();
    let game = "roms/arcade/tanksj.zip";
    env.put(game, &["tj1"]);
    env.put("roms/arcade/tanks.7z", &["t2"]);
    env.put("roms/arcade/board.7z", BIOS);
    let missing = is(ParentMissing, &["tanks.zip", "board.zip"]);
    assert_eq!(env.results(game), [is(Complete, &[]), missing]);
    env.put("roms/arcade/alone.7z", &["a1"]);
    assert_eq!(
        env.results("roms/arcade/alone.7z"),
        [is(Complete, &[]), is(Unchecked, &[])]
    );
}

#[test]
fn each_folder_is_a_collection_of_its_own() {
    let mut env = Env::new();
    env.put("roms/arcade/a/tanks.zip", &["t1", "t2"]);
    env.put("roms/arcade/a/board.zip", BIOS);
    env.put("roms/arcade/b/tanks.zip", &["t1", "t2"]);
    assert_eq!(env.results("roms/arcade/a/tanks.zip")[1].0, Complete);
    assert_eq!(env.results("roms/arcade/b/tanks.zip")[1].0, BiosMissing);
}

#[test]
fn what_cannot_be_known_is_never_a_mark() {
    let mut env = Env::new();
    let game = "roms/arcade/tanks.zip";
    env.put(game, &["t1", "t2"]);
    env.put("roms/arcade/homemade.zip", &["x"]);
    env.scan();
    // A list without the game says so; no list says nothing.
    let unknown = env.game("roms/arcade/homemade.zip").checks;
    assert!(
        unknown
            .iter()
            .all(|c| c.status == Unknown && c.title.is_none() && c.missing.is_empty())
    );
    assert_eq!(unknown.len(), 2);
    env.remove("lists/mame2003_plus.xml");
    env.scan();
    let checks = env.game(game).checks;
    assert_eq!(
        checks.iter().map(|c| c.core.as_str()).collect::<Vec<_>>(),
        ["fbneo"]
    );

    // A BIOS that cannot be read, beside the game or in `system/`.
    env.list("mame2003_plus", &mame());
    common::write(&env.path("roms/arcade/board.zip"), b"damaged");
    assert_eq!(env.results(game), [is(Unchecked, &[]), is(Unchecked, &[])]);
    let report = env.scan();
    assert_eq!(report.errors.len(), 1, "{report:?}");
    assert_eq!(report.errors[0].0, env.path("roms/arcade/board.zip"));
    env.remove("roms/arcade/board.zip");
    common::write(&env.path("system/board.zip"), b"damaged");
    assert_eq!(
        env.results(game),
        [is(Unchecked, &[]), is(BiosMissing, &["board.zip"])]
    );
    // It does not matter to a complete game.
    env.put("roms/arcade/board.zip", BIOS);
    assert_eq!(env.results(game), [is(Complete, &[]), is(Complete, &[])]);

    // A damaged archive never becomes a game, even read first as the parent of another one.
    env.put("roms/arcade/a/tanksj.zip", &["tj1"]);
    common::write(&env.path("roms/arcade/a/tanks.zip"), b"damaged");
    env.put("roms/arcade/a/z/tanks.zip", &["t1"]);
    let report = env.scan();
    assert_eq!((report.added, report.errors.len()), (2, 2), "{report:?}");
    assert_eq!(
        env.check("roms/arcade/a/tanksj.zip", "fbneo").status,
        Unchecked
    );
    fs::remove_dir_all(env.path("roms/arcade/a")).unwrap();

    // The archive of the game itself: its row and its titles stay.
    common::write(&env.path(game), b"damaged");
    assert_eq!(env.results(game), [is(Unchecked, &[]), is(Unchecked, &[])]);
    assert_eq!(env.check(game, "fbneo").title.as_deref(), Some("tanks"));
}

#[test]
fn a_hard_disk_a_poor_emulation_and_separate_sounds_are_told() {
    let mut env = Env::new();
    let game = |more: &str| roms(&["a1"], "") + more;
    env.list(
        "mame2003_plus",
        &list_of(&[
            (
                "name=\"disky\"",
                game("<disk name=\"d\"/><driver status=\"good\"/>"),
            ),
            (
                "name=\"poor\"",
                game("<driver>poor</driver><driver status=\"preliminary\"/>"),
            ),
            (
                "name=\"loud\"",
                game("<sample name=\"boom\"/><driver status=\"good\"/>"),
            ),
            (
                "name=\"loudj\" sampleof=\"Loud\"",
                game("<sample name=\"boom\"/>"),
            ),
            ("name=\"quiet\" sampleof=\"loud\"", game("")),
            (
                "name=\"odd\" sampleof=\"../x\"",
                game("<sample name=\"boom\"/>"),
            ),
        ]),
    );
    let names = ["disky", "poor", "loud", "loudj", "quiet", "odd"];
    for name in names {
        env.put(&format!("roms/arcade/{name}.zip"), &["a1"]);
    }
    env.scan();
    let found = names.map(|name| {
        let check = env.check(&format!("roms/arcade/{name}.zip"), "mame2003_plus");
        (check.status, check.poor, check.samples)
    });
    let samples = |name: &str| Some(name.to_owned());
    assert_eq!(
        found,
        [
            (HardDisk, false, None),
            (Complete, true, None),
            (Complete, false, samples("loud")),
            (Complete, false, samples("loud")),
            (Complete, false, None),
            // Not a name: as if it were not there.
            (Complete, false, samples("odd")),
        ]
    );
}

/// `psarc95`: a parent the list does not describe, sometimes behind another one.
#[test]
fn a_parent_the_list_does_not_describe_is_a_bios() {
    let mut env = Env::new();
    env.list(
        "mame2003_plus",
        &list_of(&[
            (
                "name=\"brave\" romof=\"psarc95\"",
                roms(&["b1"], "") + &roms(&["ps"], "merge=\"ps\""),
            ),
            (
                "name=\"bravej\" romof=\"brave\"",
                roms(&["bj1"], "") + &roms(&["b1"], "merge=\"b1\""),
            ),
        ]),
    );
    env.put("roms/arcade/brave.zip", &["b1"]);
    env.put("roms/arcade/bravej.zip", &["bj1"]);
    for game in ["roms/arcade/brave.zip", "roms/arcade/bravej.zip"] {
        assert_eq!(env.results(game)[1], is(BiosMissing, &["psarc95.zip"]));
    }
    env.put("roms/arcade/psarc95.zip", &["anything"]);
    for game in ["roms/arcade/brave.zip", "roms/arcade/bravej.zip"] {
        assert_eq!(env.results(game)[1], is(Complete, &[]));
    }
}

/// A BIOS the list does not describe, there but unreadable: nobody knows.
#[test]
fn an_undescribed_parent_that_cannot_be_read_is_not_a_bios_found() {
    let mut env = Env::new();
    env.list(
        "mame2003_plus",
        &list_of(&[("name=\"brave\" romof=\"psarc95\"", roms(&["b1"], ""))]),
    );
    let game = "roms/arcade/brave.zip";
    env.put(game, &["b1"]);
    common::write(&env.path("roms/arcade/psarc95.zip"), b"damaged");
    assert_eq!(env.results(game)[1], is(Unchecked, &[]));
}

// ---- the case of the names ----

/// Whether the disk of the test tells `a` from `A`: Linux in general, neither macOS nor Windows.
fn tells_case(env: &Env) -> bool {
    !env.path("ROMS").exists()
}

/// FinalBurn Neo compares the name of the game with `strcmp`, on every system. MAME 2003-Plus ignores the case there,
/// then opens the name of its list: only the disk decides.
#[test]
fn a_game_named_in_capitals_is_told_with_the_name_to_give() {
    let mut env = Env::new();
    let bad = |name: &str| is(BadName, &[name]);
    let by_disk = if tells_case(&env) {
        bad("alone.zip")
    } else {
        is(Complete, &[])
    };
    for file in ["Alone.zip", "ALONE.ZIP"] {
        let path = format!("roms/arcade/{file}");
        env.put(&path, &["a1"]);
        assert_eq!(
            env.results(&path),
            [bad("alone.zip"), by_disk.clone()],
            "{file}"
        );
        assert_eq!(env.check(&path, "fbneo").title.as_deref(), Some("alone"));
        // Never renamed.
        let names = fs::read_dir(env.path("roms/arcade")).unwrap();
        let names: Vec<_> = names.map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, [file]);
        env.remove(&path);
    }
    env.put("roms/arcade/Alone.7z", &["a1"]);
    assert_eq!(
        env.results("roms/arcade/Alone.7z"),
        [bad("alone.7z"), is(Unchecked, &[])]
    );
    // Only the extension: the name is right for both cores.
    env.put("roms/arcade/a/alone.ZIP", &["a1"]);
    assert_eq!(
        env.results("roms/arcade/a/alone.ZIP"),
        [by_disk.clone(), by_disk]
    );
}

#[test]
fn another_problem_comes_before_the_name() {
    let mut env = Env::new();
    let game = "roms/arcade/Tanks.zip";
    env.put(game, &["t1", "t2"]);
    let bios = is(BiosMissing, &["board.zip"]);
    assert_eq!(env.results(game), [bios.clone(), bios]);
    env.put(game, &["t1"]);
    assert_eq!(env.results(game)[0], is(OtherVersion, &["board.zip", "t2"]));
    common::write(&env.path(game), b"damaged");
    assert_eq!(env.results(game)[0], is(Unchecked, &[]));
}

/// A core opens `board.zip`: whether `Board.zip` answers to that name is up to the disk.
#[test]
fn a_parent_or_a_bios_counts_under_the_name_the_disk_gives_it() {
    let mut env = Env::new();
    let game = "roms/arcade/tanksj.zip";
    env.put(game, &["tj1"]);
    env.put("roms/arcade/Tanks.zip", &["t1", "t2"]);
    env.put("roms/arcade/BOARD.ZIP", BIOS);
    let expected = if tells_case(&env) {
        is(ParentMissing, &["tanks.zip", "board.zip"])
    } else {
        is(Complete, &[])
    };
    assert_eq!(env.results(game), [expected.clone(), expected]);

    env.remove("roms/arcade/Tanks.zip");
    env.remove("roms/arcade/BOARD.ZIP");
    env.put("roms/arcade/tanks.zip", &["t1", "t2"]);
    for bios in ["system/Board.zip", "system/fbneo/Board.7z"] {
        env.put(bios, BIOS);
        let missing = is(BiosMissing, &["board.zip"]);
        let fbneo = if tells_case(&env) {
            missing.clone()
        } else {
            is(Complete, &[])
        };
        assert_eq!(env.results(game), [fbneo, missing], "{bios}");
        env.remove(bios);
    }
}

/// Two names that only the case tells: a core opens the right one, whatever the other holds.
#[test]
fn the_right_name_wins_over_the_same_in_capitals() {
    let mut env = Env::new();
    if !tells_case(&env) {
        return;
    }
    env.put("roms/arcade/tanks.zip", &["t1", "t2"]);
    env.put("roms/arcade/board.zip", BIOS);
    env.put("roms/arcade/Board.zip", &["other"]);
    env.put("roms/arcade/Tanks.zip", &["old"]);
    let complete = is(Complete, &[]);
    assert_eq!(
        env.results("roms/arcade/tanks.zip"),
        [complete.clone(), complete.clone()]
    );
    env.put("roms/arcade/board.zip", &["other"]);
    env.put("roms/arcade/Board.zip", BIOS);
    let missing = is(BiosMissing, &["board.zip"]);
    assert_eq!(
        env.results("roms/arcade/tanks.zip"),
        [missing.clone(), missing]
    );
}

/// A list is untrusted: parents in a loop, a long chain, thousands of missing files, a game without any file.
#[test]
fn a_hostile_list_gives_a_bounded_answer() {
    let mut env = Env::new();
    let many: Vec<String> = (0..2_000).map(|n| format!("f{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let link = |n: usize| roms(&[&format!("c{n}")], "");
    let mut games = vec![
        ("name=\"loop\" romof=\"pool\"".to_owned(), roms(&["a1"], "")),
        ("name=\"pool\" romof=\"loop\"".to_owned(), roms(&["a1"], "")),
        ("name=\"self\" romof=\"self\"".to_owned(), roms(&["a1"], "")),
        ("name=\"many\"".to_owned(), roms(&many, "")),
        ("name=\"none\"".to_owned(), String::new()),
        (
            "name=\"bad\"".to_owned(),
            "<rom name=\"r\" size=\"-1\" crc=\"zz\"/>".to_owned(),
        ),
    ];
    games.extend((0..50).map(|n| (format!("name=\"g{n}\" romof=\"g{}\"", n + 1), link(n))));
    let games: Vec<(&str, String)> = games.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
    env.list("fbneo", &list_of(&games));
    for name in ["loop", "self", "many", "none", "bad"] {
        env.put(&format!("roms/arcade/{name}.zip"), &["a1"]);
    }
    env.put("roms/arcade/g0.zip", &["c0"]);
    env.scan();
    let status = |name: &str| {
        let check = env.check(&format!("roms/arcade/{name}.zip"), "fbneo");
        (check.status, check.missing.len())
    };
    assert_eq!(status("loop"), (Complete, 0));
    assert_eq!(status("self"), (Complete, 0));
    assert_eq!(status("many"), (OtherVersion, 20));
    assert_eq!(status("none"), (Unchecked, 0));
    assert_eq!(status("bad"), (Unchecked, 0));
    assert_eq!(status("g0"), (Complete, 0));
}

#[test]
fn a_new_title_keeps_the_check() {
    let mut env = Env::new();
    let game = "roms/arcade/tanks.zip";
    env.put(game, &["t1", "t2"]);
    let missing = is(BiosMissing, &["board.zip"]);
    assert_eq!(env.results(game)[0], missing);
    let titled = fbneo().replace(
        "<game name=\"tanks\" romof=\"board\">",
        "<game name=\"tanks\" romof=\"board\"><description>Tanks (World)</description>",
    );
    env.list("fbneo", &titled);
    assert_eq!(env.results(game)[0], missing);
    assert_eq!(
        env.check(game, "fbneo").title.as_deref(),
        Some("Tanks (World)")
    );
}

// ---- the core kept for a game ----

#[test]
fn a_kept_core_is_read_back_changed_and_dropped() {
    let mut env = Env::new();
    env.put("roms/arcade/tanks.zip", &["t1"]);
    env.scan();
    let id = env.id("roms/arcade/tanks.zip");
    for core in [Some("mame2003_plus"), Some("fbneo"), None, None] {
        env.lib.set_arcade_core(id, core).unwrap();
        assert_eq!(env.game("roms/arcade/tanks.zip").kept_core.as_deref(), core);
    }
    // Unknown id: nothing, like the favourite.
    env.lib
        .set_arcade_core(GameId(id.0 + 1000), Some("fbneo"))
        .unwrap();
    env.lib.set_arcade_core(GameId(id.0 + 1000), None).unwrap();
    assert_eq!(env.lib.arcade_games().unwrap().len(), 1);
}

/// Without a favourite nor a play: the kept core alone is worth keeping.
#[test]
fn a_kept_core_follows_a_moved_archive() {
    let mut env = Env::new();
    let (from, to) = ("roms/arcade/tanks.zip", "roms/arcade/sub/tanks.zip");
    env.put(from, &["t1"]);
    env.scan();
    let id = env.id(from);
    env.lib.set_arcade_core(id, Some("mame2003_plus")).unwrap();
    fs::create_dir_all(env.path("roms/arcade/sub")).unwrap();
    fs::rename(env.path(from), env.path(to)).unwrap();
    assert_eq!(env.scan().moved, 1);
    assert_eq!(env.id(to), id);
    assert_eq!(env.game(to).kept_core.as_deref(), Some("mame2003_plus"));
    assert_eq!(env.game(to).checks.len(), 2);
}

/// A scan killed before it merged the two rows, then a core kept for the new row, the old one, or both.
#[test]
fn a_kept_core_survives_a_move_cut_before_its_merge() {
    for (old_core, new_core, kept) in [
        (Some("fbneo"), None, "fbneo"),
        (None, Some("mame2003_plus"), "mame2003_plus"),
        (Some("fbneo"), Some("mame2003_plus"), "mame2003_plus"),
    ] {
        for favorite in [false, true] {
            let mut env = Env::new();
            let (from, to) = ("roms/arcade/tanks.zip", "roms/arcade/sub/tanks.zip");
            for path in [from, to] {
                env.put(path, &["t1"]);
                common::set_mtime(&env.path(path), 1_000_000_000);
            }
            env.scan();
            let [old, new] = [from, to].map(|p| env.id(p));
            env.lib.set_arcade_core(old, old_core).unwrap();
            env.lib.set_arcade_core(new, new_core).unwrap();
            env.lib.set_favorite(old, favorite).unwrap();
            env.remove(from);
            rusqlite::Connection::open(env.path("library.sqlite"))
                .unwrap()
                .execute("UPDATE game SET scan_pending = 1 WHERE id = ?1", [new.0])
                .unwrap();
            let report = env.scan();
            assert_eq!((report.moved, report.removed), (1, 0), "{report:?}");
            assert_eq!(env.game(to).kept_core.as_deref(), Some(kept));
            assert_eq!(env.lib.games().unwrap()[0].favorite, favorite);
        }
    }
}

/// Time of a first scan, then of a scan where nothing changed: `EMU_ARCADE_LISTS=<folder of <core>.xml>`.
#[test]
#[ignore = "a measure; needs the real lists; run with --release --nocapture"]
fn time_to_scan_5000_small_archives() {
    let mut env = Env::new();
    let real = PathBuf::from(std::env::var_os("EMU_ARCADE_LISTS").expect("EMU_ARCADE_LISTS"));
    let mut names = std::collections::BTreeSet::new();
    for core in ["fbneo", "mame2003_plus"] {
        let text = fs::read_to_string(real.join(format!("{core}.xml"))).unwrap();
        env.list(core, &text);
        for line in text.lines().filter(|l| l.contains("<game ")) {
            let name = line
                .split(" name=\"")
                .nth(1)
                .and_then(|n| n.split('"').next());
            names.extend(name.map(str::to_owned));
        }
    }
    // 20 files in each, about what a real archive holds.
    let files: Vec<String> = (0..20).map(|n| format!("f{n}")).collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    for name in names.iter().step_by(names.len() / 5_000).take(5_000) {
        env.put(&format!("roms/arcade/{name}.zip"), &files);
    }
    for scan in ["first", "unchanged"] {
        let start = std::time::Instant::now();
        let report = env.scan();
        let (added, same) = (report.added, report.unchanged);
        println!(
            "{scan} scan: {:?} ({added} added, {same} unchanged)",
            start.elapsed()
        );
    }
}
