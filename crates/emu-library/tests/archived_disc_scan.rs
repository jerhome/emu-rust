//! CDs of consoles in a `.zip` or `.7z` (8.1.1, design v8.1 §9.3.2): which files make the CD, the rewritten `.cue`,
//! the Mega CD row of the scan and the 32X mark. Every case is played in both formats; archives are generated, never a
//! real game.

mod common;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use common::{Base, noise, set_mtime, write, zip_bytes};
use emu_library::archive::{ArchiveEntryInfo, EntryAccess, MAX_ARCHIVE_FILE_BYTES};
use emu_library::{
    ArchivedDisc, ArchivedDiscRefusal, Dat, DatEntry, DiscRegion, GameId, Identification,
    LibraryError, MAX_DISC_ARCHIVE_BYTES, MAX_DISC_BYTES, TidyOptions, TidyPlan, TidyStatus,
    archived_disc, read_archived_disc, rewrite_cue,
};
use sevenz::Method;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Zip,
    SevenZ,
}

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
            Format::SevenZ => sevenz::write(Method::Lzma2, true, files, &[]),
            Format::Zip => zip_bytes(files),
        }
    }
}

const CUE: &[u8] = b"FILE \"Game (Track 1).bin\" BINARY\r\n  TRACK 01 MODE1/2352\r\n\
FILE \"Game (Track 2).bin\" BINARY\r\n  TRACK 02 AUDIO\r\n";

fn disc_files<'a>(data: &'a [u8], audio: &'a [u8]) -> [(&'a str, &'a [u8]); 3] {
    [
        ("Game/Game (Track 2).bin", audio),
        ("Game/Game.cue", CUE),
        ("Game/Game (Track 1).bin", data),
    ]
}

fn megacd(fx: &Base, format: Format, stem: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let path = fx
        .roms
        .join("megacd")
        .join(format!("{stem}.{}", format.ext()));
    write(&path, &format.pack(files));
    path
}

fn redump(game: &str, data: &[u8]) -> Dat {
    Dat {
        name: "test".into(),
        version: None,
        entries: vec![DatEntry {
            game: game.into(),
            rom_name: format!("{game} (Track 1).bin"),
            size: data.len() as u64,
            crc32: crc32fast::hash(data),
            sha1: None,
            serial: None,
            region: Some("Europe".into()),
        }],
    }
}

// ---- which files make the CD ----

fn info(name: &str, size: u64) -> ArchiveEntryInfo {
    ArchiveEntryInfo {
        name: name.into(),
        size,
        crc32: Some(7),
        is_file: true,
        access: EntryAccess::Readable,
    }
}

fn disc_of(names: &[&str]) -> Option<Result<ArchivedDisc, ArchivedDiscRefusal>> {
    let entries: Vec<_> = names.iter().map(|n| info(n, 10)).collect();
    archived_disc(&entries)
}

fn names_of(disc: &ArchivedDisc) -> (&str, Vec<&str>) {
    (
        &disc.main.entry,
        disc.tracks.iter().map(|t| t.entry.as_str()).collect(),
    )
}

#[test]
fn a_cue_and_its_tracks_are_one_cd() {
    let disc = disc_of(&[
        "d/b (Track 2).WAV",
        "d/game.CUE",
        "d/a.bin",
        "d/c.iso",
        "d/e.ogg",
        "readme.txt",
        "cover.png",
        "list.m3u",
    ])
    .unwrap()
    .unwrap();
    assert_eq!(
        names_of(&disc),
        (
            "d/game.CUE",
            vec!["d/b (Track 2).WAV", "d/a.bin", "d/c.iso", "d/e.ogg"]
        )
    );
    assert_eq!((disc.main.size, disc.main.crc32), (10, Some(7)));
}

#[test]
fn a_single_image_is_a_cd_of_its_own() {
    for name in ["x.iso", "x.chd", "x.PBP"] {
        let disc = disc_of(&[name, "readme.txt"]).unwrap().unwrap();
        assert_eq!(names_of(&disc), (name, vec![]), "{name}");
    }
}

#[test]
fn cartridges_floppies_dos_games_and_bare_tracks_are_no_cd() {
    for names in [
        &["game.md"][..],
        &["a.adf", "b.adf"],
        &["game.bin"],
        &["t (Track 1).bin", "t (Track 2).bin"],
        &["GAME.EXE", "GAME.cue", "GAME.iso"],
        &["readme.txt"],
        &[],
    ] {
        assert_eq!(disc_of(names), None, "{names:?}");
    }
}

#[test]
fn empty_entries_folders_and_unusable_names_are_ignored() {
    let mut folder = info("other.cue", 10);
    folder.is_file = false;
    let entries = [
        folder,
        info("empty.cue", 0),
        info("x/..", 10),
        info("disc.chd", 10),
    ];
    let disc = archived_disc(&entries).unwrap().unwrap();
    assert_eq!(names_of(&disc), ("disc.chd", vec![]));
}

#[test]
fn several_cds_in_one_archive_are_refused() {
    for names in [
        &["a.cue", "a.bin", "b.cue", "b.bin"][..],
        &["a.iso", "b.iso"],
        &["a.chd", "b.pbp"],
        &["a.cue", "a.bin", "b.chd"],
        &["a.cue", "a.bin", "b.pbp"],
    ] {
        assert_eq!(
            disc_of(names),
            Some(Err(ArchivedDiscRefusal::SeveralDiscs)),
            "{names:?}"
        );
    }
}

#[test]
fn two_files_of_the_same_name_once_extracted_are_refused() {
    for names in [
        &["x.cue", "a/t.bin", "b\\T.BIN"][..],
        &["game.cue", "a/x.bin", "b/x.bin"],
    ] {
        assert_eq!(
            disc_of(names),
            Some(Err(ArchivedDiscRefusal::SameName)),
            "{names:?}"
        );
    }
}

#[test]
fn a_cd_over_the_size_limit_once_extracted_is_refused() {
    let fits = [info("x.cue", 1), info("t.bin", MAX_DISC_BYTES - 1)];
    assert!(archived_disc(&fits).unwrap().is_ok());
    let over = [info("x.cue", 2), info("t.bin", MAX_DISC_BYTES - 1)];
    assert_eq!(
        archived_disc(&over),
        Some(Err(ArchivedDiscRefusal::TooLarge))
    );
    let huge = [info("x.cue", u64::MAX), info("t.bin", u64::MAX)];
    assert_eq!(
        archived_disc(&huge),
        Some(Err(ArchivedDiscRefusal::TooLarge))
    );
    assert_eq!((MAX_DISC_ARCHIVE_BYTES, MAX_DISC_BYTES), (2 << 30, 2 << 30));
}

#[test]
fn refusals_are_french_sentences_without_path() {
    use ArchivedDiscRefusal::*;
    for r in [SeveralDiscs, TrackWithoutCue, SameName, TooLarge] {
        let message = r.message();
        assert!(
            !message.is_empty() && !message.contains(['/', '\\']),
            "{message}"
        );
    }
    assert_eq!(
        SeveralDiscs.message(),
        "Plusieurs CD dans l'archive : décompressez-la, ou convertissez chaque CD en CHD."
    );
    assert_eq!(
        TooLarge.message(),
        "CD trop gros : 2 Gio au plus une fois extrait."
    );
}

#[test]
fn the_cd_is_read_from_the_file() {
    for format in BOTH {
        let fx = Base::in_memory();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        let path = megacd(&fx, format, "Game", &disc_files(&data, &audio));
        let never = AtomicBool::new(false);
        let disc = read_archived_disc(&path, &never).unwrap().unwrap().unwrap();
        assert_eq!(disc.main.entry, "Game/Game.cue", "{format:?}");
        assert_eq!(disc.tracks.len(), 2);
        assert_eq!(disc.tracks[1].size, 4704);
        assert_eq!(disc.tracks[1].crc32, Some(crc32fast::hash(&data)));

        let cart = megacd(&fx, format, "Cart", &[("a.md", &data)]);
        assert_eq!(read_archived_disc(&cart, &never).unwrap(), None);

        let cancelled = AtomicBool::new(true);
        let stopped = read_archived_disc(&path, &cancelled);
        assert!(
            matches!(stopped, Err(LibraryError::Cancelled)),
            "{stopped:?}"
        );

        let broken = fx.roms.join(format!("broken.{}", format.ext()));
        write(&broken, b"not an archive");
        let error = read_archived_disc(&broken, &never);
        assert!(
            matches!(error, Err(LibraryError::Archive { .. })),
            "{error:?}"
        );
        let absent = fx.roms.join(format!("absent.{}", format.ext()));
        let error = read_archived_disc(&absent, &never);
        assert!(matches!(error, Err(LibraryError::Io { .. })), "{error:?}");
    }
}

// ---- the .cue ----

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[test]
fn only_the_names_of_the_file_lines_change() {
    let cue =
        b"\xEF\xBB\xBFREM FILE \"kept\"\r\n  file \"sub\\A.bin\"   BINARY\r\nFILE b.BIN BINARY\n\
FILE same.bin BINARY\r\n    INDEX 01 00:00:00\r\nFILE \"sub/A.bin\" BINARY";
    let files = pairs(&[
        ("d/same.bin", "same.bin"),
        ("d/B.bin", "B_2.bin"),
        ("d/a.bin", "a.bin"),
        ("d/unused.bin", "unused.bin"),
    ]);
    let out = rewrite_cue(cue, &files).unwrap();
    let expected: &[u8] =
        b"\xEF\xBB\xBFREM FILE \"kept\"\r\n  file \"a.bin\"   BINARY\r\nFILE \"B_2.bin\" BINARY\n\
FILE same.bin BINARY\r\n    INDEX 01 00:00:00\r\nFILE \"a.bin\" BINARY";
    assert_eq!(
        String::from_utf8_lossy(&out.text),
        String::from_utf8_lossy(expected)
    );
    assert_eq!(out.text, expected);
    assert_eq!(out.cited, [2, 1, 0]);
}

#[test]
fn the_exact_name_wins_over_another_case() {
    let files = pairs(&[("T.BIN", "upper"), ("t.bin", "lower")]);
    let out = rewrite_cue(b"FILE \"t.bin\" BINARY\n", &files).unwrap();
    assert_eq!(out.cited, [1]);
    assert_eq!(out.text, b"FILE \"lower\" BINARY\n");
}

#[test]
fn a_latin_1_cue_stays_latin_1_unless_a_name_does_not_fit() {
    let cue = b"REM \xE9t\xE9\rFILE \"x/\xE9.bin\" BINARY\r";
    let out = rewrite_cue(cue, &pairs(&[("é.bin", "è.bin")])).unwrap();
    assert_eq!(out.text, b"REM \xE9t\xE9\rFILE \"\xE8.bin\" BINARY\r");
    let out = rewrite_cue(cue, &pairs(&[("é.bin", "œ.bin")])).unwrap();
    assert_eq!(out.text, "REM été\rFILE \"œ.bin\" BINARY\r".as_bytes());
}

#[test]
fn an_unusable_cue_is_refused_without_any_path() {
    let files = pairs(&[("t.bin", "t.bin")]);
    let absent = rewrite_cue(b"FILE \"C:\\games\\gone.bin\" BINARY\n", &files).unwrap_err();
    assert_eq!(
        absent,
        "le fichier .cue cite « gone.bin », absent de l'archive"
    );
    assert!(rewrite_cue(b"FILE \"../..\" BINARY\n", &files).is_err());
    assert!(
        rewrite_cue(b"FILE \"t.bin BINARY\n", &files).is_err(),
        "no closing quote"
    );
    assert!(rewrite_cue(b"REM nothing\n", &files).is_err());
    let mut big = b"FILE \"t.bin\" BINARY\n".to_vec();
    big.resize(64 * 1024 + 1, b' ');
    assert!(rewrite_cue(&big, &files).is_err());
    let many: Vec<_> = (0..100).map(|i| format!("{i}.bin")).collect();
    let files: Vec<_> = many.iter().map(|n| (n.clone(), n.clone())).collect();
    let cue: String = many
        .iter()
        .map(|n| format!("FILE \"{n}\" BINARY\n"))
        .collect();
    assert!(rewrite_cue(cue.as_bytes(), &files).is_err());
}

// ---- names that are not ASCII ----

/// A `.zip` whose names are DOS bytes without the UTF-8 flag, as Windows Explorer and 7-Zip write them. `zip` only
/// writes UTF-8: each entry is written under an ASCII stand-in, its `~` then replaced by the byte.
fn dos_zip(files: &[(&str, u8, &[u8])]) -> Vec<u8> {
    let plain: Vec<(&str, &[u8])> = files.iter().map(|(n, _, data)| (*n, *data)).collect();
    let mut zip = zip_bytes(&plain);
    for (name, byte, _) in files {
        let name = name.as_bytes();
        let Some(mark) = name.iter().position(|&b| b == b'~') else {
            continue;
        };
        let found: Vec<usize> = (0..=zip.len() - name.len())
            .filter(|&at| &zip[at..at + name.len()] == name)
            .collect();
        assert_eq!(found.len(), 2, "local header and central directory");
        for at in found {
            zip[at + mark] = *byte;
        }
    }
    zip
}

/// (entry, name on disk) of the tracks of the CD read from a real archive.
fn tracks_of(zip: &[u8]) -> Vec<(String, String)> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cd.zip");
    fs::write(&path, zip).unwrap();
    let disc = read_archived_disc(&path, &AtomicBool::new(false))
        .unwrap()
        .unwrap()
        .unwrap();
    disc.tracks
        .iter()
        .map(|t| {
            let disk = t.entry.rsplit('/').next().unwrap().to_owned();
            (t.entry.clone(), disk)
        })
        .collect()
}

fn sheet(name: &[u8]) -> Vec<u8> {
    [b"FILE \"", name, b"\" BINARY\r\n"].concat()
}

#[test]
fn a_dos_name_of_a_zip_is_found_from_a_latin_1_and_a_utf_8_cue() {
    // (byte in cp850 and/or cp437, the same letter in Latin-1, in UTF-8)
    let cases: [(u8, &[u8], &str); 3] = [
        (0x82, b"\xE9", "é"), // cp437 and cp850
        (0x9A, b"\xDC", "Ü"), // cp437 and cp850
        (0x9D, b"\xD8", "Ø"), // cp850 only
    ];
    for (byte, latin1, utf8) in cases {
        let zip = dos_zip(&[
            ("d/game.cue", 0, b"x"),
            ("d/Piste ~ 1.bin", byte, b"data"),
            ("d/other.bin", 0, b"more"),
        ]);
        let files = tracks_of(&zip);
        assert_eq!(files[0].0, "d/Piste \u{FFFD} 1.bin");
        for name in [
            [b"Piste ", latin1, b" 1.bin"].concat(),
            format!("piste {utf8} 1.BIN").into_bytes(),
            // A sheet written with the same DOS bytes.
            [&b"Piste "[..], &[byte], b" 1.bin"].concat(),
        ] {
            let out = rewrite_cue(&sheet(&name), &files).unwrap();
            assert_eq!(out.cited, [0], "{byte:#x} {name:?}");
            // The name of the file on disk, which only UTF-8 can write.
            assert_eq!(out.text, sheet("Piste \u{FFFD} 1.bin".as_bytes()));
        }
    }
}

#[test]
fn a_decomposed_name_matches_a_composed_one() {
    let nfc = "Pok\u{E9}mon \u{C9}t\u{E9}.bin";
    let nfd = "Poke\u{301}mon E\u{301}te\u{301}.bin";
    for (entry, cited) in [(nfd, nfc), (nfc, nfd)] {
        let files = pairs(&[(entry, entry)]);
        let out = rewrite_cue(&sheet(cited.as_bytes()), &files).unwrap();
        assert_eq!(out.cited, [0]);
        assert_eq!(out.text, sheet(entry.as_bytes()));
    }
}

#[test]
fn two_possible_files_are_never_chosen_between() {
    // Two DOS names that differ elsewhere once extracted, both possible for the cited one.
    let files = pairs(&[("a\u{FFFD}.bin", "1"), ("a\u{FFFD}\u{FFFD}.bin", "2")]);
    let refused = rewrite_cue(&sheet("a\u{E9}.bin".as_bytes()), &files).unwrap_err();
    assert_eq!(
        refused,
        "le fichier .cue cite « a\u{E9}.bin », absent de l'archive"
    );
    // The exact name still wins.
    let files = pairs(&[("\u{E9}.bin", "1"), ("\u{E8}.bin", "2")]);
    let out = rewrite_cue(&sheet("\u{E8}.bin".as_bytes()), &files).unwrap();
    assert_eq!(out.cited, [1]);
    assert!(rewrite_cue(&sheet("\u{EA}.bin".as_bytes()), &files).is_err());
}

#[test]
fn a_correct_name_never_stands_for_another_one() {
    for (entry, cited) in [
        ("\u{E8}.bin", "\u{E9}.bin"),
        ("e\u{300}.bin", "\u{E9}.bin"),
        ("\u{E8}.bin", "e\u{301}.bin"),
        ("Pok\u{E9}\u{E9}.bin", "Pok\u{E9}.bin"),
        ("\u{30B2}.bin", "\u{E9}.bin"),
    ] {
        let files = pairs(&[(entry, entry)]);
        let refused = rewrite_cue(&sheet(cited.as_bytes()), &files);
        assert!(refused.is_err(), "{cited} taken for {entry}");
    }
    // Only the name that lost its bytes may stand for the cited one.
    let files = pairs(&[("\u{E8}.bin", "1"), ("\u{FFFD}.bin", "2")]);
    let out = rewrite_cue(&sheet("\u{E9}.bin".as_bytes()), &files).unwrap();
    assert_eq!(out.cited, [1]);
}

#[test]
fn an_absent_ascii_name_is_still_refused() {
    for entry in ["gam\u{FFFD}.bin", "game\u{301}.bin", "\u{FFFD}.bin"] {
        let files = pairs(&[(entry, entry)]);
        assert!(rewrite_cue(&sheet(b"game.bin"), &files).is_err(), "{entry}");
    }
    // Nor does an accented name match a plain one.
    let files = pairs(&[("game.bin", "game.bin")]);
    assert!(rewrite_cue(&sheet("gam\u{E9}.bin".as_bytes()), &files).is_err());
}

// ---- the scan ----

#[test]
fn a_mega_cd_in_its_folder_is_listed_without_being_extracted() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        let path = megacd(&fx, format, "Game (Europe)", &disc_files(&data, &audio));
        let report = fx.scan();
        assert!(report.errors.is_empty(), "{format:?}: {report:?}");
        assert_eq!((report.added, report.unclassified), (1, 0));
        let g = fx.game(&format!("Game (Europe).{}", format.ext()));
        assert_eq!(g.system, "megacd");
        assert_eq!(g.path, path);
        assert_eq!(g.entry.as_deref(), Some("Game/Game.cue"));
        assert_eq!((g.size, g.crc32), (4704, Some(crc32fast::hash(&data))));
        assert_eq!(g.sha1, None);
        assert_eq!(g.title, "Game (Europe)");
        assert_eq!(g.region, Some(DiscRegion::Europe));
        assert!(!g.needs_32x);
        assert!(g.media.is_empty());

        let again = fx.scan();
        assert_eq!((again.unchanged, again.added, again.updated), (1, 0, 0));
        assert_eq!(fx.lib.games().unwrap(), [g]);
    }
}

#[test]
fn the_first_track_names_the_game_through_the_redump_dat() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        fx.lib
            .import_dat("megacd", &redump("Dune (Europe)", &data), None)
            .unwrap();
        megacd(&fx, format, "dune", &disc_files(&data, &audio));
        fx.scan();
        let g = fx.game(&format!("dune.{}", format.ext()));
        assert_eq!(g.title, "Dune (Europe)", "{format:?}");
        assert_eq!(g.identification, Identification::Crc32Size);
        assert_eq!(g.region, Some(DiscRegion::Europe));
    }
}

#[test]
fn the_first_track_is_the_only_one_or_the_one_named_track_1() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (a, b) = (noise(4704, 1), noise(2352, 2));
        megacd(&fx, format, "only", &[("x.cue", CUE), ("x.bin", &a)]);
        megacd(
            &fx,
            format,
            "padded",
            &[
                ("x.cue", CUE),
                ("z (Track 02).bin", &b),
                ("z (Track 01).bin", &a),
            ],
        );
        megacd(
            &fx,
            format,
            "unnamed",
            &[("x.cue", CUE), ("data.bin", &a), ("music.bin", &b)],
        );
        let report = fx.scan();
        assert!(report.errors.is_empty(), "{report:?}");
        for stem in ["only", "padded"] {
            let g = fx.game(&format!("{stem}.{}", format.ext()));
            assert_eq!(
                (g.size, g.crc32),
                (4704, Some(crc32fast::hash(&a))),
                "{stem}"
            );
        }
        let g = fx.game(&format!("unnamed.{}", format.ext()));
        assert_eq!(g.crc32, None, "{format:?}");
    }
}

#[test]
fn a_32x_name_marks_the_cd_and_a_changed_archive_is_read_again() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        let path = megacd(
            &fx,
            format,
            "Game (Sega CD 32X)",
            &disc_files(&data, &audio),
        );
        fx.scan();
        let name = format!("Game (Sega CD 32X).{}", format.ext());
        assert!(fx.game(&name).needs_32x, "{format:?}");

        let other = noise(7056, 3);
        write(&path, &format.pack(&disc_files(&other, &audio)));
        set_mtime(&path, 1_000);
        assert_eq!(fx.scan().updated, 1);
        assert_eq!(fx.game(&name).crc32, Some(crc32fast::hash(&other)));
    }
}

#[test]
fn an_archive_without_a_row_is_read_on_the_next_scan() {
    // What 8.1.0 left behind: it refused the archive and stored nothing.
    for format in BOTH {
        let mut fx = Base::on_disk();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        megacd(&fx, format, "Old", &disc_files(&data, &audio));
        fx.scan();
        fx.sql("DELETE FROM game");
        assert_eq!(fx.scan().added, 1, "{format:?}");
    }
}

#[test]
fn a_refused_mega_cd_archive_says_why() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let data = noise(4704, 1);
        let two: [(&str, &[u8]); 4] = [
            ("a.cue", CUE),
            ("a.bin", &data),
            ("b.cue", CUE),
            ("b.bin", &data),
        ];
        megacd(&fx, format, "two", &two);
        let same: [(&str, &[u8]); 3] = [("a.cue", CUE), ("x/t.bin", &data), ("y/t.bin", &data)];
        megacd(&fx, format, "same", &same);
        let report = fx.scan();
        assert!(fx.lib.games().unwrap().is_empty(), "{format:?}");
        let error = |stem: &str| {
            let name = format!("{stem}.{}", format.ext());
            report
                .errors
                .iter()
                .find(|(p, _)| p.file_name().unwrap() == name.as_str())
                .map(|(_, m)| m.as_str())
        };
        assert_eq!(
            error("two"),
            Some(ArchivedDiscRefusal::SeveralDiscs.message())
        );
        assert_eq!(error("same"), Some(ArchivedDiscRefusal::SameName.message()));
    }
}

#[test]
fn an_encrypted_track_refuses_the_cd() {
    let mut fx = Base::in_memory();
    let data = noise(4704, 1);
    let mut zip = zip_bytes(&[("a.cue", CUE), ("a.bin", &data)]);
    // Bit 0 of the flags of the second central directory record.
    let records: Vec<usize> = zip
        .windows(4)
        .enumerate()
        .filter(|(_, w)| *w == b"PK\x01\x02")
        .map(|(i, _)| i)
        .collect();
    zip[records[1] + 8] |= 1;
    write(&fx.roms.join("megacd").join("locked.zip"), &zip);
    let report = fx.scan();
    assert!(fx.lib.games().unwrap().is_empty());
    assert!(
        report.errors[0].1.starts_with("archive chiffrée"),
        "{report:?}"
    );
}

#[test]
fn a_cd_archive_may_exceed_the_bound_of_the_other_archives() {
    let mut fx = Base::in_memory();
    let (data, audio) = (noise(4704, 1), noise(2352, 2));
    for (stem, files) in [
        ("cd", &disc_files(&data, &audio)[..]),
        ("cart", &[("a.md", &data[..])][..]),
    ] {
        // Trailing bytes are harmless in a .7z; the file stays sparse.
        let path = megacd(&fx, Format::SevenZ, stem, files);
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_len(MAX_ARCHIVE_FILE_BYTES + 1).unwrap();
    }
    let report = fx.scan();
    assert!(fx.find("cd.7z").is_some(), "{report:?}");
    assert!(fx.find("cart.7z").is_none());
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.errors[0].1, "archive trop grosse");
}

// ---- the 32X mark found once the CD is extracted ----

#[test]
fn the_32x_mark_is_stored_for_an_unchanged_file_only() {
    let mut fx = Base::in_memory();
    let (data, audio) = (noise(4704, 1), noise(2352, 2));
    let path = megacd(&fx, Format::SevenZ, "Game", &disc_files(&data, &audio));
    fx.scan();
    let id = fx.game("Game.7z").id;
    assert!(!fx.lib.set_needs_32x(GameId(id.0 + 100)).unwrap());

    let original = fs::metadata(&path).unwrap().modified().unwrap();
    set_mtime(&path, 1_000);
    assert!(!fx.lib.set_needs_32x(id).unwrap(), "another date");
    assert!(!fx.game("Game.7z").needs_32x);

    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    let size = file.metadata().unwrap().len();
    file.set_len(size + 1).unwrap();
    file.set_modified(original).unwrap();
    assert!(!fx.lib.set_needs_32x(id).unwrap(), "another size");

    file.set_len(size).unwrap();
    file.set_modified(original).unwrap();
    assert!(fx.lib.set_needs_32x(id).unwrap());
    assert!(fx.game("Game.7z").needs_32x);
}

// ---- lot 4a: every console, anywhere, and the same answer from the scan and the tidy ----

const SEGA_TRACK: &[u8] = b"SEGADISCSYSTEM  ";

fn put(fx: &Base, format: Format, rel: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let path = fx.roms.join(format!("{rel}.{}", format.ext()));
    write(&path, &format.pack(files));
    path
}

fn error_of<'a>(report: &'a emu_library::ScanReport, stem: &str) -> Option<&'a str> {
    report
        .errors
        .iter()
        .find(|(p, _)| p.file_stem().unwrap() == stem)
        .map(|(_, m)| m.as_str())
}

fn unfiled(report: &emu_library::ScanReport, stem: &str) -> bool {
    report
        .unclassified_paths
        .iter()
        .any(|p| p.file_stem().unwrap() == stem)
}

fn tidy_plan(fx: &Base) -> TidyPlan {
    let options = TidyOptions::new(&fx.roms, &fx.dir.path().join("rangement")).unwrap();
    fx.lib
        .plan_tidy(&options, &AtomicBool::new(false), &mut |_| {})
        .unwrap()
}

/// Path under `roms/` without extension, content of the archive, expected entry.
type Filed<'a> = (&'a str, &'a [(&'a str, &'a [u8])], &'a str);

/// A CD in its system folder, whatever it is made of.
#[test]
fn a_cd_in_the_folder_of_its_console_is_listed() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let data = noise(4704, 1);
        let cue: [(&str, &[u8]); 2] = [("x.cue", CUE), ("x.bin", &data)];
        let cases: [Filed<'_>; 8] = [
            ("psx/sheet", &cue, "x.cue"),
            ("3do/opera", &cue, "x.cue"),
            ("psx/image", &[("d/a.iso", &data)], "d/a.iso"),
            ("3do/image", &[("a.iso", &data)], "a.iso"),
            ("megacd/image", &[("a.iso", &data)], "a.iso"),
            ("psx/compressed", &[("a.chd", &data)], "a.chd"),
            ("megacd/compressed", &[("a.chd", &data)], "a.chd"),
            (
                "psx/eboot",
                &[("a.pbp", &data), ("readme.txt", b"hi")],
                "a.pbp",
            ),
        ];
        for (rel, files, _) in cases {
            put(&fx, format, rel, files);
        }
        let report = fx.scan();
        assert!(report.errors.is_empty(), "{format:?}: {report:?}");
        assert_eq!((report.added, report.unclassified), (8, 0), "{report:?}");
        let games = fx.lib.games().unwrap();
        for (rel, _, main) in cases {
            let (system, stem) = rel.split_once('/').unwrap();
            let path = fx
                .roms
                .join(system)
                .join(format!("{stem}.{}", format.ext()));
            let g = games.iter().find(|g| g.path == path).unwrap();
            assert_eq!(g.system, system, "{rel}");
            assert_eq!(g.entry.as_deref(), Some(main), "{rel}");
            assert_eq!(
                (g.size, g.crc32),
                (4704, Some(crc32fast::hash(&data))),
                "{rel}"
            );
        }
        assert_eq!(fx.scan().unchanged, 8, "{format:?}");
    }
}

/// Outside its folder, the CRC32 and size of the first track decide; a name is not enough.
#[test]
fn outside_its_folder_the_first_track_names_the_console() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (psx, tdo, audio) = (noise(4704, 1), noise(7056, 2), noise(2352, 3));
        fx.lib
            .import_dat("psx", &redump("Foo (Europe)", &psx), None)
            .unwrap();
        fx.lib
            .import_dat("3do", &redump("Bar (USA)", &tdo), None)
            .unwrap();
        put(&fx, format, "a", &disc_files(&psx, &audio));
        put(&fx, format, "megadrive/b", &[("b.iso", &tdo)]);
        put(&fx, format, "Bar (USA)", &[("b.chd", &audio)]);
        put(&fx, format, "unknown", &[("x.cue", CUE), ("x.bin", &audio)]);
        put(&fx, format, "eboot", &[("a.pbp", &audio)]);
        // Two consoles claim its two tracks.
        put(
            &fx,
            format,
            "both",
            &[("x.cue", CUE), ("1.bin", &psx), ("2.bin", &tdo)],
        );
        let report = fx.scan();
        assert!(report.errors.is_empty(), "{format:?}: {report:?}");
        let a = fx.game(&format!("a.{}", format.ext()));
        assert_eq!(
            (a.system.as_str(), a.title.as_str()),
            ("psx", "Foo (Europe)")
        );
        assert_eq!(a.identification, Identification::Crc32Size);
        let b = fx.game(&format!("b.{}", format.ext()));
        assert_eq!((b.system.as_str(), b.title.as_str()), ("3do", "Bar (USA)"));
        assert_eq!(fx.lib.games().unwrap().len(), 2);
        for stem in ["Bar (USA)", "unknown", "eboot", "both"] {
            assert!(unfiled(&report, stem), "{stem}: {report:?}");
        }
        assert_eq!(report.unclassified, 4);
        assert_eq!(fx.scan().unchanged, 2, "{format:?}");
    }
}

#[test]
fn tracks_without_a_cue_are_refused() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        let mut sega = SEGA_TRACK.to_vec();
        sega.resize(4704, 0);
        fx.lib
            .import_dat("psx", &redump("Foo (Europe)", &data), None)
            .unwrap();
        put(
            &fx,
            format,
            "listed",
            &[("t (Track 1).bin", &data), ("t (Track 2).bin", &audio)],
        );
        put(&fx, format, "psx/inside", &[("a.bin", &data)]);
        put(&fx, format, "header", &[("a.bin", &sega)]);
        let report = fx.scan();
        assert!(fx.lib.games().unwrap().is_empty(), "{format:?}: {report:?}");
        for stem in ["listed", "inside", "header"] {
            assert_eq!(
                error_of(&report, stem),
                Some(ArchivedDiscRefusal::TrackWithoutCue.message()),
                "{format:?} {stem}: {report:?}"
            );
        }
    }
}

#[test]
fn several_cds_are_refused_wherever_the_archive_is() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let data = noise(4704, 1);
        for rel in ["two", "psx/two", "3do/two"] {
            put(&fx, format, rel, &[("a.iso", &data), ("b.iso", &data)]);
        }
        let report = fx.scan();
        assert!(fx.lib.games().unwrap().is_empty(), "{format:?}");
        assert_eq!(report.errors.len(), 3, "{report:?}");
        for (_, message) in &report.errors {
            assert_eq!(message, ArchivedDiscRefusal::SeveralDiscs.message());
        }
    }
}

/// What the tidy must say of the archive the scan gave that answer for.
#[derive(Debug, Clone, Copy)]
enum Answer {
    Game(&'static str),
    Refused(ArchivedDiscRefusal),
    Unfiled,
}

/// Where the archive goes, what it holds and the answer expected.
type Case<'a> = (&'a str, Vec<(&'a str, &'a [u8])>, Answer);

#[test]
fn the_scan_and_the_tidy_give_the_same_answer() {
    use Answer::{Game, Refused, Unfiled};
    use ArchivedDiscRefusal::{SameName, SeveralDiscs, TrackWithoutCue};
    let (mega, psx, tdo) = (noise(4704, 1), noise(7056, 2), noise(9408, 3));
    let other = noise(2352, 4);
    let cases: Vec<Case<'_>> = vec![
        (
            "mega",
            vec![("x.cue", CUE), ("x.bin", &mega)],
            Game("megacd"),
        ),
        ("psx", disc_files(&psx, &other).to_vec(), Game("psx")),
        ("opera", vec![("x.iso", &tdo)], Game("3do")),
        (
            "psx/filed",
            vec![("x.cue", CUE), ("x.bin", &other)],
            Game("psx"),
        ),
        ("3do/filed", vec![("x.chd", &other)], Game("3do")),
        ("megacd/filed", vec![("x.iso", &other)], Game("megacd")),
        // Its folder wins over the DAT of another console.
        (
            "3do/elsewhere",
            vec![("x.cue", CUE), ("x.bin", &psx)],
            Game("3do"),
        ),
        ("unknown", vec![("x.cue", CUE), ("x.bin", &other)], Unfiled),
        ("Foo (Europe)", vec![("x.chd", &other)], Unfiled),
        (
            "cues",
            vec![
                ("a.cue", CUE),
                ("a.bin", &psx),
                ("b.cue", CUE),
                ("b.bin", &tdo),
            ],
            Refused(SeveralDiscs),
        ),
        (
            "cue and chd",
            vec![("a.cue", CUE), ("a.bin", &psx), ("a.chd", &other)],
            Refused(SeveralDiscs),
        ),
        (
            "psx/images",
            vec![("a.iso", &psx), ("b.iso", &tdo)],
            Refused(SeveralDiscs),
        ),
        (
            "names",
            vec![("a.cue", CUE), ("x/t.bin", &psx), ("y/T.bin", &tdo)],
            Refused(SameName),
        ),
        (
            "bare",
            vec![("a (Track 1).bin", &psx)],
            Refused(TrackWithoutCue),
        ),
        (
            "bare two",
            vec![("a.bin", &mega), ("b.bin", &other)],
            Refused(TrackWithoutCue),
        ),
    ];
    for format in BOTH {
        for (rel, files, answer) in &cases {
            let mut fx = Base::in_memory();
            for (system, data) in [("megacd", &mega), ("psx", &psx), ("3do", &tdo)] {
                fx.lib
                    .import_dat(system, &redump("Foo (Europe)", data), None)
                    .unwrap();
            }
            let path = put(&fx, format, rel, files);
            let stem = path.file_stem().unwrap().to_str().unwrap().to_owned();
            let what = format!("{format:?} {rel}");

            let plan = tidy_plan(&fx);
            let report = fx.scan();
            let games = fx.lib.games().unwrap();
            let unit = plan.units.first();
            // Already under the folder of its console: nothing to tidy.
            let filed = ["psx/", "3do/", "megacd/"]
                .iter()
                .any(|f| rel.starts_with(f));
            if filed {
                assert!(plan.units.is_empty(), "{what}: {:?}", plan.units);
            }
            match answer {
                Game(system) => {
                    assert_eq!(games.len(), 1, "{what}: {report:?}");
                    assert_eq!(games[0].system, *system, "{what}");
                    if !filed {
                        let unit = unit.unwrap_or_else(|| panic!("{what}: no unit"));
                        assert!(
                            matches!(unit.status, TidyStatus::Sure(_)),
                            "{what}: {unit:?}"
                        );
                        assert_eq!(unit.system.as_deref(), Some(*system), "{what}");
                    }
                }
                Refused(refusal) => {
                    assert!(games.is_empty(), "{what}");
                    assert_eq!(error_of(&report, &stem), Some(refusal.message()), "{what}");
                    if !filed {
                        let unit = unit.unwrap_or_else(|| panic!("{what}: no unit"));
                        assert_eq!(unit.status, TidyStatus::Unknown, "{what}: {unit:?}");
                        assert!(unit.moves.is_empty(), "{what}");
                    }
                }
                Unfiled => {
                    assert!(games.is_empty(), "{what}: {games:?}");
                    assert!(unfiled(&report, &stem), "{what}: {report:?}");
                    let unit = unit.unwrap_or_else(|| panic!("{what}: no unit"));
                    assert!(
                        !matches!(unit.status, TidyStatus::Sure(_)),
                        "{what}: {unit:?}"
                    );
                }
            }
        }
    }
}

/// Between 1 and 2 GiB, the tidy reads the archive of a CD as the scan does.
#[test]
fn the_tidy_sees_a_large_cd_archive_as_the_scan_does() {
    let mut fx = Base::in_memory();
    let (data, audio) = (noise(4704, 1), noise(2352, 2));
    fx.lib
        .import_dat("psx", &redump("Foo (Europe)", &data), None)
        .unwrap();
    // Trailing bytes are harmless in a .7z; the file stays sparse.
    let path = put(&fx, Format::SevenZ, "big", &disc_files(&data, &audio));
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_len(MAX_ARCHIVE_FILE_BYTES + 1).unwrap();
    drop(file);
    let plan = tidy_plan(&fx);
    let report = fx.scan();
    assert_eq!(fx.game("big.7z").system, "psx", "{report:?}");
    assert_eq!(plan.units.len(), 1);
    assert_eq!(
        plan.units[0].system.as_deref(),
        Some("psx"),
        "{:?}",
        plan.units
    );
    assert!(matches!(plan.units[0].status, TidyStatus::Sure(_)));
}

// ---- lot 5a: the 32X mark of an archived CD survives the rows being written again ----

/// A CD of `data` in `roms/<rel>`, scanned, then marked as the launch does once it has probed the extracted CD.
fn marked(fx: &mut Base, format: Format, rel: &str, data: &[u8], audio: &[u8]) -> PathBuf {
    let path = put(fx, format, rel, &disc_files(data, audio));
    let report = fx.scan();
    assert!(report.errors.is_empty(), "{format:?}: {report:?}");
    let game = the_game(fx);
    assert!(!game.needs_32x, "{format:?}: no tag in the name");
    assert!(fx.lib.set_needs_32x(game.id).unwrap(), "{format:?}");
    path
}

fn the_game(fx: &Base) -> emu_library::Game {
    let mut games = fx.lib.games().unwrap();
    assert_eq!(games.len(), 1, "{games:?}");
    games.remove(0)
}

#[test]
fn the_mark_survives_an_unchanged_scan_and_a_row_read_again() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        let path = marked(&mut fx, format, "megacd/Game", &data, &audio);
        assert_eq!(fx.scan().unchanged, 1);
        assert!(the_game(&fx).needs_32x, "{format:?}: unchanged");

        set_mtime(&path, 1_000);
        assert_eq!(fx.scan().updated, 1);
        assert!(the_game(&fx).needs_32x, "{format:?}: another date");

        // The same first track packed again with other audio: the archive changed, the CD probed did not.
        write(&path, &format.pack(&disc_files(&data, &noise(4704, 5))));
        set_mtime(&path, 2_000);
        assert_eq!(fx.scan().updated, 1);
        assert!(the_game(&fx).needs_32x, "{format:?}: packed again");
    }
}

#[test]
fn the_mark_survives_the_import_of_a_dat() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        marked(&mut fx, format, "megacd/game", &data, &audio);
        fx.lib
            .import_dat("megacd", &redump("Dune (Europe)", &data), None)
            .unwrap();
        // Until the next scan the row has no date: nothing is written, the launch keeps its own probe.
        assert!(!fx.lib.set_needs_32x(the_game(&fx).id).unwrap());
        assert_eq!(fx.scan().updated, 1);
        let game = the_game(&fx);
        assert_eq!(game.title, "Dune (Europe)");
        assert!(game.needs_32x, "{format:?}");
    }
}

#[test]
fn a_changed_first_track_drops_the_mark_back_to_the_name_rule() {
    for format in BOTH {
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        // Another content, then another size.
        for other in [noise(4704, 3), noise(7056, 1)] {
            let mut fx = Base::in_memory();
            let path = marked(&mut fx, format, "megacd/Game", &data, &audio);
            write(&path, &format.pack(&disc_files(&other, &audio)));
            set_mtime(&path, 1_000);
            assert_eq!(fx.scan().updated, 1);
            assert!(!the_game(&fx).needs_32x, "{format:?}");
        }
    }
}

#[test]
fn an_archive_without_a_track_crc_loses_the_mark_when_read_again() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        // Two tracks, neither named "Track 1": no first track, so no CRC to compare.
        let files: [(&str, &[u8]); 3] = [("x.cue", CUE), ("data.bin", &data), ("cdda.bin", &audio)];
        let path = put(&fx, format, "megacd/Game", &files);
        fx.scan();
        assert_eq!(the_game(&fx).crc32, None);
        assert!(fx.lib.set_needs_32x(the_game(&fx).id).unwrap());
        set_mtime(&path, 1_000);
        assert_eq!(fx.scan().updated, 1);
        assert!(!the_game(&fx).needs_32x, "{format:?}");
    }
}

#[test]
fn the_mark_follows_an_archive_moved_by_hand() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        let path = marked(&mut fx, format, "megacd/Game", &data, &audio);
        let id = the_game(&fx).id;
        let to = fx
            .roms
            .join("megacd")
            .join("kept")
            .join(path.file_name().unwrap());
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(&path, &to).unwrap();
        assert_eq!(fx.scan().moved, 1);
        let game = the_game(&fx);
        assert_eq!((game.id, &game.path), (id, &to));
        assert!(game.needs_32x, "{format:?}");
    }
}

#[test]
fn the_mark_survives_the_tidy_and_its_undo() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        fx.lib
            .import_dat("megacd", &redump("Dune (Europe)", &data), None)
            .unwrap();
        let path = marked(&mut fx, format, "dune", &data, &audio);
        let options = TidyOptions::new(&fx.roms, &fx.dir.path().join("rangement")).unwrap();
        let never = AtomicBool::new(false);
        let plan = tidy_plan(&fx);
        let ids = common::sure_ids(&plan);
        let report = fx
            .lib
            .apply_tidy(&options, &plan, &ids, &never, &mut |_| {})
            .unwrap();
        assert!(!path.exists(), "{format:?}: {report:?}");
        let moved = the_game(&fx).path;
        assert!(the_game(&fx).needs_32x, "{format:?}: tidied");
        // Read again where it now is, then with its own date back: the undo refuses a changed file.
        let date = fs::metadata(&moved).unwrap().modified().unwrap();
        set_mtime(&moved, 1_000);
        assert_eq!(fx.scan().updated, 1);
        assert!(the_game(&fx).needs_32x, "{format:?}: tidied then scanned");
        let file = fs::OpenOptions::new().write(true).open(&moved).unwrap();
        file.set_modified(date).unwrap();
        drop(file);
        assert_eq!(fx.scan().updated, 1);

        let journal = report.journal.unwrap();
        fx.lib
            .undo_tidy(&options, &journal, &never, &mut |_| {})
            .unwrap();
        assert_eq!(the_game(&fx).path, path);
        assert!(the_game(&fx).needs_32x, "{format:?}: undone");
        set_mtime(&path, 2_000);
        assert_eq!(fx.scan().updated, 1);
        assert!(the_game(&fx).needs_32x, "{format:?}: undone then scanned");
    }
}

#[test]
fn the_mark_never_reaches_another_console() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let (data, audio) = (noise(4704, 1), noise(2352, 2));
        let path = put(&fx, format, "psx/Game", &disc_files(&data, &audio));
        fx.scan();
        // The launch only marks Mega CD games; a mark written anyway does not survive the next read.
        fx.lib.set_needs_32x(the_game(&fx).id).unwrap();
        set_mtime(&path, 1_000);
        assert_eq!(fx.scan().updated, 1);
        assert!(!the_game(&fx).needs_32x, "{format:?}");
    }
}

/// A CD that is not archived is probed by the scan itself: its answer replaces the stored one, also for a playlist,
/// whose own content (hashed) did not change.
#[test]
fn the_probe_of_the_scan_still_removes_the_mark_of_a_cd_outside_an_archive() {
    let mut boot = vec![0u8; 4096];
    boot[..SEGA_TRACK.len()].copy_from_slice(SEGA_TRACK);
    let plain = boot.clone();
    boot[0x200..0x213].copy_from_slice(b"32X Initial Program");

    for playlist in [false, true] {
        let mut fx = Base::in_memory();
        let dir = fx.roms.join("megacd");
        let image = dir.join("disc.iso");
        write(&image, &boot);
        let listed = dir.join("game.m3u");
        if playlist {
            write(&listed, b"disc.iso\n");
        }
        fx.scan();
        assert!(the_game(&fx).needs_32x, "playlist {playlist}");

        write(&image, &plain);
        set_mtime(&image, 1_000);
        if playlist {
            set_mtime(&listed, 1_000);
        }
        assert_eq!(fx.scan().updated, 1);
        assert!(!the_game(&fx).needs_32x, "playlist {playlist}");
    }
}

// ---- what macOS adds to an archive ----

/// Archive of the Finder: the files, then what macOS writes beside each of them.
fn with_mac_files<'a>(
    files: &[(&'a str, &'a [u8])],
    junk: &'a [String],
) -> Vec<(&'a str, &'a [u8])> {
    let resource: &[u8] = b"\x00\x05\x16\x07Mac OS X";
    let mut all = files.to_vec();
    all.extend(junk.iter().map(|n| (n.as_str(), resource)));
    all
}

fn mac_names(files: &[(&str, &[u8])]) -> Vec<String> {
    let mut names = vec![".DS_Store".to_owned(), "__MACOSX/._.DS_Store".to_owned()];
    for (name, _) in files {
        let (folder, base) = name.split_at(name.rfind('/').map_or(0, |at| at + 1));
        names.push(format!("__MACOSX/{folder}._{base}"));
        names.push(format!("{folder}._{base}"));
    }
    names
}

#[test]
fn the_files_macos_adds_are_no_part_of_a_cd() {
    for files in [
        &["d/x.cue", "d/x.bin"][..],
        &["x.iso"],
        &["x.chd"],
        &["d/x.pbp"],
    ] {
        let plain = disc_of(files).unwrap().unwrap();
        let listed: Vec<(&str, &[u8])> = files.iter().map(|n| (*n, &b""[..])).collect();
        let junk = mac_names(&listed);
        let mut names = files.to_vec();
        names.extend(junk.iter().map(String::as_str));
        // Elsewhere in the archive too: the order of the entries does not matter.
        names.reverse();
        let disc = disc_of(&names).unwrap().unwrap();
        assert_eq!(disc.main.entry, plain.main.entry, "{files:?}");
        assert_eq!(disc.tracks.len(), plain.tracks.len(), "{files:?}");
    }
    assert_eq!(disc_of(&["__MACOSX/x.cue", "d/._x.iso", ".DS_Store"]), None);
}

/// The status, console and choices of the only unit of a plan.
fn planned(plan: &TidyPlan) -> Vec<(TidyStatus, Option<String>, Vec<String>)> {
    plan.units
        .iter()
        .map(|u| (u.status.clone(), u.system.clone(), u.candidates.clone()))
        .collect()
}

/// Path under `roms/` without extension and files of the CD.
type Zipped<'a> = (&'a str, Vec<(&'a str, &'a [u8])>);

#[test]
fn a_cd_zipped_by_macos_is_scanned_and_tidied_like_the_cd_alone() {
    let (data, audio) = (noise(4704, 1), noise(2352, 2));
    let cases: [Zipped<'_>; 6] = [
        ("sheet", disc_files(&data, &audio).to_vec()),
        ("image", vec![("x.iso", &data)]),
        ("psx/compressed", vec![("x.chd", &audio)]),
        ("psx/eboot", vec![("x.pbp", &audio)]),
        ("compressed", vec![("x.chd", &audio)]),
        ("psx/sheet", vec![("d/x.cue", CUE), ("d/x.bin", &data)]),
    ];
    for format in BOTH {
        for (rel, files) in &cases {
            let junk = mac_names(files);
            let mac = with_mac_files(files, &junk);
            let answer = |content: &[(&str, &[u8])]| {
                let mut fx = Base::in_memory();
                fx.lib
                    .import_dat("psx", &redump("Foo (Europe)", &data), None)
                    .unwrap();
                put(&fx, format, rel, content);
                let plan = tidy_plan(&fx);
                let report = fx.scan();
                let games: Vec<_> = fx
                    .lib
                    .games()
                    .unwrap()
                    .into_iter()
                    .map(|g| (g.system, g.entry, g.size, g.crc32))
                    .collect();
                let errors: Vec<String> = report.errors.into_iter().map(|e| e.1).collect();
                (planned(&plan), games, errors, report.unclassified)
            };
            let expected = answer(files);
            assert!(expected.2.is_empty(), "{format:?} {rel}: {expected:?}");
            assert_eq!(answer(&mac), expected, "{format:?} {rel}");
        }
    }
}

#[test]
fn tracks_without_a_cue_are_seen_beside_the_files_of_macos() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        let data = noise(4704, 1);
        let mut sega = SEGA_TRACK.to_vec();
        sega.resize(4704, 0);
        fx.lib
            .import_dat("psx", &redump("Foo (Europe)", &data), None)
            .unwrap();
        // A `._` file may be listed before the file it goes with.
        let resource: &[u8] = b"\x00\x05\x16\x07Mac OS X";
        put(
            &fx,
            format,
            "listed",
            &[
                ("._a.bin", resource),
                ("a.bin", &data),
                ("._n.md", resource),
            ],
        );
        put(
            &fx,
            format,
            "header",
            &[("._a.bin", resource), ("a.bin", &sega)],
        );
        let report = fx.scan();
        assert!(fx.lib.games().unwrap().is_empty(), "{format:?}: {report:?}");
        for stem in ["listed", "header"] {
            assert_eq!(
                error_of(&report, stem),
                Some(ArchivedDiscRefusal::TrackWithoutCue.message()),
                "{format:?} {stem}: {report:?}"
            );
        }
    }
}

// ---- a .cue without any track ----

#[test]
fn a_cue_without_a_track_is_refused() {
    for names in [&["x.cue"][..], &["x.cue", "x.bin.ecm", "readme.txt"]] {
        assert_eq!(
            disc_of(names),
            Some(Err(ArchivedDiscRefusal::NoTrack)),
            "{names:?}"
        );
    }
    let message = ArchivedDiscRefusal::NoTrack.message();
    assert!(
        message.contains(".cue") && !message.contains('/'),
        "{message}"
    );
    for format in BOTH {
        let mut fx = Base::in_memory();
        let data = noise(4704, 1);
        for rel in ["loose", "psx/filed", "megacd/filed"] {
            put(
                &fx,
                format,
                rel,
                &[("Jeu.cue", CUE), ("Jeu.bin.ecm", &data)],
            );
        }
        let plan = tidy_plan(&fx);
        let report = fx.scan();
        assert!(fx.lib.games().unwrap().is_empty(), "{format:?}: {report:?}");
        assert_eq!(report.errors.len(), 3, "{report:?}");
        for (_, error) in &report.errors {
            assert_eq!(error, message, "{format:?}");
        }
        assert_eq!(planned(&plan), [(TidyStatus::Unknown, None, vec![])]);
    }
}

// ---- an archive past the usual bound that cannot be read ----

#[test]
fn a_big_archive_that_cannot_be_read_says_why() {
    let data = noise(4704, 1);
    let half = |mut bytes: Vec<u8>| {
        bytes.truncate(bytes.len() / 2);
        bytes
    };
    let cases = [
        ("locked.7z", sevenz::encrypted_header("a.md", &data).build()),
        ("cut.7z", half(Format::SevenZ.pack(&[("a.md", &data)]))),
        ("cut.zip", half(Format::Zip.pack(&[("a.md", &data)]))),
    ];
    for (name, bytes) in cases {
        let mut fx = Base::in_memory();
        let path = fx.roms.join("megacd").join(name);
        write(&path, &bytes);
        // Sparse.
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_len(MAX_ARCHIVE_FILE_BYTES + 1).unwrap();
        let report = fx.scan();
        assert_eq!(report.errors.len(), 1, "{name}: {report:?}");
        let error = &report.errors[0].1;
        assert!(!error.contains("trop grosse"), "{name}: {error}");
        if name == "locked.7z" {
            assert!(error.starts_with("archive chiffrée"), "{error}");
        }
    }
}

// ---- a .cue that repeats itself ----

#[test]
fn a_cue_with_too_many_file_lines_is_refused() {
    let files = pairs(&[("t.bin", "t.bin")]);
    let cue = |lines: usize| "FILE \"t.bin\" BINARY\r\n".repeat(lines).into_bytes();
    let error = rewrite_cue(&cue(199), &files).unwrap_err();
    assert!(error.contains("FILE") && !error.contains('/'), "{error}");
    assert_eq!(rewrite_cue(&cue(198), &files).unwrap().cited, [0]);
}

/// 99 tracks in as many files, with several indexes each.
#[test]
fn a_cue_of_99_tracks_is_rewritten() {
    let names: Vec<String> = (1..=99).map(|i| format!("t{i:02}.bin")).collect();
    let files: Vec<(String, String)> = names.iter().map(|n| (n.clone(), n.clone())).collect();
    let cue: String = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            format!(
                "FILE \"{n}\" BINARY\r\n  TRACK {:02} AUDIO\r\n    INDEX 00 00:00:00\r\n    INDEX 01 00:02:00\r\n",
                i + 1
            )
        })
        .collect();
    let rewritten = rewrite_cue(cue.as_bytes(), &files).unwrap();
    assert_eq!(
        (rewritten.cited.len(), rewritten.text),
        (99, cue.into_bytes())
    );
}

/// Past the bound of a CD archive, nothing is read: the advice about CHD only under the folder of a CD console.
#[test]
fn a_cd_archive_past_two_gib_says_what_to_do() {
    let mut fx = Base::in_memory();
    let data = noise(4704, 1);
    for rel in ["psx/big", "snes/big"] {
        let path = put(&fx, Format::SevenZ, rel, &[("a.iso", &data)]);
        // Sparse.
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_len(MAX_DISC_ARCHIVE_BYTES + 1).unwrap();
    }
    let report = fx.scan();
    let error = |folder: &str| {
        let of_folder = |p: &PathBuf| p.parent().unwrap().ends_with(folder);
        let found = report.errors.iter().find(|e| of_folder(&e.0));
        found.map(|e| e.1.as_str())
    };
    assert_eq!(
        error("psx"),
        Some(
            "archive trop grosse : 2 Gio au plus ; décompressez-la, ou convertissez le CD en CHD."
        ),
        "{report:?}"
    );
    assert_eq!(error("snes"), Some("archive trop grosse"), "{report:?}");
}

#[test]
fn the_two_discs_of_a_game_in_two_archives_are_two_games() {
    for format in BOTH {
        let mut fx = Base::in_memory();
        for (disc, seed) in [(1, 1), (2, 2)] {
            let data = noise(4704, seed);
            let (cue, bin) = (
                format!("Jeu (Disc {disc}).cue"),
                format!("Jeu (Disc {disc}).bin"),
            );
            let sheet = format!("FILE \"{bin}\" BINARY\r\n");
            put(
                &fx,
                format,
                &format!("psx/Jeu (Disc {disc})"),
                &[(&cue, sheet.as_bytes()), (&bin, &data)],
            );
        }
        let report = fx.scan();
        assert!(report.errors.is_empty(), "{format:?}: {report:?}");
        let games = fx.lib.games().unwrap();
        assert_eq!(games.len(), 2, "{format:?}: {games:?}");
        for disc in [1, 2] {
            let game = fx.game(&format!("Jeu (Disc {disc}).{}", format.ext()));
            assert_eq!(game.entry, Some(format!("Jeu (Disc {disc}).cue")));
        }
        assert_ne!(games[0].id, games[1].id);
        assert_ne!(games[0].crc32, games[1].crc32);
    }
}
