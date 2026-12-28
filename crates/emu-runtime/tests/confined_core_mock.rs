// The mock core only builds on Unix.
#![cfg(unix)]
// `EnvGuard` calls `std::env::set_var`, which is `unsafe` (edition 2024).
#![allow(unsafe_code)]
//! A core that gets the VFS and plays a working copy (design v8.6-clavier-souris §8.2). minivmac opens its disk twice
//! and lists the home folder: `MOCK_TWO_DRIVES` does the same.

#[path = "../../../tests/support/env_guard.rs"]
mod env_guard;
#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use emu_runtime::{
    AddedRules, ContentSpec, Emulator, EmulatorOptions, MediaPolicy, MediaRules, MediaSet,
    MultiDisc, NullInput, NullSink,
};
use env_guard::EnvGuard;
use mock_core::Variant;
use test_dir::{TestDir, tmp_vars};

/// One libretro core per process (ADR 0008), and the environment is shared: tests must not overlap.
static LOCK: Mutex<()> = Mutex::new(());

const DISK: &[u8] = b"a disk of the player";
const OTHER: &[u8] = b"another file of the player";

struct Bench {
    // Fields drop in this order: the environment is restored before the folder goes and the lock is released.
    _env: EnvGuard,
    root: TestDir,
    core: PathBuf,
    disk: PathBuf,
    _lock: MutexGuard<'static, ()>,
}

impl Bench {
    /// The disk of the player is in their home folder, next to `Other.img`. `outside`: the core also tries that file.
    fn new(outside: Option<&str>) -> Self {
        let lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let core = mock_core::build(Variant::NeedFullpath);
        let root = TestDir::new();
        let home = root.path().join("home");
        fs::create_dir(&home).unwrap();
        let disk = home.join("Game.img");
        fs::write(&disk, DISK).unwrap();
        fs::write(home.join("Other.img"), OTHER).unwrap();
        let system = root.path().join("data").join("system");
        fs::create_dir_all(&system).unwrap();
        fs::write(system.join("mock.rom"), b"rom").unwrap();
        std::os::unix::fs::symlink(home.join("Other.img"), system.join("link.rom")).unwrap();
        let tmp = root.private_tmp();
        let mut vars = tmp_vars(&tmp);
        vars.extend([
            ("HOME", home.to_str().unwrap()),
            ("MOCK_EXTENSIONS", "img"),
            ("MOCK_TWO_DRIVES", "1"),
        ]);
        let outside = outside.map(|name| home.join(name));
        if let Some(outside) = &outside {
            vars.push(("MOCK_VFS_OUTSIDE", outside.to_str().unwrap()));
        }
        let env = EnvGuard::set(&vars);
        Self {
            _env: env,
            root,
            core,
            disk,
            _lock: lock,
        }
    }

    fn options(&self, private_content: bool) -> EmulatorOptions {
        let data = self.root.path().join("data");
        EmulatorOptions {
            system_dir: data.join("system"),
            save_dir: data.join("saves"),
            cache_dir: data.join("cache"),
            state_dir: data.join("states"),
            assets_dir: data.join("assets"),
            provide_vfs: true,
            private_content,
            ..EmulatorOptions::default()
        }
    }

    fn saves(&self) -> PathBuf {
        let id = emu_runtime::core_id_from_path(&self.core);
        self.options(false).save_dir.join(id)
    }

    fn copy(&self) -> PathBuf {
        self.saves().join("Game.disks").join("Game.img")
    }

    fn load_file(&self, private_content: bool) -> Emulator {
        let spec = ContentSpec::File(self.disk.clone());
        Emulator::load_content(&self.core, spec, self.options(private_content)).unwrap()
    }

    fn load_computer(&self) -> Emulator {
        let set = MediaSet {
            name: "Game".into(),
            images: vec![self.disk.clone()],
            playlist: None,
            launch: None,
        };
        let rules = MediaRules {
            multi_disc: MultiDisc::One { index: 0 },
            added: Some(AddedRules {
                extensions: vec!["img".into()],
                disk_images: vec!["img".into()],
            }),
            ..MediaRules::new(MediaPolicy::WorkingCopy)
        };
        let spec = ContentSpec::Media { set, rules };
        Emulator::load_content(&self.core, spec, self.options(true)).unwrap()
    }

    /// Plays, ends the session and returns what the core noted.
    fn play(&self, mut emu: Emulator) -> String {
        for _ in 0..5 {
            emu.run_frame(&mut NullInput, &mut NullSink).unwrap();
        }
        drop(emu);
        fs::read_to_string(self.saves().join("mock-drives.txt")).unwrap()
    }
}

/// `DISK` after the drives of `letters` wrote on it.
fn marked(letters: &[u8]) -> Vec<u8> {
    [letters, &DISK[letters.len()..]].concat()
}

fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap()
}

#[test]
fn an_added_computer_has_its_disk_in_one_drive_and_sees_no_home_folder() {
    let bench = Bench::new(None);
    // The core never closes its files: the second session must get the disk all the same.
    for session in 1..=2 {
        let noted = bench.play(bench.load_computer());
        assert_eq!(noted, "home=refused\ndrives=1\nwritable=1\n", "{session}");
        assert_eq!(read(&bench.disk), DISK, "session {session}");
        assert_eq!(read(&bench.copy()), marked(b"A"), "session {session}");
    }
}

#[test]
fn a_private_copy_is_protected_too() {
    let bench = Bench::new(None);
    let noted = bench.play(bench.load_file(true));
    assert_eq!(noted, "home=refused\ndrives=1\nwritable=1\n");
    assert_eq!(read(&bench.disk), DISK);
    assert_eq!(read(&bench.copy()), marked(b"A"));
}

/// The letters are those of `MOCK_VFS_OUTSIDE`. The system folder is read only, also through a link the player put there.
#[test]
fn the_disk_of_the_player_is_out_of_reach() {
    let bench = Bench::new(Some("Game.img"));
    let emu = bench.load_computer();
    // A link to the home folder: the core may move and delete the link, not what is behind it.
    let link = bench.copy().with_file_name("Game.img.link");
    std::os::unix::fs::symlink(bench.disk.parent().unwrap(), &link).unwrap();
    let noted = bench.play(emu);
    let (_, noted) = noted.split_once("outside=").unwrap();
    assert_eq!(noted, "\ninside=ckdmLl\nsystem=lrRs\n");
    assert_eq!(read(&bench.disk), DISK);
    let home = bench.disk.parent().unwrap();
    assert_eq!(read(&home.join("Other.img")), OTHER);
    assert_eq!(fs::read_dir(home).unwrap().count(), 2, "nothing created");
}

/// Every access is granted, also right after a session with limits: the previous test proves something.
#[test]
fn without_limits_every_access_is_granted() {
    let bench = Bench::new(Some("Other.img"));
    bench.play(bench.load_computer());
    let noted = bench.play(bench.load_file(false));
    let (_, noted) = noted.split_once("outside=").unwrap();
    assert_eq!(noted, "rwcskiodx\ninside=ckdmMOD\nsystem=lrwRWsS\n");
}

/// dosbox_pure and geartowns: they get no working copy from us, and keep the whole VFS.
#[test]
fn a_file_opened_in_place_keeps_the_whole_vfs() {
    let bench = Bench::new(None);
    let noted = bench.play(bench.load_file(false));
    assert_eq!(noted, "home=2\ndrives=2\nwritable=2\n");
    assert_eq!(read(&bench.disk), marked(b"AB"));
}
