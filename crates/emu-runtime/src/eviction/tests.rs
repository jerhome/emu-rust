//! What a launch deletes to keep within the cache, seen from `prepare_launch`: the copies that are left, those that come
//! back, killed at every step. Two handles on one lock file exclude each other even in one process, so another window is
//! a preparation still alive. No core: runs on every system.

use std::fs::File;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use super::*;
use crate::RuntimeError;
use crate::crash::{BETWEEN_LOCKS, REFUSED_RENAMES, stopped_at};
use crate::disc_copy::{
    DiscEntry, DiscExtraction, DiscLookup, DiscOffer, DiscSource, extract_disc, find_disc,
};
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
use crate::saves::{StateHeader, encode_state, encode_state_with};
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
        let options = self.options();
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

    fn options(&self) -> PrepareOptions {
        PrepareOptions {
            save_dir: self.root.path().join("saves"),
            cache_dir: self.root.path().join("cache"),
            state_dir: self.root.path().join("states"),
            archive_cache_bytes: self.bytes,
            unprotected: UnprotectedCopy::Refuse,
            decode_gate: Arc::new(Mutex::new(())),
        }
    }

    /// Calls with the CD of `<name>.zip`, one file full of `fill`.
    fn with_cd<T>(
        &self,
        name: &str,
        fill: u8,
        call: impl FnOnce(&DiscSource<'_>, &PrepareOptions, &AtomicBool) -> T,
    ) -> T {
        let data = [fill; DISK];
        let zip = crate::content::tests::build_zip(&[(b"Disc.iso", &data, None)]);
        let source = DiscSource {
            archive: &self.rom("roms", &format!("{name}.zip"), &zip),
            main: DiscEntry {
                entry: "Disc.iso".into(),
                size: DISK as u64,
                crc32: Some(crc32fast::hash(&data)),
            },
            tracks: Vec::new(),
            fix_cue: None,
        };
        call(&source, &self.options(), &AtomicBool::new(false))
    }

    fn extract_cd(&self, name: &str, fill: u8) -> DiscExtraction {
        self.with_cd(name, fill, |source, options, cancel| {
            extract_disc(source, options, &mut |_| {}, cancel).unwrap()
        })
    }

    fn find_cd(&self, name: &str, fill: u8) -> DiscLookup {
        self.with_cd(name, fill, |source, options, cancel| {
            find_disc(source, options, cancel).unwrap()
        })
    }

    fn offer(&self, name: &str, fill: u8) -> DiscOffer {
        match self.find_cd(name, fill) {
            DiscLookup::Missing(offer) => offer,
            DiscLookup::Extracted(_) => panic!("already there"),
        }
    }

    /// Extracted `age` seconds ago, played no more. Its folder.
    fn played_cd(&self, name: &str, fill: u8, age: u64) -> PathBuf {
        let made = self.extract_cd(name, fill);
        let dir = made.disc.content().parent().unwrap().to_owned();
        cd_used_at(&dir, workcopy::now_seconds() - age);
        dir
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
        folders + files(&self.cache(DOS).join("from-7z")) + files(&self.cache("archived.discs"))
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
        let state = encode_state(&Self::header(core, work_dir), b"p");
        self.write_state(core, file, &state);
    }

    fn state_with_picture(&self, core: &str, file: &str, work_dir: &str, picture: &[u8]) {
        let header = Self::header(core, Some(work_dir));
        // The text is replaced afterwards: a damaged one is not always a string.
        let filler = "?".repeat(picture.len());
        let mut state = encode_state_with(&header, b"p", |_| Some(filler.clone()));
        let at = state
            .windows(filler.len())
            .position(|w| w == filler.as_bytes())
            .unwrap();
        state[at..at + picture.len()].copy_from_slice(picture);
        self.write_state(core, file, &state);
    }

    fn write_state(&self, core: &str, file: &str, state: &[u8]) {
        fs::create_dir_all(self.states(core)).unwrap();
        fs::write(self.states(core).join(file), state).unwrap();
    }

    fn header(core: &str, work_dir: Option<&str>) -> StateHeader {
        StateHeader {
            core_id: core.into(),
            core_version: "1".into(),
            game: "any".into(),
            created_unix: 1,
            game_fp: None,
            work_dir: work_dir.map(str::to_owned),
        }
    }
}

fn cd_used_at(dir: &Path, seconds: u64) {
    let text = fs::read_to_string(dir.join("manifest")).unwrap();
    let (head, _) = text.split_once("last_used\t").unwrap();
    fs::write(
        dir.join("manifest"),
        format!("{head}last_used\t{seconds}\n"),
    )
    .unwrap();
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

// ---- what the caller is told -----------------------------------------------------------------------------------

#[test]
fn floppies_over_the_limit_are_told_and_nothing_is_said_when_it_holds() {
    let mut bench = Bench::new();
    let [a, b] = [("A", 1), ("B", 2)].map(|(n, f)| bench.game(n, f));
    assert_eq!(bench.launch(ST, &a).over_limit(), None);
    // Already copied: nothing was made.
    bench.bytes = 1;
    assert_eq!(bench.launch(ST, &a).over_limit(), None);
    fs::remove_dir_all(bench.saves(ST)).unwrap();
    assert_eq!(bench.launch(ST, &b).over_limit(), Some(DISK as u64));
}

#[test]
fn a_dos_copy_over_the_limit_is_told_and_nothing_is_said_when_it_holds() {
    let mut bench = Bench::new();
    let [a, b, c] = [("A", 1), ("B", 2), ("C", 3)].map(|(n, f)| bench.game(n, f));
    // Being played: it stays.
    let playing = bench.launch(DOS, &a);
    assert_eq!(playing.over_limit(), None);
    let held = bench.used();
    bench.bytes = held + 2 * DISK as u64;
    assert_eq!(bench.launch(DOS, &b).over_limit(), None);
    bench.bytes = DISK as u64;
    let over = bench.launch(DOS, &c).over_limit();
    assert!(
        over.is_some_and(|total| total >= held + DISK as u64),
        "{over:?}"
    );
}

#[test]
fn a_game_without_a_copy_says_nothing_about_the_limit() {
    let mut bench = Bench::new();
    bench.played(ST, &bench.game("Old", 1), 100);
    bench.bytes = 1;
    let cartridge = ContentSpec::File(bench.game("Cartridge", 2));
    let identity = bench.identity(ST, &cartridge);
    let ready = prepare_launch(
        ST,
        cartridge,
        &identity,
        &["st".to_owned()],
        &bench.options(),
        &mut |_| {},
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(ready.over_limit(), None);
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

fn protected() -> Vec<(&'static str, Protect)> {
    vec![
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
    ]
}

#[test]
fn what_cannot_be_made_again_is_never_deleted() {
    for (what, protect) in protected() {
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
    assert!(
        bench
            .launch(ST, &bench.game("New", 3))
            .over_limit()
            .is_some()
    );
    assert_eq!(
        bench.listed(ST),
        ["Intact.disks", "New.disks", "Written.disks"]
    );
    assert_eq!(fs::read(intact.join("Disk.st")).unwrap(), [1; DISK]);
    // Told at each launch: saying it once is up to the caller.
    assert!(
        bench
            .launch(ST, &bench.game("Next", 4))
            .over_limit()
            .is_some()
    );
}

#[test]
fn no_path_is_logged_when_the_limit_cannot_be_held() {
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
        let over = bench
            .launch(ST, &bench.rom("roms", "Large.7z", &bytes))
            .over_limit();
        assert!(over.is_some_and(|total| total > 2_500_000), "{over:?}");
    });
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
        let over = bench.launch(ST, &bench.game("New", 3)).over_limit();
        assert_eq!(REFUSED_RENAMES.get(), 0);
        assert_eq!(names(&held), before);
        assert_eq!(next.is_dir(), only_one);
        assert_eq!(over.is_some(), only_one);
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

/// Read for its note, whatever its picture is.
#[test]
fn a_state_with_a_picture_holds_its_own_copies_only() {
    let note = |dir: &Path| WorkNote::of(dir).as_str().to_owned();
    for picture in [&b"iVBORw0KGgo"[..], b"\xff\xfe broken\nline"] {
        assert!(kept_with(|b, dir| {
            b.state_with_picture(ST, "Else.state4", &note(dir), picture);
        }));
        assert!(!kept_with(|b, dir| {
            let other = dir.with_file_name("Old (2).disks");
            b.state_with_picture(ST, "Else.state4", &note(&other), picture);
        }));
    }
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
    assert_eq!(bench.launch(DOS, &game).over_limit(), None);
    assert!(old.is_dir() && copy.is_file());
    assert!(!own.exists() && !dead.exists() && making.is_file());
}

// ---- CDs -------------------------------------------------------------------------------------------------------

/// A state holds the path of its CD, which comes back there.
#[test]
fn cds_are_in_the_same_list_even_with_a_state() {
    let mut bench = Bench::new();
    let dos = bench.played(DOS, &bench.game("A", 1), 1000);
    let cd = bench.played_cd("Cd", 2, 700);
    for core in [ST, "genesis_plus_gx"] {
        bench.state(core, "Cd.state0", None);
        bench.state(core, "Disc.state0", None);
    }
    let floppy = bench.played(ST, &bench.game("B", 3), 500);
    bench.one_too_many();
    bench.played(ST, &bench.game("C", 4), 0);
    assert!(!dos.exists() && cd.is_dir() && floppy.is_dir());
    bench.one_too_many();
    bench.played(ST, &bench.game("D", 5), 0);
    assert!(!cd.exists() && floppy.is_dir());
    // It needs room too, and is found at the same place.
    bench.one_too_many();
    assert_eq!(bench.offer("Cd", 2).over_limit, None);
    assert_eq!(bench.played_cd("Cd", 2, 10), cd);
    assert!(cd.is_dir() && !floppy.exists());
    // The oldest of the CDs first.
    let next = bench.played_cd("Next", 6, 5);
    bench.bytes = u64::MAX;
    assert_eq!(bench.played_cd("Cd", 2, 1), cd);
    bench.bytes = size_of(cd.clone()) + size_of(next.clone()) + DISK as u64 - 1;
    for name in ["C", "D"] {
        fs::remove_dir_all(bench.saves(ST).join(format!("{name}.disks"))).unwrap();
    }
    bench.extract_cd("Last", 7);
    assert!(cd.is_dir() && !next.exists());
}

#[test]
fn a_cd_being_played_is_kept_and_said_to_exceed_the_cache() {
    let mut bench = Bench::new();
    let playing = bench.extract_cd("Cd", 1).disc;
    let cd = playing.content().parent().unwrap().to_owned();
    cd_used_at(&cd, 1);
    let recent = bench.played_cd("Recent", 2, 10);
    bench.one_too_many();
    assert_eq!(bench.offer("New", 3).over_limit, None);
    let made = bench.extract_cd("New", 3);
    assert_eq!(made.over_limit, None);
    assert!(cd.is_dir() && !recent.exists());
    // Two that stay.
    bench.bytes = DISK as u64 + 10;
    let new = made.disc.content().parent().unwrap().to_owned();
    let kept = size_of(cd.clone()) + size_of(new.clone()) + DISK as u64;
    assert_eq!(bench.offer("Next", 4).over_limit, Some(kept));
    let next = bench.extract_cd("Next", 4);
    assert_eq!(next.over_limit, Some(kept));
    assert!(cd.is_dir() && new.is_dir());
    drop((playing, made, next));
    assert_eq!(bench.offer("Last", 5).over_limit, None);
    assert_eq!(bench.extract_cd("Last", 5).over_limit, None);
    assert_eq!(names(&bench.cache("archived.discs")).len(), 5 + 1);
}

/// Names, and CRC32 of the bytes; a folder has none.
fn content(dir: &Path) -> Vec<(String, Option<u32>)> {
    let crc = |name: &String| Some(crc32fast::hash(&fs::read(dir.join(name)).ok()?));
    names(dir)
        .into_iter()
        .map(|name| (name.clone(), crc(&name)))
        .collect()
}

/// Whatever protected them in 8.1.0 still does.
#[test]
fn a_cd_never_takes_the_place_of_protected_floppies() {
    let mut cases = protected();
    cases.push(("a savestate", |b| {
        let dir = old(b);
        b.state(ST, "Old.state0", None);
        dir
    }));
    cases.push(("a savestate of another name", |b| {
        let dir = old(b);
        b.state(ST, "Else.state4", Some(WorkNote::of(&dir).as_str()));
        dir
    }));
    cases.push(("a state that cannot be read", |b| {
        let dir = old(b);
        fs::create_dir_all(b.states(ST).join("Else.state0")).unwrap();
        dir
    }));
    cases.push(("no registry", |b| {
        let dir = old(b);
        fs::remove_file(b.saves(ST).join(".emu-rust-games")).unwrap();
        dir
    }));
    for (what, protect) in cases {
        let mut bench = Bench::new();
        let kept = protect(&bench);
        let before = content(&kept);
        let older = bench.played_cd("Older", 8, 5);
        // The CD goes, though it is the most recent.
        bench.bytes = size_of(kept.clone()) + DISK as u64;
        let made = bench.extract_cd("New", 9);
        assert_eq!(made.over_limit, None, "{what}");
        let new = made.disc.content().parent().unwrap().to_owned();
        drop(made);
        cd_used_at(&new, workcopy::now_seconds() - 3);
        assert!(!older.exists(), "{what}");
        assert_eq!(content(&kept), before, "{what}");
        // Even that would not do: the CD goes all the same, and only it.
        bench.bytes -= 1;
        let next = bench.extract_cd("Next", 10);
        let expected = size_of(kept.clone()) + DISK as u64;
        assert_eq!(next.over_limit, Some(expected), "{what}");
        assert!(!new.exists(), "{what}");
        assert_eq!(content(&kept), before, "{what}");
    }
}

/// An estimate: only the lock, the registry and the states are looked at.
#[test]
fn the_offer_does_not_read_the_floppies_again() {
    let mut bench = Bench::new();
    let dir = old_with(&bench, "Disk.st", &[9; DISK]);
    bench.bytes = DISK as u64 + 10;
    let kept = Some(size_of(dir) + DISK as u64);
    assert_eq!(bench.offer("New", 1).over_limit, None);
    bench.state(ST, "Old.state0", None);
    assert_eq!(bench.offer("New", 1).over_limit, kept);
    fs::remove_file(bench.states(ST).join("Old.state0")).unwrap();
    assert_eq!(bench.extract_cd("New", 1).over_limit, kept);
}

/// All that stays is counted, not only what was looked at before it was too much.
#[test]
fn what_exceeds_the_cache_is_counted_to_the_end() {
    let mut bench = Bench::new();
    let mut kept = DISK as u64;
    for (n, name) in ["A", "B", "C"].into_iter().enumerate() {
        let dir = bench.played(ST, &bench.game(name, n as u8), 1000 - n as u64);
        bench.state(ST, &format!("{name}.state0"), None);
        kept += size_of(dir);
    }
    // It could go, but for nothing: it stays, so it counts.
    let free = bench.played(ST, &bench.game("Free", 7), 1);
    kept += size_of(free.clone());
    bench.bytes = DISK as u64 + 10;
    assert_eq!(bench.offer("New", 8).over_limit, Some(kept));
    assert_eq!(bench.extract_cd("New", 8).over_limit, Some(kept));
    assert!(free.is_dir(), "for nothing");
}

/// A floppy that must stay, older copies that could go, two CDs. The CDs, the oldest first, then the others.
fn too_much_to_keep(bench: &mut Bench) -> ([PathBuf; 2], [PathBuf; 3]) {
    let kept = bench.played(ST, &bench.game("Kept", 1), 1000);
    bench.state(ST, "Kept.state0", None);
    let floppy = bench.played(AMIGA, &bench.game("Floppy", 2), 900);
    let dos = bench.played(DOS, &bench.game("Dos", 3), 800);
    let recent = bench.played_cd("Recent", 4, 10);
    let oldest = bench.played_cd("Oldest", 5, 700);
    bench.bytes = DISK as u64 + 10;
    ([oldest, recent], [kept, floppy, dos])
}

/// The cache would grow with each CD.
#[test]
fn the_older_cds_go_even_when_that_is_not_enough() {
    let mut bench = Bench::new();
    let (cds, others) = too_much_to_keep(&mut bench);
    let freed: u64 = cds.iter().map(|cd| size_of(cd.clone())).sum();
    let left = bench.used() - freed;
    let expected = Some(left + DISK as u64);
    assert_eq!(bench.offer("New", 6).over_limit, expected);
    assert!(cds.iter().all(|cd| cd.is_dir()), "only foreseen");
    let made = bench.extract_cd("New", 6);
    assert_eq!(made.over_limit, expected);
    assert!(!cds.iter().any(|cd| cd.exists()));
    assert!(others.iter().all(|copy| copy.exists()));
    let new = made.disc.content().parent().unwrap().to_owned();
    assert_eq!(bench.used(), left + size_of(new.clone()));

    // The one being played stays, and counts.
    let expected = Some(bench.used() + DISK as u64);
    assert_eq!(bench.offer("Next", 7).over_limit, expected);
    assert_eq!(bench.extract_cd("Next", 7).over_limit, expected);
    assert!(new.is_dir());
    drop(made);
    let expected = Some(left + DISK as u64);
    assert_eq!(bench.extract_cd("Last", 8).over_limit, expected);
    assert!(!new.exists() && others.iter().all(|copy| copy.exists()));
}

/// One that cannot be deleted stays in the size told.
#[test]
fn a_cd_that_stays_after_all_counts_in_what_exceeds_the_cache() {
    let mut bench = Bench::new();
    let ([oldest, recent], _) = too_much_to_keep(&mut bench);
    let expected = bench.used() - size_of(recent.clone()) + DISK as u64;
    // A file open in another program, on Windows.
    REFUSED_RENAMES.set(10);
    let made = bench.extract_cd("New", 6);
    assert_eq!(REFUSED_RENAMES.get(), 0);
    assert_eq!(made.over_limit, Some(expected));
    assert!(oldest.is_dir() && !recent.exists());
}

#[test]
fn the_older_cds_go_in_order_and_not_once_cancelled() {
    for at in 1.. {
        let mut bench = Bench::new();
        let ([oldest, recent], others) = too_much_to_keep(&mut bench);
        let (done, _) = stopped_at(at, || drop(bench.extract_cd("New", 6)));
        assert!(!oldest.exists() || recent.is_dir(), "killed at {at}");
        assert!(others.iter().all(|copy| copy.exists()), "killed at {at}");
        if done.is_some() {
            assert!(!recent.exists());
            break;
        }
    }
    let mut bench = Bench::new();
    let (cds, _) = too_much_to_keep(&mut bench);
    test_point::COUNT.set(0);
    test_point::CANCEL_AT.set(1);
    let error = bench.with_cd("New", 6, |source, options, cancel| {
        extract_disc(source, options, &mut |_| {}, cancel).unwrap_err()
    });
    test_point::CANCEL_AT.set(0);
    assert!(error.is_cancelled(), "{error}");
    assert!(cds.iter().all(|cd| cd.is_dir()));
}

/// As in 8.1.0: only a CD makes the CDs go in vain. A cartridge takes nothing in the cache.
#[test]
fn no_cd_goes_for_nothing_when_something_else_needs_room() {
    let mut bench = Bench::new();
    let (cds, others) = too_much_to_keep(&mut bench);
    let all_there = || cds.iter().chain(&others).all(|copy| copy.exists());
    let cartridge = ContentSpec::File(bench.game("Cartridge", 6));
    let identity = bench.identity(ST, &cartridge);
    let extensions = ["st".to_owned()];
    let (options, never) = (bench.options(), AtomicBool::new(false));
    let ready = prepare_launch(
        ST,
        cartridge,
        &identity,
        &extensions,
        &options,
        &mut |_| {},
        &never,
    );
    let ready = ready.unwrap();
    assert_eq!(ready.over_limit(), None);
    assert!(matches!(ready.into_ready(), Ready::Extracted(_)));
    assert!(all_there());
    for (core, name, fill) in [(ST, "New", 7), (DOS, "Other", 8)] {
        let over = bench.launch(core, &bench.game(name, fill)).over_limit();
        assert!(all_there() && over.is_some(), "{core}");
    }
}

/// What the user puts beside a CD (an `.sbi`) would not come back with it.
#[test]
fn a_cd_with_a_file_of_the_user_is_kept_and_counted() {
    for readable in [true, false] {
        let mut bench = Bench::new();
        let held = bench.played_cd("Held", 1, 1000);
        fs::write(held.join("Disc.sbi"), b"mine").unwrap();
        if !readable {
            fs::write(held.join("manifest"), b"x").unwrap();
            let next = bench.played_cd("Next", 2, 0);
            cd_used_at(&next, workcopy::now_seconds() + 1000);
        } else {
            bench.played_cd("Next", 2, 500);
        }
        let before = content(&held);
        bench.one_too_many();
        assert_eq!(bench.extract_cd("New", 3).over_limit, None);
        assert_eq!(content(&held), before);
        assert_eq!(names(&bench.cache("archived.discs")).len(), 2 + 3);
        bench.bytes = DISK as u64 + 10;
        let expected = Some(size_of(held.clone()) + DISK as u64);
        assert_eq!(bench.offer("Last", 4).over_limit, expected);
        assert_eq!(bench.extract_cd("Last", 4).over_limit, expected);
        assert_eq!(content(&held), before);

        // Damaged: made again around that file, which stays and counts.
        fs::write(held.join("Disc.iso"), b"short").unwrap();
        let last = bench.played_cd("Last", 4, 10);
        let expected = Some(4 + DISK as u64);
        bench.bytes = DISK as u64 + 3;
        assert_eq!(bench.offer("Held", 1).over_limit, expected);
        assert_eq!(bench.extract_cd("Held", 1).over_limit, expected);
        assert!(!last.exists());
        assert_eq!(fs::read(held.join("Disc.sbi")).unwrap(), b"mine");
        assert_eq!(fs::read(held.join("Disc.iso")).unwrap(), [1; DISK]);
    }
}

/// What dead processes left goes with the extraction, not before the user has agreed.
#[test]
fn the_offer_deletes_nothing_and_does_not_count_what_is_dead() {
    let mut bench = Bench::new();
    let make = |dir: PathBuf| {
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Disk.st"), [5; DISK]).unwrap();
        dir
    };
    let discs = bench.cache("archived.discs");
    let from_7z = bench.cache(DOS).join("from-7z");
    fs::create_dir_all(&from_7z).unwrap();
    let temporary = from_7z.join(".Dead.zip.tmp-1");
    fs::write(&temporary, [5; DISK]).unwrap();
    let dead = [
        make(bench.saves(ST).join(".Gone.disks.evicted-1-0")),
        make(bench.saves(ST).join(".Dead.new-1")),
        make(discs.join(".0a0a0a0a-5.evicted-7-0")),
        make(discs.join(".0a0a0a0a-5.new-7")),
        temporary,
    ];
    let live = make(discs.join(".0b0b0b0b-6.new-7"));
    let lock = File::create(discs.join(".0b0b0b0b-6.lock")).unwrap();
    lock.try_lock().unwrap();
    let kept = 2 * DISK as u64;
    bench.bytes = kept - 1;
    assert_eq!(bench.offer("New", 1).over_limit, Some(kept));
    bench.bytes = kept;
    assert_eq!(bench.offer("New", 1).over_limit, None);
    assert!(dead.iter().all(|path| path.exists()));
    assert_eq!(bench.extract_cd("New", 1).over_limit, None);
    assert!(!dead.iter().any(|path| path.exists()) && live.is_dir());
}

#[test]
fn a_cd_without_manifest_has_the_age_of_its_folder() {
    let mut bench = Bench::new();
    let recent = bench.played_cd("Recent", 1, 1000);
    let damaged = bench.played_cd("Damaged", 2, 0);
    fs::write(damaged.join("manifest"), b"x").unwrap();
    bench.one_too_many();
    let _playing = bench.extract_cd("New", 3);
    assert!(!recent.exists() && damaged.is_dir());
    bench.one_too_many();
    bench.extract_cd("Next", 4);
    assert!(!damaged.exists());
}

#[test]
fn a_cd_that_cannot_be_deleted_is_untouched_and_the_next_one_goes() {
    for strange in [false, true] {
        let mut bench = Bench::new();
        let held = bench.played_cd("Held", 1, 1000);
        let next = bench.played_cd("Next", 2, 500);
        if strange {
            // Something nobody of us put there.
            fs::create_dir(held.join("folder")).unwrap();
        } else {
            // A file open in another program, on Windows.
            REFUSED_RENAMES.set(10);
        }
        let before = names(&held);
        bench.one_too_many();
        assert_eq!(bench.extract_cd("New", 3).over_limit, None);
        assert_eq!(REFUSED_RENAMES.get(), 0);
        assert_eq!(names(&held), before);
        assert!(!next.exists());
    }
}

#[test]
fn a_kill_while_a_cd_goes_leaves_it_whole_or_gone() {
    for at in 1.. {
        let mut bench = Bench::new();
        let cd = bench.played_cd("Old", 1, 1000);
        bench.bytes = DISK as u64 + 10;
        let (done, _) = stopped_at(at, || drop(bench.extract_cd("New", 2)));
        assert!(!(done.is_some() && cd.exists()));
        if cd.exists() {
            let found = bench.find_cd("Old", 1);
            assert!(matches!(found, DiscLookup::Extracted(_)), "killed at {at}");
        }
        bench.bytes = u64::MAX;
        bench.extract_cd("New", 2);
        let left = names(&bench.cache("archived.discs"));
        let folders = left.iter().filter(|n| !n.ends_with(".lock"));
        let hidden = folders.filter(|n| n.starts_with('.')).count();
        assert_eq!(hidden, 0, "killed at {at}: {left:?}");
        if done.is_some() {
            assert!(at > 10, "{at} steps only");
            return;
        }
    }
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
