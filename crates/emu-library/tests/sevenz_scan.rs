//! `.7z` archives through the scan (ADR 0027): the rules of the `.zip`, played on both formats by the same tests, then
//! what is proper to the `.7z`. Archives are generated, never a ROM.

mod common;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use common::TestDir;
use common::{noise, write};
use emu_library::archive::{MAX_7Z_ENTRIES, MAX_ARCHIVE_FILE_BYTES, MAX_SCAN_DECODE};
use emu_library::{
    CoverKind, CoverState, Dat, DatEntry, Game, Identification, Library, LibraryError, ScanOptions,
    ScanReport, TidyBlock, TidyReason, TidyStatus, hash_reader,
};
use sevenz::{Method, RawArchive};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Zip,
    SevenZ,
}

type Files<'a> = Vec<(&'a str, &'a [u8])>;

const BOTH: [Format; 2] = [Format::Zip, Format::SevenZ];

impl Format {
    fn ext(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::SevenZ => "7z",
        }
    }

    fn pack(self, files: &[(&str, &[u8])]) -> Vec<u8> {
        match self {
            Format::SevenZ => sevenz::write(Method::Lzma2, true, files, &["folder"]),
            Format::Zip => {
                let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
                for (name, data) in files {
                    w.start_file(*name, zip::write::SimpleFileOptions::default())
                        .unwrap();
                    w.write_all(data).unwrap();
                }
                w.finish().unwrap().into_inner()
            }
        }
    }
}

struct Fx {
    dir: TestDir,
    roms: PathBuf,
    lib: Library,
}

impl Fx {
    fn new() -> Self {
        let dir = TestDir::new();
        let roms = dir.path().join("roms");
        fs::create_dir(&roms).unwrap();
        let lib = Library::open_in_memory().unwrap();
        Fx { dir, roms, lib }
    }

    fn with_base_on_disk() -> Self {
        let mut fx = Self::new();
        fx.lib = Library::open(&fx.dir.path().join("library.sqlite"))
            .unwrap()
            .0;
        fx
    }

    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.roms.join(name);
        write(&path, bytes);
        path
    }

    fn options(&self) -> ScanOptions {
        ScanOptions {
            roots: vec![self.roms.clone()],
            ..ScanOptions::default()
        }
    }

    fn scan(&mut self) -> ScanReport {
        let options = self.options();
        self.lib
            .scan(&options, &AtomicBool::new(false), &mut |_| {})
            .unwrap()
    }

    fn find(&self, name: &str) -> Option<Game> {
        let games = self.lib.games().unwrap();
        games
            .into_iter()
            .find(|g| g.path.file_name().unwrap() == name)
    }

    fn game(&self, name: &str) -> Game {
        self.find(name)
            .unwrap_or_else(|| panic!("{name} not in library"))
    }

    fn import(&mut self, system: &str, game: &str, data: &[u8]) {
        let h = hash_reader(data, data.len() as u64, None, u64::MAX)
            .unwrap()
            .full;
        let dat = Dat {
            name: "test".into(),
            version: None,
            entries: vec![DatEntry {
                game: game.into(),
                rom_name: format!("{game}.rom"),
                size: h.size,
                crc32: h.crc32,
                sha1: h.sha1,
                serial: None,
                region: None,
            }],
        };
        self.lib.import_dat(system, &dat, None).unwrap();
    }

    fn sql(&self, sql: &str) {
        let conn = rusqlite::Connection::open(self.dir.path().join("library.sqlite")).unwrap();
        conn.execute_batch(sql).unwrap();
    }
}

fn error_of(report: &ScanReport, name: &str) -> Option<String> {
    let of_file = |p: &Path| p.file_name().is_some_and(|n| n == name);
    let hit = report.errors.iter().find(|(p, _)| of_file(p));
    hit.map(|(_, message)| message.clone())
}

fn set_mtime(path: &Path, secs: u64) {
    let f = fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

fn ines(body: &[u8]) -> Vec<u8> {
    let mut rom = b"NES\x1A".to_vec();
    rom.extend_from_slice(&[0; 12]);
    rom.extend_from_slice(body);
    rom
}

fn with_magic(magic: &[u8], at: usize, seed: u32) -> Vec<u8> {
    let mut rom = noise(64 * 1024, seed);
    rom[at..at + magic.len()].copy_from_slice(magic);
    rom
}

/// Overwrites the packed streams: the header stays right.
fn damage_data(archive: &mut [u8]) {
    let header = sevenz::header_range(archive).unwrap().start;
    archive[sevenz::PACKED_START..header].fill(0xFF);
}

struct Cartridge {
    system: &'static str,
    entry: &'static str,
    content: Vec<u8>,
    /// What the DAT lists: the content without its dump header.
    listed: Vec<u8>,
    /// Recognised from the header of a `.7z` alone.
    header_only: bool,
}

fn cartridges() -> Vec<Cartridge> {
    let plain = |system, entry, seed| {
        let content = noise(4096, seed);
        Cartridge {
            system,
            entry,
            listed: content.clone(),
            content,
            header_only: true,
        }
    };
    let decoded = |system, entry, content: Vec<u8>, skip: usize| Cartridge {
        system,
        entry,
        listed: content[skip..].to_vec(),
        content,
        header_only: false,
    };
    let mut copier = vec![0; 512];
    copier.extend(noise(4096, 21));
    vec![
        plain("megadrive", "a.md", 1),
        plain("snes", "b.sfc", 2),
        plain("gb", "c.gb", 3),
        plain("gbc", "d.gbc", 4),
        plain("gamegear", "e.gg", 5),
        plain("mastersystem", "f.sms", 6),
        plain("gba", "g.gba", 7),
        plain("32x", "h.32x", 8),
        decoded("nes", "i.nes", ines(&noise(8192, 20)), 16),
        decoded("snes", "j.smc", copier, 512),
        decoded(
            "megadrive",
            "k.bin",
            with_magic(b"SEGA MEGA DRIVE", 0x100, 22),
            0,
        ),
        decoded("32x", "l.bin", with_magic(b"SEGA 32X", 0x100, 23), 0),
    ]
}

// ------------------------------------------------------------------------------------------------- recognised games

#[test]
fn a_cartridge_of_every_system_is_recognised_dat_imported_before_or_after() {
    for format in BOTH {
        for c in cartridges() {
            for before in [true, false] {
                let what = format!("{format:?} {} {} before={before}", c.system, c.entry);
                let mut fx = Fx::new();
                let file = format!("mystery.{}", format.ext());
                let files = [("readme.txt", &b"hello"[..]), (c.entry, &c.content)];
                fx.put(&file, &format.pack(&files));
                if before {
                    fx.import(c.system, "Known (World)", &c.listed);
                }
                let report = fx.scan();
                assert_eq!((report.added, report.errors.len()), (1, 0), "{what}");
                if !before {
                    assert_eq!(fx.game(&file).system, c.system, "{what}");
                    fx.import(c.system, "Known (World)", &c.listed);
                }
                let game = fx.game(&file);
                assert_eq!(game.title, "Known (World)", "{what}");
                assert_eq!(game.system, c.system, "{what}");
                assert_eq!(game.entry.as_deref(), Some(c.entry), "{what}");
                assert_eq!(game.size, c.content.len() as u64, "{what}");
                assert_eq!(game.crc32, Some(crc32fast::hash(&c.content)), "{what}");
                let expected = if format == Format::SevenZ && game.sha1.is_none() {
                    Identification::Crc32Size
                } else {
                    Identification::Sha1
                };
                assert_eq!(game.identification, expected, "{what}");
                if format == Format::SevenZ && c.header_only {
                    assert_eq!(game.sha1, None, "{what}: decoded for nothing");
                }
                assert_eq!(fx.scan().unchanged, 1, "{what}");
            }
        }
    }
}

/// The compressed data is destroyed, the header is right: only what has to be decoded notices.
#[test]
fn the_header_is_enough_unless_a_dump_header_may_have_to_be_removed() {
    for c in cartridges() {
        let mut fx = Fx::new();
        let mut bytes = Format::SevenZ.pack(&[(c.entry, &c.content)]);
        damage_data(&mut bytes);
        fx.put("a.7z", &bytes);
        fx.import(c.system, "Known (World)", &c.listed);
        let report = fx.scan();
        if c.header_only {
            assert_eq!(fx.game("a.7z").title, "Known (World)", "{}", c.entry);
            assert!(report.errors.is_empty(), "{report:?}");
        } else {
            assert!(fx.find("a.7z").is_none(), "{}", c.entry);
            assert_eq!(
                error_of(&report, "a.7z").as_deref(),
                Some("archive abîmée"),
                "{}",
                c.entry
            );
        }
    }
}

/// `.nes` entries are read in full: the DAT lists the bytes, found only if they were decoded right.
#[test]
fn every_method_is_really_decoded() {
    let rom = ines(&noise(40_000, 1));
    let first = noise(300_000, 2);
    let files = [("first.txt", &first[..]), ("game.nes", &rom[..])];
    let mut archives: Vec<(String, Vec<u8>, Vec<u8>)> = Vec::new();
    for method in Method::ALL {
        for solid in [false, true] {
            let bytes = sevenz::write(method, solid, &files, &[]);
            archives.push((format!("{method:?} solid={solid}"), bytes, rom.clone()));
        }
    }
    let (bcj2, content) = sevenz::bcj2("game.nes");
    archives.push(("BCJ2".into(), bcj2.build(), content));
    let missing = sevenz::missing_crc("game.nes", &rom).build();
    archives.push(("no CRC".into(), missing, rom.clone()));
    for (what, bytes, content) in archives {
        let mut fx = Fx::new();
        fx.put("a.7z", &bytes);
        fx.import("nes", "Known (World)", &content);
        let report = fx.scan();
        assert!(report.errors.is_empty(), "{what}: {report:?}");
        let game = fx.game("a.7z");
        assert_eq!(game.identification, Identification::Sha1, "{what}");
        assert_eq!(game.title, "Known (World)", "{what}");
    }
}

#[test]
fn a_missing_crc_is_computed() {
    let mut fx = Fx::new();
    let rom = noise(5000, 1);
    fx.put("a.7z", &sevenz::missing_crc("a.md", &rom).build());
    fx.import("megadrive", "Known (World)", &rom);
    fx.scan();
    let game = fx.game("a.7z");
    assert_eq!(game.crc32, Some(crc32fast::hash(&rom)));
    assert_eq!(game.identification, Identification::Sha1);
}

#[test]
fn the_cover_follows_a_moved_file_and_goes_with_its_content() {
    for format in BOTH {
        let mut fx = Fx::new();
        let (old, new) = (format!("a.{}", format.ext()), format!("b.{}", format.ext()));
        let path = fx.put(&old, &format.pack(&[("a.md", &noise(4096, 1))]));
        set_mtime(&path, 1_000_000);
        fx.scan();
        let id = fx.game(&old).id;
        let state = CoverState::Cached {
            path: Path::new("megadrive").join("boxart").join("x.png"),
            source: "libretro".into(),
        };
        fx.lib.set_cover(id, CoverKind::Boxart, &state).unwrap();
        fx.lib.set_favorite(id, true).unwrap();
        let has_cover = |fx: &Fx| fx.lib.cover(id, CoverKind::Boxart).unwrap().is_some();

        let moved = fx.roms.join("sub").join(&new);
        fs::create_dir(moved.parent().unwrap()).unwrap();
        fs::rename(&path, &moved).unwrap();
        assert_eq!(fx.scan().moved, 1, "{format:?}");
        assert_eq!((fx.game(&new).id, fx.game(&new).favorite), (id, true));
        assert!(has_cover(&fx), "{format:?}");

        // Packed again, same content.
        let again = [("a.md", &noise(4096, 1)[..]), ("notes.txt", b"n")];
        fs::write(&moved, format.pack(&again)).unwrap();
        set_mtime(&moved, 2_000_000);
        assert_eq!(fx.scan().updated, 1);
        assert!(has_cover(&fx), "{format:?}");

        fs::write(&moved, format.pack(&[("a.md", &noise(4096, 2))])).unwrap();
        set_mtime(&moved, 3_000_000);
        assert_eq!(fx.scan().updated, 1);
        assert_eq!(fx.game(&new).id, id);
        assert!(!has_cover(&fx), "{format:?}");
    }
}

/// An 8.0 never stored a `.7z`; a row of unknown origin must not pass for an unchanged file either.
#[test]
fn an_8_0_base_recognises_its_archives_at_the_first_scan() {
    for with_row in [false, true] {
        let mut fx = Fx::with_base_on_disk();
        let rom = noise(4096, 1);
        fx.put("a.md", &noise(100, 9));
        fx.import("megadrive", "Known (World)", &rom);
        fx.scan();
        let path = fx.put("b.7z", &Format::SevenZ.pack(&[("b.md", &rom)]));
        set_mtime(&path, 1_000_000);
        if with_row {
            fx.sql(&format!(
                "INSERT INTO game (path, system, size, file_size, mtime_unix, title, identification)
                 VALUES ('{}', 'megadrive', {1}, {1}, 1000000, 'b', 'unknown')",
                path.to_str().unwrap().replace('\'', "''"),
                fs::metadata(&path).unwrap().len()
            ));
        }
        let conn = rusqlite::Connection::open(fx.dir.path().join("library.sqlite")).unwrap();
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 8);
        let report = fx.scan();
        assert_eq!((report.added + report.updated, report.unchanged), (1, 1));
        assert_eq!(fx.game("b.7z").title, "Known (World)");
    }
}

// ---------------------------------------------------------------------------------------- same rules as the `.zip`

#[test]
fn both_formats_follow_the_same_rules() {
    let rom = noise(4096, 1);
    let disk = |seed| noise(2000, seed);
    let (d1, d2) = (disk(1), disk(2));
    let cd_track = with_magic(b"SEGADISCSYSTEM", 0, 3);
    let no_game = "aucun jeu reconnu dans l'archive";
    let inner_zip = Format::Zip.pack(&[("a.md", &rom)]);
    let inner_7z = Format::SevenZ.pack(&[("a.md", &rom)]);
    let mut messages: Vec<Vec<Option<String>>> = Vec::new();
    for format in BOTH {
        let mut fx = Fx::new();
        let ext = format.ext();
        let archives: Vec<(&str, Files<'_>)> = vec![
            ("nested", vec![("in.zip", &inner_zip), ("in.7z", &inner_7z)]),
            ("text", vec![("readme.txt", b"hello")]),
            ("cue", vec![("a.cue", b"FILE"), ("a.bin", &rom)]),
            ("iso", vec![("a.iso", &rom)]),
            ("track", vec![("a.bin", &cd_track)]),
            ("empty", vec![("a.md", b"")]),
            ("mixed", vec![("a.dsk", &d1), ("b.d64", &d2)]),
            (
                "disks",
                vec![("G (Disk 2).dsk", &d2), ("G (Disk 1).dsk", &d1)],
            ),
            ("first", vec![("dir/B.MD", &rom), ("a.nes", &rom)]),
            ("program", vec![("RUN.EXE", b"MZ"), ("data.dat", &rom)]),
        ];
        for (name, files) in &archives {
            fx.put(&format!("{name}.{ext}"), &format.pack(files));
        }
        let report = fx.scan();
        assert_eq!(report.ignored_empty, 1, "{format:?}: {report:?}");
        assert_eq!(report.ignored_mixed_archives, 1, "{format:?}");
        let error = |name: &str| error_of(&report, &format!("{name}.{ext}"));
        assert_eq!(error("nested").as_deref(), Some(no_game), "{format:?}");
        assert_eq!(error("text").as_deref(), Some(no_game));
        assert!(error("cue").unwrap().starts_with("Les CD ne se lisent pas"));
        messages.push(["cue", "iso", "track"].map(error).to_vec());

        let mut games = fx.lib.games().unwrap();
        games.sort_by(|a, b| a.path.cmp(&b.path));
        let found: Vec<_> = games
            .iter()
            .map(|g| {
                let stem = g.path.file_stem().unwrap().to_str().unwrap();
                (stem, g.system.as_str(), g.entry.as_deref(), g.media.len())
            })
            .collect();
        assert_eq!(
            found,
            [
                ("disks", "cpc", Some("G (Disk 1).dsk"), 1),
                ("first", "megadrive", Some("B.MD"), 0),
                ("program", "dos", None, 0),
            ],
            "{format:?}"
        );
        assert_eq!(fx.scan().unchanged, 3, "{format:?}");
    }
    assert_eq!(messages[0], messages[1]);
}

#[test]
fn volumes_are_ignored() {
    let mut fx = Fx::new();
    let bytes = Format::SevenZ.pack(&[("a.md", &noise(4096, 1))]);
    fx.put("a.7z.001", &bytes[..100]);
    fx.put("a.7z.002", &bytes[100..]);
    let report = fx.scan();
    assert_eq!((report.added, report.errors.len()), (0, 0), "{report:?}");
}

// --------------------------------------------------------------------------------------------------- refused archives

const ENCRYPTED: &str = "archive chiffrée : emu-rust n'ouvre pas les archives à mot de passe";
const MEMORY: &str = "archive trop gourmande en mémoire : plus de 256 Mio pour la décompresser";
const TOO_BIG: &str =
    "archive trop grosse : plus de 512 Mio à décompresser pour reconnaître le jeu";
const DAMAGED: &str = "archive abîmée";

#[test]
fn refused_archives_say_why_and_their_neighbours_are_recognised() {
    let d = &noise(3000, 1)[..];
    let nes = &ines(d)[..];
    let good = RawArchive::stored(&[("a.md", d)]).build();
    let mut greedy = RawArchive::stored(&[("a.md", d)]);
    greedy.header = sevenz::HeaderForm::Lzma;
    greedy.entries[0].name = vec![u16::from(b'a'); 5 << 20];
    let mut nul = RawArchive::stored(&[("a.md", d)]);
    nul.entries[0].name[0] = 0;
    let len = nes.len() as u64;
    let cases: Vec<(&str, Vec<u8>, &str)> = vec![
        ("data", sevenz::encrypted_data("a.md", d).build(), ENCRYPTED),
        (
            "names",
            sevenz::encrypted_header("a.md", d).build(),
            ENCRYPTED,
        ),
        (
            "zstd",
            sevenz::zstd_method("a.md", d).build(),
            "compression non prise en charge : ZSTD",
        ),
        (
            "zstd-header",
            sevenz::zstd_header("a.md", d).build(),
            "compression non prise en charge : ZSTD",
        ),
        (
            "chain",
            sevenz::chained_compressors("a.md", d).build(),
            "compression non prise en charge : DEFLATE puis LZMA2",
        ),
        (
            "coders",
            sevenz::many_coders("a.md", d, 5).build(),
            "compression non prise en charge : 5 méthodes enchaînées",
        ),
        (
            "short",
            sevenz::short_properties("a.md", d, Method::Ppmd).build(),
            "compression non prise en charge : PPMD mal déclarée",
        ),
        (
            "dictionary",
            sevenz::declared_dictionary("a.md", d, sevenz::LZMA2_384_MIB).build(),
            MEMORY,
        ),
        (
            "sum",
            sevenz::dictionaries_over_the_sum("a.md").0.build(),
            MEMORY,
        ),
        (
            "entries",
            sevenz::many_entries(MAX_7Z_ENTRIES + 1, 20).build(),
            "archive illisible : trop d'entrées (4097)",
        ),
        (
            "header",
            greedy.build(),
            "archive trop grosse : sa liste de fichiers demande trop de mémoire",
        ),
        ("cut", good[..good.len() / 2].to_vec(), DAMAGED),
        ("garbage", b"7z not really".to_vec(), DAMAGED),
        ("nul", nul.build(), DAMAGED),
        ("crc", sevenz::wrong_crc("a.nes", nes).build(), DAMAGED),
        (
            "long",
            sevenz::lying_size("a.nes", nes, len + 1).build(),
            DAMAGED,
        ),
        (
            "less",
            sevenz::lying_size("a.nes", nes, len - 1).build(),
            DAMAGED,
        ),
        (
            "huge",
            sevenz::lying_size("a.bin", nes, MAX_SCAN_DECODE + 1).build(),
            TOO_BIG,
        ),
        (
            "link",
            sevenz::with_attributes("a.md", b"b.md", sevenz::ATTR_UNIX_SYMLINK).build(),
            "aucun jeu reconnu dans l'archive",
        ),
        (
            "reparse",
            sevenz::with_attributes("a.md", d, sevenz::ATTR_WINDOWS_REPARSE_POINT).build(),
            "aucun jeu reconnu dans l'archive",
        ),
    ];
    let mut fx = Fx::new();
    for (name, bytes, _) in &cases {
        fx.put(&format!("{name}.7z"), bytes);
    }
    let sparse = fx.put("sparse.7z", &good);
    let file = fs::OpenOptions::new().write(true).open(&sparse).unwrap();
    file.set_len(MAX_ARCHIVE_FILE_BYTES + 1).unwrap();
    fx.put("aa-good.7z", &good);
    fx.put("zz-good.7z", &good);
    fx.import("megadrive", "Known (World)", d);
    let report = fx.scan();
    for (name, _, message) in &cases {
        let name = format!("{name}.7z");
        assert_eq!(
            error_of(&report, &name).as_deref(),
            Some(*message),
            "{name}"
        );
        assert!(fx.find(&name).is_none(), "{name}");
    }
    assert_eq!(
        error_of(&report, "sparse.7z").as_deref(),
        Some("archive trop grosse")
    );
    assert_eq!(report.errors.len(), cases.len() + 1);
    let root = fx.roms.to_str().unwrap();
    assert!(report.errors.iter().all(|(_, m)| !m.contains(root)));
    for name in ["aa-good.7z", "zz-good.7z"] {
        assert_eq!(fx.game(name).title, "Known (World)");
    }
}

#[test]
fn accepted_oddities() {
    let rom = noise(3000, 1);
    let d = &rom[..];
    // A text file in an unknown method does not matter.
    let mut foreign = sevenz::zstd_method("readme.txt", b"hello");
    let game = RawArchive::stored(&[("a.md", d)]);
    foreign.folders.extend(game.folders);
    foreign.entries.extend(game.entries);
    let cases = [
        ("foreign", foreign, "a.md"),
        (
            "dictionary",
            sevenz::declared_dictionary("a.md", d, sevenz::LZMA2_256_MIB),
            "a.md",
        ),
        ("parent", RawArchive::stored(&[("../../a.md", d)]), "a.md"),
        ("drive", RawArchive::stored(&[("C:\\x\\a.md", d)]), "a.md"),
        ("anti", sevenz::anti_item("a.md", d, "b.md"), "a.md"),
        (
            "unnamed",
            RawArchive::stored(&[("", b"x"), ("a.md", d)]),
            "a.md",
        ),
    ];
    let mut fx = Fx::new();
    for (name, archive, _) in &cases {
        fx.put(&format!("{name}.7z"), &archive.build());
    }
    fx.import("megadrive", "Known (World)", d);
    let report = fx.scan();
    assert!(report.errors.is_empty(), "{report:?}");
    for (name, _, entry) in &cases {
        let game = fx.game(&format!("{name}.7z"));
        assert_eq!(game.title, "Known (World)", "{name}");
        assert_eq!(game.entry.as_deref(), Some(*entry), "{name}");
    }
    let outside = fx.dir.path().join("a.md");
    assert!(!outside.exists());
}

// ------------------------------------------------------------------------------------------- one decoding at a time

#[test]
fn only_decoding_waits_for_the_gate() {
    let gate = Arc::new(Mutex::new(()));
    let start = |entry: &'static str, bytes: Vec<u8>, cancel: Arc<AtomicBool>| {
        let gate = gate.clone();
        std::thread::spawn(move || {
            let mut fx = Fx::new();
            fx.put("a.7z", &Format::SevenZ.pack(&[(entry, &bytes)]));
            let options = ScanOptions {
                decode_gate: Some(gate),
                ..fx.options()
            };
            fx.lib.scan(&options, &cancel, &mut |_| {}).map(|r| r.added)
        })
    };
    let rom = ines(&noise(4096, 1));
    let held = gate.lock().unwrap();
    let never = || Arc::new(AtomicBool::new(false));
    // Listing alone does not wait.
    let listed = start("a.md", rom.clone(), never()).join().unwrap();
    assert_eq!(listed.unwrap(), 1);

    let cancel = never();
    let cancelled = start("a.nes", rom.clone(), cancel.clone());
    let waiting = start("a.nes", rom.clone(), never());
    std::thread::sleep(Duration::from_millis(500));
    assert!(!waiting.is_finished() && !cancelled.is_finished());
    cancel.store(true, Ordering::Relaxed);
    let result = cancelled.join().unwrap();
    assert!(matches!(result, Err(LibraryError::Cancelled)), "{result:?}");
    assert!(!waiting.is_finished());
    drop(held);
    assert_eq!(waiting.join().unwrap().unwrap(), 1);

    let poisoner = gate.clone();
    let poisoned = std::thread::spawn(move || {
        let _held = poisoner.lock().unwrap();
        std::panic::resume_unwind(Box::new(()));
    });
    assert!(poisoned.join().is_err() && gate.is_poisoned());
    assert_eq!(start("a.nes", rom, never()).join().unwrap().unwrap(), 1);
}

// -------------------------------------------------------------------------------------------------------------- tidy

/// The tidy reads the header only, so nothing it could not check is ticked by default.
#[test]
fn the_tidy_never_decodes_and_ticks_only_what_the_header_proves() {
    let fx = common::Fx::new();
    let rom = noise(4096, 1);
    let put = |name: &str, files: &[(&str, &[u8])]| {
        let mut bytes = Format::SevenZ.pack(files);
        damage_data(&mut bytes);
        write(&fx.roms.join(name), &bytes);
    };
    put("advance.7z", &[("a.gba", &rom)]);
    put("famicom.7z", &[("a.nes", &ines(&rom))]);
    put("binary.7z", &[("a.bin", &rom)]);
    put("known.7z", &[("b.bin", &noise(4096, 2))]);
    put("program.7z", &[("RUN.EXE", b"MZ")]);
    put("disc.7z", &[("a.cue", b"FILE"), ("a.bin", &rom)]);
    let secret = sevenz::encrypted_data("a.gba", &rom).build();
    write(&fx.roms.join("secret.7z"), &secret);
    write(&fx.roms.join("cut.7z"), &secret[..50]);

    let mut lib = Library::open_in_memory().unwrap();
    let h = hash_reader(&noise(4096, 2)[..], 4096, None, u64::MAX).unwrap();
    let dat = Dat {
        name: "test".into(),
        version: None,
        entries: vec![DatEntry {
            game: "Known (World)".into(),
            rom_name: "k.bin".into(),
            size: 4096,
            crc32: h.full.crc32,
            sha1: h.full.sha1,
            serial: None,
            region: None,
        }],
    };
    lib.import_dat("megadrive", &dat, None).unwrap();
    let plan = fx.plan(&lib);
    let status = |name: &str| {
        let is = |p: &Path| p.file_stem().is_some_and(|s| s == name);
        let unit = plan
            .units
            .iter()
            .find(|u| u.title == name || u.moves.iter().any(|m| is(&m.from)))
            .unwrap_or_else(|| panic!("no unit {name}: {:#?}", plan.units));
        (unit.status.clone(), unit.system.clone().unwrap_or_default())
    };
    let sure = |reason, system: &str| (TidyStatus::Sure(reason), system.to_owned());
    let suggested = |system: &str| {
        (
            TidyStatus::Suggested(TidyReason::ArchiveContent),
            system.to_owned(),
        )
    };
    assert_eq!(status("advance"), sure(TidyReason::ArchiveContent, "gba"));
    assert_eq!(status("famicom"), sure(TidyReason::ArchiveContent, "nes"));
    assert_eq!(status("known"), sure(TidyReason::DatHash, "megadrive"));
    assert_eq!(status("binary"), suggested("megadrive"));
    assert_eq!(status("program"), suggested("dos"));
    assert_eq!(
        status("disc").0,
        TidyStatus::Blocked(TidyBlock::DiscInArchive)
    );
    assert_eq!(status("secret").0, TidyStatus::Unknown);
    assert_eq!(status("cut").0, TidyStatus::Unknown);
}
