//! Games known by CRC32 + size only (ADR 0027, 8.1). No scanned format stores such a row yet: the SHA1 of a real
//! row is erased in the base, then everything goes through the public API.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use common::{noise, scan, write};
use emu_library::{
    CoverKind, CoverState, Dat, DatEntry, Game, GameId, HeaderRule, Identification, Library,
    TidyReason, TidyStatus, hash_reader,
};

struct Base {
    _tmp: tempfile::TempDir,
    db: PathBuf,
    roms: PathBuf,
    lib: Library,
}

impl Base {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let (db, roms) = (root.join("library.sqlite"), root.join("roms"));
        fs::create_dir(&roms).unwrap();
        let (lib, _) = Library::open(&db).unwrap();
        Base {
            _tmp: tmp,
            db,
            roms,
            lib,
        }
    }

    fn scan(&mut self) {
        scan(&mut self.lib, &self.roms);
    }

    fn sql(&self, sql: &str) {
        let conn = rusqlite::Connection::open(&self.db).unwrap();
        conn.execute_batch(sql).unwrap();
    }

    fn erase_sha1(&self) {
        self.sql("UPDATE game SET sha1 = NULL, sha1_nh = NULL");
    }

    fn game(&self, name: &str) -> Game {
        let games = self.lib.games().unwrap();
        games
            .into_iter()
            .find(|g| g.path.file_name().unwrap() == name)
            .unwrap_or_else(|| panic!("{name} not in library"))
    }

    fn found(&self, name: &str) -> (String, Identification) {
        let g = self.game(name);
        (g.title, g.identification)
    }

    fn cover(&mut self, id: GameId) {
        let state = CoverState::Cached {
            path: Path::new("gb").join("boxart").join("x.png"),
            source: "libretro".into(),
        };
        self.lib.set_cover(id, CoverKind::Boxart, &state).unwrap();
    }

    fn has_cover(&self, id: GameId) -> bool {
        self.lib.cover(id, CoverKind::Boxart).unwrap().is_some()
    }
}

fn set_mtime(path: &Path, secs: u64) {
    let f = fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

fn line(game: &str, data: &[u8], with_sha1: bool) -> DatEntry {
    let h = hash_reader(data, data.len() as u64, None, u64::MAX)
        .unwrap()
        .full;
    DatEntry {
        game: game.into(),
        rom_name: format!("{game}.rom"),
        size: h.size,
        crc32: h.crc32,
        sha1: h.sha1.filter(|_| with_sha1),
        serial: None,
        region: None,
    }
}

fn dat(entries: Vec<DatEntry>) -> Dat {
    Dat {
        name: "test".into(),
        version: None,
        entries,
    }
}

#[test]
fn a_dat_import_recognises_a_row_without_sha1_and_keeps_it() {
    let mut b = Base::new();
    let data = noise(4096, 1);
    write(&b.roms.join("misc").join("late.gb"), &data);
    b.scan();
    b.erase_sha1();
    assert_eq!(b.game("late.gb").sha1, None);

    let known = ("Late (World)".to_owned(), Identification::Crc32Size);
    let gbc = dat(vec![line("Late (World)", &data, true)]);
    b.lib.import_dat("gbc", &gbc, None).unwrap();
    assert_eq!(b.found("late.gb"), known);
    assert_eq!(b.game("late.gb").system, "gbc");

    b.lib.import_dat("gbc", &gbc, None).unwrap();
    assert_eq!(b.found("late.gb"), known);
    let gb = dat(vec![line("Other (World)", &noise(4096, 2), true)]);
    b.lib.import_dat("gb", &gb, None).unwrap();
    assert_eq!(b.found("late.gb"), known);
    assert_eq!(b.game("late.gb").system, "gbc");

    b.lib.import_dat("gbc", &dat(vec![]), None).unwrap();
    assert_eq!(b.game("late.gb").identification, Identification::Unknown);
}

#[test]
fn a_dat_import_recognises_the_headerless_hashes_without_sha1() {
    let mut b = Base::new();
    let (nes_body, snes_body) = (noise(8192, 1), noise(2048, 2));
    let mut nes = b"NES\x1A".to_vec();
    nes.extend_from_slice(&[0; 12]);
    nes.extend_from_slice(&nes_body);
    let mut snes = vec![0; 512];
    snes.extend_from_slice(&snes_body);
    let hashes = hash_reader(&nes[..], nes.len() as u64, Some(HeaderRule::INes), u64::MAX);
    assert!(hashes.unwrap().headerless.is_some());
    write(&b.roms.join("nes").join("a.nes"), &nes);
    write(&b.roms.join("snes").join("b.smc"), &snes);
    b.scan();
    b.erase_sha1();
    b.lib
        .import_dat("nes", &dat(vec![line("Body", &nes_body, true)]), None)
        .unwrap();
    b.lib
        .import_dat("snes", &dat(vec![line("Copier", &snes_body, true)]), None)
        .unwrap();
    assert_eq!(b.found("a.nes"), ("Body".into(), Identification::Crc32Size));
    assert_eq!(
        b.found("b.smc"),
        ("Copier".into(), Identification::Crc32Size)
    );
}

#[test]
fn a_dat_import_ignores_the_hashes_of_a_row_without_crc() {
    let mut b = Base::new();
    let data = noise(4096, 1);
    write(&b.roms.join("gb").join("old.gb"), &data);
    write(&b.roms.join("gb").join("Named (World).gb"), &noise(64, 2));
    b.scan();
    b.sql("UPDATE game SET crc32 = NULL");
    let entries = vec![
        line("Real (World)", &data, true),
        line("Named (World)", &noise(64, 3), true),
    ];
    b.lib.import_dat("gb", &dat(entries), None).unwrap();
    assert_eq!(b.found("old.gb"), ("old".into(), Identification::Unknown));
    assert_eq!(
        b.found("Named (World).gb"),
        ("Named (World)".into(), Identification::Name)
    );
}

#[test]
fn a_rescan_that_computes_the_missing_sha1_keeps_the_cover_of_the_same_content() {
    let mut b = Base::new();
    let same = b.roms.join("gb").join("same.gb");
    let changed = b.roms.join("gb").join("changed.gb");
    write(&same, &noise(512, 1));
    write(&changed, &noise(512, 2));
    b.scan();
    b.erase_sha1();
    let ids = [b.game("same.gb").id, b.game("changed.gb").id];
    for id in ids {
        b.cover(id);
    }
    write(&changed, &noise(512, 3));
    set_mtime(&same, 1_000_000);
    set_mtime(&changed, 1_000_000);
    b.scan();
    assert!(b.game("same.gb").sha1.is_some());
    assert_eq!(ids.map(|id| b.has_cover(id)), [true, false]);
}

#[test]
fn a_moved_file_without_stored_sha1_keeps_its_favourite_and_cover() {
    let mut b = Base::new();
    let old = b.roms.join("gb").join("old.gb");
    write(&old, &noise(512, 1));
    b.scan();
    b.erase_sha1();
    let id = b.game("old.gb").id;
    b.lib.set_favorite(id, true).unwrap();
    b.cover(id);
    fs::rename(&old, b.roms.join("gb").join("new.gb")).unwrap();
    b.scan();
    let new = b.game("new.gb");
    assert_eq!((new.id, new.favorite), (id, true));
    assert!(b.has_cover(id));
}

/// Never hashed: their cover stays whatever happens to the content, as before 8.1.
#[test]
fn discs_and_dos_games_keep_their_cover_when_their_content_changes() {
    let mut b = Base::new();
    let iso = b.roms.join("megacd").join("Disc.iso");
    let exe = b.roms.join("dos").join("Quest").join("GAME.EXE");
    write(&iso, &noise(4096, 1));
    write(&exe, b"MZ-one");
    b.scan();
    let ids = ["Disc.iso", "Quest"].map(|name| {
        let g = b.game(name);
        assert_eq!((g.crc32, g.sha1), (None, None), "{name}");
        g.id
    });
    for id in ids {
        b.cover(id);
    }

    write(&iso, &noise(6144, 2));
    set_mtime(&iso, 1_000_000);
    write(&exe, b"MZ-another-content");
    set_mtime(&exe, 1_000_000);
    write(&exe.with_file_name("SETUP.EXE"), b"MZ-setup");
    b.scan();
    assert_eq!(b.game("Disc.iso").size, 6144);
    assert_eq!(["Disc.iso", "Quest"].map(|n| b.game(n).id), ids);
    assert_eq!(ids.map(|id| b.has_cover(id)), [true, true]);

    // Moved: same name, size and mtime.
    let moved = b.roms.join("megacd").join("sub").join("Disc.iso");
    fs::create_dir(moved.parent().unwrap()).unwrap();
    fs::rename(&iso, &moved).unwrap();
    b.scan();
    assert_eq!(b.game("Disc.iso").path, moved);
    assert_eq!(b.game("Disc.iso").id, ids[0]);
    assert!(b.has_cover(ids[0]));
}

#[test]
fn a_crc_and_size_match_is_sure_for_the_tidy() {
    let fx = common::Fx::new();
    let data = noise(2048, 1);
    write(&fx.roms.join("mystery.gb"), &data);
    let mut lib = Library::open_in_memory().unwrap();
    let before = fx.plan(&lib);
    assert_ne!(
        common::unit(&before, "mystery").status,
        TidyStatus::Sure(TidyReason::DatHash)
    );
    let gbc = dat(vec![line("Known (World)", &data, false)]);
    lib.import_dat("gbc", &gbc, None).unwrap();
    let plan = fx.plan(&lib);
    let unit = common::unit(&plan, "mystery.gb");
    assert_eq!(unit.status, TidyStatus::Sure(TidyReason::DatHash));
    assert_eq!(unit.system.as_deref(), Some("gbc"));
}
