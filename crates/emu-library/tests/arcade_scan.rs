//! 8.5: the arcade machine (design v8.5 sections 1, 4 and 5), through the public API only: a definition written and
//! published, small archives in a temporary `roms/`, short made-up lists in the two shapes of libretro-database, then
//! what the scan lists and reports. No real game, no real list.
//!
//! The catalog is process-wide: every test takes `LOCK` through `Env`, which puts the official one back.

mod common;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use common::{TestDir, noise, zip_bytes};
use emu_library::{
    ArcadeCheck, ArcadeGame, ArcadeStatus, Catalog, CoverKind, CoverState, CustomSystemDraft, Dat,
    DatEntry, DatSource, DefinitionError, DefinitionOrigin, Game, GameId, Identification, Library,
    LibraryError, OpenOutcome, ScanOptions, ScanReport, arcade_cores, custom_games_on_disk,
    custom_text, install_catalog, parse_custom, proposed_id, write_custom,
};
use rusqlite::Connection;

static LOCK: Mutex<()> = Mutex::new(());

/// A temporary data folder and its library; holds the process-wide catalog for its lifetime.
struct Env {
    _guard: MutexGuard<'static, ()>,
    _dir: TestDir,
    roms: PathBuf,
    systems: PathBuf,
    lists: PathBuf,
    lib: Library,
}

impl Env {
    fn new() -> Self {
        let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        install_catalog(Catalog::official());
        let dir = TestDir::new();
        let roms = dir.path().join("roms");
        fs::create_dir(&roms).unwrap();
        Env {
            _guard: guard,
            roms,
            systems: dir.path().join("systems"),
            lists: dir.path().join("lists"),
            lib: Library::open(&dir.path().join("library.sqlite")).unwrap().0,
            _dir: dir,
        }
    }

    /// With the arcade machine and both lists.
    fn with_arcade() -> Self {
        let env = Env::new();
        env.add(&arcade());
        env.list("fbneo", FBNEO);
        env.list("mame2003_plus", MAME);
        env
    }

    fn list(&self, core: &str, text: &str) {
        common::write(&self.lists.join(format!("{core}.xml")), text.as_bytes());
    }

    fn put(&self, path: &[&str], data: &[u8]) -> PathBuf {
        let path = path.iter().fold(self.roms.clone(), |p, c| p.join(c));
        common::write(&path, data);
        path
    }

    /// An archive holding one file of an arcade board.
    fn put_set(&self, path: &[&str]) -> PathBuf {
        self.put(path, &set())
    }

    fn scan(&mut self) -> ScanReport {
        let roms = self.roms.clone();
        self.scan_root(&roms)
    }

    fn scan_root(&mut self, root: &Path) -> ScanReport {
        let options = ScanOptions {
            roots: vec![root.to_path_buf()],
            arcade_lists: Some(self.lists.clone()),
            ..ScanOptions::default()
        };
        self.lib
            .scan(&options, &common::never(), &mut |_| {})
            .unwrap()
    }

    /// A box found and kept for a game.
    fn give_cover(&mut self, id: GameId, path: &str) {
        let state = CoverState::Cached {
            path: path.into(),
            source: "libretro".into(),
        };
        self.lib.set_cover(id, CoverKind::Boxart, &state).unwrap();
    }

    fn has_cover(&self, id: GameId) -> bool {
        self.lib.cover(id, CoverKind::Boxart).unwrap().is_some()
    }

    fn sql(&self, sql: &str) {
        let db = self.systems.with_file_name("library.sqlite");
        Connection::open(db).unwrap().execute_batch(sql).unwrap();
    }

    fn rename(&self, from: &[&str], to: &[&str]) {
        let path = |p: &[&str]| p.iter().fold(self.roms.clone(), |r, c| r.join(c));
        fs::create_dir_all(path(to).parent().unwrap()).unwrap();
        fs::rename(path(from), path(to)).unwrap();
    }

    fn games(&self) -> Vec<Game> {
        self.lib.games().unwrap()
    }

    /// `(path below roms/ with `/`, system, title)` of every game, sorted.
    fn listed(&self) -> Vec<(String, String, String)> {
        let mut all: Vec<_> = self
            .games()
            .into_iter()
            .map(|g| (rel(&self.roms, &g.path), g.system, g.title))
            .collect();
        all.sort();
        all
    }

    fn game(&self, name: &str) -> Game {
        let mut games = self.games();
        games.retain(|g| g.path.file_name().unwrap() == name);
        assert_eq!(games.len(), 1, "{name}: {games:#?}");
        games.remove(0)
    }

    /// Writes a definition and publishes the catalog, as the application does.
    fn add(&self, draft: &CustomSystemDraft) -> PathBuf {
        let file = write_custom(&self.systems, draft, &Catalog::load(&self.systems).catalog);
        let loaded = Catalog::load(&self.systems);
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        install_catalog(loaded.catalog);
        file.unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        install_catalog(Catalog::official());
    }
}

fn rel(root: &Path, path: &Path) -> String {
    let parts: Vec<String> = path
        .strip_prefix(root)
        .unwrap()
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}

fn row(path: &str, system: &str, title: &str) -> (String, String, String) {
    (path.into(), system.into(), title.into())
}

fn set() -> Vec<u8> {
    zip_bytes(&[("tanks.1a", b"program"), ("tanks.2a", b"graphics")])
}

/// Shape of the FinalBurn Neo list.
const FBNEO: &str = r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//FinalBurn Neo//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header><name>FinalBurn Neo - Arcade Games</name></header>
	<game isbios="yes" name="demobios" sourcefile="demo/d_demo.cpp">
		<description>Demo System</description>
		<rom name="sp-s2.sp1" size="131072" crc="9036d879"/>
	</game>
	<game name="tanks" sourcefile="demo/d_tanks.cpp">
		<description>Tanks &amp; Bombs (World)</description>
		<rom name="tanks.1a" size="7" crc="1f6cadad"/>
	</game>
	<game name="tanksj" cloneof="tanks" romof="tanks" sourcefile="demo/d_tanks.cpp">
		<description>Tanks &amp; Bombs (Japan)</description>
		<rom name="tanksj.1a" size="7" crc="2f6cadad"/>
	</game>
</datafile>
"#;

/// Shape of the MAME 2003-Plus list: a game of its own, one under another title, a BIOS.
const MAME: &str = r#"<?xml version="1.0"?>
<!DOCTYPE mame [
<!ELEMENT mame (game+)>
]>
<mame>
	<game name="tanks">
		<description>Tanks and Bombs</description>
		<driver>tanks</driver>
		<rom name="tanks.1a" size="7" crc="1f6cadad" region="cpu1" offset="0"/>
	</game>
	<game name="robots">
		<description>Robots (Japan set 1)</description>
	</game>
	<game runnable="no" name="otherbios">
		<description>Other System</description>
	</game>
</mame>
"#;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn arcade() -> CustomSystemDraft {
    CustomSystemDraft {
        id: "arcade".into(),
        name: "Arcade".into(),
        database: None,
        extensions: strings(&["zip", "7z"]),
        dats: Vec::new(),
        screenscraper: None,
        igdb: None,
        cores: strings(&["fbneo"]),
        ignored_firmware: Vec::new(),
        computer: false,
        origin: DefinitionOrigin {
            core: "fbneo".into(),
            info_name: Some("Arcade (Fictional Core)".into()),
            created_by: "8.5.0".into(),
            created_unix: 1_764_028_800,
        },
    }
}

// ---- definition ----

#[test]
fn the_arcade_definition_has_its_own_format_and_is_read_back() {
    let env = Env::new();
    let file = env.add(&arcade());
    let expected = r#"format = 3
render = "software"

[system]
id = "arcade"
name = "Arcade"
extensions = ["zip", "7z"]
dat = []

[cores]
list = ["fbneo"]
ignored_firmware = []

[origin]
core = "fbneo"
info_name = "Arcade (Fictional Core)"
created_by = "8.5.0"
created_unix = 1764028800
"#;
    assert_eq!(fs::read_to_string(file).unwrap(), expected);
    let catalog = Catalog::load(&env.systems).catalog;
    assert_eq!(
        CustomSystemDraft::from_custom(&catalog, "arcade"),
        Some(arcade())
    );
    assert!(catalog.system("arcade").unwrap().is_arcade());
    assert!(
        !catalog
            .systems()
            .iter()
            .any(|s| s.id != "arcade" && s.is_arcade())
    );
}

/// The error of the arcade definition whose text is changed.
fn refused(from: &str, to: &str) -> DefinitionError {
    let text = custom_text(&arcade()).unwrap();
    assert!(text.contains(from), "{text}");
    parse_custom(&text.replace(from, to)).unwrap_err()
}

#[test]
fn an_arcade_definition_is_refused_when_it_is_not_exactly_one() {
    use DefinitionError as E;
    let extensions = r#"["zip", "7z"]"#;
    let forbidden = |ext: &str| E::ForbiddenExtension(ext.into());
    assert_eq!(refused("format = 3", "format = 5"), E::NewerFormat(5));
    assert_eq!(refused("format = 3", "format = 4"), forbidden("zip"));
    assert_eq!(refused("format = 3", "format = 1"), forbidden("zip"));
    assert_eq!(refused("format = 3", "format = 2"), forbidden("zip"));
    assert_eq!(
        refused(extensions, r#"["zip", "7z", "neo"]"#),
        forbidden("neo")
    );
    assert!(matches!(
        refused(extensions, r#"["zip"]"#),
        E::InvalidExtension(_)
    ));
    assert_eq!(
        refused(r#"id = "arcade""#, r#"id = "arcades""#),
        E::InvalidId
    );
    for (line, field) in [
        (r#"database = "MAME""#, "database"),
        ("screenscraper = 75", "screenscraper"),
        ("igdb = 52", "igdb"),
    ] {
        let name = r#"name = "Arcade""#;
        assert_eq!(
            refused(name, &format!("{name}\n{line}")),
            E::NotForArcade(field)
        );
    }
    assert_eq!(
        refused("dat = []", r#"dat = ["no-intro"]"#),
        E::NotForArcade("dat")
    );
}

#[test]
fn the_arcade_machine_takes_32_cores_and_the_others_8() {
    let cores = |n: usize| -> Vec<String> { (0..n).map(|i| format!("core{i}")).collect() };
    let mut machine = arcade();
    machine.cores = cores(32);
    assert!(custom_text(&machine).is_ok());
    machine.cores = cores(33);
    assert_eq!(custom_text(&machine), Err(DefinitionError::TooManyCores));
    let mut other = cartridges("demo");
    other.cores = cores(9);
    assert_eq!(custom_text(&other), Err(DefinitionError::TooManyCores));
}

fn cartridges(id: &str) -> CustomSystemDraft {
    CustomSystemDraft {
        id: id.into(),
        name: "Old Cabinet".into(),
        extensions: strings(&["neo"]),
        ..arcade()
    }
}

#[test]
fn a_new_machine_of_another_kind_never_takes_the_id_of_the_arcade() {
    let env = Env::new();
    let create = |draft: &CustomSystemDraft| {
        write_custom(&env.systems, draft, &Catalog::load(&env.systems).catalog)
    };
    assert!(matches!(
        create(&cartridges("arcade")),
        Err(LibraryError::Definition(DefinitionError::ReservedId))
    ));
    assert_eq!(proposed_id(None, "Arcade", &|_| false), "arcade2");
    // Nor replaces the arcade machine once it exists.
    env.add(&arcade());
    assert!(matches!(
        create(&cartridges("arcade")),
        Err(LibraryError::Definition(DefinitionError::ReservedId))
    ));
}

/// Written by a version before 8.5: still valid, and the arcade machine names it rather than replacing it.
#[test]
fn a_machine_that_already_has_the_id_stays_and_the_arcade_is_refused() {
    let env = Env::new();
    let text = custom_text(&cartridges("demo"))
        .unwrap()
        .replace(r#"id = "demo""#, r#"id = "arcade""#);
    let file = env.systems.join("arcade.toml");
    common::write(&file, text.as_bytes());
    let loaded = Catalog::load(&env.systems);
    assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
    assert!(!loaded.catalog.system("arcade").unwrap().is_arcade());
    let refusal = write_custom(&env.systems, &arcade(), &loaded.catalog).unwrap_err();
    assert!(refusal.to_string().contains("Old Cabinet"), "{refusal}");
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    // Its own settings can still be edited.
    let mut edited = cartridges("arcade");
    edited.name = "Older Cabinet".into();
    write_custom(&env.systems, &edited, &loaded.catalog).unwrap();
}

#[test]
fn the_cores_with_a_list_come_first() {
    let mut cores = Vec::new();
    for core in [
        "mame2010",
        "mame2003_plus",
        "fbalpha2012",
        "fbneo",
        "mame2010",
    ] {
        cores = arcade_cores(&cores, core);
    }
    assert_eq!(cores, ["fbneo", "mame2003_plus", "mame2010", "fbalpha2012"]);
}

/// Formats 1 and 2 as 8.4 wrote them, byte for byte: read, then written again.
#[test]
fn the_definitions_of_8_4_keep_their_bytes() {
    let cartridges = r#"format = 1
render = "software"

[system]
id = "pcengine"
name = "PC Engine"
database = "NEC - PC Engine - TurboGrafx 16"
extensions = ["pce", "sgx"]
dat = ["no-intro"]
screenscraper = 31
igdb = 86

[cores]
list = ["mednafen_pce_fast"]
ignored_firmware = ["syscard3.pce"]

[origin]
core = "mednafen_pce_fast"
info_name = "NEC PC Engine (Beetle PCE FAST)"
created_by = "8.4.0"
created_unix = 1766700000
"#;
    let discs = r#"format = 2
render = "software"

[system]
id = "pcenginecd"
name = "PC Engine CD"
database = "NEC - PC Engine CD - TurboGrafx-CD"
extensions = ["cue", "chd", "iso"]
dat = ["redump"]

[cores]
list = ["mednafen_pce"]
ignored_firmware = []

[origin]
core = "mednafen_pce"
created_by = "8.4.0"
created_unix = 1766700000
"#;
    for text in [cartridges, discs] {
        assert_eq!(custom_text(&parse_custom(text).unwrap()).unwrap(), text);
    }
}

#[test]
fn deleting_the_arcade_machine_sees_its_archives_without_opening_them() {
    let env = Env::new();
    env.add(&arcade());
    let roms = env.systems.with_file_name("roms");
    let folder = roms.join("arcade");
    for name in ["broken.zip", "other.7z", "notes.txt"] {
        common::write(&folder.join(name), b"not an archive");
    }
    common::write(&folder.join("set").join("sub.ZIP"), b"not an archive");
    let games =
        custom_games_on_disk(&roms, &Catalog::load(&env.systems).catalog, "arcade", 10).unwrap();
    assert_eq!(
        games,
        [
            folder.join("broken.zip"),
            folder.join("other.7z"),
            folder.join("set").join("sub.ZIP")
        ]
    );
}

// ---- scan: what is listed ----

#[test]
fn an_archive_gets_the_title_of_the_first_list_that_knows_its_name() {
    let mut env = Env::with_arcade();
    for name in ["tanks.zip", "tanksj.zip", "robots.zip", "homemade.zip"] {
        env.put_set(&["arcade", name]);
    }
    let report = env.scan();
    assert_eq!(
        env.listed(),
        [
            row("arcade/homemade.zip", "arcade", "homemade"),
            row("arcade/robots.zip", "arcade", "Robots (Japan set 1)"),
            row("arcade/tanks.zip", "arcade", "Tanks & Bombs (World)"),
            row("arcade/tanksj.zip", "arcade", "Tanks & Bombs (Japan)"),
        ]
    );
    assert_eq!((report.added, report.unchanged), (4, 0), "{report:?}");
    assert!(report.errors.is_empty(), "{report:?}");
    let tanks = env.game("tanks.zip");
    assert_eq!(tanks.identification, Identification::Name);
    assert_eq!((tanks.entry, tanks.crc32, tanks.sha1), (None, None, None));
    assert_eq!(tanks.size, set().len() as u64);
    let homemade = env.game("homemade.zip");
    assert_eq!(homemade.identification, Identification::Unknown);

    let report = env.scan();
    assert_eq!(
        (
            report.added,
            report.updated,
            report.unchanged,
            report.removed
        ),
        (0, 0, 4, 0),
        "{report:?}"
    );
}

#[test]
fn a_bios_is_no_game_once_a_list_says_so() {
    let mut env = Env::with_arcade();
    fs::remove_dir_all(&env.lists).unwrap();
    env.put_set(&["arcade", "demobios.zip"]);
    env.put_set(&["arcade", "otherbios.zip"]);
    env.put_set(&["arcade", "tanks.zip"]);
    // Without any list, it is an archive like another.
    let report = env.scan();
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(
        env.listed(),
        [
            row("arcade/demobios.zip", "arcade", "demobios"),
            row("arcade/otherbios.zip", "arcade", "otherbios"),
            row("arcade/tanks.zip", "arcade", "tanks"),
        ]
    );
    // The lists arrive: titles change without any changed file, and the row of the game keeps its data.
    let tanks = env.game("tanks.zip").id;
    env.lib.set_favorite(tanks, true).unwrap();
    env.list("fbneo", FBNEO);
    env.list("mame2003_plus", MAME);
    let report = env.scan();
    assert_eq!((report.updated, report.removed), (1, 2), "{report:?}");
    let games = env.games();
    assert_eq!(games.len(), 1);
    assert_eq!((games[0].id, games[0].favorite), (tanks, true));
    assert_eq!(games[0].title, "Tanks & Bombs (World)");
    assert_eq!(env.scan().unchanged, 1);
}

#[test]
fn sub_folders_7z_and_capital_letters_are_read() {
    let mut env = Env::with_arcade();
    env.put_set(&["arcade", "fbneo", "tanks.zip"]);
    env.put_set(&["arcade", "mame", "TANKSJ.ZIP"]);
    let files: &[(&str, &[u8])] = &[("robots.1", b"program")];
    let archive = sevenz::write(sevenz::Method::Lzma2, true, files, &[]);
    env.put(&["arcade", "robots.7z"], &archive);
    env.scan();
    assert_eq!(
        env.listed(),
        [
            row("arcade/fbneo/tanks.zip", "arcade", "Tanks & Bombs (World)"),
            row("arcade/mame/TANKSJ.ZIP", "arcade", "Tanks & Bombs (Japan)"),
            row("arcade/robots.7z", "arcade", "Robots (Japan set 1)"),
        ]
    );
}

#[test]
fn only_archives_of_the_folder_are_arcade_games() {
    let mut env = Env::with_arcade();
    let gb = zip_bytes(&[("Game.gb", &noise(4096, 1))]);
    env.put(&["tanks.zip"], &gb);
    env.put(&["gb", "arcade", "tanks.zip"], &gb);
    env.put(&["dos", "arcade", "tanks.zip"], &gb);
    env.put(&["arcade", "snes", "tanks.zip"], &gb);
    // The hard disk of a game, a cartridge, a text.
    env.put(&["arcade", "tanks", "tanks.chd"], b"disk");
    env.put(&["arcade", "Lost.gb"], &noise(4096, 2));
    env.put(&["arcade", "readme.txt"], b"text");
    let report = env.scan();
    assert_eq!(
        env.listed(),
        [
            row("arcade/snes/tanks.zip", "arcade", "Tanks & Bombs (World)"),
            row("dos/arcade/tanks.zip", "dos", "tanks"),
            row("gb/arcade/tanks.zip", "gb", "tanks"),
            row("tanks.zip", "gb", "tanks"),
        ]
    );
    assert_eq!(report.unclassified, 0, "{report:?}");
    assert!(report.errors.is_empty(), "{report:?}");
}

#[test]
fn the_name_of_the_root_counts_after_the_folders_below() {
    let mut env = Env::with_arcade();
    let sfc = zip_bytes(&[("Game.sfc", &noise(4096, 1))]);
    env.put_set(&["arcade", "tanks.zip"]);
    env.put_set(&["arcade", "sets", "robots.zip"]);
    env.put(&["arcade", "snes", "tanksj.zip"], &sfc);
    env.put(&["snes", "arcade", "robots.zip"], &sfc);
    let arcade = env.roms.join("arcade");
    env.scan_root(&arcade);
    assert_eq!(
        env.listed(),
        [
            row("arcade/sets/robots.zip", "arcade", "Robots (Japan set 1)"),
            row("arcade/snes/tanksj.zip", "snes", "tanksj"),
            row("arcade/tanks.zip", "arcade", "Tanks & Bombs (World)"),
        ]
    );
    env.lib = Library::open_in_memory().unwrap();
    let snes = env.roms.join("snes");
    env.scan_root(&snes);
    assert_eq!(
        env.listed(),
        [row("snes/arcade/robots.zip", "snes", "robots")]
    );
}

#[test]
fn a_damaged_archive_is_reported_and_keeps_its_game() {
    let mut env = Env::with_arcade();
    env.put(&["arcade", "robots.zip"], b"not an archive");
    env.put(&["arcade", "robots.7z"], b"not an archive");
    let tanks = env.put_set(&["arcade", "tanks.zip"]);
    let report = env.scan();
    assert_eq!((report.added, report.errors.len()), (1, 2), "{report:?}");
    let id = env.game("tanks.zip").id;
    env.lib.set_favorite(id, true).unwrap();

    fs::write(&tanks, b"cut").unwrap();
    for _ in 0..2 {
        let report = env.scan();
        assert_eq!((report.errors.len(), report.removed), (3, 0), "{report:?}");
        let game = env.game("tanks.zip");
        assert_eq!((game.id, game.favorite), (id, true));
        assert_eq!(game.title, "Tanks & Bombs (World)");
        assert_eq!(titles(&env, id).len(), 2);
    }
    env.put(&["arcade", "robots.zip"], &zip_bytes(&[("empty", b"")]));
    let report = env.scan();
    assert_eq!((report.ignored_empty, report.errors.len()), (1, 2));
}

#[test]
fn a_list_that_cannot_be_used_never_stops_the_scan() {
    let mut env = Env::with_arcade();
    env.put_set(&["arcade", "tanks.zip"]);
    env.list("fbneo", "<html><body>Please log in</body></html>");
    let report = env.scan();
    assert_eq!(env.game("tanks.zip").title, "Tanks and Bombs");
    let list = env.lists.join("fbneo.xml");
    assert_eq!(report.errors, [(list, "no game in the list".to_owned())]);

    env.list("mame2003_plus", &MAME[..MAME.len() - 9]);
    let report = env.scan();
    assert_eq!(report.errors.len(), 2, "{report:?}");
    let game = env.game("tanks.zip");
    assert_eq!(
        (game.title.as_str(), game.identification),
        ("tanks", Identification::Unknown)
    );
}

// ---- titles by list ----

/// `(core, title)` of a game, for the lists that know it.
fn titles(env: &Env, id: GameId) -> Vec<(String, String)> {
    let games = env.lib.arcade_games().unwrap();
    let checks = games[&id].checks.iter();
    checks
        .filter_map(|c| Some((c.core.clone(), c.title.clone()?)))
        .collect()
}

#[test]
fn each_list_that_knows_a_game_leaves_its_title() {
    let mut env = Env::with_arcade();
    let pair = |core: &str, title: &str| (core.to_owned(), title.to_owned());
    for name in ["tanks.zip", "robots.zip", "homemade.zip"] {
        env.put_set(&["arcade", name]);
    }
    env.put(&["gb", "Other.gb"], &noise(4096, 1));
    env.scan();
    let [tanks, robots, homemade, other] =
        ["tanks.zip", "robots.zip", "homemade.zip", "Other.gb"].map(|n| env.game(n).id);
    assert_eq!(
        titles(&env, tanks),
        [
            pair("fbneo", "Tanks & Bombs (World)"),
            pair("mame2003_plus", "Tanks and Bombs")
        ]
    );
    assert_eq!(
        titles(&env, robots),
        [pair("mame2003_plus", "Robots (Japan set 1)")]
    );
    let games = env.lib.arcade_games().unwrap();
    assert!(titles(&env, homemade).is_empty());
    assert_eq!(games[&homemade].kept_core, None);
    assert!(!games.contains_key(&other));

    env.list("mame2003_plus", &MAME.replace("Tanks and", "Tanks or"));
    env.scan();
    assert_eq!(titles(&env, tanks)[1].1, "Tanks or Bombs");
    fs::remove_file(env.lists.join("fbneo.xml")).unwrap();
    env.scan();
    assert_eq!(
        titles(&env, tanks),
        [pair("mame2003_plus", "Tanks or Bombs")]
    );
    assert_eq!(env.game("tanks.zip").title, "Tanks or Bombs");
}

// ---- data of the user ----

/// A Game Boy DAT that lists `rom`.
fn import_gb(lib: &mut Library, game: &str, rom: &[u8]) {
    let dat = Dat {
        name: "test".into(),
        version: None,
        entries: vec![DatEntry {
            game: game.into(),
            rom_name: format!("{game}.gb"),
            size: rom.len() as u64,
            crc32: crc32fast::hash(rom),
            sha1: None,
            serial: None,
            region: None,
        }],
    };
    lib.import_dat("gb", &dat, None).unwrap();
}

#[test]
fn a_game_already_listed_becomes_an_arcade_game_with_its_favourite_and_history() {
    let mut env = Env::new();
    env.put(
        &["arcade", "tanks.zip"],
        &zip_bytes(&[("prog.gb", &noise(4096, 1))]),
    );
    env.scan();
    let before = env.game("tanks.zip");
    assert_eq!(before.system, "gb");
    env.lib.set_favorite(before.id, true).unwrap();
    env.lib.record_played(before.id, 1_800_000_000).unwrap();
    env.give_cover(before.id, "gb/boxart/tanks.png");
    let files = common::tree(&env.roms);

    env.add(&arcade());
    env.list("fbneo", FBNEO);
    let report = env.scan();
    assert_eq!((report.added, report.updated, report.removed), (0, 1, 0));
    let game = env.game("tanks.zip");
    assert_eq!((game.id, game.system.as_str()), (before.id, "arcade"));
    assert_eq!(game.title, "Tanks & Bombs (World)");
    assert_eq!((game.entry, game.crc32), (None, None));
    assert_eq!(
        (game.favorite, game.play_count, game.last_played_unix),
        (true, 1, Some(1_800_000_000))
    );
    // Searched again: the first search was for another system.
    assert_eq!(env.lib.cover(game.id, CoverKind::Boxart).unwrap(), None);
    assert_eq!(common::tree(&env.roms), files);
}

#[test]
fn a_game_known_by_its_content_stays_in_its_system() {
    let mut env = Env::new();
    let rom = noise(4096, 1);
    import_gb(&mut env.lib, "Blocks (World)", &rom);
    let path = env.put(&["arcade", "tanks.zip"], &zip_bytes(&[("prog.gb", &rom)]));
    env.scan();
    let before = env.game("tanks.zip");
    assert_eq!(before.title, "Blocks (World)");
    env.add(&arcade());
    env.list("fbneo", FBNEO);
    assert_eq!(env.scan().unchanged, 1);
    assert_eq!(env.game("tanks.zip"), before);
    // The library was copied: other dates, same files.
    common::set_mtime(&path, 1_000_000_000);
    env.scan();
    assert_eq!(env.game("tanks.zip"), before);
    // Replaced by an arcade archive.
    env.put_set(&["arcade", "tanks.zip"]);
    env.scan();
    let after = env.game("tanks.zip");
    assert_eq!((after.id, after.system.as_str()), (before.id, "arcade"));
}

/// Listed before the machine came: a cartridge, two floppies of one game, a playlist and its floppies.
#[test]
fn other_games_already_listed_in_the_folder_stay() {
    let mut env = Env::new();
    env.put(&["arcade", "Lost.gb"], &noise(4096, 1));
    env.put(&["arcade", "Quest (Disk 1 of 2).st"], &noise(4096, 2));
    env.put(&["arcade", "Quest (Disk 2 of 2).st"], &noise(4096, 3));
    env.put(&["arcade", "Saga.m3u"], b"a.st\nb.st\n");
    env.put(&["arcade", "a.st"], &noise(4096, 4));
    env.put(&["arcade", "b.st"], &noise(4096, 5));
    env.scan();
    let before = env.games();
    assert_eq!(before.len(), 3, "{before:#?}");
    env.add(&arcade());
    let report = env.scan();
    assert_eq!((report.unchanged, report.removed), (3, 0), "{report:?}");
    assert_eq!(env.games(), before);
}

/// `rename` keeps the date: the only clue for an archive known by its name.
#[test]
fn a_moved_archive_keeps_its_favourite() {
    let mut env = Env::with_arcade();
    let from = env.put(
        &["gb", "tanks.zip"],
        &zip_bytes(&[("prog.gb", &noise(4096, 1))]),
    );
    env.scan();
    let id = env.game("tanks.zip").id;
    env.lib.set_favorite(id, true).unwrap();
    env.give_cover(id, "gb/boxart/tanks.png");
    let mut from = from;
    let mut before = "gb";
    // Into the folder, inside it, and out of it.
    for (to, system) in [
        (["arcade", "tanks.zip"].as_slice(), "arcade"),
        (&["arcade", "sets", "tanks.zip"], "arcade"),
        (&["gb", "tanks.zip"], "gb"),
    ] {
        let to = to.iter().fold(env.roms.clone(), |p, c| p.join(c));
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(&from, &to).unwrap();
        let report = env.scan();
        assert_eq!((report.moved, report.removed), (1, 0), "{report:?}");
        let game = env.game("tanks.zip");
        assert_eq!((game.id, game.favorite), (id, true));
        assert_eq!(
            (game.path.as_path(), game.system.as_str()),
            (to.as_path(), system)
        );
        if system == "arcade" {
            assert_eq!(titles(&env, id).len(), 2);
        }
        // The box of another system is searched again; the one of the same system stays.
        assert_eq!(env.has_cover(id), system == before, "{before} -> {system}");
        env.give_cover(id, "x/boxart/tanks.png");
        before = system;
        from = to;
    }
}

#[test]
fn a_machine_removed_then_added_again_finds_its_games() {
    let mut env = Env::with_arcade();
    env.put_set(&["arcade", "tanks.zip"]);
    env.scan();
    let id = env.game("tanks.zip").id;
    env.lib.set_favorite(id, true).unwrap();
    install_catalog(Catalog::official());
    let report = env.scan();
    assert_eq!(report.removed, 0, "{report:?}");
    assert!(env.games().is_empty());
    install_catalog(Catalog::load(&env.systems).catalog);
    assert_eq!(env.scan().unchanged, 1);
    let game = env.game("tanks.zip");
    assert_eq!((game.id, game.favorite), (id, true));
}

#[test]
fn a_cancelled_scan_loses_nothing() {
    let mut env = Env::with_arcade();
    env.put_set(&["arcade", "tanks.zip"]);
    env.scan();
    let before = env.games();
    let options = ScanOptions {
        roots: vec![env.roms.clone()],
        arcade_lists: Some(env.lists.clone()),
        ..ScanOptions::default()
    };
    fs::remove_file(env.roms.join("arcade").join("tanks.zip")).unwrap();
    env.put_set(&["arcade", "robots.zip"]);
    // Cancelled once the folders are walked, at the first file.
    let cancel = AtomicBool::new(false);
    env.put(&["gb", "a.gb"], &noise(4096, 1));
    let result = env.lib.scan(&options, &cancel, &mut |_| {
        cancel.store(true, Ordering::Relaxed);
    });
    assert!(matches!(result, Err(LibraryError::Cancelled)));
    assert!(before.iter().all(|g| env.games().contains(g)));
}

/// Cancelled between two archives of the folder: the move already written is merged, and the next scan ends the work.
#[test]
fn a_scan_cancelled_among_the_arcade_games_loses_nothing() {
    let mut env = Env::with_arcade();
    env.put_set(&["arcade", "b", "robots.zip"]);
    env.scan();
    let id = env.game("robots.zip").id;
    env.lib.set_favorite(id, true).unwrap();
    env.rename(
        &["arcade", "b", "robots.zip"],
        &["arcade", "a", "robots.zip"],
    );
    env.put_set(&["arcade", "c", "tanks.zip"]);
    let options = ScanOptions {
        roots: vec![env.roms.clone()],
        arcade_lists: Some(env.lists.clone()),
        ..ScanOptions::default()
    };
    let cancel = AtomicBool::new(false);
    let result = env.lib.scan(&options, &cancel, &mut |state| {
        if state.current.is_some() {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert!(matches!(result, Err(LibraryError::Cancelled)));
    let games = env.games();
    assert_eq!(games.len(), 1, "{games:#?}");
    assert_eq!((games[0].id, games[0].favorite), (id, true));

    let report = env.scan();
    assert_eq!((report.added, report.removed), (1, 0), "{report:?}");
    let game = env.game("robots.zip");
    assert_eq!((game.id, game.favorite), (id, true));
    assert_eq!(rel(&env.roms, &game.path), "arcade/a/robots.zip");
}

/// Leaves the library as a scan killed after it wrote the moved archive and before it merged the two rows.
/// Returns the old row and the new one.
fn killed_before_the_merge(env: &mut Env, from: &[&str], to: &[&str]) -> [GameId; 2] {
    let old = env.game(to[to.len() - 1]).id;
    let path = |p: &[&str]| p.iter().fold(env.roms.clone(), |r, c| r.join(c));
    let (from, data) = (path(from), fs::read(path(from)).unwrap());
    let copy = env.put(to, &data);
    for file in [&from, &copy] {
        common::set_mtime(file, 1_000_000_000);
    }
    env.scan();
    fs::remove_file(from).unwrap();
    let new = env.games().iter().find(|g| g.path == copy).unwrap().id;
    env.sql(&format!(
        "UPDATE game SET scan_pending = 1 WHERE id = {}",
        new.0
    ));
    [old, new]
}

#[test]
fn a_move_cut_before_its_merge_is_merged_by_the_next_scan() {
    let mut env = Env::with_arcade();
    let gb = zip_bytes(&[("prog.gb", &noise(4096, 1))]);
    env.put(&["gb", "tanks.zip"], &gb);
    env.scan();
    let id = env.game("tanks.zip").id;
    env.lib.set_favorite(id, true).unwrap();
    let from = ["gb", "tanks.zip"];
    let [old, _] = killed_before_the_merge(&mut env, &from, &["arcade", "tanks.zip"]);
    let report = env.scan();
    assert_eq!((report.moved, report.removed), (1, 0), "{report:?}");
    let game = env.game("tanks.zip");
    assert_eq!((game.id, game.favorite), (old, true));
    assert_eq!(game.system, "arcade");
    assert_eq!(titles(&env, old).len(), 2);
}

/// Played meanwhile, the new row stays and takes over the data of the old one, but not the box of another system.
#[test]
fn the_box_of_another_system_is_not_given_to_the_arcade_game() {
    for (from, same) in [
        (["gb", "tanks.zip"], false),
        (["arcade", "tanks.zip"], true),
    ] {
        let mut env = Env::with_arcade();
        env.put(&from, &zip_bytes(&[("prog.gb", &noise(4096, 1))]));
        env.scan();
        let id = env.game("tanks.zip").id;
        env.lib.set_favorite(id, true).unwrap();
        env.give_cover(id, "gb/boxart/tanks.png");
        let file = env
            .systems
            .with_file_name("covers")
            .join("gb")
            .join("boxart")
            .join("tanks.png");
        common::write(&file, b"png");
        let root = if same { "sets" } else { "arcade" };
        let to = if same {
            vec!["arcade", "sets", "tanks.zip"]
        } else {
            vec![root, "tanks.zip"]
        };
        let [_, new] = killed_before_the_merge(&mut env, &from, &to);
        env.lib.record_played(new, 1_800_000_000).unwrap();
        env.scan();
        let game = env.game("tanks.zip");
        assert_eq!((game.id, game.favorite, game.play_count), (new, true, 1));
        assert_eq!(env.has_cover(new), same);
        // No row points to it any more.
        assert_eq!(file.exists(), same);
    }
}

/// The rule of moved files, where the arcade has no part.
#[test]
fn a_moved_file_of_another_machine_is_still_told_by_its_content() {
    let mut env = Env::with_arcade();
    let moves: [(&[&str], &[&str]); 2] = [
        (&["gb", "a.gb"], &["sets", "renamed.gb"]),
        (&["snes", "b.zip"], &["sets", "b.zip"]),
    ];
    env.put(moves[0].0, &noise(4096, 1));
    env.put(moves[1].0, &zip_bytes(&[("b.sfc", &noise(4096, 2))]));
    env.scan();
    let ids: Vec<GameId> = ["a.gb", "b.zip"].map(|n| env.game(n).id).to_vec();
    for id in &ids {
        env.lib.set_favorite(*id, true).unwrap();
        env.give_cover(*id, "x/boxart/y.png");
    }
    for (from, to) in moves {
        env.rename(from, to);
    }
    let report = env.scan();
    assert_eq!((report.moved, report.removed), (2, 0), "{report:?}");
    for (id, name) in ids.iter().zip(["renamed.gb", "b.zip"]) {
        assert_eq!(env.game(name).id, *id);
        assert!(env.has_cover(*id));
    }
    // Same name, size and date, but another content or another system: another game.
    let [other, system] =
        [&["sets", "x.gb"], &["sets", "y.bin"]].map(|p| env.put(p, &noise(4096, 3)));
    common::set_mtime(&other, 1_000_000_000);
    common::set_mtime(&system, 1_000_000_000);
    env.scan();
    let id = env.game("x.gb").id;
    fs::remove_file(other).unwrap();
    let copy = env.put(&["gb", "x.gb"], &noise(4096, 4));
    common::set_mtime(&copy, 1_000_000_000);
    let report = env.scan();
    assert_eq!((report.moved, report.added, report.removed), (0, 1, 1));
    assert_ne!(env.game("x.gb").id, id);
}

// ---- the other systems ----

fn pcecd() -> CustomSystemDraft {
    CustomSystemDraft {
        id: "pcenginecd".into(),
        name: "PC Engine CD".into(),
        database: Some("NEC - PC Engine CD - TurboGrafx-CD".into()),
        extensions: strings(&["cue", "chd", "iso"]),
        dats: vec![DatSource::Redump],
        cores: strings(&["mednafen_pce"]),
        ..arcade()
    }
}

#[test]
fn the_other_systems_get_the_same_rows_and_report_with_and_without_the_machine() {
    const CUE: &[u8] = b"FILE \"x.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n";
    let mut env = Env::new();
    env.add(&pcecd());
    let rom = |seed| noise(4096, seed);
    let nested = zip_bytes(&[
        ("inner.zip", &set()),
        ("inner.7z", b"7z"),
        ("a.gb", &rom(1)),
    ]);
    let only_nested = zip_bytes(&[("inner.zip", &set())]);
    let program = zip_bytes(&[("GAME.EXE", b"MZ"), ("DATA.ZIP", &set())]);
    let mut track = vec![0u8; 2352];
    track[16..32].copy_from_slice(b"SEGADISCSYSTEM  ");
    let cd = zip_bytes(&[("x.cue", CUE), ("x.bin", &track)]);
    let files: &[(&[&str], &[u8])] = &[
        (&["loose.gb"], &rom(2)),
        (&["loose.sfc"], &rom(3)),
        (&["nested.zip"], &nested),
        (&["only nested.zip"], &only_nested),
        (&["tanks.zip"], &set()),
        (&["program.zip"], &program),
        (&["broken.zip"], b"not an archive"),
        (&["broken.7z"], b"not an archive"),
        (&["empty.zip"], b""),
        (&["dos", "arcade", "tanks.zip"], &set()),
        (&["dos", "Quest", "QUEST.EXE"], b"MZ"),
        (&["gb", "arcade", "nested.zip"], &nested),
        (&["snes", "Game.sfc"], &rom(4)),
        (&["megacd", "Game.zip"], &cd),
        (&["megacd", "arcade", "Game.zip"], &cd),
        (&["pcenginecd", "arcade", "Disc.cue"], CUE),
        (&["pcenginecd", "arcade", "x.bin"], &rom(5)),
        (&["pcenginecd", "arcade", "old.nrg"], b"image"),
        (&["pcenginecd", "Disc.zip"], &cd),
        (&["atarist", "Q (Disk 1 of 2).st"], &rom(6)),
        (&["atarist", "Q (Disk 2 of 2).st"], &rom(7)),
        (&["lost.ipf"], &rom(8)),
        (&["amiga", "Saga.m3u"], b"a.adf\nb.adf\n"),
        (&["amiga", "a.adf"], &rom(9)),
        (&["amiga", "b.adf"], &rom(10)),
    ];
    for (path, data) in files {
        env.put(path, data);
    }
    let mut runs = Vec::new();
    for with in [false, true] {
        if with {
            env.add(&arcade());
            env.list("fbneo", FBNEO);
            env.list("mame2003_plus", MAME);
        }
        env.lib = Library::open_in_memory().unwrap();
        let first = env.scan();
        let second = env.scan();
        runs.push((first, second, env.games()));
    }
    assert!(runs[0].2.len() > 12, "{:#?}", env.listed());
    assert_eq!(runs[0], runs[1]);

    // Adding the machine to a library already scanned, then games in its folder, changes no other row either.
    let before = env.games();
    env.put_set(&["arcade", "tanks.zip"]);
    let report = env.scan();
    assert_eq!((report.added, report.updated, report.removed), (1, 0, 0));
    let mut after = env.games();
    after.retain(|g| g.system != "arcade");
    assert_eq!(after, before);
}

// ---- the base of 8.4 ----

/// What an 8.4 does to a base, in its own words (`db.rs` and `scan.rs` of v8.4.0): it opens it, checks it and its
/// version, then plays, adds, moves aside and forgets games.
#[test]
fn an_8_4_opens_and_changes_the_base_then_8_5_goes_on() {
    let mut env = Env::with_arcade();
    env.put_set(&["arcade", "tanks.zip"]);
    env.put_set(&["arcade", "robots.zip"]);
    env.put(&["gb", "a.gb"], &noise(4096, 1));
    env.scan();
    let [tanks, robots] = ["tanks.zip", "robots.zip"].map(|n| env.game(n).id);
    env.lib.set_favorite(tanks, true).unwrap();
    env.lib = Library::open_in_memory().unwrap();

    let db = env.systems.with_file_name("library.sqlite");
    let old = Connection::open(&db).unwrap();
    let text = |sql: &str| old.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
    let version: i64 = old
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 8);
    assert_eq!(text("PRAGMA quick_check(1)"), "ok");
    assert_eq!(text("PRAGMA journal_mode = WAL"), "wal");
    old.pragma_update(None, "foreign_keys", true).unwrap();
    old.execute(
        "UPDATE game SET last_played_unix = ?2, play_count = play_count + 1 WHERE id = ?1",
        rusqlite::params![tanks.0, 1_800_000_000],
    )
    .unwrap();
    old.execute(
        "INSERT INTO game (path, entry, system, size, file_size, mtime_unix, crc32, sha1, crc32_nh, sha1_nh,
                           title, identification, pinned, is_dir, region, needs_32x, scan_pending)
         VALUES ('gone.gb', NULL, 'gb', 1, 1, 1, 1, NULL, NULL, NULL, 'gone', 'unknown', 0, 0, NULL, NULL, 1)",
        [],
    )
    .unwrap();
    old.execute(
        "UPDATE game SET scan_pending = NULL WHERE scan_pending IS NOT NULL",
        [],
    )
    .unwrap();
    old.execute("DELETE FROM game WHERE id = ?1", [robots.0])
        .unwrap();
    // The side tables follow by the foreign key.
    let left: i64 = old
        .query_row(
            "SELECT count(*) FROM arcade_check WHERE game = ?1",
            [robots.0],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
    drop(old);

    let (lib, outcome) = Library::open(&db).unwrap();
    assert_eq!(outcome, OpenOutcome::Opened);
    env.lib = lib;
    let report = env.scan();
    assert_eq!((report.added, report.removed), (1, 1), "{report:?}");
    let game = env.game("tanks.zip");
    assert_eq!((game.id, game.favorite, game.play_count), (tanks, true, 1));
    assert_eq!(titles(&env, tanks).len(), 2);
}

/// A base written by 8.4, without the side tables, gains them and nothing else.
#[test]
fn a_base_of_8_4_is_opened_without_a_new_version() {
    let mut env = Env::new();
    env.put(&["gb", "a.gb"], &noise(4096, 1));
    env.scan();
    let before = env.games();
    env.lib = Library::open_in_memory().unwrap();
    let db = env.systems.with_file_name("library.sqlite");
    Connection::open(&db)
        .unwrap()
        .execute_batch("DROP TABLE arcade_check; DROP TABLE arcade_game;")
        .unwrap();
    env.lib = Library::open_existing(&db).unwrap();
    assert_eq!(env.games(), before);
    assert!(env.lib.arcade_games().unwrap().is_empty());
    env.add(&arcade());
    env.put_set(&["arcade", "tanks.zip"]);
    env.scan();
    assert_eq!(env.lib.arcade_games().unwrap().len(), 1);
}

/// Written by a later version of the check: read without loss, an unknown status as « not checked ».
#[test]
fn the_side_tables_are_read_back() {
    let mut env = Env::with_arcade();
    env.put_set(&["arcade", "homemade.zip"]);
    env.scan();
    let id = env.game("homemade.zip").id;
    let db = env.systems.with_file_name("library.sqlite");
    Connection::open(&db)
        .unwrap()
        .execute_batch(&format!(
            "DELETE FROM arcade_check;
             INSERT INTO arcade_game VALUES ({0}, 'mame2010');
             INSERT INTO arcade_check VALUES ({0}, 'mame2003_plus', 'B', 'bios_missing',
                 'demobios.zip' || char(10) || 'tanks.zip', 1, 'bang');
             INSERT INTO arcade_check VALUES ({0}, 'fbneo', NULL, 'from the future', '', 0, NULL);",
            id.0
        ))
        .unwrap();
    let game = env.lib.arcade_games().unwrap().remove(&id).unwrap();
    assert_eq!(
        game,
        ArcadeGame {
            kept_core: Some("mame2010".into()),
            checks: vec![
                ArcadeCheck {
                    core: "fbneo".into(),
                    title: None,
                    status: ArcadeStatus::Unchecked,
                    missing: Vec::new(),
                    poor: false,
                    samples: None,
                },
                ArcadeCheck {
                    core: "mame2003_plus".into(),
                    title: Some("B".into()),
                    status: ArcadeStatus::BiosMissing,
                    missing: strings(&["demobios.zip", "tanks.zip"]),
                    poor: true,
                    samples: Some("bang".into()),
                },
            ],
        }
    );
}
