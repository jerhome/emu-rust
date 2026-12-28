//! A game of several floppies out of a `.zip`, loaded as the application loads it for an Apple II, with a core that
//! reads paths as applewin does (`apple_like_core/core.rs`). Runs on every system: under Windows, the list and the
//! disks must reach the core with `/`.

#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use emu_runtime::{
    AddedRules, ContentSpec, Emulator, EmulatorOptions, MediaPolicy, MediaRules, MediaSet,
    NullInput, NullSink, delete_work_folder,
};
use test_dir::TestDir;

const GAME: &str = "Game (1989)[cr X]";

fn disk_name(number: u32) -> String {
    format!("Game (1989)(Disk {number} of 3)[cr X].dsk")
}

/// The target of this test binary: `rustc` alone would build for the host (macOS builds x86_64 on arm64).
fn target() -> String {
    let arch = std::env::consts::ARCH;
    if cfg!(all(windows, target_env = "msvc")) {
        format!("{arch}-pc-windows-msvc")
    } else if cfg!(windows) {
        format!("{arch}-pc-windows-gnu")
    } else if cfg!(target_os = "macos") {
        format!("{arch}-apple-darwin")
    } else {
        format!("{arch}-unknown-linux-gnu")
    }
}

fn build_core(out_dir: &Path) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("apple_like_core")
        .join("core.rs");
    // Under its name in the application: the runtime gives this core its paths as it needs them.
    let out = out_dir.join(format!("applewin_libretro{}", std::env::consts::DLL_SUFFIX));
    let compiler = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_owned());
    let done = Command::new(compiler)
        .args([
            "--edition",
            "2024",
            "--crate-type",
            "cdylib",
            "--crate-name",
            "apple_like",
        ])
        .args(["-C", "panic=abort", "--target", &target(), "-o"])
        .arg(&out)
        .arg(source)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    out
}

fn zip_of_disks() -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for number in 1..=3 {
        writer
            .start_file(disk_name(number), zip::write::SimpleFileOptions::default())
            .unwrap();
        writer
            .write_all(format!("original {number}").as_bytes())
            .unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// Every file under `dir`.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found
}

fn read(path: &Path) -> String {
    String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned()
}

#[test]
fn an_apple_ii_game_of_three_floppies_in_a_zip_is_played_and_saved() {
    let dir = TestDir::new();
    // Under Windows, the canonical form is `\\?\C:\...`, which the folders of the application never are.
    let base = if cfg!(windows) {
        dir.uncanonical_path()
    } else {
        dir.path()
    };
    let root = base.join("my games");
    fs::create_dir_all(&root).unwrap();
    let core = build_core(&root);
    let zip = root.join(format!("{GAME}.zip"));
    fs::write(&zip, zip_of_disks()).unwrap();
    let saves = root.join("saves");

    let play = || {
        let options = EmulatorOptions {
            system_dir: root.join("system"),
            save_dir: saves.clone(),
            state_dir: root.join("states"),
            assets_dir: root.join("assets"),
            cache_dir: root.join("cache"),
            ..EmulatorOptions::default()
        };
        let rules = MediaRules {
            added: Some(AddedRules {
                extensions: vec!["dsk".into()],
                disk_images: vec!["dsk".into()],
            }),
            ..MediaRules::new(MediaPolicy::WorkingCopy)
        };
        let set = MediaSet {
            name: GAME.into(),
            images: vec![zip.clone()],
            playlist: None,
            launch: None,
        };
        Emulator::load_content(&core, ContentSpec::Media { set, rules }, options)
            .expect("the core refuses the list of disks")
    };
    let core_saves = saves.join("applewin");
    let work = core_saves.join(format!("{GAME}.disks"));
    // The copies the core made, in its save folder.
    let own = || -> Vec<String> {
        let mut found: Vec<String> = fs::read_dir(&core_saves)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension() == Some("dsk".as_ref()))
            .map(|p| read(&p))
            .collect();
        found.sort();
        found
    };
    let copies = || [1, 2, 3].map(|n| read(&work.join(disk_name(n))));

    let mut emu = play();
    emu.run_frame(&mut NullInput, &mut NullSink).unwrap();
    emu.set_option("applewin_disk_control_drive", "Drive 2")
        .unwrap();
    let mut disks = emu.disks().unwrap();
    assert_eq!(disks.slots().len(), 3);
    disks.insert(2).unwrap();
    assert_eq!(disks.current(), Some(2));
    emu.run_frame(&mut NullInput, &mut NullSink).unwrap();
    assert_eq!(own(), ["Sriginal 1", "Sriginal 3"]);
    drop(emu);
    let saved = ["Sriginal 1", "original 2", "Sriginal 3"];
    assert_eq!(copies(), saved);

    // Started again: the core is given what was saved, before it writes anything.
    let emu = play();
    assert_eq!(own(), ["Sriginal 1"]);
    drop(emu);
    assert_eq!(copies(), saved);
    assert_eq!(fs::read(&zip).unwrap(), zip_of_disks());

    assert!(delete_work_folder(&core_saves, &work, &[]).unwrap());
    let left: Vec<PathBuf> = files(&saves)
        .into_iter()
        .filter(|p| read(p).starts_with("Sriginal"))
        .collect();
    assert!(left.is_empty(), "the save is still there: {left:?}");
    let emu = play();
    assert_eq!(own(), ["original 1"]);
    drop(emu);
}
