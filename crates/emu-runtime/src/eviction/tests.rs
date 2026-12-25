//! What a launch deletes to keep within the cache, seen from `prepare_launch`: the copies that are left, those that come
//! back, killed at every step. Two handles on one lock file exclude each other even in one process, so another window is
//! a preparation still alive. No core: runs on every system.

use std::fs::File;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use super::*;
use crate::RuntimeError;
use crate::crash::{BETWEEN_LOCKS, REFUSED_RENAMES, stopped_at};
use crate::identity::{
    GameIdentity, identity_request_for, relocate_identities, resolve_game_identity,
};
use crate::media::{
    ContentSpec, MediaPolicy, MediaRules, MediaSet, is_disk_file_name, prepare_media,
};
use crate::prepare::tests::log::logged;
use crate::prepare::tests::support::{self, Method};
use crate::prepare::tests::test_dir::TestDir;
use crate::prepare::tests::write_dated;
use crate::prepare::{PrepareOptions, PreparedLaunch, Ready, UnprotectedCopy, prepare_launch};
use crate::saves::{StateHeader, encode_state};
use crate::sevenz::test_point;
use crate::work_note::WorkNote;
use crate::zip_copy::{clear_zip_copies, zip_copy_path};

/// Two cores with floppies, one for DOS.
const ST: &str = "hatari";
const AMIGA: &str = "puae";
const DOS: &str = "dosbox_pure";

const DISK: usize = 5000;

struct Bench {
    root: TestDir,
    /// The whole cache.
    bytes: u64,
}

impl Bench {
    fn new() -> Self {
        WARNED.set(false);
        Self {
            root: TestDir::new(),
            bytes: u64::MAX,
        }
    }

    fn saves(&self, core: &str) -> PathBuf {
        self.root.path().join("saves").join(core)
    }

    fn states(&self, core: &str) -> PathBuf {
        self.root.path().join("states").join(core)
    }

    fn cache(&self, core: &str) -> PathBuf {
        self.root.path().join("cache").join(core)
    }

    /// `<dir>/<name>.7z`, one disk full of `fill`.
    fn game_in(&self, dir: &str, name: &str, fill: u8) -> PathBuf {
        let data = vec![fill; DISK];
        let bytes = support::write(Method::Lzma2, true, &[("Disk.st", &data)], &[]);
        self.rom(dir, &format!("{name}.7z"), &bytes)
    }

    fn game(&self, name: &str, fill: u8) -> PathBuf {
        self.game_in("roms", name, fill)
    }

    fn rom(&self, dir: &str, name: &str, bytes: &[u8]) -> PathBuf {
        let dir = self.root.path().join(dir);
        fs::create_dir_all(&dir).unwrap();
        write_dated(&dir.join(name), bytes);
        dir.join(name)
    }

    fn identity(&self, core: &str, spec: &ContentSpec) -> GameIdentity {
        let (saves, states) = (self.saves(core), self.states(core));
        resolve_game_identity(&identity_request_for(spec, &saves, &states)).unwrap()
    }

    fn try_launch(&self, core: &str, images: &[PathBuf]) -> Result<PreparedLaunch, RuntimeError> {
        self.try_launch_as(core, images, None)
    }

    /// `save_name`: instead of the one the registry gives.
    fn try_launch_as(
        &self,
        core: &str,
        images: &[PathBuf],
        save_name: Option<&str>,
    ) -> Result<PreparedLaunch, RuntimeError> {
        let spec = if core == DOS {
            ContentSpec::ZipCopy {
                archive: images[0].clone(),
            }
        } else {
            ContentSpec::Media {
                set: MediaSet {
                    name: images[0].file_stem().unwrap().to_string_lossy().into(),
                    images: images.to_vec(),
                    playlist: None,
                    launch: None,
                },
                rules: MediaRules::new(MediaPolicy::WorkingCopy),
            }
        };
        let identity = match save_name {
            Some(name) => GameIdentity::legacy(name, &self.saves(core)),
            None => self.identity(core, &spec),
        };
        let options = PrepareOptions {
            save_dir: self.root.path().join("saves"),
            cache_dir: self.root.path().join("cache"),
            state_dir: self.root.path().join("states"),
            archive_cache_bytes: self.bytes,
            unprotected: UnprotectedCopy::Refuse,
            decode_gate: Arc::new(Mutex::new(())),
        };
        let extensions = ["st", "m3u", "zip"].map(str::to_owned);
        let never = AtomicBool::new(false);
        prepare_launch(
            core,
            spec,
            &identity,
            &extensions,
            &options,
            &mut |_| {},
            &never,
        )
    }

    fn launch(&self, core: &str, image: &Path) -> PreparedLaunch {
        self.try_launch(core, &[image.to_path_buf()]).unwrap()
    }

    /// Launched `age` seconds ago, over since. Its folder, or its copy for DOS.
    fn played(&self, core: &str, image: &Path, age: u64) -> PathBuf {
        let copy = match self.launch(core, image).into_ready() {
            Ready::Media(ready) => ready.media.work_dir.unwrap(),
            Ready::Copy(copy) => copy.path,
            // Without a `.7z`, left to the load.
            Ready::Spec(ContentSpec::Media { set, rules }) => {
                let extensions = ["st".to_owned()];
                let media = prepare_media(&set, &rules, &extensions, &self.saves(core));
                media.unwrap().work_dir.unwrap()
            }
            other => panic!("{other:?}"),
        };
        self.used_at(&copy, workcopy::now_seconds() - age);
        copy
    }

    fn used_at(&self, copy: &Path, seconds: u64) {
        if copy.is_dir() {
            let Ok(DirState::Manifest(mut manifest)) = workcopy::inspect(copy, is_disk_file_name)
            else {
                panic!("no manifest");
            };
            // The first format has no date.
            if let Some(folder) = &mut manifest.seven_zip {
                folder.last_used = seconds;
            }
            workcopy::write(copy, &manifest).unwrap();
        } else {
            let path = dos_manifest(copy);
            let text = fs::read_to_string(&path).unwrap();
            let (head, _) = text.split_once("last_used\t").unwrap();
            fs::write(&path, format!("{head}last_used\t{seconds}\n")).unwrap();
        }
    }

    /// Bytes under the folders of copies, hidden ones included.
    fn used(&self) -> u64 {
        fn files(dir: &Path) -> u64 {
            if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
                return 0;
            }
            fs::read_dir(dir)
                .into_iter()
                .flatten()
                .map(|item| {
                    let path = item.unwrap().path();
                    let meta = fs::symlink_metadata(&path).unwrap();
                    match meta.is_dir() {
                        true => files(&path),
                        false if meta.is_file() => meta.len(),
                        false => 0,
                    }
                })
                .sum()
        }
        let folders = [ST, AMIGA]
            .iter()
            .flat_map(|core| fs::read_dir(self.saves(core)).into_iter().flatten())
            .map(|item| item.unwrap().path())
            .filter(|path| fs::symlink_metadata(path).unwrap().is_dir())
            .map(|path| files(&path))
            .sum::<u64>();
        folders + files(&self.cache(DOS).join("from-7z"))
    }

    /// One more disk makes the cache one byte too small.
    fn one_too_many(&mut self) {
        self.bytes = self.used() + DISK as u64 - 1;
    }

    /// What the folder of saves shows: neither locks nor marks.
    fn listed(&self, core: &str) -> Vec<String> {
        names(&self.saves(core))
            .into_iter()
            .filter(|n| !n.ends_with(".lock") && !n.starts_with(".emu-rust-games"))
            .collect()
    }

    fn state(&self, core: &str, file: &str, work_dir: Option<&str>) {
        let header = StateHeader {
            core_id: core.into(),
            core_version: "1".into(),
            game: "any".into(),
            created_unix: 1,
            game_fp: None,
            work_dir: work_dir.map(str::to_owned),
        };
        fs::create_dir_all(self.states(core)).unwrap();
        fs::write(self.states(core).join(file), encode_state(&header, b"p")).unwrap();
    }
}

fn dos_manifest(copy: &Path) -> PathBuf {
    let mut name = copy.file_name().unwrap().to_owned();
    name.push(".manifest");
    copy.with_file_name(name)
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn warnings(lines: &[String]) -> usize {
    lines
        .iter()
        .filter(|l| l.contains("Les copies à garder dépassent la place prévue"))
        .count()
}

// ---- which ones ------------------------------------------------------------------------------------------------

#[test]
fn the_least_recently_used_goes_first_whatever_its_core() {
    let mut bench = Bench::new();
    let [a, b, c, d] = [("A", 1), ("B", 2), ("C", 3), ("D", 4)].map(|(n, f)| bench.game(n, f));
    let first = bench.played(ST, &a, 100);
    let second = bench.played(AMIGA, &b, 300);
    let third = bench.played(ST, &c, 200);
    // Room for one more, to the byte.
    bench.bytes = bench.used() + DISK as u64;
    let fourth = bench.played(ST, &d, 0);
    assert!(
        [&first, &second, &third, &fourth]
            .iter()
            .all(|p| p.is_dir())
    );
    fs::remove_dir_all(&fourth).unwrap();

    bench.one_too_many();
    bench.played(ST, &d, 0);
    assert!(first.is_dir() && !second.exists() && third.is_dir());
    assert_eq!(bench.listed(AMIGA), [""; 0]);
    // Two at once.
    bench.bytes = 3 * DISK as u64;
    bench.played(AMIGA, &b, 0);
    assert_eq!(bench.listed(ST), ["D.disks"]);
    assert!(!first.exists() && !third.exists() && second.is_dir());
    // Made again as it was.
    bench.bytes = u64::MAX;
    let again = bench.played(ST, &a, 0);
    assert_eq!(again, first);
    assert_eq!(fs::read(again.join("Disk.st")).unwrap(), [1; DISK]);
}

#[test]
fn both_folders_of_one_game_may_go_at_once() {
    let mut bench = Bench::new();
    let game = bench.game("Game", 1);
    let first = bench.played(ST, &game, 300);
    // Another content: a second folder, under the same lock.
    bench.game("Game", 2);
    let second = bench.played(ST, &game, 200);
    assert_eq!(second, bench.saves(ST).join("Game (2).disks"));
    bench.bytes = 2 * DISK as u64;
    bench.played(ST, &bench.game("New", 3), 0);
    assert!(!first.exists() && !second.exists());
}

/// Makes a folder that must stay, although it is the oldest.
type Protect = fn(&Bench) -> PathBuf;

fn old(bench: &Bench) -> PathBuf {
    bench.played(ST, &bench.game("Old", 1), 1000)
}

fn old_with(bench: &Bench, name: &str, bytes: &[u8]) -> PathBuf {
    let dir = old(bench);
    fs::write(dir.join(name), bytes).unwrap();
    dir
}

#[test]
fn what_cannot_be_made_again_is_never_deleted() {
    let cases: &[(&str, Protect)] = &[
        ("written, same size", |b| {
            let mut data = vec![1; DISK];
            data[DISK - 1] = 9;
            old_with(b, "Disk.st", &data)
        }),
        ("written, longer", |b| {
            old_with(b, "Disk.st", &[1; DISK + 1])
        }),
        ("a copy is missing", |b| {
            let dir = old(b);
            fs::remove_file(dir.join("Disk.st")).unwrap();
            dir
        }),
        ("a file of the core", |b| old_with(b, "Old.nvr", b"scores")),
        ("a temporary file", |b| old_with(b, ".Disk.st.tmp-1", b"x")),
        ("another playlist", |b| {
            old_with(b, "Other.m3u", b"Disk.st\n")
        }),
        ("a folder", |b| {
            let dir = old(b);
            fs::create_dir(dir.join("folder")).unwrap();
            dir
        }),
        ("no manifest: an earlier version", |b| {
            let dir = old(b);
            fs::remove_file(dir.join(workcopy::MANIFEST_NAME)).unwrap();
            dir
        }),
        ("unreadable manifest", |b| {
            old_with(b, workcopy::MANIFEST_NAME, b"emu-rust working copies 3\n")
        }),
        ("from a zip", |b| {
            let zip = crate::content::tests::build_zip(&[(b"Disk.st", &[1; DISK], None)]);
            b.played(ST, &b.rom("roms", "Old.zip", &zip), 1000)
        }),
        ("a plain image beside those of a 7z", |b| {
            let images = [b.game("Old", 1), b.rom("roms", "Plain.st", b"plain")];
            drop(b.try_launch(ST, &images).unwrap());
            b.saves(ST).join("Old.disks")
        }),
    ];
    for (what, protect) in cases {
        let mut bench = Bench::new();
        let kept = protect(&bench);
        let before = names(&kept);
        let recent = bench.played(AMIGA, &bench.game("Recent", 2), 10);
        bench.one_too_many();
        bench.played(ST, &bench.game("New", 3), 0);
        assert!(!recent.exists(), "{what}: the intact one goes");
        assert_eq!(names(&kept), before, "{what}");

        // Alone, it stays too: the new copies are made over the size of the cache.
        bench.bytes = DISK as u64;
        bench.played(AMIGA, &bench.game("Recent", 2), 0);
        assert_eq!(names(&kept), before, "{what}");
    }
}

#[test]
fn a_game_being_played_is_never_deleted() {
    let mut bench = Bench::new();
    let game = bench.game("Old", 1);
    let kept = bench.played(ST, &game, 1000);
    let playing = bench.launch(ST, &game);
    bench.used_at(&kept, 1);
    let recent = bench.played(ST, &bench.game("Recent", 2), 10);
    bench.one_too_many();
    bench.played(ST, &bench.game("New", 3), 0);
    assert!(kept.is_dir() && !recent.exists());
    drop(playing);
    bench.one_too_many();
    bench.played(ST, &bench.game("Next", 4), 0);
    assert!(!kept.exists());
}

/// `Game (2).disks` may be the second folder of « Game » and be played as « Game (2) ».
#[test]
fn a_folder_played_under_another_name_than_its_own_is_never_deleted() {
    let mut bench = Bench::new();
    let game = bench.game("Game", 1);
    let first = bench.played(ST, &game, 1000);
    bench.game("Game", 2);
    let second = bench.played(ST, &game, 900);
    let playing = bench.try_launch_as(ST, &[game], Some("Game (2)"));
    // With its locks.
    let Ready::Media(playing) = playing.unwrap().into_ready() else {
        panic!("no copies");
    };
    assert_eq!(playing.media.work_dir.as_ref(), Some(&second));
    bench.used_at(&second, 1);
    let recent = bench.played(AMIGA, &bench.game("Recent", 3), 10);
    bench.one_too_many();
    bench.played(AMIGA, &bench.game("New", 4), 0);
    assert!(second.is_dir() && !recent.exists());
    drop(playing);
    bench.bytes = DISK as u64 * 3 / 2;
    bench.played(AMIGA, &bench.game("Next", 5), 0);
    assert!(!second.exists() && !first.exists());
}

/// Without the registry, the folder alone tells under which name the game has its saves.
#[test]
fn copies_whose_name_is_not_in_the_registry_are_kept() {
    let games = |bench: &Bench| {
        let [one, two] = [("one", 1), ("two", 2)].map(|(dir, n)| bench.game_in(dir, "Game", n));
        bench.played(ST, &one, 1000);
        (two.clone(), bench.played(ST, &two, 900))
    };
    type Lose = fn(&Path);
    let lose: [(&str, Lose); 4] = [
        ("lost", |r| fs::remove_file(r).unwrap()),
        ("damaged", |r| fs::write(r, b"x").unwrap()),
        ("unreadable", |r| {
            fs::remove_file(r).unwrap();
            fs::create_dir(r).unwrap();
        }),
        ("without this game", |r| {
            let text = fs::read(r).unwrap();
            let end = text.len() - 1;
            let last = text[..end].iter().rposition(|b| *b == b'\n').unwrap();
            fs::write(r, &text[..=last]).unwrap();
        }),
    ];
    for (what, lose) in lose {
        let mut bench = Bench::new();
        let (game, copies) = games(&bench);
        assert_eq!(copies, bench.saves(ST).join("Game (2).disks"));
        lose(&bench.saves(ST).join(".emu-rust-games"));
        bench.bytes = bench.used() + DISK as u64 - 1;
        bench.played(AMIGA, &bench.game("New", 3), 0);
        bench.bytes = DISK as u64;
        bench.played(AMIGA, &bench.game("Next", 4), 0);
        assert!(copies.is_dir(), "{what}");
        if what == "lost" {
            let spec = ContentSpec::File(game);
            assert_eq!(bench.identity(ST, &spec).save_name, "Game (2)");
            bench.one_too_many();
            bench.played(AMIGA, &bench.game("Last", 5), 0);
            assert!(!copies.exists(), "known again");
        }
    }
}

/// macOS gives a program 256 open files.
#[test]
fn hundreds_of_games_go_with_few_files_open_and_those_let_go_are_checked_again() {
    const GAMES: usize = 300;
    let mut bench = Bench::new();
    let template = bench.played(ST, &bench.game("G000", 1), 5000);
    bench.used_at(&template, 1000);
    let manifest = fs::read_to_string(template.join(workcopy::MANIFEST_NAME)).unwrap();
    let registry = bench.saves(ST).join(".emu-rust-games");
    let mut games = fs::read_to_string(&registry).unwrap();
    let line = games.lines().last().unwrap().to_owned();
    let mut dirs = vec![template];
    // The others are written here: launching hundreds of games takes long.
    for n in 1..GAMES + 3 {
        let name = format!("G{n:03}");
        let dir = bench.saves(ST).join(format!("{name}.disks"));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("Disk.st"), [1; DISK]).unwrap();
        let text = manifest
            .replace("G000", &name)
            .replace("\t1000\n", &format!("\t{}\n", 1000 + n));
        fs::write(dir.join(workcopy::MANIFEST_NAME), text).unwrap();
        games.push_str(&line.replace("G000", &name));
        games.push('\n');
        dirs.push(dir);
    }
    fs::write(&registry, games).unwrap();
    let first = dirs[..GAMES]
        .iter()
        .map(|d| size_of(d.clone()))
        .sum::<u64>();
    // The size of a manifest changes by a few bytes.
    bench.bytes = bench.used() + DISK as u64 - first + 1000;
    let new = bench.game("New", 1);
    let bench = std::rc::Rc::new(bench);
    let held = std::rc::Rc::new(std::cell::Cell::new(None));
    BETWEEN_LOCKS.set(Some(Box::new({
        let (bench, held, dirs) = (bench.clone(), held.clone(), dirs.clone());
        move || {
            assert!(dirs.iter().all(|dir| dir.is_dir()), "nothing is gone yet");
            let locked = |n: &usize| {
                let lock = work_lock::lock_path(&bench.saves(ST), &format!("G{n:03}"));
                let attempt = GameLocks::try_acquire_files([lock], Mode::Exclusive);
                matches!(attempt, Attempt::Busy)
            };
            held.set(Some((0..GAMES).filter(locked).count()));
            // Played in another window since they were checked: one was written, the other has a state.
            fs::write(dirs[200].join("Disk.st"), [255; DISK]).unwrap();
            bench.state(ST, "G250.state0", None);
        }
    })));
    bench.launch(AMIGA, &new);
    let held = held.get().expect("not reached");
    assert!((1..=64).contains(&held), "{held} locks");
    let left: Vec<usize> = (0..dirs.len()).filter(|n| dirs[*n].exists()).collect();
    assert_eq!(left, [200, 250, GAMES + 2]);
}

/// Only what is written counts, and the folder being completed is not deleted for its own sake.
#[test]
fn a_missing_copy_counts_for_itself() {
    let mut bench = Bench::new();
    let other = bench.played(ST, &bench.game("Other", 5), 500);
    let disks: [(&str, &[u8]); 2] = [("A.st", &[1; DISK]), ("B.st", &[2; 100])];
    let bytes = support::write(Method::Lzma2, true, &disks, &[]);
    let game = bench.rom("roms", "Game.7z", &bytes);
    let dir = bench.played(ST, &game, 1000);
    fs::remove_file(dir.join("B.st")).unwrap();
    bench.bytes = bench.used() + 100;
    bench.played(ST, &game, 1000);
    assert!(other.is_dir());
    fs::remove_file(dir.join("B.st")).unwrap();
    bench.bytes = bench.used() + 99;
    bench.played(ST, &game, 1000);
    assert!(!other.exists());
    assert_eq!(names(&dir).len(), 4);
}

// ---- out of reach ----------------------------------------------------------------------------------------------

#[test]
fn nothing_goes_when_that_would_not_be_enough() {
    let mut bench = Bench::new();
    let intact = bench.played(ST, &bench.game("Intact", 1), 1000);
    let written = bench.played(ST, &bench.game("Written", 2), 500);
    fs::write(written.join("Disk.st"), [9; DISK]).unwrap();
    bench.bytes = 2 * DISK as u64 - 1;
    let lines = logged(|| {
        bench.played(ST, &bench.game("New", 3), 0);
    });
    assert_eq!(
        bench.listed(ST),
        ["Intact.disks", "New.disks", "Written.disks"]
    );
    assert_eq!(fs::read(intact.join("Disk.st")).unwrap(), [1; DISK]);
    assert_eq!(warnings(&lines), 1, "{lines:?}");
    // Once per session.
    let lines = logged(|| {
        bench.played(ST, &bench.game("Next", 4), 0);
    });
    assert_eq!(warnings(&lines), 0, "{lines:?}");
}

#[test]
fn the_advice_gives_megabytes_and_no_path_is_logged() {
    let mut bench = Bench::new();
    let root = bench.root.path().to_string_lossy().into_owned();
    let written = bench.played(ST, &bench.game("Written", 2), 500);
    fs::write(written.join("Disk.st"), [9; DISK]).unwrap();
    bench.played(DOS, &bench.game("Dos", 5), 400);
    fs::create_dir_all(bench.saves(ST).join(".X.disks.evicted-1-0").join("folder")).unwrap();
    bench.state(ST, "Other.state0", None);
    fs::write(bench.states(ST).join("Bad.state0"), b"x").unwrap();
    bench.bytes = 1_000_000;
    let mut lines = logged(|| {
        let large = vec![7; 2_500_000];
        let bytes = support::write(Method::Lzma2, true, &[("Large.st", &large)], &[]);
        bench.played(ST, &bench.rom("roms", "Large.7z", &bytes), 0);
    });
    let advice = "Les copies à garder dépassent la place prévue (3 Mo sur 1 Mo) : augmentez le cache dans les Réglages.";
    assert!(lines.iter().any(|l| l.contains(advice)), "{lines:?}");
    bench.bytes = bench.used();
    lines.extend(logged(|| {
        bench.played(ST, &bench.game("Small", 6), 0);
    }));
    // The one to blame, by its name, once for the two games it protects.
    let blamed = lines.iter().filter(|l| l.contains("Bad.state0")).count();
    assert_eq!(blamed, 1, "{lines:?}");
    lines.extend(logged(|| {
        REFUSED_RENAMES.set(1);
        bench.bytes = DISK as u64;
        bench.played(ST, &bench.game("Smaller", 7), 0);
        REFUSED_RENAMES.set(0);
    }));
    assert!(lines.len() > 4, "{lines:?}");
    for line in &lines {
        assert!(!line.contains(&root), "{line}");
    }
}

#[test]
fn a_folder_that_cannot_be_renamed_is_untouched_and_the_next_one_goes() {
    for only_one in [false, true] {
        let mut bench = Bench::new();
        let held = bench.played(ST, &bench.game("Held", 1), 1000);
        let next = bench.played(ST, &bench.game("Next", 2), 500);
        if only_one {
            fs::write(next.join("Disk.st"), [9; DISK]).unwrap();
        }
        let before = names(&held);
        bench.one_too_many();
        REFUSED_RENAMES.set(1);
        bench.played(ST, &bench.game("New", 3), 0);
        assert_eq!(REFUSED_RENAMES.get(), 0);
        assert_eq!(names(&held), before);
        assert_eq!(next.is_dir(), only_one);
        assert_eq!(WARNED.get(), only_one);
    }
}

/// The folder is hidden, but its files cannot be removed. macOS does not rename a read-only folder.
#[cfg(target_os = "linux")]
#[test]
fn what_stays_on_the_disk_is_not_counted_as_freed() {
    use std::os::unix::fs::PermissionsExt;
    let mut bench = Bench::new();
    let stuck = bench.played(ST, &bench.game("Stuck", 1), 1000);
    let next = bench.played(ST, &bench.game("Next", 2), 500);
    let mode = |dir: &Path, mode| fs::set_permissions(dir, fs::Permissions::from_mode(mode));
    mode(&stuck, 0o555).unwrap();
    if fs::write(stuck.join("probe"), b"").is_ok() {
        // An administrator.
        return;
    }
    bench.one_too_many();
    bench.played(ST, &bench.game("New", 3), 0);
    let left = bench.listed(ST);
    let hidden = left.iter().find(|n| work_lock::is_evicted_dir(n)).cloned();
    if let Some(hidden) = &hidden {
        mode(&bench.saves(ST).join(hidden), 0o755).unwrap();
    }
    assert!(hidden.is_some() && !stuck.exists(), "{left:?}");
    assert!(!next.exists());
}

#[test]
fn a_cancellation_deletes_nothing() {
    let bench = Bench::new();
    // Two blocks to read again.
    let bytes = support::write(Method::Lzma2, true, &[("A.st", &[1; 1_500_000])], &[]);
    let large = bench.played(ST, &bench.rom("roms", "Large.7z", &bytes), 1000);
    let old = bench.played(ST, &bench.game("Old", 1), 900);
    let room = Room {
        save_dir: &bench.root.path().join("saves"),
        cache_dir: &bench.root.path().join("cache"),
        state_dir: &bench.root.path().join("states"),
        bytes: DISK as u64,
    };
    let cancel = AtomicBool::new(true);
    let cancelled = room.make(DISK as u64, 0, None, &cancel);
    assert!(matches!(cancelled, Err(ArchiveError::Cancelled)));
    // While each of them is read, then once all are chosen.
    let mut at = 1;
    loop {
        test_point::COUNT.set(0);
        test_point::CANCEL_AT.set(at);
        let made = room.make(DISK as u64, 0, None, &AtomicBool::new(false));
        test_point::CANCEL_AT.set(0);
        if test_point::COUNT.get() < at {
            made.unwrap();
            break;
        }
        assert!(matches!(made, Err(ArchiveError::Cancelled)));
        assert!(large.is_dir() && old.is_dir(), "cancelled at {at}");
        assert_eq!(test_point::COUNT.get(), at, "at once");
        at += 1;
    }
    assert!(at > 5, "{at}");
    assert!(!large.exists() && !old.exists());
}

// ---- killed ----------------------------------------------------------------------------------------------------

/// `Game (2).disks` holds the progress of the game: whatever is left of `Game.disks`, it must be found.
#[test]
fn a_kill_at_any_step_hides_no_progress_and_leaves_nothing_for_good() {
    let mut at = 1;
    loop {
        let mut bench = Bench::new();
        let game = bench.game("Game", 1);
        let evicted = bench.played(ST, &game, 1000);
        // Another content at the same place: same save name.
        bench.game("Game", 2);
        let second = bench.played(ST, &game, 900);
        assert_eq!(second, bench.saves(ST).join("Game (2).disks"));
        fs::write(second.join("Disk.st"), b"progress!!").unwrap();
        let dos = bench.played(DOS, &bench.game("Dos", 3), 800);
        let new = bench.game("New", 4);
        bench.bytes = bench.used() - DISK as u64 / 2;
        let (done, steps) = stopped_at(at, || drop(bench.launch(AMIGA, &new)));
        let context = format!("killed at {at} of {steps}");

        for name in bench.listed(ST).iter().filter(|n| !n.starts_with('.')) {
            let dir = bench.saves(ST).join(name);
            assert!(
                matches!(
                    workcopy::inspect(&dir, is_disk_file_name),
                    Ok(DirState::Manifest(_))
                ),
                "{context}: {name}"
            );
        }
        assert!(dos.is_file() || !dos_manifest(&dos).exists(), "{context}");
        if done.is_some() {
            assert!(!evicted.exists() && !dos.exists());
        }
        // The next launch, whatever it is, finishes the work.
        bench.bytes = u64::MAX;
        bench.played(AMIGA, &new, 0);
        let left = bench.listed(ST);
        assert!(
            left.iter().all(|n| !n.starts_with('.')),
            "{context} {left:?}"
        );
        assert_eq!(bench.listed(AMIGA), ["New.disks"], "{context}");
        assert_eq!(bench.played(ST, &game, 0), second, "{context}");
        assert_eq!(fs::read(second.join("Disk.st")).unwrap(), b"progress!!");
        bench.game("Game", 1);
        let back = bench.played(ST, &game, 0);
        assert_eq!(fs::read(back.join("Disk.st")).unwrap(), [1; DISK]);
        if done.is_some() {
            assert!(at > 10, "{at} steps only");
            return;
        }
        at += 1;
    }
}

#[test]
fn leftovers_count_and_go_unless_they_are_being_made() {
    let mut bench = Bench::new();
    let old = bench.played(ST, &bench.game("Old", 1), 1000);
    let make = |core: &str, name: &str| {
        let dir = bench.saves(core).join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Disk.st"), [5; DISK]).unwrap();
        dir
    };
    let evicted = make(AMIGA, ".Gone.disks.evicted-1-0");
    let dead = make(ST, ".Dead.new-1");
    let making = make(ST, ".Making.new-2-1");
    // Something nobody of us put there.
    let strange = make(ST, ".Strange.new-3");
    fs::create_dir(strange.join("folder")).unwrap();
    let lock = File::create(bench.saves(ST).join(".Making.disks.lock")).unwrap();
    lock.try_lock().unwrap();
    // Enough once the leftovers are gone.
    bench.bytes = bench.used() - DISK as u64;
    bench.played(ST, &bench.game("New", 2), 0);
    assert!(!evicted.exists() && !dead.exists());
    assert!(old.is_dir() && making.is_dir());
    assert_eq!(names(&strange), ["Disk.st", "folder"]);
    // Those that stay count.
    bench.one_too_many();
    bench.played(ST, &bench.game("Next", 3), 0);
    assert!(!old.exists() && making.is_dir());
}

#[cfg(unix)]
#[test]
fn no_link_is_followed() {
    use std::os::unix::fs::symlink;
    let mut bench = Bench::new();
    // Real copies, elsewhere; reached through links only.
    let elsewhere = Bench::new();
    let floppy = elsewhere.played(ST, &elsewhere.game("Far", 1), 2000);
    let dos = elsewhere.played(DOS, &elsewhere.game("FarDos", 2), 2000);
    let intact = elsewhere.used();
    fs::create_dir_all(bench.saves(ST)).unwrap();
    fs::create_dir_all(bench.cache(DOS)).unwrap();
    symlink(&floppy, bench.saves(ST).join("Far.disks")).unwrap();
    symlink(elsewhere.saves(ST), bench.saves("linked")).unwrap();
    symlink(
        elsewhere.cache(DOS).join("from-7z"),
        bench.cache(DOS).join("from-7z"),
    )
    .unwrap();
    symlink(&floppy, bench.saves(ST).join(".Far.disks.evicted-1-0")).unwrap();
    // A copy that is now a link to the same bytes, a link among the copies.
    let old = bench.played(ST, &bench.game("Old", 3), 1000);
    let mine = bench.rom("mine", "Disk.st", &[3; DISK]);
    fs::remove_file(old.join("Disk.st")).unwrap();
    symlink(&mine, old.join("Disk.st")).unwrap();
    let beside = bench.played(ST, &bench.game("Beside", 4), 900);
    symlink(&mine, beside.join("link.st")).unwrap();
    // They do not count: there is room.
    bench.bytes = bench.used() + DISK as u64;
    let new = bench.played(ST, &bench.game("New", 5), 100);
    assert!(floppy.is_dir() && dos.is_file());
    assert_eq!(elsewhere.used(), intact);
    bench.one_too_many();
    bench.played(ST, &bench.game("Next", 6), 0);
    assert!(!new.exists(), "the only one that could go");
    assert_eq!(elsewhere.used(), intact);
    assert_eq!(fs::read(&mine).unwrap(), [3; DISK]);
    assert!(old.is_dir() && beside.is_dir());
}

// ---- savestates ------------------------------------------------------------------------------------------------

/// Whether the copies of « Old », the only ones that could go, are kept once `prepare` has left some states.
fn kept_with(prepare: impl FnOnce(&Bench, &Path)) -> bool {
    let mut bench = Bench::new();
    let old = old(&bench);
    prepare(&bench, &old);
    bench.one_too_many();
    bench.played(AMIGA, &bench.game("New", 2), 0);
    old.is_dir()
}

#[test]
fn the_copies_of_a_game_with_a_state_are_kept() {
    assert!(!kept_with(|_, _| {}), "no folder of states");
    assert!(!kept_with(|b, _| fs::create_dir_all(b.states(ST)).unwrap()));
    for slot in [0, 9] {
        assert!(kept_with(|b, _| {
            b.state(ST, &format!("Old.state{slot}"), None);
        }));
    }
    // Damaged or not, it is one.
    assert!(kept_with(|b, _| {
        b.state(ST, "Old.state3", None);
        fs::write(b.states(ST).join("Old.state3"), b"").unwrap();
    }));
    // Of others.
    assert!(!kept_with(|b, _| {
        b.state(ST, "Older.state0", None);
        b.state(ST, "Old (2).state0", Some("none"));
        b.state(ST, "Else.state0", Some("0123456789abcdef"));
        b.state(AMIGA, "Old.state0", None);
        fs::write(b.states(ST).join("notes.txt"), b"x").unwrap();
    }));
}

/// The name of the saves may change while the folder stays (registry lost).
#[test]
fn copies_a_state_of_another_name_was_made_with_are_kept() {
    let note = |dir: &Path| WorkNote::of(dir).as_str().to_owned();
    assert!(kept_with(|b, dir| {
        b.state(ST, "Else.state4", Some(&note(dir)));
    }));
    assert!(!kept_with(|b, dir| {
        let other = dir.with_file_name("Old (2).disks");
        b.state(ST, "Else.state4", Some(&note(&other)));
    }));
}

#[test]
fn states_that_cannot_be_read_keep_the_copies() {
    // A file in place of the folder.
    assert!(kept_with(|b, _| {
        fs::create_dir_all(b.root.path().join("states")).unwrap();
        fs::write(b.states(ST), b"x").unwrap();
    }));
    // Nobody knows which copies this one is about.
    assert!(kept_with(|b, _| {
        b.state(ST, "Else.state0", None);
        fs::write(b.states(ST).join("Else.state0"), b"EMURSTAT").unwrap();
    }));
    assert!(kept_with(|b, _| {
        fs::create_dir_all(b.states(ST).join("Else.state0")).unwrap();
    }));
    #[cfg(unix)]
    assert!(kept_with(|b, _| {
        // A volume that is not there.
        fs::create_dir_all(b.root.path().join("states")).unwrap();
        std::os::unix::fs::symlink(b.root.path().join("away"), b.states(ST)).unwrap();
    }));
}

// ---- DOS -------------------------------------------------------------------------------------------------------

#[test]
fn copies_of_dos_games_are_in_the_same_list() {
    let mut bench = Bench::new();
    let [a, b] = [("A", 1), ("B", 2)].map(|(n, f)| bench.game(n, f));
    // A state does not hold it: the copy is only read, and made again at the same path.
    let dos = bench.played(DOS, &a, 1000);
    bench.state(DOS, "A.state0", Some("none"));
    let floppy = bench.played(ST, &b, 500);
    let snapshot = bench.cache(DOS).join("A.zip");
    fs::write(&snapshot, [0; DISK]).unwrap();
    bench.one_too_many();
    bench.played(ST, &bench.game("C", 3), 0);
    assert!(!dos.exists() && !dos_manifest(&dos).exists() && floppy.is_dir());
    // A DOS game needs room too.
    bench.one_too_many();
    bench.played(DOS, &a, 0);
    assert!(dos.is_file() && !floppy.exists());
    assert_eq!(fs::read(&snapshot).unwrap(), [0; DISK]);
    assert!(bench.cache(DOS).join("from-7z").join(".A.lock").is_file());
}

#[test]
fn a_dos_copy_being_played_is_kept_and_one_without_manifest_has_the_age_of_its_file() {
    let mut bench = Bench::new();
    let [a, b] = [("A", 1), ("B", 2)].map(|(n, f)| bench.game(n, f));
    let playing = bench.launch(DOS, &a);
    let in_use = zip_copy_path(&bench.cache(DOS), "A");
    bench.used_at(&in_use, 1);
    let orphan = bench.played(DOS, &b, 0);
    fs::remove_file(dos_manifest(&orphan)).unwrap();
    let file = File::options().write(true).open(&orphan).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(1000))
        .unwrap();
    drop(file);
    let floppy = bench.played(ST, &bench.game("C", 3), 500);
    bench.one_too_many();
    bench.played(ST, &bench.game("D", 4), 0);
    assert!(in_use.is_file() && !orphan.exists() && floppy.is_dir());
    drop(playing);
}

/// « Ranger », then « Annuler »: the copy knows the archive by its content, its age stays.
#[test]
fn a_dos_copy_does_not_change_when_its_archive_is_tidied() {
    let bench = Bench::new();
    let here = bench.game("Dos", 1);
    let copy = bench.played(DOS, &here, 1000);
    let there = bench.root.path().join("tidy").join("Dos.7z");
    fs::create_dir(there.parent().unwrap()).unwrap();
    let read = || {
        (
            fs::read(dos_manifest(&copy)).unwrap(),
            fs::metadata(&copy).unwrap().modified().unwrap(),
        )
    };
    let before = read();
    assert_eq!(names(copy.parent().unwrap()).len(), 3);
    for (from, to) in [(&here, &there), (&there, &here)] {
        fs::rename(from, to).unwrap();
        let moves = [(from.clone(), to.clone())];
        let report = relocate_identities(&bench.root.path().join("saves"), &moves).unwrap();
        assert_eq!((report.entries, report.skipped.len()), (1, 0));
        assert_eq!(read(), before);
        // Found again where the archive now is, not converted again.
        assert_eq!(bench.played(DOS, to, 1000), copy);
        assert_eq!(read().1, before.1);
        fs::write(dos_manifest(&copy), &before.0).unwrap();
    }
    assert_eq!(names(copy.parent().unwrap()).len(), 3);
}

#[test]
fn a_dos_game_larger_than_the_cache_is_refused_before_anything_goes() {
    let mut bench = Bench::new();
    let old = bench.played(ST, &bench.game("Old", 1), 1000);
    bench.bytes = DISK as u64 - 1;
    let game = bench.game("Dos", 2);
    let error = bench.try_launch(DOS, &[game]).unwrap_err();
    assert!(
        matches!(error, RuntimeError::CacheTooSmall { .. }),
        "{error}"
    );
    assert!(old.is_dir());
    assert_eq!(clear_zip_copies(&bench.cache(DOS)).unwrap().removed, 0);
}

/// The archive changed: its copy is replaced, both never stand together.
#[test]
fn the_copy_being_replaced_does_not_count() {
    let mut bench = Bench::new();
    let old = bench.played(ST, &bench.game("Old", 1), 1000);
    let game = bench.game("Dos", 2);
    let copy = bench.played(DOS, &game, 500);
    let from_7z = |name: &str| bench.cache(DOS).join("from-7z").join(name);
    // Of processes that died: one goes with the copy, the other by itself, unless it is being written.
    let [own, dead, making] =
        [".Dos.zip.tmp-1", ".Dead.zip.tmp-1", ".Making.zip.tmp-1"].map(from_7z);
    for path in [&own, &dead, &making] {
        fs::write(path, [0; DISK]).unwrap();
    }
    let lock = File::create(from_7z(".Making.lock")).unwrap();
    lock.try_lock().unwrap();
    bench.game("Dos", 3);
    bench.bytes = bench.used() - 2 * DISK as u64;
    bench.played(DOS, &game, 0);
    assert!(old.is_dir() && copy.is_file() && !WARNED.get());
    assert!(!own.exists() && !dead.exists() && making.is_file());
}

// ---- identities ------------------------------------------------------------------------------------------------

/// Nothing that names the saves of a game depends on where its copies were.
#[test]
fn a_game_whose_copies_come_back_under_another_number_keeps_its_name() {
    let mut bench = Bench::new();
    let first = bench.game_in("one", "Game", 1);
    let second = bench.game_in("two", "Game", 2);
    let copies = bench.played(ST, &first, 1000);
    assert_eq!(
        bench.played(ST, &second, 900),
        bench.saves(ST).join("Game (2).disks")
    );
    let registry = fs::read(bench.saves(ST).join(".emu-rust-games")).unwrap();
    bench.bytes = DISK as u64 * 3 / 2;
    bench.played(AMIGA, &bench.game("New", 3), 0);
    assert_eq!(bench.listed(ST), [""; 0], "both are gone");
    bench.bytes = u64::MAX;
    // Its first number is taken meanwhile by a folder of the user.
    fs::create_dir(&copies).unwrap();
    fs::write(copies.join(workcopy::MANIFEST_NAME), b"not ours").unwrap();
    let spec = |image: &Path| ContentSpec::File(image.to_path_buf());
    for (image, name, folder, fill) in [
        (&first, "Game", "Game (2).disks", 1),
        (&second, "Game (2)", "Game (2) (2).disks", 2),
    ] {
        for _ in 0..2 {
            let dir = bench.played(ST, image, 0);
            assert_eq!(dir, bench.saves(ST).join(folder));
            assert_eq!(fs::read(dir.join("Disk.st")).unwrap(), [fill; DISK]);
            assert_eq!(bench.identity(ST, &spec(image)).save_name, name);
        }
    }
    let after = fs::read(bench.saves(ST).join(".emu-rust-games")).unwrap();
    assert_eq!(after, registry);
}
