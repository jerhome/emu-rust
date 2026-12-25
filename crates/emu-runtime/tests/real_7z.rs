//! Real archives made by 7-Zip (24.08 and 26.06), through the public preparation of a launch (ADR 0027): every entry
//! of every archive comes out byte for byte, as a DOS copy, as a cartridge and as working copies of disks.
//!
//! `EMU_7Z_DIR=<archives> EMU_7Z_DATA=<their sources> cargo test --release -p emu-runtime --test real_7z --
//! --ignored --nocapture`
//!
//! `EMU_7Z_DATA` is the folder the archives were made from: an entry `a/b` is compared with `<folder>/a/b`.
//! Both folders are only read. Synthetic contents only, never a ROM. An archive is treated after its entries: one
//! `.md`, `.exe` or `.bin` file is also a cartridge, `.adf` files are also floppies.
//!
//! Fails if the folder lacks what the ticket asks for: see `tests/support/real_7z.rs`.

// `EnvGuard` calls `std::env::set_var`, which is `unsafe` (edition 2024).
#![allow(unsafe_code)]

#[path = "../../../tests/support/env_guard.rs"]
mod env_guard;
#[path = "../../../tests/support/real_7z.rs"]
mod real_7z;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use emu_runtime::{
    ContentSpec, GameIdentity, MediaPolicy, MediaRules, MediaSet, PrepareOptions, PreparedLaunch,
    RuntimeError, UnprotectedCopy, prepare_launch, zip_copy_path,
};
use env_guard::EnvGuard;
use test_dir::{TestDir, tmp_vars};

const CORE: &str = "real_7z_core";

fn folder(variable: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} is not set")))
}

/// `name` as written in an archive (`/` between folders), under `data`.
fn source(data: &Path, name: &str) -> PathBuf {
    name.split('/').fold(data.to_path_buf(), |p, c| p.join(c))
}

/// Cartridges and floppies keep the file name only, not the folders of the archive.
fn file_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

fn content_dirs(tmp: &Path) -> Vec<PathBuf> {
    fs::read_dir(tmp)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name();
            name.to_string_lossy().starts_with("emu-rust-content-")
        })
        .map(|e| e.path())
        .collect()
}

fn prepare(
    root: &Path,
    spec: ContentSpec,
    extensions: &[&str],
) -> Result<PreparedLaunch, RuntimeError> {
    let options = PrepareOptions {
        save_dir: root.join("saves"),
        cache_dir: root.join("cache"),
        state_dir: root.join("states"),
        archive_cache_bytes: u64::MAX,
        unprotected: UnprotectedCopy::Refuse,
        decode_gate: Arc::new(Mutex::new(())),
    };
    let identity = GameIdentity::legacy("Game", &options.save_dir.join(CORE));
    let extensions: Vec<String> = extensions.iter().map(|e| (*e).to_owned()).collect();
    prepare_launch(
        CORE,
        spec,
        &identity,
        &extensions,
        &options,
        &mut |_| {},
        &AtomicBool::new(false),
    )
}

/// Whole conversion, then every file of the stored copy against its source.
fn as_dos(archive: &Path, data: &Path) -> Result<Vec<String>, String> {
    let root = TestDir::new();
    let spec = ContentSpec::ZipCopy {
        archive: archive.to_path_buf(),
    };
    let prepared = prepare(root.path(), spec, &["zip", "exe", "com", "bat"])
        .map_err(|e| format!("DOS copy: {e}"))?;
    let copy = zip_copy_path(&root.path().join("cache").join(CORE), "Game");
    let file = fs::File::open(&copy).map_err(|e| format!("DOS copy: {e}"))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("DOS copy: {e}"))?;
    let mut names = Vec::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map_err(|e| e.to_string())?.into_owned();
        let mut read = Vec::new();
        entry.read_to_end(&mut read).map_err(|e| e.to_string())?;
        let expected = fs::read(source(data, &name)).map_err(|e| format!("source {name}: {e}"))?;
        if read != expected {
            return Err(format!("DOS copy, {name}: differs from its source"));
        }
        names.push(name);
    }
    drop(prepared);
    Ok(names)
}

/// `tmp`: the temporary directory of the process, private to this test.
fn as_cartridge(archive: &Path, data: &Path, tmp: &Path, name: &str) -> Result<(), String> {
    let root = TestDir::new();
    let spec = ContentSpec::File(archive.to_path_buf());
    let prepared =
        prepare(root.path(), spec, &["md", "exe", "bin"]).map_err(|e| format!("cartridge: {e}"))?;
    let new = content_dirs(tmp);
    let [dir] = &new[..] else {
        return Err(format!("cartridge: {} folders", new.len()));
    };
    let read = fs::read(dir.join(file_name(name))).map_err(|e| format!("cartridge: {e}"))?;
    if read != fs::read(source(data, name)).map_err(|e| e.to_string())? {
        return Err("cartridge: differs from its source".into());
    }
    drop(prepared);
    if dir.exists() {
        return Err("cartridge: temporary folder left".into());
    }
    Ok(())
}

/// Extracted, written on, then prepared again: the write is still there.
fn as_floppies(archive: &Path, data: &Path, names: &[String]) -> Result<(), String> {
    let root = TestDir::new();
    let spec = ContentSpec::Media {
        set: MediaSet {
            name: "Game".into(),
            images: vec![archive.to_path_buf()],
            playlist: None,
            launch: None,
        },
        rules: MediaRules::new(MediaPolicy::WorkingCopy),
    };
    let run = |spec| prepare(root.path(), spec, &["adf", "m3u"]).map_err(|e| format!("disks: {e}"));
    let prepared = run(spec.clone())?;
    let work = root.path().join("saves").join(CORE).join("Game.disks");
    for name in names {
        let read =
            fs::read(work.join(file_name(name))).map_err(|e| format!("disks, {name}: {e}"))?;
        if read != fs::read(source(data, name)).map_err(|e| e.to_string())? {
            return Err(format!("disks, {name}: differs from its source"));
        }
    }
    drop(prepared);
    let written = work.join(file_name(&names[0]));
    fs::write(&written, b"SAVED").map_err(|e| e.to_string())?;
    drop(run(spec)?);
    if fs::read(&written).map_err(|e| e.to_string())? != b"SAVED" {
        return Err("disks: the write was lost at the second launch".into());
    }
    Ok(())
}

#[test]
#[ignore = "needs real archives and their sources (EMU_7Z_DIR, EMU_7Z_DATA)"]
fn real_archives_are_extracted_byte_for_byte() {
    let (dir, data) = (folder("EMU_7Z_DIR"), folder("EMU_7Z_DATA"));
    let archives = real_7z::archives(&dir);
    // Locals drop in reverse order: the environment is restored before the folder goes.
    let private = TestDir::new();
    let tmp = private.private_tmp();
    let _env = EnvGuard::set(&tmp_vars(&tmp));
    let mut failures = Vec::new();
    for archive in &archives {
        let name = archive.file_name().unwrap().to_string_lossy().into_owned();
        let start = Instant::now();
        let mut done = Vec::new();
        let result = as_dos(archive, &data).and_then(|names| {
            done.push(format!("DOS copy of {} files", names.len()));
            if let [one] = &names[..]
                && [".md", ".exe", ".bin"].iter().any(|e| one.ends_with(e))
            {
                as_cartridge(archive, &data, &tmp, one)?;
                done.push("cartridge".into());
            }
            if names.iter().all(|n| n.ends_with(".adf")) {
                as_floppies(archive, &data, &names)?;
                done.push("floppies, written then launched again".into());
            }
            Ok(())
        });
        match result {
            Ok(()) => println!("OK {name}: {} ({:?})", done.join(", "), start.elapsed()),
            Err(e) => {
                println!("FAILED {name}: {e}");
                failures.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    println!("{} archives", archives.len());
}
