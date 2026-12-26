//! Real archives made by 7-Zip (24.08 and 26.06), through the public scan (ADR 0027): a game in one of them is listed
//! and named by a DAT, from the CRC32 and size of the header. One library per archive.
//!
//! `EMU_7Z_DIR=<archives> EMU_7Z_DATA=<their sources> cargo test --release -p emu-library --test real_7z --
//! --ignored --nocapture`
//!
//! Both folders are only read. Synthetic contents only, never a ROM.
//!
//! The kind of an archive is the second word of its name (`new-cart-mx9.7z`) and says what the scan must answer. Fails
//! if the folder lacks what the ticket asks for: see `tests/support/real_7z.rs`.

mod common;
#[path = "../../../tests/support/real_7z.rs"]
mod real_7z;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Base, never};
use emu_library::{Dat, DatEntry, Identification, ScanOptions, hash_reader};

fn folder(variable: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} is not set")))
}

fn import(base: &mut Base, system: &str, source: &Path) -> u32 {
    let data = fs::read(source).unwrap();
    let h = hash_reader(&data[..], data.len() as u64, None, u64::MAX)
        .unwrap()
        .full;
    let dat = Dat {
        name: "test".into(),
        version: None,
        entries: vec![DatEntry {
            game: "Known (World)".into(),
            rom_name: "Known (World).rom".into(),
            size: h.size,
            crc32: h.crc32,
            sha1: h.sha1,
            serial: None,
            region: None,
        }],
    };
    base.lib.import_dat(system, &dat, None).unwrap();
    h.crc32
}

#[test]
#[ignore = "needs real archives and their sources (EMU_7Z_DIR, EMU_7Z_DATA)"]
fn real_archives_are_recognised_by_the_scan() {
    let (dir, data) = (folder("EMU_7Z_DIR"), folder("EMU_7Z_DATA"));
    let archives = real_7z::archives(&dir);
    let mut failures = Vec::new();
    for archive in &archives {
        let name = archive.file_name().unwrap().to_string_lossy().into_owned();
        let kind = name.split('-').nth(1).unwrap_or_default();
        // What the DAT lists.
        let listed = match kind {
            "cart" => Some(("megadrive", "cart.md")),
            "big256" => Some(("megadrive", "big256.md")),
            "disks" => Some(("amiga", "Game (Disk 1 of 3).adf")),
            _ => None,
        };
        let mut base = Base::in_memory();
        fs::copy(archive, base.roms.join(&name)).unwrap();
        let crc = listed.map(|(system, file)| import(&mut base, system, &data.join(file)));
        let options = ScanOptions {
            roots: vec![base.roms.clone()],
            ..ScanOptions::default()
        };
        let report = base.lib.scan(&options, &never(), &mut |_| {}).unwrap();
        let games = base.lib.games().unwrap();
        let seen: Vec<_> = games
            .iter()
            .map(|g| {
                format!(
                    "{} / {} / {:?} / {:?}",
                    g.system, g.title, g.entry, g.identification
                )
            })
            .collect();
        let errors: Vec<&str> = report.errors.iter().map(|(_, m)| m.as_str()).collect();
        println!("{name}: games {seen:?}, errors {errors:?}");
        let right = match (kind, &games[..], &errors[..]) {
            ("cart" | "big256" | "disks", [g], []) => listed.is_some_and(|(system, _)| {
                g.system == system && g.title.starts_with("Known") && g.crc32 == crc
            }),
            // A program alone: a DOS game, named after the archive, never decoded.
            ("exe" | "bigexe", [g], []) => {
                g.system == "dos"
                    && Some(g.title.as_str()) == name.strip_suffix(".7z")
                    && g.entry.is_none()
                    && g.identification == Identification::Unknown
            }
            // 4000 files of an extension no system has.
            ("many", [], [message]) => *message == "no game recognized in the archive",
            // Over the bound of 4096 entries, as for a `.zip`.
            ("dos60k", [], [message]) => *message == "unreadable archive: too many entries (60241)",
            _ => false,
        };
        if !right {
            failures.push(format!("{name}: {seen:?} {errors:?}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
