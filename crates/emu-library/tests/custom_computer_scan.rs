//! 8.6: computers added by the user (design v8.6 sections 3, 5.3 and 6), through the public API only: a definition
//! written and published, files dropped in a temporary `roms/`, then what the scan lists. Images are generated, never a
//! real game.
//!
//! The catalog is process-wide: every test takes `LOCK` through `Env`, which puts the official one back.

mod common;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use common::{Base, noise, write, zip_bytes};
use emu_library::{
    Catalog, CustomSystemDraft, DISK_IMAGE_EXTENSIONS, DefinitionOrigin, Game, ScanReport,
    TidyOptions, computer_extensions, install_catalog, write_custom,
};

static LOCK: Mutex<()> = Mutex::new(());

/// Id and folder of the added machine.
const MINE: &str = "zzmachine";

/// A temporary data folder and its library; holds the process-wide catalog for its lifetime.
struct Env {
    base: Base,
    systems: PathBuf,
    _guard: MutexGuard<'static, ()>,
}

impl Env {
    fn new() -> Self {
        let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        install_catalog(Catalog::official());
        let base = Base::on_disk();
        Env {
            systems: base.dir.path().join("systems"),
            base,
            _guard: guard,
        }
    }

    fn with(computer: bool, extensions: &[&str]) -> Self {
        let env = Env::new();
        env.define(computer, extensions);
        env
    }

    /// Writes the definition (again) and publishes the catalog, as the application does.
    fn define(&self, computer: bool, extensions: &[&str]) {
        let known = Catalog::load(&self.systems).catalog;
        write_custom(&self.systems, &draft(computer, extensions), &known).unwrap();
        let loaded = Catalog::load(&self.systems);
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        install_catalog(loaded.catalog);
    }

    fn put(&self, path: &[&str], data: &[u8]) {
        write(&at(&self.base.roms, path), data);
    }

    /// Files of their own content.
    fn put_all(&self, folder: &str, names: &[&str]) {
        for name in names {
            self.put(&[folder, name], &blob(name));
        }
    }

    fn zip(&self, path: &[&str], names: &[&str]) {
        self.put(path, &zip_bytes(&borrowed(&contents(names))));
    }

    fn scan(&mut self) -> ScanReport {
        self.base.scan()
    }

    fn listed(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = self
            .base
            .lib
            .games()
            .unwrap()
            .iter()
            .map(|g| self.row(g))
            .collect();
        rows.sort();
        rows
    }

    fn row(&self, g: &Game) -> Row {
        Row {
            path: rel(&self.base.roms, &g.path),
            system: g.system.clone(),
            title: g.title.clone(),
            entry: g.entry.clone(),
            media: g.media.iter().map(|m| rel(&self.base.roms, m)).collect(),
        }
    }

    fn only(&self) -> Row {
        let mut rows = self.listed();
        assert_eq!(rows.len(), 1, "{rows:#?}");
        rows.remove(0)
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        install_catalog(Catalog::official());
    }
}

/// A game as the library lists it, paths below `roms/` with `/`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Row {
    path: String,
    system: String,
    title: String,
    entry: Option<String>,
    media: Vec<String>,
}

fn at(root: &Path, path: &[&str]) -> PathBuf {
    path.iter().fold(root.to_path_buf(), |p, c| p.join(c))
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

/// Bytes proper to a name.
fn blob(name: &str) -> Vec<u8> {
    let seed = name
        .bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    noise(2048, seed)
}

fn contents(names: &[&str]) -> Vec<(String, Vec<u8>)> {
    names.iter().map(|n| ((*n).to_owned(), blob(n))).collect()
}

fn borrowed(files: &[(String, Vec<u8>)]) -> Vec<(&str, &[u8])> {
    files.iter().map(|(n, d)| (&n[..], &d[..])).collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn draft(computer: bool, extensions: &[&str]) -> CustomSystemDraft {
    CustomSystemDraft {
        id: MINE.into(),
        name: "Demo Machine".into(),
        database: Some("Demo - Fictional - Machine".into()),
        extensions: strings(extensions),
        dats: Vec::new(),
        screenscraper: None,
        igdb: None,
        cores: strings(&["demo_core"]),
        ignored_firmware: Vec::new(),
        computer,
        origin: DefinitionOrigin {
            core: "demo_core".into(),
            info_name: None,
            created_by: "8.6.0".into(),
            created_unix: 1_764_028_800,
        },
    }
}

// ---- the official computers, with and without an added machine ----

#[test]
fn adding_a_machine_with_dsk_keeps_the_disks_of_cpc_grouped() {
    let mut env = Env::with(false, &["dsk"]);
    env.put_all("cpc", &["Quest (Disk 1).dsk", "Quest (Disk 2).dsk"]);
    env.scan();
    let game = env.only();
    assert_eq!((&game.system[..], &game.title[..]), ("cpc", "Quest"));
    assert_eq!(
        game.media,
        ["cpc/Quest (Disk 1).dsk", "cpc/Quest (Disk 2).dsk"]
    );
}

/// Several disks per official computer, loose and in archives, in its folder and in a folder that names no system.
fn official_disks(env: &Env) {
    for (id, ext) in [
        ("cpc", "dsk"),
        ("atarist", "st"),
        ("amiga", "adf"),
        ("c64", "d64"),
        ("dos", "img"),
        ("dos", "ima"),
    ] {
        for folder in [id, "misc"] {
            let name = |n: u32| format!("Quest {ext} (Disk {n} of 2).{ext}");
            env.put_all(folder, &[&name(1), &name(2)]);
            // The files beside the disks are of no official system.
            let inside = ["notes.txt", "tool.rom", &name(2), &name(1), "extra.tap2"];
            env.zip(&[folder, &format!("Packed {ext}.zip")], &inside);
            let packed = sevenz::write(
                sevenz::Method::Lzma2,
                true,
                &borrowed(&contents(&inside)),
                &[],
            );
            env.put(&[folder, &format!("Solid {ext}.7z")], &packed);
        }
    }
    env.put_all("c64", &["Tape (Side A).tap", "Tape (Side B).tap"]);
    env.put_all("cpc", &["Tape (Side A).cdt", "Tape (Side B).cdt"]);
    env.zip(&["misc", "Mixed.zip"], &["a.dsk", "b.d64"]);
}

#[test]
fn the_official_computers_are_listed_the_same_with_and_without_an_added_machine() {
    let mut plain = Env::new();
    official_disks(&plain);
    let report = plain.scan();
    let expected = plain.listed();
    let grouped = expected.iter().filter(|r| !r.media.is_empty()).count();
    assert!(grouped >= 24, "{grouped} groups: {expected:#?}");
    drop(plain);

    let shared = [
        "dsk", "st", "adf", "d64", "tap", "cdt", "ima", "txt", "rom", "tap2",
    ];
    let with_img = [&shared[..], &["img", "bin"]].concat();
    for (computer, extensions) in [(false, &shared[..]), (true, &with_img[..])] {
        let mut env = Env::with(computer, extensions);
        official_disks(&env);
        let with = env.scan();
        assert_eq!(env.listed(), expected, "computer: {computer}");
        assert_eq!(
            (with.added, with.ignored_mixed_archives, with.errors.len()),
            (
                report.added,
                report.ignored_mixed_archives,
                report.errors.len()
            )
        );
    }
}

/// With a machine added in 8.5, the disks of an official computer were games of their own.
#[test]
fn a_disk_that_joins_its_game_gives_it_its_favourite_and_history() {
    for (id, computer) in [("cpc", false), (MINE, true)] {
        let mut env = Env::with(computer, &["dsk"]);
        env.put_all(id, &["Quest (Disk 2).dsk"]);
        env.scan();
        let second = env.base.game("Quest (Disk 2).dsk").id;
        env.base.lib.set_favorite(second, true).unwrap();
        env.base.lib.record_played(second, 1_700_000_000).unwrap();
        env.put_all(id, &["Quest (Disk 1).dsk"]);
        env.scan();
        let game = env.base.game("Quest (Disk 1).dsk");
        assert_eq!(env.only().media.len(), 2);
        assert_eq!(
            (game.favorite, game.play_count, game.last_played_unix),
            (true, 1, Some(1_700_000_000)),
            "{id}"
        );
    }
}

/// The row 8.5 wrote for an archive of disks when an added machine took their extension: one disk, on its own.
#[test]
fn an_archive_of_disks_stored_apart_by_8_5_is_grouped_again() {
    let mut env = Env::with(false, &["dsk"]);
    env.zip(&["cpc", "Pack.zip"], &["P (Disk 2).dsk", "P (Disk 1).dsk"]);
    env.zip(&["cpc", "Single.zip"], &["Single.dsk"]);
    env.scan();
    let expected = env.listed();
    assert_eq!(expected[0].media, ["cpc/Pack.zip"]);
    env.base.sql(
        "DELETE FROM game_media;
         UPDATE game SET entry = 'P (Disk 2).dsk', favorite = 1 WHERE path LIKE '%Pack.zip'",
    );
    let report = env.scan();
    assert_eq!((report.updated, report.unchanged), (1, 1), "{report:?}");
    assert_eq!(env.listed(), expected);
    assert!(env.base.game("Pack.zip").favorite);
}

// ---- the folder of an added computer ----

const COMPUTER: &[&str] = &["dim", "dsk", "hdm", "tap", "z80", "img", "bat"];

#[test]
fn the_disks_of_an_added_computer_are_one_game() {
    let mut env = Env::with(true, COMPUTER);
    // `dim` is of the Atari ST too: the folder decides.
    let disks = ["Fight (Disk 1 of 2).dim", "Fight (Disk 2 of 2).dim"];
    env.put_all(MINE, &disks);
    env.scan();
    let game = env.only();
    assert_eq!((&game.system[..], &game.title[..]), (MINE, "Fight"));
    assert_eq!(game.media, disks.map(|d| format!("{MINE}/{d}")));
}

#[test]
fn a_playlist_in_the_folder_of_an_added_computer_is_its_game() {
    let mut env = Env::with(true, COMPUTER);
    env.put_all(MINE, &["one.hdm", "two.hdm"]);
    env.put(&[MINE, "Fight.m3u"], b"two.hdm\none.hdm\n");
    env.scan();
    let game = env.only();
    assert_eq!(game.path, format!("{MINE}/Fight.m3u"));
    assert_eq!((&game.system[..], &game.title[..]), (MINE, "Fight"));
    assert_eq!(
        game.media,
        [format!("{MINE}/two.hdm"), format!("{MINE}/one.hdm")]
    );
    assert_eq!(env.scan().unchanged, 1);
}

/// Entries of an archive => the one launched, and whether the game has several disks (design v8.6 section 5.3).
#[test]
fn an_archive_of_an_added_computer_follows_one_rule() {
    let cases: [(&[&str], &str, bool); 8] = [
        (
            &["G (Disk 2 of 2).dim", "G (Disk 1 of 2).dim"],
            "G (Disk 1 of 2).dim",
            true,
        ),
        // What macOS adds is no disk, whatever its folder.
        (
            &["__MACOSX/._System.img", "System.img", "._System.img"],
            "System.img",
            false,
        ),
        (
            &[
                "__MACOSX/b.dsk",
                "b.dsk",
                "__MACOSX/._b.dsk",
                "a.dsk",
                "x/._a.dsk",
            ],
            "a.dsk",
            true,
        ),
        // Disks, and nothing else.
        (&["game.tap", "game.dsk"], "game.dsk", false),
        (
            &["go.bat", "b.dsk", "list.m3u", "a.hdm", "c.prg"],
            "a.hdm",
            true,
        ),
        // No disk: the first one only.
        (&["2.z80", "1.z80", "3.z80"], "2.z80", false),
        (&["list.m3u", "._1.tap", "1.tap", "2.tap"], "1.tap", false),
        (&["demo.prg", "demo.tap"], "demo.tap", false),
    ];
    for (entries, launched, several) in cases {
        for seven in [false, true] {
            let mut env = Env::with(true, COMPUTER);
            let name = if seven { "Game.7z" } else { "Game.zip" };
            if seven {
                let files = contents(entries);
                let bytes = sevenz::write(sevenz::Method::Lzma2, true, &borrowed(&files), &[]);
                env.put(&[MINE, name], &bytes);
            } else {
                env.zip(&[MINE, name], entries);
            }
            let report = env.scan();
            assert!(report.errors.is_empty(), "{entries:?}: {report:?}");
            let game = env.only();
            assert_eq!(game.system, MINE, "{entries:?}");
            assert_eq!(game.entry.as_deref(), Some(launched), "{entries:?}");
            assert_eq!(!game.media.is_empty(), several, "{entries:?}");
            assert_eq!(env.scan().unchanged, 1, "{entries:?}");
        }
    }
}

/// The disks of another machine keep their own, as in any folder.
#[test]
fn what_the_added_computer_does_not_take_is_left_to_the_official_ones() {
    let mut env = Env::with(true, &["tap"]);
    env.put_all(MINE, &["Duo (Disk 1).st", "Duo (Disk 2).st"]);
    env.zip(&[MINE, "Pack.zip"], &["P (Disk 2).st", "P (Disk 1).st"]);
    env.scan();
    let rows = env.listed();
    let short: Vec<_> = rows
        .iter()
        .map(|r| (&r.system[..], &r.title[..], r.media.len()))
        .collect();
    assert_eq!(short, [("atarist", "Duo", 2), ("atarist", "Pack", 1)]);
}

#[test]
fn nothing_outside_the_folder_goes_to_the_added_computer() {
    let mut env = Env::with(true, COMPUTER);
    env.put_all("misc", &["a.hdm", "b (Disk 1).hdm", "b (Disk 2).hdm"]);
    env.put_all("misc", &["Shared (Disk 1).dsk", "Shared (Disk 2).dsk"]);
    env.put_all("cpc", &["c.hdm", "d.z80"]);
    env.put(&["misc", "list.m3u"], b"a.hdm\n");
    env.zip(&["misc", "e.zip"], &["e.hdm"]);
    env.zip(&["misc", "f.zip"], &["f (Disk 1).hdm", "f (Disk 2).hdm"]);
    let report = env.scan();
    let game = env.only();
    assert_eq!((&game.system[..], &game.title[..]), ("cpc", "Shared"));
    // `a.hdm` is behind its playlist.
    assert_eq!(report.unclassified, 7, "{report:?}");
}

/// Some cores of 8-bit computers take a `.com` of their own; anywhere else it stays a DOS program.
#[test]
fn a_loose_program_is_a_game_only_in_the_folder_of_the_computer_that_takes_it() {
    let mut env = Env::with(true, &["atr", "com", "bat"]);
    env.put_all(MINE, &["Game.com", "Other.BAT", "setup.exe"]);
    for folder in ["misc", "dos", "cpc"] {
        env.put_all(folder, &["Game.com", "Other.bat"]);
    }
    let report = env.scan();
    let rows = env.listed();
    let paths: Vec<_> = rows.iter().map(|r| (&r.system[..], &r.path[..])).collect();
    assert_eq!(
        paths,
        [(MINE, "zzmachine/Game.com"), (MINE, "zzmachine/Other.BAT")]
    );
    assert_eq!(report.ignored_loose_executables, 2, "{report:?}");
    assert_eq!(env.scan().unchanged, 2);

    // The same definition without the box: a console, as in 8.5.
    env.define(false, &["atr", "com", "bat"]);
    env.scan();
    assert!(env.listed().is_empty());
}

/// Extensions no official computer groups.
#[test]
fn the_disks_only_the_added_computer_takes_are_one_game() {
    for ext in ["hdm", "atr"] {
        let mut env = Env::with(true, &[ext]);
        let disks = [1, 2].map(|n| format!("Fight (Disk {n} of 2).{ext}"));
        env.put_all(MINE, &[&disks[0], &disks[1]]);
        env.scan();
        let game = env.only();
        assert_eq!((&game.system[..], &game.title[..]), (MINE, "Fight"));
        assert_eq!(game.media, disks.map(|d| format!("{MINE}/{d}")));
    }
}

/// A playlist follows its images, wherever it is.
#[test]
fn a_playlist_above_the_folder_goes_to_the_computer_of_its_disks() {
    let mut env = Env::with(true, COMPUTER);
    env.put_all(MINE, &["one.hdm", "two.hdm"]);
    env.put(&["Fight.m3u"], b"zzmachine/one.hdm\nzzmachine/two.hdm\n");
    env.scan();
    let game = env.only();
    assert_eq!((&game.system[..], &game.path[..]), (MINE, "Fight.m3u"));
    assert_eq!(
        game.media,
        [format!("{MINE}/one.hdm"), format!("{MINE}/two.hdm")]
    );
}

#[test]
fn a_playlist_in_an_archive_is_never_what_is_launched() {
    let mut env = Env::with(true, COMPUTER);
    env.zip(&[MINE, "Alone.zip"], &["list.m3u"]);
    env.zip(&[MINE, "Beside.zip"], &["list.m3u", "game.st"]);
    env.scan();
    let game = env.only();
    assert_eq!((&game.system[..], &game.title[..]), ("atarist", "Beside"));
    assert_eq!(game.entry.as_deref(), Some("game.st"));
}

/// The first disk cannot be read: the second one is not removed with its data, it joins the game later.
#[cfg(unix)]
#[test]
fn a_disk_keeps_its_row_until_the_first_one_has_its_own() {
    use std::os::unix::fs::PermissionsExt;
    let mut env = Env::with(true, &["dsk"]);
    env.put_all(MINE, &["Quest (Disk 2).dsk"]);
    env.scan();
    let second = env.base.game("Quest (Disk 2).dsk").id;
    env.base.lib.set_favorite(second, true).unwrap();
    env.base.lib.record_played(second, 1_700_000_000).unwrap();

    env.put_all(MINE, &["Quest (Disk 1).dsk"]);
    let first = at(&env.base.roms, &[MINE, "Quest (Disk 1).dsk"]);
    let mode = |m| std::fs::set_permissions(&first, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if std::fs::File::open(&first).is_ok() {
        return; // Root reads everything.
    }
    let report = env.scan();
    assert_eq!((report.errors.len(), report.removed), (1, 0), "{report:?}");
    let game = env.base.game("Quest (Disk 2).dsk");
    assert_eq!((game.id, game.favorite, game.play_count), (second, true, 1));

    mode(0o644);
    env.scan();
    assert_eq!(env.only().media.len(), 2);
    let game = env.base.game("Quest (Disk 1).dsk");
    assert_eq!((game.favorite, game.play_count), (true, 1));
}

// ---- the box, ticked then unticked ----

#[test]
fn ticking_the_box_groups_the_disks_and_unticking_it_separates_them() {
    let mut env = Env::with(false, &["dsk", "tap"]);
    env.put_all(MINE, &["Quest (Disk 1).dsk", "Quest (Disk 2).dsk"]);
    env.zip(
        &[MINE, "Pack.zip"],
        &["P.tap", "P (Disk 2).dsk", "P (Disk 1).dsk"],
    );
    env.scan();
    let apart = env.listed();
    assert_eq!(apart.len(), 3, "{apart:#?}");
    assert!(apart.iter().all(|r| r.media.is_empty()));
    let second = env.base.game("Quest (Disk 2).dsk").id;
    env.base.lib.set_favorite(second, true).unwrap();
    env.base.lib.record_played(second, 1_700_000_000).unwrap();

    env.define(true, &["dsk", "tap"]);
    env.scan();
    let rows = env.listed();
    assert_eq!(rows.len(), 2, "{rows:#?}");
    let pack = &rows[0];
    assert_eq!(pack.entry.as_deref(), Some("P (Disk 1).dsk"));
    assert_eq!(pack.media, [format!("{MINE}/Pack.zip")]);
    assert_eq!((&rows[1].title[..], rows[1].media.len()), ("Quest", 2));
    let game = env.base.game("Quest (Disk 1).dsk");
    assert_eq!((game.favorite, game.play_count), (true, 1));

    env.define(false, &["dsk", "tap"]);
    env.scan();
    assert_eq!(env.listed(), apart);
    assert!(env.base.game("Quest (Disk 1).dsk").favorite);
}

/// Listed before the definition: the archive of a computer was the one of a DOS game when it held a program.
#[test]
fn an_archive_taken_for_a_dos_game_goes_to_the_computer_added_later() {
    let mut env = Env::new();
    env.zip(&[MINE, "Game.zip"], &["go.bat", "game.dsk"]);
    env.scan();
    assert_eq!(env.only().system, "dos");
    env.define(true, COMPUTER);
    env.scan();
    let game = env.only();
    assert_eq!(game.system, MINE);
    assert_eq!(game.entry.as_deref(), Some("game.dsk"));
}

// ---- extensions ----

#[test]
fn the_extensions_of_a_core_give_those_of_its_computer() {
    let of = |list: &str| computer_extensions(&strings(&list.split('|').collect::<Vec<_>>()));
    // The six cores measured in docs/essais-ordinateurs-8.6.md, shortened.
    assert_eq!(
        of("tzx|tap|z80|dsk|ipf|zip|m3u"),
        ["tzx", "tap", "z80", "dsk", "ipf"]
    );
    assert_eq!(of("xfd|atr|bin|zip|7z|m3u|m3u8"), ["xfd", "atr", "bin"]);
    assert_eq!(
        of("DIM|img|d88|88D|hdf|m3u|zip|img"),
        ["dim", "img", "d88", "88d", "hdf"]
    );
    // CDs: `bin` is one of their tracks, `img` stays a disk.
    assert_eq!(
        of("dsk|img|bin|CUE|chd|iso|ccd|toc|mdf|nrg"),
        ["dsk", "img"]
    );
    assert!(of("zip|m3u|cue|bin|not valid|").is_empty());
}

/// Such a file names disks that the core opens where they are: the originals, not the working copies.
#[test]
fn a_computer_takes_no_file_that_lists_the_paths_of_its_disks() {
    let of = |list: &str| computer_extensions(&strings(&list.split('|').collect::<Vec<_>>()));
    // px68k (X68000), np2kai (PC-98), vice_x128 (Commodore 128), applewin (Apple II), rvvm; lists shortened.
    assert_eq!(of("dim|xdf|hdf|cmd|m3u"), ["dim", "xdf", "hdf"]);
    assert_eq!(of("d88|hdi|CMD|m3u"), ["d88", "hdi"]);
    assert_eq!(of("d64|vfl|prg|cmd|m3u"), ["d64", "prg"]);
    assert_eq!(of("dsk|hdv|yaml|m3u"), ["dsk", "hdv"]);
    assert!(of("rvvm").is_empty());
}

#[test]
fn a_tape_a_snapshot_or_a_program_is_no_disk_image() {
    for ext in [
        "88d", "2hd", "dup", "2mg", "2img", "hdv", "dcm", "atx", "sap", "scl", "dsk", "img", "hdf",
    ] {
        assert!(DISK_IMAGE_EXTENSIONS.contains(&ext), "{ext}");
    }
    for ext in [
        "tap", "tzx", "cas", "z80", "sna", "bin", "rom", "prg", "m3u",
    ] {
        assert!(!DISK_IMAGE_EXTENSIONS.contains(&ext), "{ext}");
    }
}

// ---- the tidy ----

/// What the tidy offers for a playlist outside the folders does not depend on the added computer.
#[test]
fn the_tidy_never_offers_the_added_computer_for_a_playlist() {
    let candidates = |env: &Env| {
        env.put_all("misc", &["a.hdm", "b.hdm"]);
        env.put(&["misc", "Set.m3u"], b"a.hdm\nb.hdm\n");
        let journals = env.base.dir.path().join("rangement");
        let options = TidyOptions::new(&env.base.roms, &journals).unwrap();
        let plan = env
            .base
            .lib
            .plan_tidy(&options, &common::never(), &mut |_| {})
            .unwrap();
        common::unit(&plan, "Set").candidates.clone()
    };
    let plain = Env::new();
    let expected = candidates(&plain);
    drop(plain);
    assert_eq!(candidates(&Env::with(true, COMPUTER)), expected);
}
