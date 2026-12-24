//! Real archives made by 7-Zip (24.08 and 26.06), through the public scan (ADR 0027): a game in one of them is listed
//! and named by a DAT, from the CRC32 and size of the header. One library per archive.
//!
//! `EMU_7Z_DIR=<archives> EMU_7Z_DATA=<their sources> cargo test --release -p emu-library --test real_7z --
//! --ignored --nocapture`
//!
//! Both folders are only read. Synthetic contents only, never a ROM.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Base, never};
use emu_library::{Dat, DatEntry, ScanOptions, hash_reader};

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
    let mut archives: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "7z"))
        .collect();
    archives.sort();
    assert!(!archives.is_empty());
    let mut failures = Vec::new();
    for archive in &archives {
        let name = archive.file_name().unwrap().to_string_lossy().into_owned();
        // What the DAT lists, after the kind in the name of the archive.
        let listed = match name.split('-').nth(1).unwrap_or_default() {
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
        let errors: Vec<_> = report.errors.iter().map(|(_, message)| message).collect();
        println!("{name}: games {seen:?}, errors {errors:?}");
        if let Some((system, _)) = listed {
            let right = matches!(
                &games[..],
                [g] if g.system == system && g.title.starts_with("Known") && g.crc32 == crc
            );
            if !right || !errors.is_empty() {
                failures.push(format!("{name}: {seen:?} {errors:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
