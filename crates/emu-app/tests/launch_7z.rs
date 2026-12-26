// The mock core and the signals only exist on Unix.
#![cfg(unix)]
//! `emu-rust --rom Game.7z` for real (ADR 0027, design v8.1 §3.1): the cartridge is extracted before the window opens,
//! an archive that cannot be read is explained, and a stop during the extraction is not a crash of the game.

#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use mock_core::Variant;

struct Run {
    data: PathBuf,
    /// Temporary folder of the process.
    temp: PathBuf,
    _dir: test_dir::TestDir,
    archive: PathBuf,
}

/// `Game.7z` with these bytes, and the `.info` of the mock core.
fn setup(archive: &[u8]) -> Run {
    let dir = test_dir::TestDir::new();
    let data = dir.path().join("data");
    let temp = dir.path().join("temp");
    let roms = dir.path().join("collection");
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let info = data.join("cores").join(platform).join("info");
    for d in [&temp, &roms, &info] {
        fs::create_dir_all(d).unwrap();
    }
    let core = mock_core::build(Variant::Default);
    let stem = core.file_stem().unwrap().to_str().unwrap();
    fs::write(
        info.join(format!("{stem}_libretro.info")),
        "display_name = \"Mock\"\nsupported_extensions = \"bin|md|mock\"\n",
    )
    .unwrap();
    let path = roms.join("Game.7z");
    fs::write(&path, archive).unwrap();
    Run {
        data,
        temp,
        archive: path,
        _dir: dir,
    }
}

impl Run {
    fn command(&self, rom: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_emu-rust"));
        command
            .env("RUST_LOG", "info")
            .env("TMPDIR", &self.temp)
            .arg("--core")
            .arg(mock_core::build(Variant::Default))
            .arg("--rom")
            .arg(rom)
            .arg("--data-dir")
            .arg(&self.data)
            .args(["--no-audio", "--no-gamepad"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        command
    }

    /// Starts the game and returns once its extraction reports a percentage.
    fn extracting(&self) -> (Child, BufReader<std::process::ChildStderr>) {
        let mut child = self.command(&self.archive).spawn().expect("emu-rust");
        let mut err = BufReader::new(child.stderr.take().unwrap());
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
        (child, err)
    }

    fn markers(&self) -> usize {
        files(&self.data.join("cache"))
            .iter()
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("launch-")
            })
            .count()
    }

    /// Games extracted under the temporary folder or the data.
    fn extracted(&self) -> Vec<PathBuf> {
        let mut all = files(&self.temp);
        all.extend(files(&self.data));
        all.retain(|p| p.extension().is_some_and(|e| e == "md"));
        all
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

fn signal(child: &Child, name: &str) {
    let status = Command::new("kill")
        .arg(format!("-{name}"))
        .arg(child.id().to_string())
        .status()
        .expect("kill");
    assert!(status.success());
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

/// Large enough for a signal to arrive before the end.
fn large() -> Vec<u8> {
    sevenz::RawArchive::stored(&[("Game.md", &vec![7; 192 << 20])]).build()
}

/// No display here: these runs end before a window.
#[test]
fn an_unreadable_archive_is_explained_with_an_error_code() {
    let run = setup(&sevenz::wrong_crc("Game.md", b"mock cartridge").build());
    let out = run.command(&run.archive).output().expect("emu-rust");
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    // The cause is in English whatever the language: only the space before the colon may change.
    let said = err.lines().find_map(|line| {
        line.split_once("Game.7z")?
            .1
            .strip_suffix("damaged archive")
    });
    assert_eq!(said.map(str::trim), Some(":"), "{err}");
    let folder = run.archive.parent().unwrap().display().to_string();
    assert!(!err.contains(&folder), "full path shown: {err}");
    assert_eq!(run.markers(), 0);
    assert_eq!(run.extracted(), Vec::<PathBuf>::new());
}

#[test]
fn ctrl_c_during_the_extraction_leaves_nothing() {
    let run = setup(&large());
    let (child, mut err) = run.extracting();
    signal(&child, "INT");
    let mut rest = String::new();
    let _ = err.read_to_string(&mut rest);
    let status = wait(child);
    assert_eq!(status.code(), Some(130), "{rest}");
    assert!(!rest.contains("ERROR"), "not an error: {rest}");
    assert_eq!(run.extracted(), Vec::<PathBuf>::new());
    assert_eq!(run.markers(), 0);
}

#[test]
fn a_kill_during_the_extraction_is_not_reported_as_a_crash() {
    let run = setup(&large());
    let (mut child, _err) = run.extracting();
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(run.markers(), 0, "the witness comes after the extraction");
    // The next start says nothing of it.
    let out = run
        .command(&run.archive.with_file_name("missing.md"))
        .output()
        .expect("emu-rust");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("session stopped during"), "{err}");
}

#[test]
#[ignore = "needs a display (xvfb-run -a), libXtst and python3"]
fn a_cartridge_plays_from_its_7z_and_saves_under_the_name_of_the_archive() {
    let run = setup(&sevenz::write(
        sevenz::Method::Lzma2,
        true,
        &[("Game.md", b"mock cartridge")],
        &[],
    ));
    let child = run
        .command(&run.archive)
        .env_remove("WAYLAND_DISPLAY")
        .env("LIBGL_ALWAYS_SOFTWARE", "1")
        .spawn()
        .expect("emu-rust");
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(run.extracted().len(), 1, "extracted while it plays");
    // The mock core writes to its SRAM while Start (Enter) is held.
    let injected = Command::new("python3")
        .arg("-I")
        .arg(
            mock_core::workspace_root()
                .join("tests")
                .join("tools")
                .join("xinject.py"),
        )
        .arg(std::env::var("DISPLAY").expect("a display"))
        .args(["focus", "down", "Return", "sleep", "0.5", "up", "Return"])
        .status()
        .expect("python3");
    assert!(injected.success(), "xinject failed");
    signal(&child, "TERM");
    let out = child.wait_with_output().expect("emu-rust");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{err}");
    let saves: Vec<_> = files(&run.data.join("saves"))
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "srm"))
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(saves, ["Game.srm"], "{err}");
    assert_eq!(run.extracted(), Vec::<PathBuf>::new(), "removed at the end");
    assert_eq!(run.markers(), 0);
}
