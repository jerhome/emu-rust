//! The launch gate with a real custom system (design 8.0 §0.12, ADR 0025 §5 to §7): a definition on disk is
//! published as the process-wide catalog, then games of that system are launched through the library screen.
//! Acceptance of an unexamined core, « non testé » warning, dry run then direct launch, « Ça marche chez moi »,
//! games that cannot be tried, official systems untouched. The child of the dry run is a shell script (Unix);
//! everything else runs everywhere. Every test shares the one published catalog and has its own data folder.

#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use egui::Key;
use emu_ui::library_db::{
    Catalog, CustomSystemDraft, DatSource, DefinitionOrigin, systems, write_custom,
};
use emu_ui::test_support::{
    Answer, DialogKind, GameToLaunch, Launched, LibraryHarness, hold_catalog,
};
use emu_ui::{Config, DataDirs};

const CORE: &str = "acme_core";
const SYSTEM_KEY: &str = "Acme - Fictional Console";

/// One test at a time: the catalog is shared and cores are loaded one per process.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Publishes `acme` once; the folder of its definition lives as long as the process.
fn publish_acme() {
    static DEFINITIONS: OnceLock<tempfile::TempDir> = OnceLock::new();
    DEFINITIONS.get_or_init(|| {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = DataDirs::under(tmp.path());
        let draft = CustomSystemDraft {
            id: "acme".into(),
            name: "Acme Fictional Console".into(),
            database: Some(SYSTEM_KEY.into()),
            extensions: vec!["fic".into()],
            dats: vec![DatSource::NoIntro],
            screenscraper: None,
            igdb: None,
            cores: vec![CORE.into()],
            ignored_firmware: Vec::new(),
            computer: false,
            origin: DefinitionOrigin {
                core: CORE.into(),
                info_name: None,
                created_by: "8.0.0".into(),
                created_unix: 1_764_028_800,
            },
        };
        write_custom(&dirs.custom_systems, &draft, &Catalog::official()).unwrap();
        let load = emu_ui::publish_catalog(&dirs);
        assert!(load.problems.is_empty(), "{:?}", load.problems);
        tmp
    });
    assert!(
        systems().iter().any(|s| s.id == "acme" && s.is_custom()),
        "the definition is published"
    );
}

struct Fixture {
    _tmp: tempfile::TempDir,
    dirs: DataDirs,
    core: PathBuf,
    game: PathBuf,
}

fn fixture() -> Fixture {
    publish_acme();
    let tmp = tempfile::tempdir().unwrap();
    let dirs = DataDirs::under(tmp.path());
    dirs.create_all().unwrap();
    let core = tmp.path().join("acme_core_libretro.bin");
    std::fs::write(&core, b"core bytes").unwrap();
    let folder = tmp.path().join("roms").join("acme");
    std::fs::create_dir_all(&folder).unwrap();
    let game = folder.join("Game.fic");
    std::fs::write(&game, b"rom").unwrap();
    Fixture {
        _tmp: tmp,
        dirs,
        core,
        game,
    }
}

fn config(accepted: bool, works_for_me: bool) -> Config {
    let mut config = Config::default();
    if accepted {
        config
            .custom_systems
            .content_accepted
            .insert(CORE.to_owned());
    }
    if works_for_me {
        config
            .custom_systems
            .works_for_me
            .insert(format!("{CORE}@acme"));
    }
    config
}

fn to_launch<'a>(f: &'a Fixture, title: &'a str, file: &'a Path) -> GameToLaunch<'a> {
    GameToLaunch {
        system_key: SYSTEM_KEY,
        title,
        core: CORE,
        core_path: &f.core,
        file,
    }
}

// ---- machines with CDs (design 8.4 section 5) --------------------------------------------------------------------

const PCE_CD: &str = "NEC - PC Engine CD - TurboGrafx-CD";
const CD32: &str = "Commodore - CD32";
const NO_BIOS: &str = "Aucun BIOS trouvé";
/// Only in the window of the launch: the library has [`NO_BIOS`] too.
const STOP_WARNING: &str = "Ne plus avertir";
const WAIT: Duration = Duration::from_secs(30);

/// A data folder with one machine with CDs and its core, played from the grid: every gate of the launch is met.
struct Machine {
    _tmp: tempfile::TempDir,
    dirs: DataDirs,
    id: &'static str,
    core: &'static str,
}

/// `bios`: the files the core announces, all optional as those of the real cores.
fn machine(id: &'static str, database: &str, core: &'static str, bios: &[&str]) -> Machine {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = DataDirs::under(&tmp.path().canonicalize().unwrap());
    dirs.create_all().unwrap();
    let draft = |id: &str, database: &str, extensions: &[&str], core: &str| CustomSystemDraft {
        id: id.into(),
        name: format!("Machine {id}"),
        database: Some(database.into()),
        extensions: extensions.iter().map(|e| (*e).to_owned()).collect(),
        dats: Vec::new(),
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
    // `acme` too: the other tests of this process count on it.
    publish_acme();
    for draft in [
        draft("acme", SYSTEM_KEY, &["fic"], CORE),
        draft(id, database, &["cue", "chd", "iso"], core),
    ] {
        write_custom(&dirs.custom_systems, &draft, &Catalog::official()).unwrap();
    }
    let load = emu_ui::publish_catalog(&dirs);
    assert!(load.problems.is_empty(), "{:?}", load.problems);
    let info = dirs.cores.join("info");
    std::fs::create_dir_all(&info).unwrap();
    let mut text = format!(
        "display_name = \"{core}\"\nsupported_extensions = \"cue|chd|iso|adf\"\nfirmware_count = {}\n",
        bios.len()
    );
    for (i, file) in bios.iter().enumerate() {
        text += &format!(
            "firmware{i}_desc = \"{file}\"\nfirmware{i}_path = \"{file}\"\nfirmware{i}_opt = \"true\"\n"
        );
    }
    std::fs::write(info.join(format!("{core}_libretro.info")), text).unwrap();
    let library = format!("{core}_libretro{}", std::env::consts::DLL_SUFFIX);
    std::fs::write(dirs.cores.join(library), b"not loaded").unwrap();
    Machine {
        _tmp: tmp,
        dirs,
        id,
        core,
    }
}

fn pc_engine_cd() -> Machine {
    machine(
        "pcenginecd",
        PCE_CD,
        "mednafen_pce_fast",
        &["syscard3.pce", "gexpress.pce"],
    )
}

/// The Kickstarts puae announces: those of every Amiga.
fn cd32() -> Machine {
    machine(
        "cd32",
        CD32,
        "puae",
        &["kick34005.A500", "kick40060.CD32", "kick40060.CD32.ext"],
    )
}

impl Machine {
    /// `roms/<id>/<file>`.
    fn put(&self, file: &str, bytes: &[u8]) -> PathBuf {
        let folder = self.dirs.root.join("roms").join(self.id);
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(file);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// The `.info` of the core lists one more extension.
    #[cfg(unix)]
    fn core_reads(&self, extension: &str) {
        let info = self.dirs.cores.join("info");
        let info = info.join(format!("{}_libretro.info", self.core));
        let text = std::fs::read_to_string(&info).unwrap();
        let more = text.replace("chd|iso", &format!("chd|{extension}|iso"));
        assert_ne!(more, text);
        std::fs::write(info, more).unwrap();
    }

    fn bios(&self, file: &str) {
        std::fs::write(self.dirs.system.join(file), b"of an unknown version").unwrap();
    }

    /// `<name>.cue` and its two tracks.
    fn cd(&self, name: &str) -> PathBuf {
        self.put(&format!("{name} (Track 1).bin"), &[1; 2352]);
        self.put(&format!("{name} (Track 2).bin"), &[2; 4704]);
        let sheet = format!(
            "FILE \"{name} (Track 1).bin\" BINARY\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n\
             FILE \"{name} (Track 2).bin\" BINARY\n  TRACK 02 MODE1/2352\n    INDEX 01 00:00:00\n"
        );
        self.put(&format!("{name}.cue"), sheet.as_bytes())
    }

    /// The library after a scan, the unverified content of the core accepted.
    fn open(&self) -> LibraryHarness {
        self.open_with(Config::default())
    }

    fn open_with(&self, mut config: Config) -> LibraryHarness {
        config
            .custom_systems
            .content_accepted
            .insert(self.core.to_owned());
        let mut h = LibraryHarness::open(self.dirs.clone(), config);
        h.scan(WAIT);
        h
    }
}

/// Enter on the selected game; the first frame of a window only measures it.
fn play(h: &mut LibraryHarness) -> Vec<Launched> {
    let mut out = h.key(Key::Enter);
    out.extend(h.frame());
    out.extend(h.frame());
    out
}

fn shown(h: &LibraryHarness) -> String {
    h.drawn().join("\n")
}

#[test]
fn a_cd_without_any_bios_is_announced_with_the_files_before_the_launch() {
    let _guard = lock();
    let m = pc_engine_cd();
    m.cd("Game");
    let mut h = m.open();
    assert_eq!(h.games(), ["Game"]);
    assert!(play(&mut h).is_empty());
    let text = shown(&h);
    assert!(
        text.contains(
            "Aucun BIOS trouvé. Selon le core, le jeu peut ne pas démarrer ou marcher moins bien."
        ),
        "{text}"
    );
    assert!(text.contains("syscard3.pce, gexpress.pce"), "{text}");
    assert!(text.contains(STOP_WARNING), "{text}");
    // « Annuler »: nothing starts.
    assert!(h.answer(Answer::Cancel).is_empty());
    assert_eq!(h.dialog(), DialogKind::None);
    // « Lancer quand même »: the launch goes on with the warning of an untested machine.
    play(&mut h);
    assert!(h.answer(Answer::Primary).is_empty());
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
}

#[test]
fn one_bios_file_is_enough_whatever_its_content() {
    let _guard = lock();
    let m = pc_engine_cd();
    m.cd("Game");
    m.bios("gexpress.pce");
    let mut h = m.open();
    assert!(play(&mut h).is_empty());
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    assert!(!shown(&h).contains(NO_BIOS));
}

#[test]
fn the_kickstart_of_an_amiga_500_is_no_bios_for_a_cd32() {
    let _guard = lock();
    let m = cd32();
    m.cd("Game");
    m.bios("kick34005.A500");
    let mut h = m.open();
    play(&mut h);
    let text = shown(&h);
    assert!(text.contains(STOP_WARNING), "{text}");
    assert!(
        text.contains("Fichiers acceptés : kick40060.CD32, kick40060.CD32.ext."),
        "{text}"
    );
    h.answer(Answer::Cancel);
    m.bios("kick40060.CD32");
    play(&mut h);
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
}

/// The definition of `id` on the disk.
fn definition(m: &Machine) -> CustomSystemDraft {
    let catalog = Catalog::load(&m.dirs.custom_systems).catalog;
    CustomSystemDraft::from_custom(&catalog, m.id).unwrap()
}

/// « Ne plus avertir »: the game goes on, and the next one starts without that question, even while a scan holds the
/// catalog in use.
#[test]
fn a_warning_refused_for_good_does_not_come_back() {
    let _guard = lock();
    let m = pc_engine_cd();
    m.cd("Game");
    let mut h = m.open();
    let hold = hold_catalog();
    play(&mut h);
    assert!(shown(&h).contains(STOP_WARNING));
    h.answer(Answer::Secondary);
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    assert_eq!(
        definition(&m).ignored_firmware,
        ["syscard3.pce", "gexpress.pce"]
    );
    h.answer(Answer::Cancel);
    play(&mut h);
    assert_eq!(
        h.dialog(),
        DialogKind::Untested { can_try: true },
        "the catalog is not published yet"
    );
    h.answer(Answer::Cancel);
    drop(hold);
    h.wait_publication(WAIT);
    play(&mut h);
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    assert_eq!(h.games(), ["Game"]);
}

/// The definition cannot change: the player is told in the game, which starts all the same.
#[test]
fn a_warning_that_cannot_be_refused_for_good_does_not_stop_the_game() {
    let _guard = lock();
    let blocked = |break_it: fn(&Machine), told: &str| {
        let m = pc_engine_cd();
        m.cd("Game");
        let mut config = Config::default();
        config
            .custom_systems
            .works_for_me
            .insert(format!("{}@{}", m.core, m.id));
        let mut h = m.open_with(config);
        play(&mut h);
        assert!(shown(&h).contains(STOP_WARNING));
        break_it(&m);
        let launched = h.answer(Answer::Secondary);
        assert_eq!(launched.len(), 1, "{launched:?}");
        let warnings = &launched[0].warnings;
        assert!(warnings.iter().any(|w| w.contains(told)), "{warnings:?}");
    };
    blocked(
        |m| std::fs::remove_file(m.dirs.custom_systems.join("pcenginecd.toml")).unwrap(),
        "n'a pas pu être écrite",
    );
    // The journals of the switches cannot be read: no definition may be touched.
    blocked(
        |m| {
            let _ = std::fs::remove_dir_all(&m.dirs.tidy_journals);
            std::fs::write(&m.dirs.tidy_journals, b"not a folder").unwrap();
        },
        "le système n'est pas modifié",
    );
}

/// A switch of the machine whose end is due holds its definition: the game starts, the definition stays as it is.
#[test]
fn a_warning_is_not_refused_for_good_during_a_switch() {
    use emu_ui::library_db::{KeysChoice, Library, SwitchChoices, SwitchMove, TidyOptions};

    let _guard = lock();
    let m = pc_engine_cd();
    m.cd("Zz Moved");
    drop(m.open());
    let (mut db, _) = Library::open(&m.dirs.library_db).unwrap();
    let options = TidyOptions::new(&m.dirs.root.join("roms"), &m.dirs.tidy_journals)
        .unwrap()
        .with_systems_dir(&m.dirs.custom_systems);
    let switch = SwitchMove {
        custom_id: m.id.into(),
        official_id: "megacd".into(),
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let official = Catalog::official();
    let plan = db
        .plan_switch(&options, &official, &switch, &cancel, &mut |_| {})
        .unwrap();
    let choices = SwitchChoices {
        keys: KeysChoice::KeepUser,
        prior_preference: None,
        prior_profile: None,
    };
    db.apply_switch(&options, &plan, &choices, &cancel, &mut |_| {})
        .unwrap();
    drop(db);

    m.cd("Game");
    let mut config = Config::default();
    config
        .custom_systems
        .works_for_me
        .insert(format!("{}@{}", m.core, m.id));
    let mut h = m.open_with(config);
    // The game that was there before the scan is selected: « Game » is on its left.
    h.key(Key::ArrowLeft);
    play(&mut h);
    assert!(shown(&h).contains(STOP_WARNING), "{}", shown(&h));
    let launched = h.answer(Answer::Secondary);
    assert_eq!(launched.len(), 1, "{launched:?}");
    let warnings = &launched[0].warnings;
    assert!(
        warnings.iter().any(|w| w.contains("bascule")),
        "{warnings:?}"
    );
    assert!(definition(&m).ignored_firmware.is_empty());
}

/// The definition is read again when the player answers: what changed meanwhile stays.
#[test]
fn a_warning_refused_for_good_keeps_what_changed_in_the_definition() {
    let _guard = lock();
    let m = pc_engine_cd();
    m.cd("Game");
    let mut h = m.open();
    play(&mut h);
    assert!(shown(&h).contains(STOP_WARNING));
    let mut changed = definition(&m);
    changed.name = "Renamed".into();
    changed.igdb = Some(150);
    changed.dats = vec![DatSource::Redump];
    changed.extensions = vec!["cue".into()];
    let on_disk = Catalog::load(&m.dirs.custom_systems).catalog;
    write_custom(&m.dirs.custom_systems, &changed, &on_disk).unwrap();
    h.answer(Answer::Secondary);
    changed.ignored_firmware = vec!["syscard3.pce".into(), "gexpress.pce".into()];
    assert_eq!(definition(&m), changed);
}

/// The form of the settings, open since before the answer, is saved after it (here by the end of its search).
#[test]
fn a_form_left_open_does_not_bring_the_warning_back() {
    let _guard = lock();
    let m = pc_engine_cd();
    m.cd("Game");
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let server = rt.block_on(wiremock::MockServer::start());
    let dat = "clrmamepro (\n\tname \"PC Engine CD\"\n)\n\ngame (\n\tname \"Zz (Japan)\"\n\
               \trom ( name \"Zz (Japan).bin\" size 9408 crc 389c2d3c )\n)\n";
    rt.block_on(
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_string(dat))
            .mount(&server),
    );
    let mut h = m.open();
    h.set_dat_source(&format!("{}/", server.uri()));
    play(&mut h);
    assert!(shown(&h).contains(STOP_WARNING));
    h.search_database(m.id);
    h.answer(Answer::Secondary);
    h.wait_dat_work(WAIT);
    let saved = definition(&m);
    assert_eq!(saved.dats, [DatSource::Redump], "the form was saved");
    assert_eq!(saved.ignored_firmware, ["syscard3.pce", "gexpress.pce"]);
}

#[test]
fn a_missing_bios_then_the_core_then_the_machine_are_asked_about_in_that_order() {
    let _guard = lock();
    let m = pc_engine_cd();
    m.cd("Game");
    let mut h = LibraryHarness::open(m.dirs.clone(), Config::default());
    h.scan(WAIT);
    play(&mut h);
    assert!(shown(&h).contains(STOP_WARNING));
    assert!(h.answer(Answer::Primary).is_empty());
    assert_eq!(h.dialog(), DialogKind::Accept);
    assert!(h.answer(Answer::Primary).is_empty());
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
}

/// The disc comes after the questions about the BIOS and the core, before what is tried; none of them comes twice.
#[cfg(unix)]
#[test]
fn the_disc_is_asked_for_after_the_bios_and_the_core_and_before_the_try() {
    let _guard = lock();
    let m = pc_engine_cd();
    m.cd("Game (Disc 1)");
    let second = m.cd("Game (Disc 2)");
    let mut h = LibraryHarness::open(m.dirs.clone(), Config::default());
    h.scan(WAIT);
    let copy = m.dirs.root.join("asked.toml");
    h.set_dry_run_command(recording(&copy));
    play(&mut h);
    assert!(shown(&h).contains(STOP_WARNING));
    assert!(h.answer(Answer::Primary).is_empty());
    assert_eq!(h.dialog(), DialogKind::Accept);
    assert!(h.answer(Answer::Primary).is_empty());
    // The first frame of a window only measures it.
    h.frame();
    h.frame();
    assert!(shown(&h).contains(WHICH_DISC), "{}", shown(&h));
    h.key(Key::ArrowDown);
    assert!(h.key(Key::Enter).is_empty());
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    assert!(h.answer(Answer::Primary).is_empty());
    assert_eq!(h.wait_try(WAIT).len(), 1);
    assert_eq!(asked(&copy).0, second);
}

/// Several archives are not grouped: each CD stays a game, and no disc is asked for.
#[test]
fn the_discs_of_a_game_in_archives_stay_separate_games() {
    use std::io::Write as _;

    let _guard = lock();
    let m = pc_engine_cd();
    for n in [1, 2] {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        let sheet = b"FILE \"disc.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n";
        for (name, bytes) in [("disc.cue", &sheet[..]), ("disc.bin", &[7; 4704])] {
            zip.start_file(name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        m.put(&format!("Game (Disc {n}).zip"), &bytes);
    }
    assert_eq!(m.open().games().len(), 2);
}

#[test]
fn the_library_shows_the_missing_bios_of_a_cd_only_when_there_is_none() {
    let _guard = lock();
    let m = cd32();
    m.cd("Game");
    let mut h = m.open();
    h.frame();
    let text = shown(&h);
    assert!(text.contains(NO_BIOS), "{text}");
    assert!(
        text.contains("kick40060.CD32, kick40060.CD32.ext"),
        "{text}"
    );
    assert!(!text.contains("kick34005.A500"), "{text}");
    assert!(text.contains("Importer…"), "{text}");
    // One of the two is enough, and the Kickstart of the Amiga 500 is asked for nowhere.
    m.bios("kick40060.CD32.ext");
    let mut h = m.open();
    h.frame();
    let text = shown(&h);
    assert!(!text.contains(NO_BIOS), "{text}");
    assert!(!text.contains("kick"), "{text}");
}

#[test]
fn a_cd_in_a_format_that_is_not_read_is_reported_with_what_to_do() {
    let _guard = lock();
    let m = pc_engine_cd();
    m.put("Old.ccd", b"[CloneCD]");
    m.cd("Game");
    let mut h = m.open();
    let status = h.status().unwrap();
    assert!(
        status.contains("1 CD dans un format non pris en charge"),
        "{status}"
    );
    h.frame();
    assert!(shown(&h).contains("Voir les fichiers non lus"));
    h.open_scan_errors();
    let text = shown(&h);
    assert!(
        text.contains("Old.ccd : Format de CD non pris en charge : convertissez le CD en .chd"),
        "{text}"
    );
}

/// A child that says the game ran and leaves its request in `copy`.
#[cfg(unix)]
fn recording(copy: &Path) -> emu_ui::DryRunCommand {
    let mut command = shell(&format!("cp \"$1\" \"$COPY\"; {CHILD_RAN}"));
    command.env = vec![("COPY".into(), copy.into())];
    command
}

/// The file to play and the core options.
#[cfg(unix)]
type Asked = (PathBuf, Vec<(String, String)>);

/// What the child of [`recording`] was asked.
#[cfg(unix)]
fn asked(copy: &Path) -> Asked {
    let request: toml::Table = toml::from_str(&std::fs::read_to_string(copy).unwrap()).unwrap();
    let text = |v: &toml::Value| v.as_str().unwrap().to_owned();
    let options = request["options"].as_array().unwrap().iter();
    (
        text(&request["content"]).into(),
        options
            .map(|o| (text(&o["key"]), text(&o["value"])))
            .collect(),
    )
}

/// Every file under `dir` with its content, sorted.
#[cfg(unix)]
fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut all: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| (p.clone(), std::fs::read(p).unwrap()))
        .collect();
    all.sort();
    all
}

/// « Essayer puis lancer » of the selected game: what the child was asked and the launches.
#[cfg(unix)]
fn tried(m: &Machine, h: &mut LibraryHarness) -> (Asked, Vec<Launched>) {
    let copy = m.dirs.root.join("asked.toml");
    h.set_dry_run_command(recording(&copy));
    play(h);
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    h.answer(Answer::Primary);
    let launched = h.wait_try(WAIT);
    (asked(&copy), launched)
}

#[cfg(unix)]
#[test]
fn a_cd_is_tried_where_it_is_then_launches_at_once() {
    let _guard = lock();
    let m = pc_engine_cd();
    let cue = m.cd("Game");
    m.bios("syscard3.pce");
    let before = files(cue.parent().unwrap());
    let mut h = m.open();
    let ((content, _), launched) = tried(&m, &mut h);
    assert_eq!(content, cue);
    assert_eq!(launched.len(), 1, "{launched:?}");
    assert_eq!(files(cue.parent().unwrap()), before);
    let again = play(&mut h);
    assert_eq!(again.len(), 1, "no question the second time: {}", shown(&h));
}

/// The size limit is that of a copy: there is none here.
#[cfg(unix)]
#[test]
fn a_cd_larger_than_what_is_copied_is_tried() {
    let _guard = lock();
    let m = pc_engine_cd();
    let chd = m.put("Big.chd", b"");
    std::fs::File::options()
        .write(true)
        .open(&chd)
        .unwrap()
        .set_len(300 * 1024 * 1024)
        .unwrap();
    m.bios("syscard3.pce");
    let ((content, _), launched) = tried(&m, &mut m.open());
    assert_eq!(content, chd);
    assert_eq!(launched.len(), 1, "{launched:?}");
}

#[cfg(unix)]
#[test]
fn a_game_on_two_cds_is_tried_with_the_first_one() {
    let _guard = lock();
    let m = pc_engine_cd();
    m.core_reads("m3u");
    let first = m.cd("Game (Disc 1)");
    m.cd("Game (Disc 2)");
    m.bios("syscard3.pce");
    let mut h = m.open();
    assert_eq!(h.games(), ["Game"]);
    let ((content, _), launched) = tried(&m, &mut h);
    assert_eq!(content, first);
    assert_eq!(launched.len(), 1, "{launched:?}");
    assert_eq!(play(&mut h).len(), 1);
}

#[cfg(unix)]
const WHICH_DISC: &str = "Quel disque lancer ?";

/// The core changes no disc: the player says which one first, and the try and the game are about that one.
#[cfg(unix)]
#[test]
fn a_core_that_changes_no_disc_asks_which_one_to_start() {
    let _guard = lock();
    let m = pc_engine_cd();
    let first = m.cd("Game (Disc 1)");
    let second = m.cd("Game (Disc 2)");
    m.bios("syscard3.pce");
    let mut h = m.open();
    let copy = m.dirs.root.join("asked.toml");
    h.set_dry_run_command(recording(&copy));
    assert_eq!(h.games(), ["Game"]);

    play(&mut h);
    let text = shown(&h);
    assert!(text.contains(WHICH_DISC), "{text}");
    assert!(text.contains("Disque 1 : Game (Disc 1).cue"), "{text}");
    assert!(text.contains("Disque 2 : Game (Disc 2).cue"), "{text}");
    // Échap: nothing starts.
    h.key(Key::Escape);
    h.frame();
    assert_eq!(h.dialog(), DialogKind::None);

    // The first disc has the focus.
    play(&mut h);
    h.key(Key::Enter);
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    h.answer(Answer::Cancel);

    play(&mut h);
    h.key(Key::ArrowDown);
    h.key(Key::Enter);
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    h.answer(Answer::Primary);
    assert_eq!(h.wait_try(WAIT).len(), 1);
    assert_eq!(asked(&copy).0, second);

    // The game is known to run: only the disc is asked for.
    assert!(play(&mut h).is_empty());
    assert!(shown(&h).contains(WHICH_DISC));
    assert_eq!(h.key(Key::Enter).len(), 1);
    assert_eq!(h.dialog(), DialogKind::None);
    assert!(first.is_file());
}

/// The model set for the Amiga does not start the CDs of the CD32; the one of the game does.
#[cfg(unix)]
#[test]
fn a_cd32_is_tried_with_the_options_of_its_launch() {
    let _guard = lock();
    let m = cd32();
    m.cd("Game");
    m.bios("kick40060.CD32");
    let mut config = Config::default();
    config.core_options.insert(
        "puae".into(),
        [("puae_model", "A500"), ("puae_region", "ntsc")]
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .into(),
    );
    let ((_, options), _) = tried(&m, &mut m.open_with(config.clone()));
    let value = |options: &[(String, String)], key: &str| {
        let found = options.iter().find(|(k, _)| k == key);
        found.map(|(_, v)| v.clone())
    };
    assert_eq!(value(&options, "puae_model").as_deref(), Some("CD32"));
    assert_eq!(value(&options, "puae_region").as_deref(), Some("ntsc"));
    assert_eq!(value(&options, "puae_kickstart"), None);
    // Nothing is written.
    let saved = Config::load(&m.dirs.config_file).unwrap_or_default();
    assert!(!format!("{:?}", saved.core_options).contains("CD32"));

    let own = m.dirs.game_options.join("puae");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(
        own.join("Game.toml"),
        "[core_options]\npuae_model = \"A1200\"\n",
    )
    .unwrap();
    std::fs::remove_file(m.dirs.cache_dir().join("dry-runs.toml")).unwrap();
    let ((_, options), _) = tried(&m, &mut m.open_with(config));
    assert_eq!(value(&options, "puae_model").as_deref(), Some("A1200"));
}

/// The options of the game are those of all its discs, even when another game took its name first.
#[cfg(unix)]
#[test]
fn a_disc_chosen_is_tried_with_the_options_of_the_game() {
    const CORE: &str = "mednafen_pce_fast";
    let _guard = lock();
    let m = pc_engine_cd();
    let first = m.cd("Game (Disc 1)");
    let second = m.cd("Game (Disc 2)");
    m.bios("syscard3.pce");
    let other = m.dirs.root.join("Game.cue");
    std::fs::write(&other, b"another game").unwrap();
    let (saves, states) = (m.dirs.saves.join(CORE), m.dirs.states.join(CORE));
    let own = m.dirs.game_options.join(CORE);
    std::fs::create_dir_all(&own).unwrap();
    for (disc, name, speed) in [(&other, "Game", "1"), (&first, "Game (2)", "4")] {
        let spec = emu_runtime::ContentSpec::Media {
            set: emu_runtime::MediaSet {
                name: "Game".into(),
                images: vec![disc.clone()],
                playlist: None,
                launch: None,
            },
            rules: emu_runtime::MediaRules::new(emu_runtime::MediaPolicy::Direct),
        };
        let request = emu_runtime::identity_request_for(&spec, &saves, &states);
        let identity = emu_runtime::resolve_game_identity(&request).unwrap();
        assert_eq!(identity.save_name, name);
        let text = format!("[core_options]\npce_fast_cdspeed = \"{speed}\"\n");
        std::fs::write(own.join(format!("{name}.toml")), text).unwrap();
    }

    let mut h = m.open();
    let copy = m.dirs.root.join("asked.toml");
    h.set_dry_run_command(recording(&copy));
    play(&mut h);
    h.key(Key::ArrowDown);
    h.key(Key::Enter);
    h.answer(Answer::Primary);
    assert_eq!(h.wait_try(WAIT).len(), 1);
    let (file, options) = asked(&copy);
    assert_eq!(file, second);
    let speed = ("pce_fast_cdspeed".to_owned(), "4".to_owned());
    assert!(options.contains(&speed), "{options:?}");
}

#[cfg(unix)]
#[test]
fn a_try_given_up_starts_nothing() {
    let _guard = lock();
    let m = pc_engine_cd();
    let cue = m.cd("Game");
    m.bios("syscard3.pce");
    let before = files(cue.parent().unwrap());
    let mut h = m.open();
    h.set_dry_run_command(shell("exec sleep 60"));
    play(&mut h);
    h.answer(Answer::Primary);
    h.frame();
    h.key(Key::Escape);
    assert!(h.wait_try(Duration::from_secs(20)).is_empty());
    assert_eq!(
        h.status().as_deref(),
        Some("Essai annulé : le jeu n'est pas lancé.")
    );
    assert_eq!(files(cue.parent().unwrap()), before);
    assert!(play(&mut h).is_empty(), "not remembered as a pass");
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
}

#[cfg(unix)]
fn until(h: &mut LibraryHarness, what: &str) {
    let deadline = std::time::Instant::now() + WAIT;
    while !shown(h).contains(what) {
        assert!(std::time::Instant::now() < deadline, "{what}\n{}", shown(h));
        h.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    h.frame();
}

/// The archive is extracted once, asked for first, before the question about the BIOS; the try reads the extracted
/// CD, and is remembered for the archive.
#[cfg(unix)]
#[test]
fn a_cd_in_an_archive_is_extracted_once_then_tried() {
    use std::io::Write as _;

    let _guard = lock();
    let m = pc_engine_cd();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let sheet = b"FILE \"disc.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n";
    for (name, bytes) in [("disc.cue", &sheet[..]), ("disc.bin", &[7; 4704])] {
        zip.start_file(name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    let archive = m.put("Game.zip", &zip.finish().unwrap().into_inner());
    let before = files(archive.parent().unwrap());
    let extracted = || {
        let discs = m.dirs.cache_dir().join("archived.discs");
        let items = std::fs::read_dir(discs).into_iter().flatten().flatten();
        items.filter(|i| i.path().is_dir()).count()
    };
    let mut h = m.open();
    let copy = m.dirs.root.join("asked.toml");
    h.set_dry_run_command(recording(&copy));
    assert_eq!(h.games(), ["Game"]);

    // Refused: nothing is extracted.
    play(&mut h);
    until(&mut h, "est un CD dans une archive");
    h.key(Key::Escape);
    h.frame();
    assert_eq!(extracted(), 0);
    assert_eq!(h.dialog(), DialogKind::None);

    play(&mut h);
    until(&mut h, "est un CD dans une archive");
    h.key(Key::Enter);
    until(&mut h, STOP_WARNING);
    h.answer(Answer::Primary);
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    h.answer(Answer::Primary);
    let launched = h.wait_try(WAIT);
    assert_eq!(launched.len(), 1, "{launched:?}");
    let (content, _) = asked(&copy);
    assert!(content.starts_with(m.dirs.cache_dir().join("archived.discs")));
    assert_eq!(content.file_name().unwrap(), "disc.cue");
    assert_eq!(extracted(), 1);
    assert_eq!(files(archive.parent().unwrap()), before);
    let log = std::fs::read_to_string(m.dirs.cache_dir().join("dry-runs.toml")).unwrap();
    assert!(log.contains("Game.zip"), "{log}");
    assert!(!log.contains("disc.cue"), "{log}");

    // The next time: only the BIOS.
    m.bios("syscard3.pce");
    std::fs::remove_file(&copy).unwrap();
    let mut launched = play(&mut h);
    let deadline = std::time::Instant::now() + WAIT;
    while launched.is_empty() {
        assert!(std::time::Instant::now() < deadline, "{}", shown(&h));
        assert_eq!(h.dialog(), DialogKind::None);
        launched = h.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!copy.exists(), "tried again");
    assert_eq!(extracted(), 1);
}

/// `--core puae --rom x.cue`: a machine the user added is not guessed from a file.
#[test]
fn the_command_line_ignores_the_machines_with_cds_that_were_added() {
    let _guard = lock();
    let m = cd32();
    let cue = m.cd("Game");
    let setup = emu_ui::prepare_launch_firmware(
        "puae",
        &emu_ui::GameContent::Files(vec![cue]),
        &m.dirs,
        &Config::default(),
        &m.dirs.game_options.join("puae").join("Game.toml"),
    );
    // As without the machine: the table of the Amiga, whose Kickstart is missing.
    assert!(
        setup
            .computed
            .contains(&("puae_kickstart".to_owned(), "aros".to_owned())),
        "{setup:?}"
    );
    assert!(setup.notice.is_some());
}

#[cfg(unix)]
fn shell(script: &str) -> emu_ui::DryRunCommand {
    emu_ui::DryRunCommand {
        program: PathBuf::from("sh"),
        args: ["-c", script, "child"]
            .map(std::ffi::OsString::from)
            .to_vec(),
        env: Vec::new(),
    }
}

/// `$1` is the request file: the result goes next to it.
#[cfg(unix)]
const CHILD_RAN: &str = r#"d="$(dirname "$1")"; echo 'outcome = "ran"' > "$d/result.toml""#;

#[test]
fn an_unexamined_core_is_accepted_first_then_the_game_is_warned_about() {
    let _guard = lock();
    let f = fixture();
    let mut h = LibraryHarness::open(f.dirs.clone(), config(false, false));
    let game = f.game.clone();
    assert!(h.launch(&to_launch(&f, "Game", &game)).is_empty());
    assert_eq!(h.dialog(), DialogKind::Accept);
    // « Annuler »: nothing is remembered, nothing starts.
    assert!(h.answer(Answer::Cancel).is_empty());
    assert!(h.config().custom_systems.content_accepted.is_empty());
    // Again, then « Accepter et continuer »: remembered, and the warning follows (no launch yet).
    h.launch(&to_launch(&f, "Game", &game));
    assert_eq!(h.dialog(), DialogKind::Accept);
    assert!(h.answer(Answer::Primary).is_empty());
    assert!(h.config().custom_systems.content_accepted.contains(CORE));
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    assert!(h.answer(Answer::Cancel).is_empty());
    assert_eq!(h.dialog(), DialogKind::None);
}

#[cfg(unix)]
#[test]
fn a_dry_run_that_passes_launches_the_game_and_the_next_launch_is_direct() {
    let _guard = lock();
    let f = fixture();
    let mut h = LibraryHarness::open(f.dirs.clone(), config(true, false));
    h.set_dry_run_command(shell(CHILD_RAN));
    let game = f.game.clone();
    assert!(h.launch(&to_launch(&f, "Game", &game)).is_empty());
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    h.answer(Answer::Primary);
    let launched = h.wait_try(Duration::from_secs(20));
    assert_eq!(launched.len(), 1, "{launched:?}");
    assert_eq!(launched[0].core, CORE);
    assert!(
        f.dirs.cache_dir().join("dry-runs.toml").is_file(),
        "the pass is remembered"
    );
    // Same game, same core file: no dialog, straight through.
    let again = h.launch(&to_launch(&f, "Game", &game));
    assert_eq!(again.len(), 1);
    assert_eq!(h.dialog(), DialogKind::None);
    // Another game of the same system is tried too.
    let other = f.game.with_file_name("Other.fic");
    std::fs::write(&other, b"rom 2").unwrap();
    assert!(h.launch(&to_launch(&f, "Other", &other)).is_empty());
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
}

#[test]
fn it_works_for_me_skips_the_warning_and_is_remembered_on_disk() {
    let _guard = lock();
    let f = fixture();
    let mut h = LibraryHarness::open(f.dirs.clone(), config(true, false));
    let game = f.game.clone();
    h.launch(&to_launch(&f, "Game", &game));
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: true });
    let launched = h.answer(Answer::Secondary);
    assert_eq!(launched.len(), 1, "{launched:?}");
    assert!(
        h.config()
            .custom_systems
            .works_for_me
            .contains(&format!("{CORE}@acme"))
    );
    let saved = Config::load(&f.dirs.config_file).unwrap();
    assert!(
        saved
            .custom_systems
            .works_for_me
            .contains(&format!("{CORE}@acme"))
    );
    // A game of the system never asks again.
    let other = f.game.with_file_name("Other.fic");
    std::fs::write(&other, b"rom 2").unwrap();
    assert_eq!(h.launch(&to_launch(&f, "Other", &other)).len(), 1);
    assert_eq!(h.dialog(), DialogKind::None);
}

#[test]
fn it_works_for_me_never_skips_the_acceptance_of_the_core() {
    let _guard = lock();
    let f = fixture();
    let mut h = LibraryHarness::open(f.dirs.clone(), config(false, true));
    let game = f.game.clone();
    assert!(h.launch(&to_launch(&f, "Game", &game)).is_empty());
    assert_eq!(h.dialog(), DialogKind::Accept);
}

#[test]
fn a_game_in_an_archive_is_not_tried_and_the_warning_says_why() {
    let _guard = lock();
    let f = fixture();
    let mut h = LibraryHarness::open(f.dirs.clone(), config(true, false));
    let archive = f.game.with_file_name("Game.zip");
    std::fs::write(&archive, b"PK").unwrap();
    assert!(h.launch(&to_launch(&f, "Zipped", &archive)).is_empty());
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: false });
    let launched = h.answer(Answer::Primary);
    assert_eq!(launched.len(), 1, "{launched:?}");
    assert!(
        launched[0].warnings.iter().any(|w| w.contains("archive")),
        "{:?}",
        launched[0].warnings
    );
}

#[cfg(unix)]
#[test]
fn a_dry_run_that_fails_offers_another_core_or_the_launch_anyway() {
    let _guard = lock();
    let f = fixture();
    let mut h = LibraryHarness::open(f.dirs.clone(), config(true, false));
    h.set_dry_run_command(shell("exit 3"));
    let game = f.game.clone();
    h.launch(&to_launch(&f, "Game", &game));
    h.answer(Answer::Primary);
    let launched = h.wait_try(Duration::from_secs(20));
    assert!(launched.is_empty(), "a failed try never launches by itself");
    assert_eq!(h.dialog(), DialogKind::Failed);
    assert!(
        !f.dirs.cache_dir().join("dry-runs.toml").exists(),
        "a failure is not remembered"
    );
    let launched = h.answer(Answer::Secondary);
    assert_eq!(launched.len(), 1, "{launched:?}");
}

#[test]
fn an_official_system_passes_the_gate_untouched() {
    let _guard = lock();
    let f = fixture();
    let mut h = LibraryHarness::open(f.dirs.clone(), config(false, false));
    let rom = f.game.with_file_name("Official.gb");
    std::fs::write(&rom, b"rom").unwrap();
    let launched = h.launch(&GameToLaunch {
        system_key: "Nintendo - Game Boy",
        title: "Official",
        core: "gambatte",
        core_path: &f.core,
        file: &rom,
    });
    assert_eq!(launched.len(), 1);
    assert_eq!(h.dialog(), DialogKind::None);
}

/// The list of the archive and its extraction come after the warning, which is not shown again for them.
#[test]
fn a_game_in_a_7z_is_warned_about_once_then_extracted() {
    let _guard = lock();
    let f = fixture();
    let mut h = LibraryHarness::open(f.dirs.clone(), config(true, false));
    let archive = f.game.with_file_name("Game.7z");
    let bytes = sevenz::write(sevenz::Method::Copy, false, &[("Game.fic", b"rom")], &[]);
    std::fs::write(&archive, bytes).unwrap();
    assert!(h.launch(&to_launch(&f, "Packed", &archive)).is_empty());
    assert_eq!(h.dialog(), DialogKind::Untested { can_try: false });
    let mut launched = h.answer(Answer::Primary);
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while launched.is_empty() {
        assert_eq!(h.dialog(), DialogKind::None, "asked again");
        assert!(std::time::Instant::now() < deadline, "never launched");
        std::thread::sleep(Duration::from_millis(5));
        launched = h.frame();
    }
    assert_eq!(launched.len(), 1, "{launched:?}");
    assert_eq!(launched[0].title, "Packed");
}
