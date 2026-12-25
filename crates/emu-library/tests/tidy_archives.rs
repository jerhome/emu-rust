//! Archives in the tidy (ADR 0027 « Rangement », ADR 0023 §4.3): the same tests on `.zip` and `.7z`, through the plan,
//! the run and the undo. Archives are generated, never a ROM.

mod common;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;

use std::fs;
use std::path::PathBuf;

use common::*;
use emu_library::{
    CoverKind, CoverState, Dat, DatEntry, Library, TidyBlock, TidyPlan, TidyReason, TidyStatus,
    TidyUnit, last_tidy,
};
use sevenz::{Method, RawArchive};

type File<'a> = (&'a str, &'a [u8]);
type Files<'a> = &'a [File<'a>];
/// What it holds, and the systems offered.
type Doubt<'a> = (&'a str, Vec<File<'a>>, &'a [&'a str]);

const BOTH: [&str; 2] = ["zip", "7z"];
/// Official systems accepting a `.cue` or an `.iso`, in catalog order.
const DISC_SYSTEMS: [&str; 4] = ["megacd", "dos", "psx", "3do"];
/// And those a `.bin` alone may be of.
const LONE: [&str; 5] = ["megadrive", "megacd", "32x", "psx", "3do"];
const EUROPE: &str = "Foo - The Game (Europe)";

fn pack(format: &str, files: Files<'_>) -> Vec<u8> {
    if format == "zip" {
        zip_bytes(files)
    } else {
        sevenz::write(Method::Copy, true, files, &["folder"])
    }
}

/// The archive with the content of its files destroyed: only its header still tells what they were.
fn damaged(format: &str, files: Files<'_>) -> Vec<u8> {
    let mut bytes = pack(format, files);
    for (_, data) in files.iter().filter(|(_, d)| d.len() >= 32) {
        let at = bytes
            .windows(data.len())
            .position(|w| w == *data)
            .expect("stored as is");
        bytes[at..at + data.len()].fill(0xA5);
    }
    bytes
}

/// One DAT of `system`: `(game, tracks)`.
fn import(lib: &mut Library, system: &str, games: &[(&str, &[&[u8]])]) {
    let entries = games
        .iter()
        .flat_map(|(game, tracks)| {
            tracks.iter().enumerate().map(move |(i, data)| DatEntry {
                game: (*game).to_owned(),
                rom_name: if tracks.len() == 1 {
                    format!("{game}.bin")
                } else {
                    format!("{game} (Track {}).bin", i + 1)
                },
                size: data.len() as u64,
                crc32: crc32fast::hash(data),
                sha1: None,
                serial: None,
                region: None,
            })
        })
        .collect();
    let dat = Dat {
        name: "test".into(),
        version: None,
        entries,
    };
    let source = emu_library::system(system).unwrap().dats[0];
    lib.import_dat_source(system, source, &dat, None).unwrap();
}

struct Case {
    fx: Fx,
    lib: Library,
}

impl Case {
    fn new() -> Self {
        Case {
            fx: Fx::new(),
            lib: Library::open_in_memory().unwrap(),
        }
    }

    fn put(&self, name: &str, bytes: &[u8]) {
        write(&self.fx.roms.join(name), bytes);
    }

    fn plan(&self) -> TidyPlan {
        self.fx.plan(&self.lib)
    }

    /// The only unit of the plan.
    fn only(&self) -> TidyUnit {
        let plan = self.plan();
        assert_eq!(plan.units.len(), 1, "{:#?}", plan.units);
        plan.units[0].clone()
    }
}

/// Refused as the scan refuses it (design v8.1 §9.3.2): the archive stays where it is.
#[track_caller]
fn assert_refused(unit: &TidyUnit, what: &str) {
    assert_eq!(unit.status, TidyStatus::Unknown, "{what}: {unit:#?}");
    assert!(
        unit.candidates.is_empty() && unit.moves.is_empty(),
        "{what}"
    );
}

/// Status, system and title of `<name>.<format>` holding `files`, their content destroyed.
fn planned(case: &Case, format: &str, name: &str, files: Files<'_>) -> TidyUnit {
    let file = format!("{name}.{format}");
    case.put(&file, &damaged(format, files));
    let unit = case.only();
    fs::remove_file(case.fx.roms.join(file)).unwrap();
    unit
}

#[track_caller]
fn assert_sure(unit: &TidyUnit, system: &str, reason: TidyReason, title: &str, what: &str) {
    assert_eq!(unit.status, TidyStatus::Sure(reason), "{what}: {unit:#?}");
    assert_eq!(unit.system.as_deref(), Some(system), "{what}");
    assert_eq!(unit.title, title, "{what}");
    assert_eq!(unit.moves.len(), 1, "{what}");
    let from = &unit.moves[0].from;
    assert_eq!(unit.moves[0].to, PathBuf::from(system).join(from), "{what}");
}

#[track_caller]
fn assert_ambiguous(unit: &TidyUnit, candidates: &[&str], what: &str) {
    assert_eq!(unit.status, TidyStatus::Ambiguous, "{what}: {unit:#?}");
    assert_eq!(unit.candidates, candidates, "{what}");
    assert!(unit.system.is_none() && unit.moves.is_empty(), "{what}");
}

// ------------------------------------------------------------------------------------------------ CD in an archive

#[track_caller]
fn assert_suggested(unit: &TidyUnit, system: &str, title: &str, what: &str) {
    let suggested = TidyStatus::Suggested(TidyReason::DatName);
    assert_eq!(unit.status, suggested, "{what}: {unit:#?}");
    assert_eq!(unit.system.as_deref(), Some(system), "{what}");
    assert_eq!(unit.title, title, "{what}");
}

/// The DATs list the first track only: the others are unknown.
#[test]
fn a_cd_whose_first_track_is_of_one_dat_game_is_sure() {
    let (t1, t2, iso) = (noise(9000, 1), noise(5000, 2), noise(7000, 3));
    let sheet: File<'_> = ("d/a.cue", b"any text");
    for format in BOTH {
        for system in ["megacd", "psx", "3do"] {
            let mut case = Case::new();
            import(
                &mut case.lib,
                system,
                &[(EUROPE, &[&t1]), ("Image (USA)", &[&iso])],
            );
            let check = |files: Files<'_>, title: &str| {
                let unit = planned(&case, format, "whatever", files);
                let names: Vec<&str> = files.iter().map(|f| f.0).collect();
                let what = format!("{format} {system} {names:?}");
                assert_sure(&unit, system, TidyReason::DatHash, title, &what);
            };
            check(&[sheet, ("d/a.bin", &t1)], EUROPE);
            check(&[sheet, ("d/2.bin", &t2), ("d/1.BIN", &t1)], EUROPE);
            check(
                &[sheet, ("1.bin", &t1), ("2.wav", &t2), ("3.bin", b"")],
                EUROPE,
            );
            check(&[("a.iso", &iso), ("readme.txt", b"hello")], "Image (USA)");
            // Without its `.cue`: refused, not taken for a Mega Drive cartridge.
            for files in [
                &[("a (Track 1).bin", &t1[..]), ("a (Track 2).bin", &t2)][..],
                &[("a.bin", &t1)],
            ] {
                let unit = planned(&case, format, "whatever", files);
                assert_refused(&unit, &format!("{format} {system}"));
            }
        }
    }
}

/// A complete Redump DAT, imported by hand, lists every track.
#[test]
fn only_the_first_track_of_a_complete_dat_makes_a_cd_sure() {
    let (t1, t2, patched) = (noise(9000, 1), noise(5000, 2), noise(9000, 3));
    let silence = vec![0; 4704];
    let (other, another) = (noise(9000, 4), noise(5000, 5));
    let sheet: File<'_> = ("a.cue", b"x");
    let original: File<'_> = ("a (Track 1).bin", &t1);
    let translated: File<'_> = ("a (Track 1).bin", &patched);
    let second: File<'_> = ("a (Track 2).bin", &t2);
    let silent: File<'_> = ("a (Track 3).bin", &silence);
    let foreign: File<'_> = ("a (Track 2).bin", &another);
    let twice: File<'_> = ("a (Track 4).bin", &silence);
    for format in BOTH {
        let mut case = Case::new();
        import(
            &mut case.lib,
            "psx",
            &[
                (EUROPE, &[&t1, &t2, &silence, &silence]),
                ("Bar (USA)", &[&other, &another, &silence]),
            ],
        );
        let elsewhere = noise(7000, 6);
        import(
            &mut case.lib,
            "megacd",
            &[("Baz (Japan)", &[&elsewhere, &silence])],
        );
        for files in [
            &[sheet, original, second, silent, twice][..],
            // Silence is of this game too: it takes nothing away.
            &[sheet, original, silent],
            &[sheet, original],
            &[sheet, original, ("a (Track 2).bin", &patched)],
        ] {
            let unit = planned(&case, format, "x", files);
            assert_sure(&unit, "psx", TidyReason::DatHash, EUROPE, format);
        }
        for (files, choices) in [
            (&[sheet, translated, second][..], &DISC_SYSTEMS[..]),
            (&[sheet, translated, second, silent], &DISC_SYSTEMS),
            (&[sheet, second], &DISC_SYSTEMS),
            (&[sheet, original, foreign], &DISC_SYSTEMS),
        ] {
            let unit = planned(&case, format, "Foo (T-Fr)", files);
            assert_ambiguous(&unit, choices, format);
        }
        // Without a `.cue`, one listed track is enough to refuse.
        for files in [
            &[original, second, silent][..],
            &[translated, second],
            &[second],
        ] {
            let unit = planned(&case, format, "Foo (T-Fr)", files);
            assert_refused(&unit, format);
        }
        // The exact name with any track of that game.
        let unit = planned(&case, format, EUROPE, &[sheet, translated, second]);
        assert_sure(&unit, "psx", TidyReason::DatName, EUROPE, format);
    }
}

#[test]
fn any_doubt_about_a_cd_leaves_the_choice_to_the_user() {
    let (t1, other) = (noise(9000, 1), noise(8000, 3));
    let (rom, foreign) = (noise(4096, 4), noise(6000, 5));
    let sheet: File<'_> = ("a.cue", b"x");
    let second: File<'_> = ("b.cue", b"x");
    let one: File<'_> = ("1.bin", &t1);
    let with_md = ["megadrive", "megacd", "dos", "psx", "3do"];
    let cases: Vec<Doubt<'_>> = vec![
        ("no track", vec![sheet], &DISC_SYSTEMS),
        ("unknown", vec![sheet, ("a.bin", &rom)], &DISC_SYSTEMS),
        (
            "another image",
            vec![sheet, one, ("b.iso", &rom)],
            &DISC_SYSTEMS,
        ),
        (
            "two systems",
            vec![sheet, one, ("2.bin", &foreign)],
            &DISC_SYSTEMS,
        ),
        ("chd", vec![("a.chd", &t1)], &DISC_SYSTEMS),
        ("cartridge", vec![sheet, one, ("rom.md", &rom)], &with_md),
        ("nested", vec![sheet, one, ("in.zip", &rom)], &DISC_SYSTEMS),
        ("image", vec![sheet, one, ("b.img", &rom)], &DISC_SYSTEMS),
        // One system takes a `.pbp`: its extension is no proof.
        ("pbp", vec![("a.pbp", &t1)], &["psx"]),
    ];
    for format in BOTH {
        let mut case = Case::new();
        import(
            &mut case.lib,
            "psx",
            &[(EUROPE, &[&t1]), ("Bar (USA)", &[&other])],
        );
        import(&mut case.lib, "3do", &[("Baz (USA)", &[&foreign])]);
        for (what, files, candidates) in &cases {
            let unit = planned(&case, format, "x", files);
            assert_ambiguous(&unit, candidates, &format!("{format}: {what}"));
        }
        // Several CDs, or listed tracks without their `.cue`: nothing to choose.
        for (what, files) in [
            ("two discs", &[sheet, one, second, ("b.bin", &other)][..]),
            ("one disc of two", &[sheet, one, second, ("b.bin", &rom)]),
            ("chd beside", &[sheet, one, ("b.chd", &rom)]),
            (
                "no sheet",
                &[("a (Disc 1).bin", &t1), ("a (Disc 2).bin", &rom)],
            ),
        ] {
            let unit = planned(&case, format, "x", files);
            assert_refused(&unit, &format!("{format}: {what}"));
        }
        // The user's choice then moves it like any other file.
        let name = format!("Choice.{format}");
        case.put(&name, &pack(format, &[sheet]));
        let mut plan = case.plan();
        plan.choose_system(plan.units[0].id, "megacd").unwrap();
        assert_eq!(
            plan.units[0].moves[0].to,
            PathBuf::from("megacd").join(&name)
        );
        assert!(plan.choose_system(plan.units[0].id, "snes").is_err());
    }
}

/// Only a `.7z` can lack a CRC32. Nothing is decoded to make up for it.
#[test]
fn a_track_without_crc_is_an_unknown_track() {
    let track = noise(9000, 1);
    let mut case = Case::new();
    import(&mut case.lib, "psx", &[(EUROPE, &[&track])]);
    let mut archive = RawArchive::stored(&[("a.cue", b"x"), ("a.bin", &track)]);
    archive.entries[1].crc = None;
    case.put("x.7z", &archive.build());
    assert_ambiguous(&case.only(), &DISC_SYSTEMS, "no crc");
    let named = case.fx.roms.join(format!("{EUROPE}.7z"));
    fs::rename(case.fx.roms.join("x.7z"), named).unwrap();
    assert_suggested(&case.only(), "psx", EUROPE, "by name");
}

/// Two editions often have the same first track: the name tells them apart.
#[test]
fn the_exact_name_is_sure_when_a_track_is_of_that_game() {
    let (t1, rom) = (noise(9000, 1), noise(4096, 3));
    let (eu, us) = ("Foo (Europe)", "Foo (USA)");
    let sheet: File<'_> = ("a.cue", b"x");
    for format in BOTH {
        let mut case = Case::new();
        import(&mut case.lib, "psx", &[(eu, &[&t1]), (us, &[&t1])]);
        // The same name in another DAT: the track decides.
        import(&mut case.lib, "megacd", &[(us, &[&noise(10, 9)])]);
        let files: Files<'_> = &[sheet, ("1.bin", &t1), ("2.bin", &rom)];
        for name in [eu, us] {
            let unit = planned(&case, format, name, files);
            assert_sure(&unit, "psx", TidyReason::DatName, name, format);
        }
        // Another disc beside, or no `.cue`: refused whatever the name.
        for refused in [
            &[sheet, ("1.bin", &t1[..]), ("b.chd", &rom)][..],
            &[sheet, ("1.bin", &t1), ("b.cue", b"y"), ("b.bin", &rom)],
            &[("1.bin", &t1)],
        ] {
            let unit = planned(&case, format, eu, refused);
            assert_refused(&unit, format);
        }
        for name in ["Foo", "foo (usa)", "Foo (Japan)"] {
            let unit = planned(&case, format, name, files);
            assert_ambiguous(&unit, &DISC_SYSTEMS, &format!("{format}: {name}"));
        }
    }
}

#[test]
fn the_exact_name_alone_is_only_suggested() {
    let (t1, foreign, rom) = (noise(9000, 1), noise(8000, 2), noise(4096, 3));
    let sheet: File<'_> = ("a.cue", b"x");
    for format in BOTH {
        let mut case = Case::new();
        import(
            &mut case.lib,
            "psx",
            &[
                (EUROPE, &[&t1]),
                ("Twice (USA)", &[&noise(10, 9)]),
                ("Doom (USA)", &[&noise(13, 9)]),
            ],
        );
        import(
            &mut case.lib,
            "3do",
            &[
                ("Bar (USA)", &[&foreign]),
                ("Twice (USA)", &[&noise(11, 9)]),
            ],
        );
        import(&mut case.lib, "dos", &[("Port (1994)", &[&noise(12, 9)])]);
        for files in [
            &[sheet, ("a.bin", &rom[..])][..],
            &[("a.chd", &rom)],
            &[("a.iso", &rom)],
        ] {
            let unit = planned(&case, format, EUROPE, files);
            assert_suggested(&unit, "psx", EUROPE, format);
        }
        let unknown = [sheet, ("a.bin", &rom[..])];
        for name in [
            "Foo - The Game",
            "Foo The Game (Europe)",
            "foo - the game (europe)",
            "Foo - The Game (Europe) [b]",
            "Twice (USA)",
            // The DOS DAT is not one of discs.
            "Port (1994)",
        ] {
            let unit = planned(&case, format, name, &unknown);
            assert_ambiguous(&unit, &DISC_SYSTEMS, &format!("{format}: {name}"));
        }
        // The name says PlayStation, a track 3DO.
        let track: File<'_> = ("a.bin", &foreign);
        for files in [&[sheet, track][..], &[sheet, track, ("b.bin", &rom)]] {
            let unit = planned(&case, format, EUROPE, files);
            assert_ambiguous(&unit, &DISC_SYSTEMS, format);
        }
        let unit = planned(&case, format, EUROPE, &[sheet, ("a.md", &rom)]);
        let with_md = ["megadrive", "megacd", "dos", "psx", "3do"];
        assert_ambiguous(&unit, &with_md, format);

        // The game of another console, named like the PlayStation one.
        let doom = "Doom (USA)";
        case.put(
            &format!("{doom}.{format}"),
            &pack(format, &[("doom.bin", &rom)]),
        );
        assert_suggested(&case.only(), "psx", doom, format);
        import(&mut case.lib, "32x", &[(doom, &[&noise(14, 9)])]);
        assert_ambiguous(&case.only(), &LONE, format);
        case.put(
            &format!("{doom}.{format}"),
            &pack(format, &[("doom.sfc", &rom)]),
        );
        let unit = case.only();
        assert_sure(&unit, "snes", TidyReason::ArchiveContent, doom, format);
    }
}

/// A program makes it a DOS game, as before; a `.bin` no Redump DAT knows stays a cartridge.
#[test]
fn what_is_not_a_cd_keeps_its_rule() {
    let (track, rom) = (noise(9000, 1), noise(4096, 2));
    for format in BOTH {
        let mut case = Case::new();
        import(&mut case.lib, "psx", &[(EUROPE, &[&track])]);
        let files: Files<'_> = &[("a.cue", b"x"), ("a.bin", &track), ("SETUP.EXE", b"MZ")];
        case.put(&format!("x.{format}"), &pack(format, files));
        let unit = case.only();
        let suggested = TidyStatus::Suggested(TidyReason::ArchiveContent);
        assert_eq!(unit.status, suggested, "{format}");
        assert_eq!(unit.system.as_deref(), Some("dos"), "{format}");

        import(&mut case.lib, "megadrive", &[("Cart (USA)", &[&rom])]);
        case.put(&format!("x.{format}"), &pack(format, &[("a.bin", &rom)]));
        let unit = case.only();
        assert_sure(
            &unit,
            "megadrive",
            TidyReason::DatHash,
            "Cart (USA)",
            format,
        );
    }
}

/// `len` bytes that no DAT knows, with `magic` at `at`.
fn image(len: usize, at: usize, magic: &[u8]) -> Vec<u8> {
    let mut data = vec![7; len];
    data[at..at + magic.len()].copy_from_slice(magic);
    data
}

/// Without a `.cue`, a `.bin` is a cartridge or a track: only a DAT or a cartridge header tells which.
#[test]
fn a_bin_that_nothing_identifies_is_never_sure() {
    let (rom, other) = (noise(4096, 1), noise(9000, 2));
    let big = image(9 << 20, 0, b"");
    let sega_track = image(4096, 0, b"SEGADISCSYSTEM");
    let cartridge = image(4096, 0x100, b"SEGA MEGA DRIVE ");
    let cases: Vec<(&str, Vec<File<'_>>)> = vec![
        ("unknown", vec![("a.bin", &rom)]),
        (
            "audio track first",
            vec![("a (Track 2).bin", &rom), ("a (Track 1).bin", &other)],
        ),
        ("audio track alone", vec![("a (Track 2).bin", &rom)]),
        ("big", vec![("a.bin", &big)]),
        (
            "cartridge and another",
            vec![("a.bin", &cartridge), ("b.bin", &other)],
        ),
        (
            "listed cartridge and another",
            vec![("a.bin", b"listed cartridge"), ("b.bin", &other)],
        ),
    ];
    for format in BOTH {
        let mut case = Case::new();
        let games: &[(&str, &[&[u8]])] = &[
            ("Listed (USA)", &[b"listed cartridge"]),
            ("Two (USA)", &[b"in two DATs"]),
            ("Both (USA)", &[b"1"]),
            ("Cart only (USA)", &[b"2"]),
        ];
        import(&mut case.lib, "megadrive", games);
        let games: &[(&str, &[&[u8]])] = &[
            (EUROPE, &[b"3"]),
            ("Two (Japan)", &[b"in two DATs"]),
            ("Both (USA)", &[b"4"]),
        ];
        import(&mut case.lib, "megacd", games);
        // A Sega CD header (seen in a `.zip` only) or a line in the DAT of a disc: a track without its `.cue`.
        for (name, data) in [
            ("x.zip", &sega_track[..]),
            (&format!("x.{format}"), b"in two DATs"),
        ] {
            let files: Files<'_> = &[("a.bin", data)];
            let pack_as = if name.ends_with("zip") { "zip" } else { format };
            case.put(name, &pack(pack_as, files));
            assert_refused(&case.only(), &format!("{format}: {name}"));
            fs::remove_file(case.fx.roms.join(name)).unwrap();
        }
        for (what, files) in &cases {
            let planned = |name: &str| {
                let file = format!("{name}.{format}");
                case.put(&file, &pack(format, files));
                let unit = case.only();
                fs::remove_file(case.fx.roms.join(file)).unwrap();
                unit
            };
            let what = format!("{format}: {what}");
            for name in ["x", "Both (USA)", "Cart only (USA)"] {
                assert_ambiguous(&planned(name), &LONE, &what);
            }
            // A track found in a DAT contradicts the name.
            if !what.contains("listed") && !what.ends_with("and disc") {
                assert_suggested(&planned(EUROPE), "megacd", EUROPE, &what);
            }
        }
    }
}

#[test]
fn a_cartridge_in_bin_stays_sure_by_its_header_or_its_dat() {
    let megadrive = b"SEGA MEGA DRIVE ";
    let small = image(4096, 0x100, megadrive);
    let big = image(9 << 20, 0x100, megadrive);
    let named_like_a_track: File<'_> = ("a (Track 2).bin", &small);
    for files in [
        &[("a.bin", &small[..])][..],
        &[("a.bin", &big)],
        &[named_like_a_track],
    ] {
        let case = Case::new();
        case.put("x.zip", &pack("zip", files));
        let unit = case.only();
        assert_sure(
            &unit,
            "megadrive",
            TidyReason::ArchiveContent,
            "x",
            files[0].0,
        );
        fs::remove_file(case.fx.roms.join("x.zip")).unwrap();
        // The content of a `.7z` is never looked at.
        case.put("x.7z", &pack("7z", files));
        assert_eq!(case.only().status, TidyStatus::Ambiguous);
    }
    let (a, b) = (noise(4096, 1), noise(5000, 2));
    for format in BOTH {
        let mut case = Case::new();
        import(
            &mut case.lib,
            "megadrive",
            &[("A (USA)", &[&a]), ("B (USA)", &[&b])],
        );
        let both: Files<'_> = &[("a.bin", &a), ("b.bin", &b)];
        case.put(&format!("x.{format}"), &pack(format, both));
        let unit = case.only();
        assert_sure(&unit, "megadrive", TidyReason::DatHash, "A (USA)", format);
    }
}

// ------------------------------------------------------------------------------------------------ run and undo

fn assert_clean(report: &emu_library::TidyReport) {
    assert!(
        report.left.is_empty() && report.errors.is_empty(),
        "{report:?}"
    );
}

#[test]
fn archives_are_moved_whole_and_the_undo_brings_everything_back() {
    let (t1, rom) = (noise(9000, 1), noise(40 * 1024, 2));
    for format in BOTH {
        let mut case = Case::new();
        import(&mut case.lib, "psx", &[(EUROPE, &[&t1])]);
        let cart = format!("Alpha.{format}");
        let disks = format!("Disks.{format}");
        let disc = format!("My disc.{format}");
        case.put(&cart, &pack(format, &[("Alpha.sfc", &rom)]));
        let two: Files<'_> = &[
            ("D (Disk 1).adf", &noise(3000, 3)),
            ("D (Disk 2).adf", &noise(3000, 4)),
        ];
        case.put(&disks, &pack(format, two));
        // Its content is destroyed: it could not have been moved by way of a decompression.
        let bytes = damaged(format, &[("a.cue", b"x"), ("a.bin", &t1)]);
        case.put(&disc, &bytes);
        let Case { fx, lib } = &mut case;
        fx.scan(lib);
        let root = fx.roms.canonicalize().unwrap();
        let games = lib.games().unwrap();
        assert_eq!(games.len(), 3, "{format}: the CD is listed from its header");
        let alpha = games.iter().find(|g| g.system == "snes").unwrap().id;
        lib.set_favorite(alpha, true).unwrap();
        lib.record_played(alpha, 1_700_000_000).unwrap();
        let cover = CoverState::Cached {
            path: PathBuf::from("snes").join("alpha.png"),
            source: "libretro".to_owned(),
        };
        lib.set_cover(alpha, CoverKind::Boxart, &cover).unwrap();
        let cover_of = |lib: &Library| {
            let record = lib.cover(alpha, CoverKind::Boxart).unwrap();
            record.map(|c| c.state)
        };
        let (tree_before, rows_before) = (tree(&fx.roms), rows(lib, &root));

        let plan = fx.plan(lib);
        let ids = sure_ids(&plan);
        assert_eq!(ids.len(), 3, "{:#?}", plan.units);
        let report = apply(lib, fx, &plan, &ids);
        assert_clean(&report);
        for (system, name) in [("snes", &cart), ("amiga", &disks), ("psx", &disc)] {
            let to = root.join(system).join(name);
            assert_eq!(fs::read(&to).unwrap(), tree_before[name], "{to:?}");
            assert!(!root.join(name).exists());
            assert!(report.moved.contains(&(root.join(name), to)));
        }
        let journal = report.journal.unwrap();
        let text = fs::read_to_string(&journal).unwrap();
        assert!(text.starts_with("emu-rust tidy 1\n"), "{text}");
        let after = rows(lib, &root);
        let ids = |rows: &[Row]| rows.iter().map(|r| (r.0, r.2, r.3)).collect::<Vec<_>>();
        assert_eq!(ids(&after), ids(&rows_before), "{format}");
        assert_eq!(cover_of(lib), Some(cover.clone()));
        assert_rows_exist(lib);

        // The tidied CD is the same game for the scan.
        let scanned = scan(lib, &fx.roms);
        assert!(scanned.errors.is_empty(), "{:?}", scanned.errors);
        assert_eq!(rows(lib, &root), after);

        assert_clean(&undo(lib, fx, &journal));
        assert_eq!(tree(&fx.roms), tree_before, "{format}");
        assert_eq!(rows(lib, &root), rows_before, "{format}");
        assert_eq!(cover_of(lib), Some(cover));
        assert!(last_tidy(&fx.options()).unwrap().unwrap().undone);
        fx.scan(lib);
        assert_eq!(rows(lib, &root), rows_before);
    }
}

#[test]
fn an_archive_already_there_is_compared_as_a_whole_file() {
    let rom = noise(4096, 1);
    let files: Files<'_> = &[("a.gba", &rom)];
    for format in BOTH {
        let mut case = Case::new();
        let bytes = pack(format, files);
        let there = PathBuf::from("gba").join(format!("GAME.{format}"));
        // The same game once damaged: same size, other bytes.
        for (existing, same) in [(bytes.clone(), true), (damaged(format, files), false)] {
            case.put(&format!("Game.{format}"), &bytes);
            write(&case.fx.roms.join(&there), &existing);
            let plan = case.plan();
            let existing = there.clone();
            let block = if same {
                TidyBlock::Duplicate { existing }
            } else {
                TidyBlock::Conflict { existing }
            };
            assert_eq!(plan.units[0].status, TidyStatus::Blocked(block), "{format}");
            let before = tree(&case.fx.roms);
            let report = apply(&mut case.lib, &case.fx, &plan, &[plan.units[0].id]);
            assert!(report.moved.is_empty(), "{report:?}");
            assert_eq!(tree(&case.fx.roms), before);
        }
    }
}

#[test]
fn an_archive_that_cannot_be_read_stays_where_it_is() {
    let (rom, track) = (noise(4096, 1), noise(9000, 2));
    let sheet: File<'_> = ("a.cue", b"x");
    let mut case = Case::new();
    import(&mut case.lib, "psx", &[(EUROPE, &[&track])]);
    // A CD whose track is behind `folder`, its `.cue` readable.
    let disc = |track: RawArchive| {
        let mut archive = RawArchive::stored(&[sheet]);
        archive.folders.extend(track.folders);
        archive.entries.extend(track.entries);
        archive.build()
    };
    let mut locked_zip = zip_bytes(&[sheet, ("a.bin", &track)]);
    // The encryption flag, in the local headers and in the central directory.
    for (signature, flags) in [(b"PK\x03\x04", 6), (b"PK\x01\x02", 8)] {
        let found: Vec<usize> = (0..locked_zip.len() - 4)
            .filter(|&i| &locked_zip[i..i + 4] == signature)
            .collect();
        assert_eq!(found.len(), 2);
        for at in found {
            locked_zip[at + flags] |= 1;
        }
    }
    let good = pack("7z", &[("a.gba", &rom)]);
    let archives = [
        ("header.7z", sevenz::encrypted_header("a.gba", &rom).build()),
        ("data.7z", sevenz::encrypted_data("a.gba", &rom).build()),
        ("method.7z", sevenz::zstd_method("a.gba", &rom).build()),
        (
            "memory.7z",
            sevenz::declared_dictionary("a.gba", &rom, sevenz::LZMA2_384_MIB).build(),
        ),
        ("cut.7z", good[..good.len() / 2].to_vec()),
        ("text.7z", b"not an archive".to_vec()),
        ("text.zip", b"not an archive".to_vec()),
        ("cd-data.7z", disc(sevenz::encrypted_data("a.bin", &track))),
        ("cd-method.7z", disc(sevenz::zstd_method("a.bin", &track))),
        (
            "track-data.7z",
            sevenz::encrypted_data("a.bin", &track).build(),
        ),
        ("cd-data.zip", locked_zip),
    ];
    for (name, bytes) in &archives {
        case.put(name, bytes);
    }
    // Not even its name makes a locked CD sure.
    let named = format!("{EUROPE}.7z");
    case.put(&named, &disc(sevenz::encrypted_data("a.bin", &track)));
    let plan = case.plan();
    assert_eq!(plan.units.len(), archives.len() + 1);
    for u in &plan.units {
        assert_eq!(u.status, TidyStatus::Unknown, "{}", u.title);
        assert!(u.moves.is_empty() && u.candidates.is_empty(), "{u:?}");
    }
    let before = tree(&case.fx.roms);
    let all: Vec<u32> = plan.units.iter().map(|u| u.id).collect();
    let report = apply(&mut case.lib, &case.fx, &plan, &all);
    assert!(report.moved.is_empty(), "{report:?}");
    assert_eq!(tree(&case.fx.roms), before);
}
