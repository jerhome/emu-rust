//! `.7z` archives from the scan to the screen (ADR 0027, design 8.1 §2): the games are listed, and what cannot be read
//! says why, in the words of the scan, copyable and without any full path.

#[path = "../../../tests/support/sevenz.rs"]
#[allow(dead_code)]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::time::Duration;

use egui::Key;
use emu_ui::test_support::LibraryHarness;
use emu_ui::{Config, DataDirs};
use sevenz::{Method, RawArchive};
use test_dir::TestDir;

// `sevenz.rs` calls `crc32fast::hash`: this file stands in for that crate, which emu-ui does not depend on.
extern crate self as crc32fast;

/// CRC-32 (IEEE), as `crc32fast::hash`.
pub fn hash(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ (0xEDB8_8320 * (crc & 1))
        })
    })
}

const SCAN_TIME: Duration = Duration::from_secs(60);
const ZIPPED_DISC: &str =
    "Les CD ne se lisent pas dans un zip : décompressez-le ou convertissez-le en CHD.";

#[test]
fn the_games_are_listed_and_the_refusals_explained() {
    let tmp = TestDir::new();
    let dirs = DataDirs::under(&tmp.path().join("data"));
    dirs.create_all().unwrap();
    // One folder of the data, one outside it.
    let inside = dirs.root.join("roms");
    let outside = tmp.path().join("collection");
    let sub = outside.join("sub");
    fs::create_dir_all(&inside).unwrap();
    fs::create_dir_all(&sub).unwrap();

    let rom = &[7u8; 3000][..];
    let good = sevenz::write(Method::Lzma2, true, &[("Good Game.md", rom)], &[]);
    fs::write(inside.join("Good Game.7z"), &good).unwrap();
    let refused = [
        (
            "data.7z",
            sevenz::encrypted_data("a.md", rom).build(),
            "archive chiffrée : emu-rust n'ouvre pas les archives à mot de passe",
        ),
        (
            "names.7z",
            sevenz::encrypted_header("a.md", rom).build(),
            "archive chiffrée : emu-rust n'ouvre pas les archives à mot de passe",
        ),
        (
            "zstd.7z",
            sevenz::zstd_method("a.md", rom).build(),
            "compression non prise en charge : ZSTD",
        ),
        (
            "memory.7z",
            sevenz::declared_dictionary("a.md", rom, sevenz::LZMA2_384_MIB).build(),
            "archive trop gourmande en mémoire : plus de 256 Mio pour la décompresser",
        ),
        (
            "damaged.7z",
            sevenz::truncated(&good, good.len() / 2),
            "archive abîmée",
        ),
        (
            "disc.7z",
            RawArchive::stored(&[("Dune.cue", b"FILE"), ("Dune.bin", rom)]).build(),
            ZIPPED_DISC,
        ),
    ];
    for (name, bytes, _) in &refused {
        fs::write(sub.join(name), bytes).unwrap();
    }
    fs::write(sub.join("broken.zip"), b"not a zip").unwrap();
    fs::write(inside.join("inside.7z"), b"7z not really").unwrap();

    let mut config = Config::default();
    config.library.roots = vec![outside.clone()];
    let mut h = LibraryHarness::open(dirs, config);
    h.scan(SCAN_TIME);
    assert_eq!(h.games(), ["Good Game"]);
    let shown = h.drawn().join("\n");
    assert!(shown.contains("8 fichiers illisibles"), "{shown}");
    assert!(shown.contains("Voir les fichiers non lus"), "{shown}");

    h.open_scan_errors();
    let text = h.drawn().join("\n");
    for (name, _, reason) in &refused {
        let line = format!("sub/{name} : {reason}");
        assert!(text.contains(&line), "{line}\n--\n{text}");
    }
    assert!(text.contains("roms/inside.7z : archive abîmée"), "{text}");
    assert!(
        text.contains("sub/broken.zip : archive illisible"),
        "{text}"
    );

    // « OK » has the focus, « Copier » comes next.
    h.key(Key::Tab);
    h.key(Key::Enter);
    let copied = h.copied().expect("copied").to_owned();
    assert_eq!(copied.lines().count(), refused.len() + 2, "{copied}");
    for line in copied.lines() {
        assert!(text.contains(line), "copied but not shown: {line}");
    }
    let root = tmp.path().display().to_string();
    assert!(!text.contains(&root) && !copied.contains(&root), "{copied}");
    h.key(Key::Escape);
    assert!(!h.drawn().join("\n").contains("archive abîmée"));

    // A scan that reads everything takes the list away.
    fs::remove_dir_all(&sub).unwrap();
    fs::remove_file(tmp.path().join("data").join("roms").join("inside.7z")).unwrap();
    h.scan(SCAN_TIME);
    let shown = h.drawn().join("\n");
    assert!(!shown.contains("Voir les fichiers non lus"), "{shown}");
}
