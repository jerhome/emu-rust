use super::*;
use crate::media::MediaSet;
use crate::workcopy::Manifest;
use std::collections::BTreeMap;
use tempfile::TempDir;

struct Fx {
    tmp: TempDir,
}

impl Fx {
    fn new() -> Self {
        let fx = Self {
            tmp: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(fx.saves()).unwrap();
        fs::create_dir_all(fx.states()).unwrap();
        fx
    }
    fn saves(&self) -> PathBuf {
        self.tmp.path().join("saves/core")
    }
    fn states(&self) -> PathBuf {
        self.tmp.path().join("states/core")
    }
    fn rom(&self, rel: &str, data: &[u8]) -> PathBuf {
        let path = nested(&self.tmp.path().join("roms"), rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        path
    }
    fn resolve(&self, rom: &Path) -> GameIdentity {
        self.try_resolve(rom).unwrap()
    }
    fn try_resolve(&self, rom: &Path) -> Result<GameIdentity, RuntimeError> {
        let spec = ContentSpec::File(rom.to_path_buf());
        let (saves, states) = (self.saves(), self.states());
        resolve_game_identity(&identity_request_for(&spec, &saves, &states))
    }
    fn registry(&self) -> Vec<u8> {
        fs::read(self.saves().join(REGISTRY_NAME)).unwrap()
    }
    /// Every file under saves/ and states/ with its content.
    fn tree(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for e in fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    walk(&p, root, out);
                } else {
                    out.insert(
                        p.strip_prefix(root).unwrap().to_path_buf(),
                        fs::read(&p).unwrap(),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        for d in ["saves", "states"] {
            walk(&self.tmp.path().join(d), self.tmp.path(), &mut out);
        }
        out
    }
}

fn registry_files(name: &Path) -> bool {
    name.file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with(REGISTRY_NAME)
}

#[test]
fn bare_name_at_first_launch_and_idempotent() {
    let fx = Fx::new();
    let rom = fx.rom("a/Game.bin", b"rom");
    let id = fx.resolve(&rom);
    assert_eq!((id.save_name.as_str(), id.index), ("Game", 1));
    assert_eq!(id.base_name(), "Game");
    assert_eq!(id.core_save_dir, fx.saves());
    assert_eq!(id.notice, None);
    assert!(!id.inherits_legacy() && !id.has_homonyms());
    assert_eq!(
        id.game_fp(),
        Some(format!("3:{:08x}", crc32fast::hash(b"rom")))
    );
    let registry = fx.registry();
    assert!(registry.starts_with(b"emu-rust games 1\nGame\tGame\t1\t0\t3\t"));
    assert_eq!(fx.resolve(&rom), id);
    assert_eq!(fx.registry(), registry, "nothing rewritten");
}

#[test]
fn existing_files_are_adopted_without_any_write_outside_the_registry() {
    let fx = Fx::new();
    let rom = fx.rom("Game.bin", b"rom");
    fs::write(fx.saves().join("Game.srm"), b"sram").unwrap();
    fs::write(fx.states().join("Game.state0"), b"state").unwrap();
    fs::create_dir_all(fx.saves().join("Game.disks")).unwrap();
    let before = fx.tree();
    let id = fx.resolve(&rom);
    assert_eq!((id.save_name.as_str(), id.index), ("Game", 1));
    let after = fx.tree();
    for (path, data) in &before {
        assert_eq!(after.get(path), Some(data), "{}", path.display());
    }
    assert!(
        after
            .keys()
            .filter(|p| !before.contains_key(*p))
            .all(|p| registry_files(p))
    );
    // Marked legacy: a later homonym inherits the shared SRAM.
    assert!(fx.registry().windows(9).any(|w| w == b"\tGame\t1\t1"));
}

#[test]
fn homonym_gets_a_suffix_and_inherits_the_legacy_sram() {
    let fx = Fx::new();
    let a = fx.rom("a/Twin.bin", b"aaaa");
    let b = fx.rom("b/Twin.bin", b"bbbb");
    fs::write(fx.saves().join("Twin.srm"), b"shared").unwrap();
    fs::write(fx.states().join("Twin.state4"), b"st").unwrap();
    let first = fx.resolve(&a);
    assert_eq!(first.save_name, "Twin");
    let second = fx.resolve(&b);
    assert_eq!((second.save_name.as_str(), second.index), ("Twin (2)", 2));
    assert_eq!(second.core_save_dir, fx.saves().join("Twin (2)"));
    assert!(
        !second.core_save_dir.exists(),
        "created by the load, not here"
    );
    assert_eq!(
        second.notice,
        Some(IdentityNotice::Homonym {
            first: fs::canonicalize(&a).unwrap(),
            sram_copied: true,
            legacy_states: true,
        })
    );
    assert!(second.inherits_legacy() && second.has_homonyms());
    assert_eq!(
        fs::read(fx.saves().join("Twin (2).srm")).unwrap(),
        b"shared"
    );
    assert_eq!(fs::read(fx.saves().join("Twin.srm")).unwrap(), b"shared");
    assert!(!fx.states().join("Twin (2).state4").exists());
    // Next launches: silent, and the first now knows it has a homonym.
    let again = fx.resolve(&b);
    assert_eq!(again.notice, None);
    assert!(!again.inherits_legacy());
    assert!(fx.resolve(&a).has_homonyms());
}

#[test]
fn sram_inherited_only_from_a_legacy_entry_and_never_over_a_file() {
    let fx = Fx::new();
    // Entry 1 created on an empty folder: not legacy; its later SRAM is its own.
    let a = fx.rom("a/G.bin", b"a");
    let b = fx.rom("b/G.bin", b"b");
    fx.resolve(&a);
    fs::write(fx.saves().join("G.srm"), b"of a").unwrap();
    let second = fx.resolve(&b);
    assert_eq!(second.save_name, "G (2)");
    assert!(!second.inherits_legacy());
    assert!(matches!(
        second.notice,
        Some(IdentityNotice::Homonym {
            sram_copied: false,
            legacy_states: false,
            ..
        })
    ));
    assert!(!fx.saves().join("G (2).srm").exists());

    // Legacy entry, but the target exists (written by a later version, restored by hand...): untouched.
    let fx = Fx::new();
    let a = fx.rom("a/H.bin", b"a");
    let b = fx.rom("b/H.bin", b"b");
    fs::write(fx.saves().join("H.srm"), b"shared").unwrap();
    fx.resolve(&a);
    // `H (2).srm` exists: rule 4 skips the name rather than capturing it.
    fs::write(fx.saves().join("H (2).srm"), b"foreign").unwrap();
    let second = fx.resolve(&b);
    assert_eq!(second.save_name, "H (3)");
    assert_eq!(fs::read(fx.saves().join("H (2).srm")).unwrap(), b"foreign");
    assert_eq!(fs::read(fx.saves().join("H (3).srm")).unwrap(), b"shared");
}

#[test]
fn suffix_skips_foreign_files_and_folders() {
    let fx = Fx::new();
    let a = fx.rom("a/G.bin", b"a");
    let b = fx.rom("b/G.bin", b"b");
    fx.resolve(&a);
    fs::write(fx.states().join("G (2).state1"), b"x").unwrap();
    fs::create_dir_all(fx.saves().join("g (3)")).unwrap();
    fs::write(fx.saves().join("G (4).disks"), b"not even a folder").unwrap();
    assert_eq!(fx.resolve(&b).save_name, "G (5)");
}

#[test]
fn same_path_with_new_content_keeps_the_identity() {
    let fx = Fx::new();
    let rom = fx.rom("Game.bin", b"v1");
    let id = fx.resolve(&rom);
    fs::write(&rom, b"patched v2").unwrap();
    let again = fx.resolve(&rom);
    assert_eq!(again.save_name, id.save_name);
    assert_ne!(again.game_fp(), id.game_fp(), "fingerprint refreshed");
    assert_eq!(
        again.game_fp(),
        Some(format!("10:{:08x}", crc32fast::hash(b"patched v2")))
    );
}

#[test]
fn moved_or_renamed_file_keeps_its_saves() {
    let fx = Fx::new();
    let rom = fx.rom("old/Game.bin", b"content");
    let other = fx.rom("x/Game.bin", b"other");
    assert_eq!(fx.resolve(&rom).save_name, "Game");
    assert_eq!(fx.resolve(&other).save_name, "Game (2)");
    // Folder renamed: same name, the recorded path is gone.
    let moved = fx.tmp.path().join("roms/new/Game.bin");
    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::rename(&rom, &moved).unwrap();
    assert_eq!(fx.resolve(&moved).save_name, "Game");
    // File renamed: the saves follow, under the old name.
    let renamed = fx.tmp.path().join("roms/new/Game (Fixed).bin");
    fs::rename(&moved, &renamed).unwrap();
    let id = fx.resolve(&renamed);
    assert_eq!(
        (id.save_name.as_str(), id.base_name()),
        ("Game", "Game (Fixed)")
    );
    assert_eq!(fx.resolve(&renamed), id, "path updated");
    assert_eq!(fx.resolve(&other).save_name, "Game (2)");
}

#[test]
fn identical_copies_at_two_present_paths_are_two_games() {
    let fx = Fx::new();
    let a = fx.rom("a/Game.bin", b"same");
    let b = fx.rom("b/Game.bin", b"same");
    assert_eq!(fx.resolve(&a).save_name, "Game");
    let second = fx.resolve(&b);
    assert_eq!(second.save_name, "Game (2)");
    assert_eq!(second.game_fp(), fx.resolve(&a).game_fp());
}

/// Manifest written by rc.2 (`workcopy::encode`) for a set whose copy lives in `folder`.
fn rc2_manifest(dir: &Path, source: &Path, data: &[u8]) {
    fs::create_dir_all(dir).unwrap();
    let mut text = b"emu-rust working copies 1\nset\tGame.st\t\t".to_vec();
    text.extend_from_slice(
        format!("{}\t-\t{:08x}\t", data.len(), crc32fast::hash(data)).as_bytes(),
    );
    escape(&path_key(&fs::canonicalize(source).unwrap()), &mut text);
    text.push(b'\n');
    fs::write(dir.join(workcopy::MANIFEST_NAME), text).unwrap();
    fs::write(dir.join("Game.st"), data).unwrap();
}

fn media(name: &str, image: &Path) -> ContentSpec {
    ContentSpec::Media {
        set: MediaSet {
            name: name.into(),
            images: vec![image.to_path_buf()],
            playlist: None,
            launch: None,
        },
        rules: crate::media::MediaRules::new(crate::media::MediaPolicy::WorkingCopy),
    }
}

#[test]
fn a_2_0_working_copy_folder_gives_its_name() {
    let fx = Fx::new();
    let a = fx.rom("Jeu1/Game.st", b"disk a");
    let b = fx.rom("Jeu2/Game.st", b"disk b");
    rc2_manifest(&fx.saves().join("Game.disks"), &a, b"disk a");
    rc2_manifest(&fx.saves().join("Game (2).disks"), &b, b"disk b");
    let (saves, states) = (fx.saves(), fx.states());
    let resolve = |spec: &ContentSpec| {
        resolve_game_identity(&identity_request_for(spec, &saves, &states)).unwrap()
    };
    // The second game is launched first in 2.1: it still gets its own folder's name.
    let second = resolve(&media("Game", &b));
    assert_eq!((second.save_name.as_str(), second.index), ("Game (2)", 2));
    // No entry 1 yet: the banner still comes once, naming the owner of `Game.disks`.
    assert!(matches!(
        &second.notice,
        Some(IdentityNotice::Homonym { first, .. }) if *first == fs::canonicalize(&a).unwrap()
    ));
    let first = resolve(&media("Game", &a));
    assert_eq!((first.save_name.as_str(), first.index), ("Game", 1));

    // Matched by content when the path changed (rc.2 recorded another path).
    let fx = Fx::new();
    let elsewhere = fx.rom("old/Game.st", b"disk c");
    rc2_manifest(&fx.saves().join("Game (2).disks"), &elsewhere, b"disk c");
    fs::remove_file(&elsewhere).unwrap();
    let moved = fx.rom("new/Game.st", b"disk c");
    let (saves, states) = (fx.saves(), fx.states());
    let spec = media("Game", &moved);
    let id = resolve_game_identity(&identity_request_for(&spec, &saves, &states)).unwrap();
    assert_eq!(id.save_name, "Game (2)");
}

#[test]
fn unusable_registry_is_never_rewritten() {
    for content in [b"garbage\n".to_vec(), vec![b'x'; MAX_REGISTRY_BYTES + 1]] {
        let fx = Fx::new();
        let rom = fx.rom("Game.bin", b"rom");
        let path = fx.saves().join(REGISTRY_NAME);
        fs::write(&path, &content).unwrap();
        let id = fx.resolve(&rom);
        assert_eq!(id.save_name, "Game");
        assert_eq!(id.core_save_dir, fx.saves());
        assert_eq!(id.notice, Some(IdentityNotice::RegistryUnusable));
        assert_eq!(id.game_fp(), None);
        assert_eq!(fs::read(&path).unwrap(), content);
        let copies = || {
            fs::read_dir(fx.saves())
                .unwrap()
                .filter(|e| {
                    let e = e.as_ref().unwrap();
                    e.file_name().to_string_lossy().contains(".corrupt-")
                })
                .count()
        };
        // An oversized registry is left in place but not duplicated.
        let expected = usize::from(content.len() <= MAX_REGISTRY_BYTES);
        assert_eq!(copies(), expected);
        fx.resolve(&rom);
        assert_eq!(copies(), expected, "one copy, not one per launch");
    }
}

#[test]
fn registry_decoding_refuses_what_we_never_write() {
    let ok = "emu-rust games 1\nG (2)\tG\t2\t0\t1\t-\t00000001\t/a\n";
    assert!(decode(ok.as_bytes()).is_some());
    for bad in [
        "",
        "emu-rust games 2\n",
        "emu-rust games 1\nG (2)\tG\t3\t0\t1\t-\t00000001\t/a\n",
        "emu-rust games 1\nG\tG\t0\t0\t1\t-\t00000001\t/a\n",
        "emu-rust games 1\n../x\t../x\t1\t0\t1\t-\t00000001\t/a\n",
        "emu-rust games 1\nG\tG\t1\t2\t1\t-\t00000001\t/a\n",
        "emu-rust games 1\nG\tG\t1\t0\t1\t-\t00000001\t\n",
        "emu-rust games 1\nG\tG\t1\t0\t1\t-\t00000001\t/a\ng\tg\t1\t0\t1\t-\t00000001\t/b\n",
        "emu-rust games 1\nG\tG\t1\t0\t1\t-\t00000001\t/a",
    ] {
        assert_eq!(decode(bad.as_bytes()), None, "{bad:?}");
    }
    let entries = vec![Entry {
        save_name: "a%b (2)".into(),
        base: "a%b".into(),
        index: 2,
        legacy: true,
        size: 7,
        mtime: Some(123),
        crc: 0xdead_beef,
        path: b"/r\to\nm\xff".to_vec(),
    }];
    assert_eq!(decode(&encode(&entries)), Some(entries));
}

/// Counts the bytes actually read.
struct Counting<R> {
    inner: R,
    read: u64,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        Ok(n)
    }
}

impl<R: Seek> Seek for Counting<R> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

#[test]
fn large_files_are_fingerprinted_by_their_ends() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("big.hdf");
    let size = FP_WHOLE_MAX + 5 * FP_EDGE;
    let file = File::create(&path).unwrap();
    file.set_len(size).unwrap();
    drop(file);
    let mut counting = Counting {
        inner: File::open(&path).unwrap(),
        read: 0,
    };
    let fp = fingerprint_of(&mut counting, size).unwrap();
    assert_eq!(counting.read, 2 * FP_EDGE);
    let zeros = vec![0u8; 2 * FP_EDGE as usize];
    assert_eq!(
        fp,
        Fingerprint {
            size,
            crc32: crc32fast::hash(&zeros)
        }
    );

    let small = tmp.path().join("small.bin");
    fs::write(&small, b"whole").unwrap();
    let fp = fingerprint_of(File::open(&small).unwrap(), 5).unwrap();
    assert_eq!(fp.crc32, crc32fast::hash(b"whole"));
}

#[test]
fn windows_path_keys_fold_case_and_verbatim_prefix() {
    assert_eq!(
        fold_windows_key(r"\\?\C:\Roms\Jeu.ST"),
        fold_windows_key(r"c:\roms\jeu.st")
    );
    assert_eq!(
        fold_windows_key(r"\\?\UNC\Server\Share\G.st"),
        r"\\server\share\g.st"
    );
    assert_eq!(fold_windows_key(r"D:\É\a"), r"d:\é\a");
}

#[test]
fn concurrent_resolutions_never_give_one_name_twice() {
    let fx = Fx::new();
    let roms: Vec<PathBuf> = (0..8)
        .map(|i| fx.rom(&format!("d{i}/Same.bin"), format!("rom {i}").as_bytes()))
        .collect();
    let (saves, states) = (fx.saves(), fx.states());
    let names: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = roms
            .iter()
            .map(|rom| {
                let (saves, states) = (&saves, &states);
                s.spawn(move || {
                    let spec = ContentSpec::File(rom.clone());
                    resolve_game_identity(&identity_request_for(&spec, saves, states))
                        .unwrap()
                        .save_name
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut sorted = names.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 8, "{names:?}");
    assert!(names.contains(&"Same".to_owned()));
    let Registry::Entries(entries) = read_registry(&saves.join(REGISTRY_NAME)).unwrap() else {
        panic!("registry unreadable");
    };
    assert_eq!(entries.len(), 8);
}

#[test]
fn hostile_names_stay_single_components() {
    let fx = Fx::new();
    let long = "a".repeat(250);
    for (dir, file, expected) in [
        ("x", "...bin", "game"),
        ("y", "CON.bin", "_CON"),
        (
            "z",
            &format!("{long}.bin") as &str,
            &"a".repeat(200) as &str,
        ),
    ] {
        let a = fx.rom(&format!("{dir}1/{file}"), b"1");
        let b = fx.rom(&format!("{dir}2/{file}"), b"2");
        assert_eq!(fx.resolve(&a).save_name, expected);
        let second = fx.resolve(&b);
        assert_eq!(second.save_name, format!("{expected} (2)"));
        assert_eq!(second.core_save_dir.parent(), Some(fx.saves().as_path()));
        // The longest files derived from it stay under 255 bytes.
        let tmp = format!(".{}.state9.tmp-4294967295", second.save_name);
        assert!(tmp.len() < 255);
        crate::saves::write_atomic(
            &fx.states().join(format!("{}.state9", second.save_name)),
            b"x",
            FileMode::Default,
        )
        .unwrap();
    }
}

#[test]
fn no_game_is_outside_the_registry() {
    let fx = Fx::new();
    let (saves, states) = (fx.saves(), fx.states());
    let req = identity_request_for(&ContentSpec::NoGame, &saves, &states);
    assert_eq!((req.base_name.as_str(), req.primary), (NO_GAME_NAME, None));
    let id = resolve_game_identity(&req).unwrap();
    assert_eq!(id, GameIdentity::legacy(NO_GAME_NAME, &saves));
    assert!(!saves.join(REGISTRY_NAME).exists());
}

#[test]
fn request_names_the_primary_source() {
    let (saves, states) = (Path::new("/s"), Path::new("/t"));
    let file = ContentSpec::File("/r/Sonic (World).zip".into());
    let req = identity_request_for(&file, saves, states);
    assert_eq!(req.base_name, "Sonic (World)");
    assert_eq!(req.primary, Some(Path::new("/r/Sonic (World).zip")));
    let set = |playlist: Option<&str>| ContentSpec::Media {
        set: MediaSet {
            name: "Ys: Book I".into(),
            images: vec!["/r/1.st".into(), "/r/2.st".into()],
            playlist: playlist.map(PathBuf::from),
            launch: None,
        },
        rules: crate::media::MediaRules::new(crate::media::MediaPolicy::Direct),
    };
    let with = set(Some("/r/Ys.m3u"));
    let req = identity_request_for(&with, saves, states);
    assert_eq!(req.base_name, "Ys_ Book I");
    assert_eq!(req.primary, Some(Path::new("/r/Ys.m3u")));
    let without = set(None);
    assert_eq!(
        identity_request_for(&without, saves, states).primary,
        Some(Path::new("/r/1.st"))
    );
}

#[test]
fn missing_primary_is_an_error() {
    let fx = Fx::new();
    assert!(matches!(
        fx.try_resolve(&fx.tmp.path().join("nope.bin")),
        Err(RuntimeError::Io { .. })
    ));
    assert!(!fx.saves().join(REGISTRY_NAME).exists());
}

#[test]
fn the_owner_of_a_2_0_folder_keeps_the_bare_name_after_a_new_homonym() {
    let fx = Fx::new();
    let owner = fx.rom("A/G.st", b"disk of a");
    rc2_manifest(&fx.saves().join("G.disks"), &owner, b"disk of a");
    fs::write(fx.saves().join("G.srm"), b"shared").unwrap();
    let newcomer = fx.rom("B/G.st", b"disk of b");
    let (saves, states) = (fx.saves(), fx.states());
    let resolve = |image: &Path| {
        let spec = media("G", image);
        resolve_game_identity(&identity_request_for(&spec, &saves, &states)).unwrap()
    };
    // B, never played, is launched first: `G.disks` holds A's copies, so B does not take `G`.
    let b = resolve(&newcomer);
    assert_eq!((b.save_name.as_str(), b.index), ("G (2)", 2));
    assert!(matches!(
        &b.notice,
        Some(IdentityNotice::Homonym { first, sram_copied: true, .. })
            if *first == fs::canonicalize(&owner).unwrap()
    ));
    let a = resolve(&owner);
    assert_eq!((a.save_name.as_str(), a.index), ("G", 1));
    assert_eq!(resolve(&newcomer).save_name, "G (2)");

    // A folder made by `choose_work_dir` for a replaced image (`G (3).disks`, A's old copies) is never taken by
    // a later homonym either.
    rc2_manifest(&fx.saves().join("G (3).disks"), &owner, b"disk of a");
    let third = fx.rom("C/G.st", b"disk of c");
    assert_eq!(resolve(&third).save_name, "G (4)");
    // A folder without present set copies (emptied) does not hold the name.
    let fx = Fx::new();
    let gone = fx.rom("old/H.st", b"h");
    rc2_manifest(&fx.saves().join("H.disks"), &gone, b"h");
    fs::remove_file(fx.saves().join("H.disks/Game.st")).unwrap();
    let h = fx.rom("new/H.st", b"other h");
    let (saves, states) = (fx.saves(), fx.states());
    let spec = media("H", &h);
    let id = resolve_game_identity(&identity_request_for(&spec, &saves, &states)).unwrap();
    assert_eq!(id.save_name, "H");
}

/// Moved before the first 2.1 launch, by a `.m3u` (rule 3 by content) or as a single image too large to be
/// fingerprinted whole (rule 4 gives the bare name, `choose_work_dir` finds the folder by content): the only owner
/// of `G.disks` keeps `G` and its copies.
#[test]
fn a_sole_owner_moved_before_the_first_2_1_launch_keeps_its_name_and_copies() {
    use crate::media::{MediaPolicy, prepare_media};
    let exts: Vec<String> = ["st", "m3u"].iter().map(|s| (*s).to_owned()).collect();

    // `.m3u` of two disks: rc.2 recorded the old paths of the images.
    let fx = Fx::new();
    let old1 = fx.rom("old/G (Disk 1).st", b"disk one");
    let old2 = fx.rom("old/G (Disk 2).st", b"disk two");
    let work = fx.saves().join("G.disks");
    fs::create_dir_all(&work).unwrap();
    let mut text = b"emu-rust working copies 1\n".to_vec();
    for (copy, src, data) in [
        ("G (Disk 1).st", &old1, b"disk one"),
        ("G (Disk 2).st", &old2, b"disk two"),
    ] {
        text.extend_from_slice(
            format!(
                "set\t{copy}\t\t{}\t-\t{:08x}\t",
                data.len(),
                crc32fast::hash(data)
            )
            .as_bytes(),
        );
        escape(&path_key(&fs::canonicalize(src).unwrap()), &mut text);
        text.push(b'\n');
        fs::write(work.join(copy), b"progress").unwrap();
    }
    fs::write(work.join(workcopy::MANIFEST_NAME), &text).unwrap();
    fs::rename(
        fx.tmp.path().join("roms/old"),
        fx.tmp.path().join("roms/new"),
    )
    .unwrap();
    let playlist = fx.tmp.path().join("roms/new/G.m3u");
    fs::write(&playlist, "G (Disk 1).st\nG (Disk 2).st\n").unwrap();
    let spec = ContentSpec::Media {
        set: MediaSet {
            name: "G".into(),
            images: Vec::new(),
            playlist: Some(playlist),
            launch: None,
        },
        rules: crate::media::MediaRules::new(MediaPolicy::WorkingCopy),
    };
    let (saves, states) = (fx.saves(), fx.states());
    let id = resolve_game_identity(&identity_request_for(&spec, &saves, &states)).unwrap();
    assert_eq!(
        (id.save_name.as_str(), id.index, &id.notice),
        ("G", 1, &None)
    );
    let ContentSpec::Media { mut set, .. } = spec else {
        unreachable!()
    };
    set.name = id.save_name;
    let prepared = prepare_media(
        &set,
        &crate::media::MediaRules::new(MediaPolicy::WorkingCopy),
        &exts,
        &saves,
    )
    .unwrap();
    assert_eq!(prepared.work_dir.as_deref(), Some(work.as_path()));
    assert_eq!(fs::read(work.join("G (Disk 1).st")).unwrap(), b"progress");
    // Rule 3 matched by content, not by default: the same folder as `G (2).disks` gives `G (2)`.
    fs::remove_file(saves.join(REGISTRY_NAME)).unwrap();
    fs::rename(&work, saves.join("G (2).disks")).unwrap();
    set.name = "G".into();
    let spec = ContentSpec::Media {
        set,
        rules: crate::media::MediaRules::new(MediaPolicy::WorkingCopy),
    };
    let id = resolve_game_identity(&identity_request_for(&spec, &saves, &states)).unwrap();
    assert_eq!((id.save_name.as_str(), id.index), ("G (2)", 2));

    // Single image over 64 MiB (sparse), moved.
    let fx = Fx::new();
    let size = FP_WHOLE_MAX + FP_EDGE;
    let old = fx.tmp.path().join("roms/old/G.st");
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    File::create(&old).unwrap().set_len(size).unwrap();
    let mut hasher = crc32fast::Hasher::new();
    let zeros = vec![0u8; FP_EDGE as usize];
    for _ in 0..(size / FP_EDGE) {
        hasher.update(&zeros);
    }
    let crc = hasher.finalize();
    let work = fx.saves().join("G.disks");
    fs::create_dir_all(&work).unwrap();
    let copy = work.join("G.st");
    File::create(&copy).unwrap().set_len(size).unwrap();
    let mut text =
        format!("emu-rust working copies 1\nset\tG.st\t\t{size}\t-\t{crc:08x}\t").into_bytes();
    escape(&path_key(&fs::canonicalize(&old).unwrap()), &mut text);
    text.push(b'\n');
    fs::write(work.join(workcopy::MANIFEST_NAME), &text).unwrap();
    let moved = fx.tmp.path().join("roms/new/G.st");
    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::rename(&old, &moved).unwrap();
    let (saves, states) = (fx.saves(), fx.states());
    let spec = media("G", &moved);
    let id = resolve_game_identity(&identity_request_for(&spec, &saves, &states)).unwrap();
    assert_eq!(
        (id.save_name.as_str(), id.index, &id.notice),
        ("G", 1, &None)
    );
    let ContentSpec::Media { set, .. } = spec else {
        unreachable!()
    };
    let prepared = prepare_media(
        &set,
        &crate::media::MediaRules::new(MediaPolicy::WorkingCopy),
        &exts,
        &saves,
    )
    .unwrap();
    assert_eq!(prepared.work_dir.as_deref(), Some(work.as_path()));
    assert_eq!(prepared.images, [copy]);
}

#[cfg(unix)]
#[test]
fn unreadable_playlist_entry_is_no_match_not_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.st");
    fs::write(&path, [1u8; 64]).unwrap();
    let mut file = SetFile::open(&path).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&path).is_ok() {
        return; // running as root: cannot make the file unreadable
    }
    assert_eq!(file.crc(), None);
    // The failure is remembered: no second read attempt.
    assert_eq!(file.crc(), None);
}

fn folder_spec(dir: &Path, name: &str, start: Option<&str>) -> ContentSpec {
    ContentSpec::Folder {
        dir: dir.to_path_buf(),
        name: name.into(),
        start: start.map(str::to_owned),
    }
}

#[test]
fn game_folders_are_identified_by_their_folder() {
    let fx = Fx::new();
    let (saves, states) = (fx.saves(), fx.states());
    let a = fx.tmp.path().join("roms/A/GAME");
    let b = fx.tmp.path().join("roms/B/GAME");
    fx.rom("A/GAME/GAME.EXE", b"MZ a");
    fx.rom("A/GAME/DATA/LEVEL.DAT", b"level");
    fx.rom("B/GAME/GAME.EXE", b"MZ b");

    // Named after the folder (`name` may already be a save name), primary = the folder; `start` plays no part.
    let spec = folder_spec(&b, "GAME (2)", Some("GAME.EXE"));
    let req = identity_request_for(&spec, &saves, &states);
    assert_eq!(req.base_name, "GAME");
    assert_eq!(req.primary, Some(b.as_path()));

    let resolve = |dir: &Path, start: Option<&str>| {
        let spec = folder_spec(dir, "ignored", start);
        resolve_game_identity(&identity_request_for(&spec, &saves, &states)).unwrap()
    };
    let first = resolve(&a, None);
    assert_eq!((first.save_name.as_str(), first.index), ("GAME", 1));
    let second = resolve(&b, None);
    assert_eq!((second.save_name.as_str(), second.index), ("GAME (2)", 2));
    assert_eq!(second.core_save_dir, saves.join("GAME (2)"));
    assert!(matches!(
        second.notice,
        Some(IdentityNotice::Homonym { .. })
    ));
    assert_eq!(resolve(&b, Some("GAME.EXE")).save_name, "GAME (2)");
    assert_eq!(resolve(&a, None).save_name, "GAME");
    // Fingerprint of the file list: size total + CRC32 (state headers).
    let (size, crc) = folder_fingerprint(&a, &SnapshotLimits::DEFAULT).unwrap();
    assert_eq!(first.game_fp(), Some(format!("{size}:{crc:08x}")));

    // Moved folder (same file list): saves follow. A changed folder at the same path keeps its identity.
    let moved = fx.tmp.path().join("roms/C/GAME");
    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::rename(&a, &moved).unwrap();
    assert_eq!(resolve(&moved, None).save_name, "GAME");
    fx.rom("B/GAME/NEW.TXT", b"new");
    let changed = resolve(&b, None);
    assert_eq!(changed.save_name, "GAME (2)");
    assert_ne!(changed.game_fp(), second.game_fp());
}

fn resolve_scoped(fx: &Fx, spec: &ContentSpec, scope: SaveScope) -> GameIdentity {
    let (saves, states) = (fx.saves(), fx.states());
    let mut req = identity_request_for(spec, &saves, &states);
    req.scope = scope;
    resolve_game_identity(&req).unwrap()
}

/// Design v5.0 §3.2: `SaveScope::Game` is the homonym branch of 2.1, forced for every game of the core.
#[test]
fn game_scope_gives_every_game_its_folder() {
    let fx = Fx::new();
    let a = fx.rom("a/Jeu.dsk", b"one");
    let b = fx.rom("b/Jeu.dsk", b"two");
    let first = resolve_scoped(&fx, &ContentSpec::File(a.clone()), SaveScope::Game);
    assert_eq!((first.save_name.as_str(), first.index), ("Jeu", 1));
    assert_eq!(first.core_save_dir, fx.saves().join("Jeu"));
    let second = resolve_scoped(&fx, &ContentSpec::File(b), SaveScope::Game);
    assert_eq!((second.save_name.as_str(), second.index), ("Jeu (2)", 2));
    assert_eq!(second.core_save_dir, fx.saves().join("Jeu (2)"));
    // Same registry entry under either scope: only the folder handed to the core differs.
    let core = resolve_scoped(&fx, &ContentSpec::File(a), SaveScope::Core);
    assert_eq!(core.save_name, first.save_name);
    assert_eq!(core.core_save_dir, fx.saves());
    // Nothing is created by the resolution itself (the emulator creates the folder before `Core::load`).
    assert!(!fx.saves().join("Jeu").exists());

    // No content: `no-game/`, still outside the registry.
    let none = resolve_scoped(&fx, &ContentSpec::NoGame, SaveScope::Game);
    assert_eq!(none.save_name, NO_GAME_NAME);
    assert_eq!(none.core_save_dir, fx.saves().join(NO_GAME_NAME));
}

#[test]
fn game_scope_survives_an_unusable_registry() {
    let fx = Fx::new();
    fs::write(fx.saves().join(REGISTRY_NAME), b"not a registry").unwrap();
    let rom = fx.rom("Jeu.dsk", b"one");
    let id = resolve_scoped(&fx, &ContentSpec::File(rom.clone()), SaveScope::Game);
    assert_eq!(id.notice, Some(IdentityNotice::RegistryUnusable));
    assert_eq!(id.core_save_dir, fx.saves().join("Jeu"));
    // `fallback_identity` (what a caller uses when the resolution fails) follows the scope too.
    let spec = ContentSpec::File(rom);
    let (saves, states) = (fx.saves(), fx.states());
    let mut req = identity_request_for(&spec, &saves, &states);
    assert_eq!(req.fallback_identity(), GameIdentity::legacy("Jeu", &saves));
    req.scope = SaveScope::Game;
    assert_eq!(req.fallback_identity().core_save_dir, saves.join("Jeu"));
}

#[test]
fn relocate_identities_without_registry_changes_nothing() {
    let fx = Fx::new();
    let moves = [(
        fx.tmp.path().join("roms/a.sfc"),
        fx.tmp.path().join("roms/snes/a.sfc"),
    )];
    let saves = fx.tmp.path().join("saves");
    for _ in 0..2 {
        let report = relocate_identities(&saves, &moves).unwrap();
        assert_eq!(report, RelocateReport::default());
    }
}

fn top_saves(fx: &Fx) -> PathBuf {
    fx.tmp.path().join("saves")
}

/// `rel` under `dir`, `/` standing for the separator of the system.
fn nested(dir: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(dir.to_path_buf(), |p, name| p.join(name))
}

fn move_rom(fx: &Fx, from: &Path, rel: &str) -> PathBuf {
    let to = nested(&fx.tmp.path().join("roms"), rel);
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::rename(from, &to).unwrap();
    to
}

#[test]
fn relocation_follows_a_moved_file_and_is_idempotent() {
    let fx = Fx::new();
    let rom = fx.rom("a.sfc", b"rom a");
    let other = fx.rom("b.sfc", b"rom b");
    let id = fx.resolve(&rom);
    fx.resolve(&other);
    let (from, to) = (rom.clone(), move_rom(&fx, &rom, "snes/a.sfc"));
    let moves = [(from, to.clone())];
    let report = relocate_identities(&top_saves(&fx), &moves).unwrap();
    assert_eq!(
        (report.registries, report.entries, report.manifests),
        (1, 1, 0)
    );
    assert!(report.skipped.is_empty());
    let after = fx.tree();
    assert_eq!(
        relocate_identities(&top_saves(&fx), &moves).unwrap(),
        RelocateReport::default()
    );
    assert_eq!(fx.tree(), after, "second run changes nothing");
    // Rule 1 now: same path, same save name, no fingerprint work or notice.
    let again = fx.resolve(&to);
    assert_eq!(
        (again.save_name, again.index, again.notice),
        (id.save_name, 1, None)
    );
}

#[test]
fn relocation_onto_an_existing_identity_is_refused() {
    let fx = Fx::new();
    let a = fx.rom("a.sfc", b"rom a");
    let b = fx.rom("b.sfc", b"rom b");
    fx.resolve(&a);
    fx.resolve(&b);
    let before = fx.registry();
    let report = relocate_identities(&top_saves(&fx), &[(a, b)]).unwrap();
    assert_eq!((report.registries, report.entries), (0, 0));
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(fx.registry(), before, "no identity overwritten");
}

#[test]
fn relocation_follows_a_moved_folder_and_rewrites_manifests() {
    let fx = Fx::new();
    let rom = fx.rom("old/Game.st", b"disk a");
    rc2_manifest(&fx.saves().join("Game.disks"), &rom, b"disk a");
    fx.resolve(&rom);
    let moved = fx.tmp.path().join("roms/new");
    fs::rename(fx.tmp.path().join("roms/old"), &moved).unwrap();
    let moves = [(fx.tmp.path().join("roms/old"), moved.clone())];
    let report = relocate_identities(&top_saves(&fx), &moves).unwrap();
    assert_eq!(
        (report.registries, report.entries, report.manifests),
        (1, 1, 1)
    );
    let want = path_key(&fs::canonicalize(moved.join("Game.st")).unwrap());
    let DirState::Manifest(Manifest { entries, .. }) =
        workcopy::inspect(&fx.saves().join("Game.disks"), |_| true).unwrap()
    else {
        panic!("manifest");
    };
    assert_eq!(entries[0].source_key(), want.as_slice());
    let id = fx.resolve(&moved.join("Game.st"));
    assert_eq!((id.save_name.as_str(), id.index), ("Game", 1));
    assert_eq!(
        relocate_identities(&top_saves(&fx), &moves).unwrap(),
        RelocateReport::default()
    );
}

/// There and back: only the paths change in the manifest of a folder made from a `.7z`.
#[test]
fn relocation_keeps_the_format_of_a_7z_folder() {
    let fx = Fx::new();
    let rom = fx.rom("old/Game.st", b"disk a");
    let folder = fx.saves().join("Game.disks");
    rc2_manifest(&folder, &rom, b"disk a");
    let path = folder.join(workcopy::MANIFEST_NAME);
    let first = String::from_utf8(fs::read(&path).unwrap()).unwrap();
    let (_, line) = first.trim_end().split_once('\n').unwrap();
    let before = format!("emu-rust working copies 2\nfolder\tOld name\t42\n{line}\t6\t0000002a\n");
    fs::write(&path, &before).unwrap();
    let (old, new) = (
        fx.tmp.path().join("roms").join("old"),
        fx.tmp.path().join("roms").join("new"),
    );
    fs::rename(&old, &new).unwrap();
    relocate_identities(&top_saves(&fx), &[(old.clone(), new.clone())]).unwrap();
    let moved = fs::read_to_string(&path).unwrap();
    assert_ne!(moved, before);
    assert!(moved.starts_with("emu-rust working copies 2\nfolder\tOld name\t42\nset\t"));
    assert!(moved.ends_with("\t6\t0000002a\n"));
    fs::rename(&new, &old).unwrap();
    relocate_identities(&top_saves(&fx), &[(new, old)]).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn hidden_names_of_the_working_copies_take_no_game_name() {
    let fx = Fx::new();
    for name in [
        ".G.disks.lock",
        ".G.new-12",
        ".G.disks.evicted-12-0",
        ".G.disks.reset",
        "..G.disks.reset.tmp-12",
    ] {
        fs::create_dir(fx.saves().join(name)).unwrap();
    }
    fs::create_dir(fx.saves().join(".H.disks")).unwrap();
    let radicals = Radicals::list(&fx.saves(), &fx.states()).unwrap();
    assert_eq!(radicals.0, [".h.disks"]);
}

#[test]
fn an_unreadable_registry_is_skipped_untouched() {
    let fx = Fx::new();
    fs::write(fx.saves().join(REGISTRY_NAME), b"garbage").unwrap();
    let moves = [(fx.tmp.path().join("roms/a"), fx.tmp.path().join("roms/b"))];
    let report = relocate_identities(&top_saves(&fx), &moves).unwrap();
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(fx.registry(), b"garbage");
}

#[cfg(unix)]
#[test]
fn relocation_with_a_root_under_a_symlink() {
    let fx = Fx::new();
    let real = fx.tmp.path().join("real");
    fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, fx.tmp.path().join("link")).unwrap();
    let rom = real.join("a.sfc");
    fs::write(&rom, b"rom").unwrap();
    // Identity is recorded from the canonical path; the caller speaks through the link.
    fx.resolve(&rom);
    fs::create_dir_all(real.join("snes")).unwrap();
    fs::rename(&rom, real.join("snes/a.sfc")).unwrap();
    let link = fx.tmp.path().join("link");
    let moves = [(link.join("a.sfc"), link.join("snes/a.sfc"))];
    let report = relocate_identities(&top_saves(&fx), &moves).unwrap();
    assert_eq!(report.entries, 1);
    let id = fx.resolve(&real.join("snes/a.sfc"));
    assert_eq!((id.save_name.as_str(), id.index, id.notice), ("a", 1, None));
}

#[test]
fn a_new_file_at_the_old_place_does_not_steal_the_moved_game_saves() {
    let fx = Fx::new();
    let rom = fx.rom("Game.sfc", b"first game");
    let id = fx.resolve(&rom);
    assert_eq!(id.save_name, "Game");
    let srm = fx.saves().join("Game.srm");
    fs::write(&srm, b"progress").unwrap();
    let to = move_rom(&fx, &rom, "snes/Game.sfc");
    relocate_identities(&top_saves(&fx), &[(rom.clone(), to.clone())]).unwrap();
    // Another game dropped under the same name where the first one was.
    fs::write(&rom, b"another game").unwrap();
    let thief = fx.resolve(&rom);
    assert_ne!(thief.save_name, "Game");
    assert_eq!(thief.index, 2);
    let moved = fx.resolve(&to);
    assert_eq!((moved.save_name.as_str(), moved.index), ("Game", 1));
    assert_eq!(fs::read(&srm).unwrap(), b"progress");
}

/// Manifest of a C64 set whose two disks are members of the same zip (`Maniac Mansion.zip`).
fn zip_members_manifest(work: &Path, sources: &[(&str, &str, &Path)]) {
    fs::create_dir_all(work).unwrap();
    let mut text = b"emu-rust working copies 1\n".to_vec();
    for (copy, member, src) in sources {
        text.extend_from_slice(
            format!(
                "set\t{copy}\t{member}\t3\t-\t{:08x}\t",
                crc32fast::hash(b"zip")
            )
            .as_bytes(),
        );
        escape(&path_key(&fs::canonicalize(src).unwrap()), &mut text);
        text.push(b'\n');
        fs::write(work.join(copy), b"progress").unwrap();
    }
    fs::write(work.join(workcopy::MANIFEST_NAME), &text).unwrap();
}

fn manifest_sources(work: &Path) -> Vec<Vec<u8>> {
    let DirState::Manifest(Manifest { entries, .. }) = workcopy::inspect(work, |_| true).unwrap()
    else {
        panic!("manifest");
    };
    entries.iter().map(|e| e.source_key().to_vec()).collect()
}

fn canonical_key(path: &Path) -> Vec<u8> {
    path_key(&fs::canonicalize(path).unwrap())
}

#[test]
fn manifest_entries_sharing_a_zip_move_together_and_back() {
    let fx = Fx::new();
    let zip = fx.rom("Maniac Mansion.zip", b"zip");
    let work = fx.saves().join("MANIACD0_04577_01.disks");
    zip_members_manifest(
        &work,
        &[
            ("MANIACD0.d64", "MANIACD0.d64", &zip),
            ("MANIACD1.d64", "MANIACD1.d64", &zip),
        ],
    );
    let to = move_rom(&fx, &zip, "c64/Maniac Mansion.zip");
    let report = relocate_identities(&top_saves(&fx), &[(zip.clone(), to.clone())]).unwrap();
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!(report.manifests, 1);
    assert_eq!(manifest_sources(&work), vec![canonical_key(&to); 2]);
    // Undo (the reverse move): both entries come back together.
    fs::rename(&to, &zip).unwrap();
    let report = relocate_identities(&top_saves(&fx), &[(to, zip.clone())]).unwrap();
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!(report.manifests, 1);
    assert_eq!(manifest_sources(&work), vec![canonical_key(&zip); 2]);
}

fn registry_entry(save_name: &str, path: &Path) -> Entry {
    Entry {
        save_name: save_name.to_owned(),
        base: save_name.to_owned(),
        index: 1,
        legacy: false,
        size: 3,
        mtime: None,
        crc: 0,
        path: canonical_key(path),
    }
}

fn registry_sources(fx: &Fx) -> Vec<Vec<u8>> {
    let Registry::Entries(entries) = read_registry(&fx.saves().join(REGISTRY_NAME)).unwrap() else {
        panic!("registry");
    };
    entries.into_iter().map(|e| e.path).collect()
}

#[test]
fn registry_entries_sharing_a_source_move_together_and_back() {
    let fx = Fx::new();
    let zip = fx.rom("Maniac Mansion.zip", b"zip");
    write_registry(
        &fx.saves().join(REGISTRY_NAME),
        &[
            registry_entry("MANIACD0", &zip),
            registry_entry("MANIACD1", &zip),
        ],
    )
    .unwrap();
    let to = move_rom(&fx, &zip, "c64/Maniac Mansion.zip");
    let report = relocate_identities(&top_saves(&fx), &[(zip.clone(), to.clone())]).unwrap();
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!((report.registries, report.entries), (1, 2));
    assert_eq!(registry_sources(&fx), vec![canonical_key(&to); 2]);
    fs::rename(&to, &zip).unwrap();
    let report = relocate_identities(&top_saves(&fx), &[(to, zip.clone())]).unwrap();
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!((report.registries, report.entries), (1, 2));
    assert_eq!(registry_sources(&fx), vec![canonical_key(&zip); 2]);
}

#[test]
fn a_target_held_by_another_source_is_still_refused_without_absolute_path() {
    let fx = Fx::new();
    let a = fx.rom("a.zip", b"zip");
    let b = fx.rom("b.zip", b"zip");
    let work = fx.saves().join("Set.disks");
    zip_members_manifest(&work, &[("D0.d64", "D0.d64", &a), ("D1.d64", "D1.d64", &b)]);
    write_registry(
        &fx.saves().join(REGISTRY_NAME),
        &[registry_entry("A", &a), registry_entry("B", &b)],
    )
    .unwrap();
    let (manifest_before, registry_before) = (manifest_sources(&work), fx.registry());
    let report = relocate_identities(&top_saves(&fx), &[(a.clone(), b.clone())]).unwrap();
    assert_eq!(
        (report.registries, report.entries, report.manifests),
        (0, 0, 0)
    );
    assert_eq!(report.skipped.len(), 2, "{:?}", report.skipped);
    assert_eq!(manifest_sources(&work), manifest_before);
    assert_eq!(fx.registry(), registry_before);
    let root = fs::canonicalize(fx.tmp.path()).unwrap();
    for (_, why) in &report.skipped {
        assert!(why.contains("(b.zip)"), "{why}");
        assert!(
            !why.contains(&*root.to_string_lossy()),
            "absolute path leaked: {why}"
        );
        assert!(
            !why.contains(&*fx.tmp.path().to_string_lossy()),
            "absolute path leaked: {why}"
        );
    }
}

/// Manifest written straight from raw source keys (paths that may not exist), each with the CRC32 of its source.
fn keys_manifest(work: &Path, sources: &[(&str, &[u8], u32)]) {
    fs::create_dir_all(work).unwrap();
    let mut text = b"emu-rust working copies 1\n".to_vec();
    for (copy, key, crc) in sources {
        text.extend_from_slice(format!("set\t{copy}\t{copy}\t3\t-\t{crc:08x}\t").as_bytes());
        escape(key, &mut text);
        text.push(b'\n');
        fs::write(work.join(copy), b"progress").unwrap();
    }
    fs::write(work.join(workcopy::MANIFEST_NAME), &text).unwrap();
}

fn key_entry(save_name: &str, key: &[u8], crc: u32) -> Entry {
    Entry {
        save_name: save_name.to_owned(),
        base: save_name.to_owned(),
        index: 1,
        legacy: false,
        size: 3,
        mtime: None,
        crc,
        path: key.to_vec(),
    }
}

/// State left by the tidying of a build without the shared-source fix: one disk of the zip already recorded on
/// the destination, the other still on the source.
fn damaged_maniac(fx: &Fx, first: &[u8], second: &[u8]) -> PathBuf {
    let work = fx.saves().join("MANIACD0_04577_01.disks");
    let crc = crc32fast::hash(b"zip");
    keys_manifest(
        &work,
        &[("MANIACD0.d64", first, crc), ("MANIACD1.d64", second, crc)],
    );
    work
}

#[test]
fn a_stale_entry_already_on_the_destination_joins_the_moved_zip() {
    let fx = Fx::new();
    let zip = fx.rom("Maniac Mansion.zip", b"zip");
    let roms = fs::canonicalize(fx.tmp.path().join("roms")).unwrap();
    let src = path_key(&roms.join("Maniac Mansion.zip"));
    let dest = path_key(&roms.join("c64/Maniac Mansion.zip"));
    let work = damaged_maniac(&fx, &dest, &src);
    let to = move_rom(&fx, &zip, "c64/Maniac Mansion.zip");
    let report = relocate_identities(&top_saves(&fx), &[(zip, to)]).unwrap();
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!(
        (report.registries, report.entries, report.manifests),
        (0, 0, 1)
    );
    assert_eq!(manifest_sources(&work), vec![dest.clone(); 2]);
}

#[test]
fn undoing_from_the_damaged_state_rejoins_the_stale_entry() {
    let fx = Fx::new();
    let zip = fx.rom("c64/Maniac Mansion.zip", b"zip");
    let roms = fs::canonicalize(fx.tmp.path().join("roms")).unwrap();
    let src = path_key(&roms.join("Maniac Mansion.zip"));
    let dest = path_key(&roms.join("c64/Maniac Mansion.zip"));
    // The undo moves the file back from c64/ while the second disk was never moved there.
    let work = damaged_maniac(&fx, &dest, &src);
    let back = move_rom(&fx, &zip, "Maniac Mansion.zip");
    let report = relocate_identities(&top_saves(&fx), &[(zip, back)]).unwrap();
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!(
        (report.registries, report.entries, report.manifests),
        (0, 0, 1)
    );
    assert_eq!(manifest_sources(&work), vec![src.clone(); 2]);
}

#[test]
fn the_registry_never_joins_two_identities_of_the_same_content() {
    // Two identical copies: Sonic on md/Sonic.md, Sonic (2) on roms/Sonic.md; md/Sonic.md then deleted by the
    // user, and the tidying moves roms/Sonic.md there. The entry on md/ is another game, not a stale record.
    let fx = Fx::new();
    let rom = fx.rom("Sonic.md", b"sonic");
    let roms = fs::canonicalize(fx.tmp.path().join("roms")).unwrap();
    let (src, dest) = (
        path_key(&roms.join("Sonic.md")),
        path_key(&roms.join("md/Sonic.md")),
    );
    write_registry(
        &fx.saves().join(REGISTRY_NAME),
        &[
            key_entry("Sonic", &dest, 7),
            key_entry("Sonic (2)", &src, 7),
        ],
    )
    .unwrap();
    let before = fx.registry();
    let to = move_rom(&fx, &rom, "md/Sonic.md");
    let report = relocate_identities(&top_saves(&fx), &[(rom, to)]).unwrap();
    assert_eq!((report.registries, report.entries), (0, 0));
    assert_eq!(report.skipped.len(), 1, "{:?}", report.skipped);
    assert_eq!(fx.registry(), before, "Sonic (2) keeps its own path");
}

#[test]
fn an_entry_on_the_destination_with_another_content_is_still_refused() {
    let fx = Fx::new();
    let zip = fx.rom("a.zip", b"zip");
    let roms = fs::canonicalize(fx.tmp.path().join("roms")).unwrap();
    let src = path_key(&roms.join("a.zip"));
    let dest = path_key(&nested(&roms, "c64/a.zip"));
    let work = fx.saves().join("Set.disks");
    let crc = crc32fast::hash(b"zip");
    keys_manifest(&work, &[("D0.d64", &dest, crc ^ 1), ("D1.d64", &src, crc)]);
    write_registry(
        &fx.saves().join(REGISTRY_NAME),
        &[key_entry("A", &dest, 8), key_entry("B", &src, 7)],
    )
    .unwrap();
    let (manifest_before, registry_before) = (manifest_sources(&work), fx.registry());
    let to = move_rom(&fx, &zip, "c64/a.zip");
    let report = relocate_identities(&top_saves(&fx), &[(zip, to)]).unwrap();
    assert_eq!(
        (report.registries, report.entries, report.manifests),
        (0, 0, 0)
    );
    assert_eq!(report.skipped.len(), 2, "{:?}", report.skipped);
    assert_eq!(manifest_sources(&work), manifest_before);
    assert_eq!(fx.registry(), registry_before);
}

mod plan_moves_tests {
    use super::super::{fold_windows_key, plan_moves};

    fn fold(k: &[u8]) -> Vec<u8> {
        fold_windows_key(&String::from_utf8_lossy(k)).into_bytes()
    }

    fn plan(olds: &[&str], news: &[Option<&str>]) -> Vec<bool> {
        let olds: Vec<&[u8]> = olds.iter().map(|s| s.as_bytes()).collect();
        let news: Vec<Option<Vec<u8>>> = news
            .iter()
            .map(|n| n.map(|s| s.as_bytes().to_vec()))
            .collect();
        plan_moves(&olds, &news, fold, |_, _| false)
    }

    #[test]
    fn stale_holders_are_joined_only_when_all_are_stale() {
        let olds: [&[u8]; 3] = [b"y", b"z", b"y"];
        let news = [None, Some(b"y".to_vec()), None];
        assert_eq!(
            plan_moves(&olds, &news, fold, |_, _| true),
            [false, true, false]
        );
        assert_eq!(plan_moves(&olds, &news, fold, |h, _| h == 0), [false; 3]);
        assert_eq!(plan_moves(&olds, &news, fold, |_, _| false), [false; 3]);
        // Once joined, the key belongs to the mover's source: another source is refused.
        let olds: [&[u8]; 3] = [b"y", b"z", b"w"];
        let news = [None, Some(b"y".to_vec()), Some(b"y".to_vec())];
        assert_eq!(
            plan_moves(&olds, &news, fold, |_, _| true),
            [false, true, false]
        );
    }

    #[test]
    fn case_only_move_is_not_a_collision() {
        assert_eq!(
            plan(&[r"C:\SNES\jeu.sfc"], &[Some(r"C:\snes\jeu.sfc")]),
            [true]
        );
    }

    #[test]
    fn chain_and_swap_are_applied() {
        assert_eq!(plan(&["a", "b"], &[Some("b"), Some("c")]), [true, true]);
        assert_eq!(plan(&["b", "a"], &[Some("c"), Some("b")]), [true, true]);
        assert_eq!(plan(&["a", "b"], &[Some("b"), Some("a")]), [true, true]);
    }

    #[test]
    fn real_collisions_are_refused() {
        // Onto an entry that stays.
        assert_eq!(plan(&["a", "b"], &[Some("b"), None]), [false, false]);
        // Two entries onto the same target: the first wins.
        assert_eq!(plan(&["a", "b"], &[Some("c"), Some("c")]), [true, false]);
    }

    #[test]
    fn entries_of_one_source_follow_it_together() {
        assert_eq!(plan(&["z", "z"], &[Some("y"), Some("y")]), [true, true]);
        // Case-folded duplicates of one source (Windows).
        assert_eq!(
            plan(
                &[r"C:\a.zip", r"c:\A.ZIP"],
                &[Some(r"C:\c64\a.zip"), Some(r"c:\C64\A.ZIP")]
            ),
            [true, true]
        );
        // Chain through a shared source.
        assert_eq!(
            plan(&["z", "z", "y"], &[Some("y"), Some("y"), Some("x")]),
            [true; 3]
        );
    }

    #[test]
    fn entries_of_one_source_are_refused_together() {
        assert_eq!(
            plan(&["z", "z", "y"], &[Some("y"), Some("y"), None]),
            [false; 3]
        );
        // Another source took the target first.
        assert_eq!(
            plan(&["w", "z", "z"], &[Some("y"), Some("y"), Some("y")]),
            [true, false, false]
        );
    }

    #[test]
    fn refused_move_does_not_free_its_old_path() {
        assert_eq!(
            plan(&["a", "b", "c"], &[Some("c"), Some("a"), None]),
            [false; 3]
        );
        assert_eq!(
            plan(&["b", "a", "c"], &[Some("a"), Some("c"), None]),
            [false; 3]
        );
    }

    #[test]
    fn final_keys_are_unique_for_any_small_table() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..5000 {
            let n = 1 + next(6) as usize;
            let olds: Vec<String> = (0..n).map(|i| format!("p{i}")).collect();
            let news: Vec<Option<String>> = (0..n)
                .map(|_| match next(7) {
                    6 => None,
                    k => Some(format!("p{k}")),
                })
                .collect();
            let o: Vec<&str> = olds.iter().map(String::as_str).collect();
            let nw: Vec<Option<&str>> = news.iter().map(|x| x.as_deref()).collect();
            let ok = plan(&o, &nw);
            let finals: Vec<&str> = (0..n)
                .map(|i| if ok[i] { nw[i].unwrap() } else { o[i] })
                .collect();
            let set: std::collections::HashSet<_> = finals.iter().collect();
            assert_eq!(set.len(), n, "{o:?} -> {nw:?} gave {finals:?}");
        }
    }

    #[test]
    fn sources_keep_distinct_targets_and_entries_follow_their_source() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..5000 {
            let sources = 1 + next(5) as usize;
            // Where each source goes (moved_key is a function of the source).
            let dest: Vec<Option<String>> = (0..sources)
                .map(|_| match next(7) {
                    6 => None,
                    k => Some(format!("p{k}")),
                })
                .collect();
            let n = 1 + next(7) as usize;
            let owner: Vec<usize> = (0..n).map(|_| next(sources as u64) as usize).collect();
            let olds: Vec<String> = owner.iter().map(|s| format!("p{s}")).collect();
            let o: Vec<&str> = olds.iter().map(String::as_str).collect();
            let nw: Vec<Option<&str>> = owner.iter().map(|&s| dest[s].as_deref()).collect();
            let ok = plan(&o, &nw);
            let finals: Vec<&str> = (0..n)
                .map(|i| if ok[i] { nw[i].unwrap() } else { o[i] })
                .collect();
            for i in 0..n {
                for j in 0..n {
                    assert_eq!(
                        owner[i] == owner[j],
                        finals[i] == finals[j],
                        "{o:?} -> {nw:?} gave {finals:?}"
                    );
                }
            }
        }
    }
}

/// The copies are read again by their content at the next launch: nothing is lost by leaving them.
#[test]
fn working_copies_in_use_are_left_by_the_tidying() {
    use crate::work_lock::{Attempt, GameLocks, Mode};
    let fx = Fx::new();
    let zip = fx.rom("a.zip", b"zip");
    let roms = fs::canonicalize(fx.tmp.path().join("roms")).unwrap();
    let src = path_key(&roms.join("a.zip"));
    let dest = path_key(&nested(&roms, "c64/a.zip"));
    // The second folder of « Set », or the first of « Set (2) »: both may be playing.
    let work = fx.saves().join("Set (2).disks");
    keys_manifest(&work, &[("a.d64", &src, crc32fast::hash(b"zip"))]);
    let to = move_rom(&fx, &zip, "c64/a.zip");
    let moves = [(zip, to)];
    for game in ["Set", "Set (2)"] {
        let Attempt::Held(playing) =
            GameLocks::try_acquire(&fx.saves(), &[game.to_owned()], Mode::Shared)
        else {
            panic!("not free");
        };
        let report = relocate_identities(&top_saves(&fx), &moves).unwrap();
        assert_eq!(report.manifests, 0);
        assert_eq!(report.skipped.len(), 1, "{:?}", report.skipped);
        assert!(report.skipped[0].1.contains("autre fenêtre"));
        assert_eq!(manifest_sources(&work), vec![src.clone()]);
        drop(playing);
    }
    let report = relocate_identities(&top_saves(&fx), &moves).unwrap();
    assert_eq!(report.manifests, 1);
    assert_eq!(manifest_sources(&work), vec![dest]);
}

/// A folder made from a `.7z` may be deleted by another window at any time: not rewritten without its lock.
#[test]
fn working_copies_that_cannot_be_locked_are_said_as_such() {
    let fx = Fx::new();
    let zip = fx.rom("a.7z", b"7z");
    let roms = fs::canonicalize(fx.tmp.path().join("roms")).unwrap();
    let src = path_key(&roms.join("a.7z"));
    let work = fx.saves().join("Set.disks");
    fs::create_dir_all(&work).unwrap();
    let mut text =
        b"emu-rust working copies 2\nfolder\tSet\t12\nset\ta.st\ta.st\t2\t-\t00000001\t".to_vec();
    escape(&src, &mut text);
    text.extend_from_slice(b"\t1\t00000001\n");
    fs::write(work.join(workcopy::MANIFEST_NAME), &text).unwrap();
    // A folder in place of the lock.
    fs::create_dir(fx.saves().join(".Set.disks.lock")).unwrap();
    let to = move_rom(&fx, &zip, "st/a.7z");
    let report = relocate_identities(&top_saves(&fx), &[(zip, to)]).unwrap();
    assert_eq!(report.manifests, 0);
    assert_eq!(report.skipped.len(), 1, "{:?}", report.skipped);
    let why = &report.skipped[0].1;
    assert!(why.contains("verrou") && !why.contains("fenêtre"), "{why}");
    assert_eq!(fs::read(work.join(workcopy::MANIFEST_NAME)).unwrap(), text);
}

/// Everything under the fixture (folders, contents, modification times).
fn snapshot(fx: &Fx) -> BTreeMap<PathBuf, (Option<Vec<u8>>, SystemTime)> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![fx.tmp.path().to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in fs::read_dir(&dir).unwrap() {
            let path = e.unwrap().path();
            let meta = fs::metadata(&path).unwrap();
            // Windows refuses to read a locked file through another handle: the length of a lock file, which is
            // never written, stands for its content.
            let data = meta.is_file().then(|| {
                if path.extension().is_some_and(|e| e == "lock") {
                    meta.len().to_le_bytes().to_vec()
                } else {
                    fs::read(&path).unwrap()
                }
            });
            if meta.is_dir() {
                dirs.push(path.clone());
            }
            out.insert(path, (data, meta.modified().unwrap()));
        }
    }
    out
}

/// [`preview_save_name`], checked to leave everything as it was.
fn preview(fx: &Fx, spec: &ContentSpec) -> SaveNamePreview {
    let (saves, states) = (fx.saves(), fx.states());
    let before = snapshot(fx);
    let preview = preview_save_name(&identity_request_for(spec, &saves, &states));
    assert_eq!(snapshot(fx), before, "a preview writes nothing");
    preview
}

fn preview_rom(fx: &Fx, rom: &Path) -> SaveNamePreview {
    preview(fx, &ContentSpec::File(rom.to_path_buf()))
}

fn named(name: &str) -> SaveNamePreview {
    SaveNamePreview::Name(name.into())
}

fn homonym(save_name: &str, inherits_from: Option<&str>) -> SaveNamePreview {
    SaveNamePreview::Homonym {
        save_name: save_name.into(),
        inherits_from: inherits_from.map(str::to_owned),
    }
}

fn undecided(likely: Option<&str>) -> SaveNamePreview {
    SaveNamePreview::Undecided {
        likely: likely.map(str::to_owned),
    }
}

#[test]
fn preview_gives_the_registered_name() {
    let fx = Fx::new();
    let a = fx.rom("a/Game.bin", b"a");
    let b = fx.rom("b/Game.bin", b"b");
    fx.resolve(&a);
    fx.resolve(&b);
    assert_eq!(preview_rom(&fx, &a), named("Game"));
    assert_eq!(preview_rom(&fx, &b), named("Game (2)"));
    // Another content at the same path is still the same game.
    fs::write(&b, b"patched").unwrap();
    assert_eq!(preview_rom(&fx, &b), named("Game (2)"));
    assert_eq!(fx.resolve(&b).save_name, "Game (2)");
}

/// The preview, checked against the launch that follows it.
fn preview_then_launch(fx: &Fx, rom: &Path) -> SaveNamePreview {
    let preview = preview_rom(fx, rom);
    let id = fx.resolve(rom);
    let launched = if id.notice.is_some() {
        homonym(
            &id.save_name,
            id.inherits_legacy().then_some(id.base_name()),
        )
    } else {
        named(&id.save_name)
    };
    assert_eq!(preview, launched, "{}", rom.display());
    assert_eq!(
        preview_rom(fx, rom),
        named(&id.save_name),
        "once attributed"
    );
    preview
}

#[test]
fn preview_of_a_new_game_says_whether_the_bare_name_is_free() {
    let fx = Fx::new();
    let a = fx.rom("a/Game.bin", b"a");
    let b = fx.rom("b/game.bin", b"b");
    let c = fx.rom("c/Game.bin", b"c");
    assert_eq!(preview_then_launch(&fx, &a), named("Game"));
    assert_eq!(preview_then_launch(&fx, &b), homonym("game (2)", None));
    // A foreign file is skipped, as at launch.
    fs::write(fx.states().join("Game (3).state1"), b"x").unwrap();
    assert_eq!(preview_then_launch(&fx, &c), homonym("Game (4)", None));
}

#[test]
fn preview_says_when_a_homonym_will_inherit_the_shared_options() {
    let fx = Fx::new();
    let a = fx.rom("a/Twin.bin", b"aaaa");
    let b = fx.rom("b/Twin.bin", b"bbbb");
    fs::write(fx.saves().join("Twin.srm"), b"shared").unwrap();
    // The first game of a 2.0 name adopts its files.
    assert_eq!(preview_then_launch(&fx, &a), named("Twin"));
    assert_eq!(
        preview_then_launch(&fx, &b),
        homonym("Twin (2)", Some("Twin"))
    );
}

#[test]
fn preview_of_a_moved_game_is_undecided() {
    let fx = Fx::new();
    let rom = fx.rom("old/Game.bin", b"content");
    fx.resolve(&rom);
    // Same name and size, recorded file gone: moved, unless the content differs.
    let moved = move_rom(&fx, &rom, "new/Game.bin");
    assert_eq!(preview_rom(&fx, &moved), undecided(Some("Game")));
    // Renamed, or another game of the same size: not told apart, no name suggested.
    let renamed = move_rom(&fx, &moved, "new/Fixed.bin");
    let other = fx.rom("new/Other.bin", b"CONTENT");
    assert_eq!(preview_rom(&fx, &renamed), undecided(None));
    assert_eq!(preview_rom(&fx, &other), undecided(None));
    // Another size cannot be the recorded game.
    let sized = fx.rom("new/Sized.bin", b"longer content");
    assert_eq!(preview_then_launch(&fx, &sized), named("Sized"));
    assert_eq!(fx.resolve(&other).save_name, "Other");
    assert_eq!(fx.resolve(&renamed).save_name, "Game");
    // The recorded file is back in place: nothing is in doubt any more.
    let last = fx.rom("new/Last.bin", b"CoNtEnT");
    assert_eq!(preview_then_launch(&fx, &last), named("Last"));
}

#[test]
fn preview_suggests_no_name_when_two_moved_homonyms_match() {
    let fx = Fx::new();
    let a = fx.rom("a/Game.bin", b"aaaa");
    let b = fx.rom("b/Game.bin", b"bbbb");
    fx.resolve(&a);
    fx.resolve(&b);
    move_rom(&fx, &a, "new/a/Game.bin");
    let b = move_rom(&fx, &b, "new/b/Game.bin");
    assert_eq!(preview_rom(&fx, &b), undecided(None));
    assert_eq!(fx.resolve(&b).save_name, "Game (2)");
}

#[test]
fn preview_of_a_game_folder_follows_the_same_rules() {
    let fx = Fx::new();
    fx.rom("a/Quest/GO.EXE", b"exe");
    fx.rom("b/Quest/GO.EXE", b"other");
    let gone = fx.rom("Gone.bin", b"exe");
    fx.resolve(&gone);
    fs::remove_file(&gone).unwrap();
    let roms = fx.tmp.path().join("roms");
    let (a, b) = (roms.join("a").join("Quest"), roms.join("b").join("Quest"));
    let launch =
        |dir: &Path| resolve_scoped(&fx, &folder_spec(dir, "Quest", None), SaveScope::Core);
    let look = |dir: &Path| preview(&fx, &folder_spec(dir, "Quest", None));
    // A file that is gone is never a moved folder.
    assert_eq!(look(&a), named("Quest"));
    assert_eq!(launch(&a).save_name, "Quest");
    assert_eq!(look(&a), named("Quest"));
    assert_eq!(look(&b), homonym("Quest (2)", None));
    let moved = roms.join("Quest");
    fs::rename(&a, &moved).unwrap();
    assert_eq!(look(&moved), undecided(Some("Quest")));
    assert_eq!(launch(&moved).save_name, "Quest");
}

#[test]
fn preview_finds_a_2_0_working_copy_folder_by_its_source_path() {
    let fx = Fx::new();
    let a = fx.rom("Jeu1/Game.st", b"disk a");
    let b = fx.rom("Jeu2/Game.st", b"longer disk b");
    rc2_manifest(&fx.saves().join("Game.disks"), &a, b"disk a");
    rc2_manifest(&fx.saves().join("Game (2).disks"), &b, b"longer disk b");
    // `Game.disks` keeps the bare name for its owner, not launched yet.
    let c = fx.rom("Jeu3/Game.st", b"yet another disk");
    assert_eq!(preview_rom(&fx, &c), homonym("Game (3)", Some("Game")));
    assert_eq!(
        preview_then_launch(&fx, &b),
        homonym("Game (2)", Some("Game"))
    );
    assert_eq!(preview_then_launch(&fx, &a), named("Game"));
}

#[test]
fn preview_does_not_tell_floppies_of_one_size_apart() {
    let fx = Fx::new();
    let a = fx.rom("Jeu1/Game.st", b"disk a");
    let b = fx.rom("Jeu2/Game.st", b"disk b");
    let c = fx.rom("Jeu3/Game.st", b"disk c");
    rc2_manifest(&fx.saves().join("Game.disks"), &a, b"disk a");
    // The source of the folder is still there: most likely another game.
    assert_eq!(preview_rom(&fx, &c), undecided(None));
    // Its own path in a later folder: only an identical first game could change the launch.
    rc2_manifest(&fx.saves().join("Game (2).disks"), &b, b"disk b");
    assert_eq!(preview_rom(&fx, &b), undecided(Some("Game (2)")));
    assert_eq!(fx.resolve(&b).save_name, "Game (2)");

    // Source gone: most likely this game, moved since 2.0.
    let fx = Fx::new();
    let old = fx.rom("old/Game.st", b"disk c");
    rc2_manifest(&fx.saves().join("Game (2).disks"), &old, b"disk c");
    let moved = move_rom(&fx, &old, "new/Game.st");
    assert_eq!(preview_rom(&fx, &moved), undecided(Some("Game (2)")));
    assert_eq!(fx.resolve(&moved).save_name, "Game (2)");
}

#[test]
fn preview_without_a_usable_registry_gives_the_name_of_the_launch() {
    // No folder of the core at all: none is created.
    let fx = Fx::new();
    let rom = fx.rom("a/Game.bin", b"rom");
    fs::remove_dir(fx.saves()).unwrap();
    fs::remove_dir(fx.states()).unwrap();
    assert_eq!(preview_rom(&fx, &rom), named("Game"));
    assert!(!fx.saves().exists() && !fx.states().exists());

    // Damaged, of a later version, oversized: 2.0 name, even for a homonym, and no `.corrupt-` copy.
    let other = fx.rom("b/Game.bin", b"other");
    for content in [
        b"garbage\n".to_vec(),
        b"emu-rust games 2\n".to_vec(),
        vec![b'x'; MAX_REGISTRY_BYTES + 1],
    ] {
        fs::create_dir_all(fx.saves()).unwrap();
        fs::write(fx.saves().join(REGISTRY_NAME), content).unwrap();
        assert_eq!(preview_rom(&fx, &other), named("Game"));
        assert_eq!(fx.resolve(&other).save_name, "Game");
        fs::remove_dir_all(fx.saves()).unwrap();
    }
    fs::create_dir_all(fx.saves().join(REGISTRY_NAME)).unwrap();
    assert_eq!(preview_rom(&fx, &other), named("Game"));
    assert_eq!(fx.resolve(&other).save_name, "Game");
}

#[test]
fn preview_without_a_game_file_gives_the_bare_name() {
    let fx = Fx::new();
    let missing = fx.tmp.path().join("roms").join("Gone.bin");
    assert_eq!(preview_rom(&fx, &missing), named("Gone"));
    assert!(fx.try_resolve(&missing).is_err());
    assert_eq!(preview(&fx, &ContentSpec::NoGame), named("no-game"));
}

/// Would block for ever if the preview took the lock.
#[test]
fn preview_does_not_wait_for_a_launch_in_progress() {
    let fx = Fx::new();
    let rom = fx.rom("Game.bin", b"rom");
    fx.resolve(&rom);
    let _lock = RegistryLock::acquire(&fx.saves()).unwrap();
    assert_eq!(preview_rom(&fx, &rom), named("Game"));
}

#[cfg(unix)]
#[test]
fn preview_never_opens_the_game_file() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    let old = fx.rom("old/Game.bin", b"content");
    let twin = fx.rom("b/Game.bin", b"another content");
    fx.resolve(&old);
    let moved = move_rom(&fx, &old, "new/Game.bin");
    for rom in [&moved, &twin] {
        fs::set_permissions(rom, fs::Permissions::from_mode(0o000)).unwrap();
    }
    if File::open(&moved).is_ok() {
        return; // root reads everything
    }
    let (saves, states) = (fx.saves(), fx.states());
    let look = |rom: &Path| {
        let spec = ContentSpec::File(rom.to_path_buf());
        preview_save_name(&identity_request_for(&spec, &saves, &states))
    };
    assert_eq!(look(&moved), undecided(Some("Game")));
    assert_eq!(look(&twin), homonym("Game (2)", None));
}
