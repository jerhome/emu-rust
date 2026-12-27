use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::Ordering;

use emu_runtime::ArchiveError;

use super::*;
use crate::lang::Lang;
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
        first_disk: None,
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

/// `<file>: <cause>`: the file named once, without its folder, then the cause as the other crate says it, in English
/// whatever the language. The space before the colon is the only thing the language decides.
#[track_caller]
fn names_the_file_and_the_cause(error: &str, folder: &Path, file: &str, cause: &str) {
    let between = error
        .strip_prefix(file)
        .and_then(|rest| rest.strip_suffix(cause));
    assert_eq!(between.map(str::trim), Some(":"), "{error}");
    assert!(!error.contains(folder.to_str().unwrap()), "{error}");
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

    let error = run(|| Err(extraction(ArchiveError::Corrupt)), &mut steps)
        .unwrap_err()
        .shown(Lang::Fr)
        .to_owned();
    names_the_file_and_the_cause(&error, dir.path(), "Zelda.7z", "damaged archive");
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
    let error = prepare_with(&preparer, &options, &mut |_, _| {}, &AtomicBool::new(false))
        .unwrap_err()
        .shown(Lang::Fr)
        .to_owned();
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

#[test]
fn the_errors_after_the_extraction_are_in_french_and_clean() {
    let refused = RuntimeError::PreparedFileRefused {
        name: "a\u{202E}b\n.sfc".to_owned(),
    };
    let shown = text::launch_error(&UiError::Runtime(refused));
    let shown = shown.shown(Lang::Fr);
    assert!(shown.contains("n'accepte pas le fichier"), "{shown}");
    assert!(shown.contains("a b .sfc"), "{shown}");
    // A load without preparation while the scan decodes: the user can only try again.
    let busy = UiError::Runtime(extraction(ArchiveError::Busy));
    let cause = "another archive is being read, try again in a moment";
    let shown = text::launch_error(&busy);
    assert_eq!(shown.shown(Lang::Fr), format!("Zelda.7z : {cause}"));
    assert_eq!(shown.shown(Lang::En), format!("Zelda.7z: {cause}"));
    assert_eq!(crate::extraction_error(&busy), Some(shown));
    let full = RuntimeError::DiskFull {
        path: PathBuf::from("private").join("copy.st"),
    };
    let shown = text::preparation_error(&full);
    let shown = shown.shown(Lang::Fr);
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
    let error = run(&options, &cancel)
        .unwrap_err()
        .shown(Lang::Fr)
        .to_owned();
    names_the_file_and_the_cause(&error, dir.path(), "Damaged.7z", "damaged archive");
    assert!(steps > 0, "progress reported");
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
        .unwrap_err()
        .shown(Lang::Fr)
        .to_owned();
        assert_eq!(
            error,
            format!("Zelda.7z : {}", text::LAUNCH_UNPROTECTED.get(Lang::Fr))
        );
    }
}

/// A preparation that only records the content it is given.
fn recording() -> (Preparer, Arc<Mutex<Vec<ContentSpec>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&seen);
    let preparer = Preparer {
        needs: |spec, extensions| {
            matches!(spec, ContentSpec::Media { .. })
                || emu_runtime::needs_preparation(spec, extensions)
        },
        run: Arc::new(move |input, _, _| {
            into.lock().unwrap().push(input.spec);
            Err(extraction(ArchiveError::Cancelled))
        }),
    };
    (preparer, seen)
}

fn prepared_spec(options: &LaunchOptions) -> Result<Option<ContentSpec>, Message> {
    let (preparer, seen) = recording();
    prepare_with(&preparer, options, &mut |_, _| {}, &AtomicBool::new(false))?;
    let spec = seen.lock().unwrap().pop();
    Ok(spec)
}

#[test]
fn disks_in_a_7z_are_prepared_on_the_command_line() {
    let dir = TestDir::new();
    let file = archive(&dir, "Nova.7z", "Nova.st");
    let options = options(&dir, "hatari", file.clone());
    // No `.info`: the extensions of the system.
    let mut options = options;
    options.game_system = Some("Atari - ST".to_owned());
    let spec = prepared_spec(&options).unwrap();
    assert!(
        matches!(&spec, Some(ContentSpec::Media { set, .. }) if set.images == [file.clone()]),
        "{spec:?}"
    );
}

/// Design §3.3: converted, unless the core reads `.7z` and no save was made with a conversion.
#[test]
fn a_dos_game_in_a_7z_is_converted_or_passed_as_it_is() {
    let dir = TestDir::new();
    let file = archive(&dir, "Keen.7z", "KEEN.EXE");
    let options = options(&dir, "dosbox_pure", file.clone());
    let converted = Some(ContentSpec::ZipCopy {
        archive: file.clone(),
    });
    assert_eq!(prepared_spec(&options).unwrap(), converted, "no `.info`");
    write_info(&options, "dosbox_pure", "zip|dosz|exe|bat");
    assert_eq!(prepared_spec(&options).unwrap(), converted);

    write_info(&options, "dosbox_pure", "zip|dosz|exe|bat|7z");
    let resolved = resolve_launch(&ContentInput::from(&options)).unwrap();
    assert_eq!(resolved.spec, ContentSpec::File(file.clone()));
    let save = resolved
        .identity
        .core_save_dir
        .join(format!("{}.pure.zip", resolved.identity.save_name));
    std::fs::create_dir_all(save.parent().unwrap()).unwrap();
    std::fs::write(&save, b"progress").unwrap();
    assert_eq!(prepared_spec(&options).unwrap(), converted);
}

/// No start program for an archive: the menu of the core.
#[test]
fn a_dos_7z_has_no_start_program() {
    let dir = TestDir::new();
    let file = archive(&dir, "Keen.7z", "KEEN.EXE");
    let options = options(&dir, "dosbox_pure", file.clone());
    let resolved = resolve_launch(&ContentInput::from(&options)).unwrap();
    std::fs::create_dir_all(resolved.options_path.parent().unwrap()).unwrap();
    std::fs::write(&resolved.options_path, "[dos]\nstart = \"KEEN.EXE\"\n").unwrap();
    let resolved = resolve_launch(&ContentInput::from(&options)).unwrap();
    assert_eq!(resolved.spec, ContentSpec::ZipCopy { archive: file });
}

#[test]
fn a_dos_playlist_of_7z_is_refused_unless_the_core_reads_them() {
    let dir = TestDir::new();
    let list = archive(&dir, "Keen.7z", "KEEN.EXE").with_extension("m3u");
    std::fs::write(&list, "Keen.7z\n").unwrap();
    let options = options(&dir, "dosbox_pure", list.clone());
    let refused = |options: &LaunchOptions| {
        resolve_launch(&ContentInput::from(options))
            .err()
            .is_some_and(|e| e.to_string().contains(text::DOS_7Z_IN_LIST.get(Lang::En)))
    };
    for extensions in ["zip|m3u|bat", "zip|m3u|bat|7z"] {
        write_info(&options, "dosbox_pure", extensions);
        assert_eq!(
            refused(&options),
            !extensions.ends_with("7z"),
            "{extensions}"
        );
    }
    write_info(&options, "dosbox_pure", "zip|m3u|bat");
    let error = prepared_spec(&options)
        .unwrap_err()
        .shown(Lang::Fr)
        .to_owned();
    assert!(
        error.contains(text::DOS_7Z_IN_LIST.get(Lang::Fr)),
        "{error}"
    );
    // From the menu, during the game.
    let added = |name: &str, path: &str| {
        refuses_added_disk(&options.dirs, &options.config, name, Path::new(path))
    };
    assert!(added("dosbox_pure", "Disk2.7Z"));
    assert!(!added("dosbox_pure", "Disk2.img"));
    assert!(!added("hatari", "Disk2.7z"));
    write_info(&options, "dosbox_pure", "zip|7z");
    assert!(!added("dosbox_pure", "Disk2.7z"));
}

/// The real conversion, in a cache too small for the game.
#[test]
fn the_command_line_explains_a_cache_too_small() {
    let dir = TestDir::new();
    let file = archive(&dir, "Keen.7z", "KEEN.EXE");
    let options = options(&dir, "dosbox_pure", file);
    let real = Preparer::default();
    let small = Preparer {
        needs: real.needs,
        run: Arc::new(move |mut input, progress, cancel| {
            input.options.archive_cache_bytes = 1;
            (real.run)(input, progress, cancel)
        }),
    };
    let error = prepare_with(&small, &options, &mut |_, _| {}, &AtomicBool::new(false))
        .unwrap_err()
        .shown(Lang::Fr)
        .to_owned();
    assert!(error.starts_with("Keen.7z : "), "{error}");
    assert!(error.contains("augmentez le cache"), "{error}");
}

/// `[library] archive_cache_mb` reaches the runtime from the command line.
#[test]
fn the_command_line_uses_the_room_of_the_settings() {
    static SEEN: Mutex<Vec<(u64, PathBuf)>> = Mutex::new(Vec::new());
    let dir = TestDir::new();
    let file = archive(&dir, "Keen.7z", "KEEN.EXE");
    let mut options = options(&dir, "dosbox_pure", file);
    let seeing = Preparer {
        needs: Preparer::default().needs,
        run: Arc::new(|input, _, _| {
            let seen = (input.options.archive_cache_bytes, input.options.state_dir);
            SEEN.lock().unwrap().push(seen);
            Err(extraction(ArchiveError::Cancelled))
        }),
    };
    for text in ["", "[library]\narchive_cache_mb = 3500\n"] {
        std::fs::write(&options.dirs.config_file, text).unwrap();
        options.config = Config::load(&options.dirs.config_file).unwrap();
        prepare_with(&seeing, &options, &mut |_, _| {}, &AtomicBool::new(false)).unwrap();
    }
    // The folder of the states: a copy whose game has one is kept.
    let states = options.dirs.states.clone();
    assert_eq!(
        *SEEN.lock().unwrap(),
        [(2_000_000_000, states.clone()), (3_500_000_000, states)]
    );
}

#[test]
fn the_command_line_says_a_read_that_failed_for_now() {
    let dir = TestDir::new();
    let file = archive(&dir, "Keen.7z", "KEEN.EXE");
    let options = options(&dir, "dosbox_pure", file);
    let failing = Preparer {
        needs: Preparer::default().needs,
        run: Arc::new(|_, _, _| {
            Err(emu_runtime::RuntimeError::Extraction {
                archive: "Keen.7z".to_owned(),
                source: emu_runtime::ArchiveError::Io(std::io::ErrorKind::TimedOut.into()),
            })
        }),
    };
    let error = prepare_with(&failing, &options, &mut |_, _| {}, &AtomicBool::new(false))
        .unwrap_err()
        .shown(Lang::Fr)
        .to_owned();
    assert!(
        error.starts_with("Keen.7z : lecture ou écriture impossible"),
        "{error}"
    );
    assert!(error.ends_with(": réessayez."), "{error}");
}

#[test]
fn an_error_of_a_direct_launch_shows_no_folder() {
    let dir = TestDir::new();
    let file = dir.path().join("roms-elsewhere").join("Game.st");
    let mut options = options(&dir, "hatari", file.clone());
    options.core = dir
        .path()
        .join("cores-elsewhere")
        .join("hatari_libretro.so");
    options.dirs.saves = dir.path().join("saves-elsewhere");
    let message = Message::new(|_| {
        format!(
            "cannot read {}, {} nor {}",
            options.core.display(),
            options.dirs.saves.join("a.srm").display(),
            file.display()
        )
    });
    let shown = crate::user_message(
        &options.dirs,
        &options.config,
        Some(&options.core),
        &options.content,
        &message,
    );
    let shown = shown.log();
    let folder = dir
        .path()
        .join("roms-elsewhere")
        .to_string_lossy()
        .into_owned();
    let data = options.dirs.root.to_string_lossy().into_owned();
    assert!(
        !shown.contains(&folder) && !shown.contains(&data),
        "{shown}"
    );
    assert_eq!(shown, "cannot read hatari_libretro.so, a.srm nor Game.st");
}

mod archived_disc {
    use emu_runtime::DiscOffer;

    use super::*;
    use crate::archived_disc::{DiscPreparer, FoundDisc};

    const FORMATS: [&str; 2] = ["zip", "7z"];
    const MEGA_CD: &str = "Sega - Mega-CD - Sega CD";
    const SHEET: &[u8] = b"FILE \"Dune.bin\" BINARY\r\n  TRACK 01 MODE1/2352\r\n";

    fn pack(dir: &TestDir, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let roms = dir.path().join("collection");
        std::fs::create_dir_all(&roms).unwrap();
        let path = roms.join(name);
        if name.ends_with(".7z") {
            crate::test_archive::write_7z(&path, files);
        } else {
            let mut writer = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            for (name, data) in files {
                let options = zip::write::SimpleFileOptions::default();
                writer.start_file(*name, options).unwrap();
                std::io::Write::write_all(&mut writer, data).unwrap();
            }
            writer.finish().unwrap();
        }
        path
    }

    fn cd(dir: &TestDir, format: &str) -> PathBuf {
        let files: [(&str, &[u8]); 2] = [("Dune.cue", SHEET), ("Dune.bin", &[7; 4704])];
        pack(dir, &format!("Dune.{format}"), &files)
    }

    struct Seen {
        result: Result<DiscPreparation, Message>,
        notices: Vec<DiscNotice>,
        steps: usize,
    }

    fn run(preparer: &DiscPreparer, options: &mut LaunchOptions, cancelled: bool) -> Seen {
        let (mut notices, mut steps) = (Vec::new(), 0);
        let result = prepare_disc_with(
            preparer,
            options,
            &mut |n| notices.push(n),
            &mut |_, _| steps += 1,
            &AtomicBool::new(cancelled),
        );
        Seen {
            result,
            notices,
            steps,
        }
    }

    fn extracted(options: &LaunchOptions) -> (PathBuf, PathBuf) {
        match &options.spec {
            Some(ContentSpec::ArchivedDisc { archive, disc }) => {
                (archive.clone(), disc.content().to_owned())
            }
            other => panic!("a CD out of an archive expected: {other:?}"),
        }
    }

    fn cached(options: &LaunchOptions) -> u32 {
        emu_runtime::extracted_discs(&options.dirs.cache_dir()).discs
    }

    #[test]
    fn a_cd_is_extracted_without_a_question_then_found_again() {
        for format in FORMATS {
            let dir = TestDir::new();
            let file = cd(&dir, format);
            let first_options = options(&dir, "genesis_plus_gx", file.clone());
            let preparer = DiscPreparer::default();

            let mut first = first_options.clone();
            let seen = run(&preparer, &mut first, false);
            assert_eq!(seen.result, Ok(DiscPreparation::Ready), "{format}");
            let bytes = 4704 + SHEET.len() as u64;
            assert_eq!(seen.notices, [DiscNotice::Extracting { bytes }]);
            assert!(seen.steps > 0);
            let (archive, cue) = extracted(&first);
            assert_eq!(archive, file);
            assert_eq!(cue.file_name().unwrap(), "Dune.cue");
            assert!(cue.is_file());
            assert_eq!(first.game_system.as_deref(), Some(MEGA_CD));
            // Nothing else to extract: `App::build` takes the CD as planned.
            let next = prepare_game(&first, &mut |_, _| {}).unwrap();
            assert!(matches!(next, GamePreparation::NotNeeded), "{next:?}");

            let mut second = first_options.clone();
            let seen = run(&preparer, &mut second, false);
            assert_eq!(seen.result, Ok(DiscPreparation::Ready));
            assert_eq!((seen.notices, seen.steps), (Vec::new(), 0), "{format}");
            assert_eq!(extracted(&second).1, cue);
        }
    }

    #[test]
    fn a_cancelled_extraction_leaves_nothing() {
        for format in FORMATS {
            let dir = TestDir::new();
            let mut o = options(&dir, "genesis_plus_gx", cd(&dir, format));
            let before = o.clone();
            let seen = run(&DiscPreparer::default(), &mut o, true);
            assert_eq!(seen.result, Ok(DiscPreparation::Cancelled), "{format}");
            assert_eq!(o, before);
            assert_eq!(cached(&o), 0);
        }
    }

    #[test]
    fn what_is_not_the_cd_of_a_console_core_is_left_as_before() {
        let dir = TestDir::new();
        for format in FORMATS {
            let cartridge = pack(&dir, &format!("Sonic.{format}"), &[("Sonic.md", b"rom")]);
            let disc = cd(&dir, format);
            let broken = dir.path().join(format!("broken.{format}"));
            std::fs::write(&broken, b"not an archive").unwrap();
            let cases = [
                ("genesis_plus_gx", GameContent::Files(vec![cartridge])),
                ("genesis_plus_gx", GameContent::Files(vec![broken])),
                ("snes9x", GameContent::Files(vec![disc.clone()])),
                ("dosbox_pure", GameContent::Files(vec![disc.clone()])),
                (
                    "genesis_plus_gx",
                    GameContent::Files(vec![disc.clone(), disc]),
                ),
                ("genesis_plus_gx", GameContent::NoGame),
            ];
            for (core, content) in cases {
                let mut o = options(&dir, core, PathBuf::new());
                o.content = content;
                let before = o.clone();
                let seen = run(&DiscPreparer::default(), &mut o, false);
                assert_eq!(seen.result, Ok(DiscPreparation::NotADisc), "{core}");
                assert_eq!((o.clone(), seen.notices), (before, Vec::new()));
                assert_eq!(cached(&o), 0);
            }
        }
    }

    #[test]
    fn a_refused_cd_is_explained_without_its_folder() {
        for format in FORMATS {
            let dir = TestDir::new();
            let files: [(&str, &[u8]); 2] = [("a.cue", b"FILE"), ("b.cue", b"FILE")];
            let file = pack(&dir, &format!("Two.{format}"), &files);
            let mut o = options(&dir, "genesis_plus_gx", file);
            let error = run(&DiscPreparer::default(), &mut o, false)
                .result
                .unwrap_err()
                .shown(Lang::Fr)
                .to_owned();
            names_the_file_and_the_cause(
                &error,
                dir.path(),
                &format!("Two.{format}"),
                "Plusieurs CD dans l'archive : décompressez-la, ou convertissez chaque CD en CHD.",
            );
            // The name is not said twice when the reason already has it.
            let sheet: &[u8] = b"FILE \"gone.bin\" BINARY\r\n";
            let files: [(&str, &[u8]); 2] = [("Dune.cue", sheet), ("Dune.bin", b"track")];
            let file = pack(&dir, &format!("Gone.{format}"), &files);
            let mut o = options(&dir, "genesis_plus_gx", file);
            let error = run(&DiscPreparer::default(), &mut o, false)
                .result
                .unwrap_err()
                .shown(Lang::Fr)
                .to_owned();
            assert_eq!(
                error.matches(&format!("Gone.{format}")).count(),
                1,
                "{error}"
            );
            assert!(error.contains("gone.bin"), "{error}");
            assert!(!error.contains(dir.path().to_str().unwrap()), "{error}");
        }
    }

    #[test]
    fn a_cache_that_will_be_too_full_is_said_before_the_extraction() {
        let dir = TestDir::new();
        let mut o = options(&dir, "genesis_plus_gx", cd(&dir, "zip"));
        let offer = DiscOffer {
            bytes: 2_000_000,
            over_limit: Some(2_500_000_001),
        };
        let preparer = DiscPreparer {
            find: Arc::new(move |_, _, _| Ok(FoundDisc::Missing(offer))),
            ..DiscPreparer::default()
        };
        let seen = run(&preparer, &mut o, false);
        assert_eq!(seen.result, Ok(DiscPreparation::Ready));
        assert_eq!(
            seen.notices,
            [
                DiscNotice::Extracting { bytes: 2_000_000 },
                DiscNotice::OverLimit {
                    bytes: 2_500_000_001
                },
            ]
        );
        assert!(seen.notices[0].message().shown(Lang::Fr).contains("(2 Mo)"));
        assert!(
            seen.notices[1]
                .message()
                .shown(Lang::Fr)
                .contains("2501 Mo")
        );
    }

    /// The data track of a fake Mega CD disc; `region`: byte of its header.
    fn mega_cd_track(region: u8, needs_32x: bool) -> Vec<u8> {
        let mut data = vec![0; 60 * 2048];
        data[..16].copy_from_slice(b"SEGADISCSYSTEM  ");
        data[0x100..0x110].copy_from_slice(b"SEGA GENESIS    ");
        data[0x20B] = region;
        if needs_32x {
            let boot = b"32X Initial Program";
            data[45 * 2048..][..boot.len()].copy_from_slice(boot);
        }
        data
    }

    const EUROPE: u8 = 0x64;

    fn mega_cd(dir: &TestDir, format: &str, needs_32x: bool) -> PathBuf {
        let track = mega_cd_track(EUROPE, needs_32x);
        let files: [(&str, &[u8]); 2] = [("Dune.cue", SHEET), ("Dune.bin", &track)];
        pack(dir, &format!("Dune.{format}"), &files)
    }

    #[test]
    fn a_32x_cd_is_said_to_another_core_only_which_is_kept() {
        for format in FORMATS {
            for (core, warned) in [("picodrive", false), ("genesis_plus_gx", true)] {
                let dir = TestDir::new();
                let file = mega_cd(&dir, format, true);
                let preparer = DiscPreparer::default();
                // Just extracted, then found in the cache.
                for extracts in [true, false] {
                    let mut o = options(&dir, core, file.clone());
                    let seen = run(&preparer, &mut o, false);
                    assert_eq!(seen.result, Ok(DiscPreparation::Ready));
                    let said = seen.notices.contains(&DiscNotice::Cd32xOtherCore);
                    assert_eq!(said, warned, "{format} {core} {extracts}");
                    let count = usize::from(warned) + usize::from(extracts);
                    assert_eq!(seen.notices.len(), count, "{:?}", seen.notices);
                    assert_eq!(extracted(&o).0, file);
                    assert!(o.core.to_string_lossy().starts_with(core), "kept");
                }
            }
        }
    }

    /// A `.chd` is not read: its name says it, or that of its archive.
    #[test]
    fn a_32x_chd_is_known_by_its_name() {
        const TAGGED: &str = "Night Trap (Sega CD 32X)";
        for format in FORMATS {
            for (archive, inner, warned) in [
                ("Trap", TAGGED, true),
                (TAGGED, "disc", true),
                ("Sonic", "disc", false),
            ] {
                let dir = TestDir::new();
                let entry = format!("{inner}.chd");
                let file = pack(
                    &dir,
                    &format!("{archive}.{format}"),
                    &[(&entry, b"MComprHD")],
                );
                for (core, said) in [("genesis_plus_gx", warned), ("picodrive", false)] {
                    let mut o = options(&dir, core, file.clone());
                    let seen = run(&DiscPreparer::default(), &mut o, false);
                    assert_eq!(seen.result, Ok(DiscPreparation::Ready));
                    assert_eq!(
                        seen.notices.contains(&DiscNotice::Cd32xOtherCore),
                        said,
                        "{format} {archive} {inner} {core}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_region_is_the_one_of_the_header_of_the_cd() {
        for format in FORMATS {
            let dir = TestDir::new();
            let mut o = options(&dir, "genesis_plus_gx", mega_cd(&dir, format, false));
            let seen = run(&DiscPreparer::default(), &mut o, false);
            assert_eq!(seen.result, Ok(DiscPreparation::Ready));
            assert_eq!(o.region, Some(emu_library::DiscRegion::Europe), "{format}");
        }
    }

    #[test]
    fn a_cd_of_another_console_is_refused() {
        for format in FORMATS {
            let dir = TestDir::new();
            let file = mega_cd(&dir, format, false);
            // Extracted by the first run, found in the cache by the second.
            for _ in 0..2 {
                let mut o = options(&dir, "pcsx_rearmed", file.clone());
                let error = run(&DiscPreparer::default(), &mut o, false)
                    .result
                    .unwrap_err()
                    .shown(Lang::Fr)
                    .to_owned();
                let why = crate::content::LaunchRefusal::ForeignDisc
                    .message()
                    .get(Lang::Fr);
                assert_eq!(error, format!("Dune.{format} : {why}"));
                assert_eq!(o.spec, None);
            }
        }
    }

    #[test]
    fn a_cache_found_too_full_by_the_extraction_is_said_once() {
        let too_full = 2_500_000_001;
        for foreseen in [None, Some(too_full)] {
            let dir = TestDir::new();
            let mut o = options(&dir, "genesis_plus_gx", cd(&dir, "zip"));
            let offer = DiscOffer {
                bytes: 2_000_000,
                over_limit: foreseen,
            };
            let real = DiscPreparer::default().extract;
            let preparer = DiscPreparer {
                find: Arc::new(move |_, _, _| Ok(FoundDisc::Missing(offer))),
                extract: Arc::new(move |archive, options, progress, cancel| {
                    let mut probed = real(archive, options, progress, cancel)?;
                    probed.over_limit = Some(too_full);
                    Ok(probed)
                }),
            };
            let seen = run(&preparer, &mut o, false);
            assert_eq!(seen.result, Ok(DiscPreparation::Ready));
            assert_eq!(
                seen.notices,
                [
                    DiscNotice::Extracting { bytes: 2_000_000 },
                    DiscNotice::OverLimit { bytes: too_full },
                ],
                "{foreseen:?}"
            );
        }
    }
}

/// The command line as `emu-app` runs it, up to the window.
fn started(options: &mut LaunchOptions) -> Result<bool, Message> {
    prepare_archived_disc(options, &mut |n| panic!("{n:?}"), &mut |_, _| {})?;
    let ready = prepare_game(options, &mut |_, _| panic!("extracted"))?;
    Ok(matches!(ready, GamePreparation::NotNeeded))
}

/// The core looks for the BIOS and the parent of the game next to the archive.
#[test]
fn an_arcade_archive_is_read_in_place_on_the_command_line() {
    let dir = TestDir::new();
    let seven = archive(&dir, "mslug.7z", "201-p1.p1");
    let zip = seven.with_extension("zip");
    std::fs::write(&zip, b"never opened").unwrap();
    for file in [&zip, &seven] {
        let mut o = options(&dir, "fbneo", file.clone());
        write_info(&o, "fbneo", "zip|7z");
        assert!(started(&mut o).unwrap(), "{file:?}");
        assert_eq!(o.spec, Some(ContentSpec::File(file.clone())));
    }

    let other = TestDir::new();
    let mut o = options(&other, "fbneo", seven.clone());
    assert!(started(&mut o).unwrap(), "without an .info");

    let mut o = options(&dir, "mame2003_plus", zip.clone());
    write_info(&o, "mame2003_plus", "zip");
    assert!(started(&mut o).unwrap());
    assert_eq!(o.spec, Some(ContentSpec::File(zip.clone())));
    let mut o = options(&dir, "mame2003_plus", seven);
    let refused = started(&mut o).unwrap_err();
    assert_eq!(
        refused.shown(Lang::Fr),
        "mslug.7z : Ce core ne lit pas les .7z. Refaites un .zip du même nom."
    );

    let mut o = options(&dir, "gambatte", zip);
    write_info(&o, "gambatte", "gb|gbc");
    prepare_archived_disc(&mut o, &mut |_| {}, &mut |_, _| {}).unwrap();
    assert_eq!(o.spec, None, "another machine");
}
