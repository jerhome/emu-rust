//! 8.4 with real cores (design v8.4 sections 5, 10 and 11): a machine with CDs added by the user, from the scan to the
//! first frames of the game: recognition, BIOS warning, dry run in a child process reading the CD in place, launch.
//!
//! All `#[ignore]`: `scripts/fetch-test-assets.sh --with-7.0`, then
//! `cargo test -p emu-ui --test custom_disc_real -- --ignored --test-threads=1 --nocapture`.
//! Network: `info.zip`, and the cores absent from `tests/cores` (mednafen_pce_fast, neocd), come from the libretro
//! buildbot through the core manager, once, into `target/test-output/custom-disc-cores`.
//!
//! The only free CD that boots without a BIOS is the 240p Test Suite for PlayStation (GPL-2.0). An official machine
//! cannot be added twice and a disc with a PlayStation header is refused elsewhere, so a copy of it with another
//! ISO 9660 system id is played on a fictional machine. The other machines get generated discs: they prove that the
//! core loads them, not that a game starts.
//!
//! « Launch » here is what the library hands to the runtime (the CD and the options of the dry run request) loaded
//! in an `Emulator`: the game window itself is not opened.

#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use egui::Key;
use emu_runtime::{
    CollectSink, ContentSpec, CoreOption, Emulator, EmulatorOptions, NullInput, RuntimeError,
    core_id_from_path,
};
use emu_ui::assets::cores::{BuildbotSource, CoreDirs, CoreId, CoreManager, Platform};
use emu_ui::assets::http::{CancelToken, HttpClient, HttpConfig};
use emu_ui::library_db::{
    Catalog, CustomSystemDraft, Dat, DatEntry, DatSource, DefinitionOrigin, Library,
    disc_extensions, write_custom,
};
use emu_ui::test_support::{Answer, DialogKind, Launched, LibraryHarness};
use emu_ui::{
    Addability, Config, DataDirs, DryRunCommand, addability, dry_run_child_main, resolve_game,
};

const WAIT: Duration = Duration::from_secs(60);
/// The limit of the dry run (ADR 0025 §5).
const TRY_LIMIT: Duration = Duration::from_secs(30);
const NO_BIOS: &str = "Aucun BIOS trouvé";
/// Only in the window of the launch: the banner of the library has [`NO_BIOS`] too.
const STOP_WARNING: &str = "Ne plus avertir";
const FOREIGN: &str = "Ce disque appartient à un autre système";

const CHILD: &str = "EMU_DISC_CHILD";
const ASKED: &str = "EMU_DISC_ASKED";

/// One core per process (ADR 0008), one published catalog.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The child of the dry runs: this test binary, doing what `emu-rust --dry-run-child` does.
#[test]
#[ignore = "child process of the dry runs of this file, does nothing on its own"]
fn dry_run_child_entry() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let request = PathBuf::from(std::env::args_os().next_back().unwrap());
    fs::copy(&request, std::env::var_os(ASKED).unwrap()).unwrap();
    std::process::exit(dry_run_child_main(&request));
}

// ---- assets ------------------------------------------------------------------------------------------------------

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn asset(parts: &[&str]) -> PathBuf {
    let path = parts
        .iter()
        .fold(root().join("tests"), |dir, part| dir.join(part));
    assert!(
        path.is_file(),
        "missing test asset {}: run scripts/fetch-test-assets.sh --with-7.0",
        path.display()
    );
    path
}

/// Puts `core` and its real `.info` in the data folder.
fn install_core(dirs: &DataDirs, core: &str) {
    let platform = Platform::current().unwrap();
    let cache = root()
        .join("target")
        .join("test-output")
        .join("custom-disc-cores");
    let http = HttpClient::new(HttpConfig {
        timeout: Duration::from_secs(600),
        ..HttpConfig::default()
    })
    .unwrap();
    let manager = CoreManager::open(
        CoreDirs::under(&cache, platform),
        platform,
        BuildbotSource::official(),
        http,
    )
    .unwrap();
    let id = CoreId::new(core).unwrap();
    if manager.info(&id).is_none() {
        manager
            .refresh(&mut |_| {}, &CancelToken::new())
            .expect("index and info.zip");
    }
    let file = platform.core_file_name(&id);
    let fetched = root().join("tests").join("cores").join(&file);
    let library = if fetched.is_file() {
        fetched
    } else {
        if manager.verified_path(&id).is_err() {
            if manager.catalog().is_none() {
                manager
                    .refresh(&mut |_| {}, &CancelToken::new())
                    .expect("index and info.zip");
            }
            manager
                .install(&id, &mut |_| {}, &CancelToken::new())
                .expect("core from the buildbot");
        }
        manager.verified_path(&id).unwrap()
    };
    fs::copy(library, dirs.cores.join(&file)).unwrap();
    let info = format!("{core}_libretro.info");
    fs::create_dir_all(dirs.cores.join("info")).unwrap();
    fs::copy(
        manager.dirs().cores.join("info").join(&info),
        dirs.cores.join("info").join(&info),
    )
    .unwrap();
}

/// Every file under `dir` (relative path) with a hash of its content.
fn tree(dir: &Path) -> BTreeMap<PathBuf, u64> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, u64>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                out.insert(path.strip_prefix(base).unwrap().to_owned(), 0);
                walk(base, &path, out);
            } else {
                let hash = fs::read(&path)
                    .unwrap()
                    .iter()
                    .fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
                        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
                    });
                out.insert(path.strip_prefix(base).unwrap().to_owned(), hash);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

// ---- a machine -----------------------------------------------------------------------------------------------------

struct Machine {
    _tmp: tempfile::TempDir,
    dirs: DataDirs,
    id: &'static str,
    core: &'static str,
}

/// The real core installed, then the machine added with the CD formats its real `.info` announces.
fn machine(id: &'static str, database: &str, core: &'static str, extensions: &[&str]) -> Machine {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = DataDirs::under(&tmp.path().canonicalize().unwrap());
    dirs.create_all().unwrap();
    install_core(&dirs, core);
    let info = dirs
        .cores
        .join("info")
        .join(format!("{core}_libretro.info"));
    let info = emu_ui::assets::cores::parse_info(
        CoreId::new(core).unwrap(),
        &fs::read_to_string(info).unwrap(),
    )
    .unwrap();
    assert!(
        matches!(addability(&info), Addability::Ok { .. }),
        "{core}: {:?}",
        addability(&info)
    );
    assert_eq!(disc_extensions(&info.extensions), extensions, "{core}");
    println!(
        "{core}: extensions {:?}, firmware {:?}",
        info.extensions,
        info.firmware.iter().map(|f| &f.path).collect::<Vec<_>>()
    );
    let draft = CustomSystemDraft {
        id: id.into(),
        name: format!("Machine {id}"),
        database: Some(database.into()),
        extensions: extensions.iter().map(|e| (*e).to_owned()).collect(),
        dats: vec![DatSource::Redump],
        screenscraper: None,
        igdb: None,
        cores: vec![core.into()],
        ignored_firmware: Vec::new(),
        computer: false,
        origin: DefinitionOrigin {
            core: core.into(),
            info_name: None,
            created_by: "8.4.0".into(),
            created_unix: 1_764_028_800,
        },
    };
    let file = write_custom(&dirs.custom_systems, &draft, &Catalog::official()).unwrap();
    assert!(
        fs::read_to_string(file)
            .unwrap()
            .starts_with("format = 2\n")
    );
    let load = emu_ui::publish_catalog(&dirs);
    assert!(load.problems.is_empty(), "{:?}", load.problems);
    // Something to compare: a core must neither change nor remove it.
    fs::write(dirs.system.join("notes.txt"), b"of the user").unwrap();
    Machine {
        _tmp: tmp,
        dirs,
        id,
        core,
    }
}

impl Machine {
    fn folder(&self) -> PathBuf {
        let folder = self.dirs.root.join("roms").join(self.id);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn open(&self) -> LibraryHarness {
        let mut config = Config::default();
        config
            .custom_systems
            .content_accepted
            .insert(self.core.to_owned());
        // The model the user set for the Amiga: a CD32 must not start with it.
        config.core_options.insert(
            "puae".into(),
            [("puae_model".to_owned(), "A500".to_owned())].into(),
        );
        let mut h = LibraryHarness::open(self.dirs.clone(), config);
        h.scan(WAIT);
        h
    }

    /// The CDs and the BIOS folder, as they are now.
    fn user_files(&self) -> (BTreeMap<PathBuf, u64>, BTreeMap<PathBuf, u64>) {
        (tree(&self.folder()), tree(&self.dirs.system))
    }
}

fn shown(h: &LibraryHarness) -> String {
    h.drawn().join("\n")
}

/// Enter on the selected game; the first frame of a window only measures it.
fn play(h: &mut LibraryHarness) -> Vec<Launched> {
    let mut out = h.key(Key::Enter);
    out.extend(h.frame());
    out.extend(h.frame());
    out
}

fn until(h: &mut LibraryHarness, what: &str) {
    let deadline = Instant::now() + WAIT;
    while !shown(h).contains(what) {
        assert!(Instant::now() < deadline, "{what}\n{}", shown(h));
        h.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    h.frame();
}

/// What the child of the dry run was asked, and how the try ended.
struct Tried {
    content: PathBuf,
    options: Vec<(String, String)>,
    launched: Vec<Launched>,
    dialog: DialogKind,
    text: String,
}

/// « Essayer puis lancer » of the warning shown now.
fn try_it(m: &Machine, h: &mut LibraryHarness) -> Tried {
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    let asked = m.dirs.root.join("asked.toml");
    h.set_dry_run_command(DryRunCommand {
        program: std::env::current_exe().unwrap(),
        args: ["dry_run_child_entry", "--exact", "--ignored", "--nocapture"]
            .map(Into::into)
            .into(),
        env: vec![
            (CHILD.into(), "1".into()),
            (ASKED.into(), asked.clone().into()),
        ],
    });
    let start = Instant::now();
    h.answer(Answer::Primary);
    let launched = h.wait_try(WAIT);
    let time = start.elapsed();
    println!("{}: dry run of 300 frames in {time:.2?}", m.core);
    assert!(time < TRY_LIMIT, "{time:?}");
    h.frame();
    let request: toml::Table = toml::from_str(&fs::read_to_string(asked).unwrap()).unwrap();
    let text = |v: &toml::Value| v.as_str().unwrap().to_owned();
    Tried {
        content: text(&request["content"]).into(),
        options: request
            .get("options")
            .and_then(|o| o.as_array())
            .into_iter()
            .flatten()
            .map(|o| (text(&o["key"]), text(&o["value"])))
            .collect(),
        launched,
        dialog: h.dialog(),
        text: shown(h),
    }
}

/// The game as the library hands it to the runtime.
fn load(
    m: &Machine,
    content: &Path,
    options: &[(String, String)],
) -> Result<Emulator, RuntimeError> {
    let core = m.dirs.cores.join(format!("{}_libretro.so", m.core));
    let id = core_id_from_path(&core);
    let resolved = resolve_game(&id, ContentSpec::File(content.to_owned()), &m.dirs);
    Emulator::load_content_as(
        &core,
        resolved.spec,
        resolved.identity,
        EmulatorOptions {
            system_dir: m.dirs.system.clone(),
            save_dir: m.dirs.saves.clone(),
            state_dir: m.dirs.states.clone(),
            assets_dir: m.dirs.assets.clone(),
            cache_dir: m.dirs.cache_dir(),
            core_variables: options.to_vec(),
            ..EmulatorOptions::default()
        },
    )
}

/// The first frames of the game: its number of colours, and the options the core declares.
fn first_frames(
    m: &Machine,
    content: &Path,
    options: &[(String, String)],
    frames: u32,
) -> (usize, Vec<CoreOption>) {
    let start = Instant::now();
    let mut emu =
        load(m, content, options).unwrap_or_else(|e| panic!("load {}: {e}", content.display()));
    let mut sink = CollectSink::default();
    for _ in 0..frames {
        emu.run_frame(&mut NullInput, &mut sink).unwrap();
    }
    let frame = emu.frame();
    let mut colours = frame.pixels().as_chunks::<4>().0.to_vec();
    colours.sort_unstable();
    colours.dedup();
    let colours = colours.len();
    let out = root()
        .join("target")
        .join("test-output")
        .join(format!("custom-disc-{}.png", m.id));
    let mut png = png::Encoder::new(
        fs::File::create(&out).unwrap(),
        frame.width(),
        frame.height(),
    );
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()
        .unwrap()
        .write_image_data(frame.pixels())
        .unwrap();
    println!(
        "{}: {frames} frames in {:.2?}, {}x{}, {colours} colours, {}",
        m.core,
        start.elapsed(),
        frame.width(),
        frame.height(),
        out.display()
    );
    (colours, emu.options())
}

// ---- a free CD that boots ----------------------------------------------------------------------------------------

const FREE_DB: &str = "Test - Free CD";
const FREE_TITLE: &str = "240p Test Suite (Free CD)";
const FREE_CUE: &str = "FILE \"track.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";

/// The track of the PlayStation 240p disc with another system id: no header of a known console any more.
fn free_track() -> Vec<u8> {
    let mut bytes = fs::read(asset(&["roms", "psx", "240pTestSuitePS1-EMU.bin"])).unwrap();
    let at = 16 * 2352 + 24 + 8;
    assert_eq!(&bytes[at..at + 11], b"PLAYSTATION");
    bytes[at..at + 11].copy_from_slice(b"FREETESTCD ");
    bytes
}

fn free_machine() -> Machine {
    let m = machine("testcd", FREE_DB, "pcsx_rearmed", &["cue", "chd", "iso"]);
    // The Redump line of the track, under a name no file has.
    let dat = Dat {
        name: "test".into(),
        version: None,
        entries: vec![DatEntry {
            game: FREE_TITLE.into(),
            rom_name: format!("{FREE_TITLE}.bin"),
            size: 865_536,
            crc32: 0x6f48_70f6,
            sha1: None,
            serial: None,
            region: None,
        }],
    };
    let (mut db, _) = Library::open(&m.dirs.library_db).unwrap();
    db.import_dat_source(m.id, DatSource::Redump, &dat, None)
        .unwrap();
    m
}

#[test]
#[ignore = "real core: scripts/fetch-test-assets.sh --with-7.0"]
fn a_free_cd_of_an_added_machine_is_recognised_tried_in_place_and_boots() {
    let _guard = lock();
    let m = free_machine();
    let cue = m.folder().join("renamed.cue");
    fs::write(&cue, FREE_CUE).unwrap();
    fs::write(m.folder().join("track.bin"), free_track()).unwrap();
    let before = m.user_files();

    let mut h = m.open();
    assert_eq!(h.games(), [FREE_TITLE]);
    assert!(play(&mut h).is_empty());
    let text = shown(&h);
    assert!(text.contains(NO_BIOS), "{text}");
    assert!(text.contains(STOP_WARNING), "{text}");
    assert!(
        text.contains(
            "Fichiers acceptés : scph5500.bin, scph5501.bin, scph5502.bin, psxonpsp660.bin."
        ),
        "{text}"
    );
    h.answer(Answer::Primary);
    let tried = try_it(&m, &mut h);
    assert_eq!(tried.content, cue);
    assert_eq!(
        tried.launched.len(),
        1,
        "{:?}\n{}",
        tried.dialog,
        tried.text
    );
    assert_eq!(m.user_files(), before, "after the dry run");

    let (colours, _) = first_frames(&m, &tried.content, &tried.options, 600);
    assert!(colours > 2, "a blank picture");
    assert_eq!(m.user_files(), before, "after the game");
}

#[test]
#[ignore = "real core: scripts/fetch-test-assets.sh --with-7.0"]
fn a_free_cd_in_a_zip_is_extracted_tried_and_boots() {
    let _guard = lock();
    let m = free_machine();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in [
        ("disc.cue", FREE_CUE.as_bytes()),
        ("track.bin", &free_track()),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    let archive = m.folder().join("packed.zip");
    fs::write(&archive, zip.finish().unwrap().into_inner()).unwrap();
    let before = m.user_files();

    let mut h = m.open();
    assert_eq!(h.games(), [FREE_TITLE]);
    play(&mut h);
    until(&mut h, "est un CD dans une archive");
    h.key(Key::Enter);
    until(&mut h, STOP_WARNING);
    h.answer(Answer::Primary);
    let tried = try_it(&m, &mut h);
    assert!(
        tried
            .content
            .starts_with(m.dirs.cache_dir().join("archived.discs")),
        "{}",
        tried.content.display()
    );
    assert_eq!(
        tried.launched.len(),
        1,
        "{:?}\n{}",
        tried.dialog,
        tried.text
    );
    let extracted = tree(tried.content.parent().unwrap());

    let (colours, _) = first_frames(&m, &tried.content, &tried.options, 600);
    assert!(colours > 2, "a blank picture");
    assert_eq!(tree(tried.content.parent().unwrap()), extracted);
    assert_eq!(m.user_files(), before);
}

/// The other free CDs at hand keep the header of their console: the added machine refuses them.
#[test]
#[ignore = "real core: scripts/fetch-test-assets.sh --with-7.0"]
fn the_cd_of_a_known_console_is_refused_by_an_added_machine() {
    let _guard = lock();
    for (folder, files) in [
        (
            "psx",
            &["240pTestSuitePS1-EMU.cue", "240pTestSuitePS1-EMU.bin"][..],
        ),
        (
            "240pSuite-SegaCD-1.21-USA",
            &[
                "240pSuite_USA.cue",
                "240p_SegaCD_USA.iso",
                "240p_SegaCD_Track-02.wav",
                "240p_SegaCD_Track-03.wav",
            ][..],
        ),
    ] {
        let m = machine("testcd", FREE_DB, "pcsx_rearmed", &["cue", "chd", "iso"]);
        for file in files {
            fs::copy(asset(&["roms", folder, file]), m.folder().join(file)).unwrap();
        }
        let mut h = m.open();
        assert_eq!(h.games().len(), 1, "{:?}", h.games());
        assert!(play(&mut h).is_empty());
        assert!(shown(&h).contains(FOREIGN), "{folder}\n{}", shown(&h));
    }
}

// ---- the three machines of the version, on generated discs -----------------------------------------------------------

/// A sheet of one audio and one data track (the layout of a PC Engine or Neo Geo CD), of no game.
fn generated_cd(m: &Machine, data_first: bool) -> PathBuf {
    let data: Vec<u8> = (0..600 * 2352u32).map(|i| (i * 31 % 251) as u8).collect();
    fs::write(m.folder().join("data.bin"), data).unwrap();
    fs::write(m.folder().join("audio.bin"), vec![0; 300 * 2352]).unwrap();
    let track = |n: u8, file: &str, mode: &str| {
        format!("FILE \"{file}\" BINARY\n  TRACK 0{n} {mode}\n    INDEX 01 00:00:00\n")
    };
    let sheet = if data_first {
        track(1, "data.bin", "MODE1/2352") + &track(2, "audio.bin", "AUDIO")
    } else {
        track(1, "audio.bin", "AUDIO") + &track(2, "data.bin", "MODE1/2352")
    };
    let cue = m.folder().join("Generated.cue");
    fs::write(&cue, sheet).unwrap();
    cue
}

/// Play with no BIOS at all: the warning, then the dry run with the real core.
fn without_bios(m: &Machine, files: &str) -> (LibraryHarness, Tried) {
    let mut h = m.open();
    assert_eq!(h.games(), ["Generated"]);
    assert!(play(&mut h).is_empty());
    let text = shown(&h);
    assert!(text.contains(NO_BIOS), "{text}");
    assert!(text.contains(STOP_WARNING), "{text}");
    assert!(
        text.contains(&format!("Fichiers acceptés : {files}.")),
        "{files}\n{text}"
    );
    h.answer(Answer::Primary);
    let tried = try_it(m, &mut h);
    println!(
        "{}: after the try {:?}, {} launch(es), options {:?}\n{}",
        m.core,
        tried.dialog,
        tried.launched.len(),
        tried.options,
        if tried.launched.is_empty() {
            tried.text.as_str()
        } else {
            ""
        }
    );
    (h, tried)
}

#[test]
#[ignore = "real core: downloads mednafen_pce_fast from the libretro buildbot"]
fn a_pc_engine_cd_without_system_card() {
    let _guard = lock();
    let m = machine(
        "pcenginecd",
        "NEC - PC Engine CD - TurboGrafx-CD",
        "mednafen_pce_fast",
        &["cue", "chd"],
    );
    let cue = generated_cd(&m, false);
    let before = m.user_files();
    let (_, tried) = without_bios(&m, "syscard3.pce, syscard2.pce, syscard1.pce, gexpress.pce");
    assert_eq!(tried.content, cue);
    // No System Card: the core refuses the CD and the launch says so.
    assert_eq!(tried.launched, []);
    assert_eq!(tried.dialog, DialogKind::Failed, "{}", tried.text);
    assert!(
        tried.text.contains("Le core n'a pas pu charger le jeu"),
        "{}",
        tried.text
    );
    let refusal = load(&m, &tried.content, &tried.options).err().unwrap();
    println!("mednafen_pce_fast refuses: {refusal:?}");
    assert_eq!(m.user_files(), before);
}

#[test]
#[ignore = "real core: downloads neocd from the libretro buildbot"]
fn a_neo_geo_cd_without_bios() {
    let _guard = lock();
    let m = machine("neogeocd", "SNK - Neo Geo CD", "neocd", &["cue", "chd"]);
    let cue = generated_cd(&m, true);
    let before = m.user_files();
    let (_, tried) = without_bios(
        &m,
        "neocd/neocd_f.rom, neocd/neocd_sf.rom, neocd/front-sp1.bin, neocd/neocd_t.rom, \
         neocd/neocd_st.rom, neocd/top-sp1.bin, neocd/neocd_z.rom, neocd/neocd_sz.rom, \
         neocd/neocd.bin, neocd/ng-lo.rom, neocd/000-lo.lo, neocd/uni-bioscd.rom",
    );
    assert_eq!(tried.content, cue);
    assert_eq!(
        tried.launched.len(),
        1,
        "{:?}\n{}",
        tried.dialog,
        tried.text
    );
    first_frames(&m, &tried.content, &tried.options, 600);
    assert_eq!(m.user_files(), before);
}

#[test]
#[ignore = "real core: scripts/fetch-test-assets.sh"]
fn a_cd32_starts_as_a_cd32_on_the_real_puae() {
    let _guard = lock();
    let m = machine("cd32", "Commodore - CD32", "puae", &["cue", "chd", "iso"]);
    let cue = generated_cd(&m, true);
    let before = m.user_files();
    let (_, tried) = without_bios(&m, "kick40060.CD32, kick40060.CD32.ext");
    assert_eq!(tried.content, cue);
    assert!(
        tried
            .options
            .contains(&("puae_model".to_owned(), "CD32".to_owned())),
        "{:?}",
        tried.options
    );
    assert_eq!(
        tried.launched.len(),
        1,
        "{:?}\n{}",
        tried.dialog,
        tried.text
    );
    assert_eq!(m.user_files(), before, "after the dry run");

    let (_, options) = first_frames(&m, &tried.content, &tried.options, 600);
    let model = options.iter().find(|o| o.key == "puae_model").unwrap();
    let values: Vec<&str> = model.values.iter().map(|v| v.value.as_str()).collect();
    for value in ["CD32", "CDTV"] {
        assert!(values.contains(&value), "{values:?}");
    }
    assert_eq!(model.current, "CD32");
    assert_eq!(m.user_files(), before, "after the game");
}
