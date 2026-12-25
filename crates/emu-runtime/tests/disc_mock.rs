// `EnvGuard` calls `std::env::set_var`, which is `unsafe` (edition 2024).
#![cfg_attr(unix, allow(unsafe_code))]
//! A CD in a `.zip` or a `.7z` (design v8.1 §9.3): found, extracted, played with the mock core. The first part needs no
//! core and runs on every system. Hostile archives and interruptions are in `src/disc_copy/tests.rs`.

#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use emu_runtime::{
    ArchiveError, ContentSpec, DiscEntry, DiscExtraction, DiscLookup, DiscOffer, DiscSource,
    ExtractedDisc, FixedCue, PrepareOptions, RuntimeError, SaveNamePreview, SaveScope,
    UnprotectedCopy, clear_extracted_discs, extract_disc, extracted_discs, find_disc,
    identity_request_for, needs_preparation, preview_save_name, resolve_game_identity,
};
use test_dir::TestDir;

const CUE: &[u8] = b"FILE \"TRACK 1.BIN\" BINARY\n  TRACK 01 MODE1/2352\n";
const FIXED: &[u8] = b"FILE \"Track 1.bin\" BINARY\n  TRACK 01 MODE1/2352\n";
const TRACK: &[u8] = b"synthetic track, no game here";

const KINDS: [&str; 2] = ["zip", "7z"];

/// `<inner>.cue` and its track, in a folder.
fn pack(kind: &str, inner: &str, track: &[u8]) -> Vec<u8> {
    let cue = format!("{inner}/{inner}.cue");
    let bin = format!("{inner}/Track 1.bin");
    let files = [("readme.txt", &b"hello"[..]), (&bin, track), (&cue, CUE)];
    if kind == "7z" {
        return sevenz::write(sevenz::Method::Lzma2, true, &files, &[inner]);
    }
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, data) in files {
        writer.start_file(name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn fix(cue: &[u8], tracks: &[(String, String)]) -> Result<FixedCue, String> {
    assert_eq!(cue, CUE);
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].1, "Track 1.bin");
    Ok(FixedCue {
        text: FIXED.to_vec(),
        cited: vec![0],
    })
}

struct Bench {
    root: TestDir,
    cancel: AtomicBool,
    /// The whole cache.
    bytes: u64,
}

impl Bench {
    fn new() -> Self {
        Self {
            root: TestDir::new(),
            cancel: AtomicBool::new(false),
            bytes: 1_000_000,
        }
    }

    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn options(&self) -> PrepareOptions {
        let data = self.root.path().join("data");
        PrepareOptions {
            save_dir: data.join("saves"),
            cache_dir: data.join("cache"),
            state_dir: data.join("states"),
            archive_cache_bytes: self.bytes,
            unprotected: UnprotectedCopy::Refuse,
            decode_gate: Arc::new(Mutex::new(())),
        }
    }

    fn discs(&self) -> PathBuf {
        self.options().cache_dir.join("archived.discs")
    }

    /// Everything but the locks, which stay.
    fn folders(&self) -> Vec<PathBuf> {
        let items = fs::read_dir(self.discs()).into_iter().flatten();
        items
            .map(|item| item.unwrap().path())
            .filter(|path| path.extension().is_none_or(|e| e != "lock"))
            .collect()
    }

    fn find(&self, archive: &Path, inner: &str, track: &[u8]) -> Result<DiscLookup, RuntimeError> {
        find_disc(
            &source(archive, inner, track),
            &self.options(),
            &self.cancel,
        )
    }

    fn extract(
        &self,
        archive: &Path,
        inner: &str,
        track: &[u8],
    ) -> Result<ExtractedDisc, RuntimeError> {
        self.extraction(archive, inner, track).map(|made| made.disc)
    }

    fn extraction(
        &self,
        archive: &Path,
        inner: &str,
        track: &[u8],
    ) -> Result<DiscExtraction, RuntimeError> {
        let source = source(archive, inner, track);
        extract_disc(&source, &self.options(), &mut |_| {}, &self.cancel)
    }
}

fn source<'a>(archive: &'a Path, inner: &str, track: &[u8]) -> DiscSource<'a> {
    let entry = |name: &str, data: &[u8]| DiscEntry {
        entry: format!("{inner}/{name}"),
        size: data.len() as u64,
        crc32: Some(crc32fast::hash(data)),
    };
    DiscSource {
        archive,
        main: entry(&format!("{inner}.cue"), CUE),
        tracks: vec![entry("Track 1.bin", track)],
        fix_cue: Some(&fix),
    }
}

fn spec(archive: &Path, disc: &ExtractedDisc) -> ContentSpec {
    ContentSpec::ArchivedDisc {
        archive: archive.to_owned(),
        disc: disc.clone(),
    }
}

#[test]
fn a_cd_is_asked_for_extracted_then_found() {
    for kind in KINDS {
        let bench = Bench::new();
        let archive = bench.put(&format!("Game.{kind}"), &pack(kind, "Inner", TRACK));
        let DiscLookup::Missing(offer) = bench.find(&archive, "Inner", TRACK).unwrap() else {
            panic!("nothing there yet");
        };
        let bytes = (CUE.len() + TRACK.len()) as u64;
        assert_eq!(
            offer,
            DiscOffer {
                bytes,
                over_limit: None
            }
        );
        assert!(!bench.discs().exists());

        let disc = bench.extract(&archive, "Inner", TRACK).unwrap();
        let folder = disc.content().parent().unwrap().to_owned();
        assert_eq!(bench.folders(), [&*folder]);
        assert_eq!(disc.content().file_name().unwrap(), "Inner.cue");
        assert_eq!(fs::read(disc.content()).unwrap(), FIXED);
        assert_eq!(fs::read(folder.join("Track 1.bin")).unwrap(), TRACK);
        assert!(matches!(
            bench.find(&archive, "Inner", TRACK).unwrap(),
            DiscLookup::Extracted(found) if found == disc
        ));

        // Deleted, then back at the same place.
        let path = disc.content().to_owned();
        drop(disc);
        fs::remove_dir_all(&folder).unwrap();
        assert!(matches!(
            bench.find(&archive, "Inner", TRACK).unwrap(),
            DiscLookup::Missing(_)
        ));
        let disc = bench.extract(&archive, "Inner", TRACK).unwrap();
        assert_eq!(disc.content(), path);

        // The archive now holds another version.
        let new = b"SYNTHETIC TRACK, NO GAME HERE";
        bench.put(&format!("Game.{kind}"), &pack(kind, "Inner", new));
        assert!(matches!(
            bench.find(&archive, "Inner", TRACK),
            Err(RuntimeError::Extraction {
                source: ArchiveError::Changed,
                ..
            })
        ));
        assert_ne!(bench.extract(&archive, "Inner", new).unwrap(), disc);
        assert_eq!(bench.folders().len(), 2);
    }
}

#[test]
fn a_cancelled_extraction_leaves_nothing() {
    for kind in KINDS {
        let bench = Bench::new();
        let archive = bench.put(&format!("Game.{kind}"), &pack(kind, "Inner", TRACK));
        let source = source(&archive, "Inner", TRACK);
        let mut stop = |_: emu_runtime::PrepareProgress<'_>| {
            assert_eq!(bench.folders().len(), 1, "being made");
            bench.cancel.store(true, Ordering::Relaxed);
        };
        let error = extract_disc(&source, &bench.options(), &mut stop, &bench.cancel).unwrap_err();
        assert!(error.is_cancelled(), "{error}");
        assert_eq!(bench.folders(), [] as [PathBuf; 0]);
        bench.cancel.store(false, Ordering::Relaxed);
        bench.extract(&archive, "Inner", TRACK).unwrap();
    }
}

/// Genesis Plus GX and Beetle PSX name some of their files after the `.cue`: two archives that each hold a `disc.cue`
/// must not share them. With the name of the archive, nothing changes.
#[test]
fn the_files_of_the_core_are_those_of_the_archive() {
    let bench = Bench::new();
    let options = bench.options();
    let (saves, states) = (
        options.save_dir.join("core"),
        options.state_dir.join("core"),
    );
    let resolve = |name: &str, inner: &str, scope: SaveScope| {
        let archive = bench.put(name, &pack("zip", inner, TRACK));
        let disc = bench.extract(&archive, inner, TRACK).unwrap();
        let spec = spec(&archive, &disc);
        assert!(!needs_preparation(&spec, &["cue".to_owned()]));
        let mut request = identity_request_for(&spec, &saves, &states);
        request.widen_scope(scope);
        let identity = resolve_game_identity(&request).unwrap();
        assert_eq!(
            request.fallback_identity().core_save_dir,
            identity.core_save_dir
        );
        (identity.save_name, identity.core_save_dir)
    };
    let own = |name: &str| (name.to_owned(), saves.join(name));
    let common = |name: &str| (name.to_owned(), saves.clone());
    assert_eq!(resolve("Game.zip", "disc", SaveScope::Core), own("Game"));
    assert_eq!(resolve("Other.zip", "disc", SaveScope::Core), own("Other"));
    assert_eq!(resolve("disc.zip", "disc", SaveScope::Core), common("disc"));
    assert_eq!(resolve("disc.zip", "disc", SaveScope::Game), own("disc"));
}

/// The saves keep the name they were given: so must the files the core names itself.
#[test]
fn a_renamed_archive_keeps_the_files_of_the_core() {
    for (first, then) in [("disc.zip", "Game.zip"), ("Game.zip", "disc.zip")] {
        let bench = Bench::new();
        let options = bench.options();
        let saves = options.save_dir.join("core");
        let states = options.state_dir.join("core");
        let resolve = |archive: &Path, track: &[u8]| {
            let disc = bench.extract(archive, "disc", track).unwrap();
            let spec = spec(archive, &disc);
            let request = identity_request_for(&spec, &saves, &states);
            let identity = resolve_game_identity(&request).unwrap();
            assert_eq!(
                preview_save_name(&request),
                SaveNamePreview::Name(identity.save_name.clone())
            );
            (identity.save_name, identity.core_save_dir)
        };
        let archive = bench.put(first, &pack("zip", "disc", TRACK));
        let before = resolve(&archive, TRACK);
        let renamed = bench.root.path().join(then);
        fs::rename(&archive, &renamed).unwrap();
        assert_eq!(resolve(&renamed, TRACK), before, "{first}");
        // Another game takes the first name: it does not get the files of the other one.
        let other = b"another track";
        let archive = bench.put(first, &pack("zip", "disc", other));
        assert_ne!(resolve(&archive, other).1, before.1, "{first}");
        assert_eq!(resolve(&renamed, TRACK), before, "{first}");
    }
}

/// The name of the saves is not always that of the archive, to the letter.
#[test]
fn the_name_of_the_cd_is_compared_with_that_of_the_saves() {
    let bench = Bench::new();
    let options = bench.options();
    let saves = options.save_dir.join("core");
    let states = options.state_dir.join("core");
    let archive = bench.put("disc..zip", &pack("zip", "disc", TRACK));
    let disc = bench.extract(&archive, "disc", TRACK).unwrap();
    let spec = spec(&archive, &disc);
    let request = identity_request_for(&spec, &saves, &states);
    assert_eq!(request.fallback_identity().save_name, "disc");
    assert_eq!(request.fallback_identity().core_save_dir, saves);
    assert_eq!(
        resolve_game_identity(&request).unwrap().core_save_dir,
        saves
    );
}

/// Neither its savestate nor its age keeps a CD, only the one who plays it.
#[test]
fn a_cd_goes_to_make_room_unless_it_is_played() {
    for kind in KINDS {
        let mut bench = Bench::new();
        let old = bench.put(&format!("Old.{kind}"), &pack(kind, "Old", TRACK));
        let new = bench.put(&format!("New.{kind}"), &pack(kind, "New", TRACK));
        let states = bench.options().state_dir.join("core");
        fs::create_dir_all(&states).unwrap();
        fs::write(states.join("Old.state0"), b"any").unwrap();
        let playing = bench.extract(&old, "Old", TRACK).unwrap();
        let path = playing.content().to_owned();
        let bytes = (CUE.len() + TRACK.len()) as u64;
        // One CD, not two.
        bench.bytes = bytes + 10;
        let kept = extracted_discs(&bench.options().cache_dir).bytes + bytes;
        let offer = |bench: &Bench| match bench.find(&new, "New", TRACK).unwrap() {
            DiscLookup::Missing(offer) => offer,
            DiscLookup::Extracted(_) => panic!("nothing there yet"),
        };
        assert_eq!(offer(&bench).over_limit, Some(kept));
        let made = bench.extraction(&new, "New", TRACK).unwrap();
        assert_eq!(made.over_limit, Some(kept));
        assert!(path.exists());
        drop((playing, made));
        assert_eq!(
            clear_extracted_discs(&bench.options().cache_dir)
                .unwrap()
                .removed,
            2
        );

        assert_eq!(bench.extract(&old, "Old", TRACK).unwrap().content(), path);
        assert_eq!(offer(&bench).over_limit, None);
        let made = bench.extraction(&new, "New", TRACK).unwrap();
        assert_eq!(made.over_limit, None);
        assert!(!path.exists());
        drop(made);
        assert_eq!(bench.extract(&old, "Old", TRACK).unwrap().content(), path);
    }
}

#[test]
fn a_scope_is_widened_never_narrowed() {
    let rom = PathBuf::from("Game.cue");
    let spec = ContentSpec::File(rom);
    let mut request = identity_request_for(&spec, Path::new("saves"), Path::new("states"));
    for (scope, expected) in [
        (SaveScope::Core, SaveScope::Core),
        (SaveScope::Game, SaveScope::Game),
        (SaveScope::Core, SaveScope::Game),
    ] {
        request.widen_scope(scope);
        assert!(request.scope == expected);
    }
}

// The mock core only builds on Unix.
#[cfg(unix)]
#[path = "../../../tests/support/env_guard.rs"]
mod env_guard;
#[cfg(unix)]
#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;

#[cfg(unix)]
mod with_core {
    use super::*;

    use std::fs::File;

    use emu_runtime::{CollectSink, Emulator, EmulatorOptions, NullInput};
    use env_guard::EnvGuard;
    use mock_core::Variant;

    /// One libretro core per process (ADR 0008), and the environment is shared: tests must not overlap.
    static LOCK: Mutex<()> = Mutex::new(());

    fn options(bench: &Bench) -> EmulatorOptions {
        let folders = bench.options();
        EmulatorOptions {
            system_dir: bench.root.path().join("data").join("system"),
            assets_dir: bench.root.path().join("data").join("assets"),
            save_dir: folders.save_dir,
            cache_dir: folders.cache_dir,
            state_dir: folders.state_dir,
            ..EmulatorOptions::default()
        }
    }

    fn images(emulator: &mut Emulator) -> Vec<u64> {
        let mut audio = CollectSink::default();
        (0..5)
            .map(|_| {
                emulator.run_frame(&mut NullInput, &mut audio).unwrap();
                emulator.frame().fingerprint()
            })
            .collect()
    }

    /// Whether nobody plays the CD of `bench`, the only one.
    fn is_free(bench: &Bench) -> bool {
        let name = bench.folders()[0].file_name().unwrap().to_owned();
        let lock = bench
            .discs()
            .join(format!(".{}.lock", name.to_str().unwrap()));
        File::open(lock).unwrap().try_lock().is_ok()
    }

    #[test]
    fn a_cd_is_played_in_place_and_kept_until_the_end() {
        let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _env = EnvGuard::set(&[("MOCK_EXTENSIONS", "cue|iso")]);
        let core = mock_core::build(Variant::NeedFullpath);
        for kind in KINDS {
            let bench = Bench::new();
            // What the core shows is that of the rewritten `.cue`, by its path.
            let plain = bench.put("Plain.cue", FIXED);
            let spec_of = |path: &Path| ContentSpec::File(path.to_owned());
            let mut emulator =
                Emulator::load_content(&core, spec_of(&plain), options(&bench)).unwrap();
            let expected = images(&mut emulator);
            drop(emulator);

            let archive = bench.put(&format!("Game.{kind}"), &pack(kind, "Inner", TRACK));
            let disc = bench.extract(&archive, "Inner", TRACK).unwrap();
            let content = spec(&archive, &disc);
            let mut emulator = Emulator::load_content(&core, content, options(&bench)).unwrap();
            drop(disc);
            assert!(!is_free(&bench), "the session keeps it");
            assert_eq!(emulator.game_name(), "Game");
            assert_eq!(emulator.content_name(), Some("Inner"));
            let saves = bench.options().save_dir;
            let core_id = emu_runtime::core_id_from_path(&core);
            assert!(saves.join(&core_id).join("Game").is_dir(), "own folder");
            assert_eq!(emulator.sram_path(), saves.join(&core_id).join("Game.srm"));
            assert_eq!(images(&mut emulator), expected);
            emulator.save_state(1).unwrap();
            let state = emulator.serialize_state().unwrap();
            let cache = bench.options().cache_dir;
            let cleared = clear_extracted_discs(&cache).unwrap();
            assert_eq!((cleared.removed, cleared.in_use), (0, 1));
            drop(emulator);
            assert!(is_free(&bench));

            // Deleted, extracted again: the state is found and loads.
            assert_eq!(clear_extracted_discs(&cache).unwrap().removed, 1);
            let disc = bench.extract(&archive, "Inner", TRACK).unwrap();
            let content = spec(&archive, &disc);
            let mut emulator = Emulator::load_content(&core, content, options(&bench)).unwrap();
            emulator.load_state(1).unwrap();
            assert_eq!(emulator.serialize_state().unwrap(), state);
        }
    }

    #[test]
    fn a_core_that_does_not_read_cds_refuses_it() {
        let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let core = mock_core::build(Variant::NeedFullpath);
        let bench = Bench::new();
        let archive = bench.put("Game.zip", &pack("zip", "Inner", TRACK));
        let disc = bench.extract(&archive, "Inner", TRACK).unwrap();
        let content = spec(&archive, &disc);
        drop(disc);
        let refused = Emulator::load_content(&core, content, options(&bench)).err();
        assert!(
            matches!(&refused, Some(RuntimeError::PreparedFileRefused { name }) if name == "Inner.cue"),
            "{refused:?}"
        );
        assert!(is_free(&bench));
    }
}
