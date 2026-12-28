#![cfg(unix)]
//! A core with two floppy drives (`two_drives/core.c`, as px68k): the same disk never goes in both. The same core
//! writing on its own copies of the disks (as applewin): what it saves comes back to the working copy.

#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard, OnceLock};

use emu_runtime::{
    ContentSpec, Emulator, EmulatorOptions, MediaPolicy, MediaRules, MediaSet, NullInput, NullSink,
    RuntimeError, SaveScope, SecondDrive, delete_work_folder, reset_work_dir,
};

fn core() -> &'static Path {
    static CORE: OnceLock<PathBuf> = OnceLock::new();
    CORE.get_or_init(|| {
        let dir = mock_core::output_dir().join("two-drives");
        fs::create_dir_all(&dir).unwrap();
        let out = dir.join(format!("two_drives{}", std::env::consts::DLL_SUFFIX));
        let link = if cfg!(target_os = "macos") {
            "-dynamiclib"
        } else {
            "-shared"
        };
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/two_drives/core.c");
        let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".to_owned());
        let done = Command::new(compiler)
            .args([link, "-fPIC", "-O1", "-Wall", "-Wextra", "-std=c99", "-o"])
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
    })
}

/// One core at a time in a process.
static ONE: Mutex<()> = Mutex::new(());

struct Bench {
    root: tempfile::TempDir,
    _one: MutexGuard<'static, ()>,
}

impl Bench {
    fn new() -> Self {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let root = tempfile::tempdir().unwrap();
        for name in ["1", "2", "3", "Extra"] {
            fs::write(root.path().join(format!("{name}.dsk")), b"original").unwrap();
        }
        Self { root, _one }
    }

    fn rom(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn start(&self, names: &[&str]) -> Result<Emulator, RuntimeError> {
        self.start_with(names, Vec::new())
    }

    fn start_with(
        &self,
        names: &[&str],
        core_variables: Vec<(String, String)>,
    ) -> Result<Emulator, RuntimeError> {
        let data = |name: &str| self.root.path().join(name);
        let options = EmulatorOptions {
            system_dir: data("system"),
            save_dir: data("saves"),
            state_dir: data("states"),
            assets_dir: data("assets"),
            cache_dir: data("cache"),
            restore_added_disks: true,
            core_variables,
            ..EmulatorOptions::default()
        };
        let rules = MediaRules {
            second_drive: Some(SecondDrive {
                option: "fake_drive".into(),
                first: "first".into(),
            }),
            ..MediaRules::new(MediaPolicy::WorkingCopy)
        };
        let set = MediaSet {
            name: "Game".into(),
            images: names.iter().map(|n| self.rom(n)).collect(),
            playlist: None,
            launch: None,
        };
        Emulator::load_content(core(), ContentSpec::Media { set, rules }, options)
    }

    fn play(&self, names: &[&str]) -> Emulator {
        let mut emu = self.start(names).unwrap();
        emu.run_frame(&mut NullInput, &mut NullSink).unwrap();
        emu
    }

    fn saves(&self) -> PathBuf {
        let core_id = core().file_stem().unwrap();
        self.root.path().join("saves").join(core_id)
    }

    fn copy(&self, name: &str) -> String {
        fs::read_to_string(self.saves().join("Game.disks").join(name)).unwrap()
    }

    /// `1.dsk` as the only file of a session whose copy goes at the end when nothing was written on it.
    fn play_private(&self, core_variables: Vec<(String, String)>, scope: SaveScope) {
        let data = |name: &str| self.root.path().join(name);
        let options = EmulatorOptions {
            save_dir: data("saves"),
            state_dir: data("states"),
            cache_dir: data("cache"),
            private_content: true,
            core_save_scope: scope,
            core_variables,
            ..EmulatorOptions::default()
        };
        let mut emu =
            Emulator::load_content(core(), ContentSpec::File(self.rom("1.dsk")), options).unwrap();
        emu.run_frame(&mut NullInput, &mut NullSink).unwrap();
    }

    fn play_on_own_copies(&self, names: &[&str]) -> Emulator {
        let own = ("fake_own_copies".to_owned(), "on".to_owned());
        let mut emu = self.start_with(names, vec![own]).unwrap();
        emu.run_frame(&mut NullInput, &mut NullSink).unwrap();
        emu
    }

    /// Disk images in the save folder of the core, outside the working copies.
    fn own_copies(&self) -> usize {
        let items = fs::read_dir(self.saves()).unwrap();
        items
            .filter(|i| i.as_ref().unwrap().path().extension() == Some("dsk".as_ref()))
            .count()
    }

    /// The game saved on the disks `saved`, and nothing overwrote it.
    fn check(&self, names: &[&str], saved: &[&str]) {
        for name in names {
            let wanted = if saved.contains(name) {
                "Sriginal"
            } else {
                "original"
            };
            assert_eq!(self.copy(name), wanted, "{name}");
        }
    }
}

const THREE: [&str; 3] = ["1.dsk", "2.dsk", "3.dsk"];

#[test]
fn what_the_game_saved_survives_any_change() {
    for add in [false, true] {
        let bench = Bench::new();
        let mut emu = bench.play(&THREE);
        let mut disks = emu.disks().unwrap();
        if add {
            disks.add(&bench.rom("Extra.dsk")).unwrap();
        }
        for index in [0, 2, 0, 1, 0] {
            disks.insert_next().unwrap();
            let _ = disks.insert(index);
        }
        drop(emu);
        bench.check(&THREE, &["1.dsk"]);
    }
}

#[test]
fn the_next_disk_is_never_the_one_of_the_other_drive() {
    let bench = Bench::new();
    let mut emu = bench.play(&THREE);
    let mut disks = emu.disks().unwrap();
    assert_eq!((disks.current(), disks.other_drive()), (Some(1), Some(0)));
    let seen: Vec<u32> = (0..3).map(|_| disks.insert_next().unwrap()).collect();
    assert_eq!(seen, [2, 1, 2]);
    assert_eq!(disks.current(), Some(2));
    let refused = disks.insert(0);
    assert!(
        matches!(&refused, Err(RuntimeError::InvalidMediaSet(why)) if why.contains("other drive")),
        "{refused:?}"
    );
    assert_eq!(disks.current(), Some(2), "left where it was");
    disks.eject().unwrap();
    assert_eq!((disks.current(), disks.other_drive()), (None, Some(0)));
    assert!(disks.insert(0).is_err());
    assert_eq!(disks.insert_next().unwrap(), 1);
    drop(emu);
    bench.check(&THREE, &["1.dsk"]);
}

#[test]
fn an_added_disk_moves_nothing_and_can_be_deleted() {
    let bench = Bench::new();
    let mut emu = bench.play(&["1.dsk", "2.dsk"]);
    let mut disks = emu.disks().unwrap();
    assert_eq!(disks.insert_next().unwrap(), 1, "no other disk");
    assert_eq!(disks.add(&bench.rom("Extra.dsk")).unwrap(), 2);
    assert_eq!((disks.current(), disks.other_drive()), (Some(1), Some(0)));
    disks.insert(2).unwrap();
    let copy = disks.added()[0].copy.clone();
    let in_drive = disks.forget_added(&copy, true);
    assert!(
        matches!(in_drive, Err(RuntimeError::DiskInserted)),
        "{in_drive:?}"
    );
    disks.insert(1).unwrap();
    disks.forget_added(&copy, true).unwrap();
    assert!(!copy.exists());
    assert_eq!(disks.slots().len(), 2);
    assert!(disks.insert(2).is_err(), "deleted");
    assert_eq!(disks.insert_next().unwrap(), 1);
    drop(emu);
    bench.check(&["1.dsk", "2.dsk"], &["1.dsk"]);
    assert!(!copy.exists());
}

#[test]
fn a_disk_added_in_an_earlier_session_moves_nothing_either() {
    let bench = Bench::new();
    let mut emu = bench.play(&["1.dsk", "2.dsk"]);
    emu.disks().unwrap().add(&bench.rom("Extra.dsk")).unwrap();
    drop(emu);
    let mut emu = bench.play(&["1.dsk", "2.dsk"]);
    let mut disks = emu.disks().unwrap();
    assert_eq!(disks.slots().len(), 3);
    assert_eq!((disks.current(), disks.other_drive()), (Some(1), Some(0)));
    assert_eq!(disks.insert_next().unwrap(), 2);
    drop(emu);
    bench.check(&["1.dsk", "2.dsk", "Extra.dsk"], &["1.dsk"]);
}

#[test]
fn the_option_chooses_the_drive() {
    let bench = Bench::new();
    let mut emu = bench.play(&THREE);
    emu.set_option("fake_drive", "first").unwrap();
    let mut disks = emu.disks().unwrap();
    assert_eq!((disks.current(), disks.other_drive()), (Some(0), Some(1)));
    assert!(disks.insert(1).is_err());
    assert_eq!(disks.insert_next().unwrap(), 2);
    emu.run_frame(&mut NullInput, &mut NullSink).unwrap();
    assert_eq!(emu.disks().unwrap().insert_next().unwrap(), 0);
    emu.set_option("fake_drive", "second").unwrap();
    let mut disks = emu.disks().unwrap();
    assert_eq!((disks.current(), disks.other_drive()), (Some(1), Some(0)));
    drop(emu);
    bench.check(&THREE, &["1.dsk", "3.dsk"]);
}

#[test]
fn a_disk_alone_is_in_the_first_drive() {
    let bench = Bench::new();
    let mut emu = bench.play(&["1.dsk"]);
    let mut disks = emu.disks().unwrap();
    assert_eq!((disks.current(), disks.other_drive()), (None, None));
    assert_eq!(disks.add(&bench.rom("2.dsk")).unwrap(), 0);
    assert_eq!(disks.current(), None);
    assert_eq!(disks.insert_next().unwrap(), 0);
    assert_eq!(disks.current(), Some(0));
    // The disk of the first drive, once more.
    if let Ok(index) = disks.add(&bench.rom("1.dsk")) {
        let _ = disks.insert(index);
    }
    drop(emu);
    bench.check(&["1.dsk", "2.dsk"], &["1.dsk"]);
}

#[test]
fn a_save_on_the_copy_of_the_core_comes_back_to_the_working_copy() {
    let bench = Bench::new();
    let emu = bench.play_on_own_copies(&["1.dsk", "2.dsk"]);
    assert_eq!(bench.own_copies(), 2);
    drop(emu);
    bench.check(&["1.dsk", "2.dsk"], &["1.dsk"]);
    assert_eq!(bench.own_copies(), 0);
    // Found again, and still there after a session without a save.
    drop(bench.play_on_own_copies(&["1.dsk", "2.dsk"]));
    bench.check(&["1.dsk", "2.dsk"], &["1.dsk"]);
    assert_eq!(fs::read(bench.rom("1.dsk")).unwrap(), b"original");
}

#[test]
fn a_save_on_the_copy_of_the_core_goes_with_the_working_copy() {
    for from_library in [false, true] {
        let bench = Bench::new();
        let emu = bench.play_on_own_copies(&["1.dsk", "2.dsk"]);
        let work = bench.saves().join("Game.disks");
        let delete = if from_library {
            delete_work_folder
        } else {
            reset_work_dir
        };
        assert!(matches!(
            delete(&bench.saves(), &work, &[]),
            Err(RuntimeError::WorkingCopiesInUse { .. })
        ));
        assert_eq!(bench.own_copies(), 2, "nothing touched while it is played");
        let kept: Vec<_> = fs::read_dir(bench.saves())
            .unwrap()
            .map(|i| i.unwrap().path())
            .filter(|p| p.extension() == Some("dsk".as_ref()))
            .map(|p| (fs::read(&p).unwrap(), p))
            .collect();
        drop(emu);
        // As left by a crash of the application.
        for (data, path) in kept {
            fs::write(path, data).unwrap();
        }
        assert!(delete(&bench.saves(), &work, &[]).unwrap());
        assert_eq!(bench.own_copies(), 0);
        drop(bench.play_on_own_copies(&["1.dsk", "2.dsk"]));
        assert_eq!(bench.copy("2.dsk"), "original");
    }
}

#[test]
fn a_private_copy_is_kept_for_a_save_on_the_copy_of_the_core() {
    let bench = Bench::new();
    bench.play_private(
        vec![("fake_own_copies".into(), "on".into())],
        SaveScope::Core,
    );
    assert_eq!(bench.own_copies(), 0);
    let folder = bench.saves().join("1.disks");
    assert_eq!(fs::read(folder.join("1.dsk")).unwrap(), b"Sriginal");
}

#[test]
fn a_save_on_the_copy_of_the_core_goes_with_an_added_disk() {
    let bench = Bench::new();
    let mut emu = bench.play_on_own_copies(&["1.dsk", "2.dsk"]);
    let mut disks = emu.disks().unwrap();
    disks.add(&bench.rom("Extra.dsk")).unwrap();
    disks.insert(2).unwrap();
    disks.insert(1).unwrap();
    assert_eq!(bench.own_copies(), 3);
    let copy = disks.added()[0].copy.clone();
    disks.forget_added(&copy, true).unwrap();
    assert!(!copy.exists());
    assert_eq!(bench.own_copies(), 2);
}

/// The core keeps its changes in `<save folder of the game>/<copy>.sav`.
struct Changes(Bench);

impl Changes {
    /// Another folder of disks for each `from`: games of the same name.
    fn play(&self, from: &str) -> Emulator {
        let bench = &self.0;
        let rom = bench.root.path().join(from).join("1.dsk");
        if !rom.exists() {
            fs::create_dir_all(rom.parent().unwrap()).unwrap();
            fs::write(&rom, b"original").unwrap();
        }
        let data = |name: &str| bench.root.path().join(name);
        let options = EmulatorOptions {
            save_dir: data("saves"),
            state_dir: data("states"),
            cache_dir: data("cache"),
            core_save_scope: SaveScope::Game,
            core_variables: vec![("fake_own_copies".into(), "sav".into())],
            ..EmulatorOptions::default()
        };
        let rules = MediaRules {
            second_drive: Some(SecondDrive {
                option: "fake_drive".into(),
                first: "first".into(),
            }),
            ..MediaRules::new(MediaPolicy::WorkingCopy)
        };
        let set = MediaSet {
            name: "Game".into(),
            images: vec![rom],
            playlist: None,
            launch: None,
        };
        let content = ContentSpec::Media { set, rules };
        let mut emu = Emulator::load_content(core(), content, options).unwrap();
        emu.run_frame(&mut NullInput, &mut NullSink).unwrap();
        emu
    }

    /// Every `.sav` of the core and what it holds.
    fn list(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for game in fs::read_dir(self.0.saves()).unwrap() {
            let game = game.unwrap().path();
            for item in fs::read_dir(&game).into_iter().flatten() {
                let path = item.unwrap().path();
                if path.extension() == Some("sav".as_ref()) {
                    let name = path.strip_prefix(self.0.saves()).unwrap();
                    let data = fs::read_to_string(&path).unwrap();
                    found.push((name.to_str().unwrap().replace('\\', "/"), data));
                }
            }
        }
        found.sort();
        found
    }

    fn names(&self) -> Vec<String> {
        self.list().into_iter().map(|(name, _)| name).collect()
    }

    fn delete(&self, folder: &str) {
        let saves = self.0.saves();
        assert!(delete_work_folder(&saves, &saves.join(folder), &[]).unwrap());
    }
}

#[test]
fn the_changes_kept_by_the_core_go_with_the_working_copy() {
    for from_library in [false, true] {
        let changes = Changes(Bench::new());
        drop(changes.play("a"));
        let saved = [("Game/1.dsk.sav".to_owned(), "Sriginal".to_owned())];
        assert_eq!(changes.list(), saved);
        let saves = changes.0.saves();
        let work = saves.join("Game.disks");
        let emu = changes.play("a");
        let delete = if from_library {
            delete_work_folder
        } else {
            reset_work_dir
        };
        assert!(delete(&saves, &work, &[]).is_err());
        assert_eq!(changes.list(), saved, "nothing touched while it is played");
        drop(emu);
        assert!(delete(&saves, &work, &[]).unwrap());
        assert!(changes.list().is_empty());
    }
}

#[test]
fn the_changes_of_a_game_of_the_same_name_stay() {
    for (deleted, left) in [
        ("Game.disks", "Game (2)/1.dsk.sav"),
        ("Game (2).disks", "Game/1.dsk.sav"),
    ] {
        let changes = Changes(Bench::new());
        drop(changes.play("a"));
        drop(changes.play("b"));
        assert_eq!(changes.names(), ["Game (2)/1.dsk.sav", "Game/1.dsk.sav"]);
        changes.delete(deleted);
        assert_eq!(changes.names(), [left]);
    }
}

#[test]
fn older_changes_never_reach_the_copy_of_another_image() {
    let changes = Changes(Bench::new());
    drop(changes.play("a"));
    // The player replaces his disk.
    fs::write(changes.0.root.path().join("a/1.dsk"), b"replaced one").unwrap();
    drop(changes.play("a"));
    let mut now: Vec<String> = changes.list().into_iter().map(|(_, data)| data).collect();
    now.sort();
    assert_eq!(now, ["Seplaced one", "Sriginal"]);
    changes.delete("Game (2).disks");
    assert_eq!(changes.names(), ["Game/1.dsk.sav"]);
}

#[test]
fn the_changes_of_an_added_disk_go_with_it() {
    let changes = Changes(Bench::new());
    let mut emu = changes.play("a");
    let mut disks = emu.disks().unwrap();
    let index = disks.add(&changes.0.rom("Extra.dsk")).unwrap();
    let other = disks.add(&changes.0.rom("2.dsk")).unwrap();
    disks.insert(index).unwrap();
    disks.insert(other).unwrap();
    let all = ["Game/1.dsk.sav", "Game/2.dsk.sav", "Game/Extra.dsk.sav"];
    assert_eq!(changes.names(), all);
    let added = disks.added();
    let extra = added.iter().find(|d| d.copy.ends_with("Extra.dsk"));
    let extra = extra.unwrap().copy.clone();
    disks.forget_added(&extra, true).unwrap();
    assert_eq!(changes.names(), all[..2]);
}

#[test]
fn a_private_copy_is_kept_for_the_changes_of_the_core() {
    let bench = Bench::new();
    bench.play_private(
        vec![("fake_own_copies".into(), "sav".into())],
        SaveScope::Game,
    );
    let changes = Changes(bench);
    assert_eq!(changes.names(), ["1/1.dsk.sav"]);
    assert!(changes.0.saves().join("1.disks/1.dsk").exists());
}
