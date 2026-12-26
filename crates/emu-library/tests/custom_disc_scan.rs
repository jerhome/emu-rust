//! 8.4: machines with CDs added by the user (design v8.4 sections 1 to 3), through the public API only: a definition
//! written and published, files dropped in a temporary `roms/`, a fictional Redump DAT, then what the scan lists and
//! reports. Images are generated, never a real game.
//!
//! The catalog is process-wide: every test takes `LOCK` through `Env`, which puts the official one back.

mod common;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use common::{TestDir, noise, write, zip_bytes};
use emu_library::{
    Catalog, CustomSystemDraft, Dat, DatEntry, DatSource, DefinitionError, DefinitionOrigin,
    DiscRegion, Game, Identification, Library, ScanOptions, ScanReport, disc_extensions,
    install_catalog, write_custom,
};

static LOCK: Mutex<()> = Mutex::new(());

const PCECD: &str = "NEC - PC Engine CD - TurboGrafx-CD";
const SECTOR: usize = 2352;

/// A temporary data folder and its library; holds the process-wide catalog for its lifetime.
struct Env {
    _guard: MutexGuard<'static, ()>,
    _dir: TestDir,
    roms: PathBuf,
    systems: PathBuf,
    lib: Library,
}

impl Env {
    fn new() -> Self {
        let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        install_catalog(Catalog::official());
        let dir = TestDir::new();
        let (roms, systems) = (dir.path().join("roms"), dir.path().join("systems"));
        fs::create_dir(&roms).unwrap();
        Env {
            _guard: guard,
            roms,
            systems,
            lib: Library::open_in_memory().unwrap(),
            _dir: dir,
        }
    }

    /// With the PC Engine CD added (`cue`, `chd`, `iso`, Redump).
    fn with_pcecd() -> Self {
        let env = Env::new();
        env.add(&pcecd());
        env
    }

    /// Writes a definition and publishes the catalog, as the application does.
    fn add(&self, draft: &CustomSystemDraft) -> PathBuf {
        let file = write_custom(&self.systems, draft, &Catalog::load(&self.systems).catalog);
        let loaded = Catalog::load(&self.systems);
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        install_catalog(loaded.catalog);
        file.unwrap()
    }

    fn put(&self, path: &[&str], data: &[u8]) -> PathBuf {
        let path = path.iter().fold(self.roms.clone(), |p, c| p.join(c));
        write(&path, data);
        path
    }

    /// The Redump DAT of `system`: `(game, data track)`, one line per disc as in libretro-database.
    fn redump(&mut self, system: &str, discs: &[(&str, &[u8])]) {
        let lines = discs.iter().map(|(game, track)| line(game, track, None));
        import(&mut self.lib, system, lines.collect());
    }

    fn scan(&mut self) -> ScanReport {
        common::scan(&mut self.lib, &self.roms)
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

    fn only_game(&self) -> Game {
        let mut games = self.games();
        assert_eq!(games.len(), 1, "{games:#?}");
        games.remove(0)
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

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn draft(id: &str, database: &str, extensions: &[&str], dats: &[DatSource]) -> CustomSystemDraft {
    CustomSystemDraft {
        id: id.into(),
        name: "Demo System".into(),
        database: Some(database.into()),
        extensions: strings(extensions),
        dats: dats.to_vec(),
        screenscraper: Some(9001),
        igdb: Some(9002),
        cores: strings(&["demo_core"]),
        ignored_firmware: strings(&["demo.bin"]),
        origin: DefinitionOrigin {
            core: "demo_core".into(),
            info_name: Some("Demo (Fictional Core)".into()),
            created_by: "8.3.0".into(),
            created_unix: 1_764_028_800,
        },
    }
}

fn pcecd() -> CustomSystemDraft {
    draft(
        "pcenginecd",
        PCECD,
        &["cue", "chd", "iso"],
        &[DatSource::Redump],
    )
}

/// `count` raw sectors of noise.
fn sectors(count: usize, seed: u32) -> Vec<u8> {
    noise(count * SECTOR, seed)
}

// ---- definitions ----

/// What 8.3 writes, byte for byte: a machine with cartridges must stay readable by it.
#[test]
fn a_cartridge_definition_is_written_as_the_8_3_did() {
    let env = Env::new();
    let file = env.add(&draft(
        "pcengine",
        "NEC - PC Engine - TurboGrafx 16",
        &["pce", "sgx"],
        &[DatSource::NoIntro],
    ));
    let expected = r#"format = 1
render = "software"

[system]
id = "pcengine"
name = "Demo System"
database = "NEC - PC Engine - TurboGrafx 16"
extensions = ["pce", "sgx"]
dat = ["no-intro"]
screenscraper = 9001
igdb = 9002

[cores]
list = ["demo_core"]
ignored_firmware = ["demo.bin"]

[origin]
core = "demo_core"
info_name = "Demo (Fictional Core)"
created_by = "8.3.0"
created_unix = 1764028800
"#;
    assert_eq!(fs::read_to_string(file).unwrap(), expected);
}

#[test]
fn a_cd_definition_has_its_own_format_and_is_read_back() {
    let env = Env::new();
    let file = env.add(&pcecd());
    let text = fs::read_to_string(file).unwrap();
    assert!(text.starts_with("format = 2\n"), "{text}");
    assert!(
        text.contains("extensions = [\"cue\", \"chd\", \"iso\"]\n"),
        "{text}"
    );
    assert!(text.contains("dat = [\"redump\"]\n"), "{text}");
    let catalog = Catalog::load(&env.systems).catalog;
    assert_eq!(
        CustomSystemDraft::from_custom(&catalog, "pcenginecd"),
        Some(pcecd())
    );
    let system = catalog.system("pcenginecd").unwrap();
    assert!(system.disc && system.group_discs);
    assert_eq!(system.folder_extensions, ["cue", "chd", "iso"]);
}

/// The error of the definition whose text is the one of the PC Engine CD, changed.
fn refused(from: &str, to: &str) -> DefinitionError {
    let env = Env::new();
    let file = env.add(&pcecd());
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains(from), "{text}");
    fs::write(&file, text.replace(from, to)).unwrap();
    let mut loaded = Catalog::load(&env.systems);
    assert_eq!(loaded.problems.len(), 1, "{from} -> {to}");
    assert!(loaded.catalog.system("pcenginecd").is_none());
    loaded.problems.remove(0).error
}

#[test]
fn a_definition_is_of_cartridges_or_of_cds_never_both() {
    let list = r#"["cue", "chd", "iso"]"#;
    let forbidden = |ext: &str| DefinitionError::ForbiddenExtension(ext.into());
    assert_eq!(refused(list, r#"["cue", "pce"]"#), forbidden("pce"));
    assert_eq!(refused(list, r#"["m3u"]"#), forbidden("m3u"));
    assert_eq!(refused(list, r#"["ccd"]"#), forbidden("ccd"));
    assert_eq!(refused(list, "[]"), DefinitionError::NoExtension);
    assert!(matches!(
        refused(list, r#"["cue", "chd", "iso", "cue"]"#),
        DefinitionError::InvalidExtension(_)
    ));
    // CDs in the format of cartridges.
    assert_eq!(refused("format = 2", "format = 1"), forbidden("cue"));
    assert_eq!(
        refused("format = 2", "format = 3"),
        DefinitionError::NewerFormat(3)
    );
    assert_eq!(
        refused(r#"["redump"]"#, r#"["no-intro"]"#),
        DefinitionError::UnsupportedDat("no-intro".into())
    );
}

#[test]
fn the_extensions_of_a_core_give_those_of_its_machine_with_cds() {
    let of = |list: &str| disc_extensions(&strings(&list.split('|').collect::<Vec<_>>()));
    assert_eq!(of("pce|cue|ccd|chd|toc|m3u"), ["cue", "chd"]);
    assert_eq!(of("ISO|m3u|CUE"), ["cue", "iso"]);
    assert!(of("pce|sgx|ccd|bin").is_empty());
}

// ---- what is listed ----

#[test]
fn a_cd_dropped_in_the_folder_of_the_machine_is_one_game() {
    let mut env = Env::with_pcecd();
    let cue = "FILE \"My Disc (Track 1).bin\" BINARY\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n\
               FILE \"My Disc (Track 2).bin\" BINARY\n  TRACK 02 MODE1/2352\n    INDEX 01 00:00:00\n";
    env.put(&["pcenginecd", "My Disc.cue"], cue.as_bytes());
    env.put(&["pcenginecd", "My Disc (Track 1).bin"], &sectors(4, 1));
    env.put(&["pcenginecd", "My Disc (Track 2).bin"], &sectors(6, 2));
    let report = env.scan();
    assert_eq!(
        env.listed(),
        [(
            "pcenginecd/My Disc.cue".to_owned(),
            "pcenginecd".to_owned(),
            "My Disc".to_owned()
        )]
    );
    assert_eq!((report.added, report.hidden_tracks), (1, 2), "{report:?}");
    assert_eq!((report.unclassified, report.errors.len()), (0, 0));
}

// ---- what is recognised ----

/// Tracks of a disc: `(mode of the TRACK line, content)`.
type Tracks<'a> = &'a [(&'a str, &'a [u8])];

impl Env {
    /// `<stem>.cue` with one file per track, gaps included in the files as in Redump.
    fn put_split(&self, stem: &str, tracks: Tracks) {
        let mut cue = String::new();
        for (i, (mode, data)) in tracks.iter().enumerate() {
            let n = i + 1;
            let name = format!("{stem} (Track {n}).bin");
            cue += &format!("FILE \"{name}\" BINARY\r\n  TRACK {n:02} {mode}\r\n");
            if n > 1 {
                cue += "    INDEX 00 00:00:00\r\n    INDEX 01 00:00:02\r\n";
            } else {
                cue += "    INDEX 01 00:00:00\r\n";
            }
            self.put(&["pcenginecd", &name], data);
        }
        self.put(&["pcenginecd", &format!("{stem}.cue")], cue.as_bytes());
    }

    fn identified(&mut self) -> (String, Identification) {
        self.scan();
        let game = self.only_game();
        assert_eq!(game.system, "pcenginecd");
        (game.title, game.identification)
    }
}

#[test]
fn a_renamed_cue_is_recognised_by_its_data_track_wherever_it_is() {
    let (audio, data) = (sectors(5, 1), sectors(7, 2));
    let (a, d) = (("AUDIO", &audio[..]), ("MODE1/2352", &data[..]));
    for tracks in [&[d, a][..], &[a, d, a], &[a, a, d]] {
        let mut env = Env::with_pcecd();
        env.redump("pcenginecd", &[("Real Name (Japan)", &data)]);
        env.put_split("renamed", tracks);
        assert_eq!(
            env.identified(),
            ("Real Name (Japan)".to_owned(), Identification::Crc32Size),
            "{} tracks",
            tracks.len()
        );
    }
}

/// Two audio tracks around the data track, in one BIN; `lines` are the TRACK and INDEX lines.
fn one_bin(lines: &str) -> (String, Identification) {
    let (first, data, last) = (sectors(5, 1), sectors(80, 2), sectors(3, 3));
    let mut env = Env::with_pcecd();
    env.redump("pcenginecd", &[("Real Name (Japan)", &data)]);
    let cue = format!("FILE \"image.bin\" BINARY\n{lines}");
    env.put(&["pcenginecd", "renamed.cue"], cue.as_bytes());
    env.put(&["pcenginecd", "image.bin"], &[first, data, last].concat());
    env.identified()
}

#[test]
fn the_data_track_is_found_inside_a_single_bin() {
    let real = ("Real Name (Japan)".to_owned(), Identification::Crc32Size);
    // 5 sectors of audio, then 80 of data: from 00:00:05 to 00:01:10.
    let with_gap = "TRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 MODE1/2352\nINDEX 00 00:00:05\n\
                    INDEX 01 00:00:20\nTRACK 03 AUDIO\nINDEX 00 00:01:10\nINDEX 01 00:01:11\n";
    assert_eq!(one_bin(with_gap), real);
    let without_gap = "TRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 MODE1/2352\nINDEX 01 00:00:05\n\
                       TRACK 03 AUDIO\nINDEX 01 00:01:10\n";
    assert_eq!(one_bin(without_gap), real);
    // The gap of the next track closes this file, the track itself is in another one.
    let next_file = "TRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 MODE1/2352\nINDEX 01 00:00:05\n\
                     TRACK 03 AUDIO\nINDEX 00 00:01:10\nFILE \"b.bin\" BINARY\nINDEX 01 00:00:00\n";
    assert_eq!(one_bin(next_file), real);
}

/// A cue sheet is a file from anywhere: whatever it says, the disc stays listed and its name still counts.
#[test]
fn a_hostile_cue_leaves_the_name_alone_to_decide() {
    let own = "FILE \"data.bin\" BINARY\n";
    let hundred: String = (1..=100)
        .map(|n| format!("TRACK {n:02} MODE1/2352\nINDEX 01 00:00:00\n"))
        .collect();
    let cases = [
        (
            "index past the end",
            format!("{own}TRACK 01 MODE1/2352\nINDEX 01 99:59:74\n"),
        ),
        (
            "huge index",
            format!("{own}TRACK 01 MODE1/2352\nINDEX 01 99999999999999999999:00:00\n"),
        ),
        (
            "largest index",
            format!("{own}TRACK 01 MODE1/2352\nINDEX 01 4294967295:59:74\n"),
        ),
        (
            "no such time",
            format!("{own}TRACK 01 MODE1/2352\nINDEX 01 00:60:00\n"),
        ),
        (
            "negative time",
            format!("{own}TRACK 01 MODE1/2352\nINDEX 01 -1:00:00\n"),
        ),
        (
            "no start",
            format!("{own}TRACK 01 MODE1/2352\nINDEX 00 00:00:00\n"),
        ),
        (
            "start before its gap",
            format!(
                "{own}TRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 MODE1/2352\nINDEX 00 00:00:04\nINDEX 01 00:00:01\n"
            ),
        ),
        (
            "next track before",
            format!(
                "{own}TRACK 01 MODE1/2352\nINDEX 01 00:00:04\nTRACK 02 AUDIO\nINDEX 01 00:00:02\n"
            ),
        ),
        (
            "next track past the end",
            format!(
                "{own}TRACK 01 MODE1/2352\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 01 10:00:00\n"
            ),
        ),
        (
            "cooked sectors",
            format!("{own}TRACK 01 MODE1/2048\nINDEX 01 00:00:00\n"),
        ),
        (
            "only audio",
            format!("{own}TRACK 01 AUDIO\nINDEX 01 00:00:00\n"),
        ),
        ("100 tracks", format!("{own}{hundred}")),
        (
            "no file",
            "TRACK 01 MODE1/2352\nINDEX 01 00:00:00\n".to_owned(),
        ),
        (
            "missing file",
            "FILE \"gone.bin\" BINARY\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\n".to_owned(),
        ),
        (
            "outside",
            "FILE \"../data.bin\" BINARY\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\n".to_owned(),
        ),
        (
            "unreadable file line",
            format!("{own}FILE \"data\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\n"),
        ),
        (
            "cut lines",
            format!("{own}TRACK\nINDEX\nTRACK 01\nINDEX 01\n"),
        ),
        (
            "noise",
            String::from_utf8_lossy(&noise(5000, 9)).into_owned(),
        ),
    ];
    let data = sectors(10, 1);
    for (what, cue) in cases {
        let mut env = Env::with_pcecd();
        env.redump("pcenginecd", &[("Known (Japan)", &data)]);
        env.put(&["pcenginecd", "Known (Japan).cue"], cue.as_bytes());
        env.put(&["pcenginecd", "data.bin"], &data);
        env.put(&["data.bin"], &data);
        let report = env.scan();
        let game = env.game("Known (Japan).cue");
        assert_eq!(
            (game.system.as_str(), game.identification),
            ("pcenginecd", Identification::Name),
            "{what}"
        );
        assert!(report.errors.is_empty(), "{what}: {report:?}");
    }
}

#[test]
fn a_track_over_the_size_limit_is_not_read() {
    let mut env = Env::with_pcecd();
    let data = sectors(10, 1);
    env.redump("pcenginecd", &[("Real Name (Japan)", &data)]);
    env.put_split("renamed", &[("MODE1/2352", &data)]);
    let options = ScanOptions {
        roots: vec![env.roms.clone()],
        max_file_size: data.len() as u64 - 1,
        ..ScanOptions::default()
    };
    env.lib
        .scan(&options, &common::never(), &mut |_| {})
        .unwrap();
    assert_eq!(env.only_game().identification, Identification::Unknown);
}

#[cfg(unix)]
#[test]
fn a_track_linked_out_of_the_folder_is_not_read() {
    let mut env = Env::with_pcecd();
    let data = sectors(10, 1);
    env.redump("pcenginecd", &[("Real Name (Japan)", &data)]);
    let outside = env.roms.parent().unwrap().join("secret.bin");
    write(&outside, &data);
    let cue = "FILE \"data.bin\" BINARY\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\n";
    env.put(&["pcenginecd", "renamed.cue"], cue.as_bytes());
    std::os::unix::fs::symlink(&outside, env.roms.join("pcenginecd").join("data.bin")).unwrap();
    env.scan();
    let game = env.game("renamed.cue");
    assert_eq!(game.identification, Identification::Unknown);
}

#[test]
fn a_chd_and_an_iso_are_recognised_by_their_name_and_an_unknown_cd_keeps_its_own() {
    let mut env = Env::with_pcecd();
    env.redump(
        "pcenginecd",
        &[
            ("First (Japan)", &sectors(4, 1)),
            ("Second (USA)", &sectors(4, 2)),
        ],
    );
    env.put(&["pcenginecd", "First (Japan).chd"], &noise(3000, 3));
    env.put(&["pcenginecd", "Second (USA).iso"], &noise(4096, 4));
    env.put(&["pcenginecd", "Mystery.chd"], &noise(3000, 5));
    env.scan();
    let how = |name: &str| {
        let g = env.game(name);
        (g.system, g.title, g.identification, g.region)
    };
    let id = "pcenginecd".to_owned();
    assert_eq!(
        how("First (Japan).chd"),
        (
            id.clone(),
            "First (Japan)".into(),
            Identification::Name,
            Some(DiscRegion::Japan)
        )
    );
    assert_eq!(
        how("Second (USA).iso"),
        (
            id.clone(),
            "Second (USA)".into(),
            Identification::Name,
            Some(DiscRegion::Usa)
        )
    );
    assert_eq!(
        how("Mystery.chd"),
        (id, "Mystery".into(), Identification::Unknown, None)
    );
}

// ---- never outside its folder, never another machine inside ----

#[test]
fn a_chd_outside_the_folder_is_never_given_to_the_machine() {
    let mut env = Env::with_pcecd();
    let (mine, both) = (sectors(4, 1), sectors(4, 2));
    env.redump(
        "pcenginecd",
        &[("Mine (Japan)", &mine), ("Both (USA)", &both)],
    );
    env.redump("psx", &[("Both (USA)", &both)]);
    env.put(&["misc", "Mine (Japan).chd"], &noise(3000, 3));
    env.put(&["misc", "Both (USA).chd"], &noise(3000, 4));
    let report = env.scan();
    assert_eq!(
        env.listed(),
        [(
            "misc/Both (USA).chd".to_owned(),
            "psx".to_owned(),
            "Both (USA)".to_owned()
        )]
    );
    assert_eq!(
        report.unclassified_paths,
        [env.roms.join("misc").join("Mine (Japan).chd")]
    );
}

#[test]
fn a_file_the_machine_does_not_take_is_never_a_game_of_another_one() {
    let mut env = Env::with_pcecd();
    env.put(&["pcenginecd", "lost.bin"], &noise(5000, 1));
    env.put(&["pcenginecd", "Game (Disc 1).pbp"], &noise(5000, 2));
    env.put(&["pcenginecd", "Game (Disc 2).pbp"], &noise(5000, 3));
    env.put(&["pcenginecd", "x.m3u"], b"lost.bin\n");
    env.put(&["pcenginecd", "alone.bin"], &noise(5000, 5));
    // The folder of another system keeps its rule.
    env.put(&["pcenginecd", "megadrive", "real.bin"], &noise(5000, 4));
    let report = env.scan();
    assert_eq!(
        env.listed(),
        [(
            "pcenginecd/megadrive/real.bin".to_owned(),
            "megadrive".to_owned(),
            "real".to_owned()
        )]
    );
    assert_eq!(report.unclassified, 4, "{report:?}");
}

#[test]
fn a_row_stored_before_the_machine_was_added_leaves_the_other_system() {
    let mut env = Env::new();
    let program = zip_bytes(&[("GAME.EXE", &noise(500, 1))]);
    let rom = zip_bytes(&[("game.bin", &noise(500, 2))]);
    env.put(&["pcenginecd", "lost.bin"], &noise(5000, 3));
    env.put(&["pcenginecd", "dos.zip"], &program);
    env.put(&["pcenginecd", "rom.zip"], &rom);
    env.put(&["pcenginecd", "disc.pbp"], &noise(5000, 4));
    env.scan();
    assert_eq!(env.games().len(), 4);
    env.add(&pcecd());
    env.scan();
    assert_eq!(env.listed(), []);
}

/// `Tracks` in both formats, the `.cue` listed between them.
fn archives(cue: &[u8], tracks: &[(&str, &[u8])]) -> [(&'static str, Vec<u8>); 2] {
    let mut files = tracks.to_vec();
    files.insert(1, ("Disc/Disc.cue", cue));
    [
        ("zip", zip_bytes(&files)),
        (
            "7z",
            sevenz::write(sevenz::Method::Lzma2, true, &files, &[]),
        ),
    ]
}

#[test]
fn a_cd_in_an_archive_is_recognised_by_any_of_its_tracks() {
    let (audio, data) = (sectors(5, 1), sectors(7, 2));
    let cue = b"FILE \"Disc (Track 1).bin\" BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n\
                FILE \"Disc (Track 2).bin\" BINARY\nTRACK 02 MODE1/2352\nINDEX 01 00:00:00\n";
    let tracks = [
        ("Disc/Disc (Track 1).bin", &audio[..]),
        ("Disc/Disc (Track 2).bin", &data[..]),
    ];
    for (ext, bytes) in archives(cue, &tracks) {
        let mut env = Env::with_pcecd();
        env.redump("pcenginecd", &[("Real Name (Japan)", &data)]);
        env.put(&["pcenginecd", &format!("renamed.{ext}")], &bytes);
        let report = env.scan();
        assert!(report.errors.is_empty(), "{ext}: {report:?}");
        let game = env.only_game();
        assert_eq!(
            (
                game.system.as_str(),
                game.title.as_str(),
                game.identification
            ),
            ("pcenginecd", "Real Name (Japan)", Identification::Crc32Size),
            "{ext}"
        );
        assert_eq!(game.entry.as_deref(), Some("Disc/Disc.cue"), "{ext}");
        // Unchanged: not read again.
        assert_eq!(env.scan().unchanged, 1, "{ext}");
    }
}

#[test]
fn an_archive_outside_the_folder_is_never_given_to_the_machine() {
    let data = sectors(7, 2);
    let cue = b"FILE \"t.bin\" BINARY\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\n";
    for (ext, bytes) in archives(cue, &[("Disc/t.bin", &data)]) {
        let mut env = Env::with_pcecd();
        env.redump("pcenginecd", &[("Real Name (Japan)", &data)]);
        env.put(&["misc", &format!("Real Name (Japan).{ext}")], &bytes);
        let report = env.scan();
        assert_eq!(env.listed(), [], "{ext}");
        assert_eq!(report.unclassified, 1, "{ext}: {report:?}");
    }
}

#[test]
fn an_archive_of_the_folder_that_is_not_a_cd_of_the_machine_is_no_game() {
    let mut env = Env::new();
    env.add(&draft("pcenginecd", PCECD, &["cue"], &[DatSource::Redump]));
    let iso = sectors(4, 7);
    env.redump("psx", &[("Other (USA)", &iso)]);
    let put = |name: &str, files: &[(&str, &[u8])]| {
        env.put(&["pcenginecd", name], &zip_bytes(files));
    };
    put("rom.zip", &[("game.bin", &noise(500, 1))]);
    put("dos.zip", &[("GAME.EXE", &noise(500, 2))]);
    put(
        "floppies.zip",
        &[("a.dsk", &noise(500, 3)), ("b.d64", &noise(500, 4))],
    );
    put("empty.zip", &[("a.cue", b"")]);
    put("Other (USA).zip", &[("Other (USA).iso", &iso)]);
    let report = env.scan();
    assert_eq!(env.listed(), []);
    let mut errors: Vec<(String, String)> = report
        .errors
        .iter()
        .map(|(p, m)| (rel(&env.roms, p), m.clone()))
        .collect();
    errors.sort();
    let none = |name: &str| {
        (
            format!("pcenginecd/{name}"),
            "no game recognized in the archive".to_owned(),
        )
    };
    assert_eq!(
        errors,
        [none("dos.zip"), none("floppies.zip"), none("rom.zip")]
    );
    assert_eq!(
        (report.ignored_empty, report.unclassified),
        (1, 1),
        "{report:?}"
    );
    assert_eq!(report.ignored_mixed_archives, 0);
}

#[cfg(unix)]
#[test]
fn a_cd_archive_past_the_limit_says_so_in_the_folder_of_the_machine() {
    let mut env = Env::with_pcecd();
    let path = env.put(&["pcenginecd", "big.zip"], b"PK");
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(emu_library::MAX_DISC_ARCHIVE_BYTES + 1)
        .unwrap();
    let report = env.scan();
    assert_eq!(
        report.errors,
        [(
            path,
            "archive too large: 2 GiB at most; extract it, or convert the CD to CHD".to_owned()
        )]
    );
}

// ---- several discs, playlists, formats ----

#[test]
fn the_discs_of_a_game_are_one_game() {
    let mut env = Env::with_pcecd();
    for n in 1..=2 {
        let track = format!("Long Game (Japan) (Disc {n}).bin");
        let cue = format!("FILE \"{track}\" BINARY\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\n");
        env.put(&["pcenginecd", &track], &sectors(4, n));
        env.put(
            &["pcenginecd", &format!("Long Game (Japan) (Disc {n}).cue")],
            cue.as_bytes(),
        );
    }
    env.scan();
    let game = env.only_game();
    assert_eq!(game.title, "Long Game (Japan)");
    let media: Vec<String> = game.media.iter().map(|m| rel(&env.roms, m)).collect();
    assert_eq!(
        media,
        [
            "pcenginecd/Long Game (Japan) (Disc 1).cue",
            "pcenginecd/Long Game (Japan) (Disc 2).cue"
        ]
    );
}

#[test]
fn a_playlist_goes_with_its_discs_and_takes_no_region_from_another_machine() {
    let mut env = Env::with_pcecd();
    let track = sectors(4, 1);
    // The name has no region tag: only the line of the DAT gives one.
    let mut japanese = line("Same Title", &track, None);
    japanese.region = Some("Japan".into());
    import(&mut env.lib, "pcenginecd", vec![japanese]);
    env.put(&["pcenginecd", "a.chd"], &noise(3000, 1));
    env.put(&["pcenginecd", "Same Title.m3u"], b"a.chd\n");
    env.put(&["psx", "b.chd"], &noise(3000, 2));
    env.put(&["psx", "Same Title.m3u"], b"b.chd\n");
    env.scan();
    let mut games: Vec<_> = env
        .games()
        .into_iter()
        .map(|g| (rel(&env.roms, &g.path), g.system, g.region))
        .collect();
    games.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        games,
        [
            (
                "pcenginecd/Same Title.m3u".to_owned(),
                "pcenginecd".to_owned(),
                Some(DiscRegion::Japan)
            ),
            ("psx/Same Title.m3u".to_owned(), "psx".to_owned(), None),
        ]
    );
}

#[test]
fn a_format_no_core_of_the_machine_reads_is_reported_unless_the_cd_is_there_too() {
    let mut env = Env::with_pcecd();
    let mut expected = Vec::new();
    for name in ["a.CCD", "b.mds", "c.nrg", "d.toc"] {
        expected.push(env.put(&["pcenginecd", name], &noise(500, 1)));
    }
    let deeper = env.put(&["pcenginecd", "sub", "e.nrg"], &noise(500, 2));
    expected.push(deeper);
    // The CD is there in a format that is read.
    env.put(&["pcenginecd", "Fine.toc"], &noise(500, 3));
    env.put(&["pcenginecd", "Fine.chd"], &noise(500, 4));
    env.put(&["pcenginecd", "Case.ccd"], &noise(500, 5));
    env.put(&["pcenginecd", "case.ISO"], &noise(4096, 6));
    // Not this machine.
    env.put(&["misc", "x.nrg"], &noise(500, 7));
    env.put(&["pcenginecd", "psx", "x.nrg"], &noise(500, 8));
    let report = env.scan();
    assert_eq!(report.unsupported_discs, expected);
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(report.unclassified, 0, "{report:?}");
}

#[test]
fn the_list_of_unread_formats_is_bounded() {
    let mut env = Env::with_pcecd();
    for i in 0..210 {
        env.put(&["pcenginecd", &format!("{i:03}.nrg")], b"x");
    }
    assert_eq!(env.scan().unsupported_discs.len(), 200);
}

/// A raw Mega CD track: header, serial `T-93175`, European region.
fn megacd_track(seed: u32) -> Vec<u8> {
    let mut track = sectors(20, seed);
    track[0x10..0x1E].copy_from_slice(b"SEGADISCSYSTEM");
    track[0x190..0x19E].copy_from_slice(b"GM T-93175 -00");
    track[0x21B] = 0x64;
    track
}

const ONE_TRACK: &str = "FILE \"t.bin\" BINARY\nTRACK 01 MODE1/2352\nINDEX 01 00:00:00\n";

fn line(game: &str, track: &[u8], serial: Option<&str>) -> DatEntry {
    DatEntry {
        game: game.into(),
        rom_name: format!("{game}.bin"),
        size: track.len() as u64,
        crc32: crc32fast::hash(track),
        sha1: None,
        serial: serial.map(str::to_owned),
        region: None,
    }
}

fn import(lib: &mut Library, system: &str, entries: Vec<DatEntry>) {
    let dat = Dat {
        name: "test".into(),
        version: None,
        entries,
    };
    lib.import_dat_source(system, DatSource::Redump, &dat, None)
        .unwrap();
}

#[test]
fn a_serial_never_identifies_a_cd_of_the_machine() {
    let mut env = Env::with_pcecd();
    let other = line("By Serial (Europe)", &sectors(3, 1), Some("T-93175"));
    import(&mut env.lib, "pcenginecd", vec![other]);
    env.put(&["pcenginecd", "x.cue"], ONE_TRACK.as_bytes());
    env.put(&["pcenginecd", "t.bin"], &megacd_track(1));
    for scan in ["first", "second"] {
        env.scan();
        let game = env.only_game();
        assert_eq!(
            (game.title.as_str(), game.identification, game.region),
            ("x", Identification::Unknown, None),
            "{scan} scan"
        );
    }
}

/// Every column of every row of `game` and `game_media`.
fn dump(db: &Path) -> Vec<String> {
    let conn = rusqlite::Connection::open(db).unwrap();
    let mut out = Vec::new();
    for table in ["game", "game_media"] {
        let mut stmt = conn
            .prepare(&format!("SELECT * FROM {table} ORDER BY path"))
            .unwrap();
        let columns = stmt.column_count();
        let rows = stmt
            .query_map([], |r| {
                (0..columns)
                    .map(|i| r.get::<_, rusqlite::types::Value>(i))
                    .collect::<Result<Vec<_>, _>>()
            })
            .unwrap();
        out.extend(rows.map(|row| format!("{table} {:?}", row.unwrap())));
    }
    out
}

/// The CDs of the official systems, in their folders and elsewhere, give the same rows and the same report whether or
/// not a machine with CDs was added, even one whose DAT lists the same discs.
#[test]
fn a_machine_with_cds_changes_nothing_for_the_official_systems() {
    let env = Env::new();
    let by_serial = megacd_track(1);
    let by_crc = sectors(9, 2);
    let mut opera = noise(40 * 2048, 3);
    opera[..7].copy_from_slice(b"\x01ZZZZZ\x01");
    for folder in ["megacd", "misc"] {
        env.put(&[folder, "serial", "a.cue"], ONE_TRACK.as_bytes());
        env.put(&[folder, "serial", "t.bin"], &by_serial);
    }
    // The data track is not the first one: an official system still looks at the first file.
    let second = "FILE \"a.bin\" BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n\
                  FILE \"t.bin\" BINARY\nTRACK 02 MODE1/2352\nINDEX 01 00:00:00\n";
    env.put(&["megacd", "second", "b.cue"], second.as_bytes());
    env.put(&["megacd", "second", "a.bin"], &sectors(2, 4));
    env.put(&["megacd", "second", "t.bin"], &by_crc);
    env.put(&["megacd", "first", "c.cue"], ONE_TRACK.as_bytes());
    env.put(&["megacd", "first", "t.bin"], &by_crc);
    for name in [
        "Named (USA).chd",
        "Named (USA) (Disc 1).chd",
        "Lost.chd",
        "x.nrg",
    ] {
        env.put(&["megacd", name], &noise(2000, 5));
        env.put(&["misc", name], &noise(2000, 6));
    }
    env.put(&["misc", "Named (USA).m3u"], b"Lost.chd\n");
    env.put(&["megacd", "Tagless.m3u"], b"Lost.chd\n");
    env.put(&["psx", "Set (Disc 1).cue"], b"FILE \"p1.bin\" BINARY\n");
    env.put(&["psx", "Set (Disc 2).cue"], b"FILE \"p2.bin\" BINARY\n");
    env.put(&["psx", "p1.bin"], &sectors(3, 7));
    env.put(&["psx", "p2.bin"], &sectors(3, 8));
    env.put(&["misc", "game.pbp"], &noise(2000, 9));
    env.put(&["misc", "opera.iso"], &opera);
    env.put(&["3do", "opera.iso"], &opera);
    env.put(&["misc", "track.bin"], &sectors(4, 10));
    env.put(&["megadrive", "rom.bin"], &noise(4000, 11));
    env.put(&["dos", "image.iso"], &noise(4000, 12));
    for (ext, bytes) in archives(ONE_TRACK.as_bytes(), &[("Disc/t.bin", &by_crc)]) {
        env.put(&["megacd", &format!("packed.{ext}")], &bytes);
        env.put(&["misc", &format!("packed.{ext}")], &bytes);
        env.put(&["psx", &format!("other.{ext}")], &bytes);
    }
    env.put(&["misc", "bare.zip"], &zip_bytes(&[("t.bin", &by_crc)]));

    let lines = || {
        vec![
            line("By Serial (Europe)", &sectors(1, 20), Some("T-93175")),
            line("By Track (Japan)", &by_crc, None),
            line("Named (USA)", &sectors(1, 21), None),
            line("Tagless", &sectors(1, 22), None),
        ]
    };
    let play = |added: bool| {
        let db = env.roms.parent().unwrap().join(format!("{added}.sqlite"));
        let mut lib = Library::open(&db).unwrap().0;
        import(&mut lib, "megacd", lines());
        if added {
            env.add(&pcecd());
            import(&mut lib, "pcenginecd", lines());
        }
        let reports = [
            common::scan(&mut lib, &env.roms),
            common::scan(&mut lib, &env.roms),
        ];
        let games = lib.games().unwrap().len();
        drop(lib);
        (reports, games, dump(&db))
    };
    let (reports, games, rows) = play(false);
    // The first file only: the data in second place is not looked at.
    let how = |name: &str| rows.iter().find(|r| r.contains(name)).unwrap();
    assert!(how("b.cue").contains("unknown"), "{}", how("b.cue"));
    assert!(how("c.cue").contains("crc32_size"), "{}", how("c.cue"));
    assert!(how("a.cue").contains("serial"), "{}", how("a.cue"));
    assert!(games >= 18, "{games} games");
    assert!(reports[0].unclassified > 0 && !reports[0].errors.is_empty());
    let (with_reports, _, with_rows) = play(true);
    assert_eq!(with_rows, rows);
    assert_eq!(with_reports, reports);
}

/// A definition written by hand with the id of an official system: it only counts under its folder too.
#[test]
fn a_machine_that_took_the_id_of_an_official_system_gets_nothing_outside_its_folder() {
    let mut env = Env::with_pcecd();
    let file = env.systems.join("pcenginecd.toml");
    let text = fs::read_to_string(&file)
        .unwrap()
        .replace("pcenginecd", "3do")
        .replace(PCECD, "Demo - Not A 3DO");
    fs::write(env.systems.join("3do.toml"), text).unwrap();
    fs::remove_file(file).unwrap();
    let loaded = Catalog::load(&env.systems);
    assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
    install_catalog(loaded.catalog);
    let mut opera = noise(40 * 2048, 3);
    opera[..7].copy_from_slice(b"\x01ZZZZZ\x01");
    env.put(&["misc", "a.iso"], &opera);
    env.put(&["misc", "b.bin"], &opera);
    env.put(&["3do", "c.iso"], &opera);
    let report = env.scan();
    let mine = ("3do/c.iso".to_owned(), "3do".to_owned(), "c".to_owned());
    assert_eq!(env.listed(), [mine]);
    assert_eq!(report.unclassified, 2, "{report:?}");
}
