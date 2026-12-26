// The mock core and the signals only exist on Unix.
#![cfg(unix)]
//! `emu-rust --rom Dune.7z` with the CD of a console inside (design v8.1 §9.3.7): extracted to the cache without a
//! question before the window opens, once. The runs end with or without a display: only what comes before is checked.

#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use mock_core::Variant;

const EXTRACTING: &str = "Extracting the CD to the cache";

struct Run {
    data: PathBuf,
    /// The mock core under the name of a core that plays the Mega CD.
    core: PathBuf,
    archive: PathBuf,
    _dir: test_dir::TestDir,
}

fn setup(track: &[u8]) -> Run {
    setup_for("genesis_plus_gx", track)
}

fn setup_for(name: &str, track: &[u8]) -> Run {
    let dir = test_dir::TestDir::new();
    let data = dir.path().join("data");
    let roms = dir.path().join("collection");
    fs::create_dir_all(&roms).unwrap();
    let core = dir
        .path()
        .join(format!("{name}_libretro{}", std::env::consts::DLL_SUFFIX));
    fs::copy(mock_core::build(Variant::Default), &core).unwrap();
    let archive = roms.join("Dune.7z");
    let sheet: &[u8] = b"FILE \"Dune.bin\" BINARY\r\n  TRACK 01 MODE1/2352\r\n";
    let bytes = sevenz::RawArchive::stored(&[("Dune.cue", sheet), ("Dune.bin", track)]).build();
    fs::write(&archive, bytes).unwrap();
    Run {
        data,
        core,
        archive,
        _dir: dir,
    }
}

impl Run {
    fn start(&self) -> Child {
        Command::new(env!("CARGO_BIN_EXE_emu-rust"))
            .env("RUST_LOG", "info")
            // No window on Linux, wherever the tests run.
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .arg("--core")
            .arg(&self.core)
            .arg("--rom")
            .arg(&self.archive)
            .arg("--data-dir")
            .arg(&self.data)
            .args(["--no-audio", "--no-gamepad", "--frames", "1"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("emu-rust")
    }

    /// Runs to its end; what it said.
    fn said(&self) -> String {
        let mut child = self.start();
        let mut err = child.stderr.take().unwrap();
        let reader = std::thread::spawn(move || {
            let mut said = Vec::new();
            let _ = err.read_to_end(&mut said);
            String::from_utf8_lossy(&said).into_owned()
        });
        wait(child);
        reader.join().unwrap()
    }

    /// Names of the files in the folder of the extracted CDs, without the manifests and the locks.
    fn cached(&self) -> Vec<String> {
        let mut names: Vec<String> = files(&self.data.join("cache").join("archived.discs"))
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .filter(|n| n != "manifest" && !n.ends_with(".lock"))
            .collect();
        names.sort();
        names
    }
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            out.push(path);
        }
    }
    out
}

fn wait(mut child: Child) -> std::process::ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if start.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            panic!("emu-rust did not exit");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_cd_is_extracted_once_with_its_size_and_progress() {
    let run = setup(&[7; 4704]);
    let first = run.said();
    assert!(first.contains(&format!("{EXTRACTING} (1 MB)")), "{first}");
    assert!(first.contains("Preparing the game: 100%"), "{first}");
    assert_eq!(run.cached(), ["Dune.bin", "Dune.cue"], "{first}");
    let second = run.said();
    assert!(!second.contains(EXTRACTING), "{second}");
    assert!(!second.contains("Preparing the game"), "{second}");
}

#[test]
fn ctrl_c_during_the_extraction_of_a_cd_leaves_no_incomplete_cd() {
    // Large enough for the signal to arrive before the end.
    let run = setup(&vec![7; 192 << 20]);
    let mut child = run.start();
    let mut err = child.stderr.take().unwrap();
    let mut seen = Vec::new();
    let mut byte = [0];
    while !String::from_utf8_lossy(&seen).contains("Preparing the game: ") {
        if err.read(&mut byte).unwrap() == 0 {
            let _ = child.kill();
            let _ = child.wait();
            panic!("no extraction: {}", String::from_utf8_lossy(&seen));
        }
        seen.push(byte[0]);
    }
    let signal = Command::new("kill")
        .arg("-INT")
        .arg(child.id().to_string())
        .status()
        .expect("kill");
    assert!(signal.success());
    let mut rest = String::new();
    let _ = err.read_to_string(&mut rest);
    assert_eq!(wait(child).code(), Some(130), "{rest}");
    assert!(!rest.contains("ERROR"), "not an error: {rest}");
    assert_eq!(run.cached(), Vec::<String>::new());
}

#[test]
fn a_32x_cd_is_extracted_for_another_core_than_picodrive_too() {
    let mut track = vec![0; 60 * 2048];
    track[..16].copy_from_slice(b"SEGADISCSYSTEM  ");
    let boot = b"32X Initial Program";
    track[45 * 2048..][..boot.len()].copy_from_slice(boot);
    for core in ["picodrive", "genesis_plus_gx"] {
        let run = setup_for(core, &track);
        let said = run.said();
        assert_eq!(run.cached(), ["Dune.bin", "Dune.cue"], "{said}");
        // Known before the window: kept when it does not open.
        let warnings = said.matches("This CD needs the 32X").count();
        assert_eq!(warnings, usize::from(core != "picodrive"), "{said}");
    }
}
