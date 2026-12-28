//! What needs the inside: a session killed at every step of its end, what another window does between the two locks, a
//! disk said to be full. The sessions themselves are in `tests/private_content_mock.rs`.

use std::sync::Mutex;

use super::*;
use crate::content::tests::build_zip;
use crate::crash::stopped_at;
use crate::free_space::{COPY_SPACE_MARGIN, SIMULATED, SMALL_COPY};
use crate::media::{AddedRules, MediaSet, MultiDisc, prepare_media};
use crate::prepare::tests::test_dir::TestDir;
use crate::prepare::tests::write_dated;

const GAME: &[u8] = b"a cartridge";

struct Bench {
    root: TestDir,
    tmp: PathBuf,
}

impl Bench {
    fn new() -> Self {
        let root = TestDir::new();
        let bench = Self {
            tmp: root.private_tmp(),
            root,
        };
        fs::create_dir_all(bench.saves()).unwrap();
        bench
    }

    fn saves(&self) -> PathBuf {
        self.root.path().join("saves").join("core")
    }

    fn folder(&self) -> PathBuf {
        self.saves().join("Game.disks")
    }

    fn put(&self, name: &str, data: &[u8]) -> PathBuf {
        let path = self.root.path().join(name);
        write_dated(&path, data);
        path
    }

    fn load(&self, rom: &Path) -> Result<Session, RuntimeError> {
        let info = SystemInfo {
            library_name: "t".into(),
            library_version: "1".into(),
            valid_extensions: vec!["bin".into()],
            need_fullpath: true,
            block_extract: false,
        };
        let file = OneFile {
            path: rom.to_path_buf(),
            extracted: None,
            floppies: false,
        };
        let (media, locks, copy) = file.copy(&PrivateTarget {
            info: &info,
            save_name: "Game",
            saves_core_dir: &self.saves(),
            limits: Limits::DEFAULT,
            means: &Means::direct(&self.tmp, &Mutex::new(())),
        })?;
        Ok(Session {
            media,
            _locks: locks,
            copy: copy.unwrap(),
        })
    }

    /// Names in the folder of saves, except the locks.
    fn listed(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.saves())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| !n.ends_with(".lock"))
            .collect();
        names.sort();
        names
    }
}

/// The fields drop in the order of those of `Emulator`.
struct Session {
    media: PreparedMedia,
    _locks: GameLocks,
    copy: PrivateCopy,
}

/// Killed while it compares: the folder is whole. Killed while it deletes: nothing of it passes for a copy. Either way
/// the next session plays and cleans up.
#[test]
fn an_end_killed_at_any_step_loses_nothing() {
    for zip in [false, true] {
        let put = |bench: &Bench| match zip {
            true => bench.put("Game.zip", &build_zip(&[(b"Game.bin", GAME, None)])),
            false => bench.put("Game.bin", GAME),
        };
        let end = |at: u32| {
            let bench = Bench::new();
            let rom = put(&bench);
            let session = bench.load(&rom).unwrap();
            let (ended, steps) = stopped_at(at, || drop(session));
            assert_eq!(ended.is_none(), at > 0, "step {at}");
            (bench, rom, steps)
        };
        let (_, _, steps) = end(0);
        let mut whole = 0;
        for at in 1..=steps {
            let (bench, rom, _) = end(at);
            if bench.folder().exists() {
                whole += 1;
                assert_eq!(fs::read(bench.folder().join("Game.bin")).unwrap(), GAME);
                assert!(bench.folder().join(MANIFEST_NAME).is_file());
            }
            let again = bench.load(&rom).unwrap();
            assert_eq!(fs::read(&again.media.content).unwrap(), GAME, "step {at}");
            drop(again);
            assert_eq!(bench.listed(), [""; 0], "step {at}");
        }
        // Before the comparison, during it, and before the folder is renamed.
        assert_eq!(whole, 3);
        assert!(steps > whole);
    }
}

#[test]
fn what_another_window_writes_before_the_exclusive_lock_is_kept() {
    let bench = Bench::new();
    let rom = bench.put("Game.bin", GAME);
    let session = bench.load(&rom).unwrap();
    let Session {
        media,
        _locks,
        copy,
    } = session;
    drop(_locks);
    fs::write(&media.content, b"a cartridgE").unwrap();
    drop(copy);
    assert_eq!(fs::read(&media.content).unwrap(), b"a cartridgE");
    // While somebody else plays, it is not even looked at.
    fs::write(&media.content, GAME).unwrap();
    let first = bench.load(&rom).unwrap();
    let second = bench.load(&rom).unwrap();
    assert!(second.copy.found);
    drop(first);
    assert!(bench.folder().is_dir());
    drop(second);
    assert_eq!(bench.listed(), [""; 0]);
}

/// Refused before anything is written, for a cartridge and for a computer; a floppy only has to fit.
#[test]
fn a_disk_without_room_stops_before_any_copy() {
    let bench = Bench::new();
    let floppy = [
        bench.put("A.bin", &[1; 1000]),
        bench.put("B.bin", &[2; 500]),
    ];
    let large = bench.put("Large.bin", b"");
    let size = SMALL_COPY + 1;
    File::options()
        .write(true)
        .open(&large)
        .unwrap()
        .set_len(size)
        .unwrap();
    let computer = |images: &[PathBuf]| {
        let set = MediaSet {
            name: "Computer".into(),
            images: images.to_vec(),
            playlist: None,
            launch: None,
        };
        let rules = MediaRules {
            multi_disc: MultiDisc::DiskControl,
            added: Some(AddedRules {
                extensions: vec!["bin".into()],
                disk_images: vec!["bin".into()],
            }),
            ..MediaRules::new(MediaPolicy::WorkingCopy)
        };
        prepare_media(&set, &rules, &["bin".to_owned()], &bench.saves()).map(drop)
    };
    let cartridge = |rom: &Path| bench.load(rom).map(drop);
    let needed = |result: Result<(), RuntimeError>| match result {
        Err(RuntimeError::NotEnoughSpace { path, needed, .. }) => {
            assert_eq!(path, bench.saves());
            assert_eq!(bench.listed(), [""; 0]);
            needed
        }
        other => panic!("{other:?}"),
    };
    SIMULATED.set(Some(Some(999)));
    assert_eq!(needed(cartridge(&floppy[0])), 1000);
    assert_eq!(needed(computer(&floppy)), 1500, "both disks");
    SIMULATED.set(Some(Some(COPY_SPACE_MARGIN)));
    assert_eq!(needed(cartridge(&large)), size + COPY_SPACE_MARGIN);
    SIMULATED.set(Some(Some(1500)));
    cartridge(&floppy[0]).unwrap();
    computer(&floppy).unwrap();
    // Only what is still to be copied counts.
    SIMULATED.set(Some(Some(0)));
    computer(&floppy).unwrap();
    SIMULATED.set(Some(None));
    cartridge(&large).unwrap();
    SIMULATED.set(None);
}
