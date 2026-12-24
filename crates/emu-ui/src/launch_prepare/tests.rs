use std::sync::Mutex;
use std::sync::atomic::Ordering;

use emu_runtime::ArchiveError;

use super::*;
use crate::test_dir::TestDir;

fn options(dir: &TestDir, core: &str, file: PathBuf) -> LaunchOptions {
    let dirs = DataDirs::under(&dir.path().join("data"));
    dirs.create_all().unwrap();
    LaunchOptions {
        core: PathBuf::from(format!("{core}_libretro.so")),
        content: GameContent::Files(vec![file]),
        computer: false,
        dirs,
        config: Config::default(),
        scale: None,
        audio: false,
        gamepad: false,
        exit_after_frames: None,
        dump_last_frame: None,
        screen: None,
        dump_window: None,
        launch: None,
        auto_fast_load: true,
        pad_device: None,
        game_system: None,
        region: None,
        spec: None,
    }
}

fn write_info(options: &LaunchOptions, core: &str, extensions: &str) {
    let info = options.dirs.cores.join("info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(
        info.join(format!("{core}_libretro.info")),
        format!("display_name = \"{core}\"\nsupported_extensions = \"{extensions}\"\n"),
    )
    .unwrap();
}

fn archive(dir: &TestDir, name: &str, entry: &str) -> PathBuf {
    let roms = dir.path().join("collection");
    std::fs::create_dir_all(&roms).unwrap();
    let path = roms.join(name);
    crate::test_archive::write_7z(&path, &[(entry, b"rom")]);
    path
}

/// A preparation that reports two steps, then gives `end`.
fn fake(end: fn() -> Result<(), RuntimeError>) -> Preparer {
    Preparer {
        needs: |spec, _| matches!(spec, ContentSpec::File(p) if has_7z_ext(p)),
        run: Arc::new(move |input, progress, cancel| {
            for done in [0, 10] {
                progress(PrepareProgress {
                    done,
                    total: 10,
                    entry: "a.sfc",
                });
            }
            end()?;
            emu_runtime::prepare_launch(
                &input.core_id,
                ContentSpec::File("a.sfc".into()),
                &input.identity,
                &input.extensions,
                &input.options,
                progress,
                cancel,
            )
        }),
    }
}

fn extraction(source: ArchiveError) -> RuntimeError {
    RuntimeError::Extraction {
        archive: "Zelda.7z".to_owned(),
        source,
    }
}

#[test]
fn the_command_line_extracts_reports_and_explains() {
    let dir = TestDir::new();
    let file = archive(&dir, "Zelda.7z", "Zelda.sfc");
    let options = options(&dir, "snes9x", file);
    write_info(&options, "snes9x", "smc|sfc");
    let never = AtomicBool::new(false);
    let run = |end, steps: &mut Vec<(u64, u64)>| {
        prepare_with(&fake(end), &options, &mut |d, t| steps.push((d, t)), &never)
    };
    let mut steps = Vec::new();
    let done = run(|| Ok(()), &mut steps).unwrap();
    assert!(matches!(done, GamePreparation::Ready(_)), "{done:?}");
    assert_eq!(steps, [(0, 10), (10, 10)]);

    let error = run(|| Err(extraction(ArchiveError::Corrupt)), &mut steps).unwrap_err();
    assert_eq!(error, "Zelda.7z : archive abîmée");
    let cancelled = run(|| Err(extraction(ArchiveError::Cancelled)), &mut steps).unwrap();
    assert!(matches!(cancelled, GamePreparation::Cancelled));
}

#[test]
fn no_message_of_the_command_line_shows_the_folder_of_the_file() {
    let dir = TestDir::new();
    let file = archive(&dir, "Zelda.7z", "Zelda.sfc");
    let folder = file.parent().unwrap().to_owned();
    let options = options(&dir, "snes9x", file.clone());
    write_info(&options, "snes9x", "smc|sfc");
    static PATH: Mutex<Option<PathBuf>> = Mutex::new(None);
    *PATH.lock().unwrap() = Some(file);
    let preparer = fake(|| {
        let path = PATH.lock().unwrap().clone().unwrap();
        let text = format!("cannot read {}", path.display());
        Err(extraction(ArchiveError::Io(std::io::Error::other(text))))
    });
    let error =
        prepare_with(&preparer, &options, &mut |_, _| {}, &AtomicBool::new(false)).unwrap_err();
    assert!(error.contains("Zelda.7z"), "{error}");
    let folder = folder.display().to_string().replace('\\', "/");
    assert!(!error.contains(&folder), "{error}");
}

#[test]
fn a_zip_is_never_prepared() {
    let dir = TestDir::new();
    let options = options(&dir, "snes9x", dir.path().join("Zelda.zip"));
    write_info(&options, "snes9x", "smc|sfc");
    let preparer = Preparer {
        needs: |_, _| panic!("not even asked"),
        run: Arc::new(|_, _, _| panic!("not prepared")),
    };
    let done = prepare_with(&preparer, &options, &mut |_, _| {}, &AtomicBool::new(false));
    assert!(matches!(done, Ok(GamePreparation::NotNeeded)));
    assert!(!(Preparer::default().needs)(
        &ContentSpec::File("Zelda.zip".into()),
        &["sfc".to_owned()]
    ));
}

/// TODO(#17).
#[test]
fn the_command_line_refuses_disks_in_a_7z_for_a_core_known_not_to_read_it() {
    let dir = TestDir::new();
    let file = archive(&dir, "Nova.7z", "Nova.st");
    let options = options(&dir, "hatari", file);
    let run = || {
        prepare_with(
            &Preparer {
                needs: |_, _| false,
                ..Preparer::default()
            },
            &options,
            &mut |_, _| {},
            &AtomicBool::new(false),
        )
    };
    // No `.info`: refused like in the library.
    let error = run().unwrap_err();
    assert!(error.contains(text::LAUNCH_7Z_DISKS), "{error}");
    write_info(&options, "hatari", "st|msa|zip");
    let error = run().unwrap_err();
    assert!(error.starts_with("Nova.7z : "), "{error}");
    assert!(error.contains(text::LAUNCH_7Z_DISKS), "{error}");
    write_info(&options, "hatari", "st|msa|zip|7z");
    assert!(matches!(run(), Ok(GamePreparation::NotNeeded)));
}

#[test]
fn the_errors_after_the_extraction_are_in_french_and_clean() {
    let refused = RuntimeError::PreparedFileRefused {
        name: "a\u{202E}b\n.sfc".to_owned(),
    };
    let shown = text::launch_error(&UiError::Runtime(refused));
    assert!(shown.contains("n'accepte pas le fichier"), "{shown}");
    assert!(shown.contains("a b .sfc"), "{shown}");
    // A load without preparation while the scan decodes: the user can only try again.
    let busy = UiError::Runtime(extraction(ArchiveError::Busy));
    let expected = "Zelda.7z : analyse d'une autre archive en cours, réessayez dans un instant";
    assert_eq!(text::launch_error(&busy), expected);
    assert_eq!(crate::extraction_error(&busy).as_deref(), Some(expected));
    let full = RuntimeError::DiskFull {
        path: PathBuf::from("private").join("copy.st"),
    };
    let shown = text::preparation_error(&full);
    assert!(
        shown.contains("copy.st") && !shown.contains("private"),
        "{shown}"
    );
    assert_eq!(text::extraction_error(&full), None);
}

#[test]
fn progress_is_thinned_out_but_keeps_its_ends() {
    let mut seen = Vec::new();
    {
        let mut report = throttled(|p| seen.push(p.done));
        for done in 0..=100_000 {
            report(PrepareProgress {
                done,
                total: 100_000,
                entry: "",
            });
        }
    }
    assert_eq!((seen.first(), seen.last()), (Some(&0), Some(&100_000)));
    assert!(seen.len() < 1000, "{}", seen.len());
}

/// The real extraction, from the command line down to the files (needs the one of `emu-runtime`).
#[test]
fn a_cartridge_is_really_extracted_and_a_damaged_one_explained() {
    let dir = TestDir::new();
    let file = archive(&dir, "Zelda.7z", "Zelda.sfc");
    let mut options = options(&dir, "snes9x", file.clone());
    write_info(&options, "snes9x", "smc|sfc");
    let cancel = AtomicBool::new(false);
    let mut steps = 0;
    let mut run = |options: &LaunchOptions, cancel: &AtomicBool| {
        prepare_with(
            &Preparer::default(),
            options,
            &mut |_, _| steps += 1,
            cancel,
        )
    };
    let done = run(&options, &cancel).unwrap();
    assert!(matches!(done, GamePreparation::Ready(_)), "{done:?}");
    drop(done);
    cancel.store(true, Ordering::Relaxed);
    let done = run(&options, &cancel).unwrap();
    assert!(matches!(done, GamePreparation::Cancelled), "{done:?}");
    cancel.store(false, Ordering::Relaxed);

    let damaged = file.with_file_name("Damaged.7z");
    let bytes = crate::sevenz::wrong_crc("Zelda.sfc", b"rom").build();
    std::fs::write(&damaged, bytes).unwrap();
    options.content = GameContent::Files(vec![damaged]);
    let error = run(&options, &cancel).unwrap_err();
    assert_eq!(error, "Damaged.7z : archive abîmée");
    assert!(steps > 0, "progress reported");
}

/// TODO(#17). The archives would be copied as they are to the working copies of the game.
#[test]
fn a_playlist_of_7z_is_refused_before_anything_is_written() {
    let dir = TestDir::new();
    let file = archive(&dir, "Nova.7z", "Nova.st").with_extension("m3u");
    std::fs::write(&file, "Nova.7z\n").unwrap();
    let options = options(&dir, "hatari", file.clone());
    let run = || {
        prepare_with(
            &Preparer::default(),
            &options,
            &mut |_, _| {},
            &AtomicBool::new(false),
        )
    };
    for info in [None, Some("st|msa|zip|m3u")] {
        if let Some(info) = info {
            write_info(&options, "hatari", info);
        }
        let error = run().unwrap_err();
        assert!(error.starts_with("Nova.m3u : "), "{error}");
        assert!(error.contains(text::LAUNCH_7Z_DISKS), "{error}");
    }
    let saves = std::fs::read_dir(&options.dirs.saves).unwrap().count();
    assert_eq!(saves, 0, "nothing written");
    std::fs::write(&file, "Nova.st\n").unwrap();
    assert!(matches!(run(), Ok(GamePreparation::NotNeeded)));
}

/// `--core handy --rom California.7z`: neither the core nor the system is in the catalog.
#[test]
fn a_cartridge_for_a_core_absent_from_the_catalog_is_extracted() {
    let dir = TestDir::new();
    let file = archive(&dir, "California.7z", "California.lnx");
    let options = options(&dir, "handy", file);
    let run = || {
        prepare_with(
            &Preparer::default(),
            &options,
            &mut |_, _| {},
            &AtomicBool::new(false),
        )
    };
    // Nothing says what the core accepts: the load extracts by itself.
    let done = run().unwrap();
    assert!(matches!(done, GamePreparation::NotNeeded), "{done:?}");
    write_info(&options, "handy", "lnx|lyx");
    let done = run().unwrap();
    assert!(matches!(done, GamePreparation::Ready(_)), "{done:?}");
}

/// The first resolution of a homonym copies the shared options and says so: `App::build` must be the one to do it.
#[test]
fn a_launch_that_needs_nothing_is_not_resolved() {
    let dir = TestDir::new();
    let first = archive(&dir, "Game.7z", "Game.sfc");
    let other = dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let second = other.join("Game.7z");
    std::fs::copy(&first, &second).unwrap();
    let mut options = options(&dir, "snes9x", first);
    write_info(&options, "snes9x", "sfc|7z");
    let saves = options.dirs.saves.join("snes9x");
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(saves.join("Game.srm"), b"sram").unwrap();
    let resolved = resolve_launch(&ContentInput::from(&options)).unwrap();
    std::fs::create_dir_all(resolved.options_path.parent().unwrap()).unwrap();
    std::fs::write(&resolved.options_path, "[media]\nlast_disk = 1\n").unwrap();

    options.content = GameContent::Files(vec![second]);
    let done = prepare_with(
        &Preparer::default(),
        &options,
        &mut |_, _| {},
        &AtomicBool::new(false),
    );
    assert!(matches!(done, Ok(GamePreparation::NotNeeded)), "{done:?}");
    let resolved = resolve_launch(&ContentInput::from(&options)).unwrap();
    assert!(resolved.options_inherited, "the notice was used up");
}

/// No confirmation on the command line: refused, with the way to the library.
#[test]
fn the_command_line_refuses_an_unprotected_copy_and_points_to_the_library() {
    let dir = TestDir::new();
    let file = archive(&dir, "Zelda.7z", "Zelda.sfc");
    let options = options(&dir, "snes9x", file);
    write_info(&options, "snes9x", "smc|sfc");
    let ends: [fn() -> Result<(), RuntimeError>; 2] = [
        || Err(RuntimeError::UnprotectedCopy),
        || Err(RuntimeError::UnprotectedSavedCopy),
    ];
    for end in ends {
        let error = prepare_with(
            &fake(end),
            &options,
            &mut |_, _| {},
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert_eq!(error, format!("Zelda.7z : {}", text::LAUNCH_UNPROTECTED));
    }
}
