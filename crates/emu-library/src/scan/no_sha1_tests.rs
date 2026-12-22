//! Rows stored from hashes without SHA1 (archive headers, ADR 0027), which no scanned format produces yet.

use super::*;
use crate::{CoverKind, CoverState, GameId, Hashes, Library};

const SHA1: Option<[u8; 20]> = Some([3; 20]);

fn put(lib: &Library, name: &str, crc32: u32, size: u64, sha1: Option<[u8; 20]>) -> i64 {
    let path = Path::new("roms").join("gb").join(name);
    let key = path.to_str().unwrap().to_owned();
    let found = Found {
        path,
        key: key.clone(),
        folders: vec!["roms".into(), "gb".into()],
        file_size: 1000,
        mtime: 1,
        media: Vec::new(),
        is_dir: false,
    };
    let cat = crate::catalog();
    let analysis = Analysis {
        entry: Some("game.gb".into()),
        size,
        hashes: Some(RomHashes {
            full: Hashes { size, crc32, sha1 },
            headerless: None,
        }),
        rule: Rule::Identify {
            candidates: vec![cat.system("gb").unwrap()],
            pinned: true,
        },
        stem: "game".into(),
        region: None,
        zip_disks: false,
        needs_32x: false,
        unprobed: false,
    };
    let existing = load_existing(&lib.conn).unwrap();
    let mut names = NameIndex::default();
    store(
        cat,
        &lib.conn,
        &mut names,
        &found,
        &analysis,
        existing.get(&key),
    )
    .unwrap();
    load_twins(&lib.conn, &[key]).unwrap()[0].id
}

fn cover(lib: &mut Library, id: i64) {
    let state = CoverState::Cached {
        path: Path::new("gb").join("boxart").join("x.png"),
        source: "libretro".into(),
    };
    lib.set_cover(GameId(id), CoverKind::Boxart, &state)
        .unwrap();
}

fn has_cover(lib: &Library, id: i64) -> bool {
    lib.cover(GameId(id), CoverKind::Boxart).unwrap().is_some()
}

#[test]
fn the_cover_follows_crc_and_size_when_a_sha1_is_missing() {
    let other = Some([4; 20]);
    // (old, new) as (crc32, size, sha1), and whether the cover stays.
    let cases = [
        ((1, 10, None), (1, 10, None), true),
        ((1, 10, None), (2, 10, None), false),
        ((1, 10, None), (1, 11, None), false),
        ((1, 10, SHA1), (1, 10, None), true),
        ((1, 10, SHA1), (2, 10, None), false),
        ((1, 10, SHA1), (1, 11, None), false),
        ((1, 10, None), (1, 10, SHA1), true),
        ((1, 10, None), (2, 10, SHA1), false),
        // Two SHA1: they alone decide.
        ((1, 10, SHA1), (1, 10, SHA1), true),
        ((1, 10, SHA1), (1, 10, other), false),
    ];
    for (old, new, kept) in cases {
        let mut lib = Library::open_in_memory().unwrap();
        let id = put(&lib, "a.zip", old.0, old.1, old.2);
        cover(&mut lib, id);
        assert_eq!(put(&lib, "a.zip", new.0, new.1, new.2), id);
        assert_eq!(has_cover(&lib, id), kept, "{old:?} -> {new:?}");
    }
}

#[test]
fn a_moved_file_keeps_its_row_when_a_sha1_is_missing() {
    let cases = [
        ((1, 10, None), (1, 10, None), true),
        ((1, 10, SHA1), (1, 10, None), true),
        ((1, 10, None), (1, 10, SHA1), true),
        ((1, 10, None), (2, 10, None), false),
        ((1, 10, None), (1, 11, None), false),
        ((1, 10, SHA1), (2, 10, None), false),
        ((1, 10, SHA1), (1, 10, Some([4; 20])), false),
    ];
    for (old, new, moved) in cases {
        let mut lib = Library::open_in_memory().unwrap();
        let id = put(&lib, "old.zip", old.0, old.1, old.2);
        cover(&mut lib, id);
        put(&lib, "new.zip", new.0, new.1, new.2);
        let key = |name: &str| {
            let path = Path::new("roms").join("gb").join(name);
            path.to_str().unwrap().to_owned()
        };
        let gone = load_twins(&lib.conn, &[key("old.zip")]).unwrap();
        let fresh = load_twins(&lib.conn, &[key("new.zip")]).unwrap();
        let kept = merge_moved(&mut lib.conn, &gone, &fresh).unwrap();
        assert_eq!(kept.contains_key(&id), moved, "{old:?} -> {new:?}");
        assert!(has_cover(&lib, id));
    }
}
