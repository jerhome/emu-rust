//! Identification from CRC32 + size alone (ADR 0027): hashes read in an archive header hold no SHA1.

use super::*;
use crate::{DatEntry, Hashes};

fn line(game: &str, h: Hashes) -> DatEntry {
    DatEntry {
        game: game.into(),
        rom_name: format!("{game}.rom"),
        size: h.size,
        crc32: h.crc32,
        sha1: h.sha1,
        serial: None,
        region: None,
    }
}

fn import(lib: &mut Library, system: &str, entries: Vec<DatEntry>) {
    let dat = Dat {
        name: "test".into(),
        version: None,
        entries,
    };
    lib.import_dat(system, &dat, None).unwrap();
}

fn header(crc32: u32, size: u64) -> RomHashes {
    RomHashes {
        full: Hashes {
            size,
            crc32,
            sha1: None,
        },
        headerless: None,
    }
}

#[test]
fn a_dat_match_without_sha1_uses_crc_and_size() {
    let mut lib = Library::open_in_memory().unwrap();
    let with_sha1 = Hashes {
        size: 100,
        crc32: 7,
        sha1: Some([9; 20]),
    };
    import(&mut lib, "gb", vec![line("Alpha (World)", with_sha1)]);
    let cat = catalog();
    let both = [cat.system("gb").unwrap(), cat.system("gbc").unwrap()];
    let mut names = NameIndex::default();
    let mut find = |lib: &Library, h: RomHashes| {
        dat_match(&lib.conn, &mut names, &both, Some(&h))
            .unwrap()
            .map(|id| (id.system, id.title, id.how))
    };
    assert_eq!(
        find(&lib, header(7, 100)),
        Some((
            "gb".into(),
            "Alpha (World)".into(),
            Identification::Crc32Size
        ))
    );
    assert_eq!(find(&lib, header(7, 101)), None);
    assert_eq!(find(&lib, header(8, 100)), None);

    // A DAT line without SHA1 never matches "no SHA1" on its own.
    let bare = Hashes {
        size: 5,
        crc32: 1,
        sha1: None,
    };
    import(&mut lib, "gb", vec![line("Bare (World)", bare)]);
    assert_eq!(find(&lib, header(2, 5)), None);

    // The same content in the DATs of two candidates decides nothing.
    import(&mut lib, "gbc", vec![line("Bare (World)", bare)]);
    assert_eq!(find(&lib, header(1, 5)), None);
}

#[test]
fn a_headerless_match_without_sha1() {
    let mut lib = Library::open_in_memory().unwrap();
    let body = Hashes {
        size: 8192,
        crc32: 42,
        sha1: None,
    };
    import(&mut lib, "nes", vec![line("Body (World)", body)]);
    let hashes = RomHashes {
        full: Hashes {
            size: 8208,
            crc32: 43,
            sha1: None,
        },
        headerless: Some(body),
    };
    let nes = [catalog().system("nes").unwrap()];
    let id = identify(
        &lib.conn,
        &mut NameIndex::default(),
        &nes,
        Some(&hashes),
        "x",
    )
    .unwrap();
    assert_eq!(
        (id.title.as_str(), id.how),
        ("Body (World)", Identification::Crc32Size)
    );
}
