//! Custom systems in the settings (design 8.0 §0.9, §0.12, ADR 0025 §9, §10, §13) with the process-wide catalog:
//! deleting, restoring and forgetting a system, the publication that waits for a scan, the games of an id in
//! conflict, a system just added. Each test publishes its own catalog and has its own data folder; one at a time.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard, mpsc};
use std::time::Duration;

use emu_ui::assets::cores::Platform;
use emu_ui::library_db::{
    Catalog, CustomSystemDraft, DatSource, DefinitionOrigin, Library, ScanOptions, system,
    write_custom,
};
use emu_ui::test_support::{DialogKind, LibraryHarness, hold_catalog};
use emu_ui::{Config, DataDirs};

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

struct Root {
    _tmp: tempfile::TempDir,
    dirs: DataDirs,
}

fn root() -> Root {
    let tmp = tempfile::tempdir().unwrap();
    // `/var` is a link on macOS: the data folder is compared with canonical paths.
    let base = tmp.path().canonicalize().unwrap();
    let dirs = DataDirs::under(&base);
    dirs.create_all().unwrap();
    Root { _tmp: tmp, dirs }
}

fn draft(id: &str, database: Option<&str>, extensions: &[&str]) -> CustomSystemDraft {
    CustomSystemDraft {
        id: id.into(),
        name: format!("System {id}"),
        database: database.map(str::to_owned),
        extensions: extensions.iter().map(|e| (*e).to_owned()).collect(),
        dats: vec![DatSource::NoIntro],
        screenscraper: None,
        igdb: None,
        cores: vec!["fic_core".into()],
        ignored_firmware: Vec::new(),
        computer: false,
        origin: DefinitionOrigin {
            core: "fic_core".into(),
            info_name: None,
            created_by: "8.0.0".into(),
            created_unix: 1_764_028_800,
        },
    }
}

/// `<roms>/<folder>/<file>` with some bytes, folders made.
fn game(root: &Root, folder: &str, file: &str, bytes: &[u8]) -> PathBuf {
    let dir = root.dirs.root.join("roms").join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn scan(root: &Root) {
    let (mut db, _) = Library::open(&root.dirs.library_db).unwrap();
    let options = ScanOptions {
        roots: vec![root.dirs.root.join("roms")],
        ..ScanOptions::default()
    };
    db.scan(&options, &AtomicBool::new(false), &mut |_| {})
        .unwrap();
}

fn harness(root: &Root) -> LibraryHarness {
    LibraryHarness::open(root.dirs.clone(), Config::default())
}

const WAIT: Duration = Duration::from_secs(10);

#[test]
fn deleting_hides_the_games_restoring_brings_them_back_and_forgetting_removes_them() {
    let _guard = lock();
    let root = root();
    write_custom(
        &root.dirs.custom_systems,
        &draft("zzfic", Some("Zz - Fictional"), &["fic"]),
        &Catalog::official(),
    )
    .unwrap();
    emu_ui::publish_catalog(&root.dirs);
    game(&root, "zzfic", "Fic Game.fic", b"rom");
    scan(&root);
    let mut h = harness(&root);
    assert_eq!(h.games(), ["Fic Game"]);

    // « Supprimer »: confirmed, the definition is retired, the catalog is published, the game is hidden.
    assert_eq!(h.ask_delete("zzfic"), DialogKind::Delete);
    h.confirm(true);
    assert!(h.publication_waits());
    h.wait_publication(WAIT);
    assert!(system("zzfic").is_none());
    assert!(h.games().is_empty(), "hidden, not forgotten");
    assert!(root.dirs.custom_systems.join(".retired").is_dir());
    assert_eq!(h.retired(), [("zzfic".to_owned(), true, true)]);

    // « Restaurer »: the system and its game are back, with the same row.
    h.restore("zzfic");
    h.wait_publication(WAIT);
    assert!(system("zzfic").is_some());
    assert_eq!(h.games(), ["Fic Game"]);

    // Deleted again, then « Oublier ses jeux »: the rows are gone for good, restoring finds none.
    h.ask_delete("zzfic");
    h.confirm(true);
    h.wait_publication(WAIT);
    assert_eq!(h.ask_forget("zzfic"), DialogKind::Forget);
    h.confirm(true);
    h.restore("zzfic");
    h.wait_publication(WAIT);
    assert!(system("zzfic").is_some());
    assert!(h.games().is_empty());
}

#[test]
fn a_replaced_definition_is_listed_without_restore_and_forgetting_an_active_id_is_offered_for_its_frozen_rows()
 {
    let _guard = lock();
    let root = root();
    let retired = root.dirs.custom_systems.join(".retired");
    std::fs::create_dir_all(&retired).unwrap();
    let definition = |id: &str| {
        format!(
            "format = 1\nrender = \"software\"\n[system]\nid = \"{id}\"\nname = \"Mine\"\n\
             database = \"Nintendo - Super Nintendo Entertainment System\"\nextensions = [\"sfc\"]\n\
             [cores]\nlist = [\"fic_core\"]\n[origin]\ncore = \"fic_core\"\ncreated_by = \"t\"\ncreated_unix = 1\n"
        )
    };
    std::fs::write(retired.join("mysnes-5.replaced.toml"), definition("mysnes")).unwrap();
    std::fs::write(retired.join("gone-6.toml"), definition("gone")).unwrap();
    // A definition removed from an id an official system uses.
    std::fs::write(retired.join("snes-7.toml"), definition("snes")).unwrap();
    emu_ui::publish_catalog(&root.dirs);
    let mut h = harness(&root);
    let rows = h.retired();
    let find = |id: &str| rows.iter().find(|r| r.0 == id).cloned().unwrap();
    assert_eq!(
        find("mysnes"),
        ("mysnes".to_owned(), false, true),
        "replaced: no restore, but its games can be forgotten (ADR 0025 §10)"
    );
    assert_eq!(find("gone"), ("gone".to_owned(), true, true));
    assert_eq!(
        find("snes"),
        ("snes".to_owned(), true, true),
        "offered, but only the frozen rows of that id go (its own rows are the official system's)"
    );
    assert_eq!(h.ask_forget("snes"), DialogKind::Forget);
    // Restoring a replaced one is refused even if asked.
    h.restore("mysnes");
    assert!(!root.dirs.custom_systems.join("mysnes.toml").exists());
}

#[test]
fn a_change_made_during_a_scan_is_published_when_the_scan_ends() {
    let _guard = lock();
    let root = root();
    write_custom(
        &root.dirs.custom_systems,
        &draft("zzwait", Some("Zz - Waiting"), &["wai"]),
        &Catalog::official(),
    )
    .unwrap();
    emu_ui::publish_catalog(&root.dirs);
    let mut h = harness(&root);
    let hold = hold_catalog();
    h.ask_delete("zzwait");
    h.confirm(true);
    for _ in 0..5 {
        h.frame();
    }
    assert!(
        h.publication_waits(),
        "kept due while a scan reads the catalog"
    );
    assert!(
        system("zzwait").is_some(),
        "nothing was published under the scan"
    );
    drop(hold);
    h.wait_publication(WAIT);
    assert!(system("zzwait").is_none());
}

#[test]
fn the_games_of_an_id_in_conflict_that_the_definition_does_not_accept_are_hidden_and_survive() {
    let _guard = lock();
    let root = root();
    // Official catalog first: the Super Nintendo game is attributed to `snes`.
    emu_ui::publish_catalog(&root.dirs);
    game(&root, "snes", "Official.sfc", &[1; 600]);
    scan(&root);
    // Then a definition with the id of that official system, another database and another extension.
    std::fs::create_dir_all(&root.dirs.custom_systems).unwrap();
    std::fs::write(
        root.dirs.custom_systems.join("snes.toml"),
        "format = 1\nrender = \"software\"\n[system]\nid = \"snes\"\nname = \"Not a SNES\"\n\
         database = \"Zz - Not A Super Nintendo\"\nextensions = [\"xyz\"]\n[cores]\nlist = [\"fic_core\"]\n\
         [origin]\ncore = \"fic_core\"\ncreated_by = \"t\"\ncreated_unix = 1\n",
    )
    .unwrap();
    let load = emu_ui::publish_catalog(&root.dirs);
    assert!(load.problems.is_empty(), "{:?}", load.problems);
    let claimed = game(&root, "snes", "Claimed.xyz", b"x");
    scan(&root);
    let mut h = harness(&root);
    assert_eq!(
        h.games(),
        ["Claimed"],
        "the official game is frozen, hence hidden"
    );

    // Deleting that system asks to forget its games; one is still on disk: refused, listed, nothing retired.
    assert_eq!(h.ask_delete("snes"), DialogKind::DeleteUncertain);
    h.confirm(true);
    assert_eq!(h.dialog(), DialogKind::Blocked);
    h.confirm(false);
    assert!(root.dirs.custom_systems.join("snes.toml").is_file());
    assert!(!h.publication_waits());

    // The file moved away: the claimed row is forgotten, the official game is kept and shown again.
    std::fs::remove_file(&claimed).unwrap();
    assert_eq!(h.ask_delete("snes"), DialogKind::DeleteUncertain);
    h.confirm(true);
    assert_eq!(h.dialog(), DialogKind::None);
    h.wait_publication(WAIT);
    assert!(!root.dirs.custom_systems.join("snes.toml").exists());
    assert_eq!(
        h.games(),
        ["Official"],
        "its data is intact, the claimed row is gone"
    );
}

#[test]
fn a_system_just_added_gets_its_folder_and_a_notice_once_the_catalog_is_published() {
    let _guard = lock();
    let root = root();
    emu_ui::publish_catalog(&root.dirs);
    let mut h = harness(&root);
    h.add_systems(vec![draft("zzadded", Some("Zz - Added"), &["add"])]);
    assert!(h.publication_waits());
    h.wait_publication(WAIT);
    assert!(system("zzadded").is_some_and(|s| s.is_custom()));
    assert!(root.dirs.root.join("roms").join("zzadded").is_dir());
    assert_eq!(h.dialog(), DialogKind::Added);
    // A refused definition (this id is an official one) writes nothing and says so.
    let mut h = harness(&root);
    h.add_systems(vec![draft("snes", Some("Zz - Other"), &["xyz"])]);
    assert!(!root.dirs.custom_systems.join("snes.toml").exists());
    assert!(h.status().is_some());
}

/// A switch of `mysnes` to the official `snes` whose end is due (journal under `<data>/rangement`); the definition
/// is left where it was.
fn open_switch(root: &Root) {
    use emu_ui::library_db::{KeysChoice, SwitchChoices, SwitchMove, TidyOptions};
    let mut mine = draft(
        "mysnes",
        Some("Nintendo - Super Nintendo Entertainment System"),
        &["sfc"],
    );
    mine.dats = Vec::new();
    write_custom(&root.dirs.custom_systems, &mine, &Catalog::official()).unwrap();
    emu_ui::publish_catalog(&root.dirs);
    game(root, "mysnes", "Game.sfc", &[7; 3000]);
    scan(root);
    let (mut db, _) = Library::open(&root.dirs.library_db).unwrap();
    let options = TidyOptions::new(&root.dirs.root.join("roms"), &root.dirs.tidy_journals)
        .unwrap()
        .with_systems_dir(&root.dirs.custom_systems);
    let switch = SwitchMove {
        custom_id: "mysnes".into(),
        official_id: "snes".into(),
    };
    let cancel = AtomicBool::new(false);
    let plan = db
        .plan_switch(
            &options,
            &Catalog::official(),
            &switch,
            &cancel,
            &mut |_| {},
        )
        .unwrap();
    let choices = SwitchChoices {
        keys: KeysChoice::KeepUser,
        prior_preference: None,
        prior_profile: None,
    };
    db.apply_switch(&options, &plan, &choices, &cancel, &mut |_| {})
        .unwrap();
}

#[test]
fn forgetting_the_games_is_refused_while_a_switch_of_that_id_is_open() {
    let _guard = lock();
    let root = root();
    open_switch(&root);
    // The definition is retired (crash between the retirement and the end): its end is still due.
    let retired = root.dirs.custom_systems.join(".retired");
    std::fs::create_dir_all(&retired).unwrap();
    std::fs::rename(
        root.dirs.custom_systems.join("mysnes.toml"),
        retired.join("mysnes-1.toml"),
    )
    .unwrap();
    let mut h = harness(&root);
    assert_eq!(h.ask_forget("mysnes"), DialogKind::Forget);
    h.confirm(true);
    let status = h.status().unwrap();
    assert!(status.contains("bascule"), "{status}");
    assert!(
        !status.contains("oubli"),
        "nothing may be forgotten: {status}"
    );
}

#[test]
fn every_id_is_checked_before_the_first_definition_is_written() {
    let _guard = lock();
    let root = root();
    open_switch(&root);
    let mut h = harness(&root);
    h.add_systems(vec![
        draft("zzfic", Some("Zz - Fictional"), &["fic"]),
        draft("mysnes", None, &["xyz"]),
    ]);
    assert!(
        !root.dirs.custom_systems.join("zzfic.toml").exists(),
        "nothing written when a later id is refused"
    );
    assert!(h.status().unwrap().contains("bascule"));
}

fn mock_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn the_database_search_imports_only_what_it_found_and_asks_three_times_at_most() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let _guard = lock();
    let root = root();
    let mut def = draft("zzfic", Some("Zz - Fictional"), &["fic"]);
    def.dats = Vec::new();
    write_custom(&root.dirs.custom_systems, &def, &Catalog::official()).unwrap();
    emu_ui::publish_catalog(&root.dirs);
    let rt = mock_runtime();
    let server = rt.block_on(MockServer::start());
    let dat = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/dat/sample.dat"),
    )
    .unwrap();
    rt.block_on(
        Mock::given(method("GET"))
            .and(path("/metadat/tosec/Zz%20-%20Fictional.dat"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(dat))
            .mount(&server),
    );
    rt.block_on(
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(404))
            .with_priority(5)
            .mount(&server),
    );
    let mut h = harness(&root);
    h.set_dat_source(&format!("{}/", server.uri()));
    h.search_database("zzfic");
    h.wait_dat_work(WAIT);

    let requests = rt.block_on(server.received_requests()).unwrap();
    assert!(requests.len() <= 3, "{} requests", requests.len());
    assert!(
        requests
            .iter()
            .all(|r| r.url.path().ends_with("Zz%20-%20Fictional.dat")),
        "no request for another system: {requests:?}"
    );
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    assert_eq!(catalog.system("zzfic").unwrap().dats, [DatSource::Tosec]);
    let (db, _) = Library::open(&root.dirs.library_db).unwrap();
    assert!(
        db.dat_info_for("zzfic", DatSource::Tosec)
            .unwrap()
            .is_some()
    );
}

/// A libretro-database that only has the Redump DAT of the PC Engine CD: one disc, a data track of four sectors
/// filled with 7.
const PCECD: &str = "NEC - PC Engine CD - TurboGrafx-CD";
const PCECD_DAT: &str = "clrmamepro (\n\tname \"PC Engine CD\"\n)\n\ngame (\n\tname \"Zz Real Name (Japan)\"\n\
     \trom ( name \"Zz Real Name (Japan).bin\" size 9408 crc 389c2d3c )\n)\n";

/// A renamed disc: only its content tells what it is.
fn renamed_disc(root: &Root) {
    game(root, "pcenginecd", "renamed.bin", &[7; 9408]);
    game(
        root,
        "pcenginecd",
        "renamed.cue",
        b"FILE \"renamed.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n",
    );
}

fn disc_draft() -> CustomSystemDraft {
    let mut disc = draft("pcenginecd", Some(PCECD), &["cue", "chd"]);
    disc.dats = Vec::new();
    disc
}

/// Adds `drafts` as the cores screen does, against `server`, and draws until the library lists `expected`: the
/// publication, the search, the import and the scans are those the application starts by itself.
fn add_and_settle(
    root: &Root,
    server: &str,
    drafts: Vec<CustomSystemDraft>,
    expected: &[&str],
) -> LibraryHarness {
    emu_ui::publish_catalog(&root.dirs);
    let mut h = harness(root);
    h.set_dat_source(server);
    h.add_systems(drafts);
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        h.wait_dat_work(WAIT);
        if h.games() == expected || std::time::Instant::now() > deadline {
            assert_eq!(h.games(), expected);
            return h;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn answering(
    rt: &tokio::runtime::Runtime,
    response: wiremock::ResponseTemplate,
) -> wiremock::MockServer {
    let server = rt.block_on(wiremock::MockServer::start());
    rt.block_on(
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .respond_with(response)
            .mount(&server),
    );
    server
}

fn asked(rt: &tokio::runtime::Runtime, server: &wiremock::MockServer) -> Vec<String> {
    rt.block_on(server.received_requests())
        .unwrap()
        .iter()
        .map(|r| r.url.path().to_owned())
        .collect()
}

#[test]
fn adding_a_cd_machine_finds_its_database_with_one_request_and_recognizes_the_disc() {
    let _guard = lock();
    let root = root();
    renamed_disc(&root);
    let rt = mock_runtime();
    let server = answering(
        &rt,
        wiremock::ResponseTemplate::new(200).set_body_string(PCECD_DAT),
    );
    add_and_settle(
        &root,
        &format!("{}/", server.uri()),
        vec![disc_draft()],
        &["Zz Real Name (Japan)"],
    );
    assert_eq!(
        asked(&rt, &server),
        ["/metadat/redump/NEC%20-%20PC%20Engine%20CD%20-%20TurboGrafx-CD.dat"]
    );
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    assert_eq!(
        catalog.system("pcenginecd").unwrap().dats,
        [DatSource::Redump]
    );
}

#[test]
fn a_database_that_is_not_there_leaves_a_line_and_the_machine_without_one() {
    let _guard = lock();
    let root = root();
    renamed_disc(&root);
    let rt = mock_runtime();
    let server = answering(&rt, wiremock::ResponseTemplate::new(404));
    add_and_settle(
        &root,
        &format!("{}/", server.uri()),
        vec![disc_draft()],
        &["renamed"],
    );
    assert_eq!(asked(&rt, &server).len(), 1);
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    assert!(catalog.system("pcenginecd").unwrap().dats.is_empty());
}

#[test]
fn offline_or_absent_the_status_line_says_so_and_names_the_settings() {
    let _guard = lock();
    let rt = mock_runtime();
    let server = answering(&rt, wiremock::ResponseTemplate::new(404));
    // Nothing listens on the discard port.
    for (address, said) in [
        (format!("{}/", server.uri()), "Aucune base d'identification"),
        ("http://127.0.0.1:9/".to_owned(), "n'a pas pu être cherchée"),
    ] {
        let root = root();
        emu_ui::publish_catalog(&root.dirs);
        let mut h = harness(&root);
        h.set_dat_source(&address);
        h.add_systems(vec![disc_draft()]);
        h.wait_publication(WAIT);
        h.wait_dat_work(Duration::from_secs(60));
        let status = h.status().unwrap();
        assert!(status.contains(said), "{status}");
        assert!(
            status.contains("Réglages > Systèmes non testés"),
            "{status}"
        );
    }
}

#[test]
fn adding_a_cartridge_machine_asks_for_no_database() {
    let _guard = lock();
    let root = root();
    let rt = mock_runtime();
    let server = answering(&rt, wiremock::ResponseTemplate::new(404));
    let mut cartridge = draft("zzfic", Some("Zz - Fictional"), &["fic"]);
    cartridge.dats = Vec::new();
    add_and_settle(&root, &format!("{}/", server.uri()), vec![cartridge], &[]);
    assert!(asked(&rt, &server).is_empty());
}

#[test]
fn the_search_of_the_settings_asks_redump_alone_for_a_cd_machine() {
    let _guard = lock();
    let root = root();
    write_custom(
        &root.dirs.custom_systems,
        &disc_draft(),
        &Catalog::official(),
    )
    .unwrap();
    emu_ui::publish_catalog(&root.dirs);
    let rt = mock_runtime();
    let server = answering(&rt, wiremock::ResponseTemplate::new(404));
    let mut h = harness(&root);
    h.set_dat_source(&format!("{}/", server.uri()));
    h.search_database("pcenginecd");
    h.wait_dat_work(WAIT);
    assert_eq!(
        asked(&rt, &server),
        ["/metadat/redump/NEC%20-%20PC%20Engine%20CD%20-%20TurboGrafx-CD.dat"]
    );
}

/// A second CD machine.
fn other_disc_draft() -> CustomSystemDraft {
    let mut disc = draft("cd32", Some("Commodore - CD32"), &["cue", "chd"]);
    disc.dats = Vec::new();
    disc
}

fn dats(root: &Root, id: &str) -> Vec<DatSource> {
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    catalog.system(id).unwrap().dats.clone()
}

/// Draws until the server was asked `count` files.
fn wait_asked(
    h: &mut LibraryHarness,
    rt: &tokio::runtime::Runtime,
    server: &wiremock::MockServer,
    count: usize,
) {
    let deadline = std::time::Instant::now() + WAIT;
    while asked(rt, server).len() < count {
        assert!(std::time::Instant::now() < deadline, "never asked");
        h.frame();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_cd_machine_added_during_the_search_of_another_one_does_not_stop_it() {
    let _guard = lock();
    // The second one comes before the answer to the first one, or after it but before it was read.
    for answered in [false, true] {
        let root = root();
        let rt = mock_runtime();
        let server = answering(
            &rt,
            wiremock::ResponseTemplate::new(200)
                .set_body_string(PCECD_DAT)
                .set_delay(Duration::from_millis(400)),
        );
        emu_ui::publish_catalog(&root.dirs);
        let mut h = harness(&root);
        h.set_dat_source(&format!("{}/", server.uri()));
        h.add_systems(vec![disc_draft()]);
        wait_asked(&mut h, &rt, &server, 1);
        if answered {
            std::thread::sleep(Duration::from_millis(1200));
        }
        h.add_systems(vec![other_disc_draft()]);
        h.wait_dat_work(WAIT);
        assert_eq!(asked(&rt, &server).len(), 2);
        assert_eq!(dats(&root, "pcenginecd"), [DatSource::Redump], "{answered}");
        assert_eq!(dats(&root, "cd32"), [DatSource::Redump], "{answered}");
        // Imported, not only written in the definitions.
        let (db, _) = Library::open(&root.dirs.library_db).unwrap();
        for id in ["pcenginecd", "cd32"] {
            let info = db.dat_info_for(id, DatSource::Redump).unwrap();
            assert!(info.is_some(), "{id} {answered}");
        }
    }
}

#[test]
fn the_line_left_at_the_end_names_every_machine_without_a_database() {
    let _guard = lock();
    let root = root();
    let rt = mock_runtime();
    // CD32 is there; the two others are not.
    let server = rt.block_on(wiremock::MockServer::start());
    rt.block_on(
        wiremock::Mock::given(wiremock::matchers::path(
            "/metadat/redump/Commodore%20-%20CD32.dat",
        ))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_string(PCECD_DAT))
        .mount(&server),
    );
    emu_ui::publish_catalog(&root.dirs);
    let mut h = harness(&root);
    h.set_dat_source(&format!("{}/", server.uri()));
    let mut third = draft("cdtv", Some("Commodore - CDTV"), &["cue", "chd"]);
    third.dats = Vec::new();
    h.add_systems(vec![disc_draft(), other_disc_draft()]);
    wait_asked(&mut h, &rt, &server, 2);
    h.add_systems(vec![third]);
    h.wait_dat_work(WAIT);
    // The scan after the import has its own line: the last word is for the machines.
    let deadline = std::time::Instant::now() + WAIT;
    loop {
        let status = h.status().unwrap_or_default();
        if status.contains("« System pcenginecd »") && status.contains("« System cdtv »") {
            assert!(!status.contains("System cd32"), "{status}");
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{status}");
        h.frame();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(dats(&root, "cd32"), [DatSource::Redump]);
}

#[test]
fn an_answer_that_holds_no_game_is_not_a_database() {
    let _guard = lock();
    let rt = mock_runtime();
    for body in [
        "<html>Sign in to the network</html>",
        "clrmamepro (\n\tname \"PC Engine CD\"\n)\n",
    ] {
        let root = root();
        let server = answering(
            &rt,
            wiremock::ResponseTemplate::new(200).set_body_string(body),
        );
        emu_ui::publish_catalog(&root.dirs);
        let mut h = harness(&root);
        h.set_dat_source(&format!("{}/", server.uri()));
        h.add_systems(vec![disc_draft()]);
        h.wait_dat_work(WAIT);
        let status = h.status().unwrap();
        assert!(status.contains("n'a pas pu être cherchée"), "{status}");
        assert!(dats(&root, "pcenginecd").is_empty(), "{body}");
        // Nothing is left for a later import.
        let saved = std::fs::read_dir(&root.dirs.database)
            .map_or(0, |d| d.flatten().filter(|e| e.path().is_file()).count());
        assert_eq!(saved, 0, "{body}");
    }
}

#[test]
fn an_answer_that_holds_no_game_is_explained_in_both_languages() {
    let _guard = lock();
    let rt = mock_runtime();
    let server = answering(
        &rt,
        wiremock::ResponseTemplate::new(200).set_body_string("<html>Sign in</html>"),
    );
    for (lang, said) in [
        (
            emu_ui::Lang::Fr,
            "n'a pas pu être cherchée : la réponse reçue n'est pas un DAT avec des jeux. Réessayez",
        ),
        (
            emu_ui::Lang::En,
            "could not be searched for: the answer is not a DAT with games. Try again",
        ),
    ] {
        let root = root();
        emu_ui::publish_catalog(&root.dirs);
        let mut config = Config::default();
        config.ui.language = Some(lang);
        let mut h = LibraryHarness::open(root.dirs.clone(), config);
        h.set_dat_source(&format!("{}/", server.uri()));
        h.add_systems(vec![disc_draft()]);
        h.wait_dat_work(WAIT);
        let status = h.status().unwrap();
        assert!(status.contains(said), "{status}");
    }
}

#[test]
fn the_database_of_a_name_changed_during_the_search_is_not_taken() {
    let _guard = lock();
    let root = root();
    let rt = mock_runtime();
    let server = answering(
        &rt,
        wiremock::ResponseTemplate::new(200)
            .set_body_string(PCECD_DAT)
            .set_delay(Duration::from_millis(400)),
    );
    emu_ui::publish_catalog(&root.dirs);
    let mut h = harness(&root);
    h.set_dat_source(&format!("{}/", server.uri()));
    let mut mine = draft("zzdisc", Some("Zz - Old Name"), &["cue", "chd"]);
    mine.dats = Vec::new();
    h.add_systems(vec![mine.clone()]);
    wait_asked(&mut h, &rt, &server, 1);
    mine.database = Some("Zz - New Name".into());
    let catalog = Catalog::load(&root.dirs.custom_systems).catalog;
    write_custom(&root.dirs.custom_systems, &mine, &catalog).unwrap();
    h.wait_dat_work(WAIT);
    assert!(dats(&root, "zzdisc").is_empty());
    let status = h.status().unwrap();
    assert!(status.contains("« System zzdisc »"), "{status}");
    assert!(status.contains("changé"), "{status}");
}

#[test]
fn an_answer_without_any_game_leaves_the_database_already_there() {
    let _guard = lock();
    let root = root();
    let rt = mock_runtime();
    let good = answering(
        &rt,
        wiremock::ResponseTemplate::new(200).set_body_string(PCECD_DAT),
    );
    let mut h = add_and_settle(&root, &format!("{}/", good.uri()), vec![disc_draft()], &[]);
    let files = |dir: &std::path::Path| {
        let mut found = Vec::new();
        let mut folders = vec![dir.to_owned()];
        while let Some(folder) = folders.pop() {
            for path in std::fs::read_dir(folder)
                .unwrap()
                .map(|e| e.unwrap().path())
            {
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let text = std::fs::read_to_string(&path).unwrap();
                    found.push((path, text));
                }
            }
        }
        found
    };
    let before = files(&root.dirs.database);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].1, PCECD_DAT);
    let bad = answering(
        &rt,
        wiremock::ResponseTemplate::new(200).set_body_string("<html>Sign in</html>"),
    );
    h.set_dat_source(&format!("{}/", bad.uri()));
    h.search_database("pcenginecd");
    h.wait_dat_work(WAIT);
    assert_eq!(asked(&rt, &bad).len(), 1);
    assert_eq!(files(&root.dirs.database), before);
}

#[test]
fn a_search_that_stops_without_a_result_says_so() {
    let _guard = lock();
    let root = root();
    emu_ui::publish_catalog(&root.dirs);
    let mut h = harness(&root);
    h.start_dying_search("System pcenginecd");
    h.wait_dat_work(WAIT);
    let status = h.status().unwrap_or_default();
    assert!(
        status.contains("« System pcenginecd » n'a pas pu être cherchée"),
        "{status}"
    );
}

// ---- the « computer » box (design v8.6 §4) -------------------------------------------------------------------

const BOX: &str = "C'est un ordinateur (clavier, souris, disquettes)";

/// A core installed by hand and its `.info`, no network. The dry-run folder cannot be made, so the probe is not run
/// and the `.info` alone is used: what every system does.
fn install_core(root: &Root, id: &str, category: &str, database: &str, extensions: &str) {
    let platform = Platform::current().expect("a platform the buildbot serves");
    let cores = &root.dirs.cores;
    let library = format!("{id}_libretro.{}", platform.library_extension());
    std::fs::write(cores.join(library), b"x").unwrap();
    let info = cores.join("info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(
        info.join(format!("{id}_libretro.info")),
        format!(
            "display_name = \"Core {id}\"\ncategories = \"{category}\"\ndatabase = \"{database}\"\n\
             supported_extensions = \"{extensions}\"\nhw_render = \"false\"\n"
        ),
    )
    .unwrap();
    let cache = root.dirs.cache_dir();
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("dry-run"), b"not a folder").unwrap();
}

/// From the library to the sheet of the only core, then « Ajouter » and the content agreement.
fn add_the_only_core(h: &mut LibraryHarness) {
    h.click("Cores");
    h.click("Ajouter un système non testé…");
    h.click("Choisir");
    h.click("Ajouter");
    h.click("Accepter et continuer");
}

/// The definition written, once the publication that follows it went through.
fn written(root: &Root, h: &mut LibraryHarness, id: &str) -> String {
    let path = root.dirs.custom_systems.join(format!("{id}.toml"));
    for _ in 0..500 {
        h.frame();
        if path.is_file() {
            h.wait_publication(WAIT);
            return std::fs::read_to_string(path).unwrap();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no definition {id}: {:#?}", h.drawn());
}

#[test]
fn the_box_is_ticked_for_a_computer_and_writes_format_4() {
    let _guard = lock();
    let root = root();
    emu_ui::publish_catalog(&root.dirs);
    install_core(
        &root,
        "zzspec",
        "Emulator",
        "Sinclair - ZX Spectrum",
        "tzx|tap|z80|dsk|img|zip",
    );
    let mut h = harness(&root);
    add_the_only_core(&mut h);
    h.wait_text(BOX);
    h.click("Ajouter");
    let text = written(&root, &mut h, "zxspectrum");
    assert!(text.starts_with("format = 4\n"), "{text}");
    assert!(
        text.contains("extensions = [\"tzx\", \"tap\", \"z80\", \"dsk\", \"img\"]"),
        "{text}"
    );
}

/// A core nothing is known of: the question is asked, and « Ajouter » waits for the answer.
#[test]
fn a_core_no_source_knows_asks_and_adds_nothing_until_answered() {
    let _guard = lock();
    let root = root();
    emu_ui::publish_catalog(&root.dirs);
    install_core(&root, "zzfic", "Emulator", "Zz - Fictional", "fic|img");
    let mut h = harness(&root);
    add_the_only_core(&mut h);
    h.wait_text("Est-ce un ordinateur ou une console ?");
    h.click("Ajouter");
    for _ in 0..5 {
        h.frame();
    }
    assert!(!root.dirs.custom_systems.join("fictional.toml").exists());
    h.click("Une console");
    h.click("Ajouter");
    let text = written(&root, &mut h, "fictional");
    assert!(text.starts_with("format = 1\n"), "{text}");
    assert!(text.contains("extensions = [\"fic\"]"), "{text}");
}

#[test]
fn unticking_the_box_when_adding_writes_format_1_without_the_hard_disks() {
    let _guard = lock();
    let root = root();
    emu_ui::publish_catalog(&root.dirs);
    install_core(
        &root,
        "zzspec",
        "Emulator",
        "Sinclair - ZX Spectrum",
        "tap|img",
    );
    let mut h = harness(&root);
    add_the_only_core(&mut h);
    h.click(BOX);
    h.click("Ajouter");
    let text = written(&root, &mut h, "zxspectrum");
    assert!(text.starts_with("format = 1\n"), "{text}");
    assert!(text.contains("extensions = [\"tap\"]"), "{text}");
}

/// A game engine is told before the table of the machines: no box, never a computer.
#[test]
fn a_game_engine_gets_no_box_when_added_nor_in_the_settings() {
    let _guard = lock();
    let root = root();
    emu_ui::publish_catalog(&root.dirs);
    install_core(
        &root,
        "zzspec",
        "Game engine",
        "Sinclair - ZX Spectrum",
        "tap",
    );
    let mut h = harness(&root);
    // Not an emulator: only the full list has it.
    h.click("Cores");
    h.click("Ajouter un système non testé…");
    h.click("Tout afficher (moteurs de jeu, cores expérimentaux)");
    h.click("Choisir");
    h.click("Ajouter");
    h.click("Accepter et continuer");
    let text = written(&root, &mut h, "zxspectrum");
    assert!(text.starts_with("format = 1\n"), "{text}");
    h.click("OK");
    h.open_custom_settings();
    h.click("Modifier");
    h.wait_text("Enregistrer");
    assert!(!h.drawn().iter().any(|t| t == BOX), "{:#?}", h.drawn());
}

// ---- the box in the settings ---------------------------------------------------------------------------------

const TO_COMPUTER: &str = "Une version 8.5 ou plus ancienne ne pourra plus lire cette machine.";
const TO_CONSOLE: &str = "Les disquettes ne seront plus regroupées";

/// The settings of the custom systems, on the edit form of the only machine.
fn editing(root: &Root) -> LibraryHarness {
    emu_ui::publish_catalog(&root.dirs);
    let mut h = harness(root);
    h.open_custom_settings();
    h.click("Modifier");
    h.wait_text("Enregistrer");
    h
}

fn add(root: &Root, draft: &CustomSystemDraft) -> PathBuf {
    let dir = &root.dirs.custom_systems;
    write_custom(dir, draft, &Catalog::official()).unwrap()
}

fn saved(h: &mut LibraryHarness, path: &std::path::Path) -> String {
    h.click("Enregistrer");
    h.wait_publication(WAIT);
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn ticking_the_box_in_the_settings_warns_before_format_4_is_written() {
    let _guard = lock();
    let root = root();
    let path = add(&root, &draft("zzfic", Some("Zz - Fictional"), &["fic"]));
    let mut h = editing(&root);
    let warned = |h: &LibraryHarness, text: &str| h.drawn().iter().any(|t| t.starts_with(text));
    assert!(!warned(&h, TO_COMPUTER));
    h.click(BOX);
    assert!(warned(&h, TO_COMPUTER), "{:#?}", h.drawn());
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .starts_with("format = 1\n")
    );
    let text = saved(&mut h, &path);
    assert!(text.starts_with("format = 4\n"), "{text}");
}

#[test]
fn unticking_the_box_warns_then_writes_format_1_without_img() {
    let _guard = lock();
    let root = root();
    let mut computer = draft("zzfic", Some("Zz - Fictional"), &["dsk", "img"]);
    computer.computer = true;
    computer.dats = Vec::new();
    let path = add(&root, &computer);
    let mut h = editing(&root);
    h.click(BOX);
    assert!(
        h.drawn().iter().any(|t| t.starts_with(TO_CONSOLE)),
        "{:#?}",
        h.drawn()
    );
    let text = saved(&mut h, &path);
    assert!(text.starts_with("format = 1\n"), "{text}");
    assert!(text.contains("extensions = [\"dsk\"]"), "{text}");
}

#[test]
fn unticking_a_machine_left_without_extension_writes_nothing() {
    let _guard = lock();
    let root = root();
    let mut computer = draft("zzfic", Some("Zz - Fictional"), &["img"]);
    computer.computer = true;
    computer.dats = Vec::new();
    let path = add(&root, &computer);
    let before = std::fs::read(&path).unwrap();
    let mut h = editing(&root);
    h.click(BOX);
    h.click("Enregistrer");
    h.wait_text("Définition refusée");
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn saving_without_touching_the_box_rewrites_the_same_bytes() {
    let _guard = lock();
    let cartridge = draft("zzfic", Some("Zz - Fictional"), &["fic"]);
    let mut disc = draft("zzfic", Some("Zz - Fictional"), &["cue"]);
    disc.dats = Vec::new();
    let mut arcade = draft("arcade", None, &["zip", "7z"]);
    arcade.dats = Vec::new();
    let mut computer = draft("zzfic", Some("Zz - Fictional"), &["dsk", "img"]);
    computer.computer = true;
    computer.dats = Vec::new();
    for (format, machine) in [(1, cartridge), (2, disc), (3, arcade), (4, computer)] {
        let root = root();
        let path = add(&root, &machine);
        let before = std::fs::read_to_string(&path).unwrap();
        assert!(
            before.starts_with(&format!("format = {format}\n")),
            "{before}"
        );
        let mut h = editing(&root);
        let boxed = h.drawn().iter().any(|t| t == BOX);
        assert_eq!(boxed, format == 1 || format == 4, "format {format}");
        assert_eq!(saved(&mut h, &path), before);
    }
}

const LOSES_IMG: &str = "Les jeux en .img ne seront plus dans la bibliothèque";
const ADDS_IMG: &str = "Ce core lit aussi les images de disque dur (.img)";

fn shows(h: &LibraryHarness, start: &str) -> bool {
    h.drawn().iter().any(|t| t.starts_with(start))
}

#[test]
fn unticking_a_machine_with_img_says_its_games_leave_the_library_before_saving() {
    let _guard = lock();
    for (extensions, said) in [(&["dsk", "img"][..], true), (&["dsk"][..], false)] {
        let root = root();
        let mut computer = draft("zzfic", Some("Zz - Fictional"), extensions);
        computer.computer = true;
        computer.dats = Vec::new();
        let path = add(&root, &computer);
        let before = std::fs::read_to_string(&path).unwrap();
        let mut h = editing(&root);
        assert!(!shows(&h, LOSES_IMG));
        h.click(BOX);
        assert_eq!(shows(&h, LOSES_IMG), said, "{:#?}", h.drawn());
        // Ticked again before saving: nothing is lost.
        h.click(BOX);
        assert!(!shows(&h, LOSES_IMG));
        assert_eq!(saved(&mut h, &path), before);
    }
}

#[test]
fn ticking_a_machine_whose_core_reads_img_offers_the_recalculation() {
    let _guard = lock();
    for (read, offered) in [("fic|img", true), ("fic", false)] {
        let root = root();
        install_core(&root, "fic_core", "Emulator", "Zz - Fictional", read);
        add(&root, &draft("zzfic", Some("Zz - Fictional"), &["fic"]));
        let mut h = editing(&root);
        assert!(!shows(&h, ADDS_IMG));
        h.click(BOX);
        assert_eq!(shows(&h, ADDS_IMG), offered, "{read}: {:#?}", h.drawn());
    }
}

// ---- the core of an added machine, removed: installed again from the « add » view ------------------------------

const MISSING: &str = "déjà ajouté, core absent";
const INSTALL_CORE: &str = "Installer le core";
const ZX: &str = "Sinclair - ZX Spectrum";

/// A local buildbot serving `zzspec` and its `.info`.
struct Bot {
    rt: tokio::runtime::Runtime,
    server: wiremock::MockServer,
    /// Dropped: the core, kept back until then, is answered.
    release: Option<mpsc::Sender<()>>,
}

struct Held {
    until: Mutex<mpsc::Receiver<()>>,
    answer: wiremock::ResponseTemplate,
}

impl wiremock::Respond for Held {
    fn respond(&self, _: &wiremock::Request) -> wiremock::ResponseTemplate {
        // Returns at once when the sender is gone; the limit only keeps a failed test from hanging.
        let _ = self.until.lock().unwrap().recv_timeout(WAIT);
        self.answer.clone()
    }
}

fn zip_of(name: &str, data: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    writer
        .start_file(name, zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(data).unwrap();
    writer.finish().unwrap().into_inner()
}

fn zzspec_file(root: &Root) -> PathBuf {
    let platform = Platform::current().unwrap();
    root.dirs
        .cores
        .join(format!("zzspec_libretro.{}", platform.library_extension()))
}

/// The core is answered with `status`, at once unless `held`. `databases`: the machines of the `.info`.
fn bot(status: u16, held: bool, databases: &str) -> Bot {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    let platform = Platform::current().unwrap();
    let rt = mock_runtime();
    let server = rt.block_on(wiremock::MockServer::start());
    let serve = |at: String, response: ResponseTemplate| {
        let mock = Mock::given(method("GET")).and(path(at));
        rt.block_on(mock.respond_with(response).mount(&server));
    };
    let latest = format!("/nightly/{}/latest", platform.buildbot_dir());
    let name = format!("zzspec_libretro.{}", platform.library_extension());
    serve(
        format!("{latest}/.index-extended"),
        ResponseTemplate::new(200).set_body_string(format!(
            "2026-11-20 {:08x} {name}.zip\n",
            crc32fast::hash(b"zzspec")
        )),
    );
    let (release, until) = mpsc::channel();
    let core = Held {
        until: Mutex::new(until),
        answer: ResponseTemplate::new(status).set_body_bytes(zip_of(&name, b"zzspec")),
    };
    let mock = Mock::given(method("GET")).and(path(format!("{latest}/{name}.zip")));
    rt.block_on(mock.respond_with(core).mount(&server));
    let info = zip_of(
        "zzspec_libretro.info",
        format!(
            "display_name = \"Core zzspec\"\ncategories = \"Emulator\"\ndatabase = \"{databases}\"\n\
             supported_extensions = \"tap\"\nhw_render = \"false\"\n"
        )
        .as_bytes(),
    );
    serve(
        "/assets/frontend/info.zip".into(),
        ResponseTemplate::new(200).set_body_bytes(info),
    );
    Bot {
        rt,
        server,
        release: held.then_some(release),
    }
}

impl Bot {
    fn cores_asked(&self) -> usize {
        let requests = self.rt.block_on(self.server.received_requests()).unwrap();
        let core = |r: &&wiremock::Request| r.url.path().contains("zzspec_libretro.");
        requests.iter().filter(core).count()
    }
}

/// A machine added with `zzspec`, the core put there by hand, the library on the local buildbot.
fn added_with_zzspec(root: &Root, bot: &Bot) -> (LibraryHarness, PathBuf) {
    let mut machine = draft("zzspecm", Some("Sinclair - ZX Spectrum"), &["tap"]);
    machine.cores = vec!["zzspec".into()];
    machine.origin.core = "zzspec".into();
    write_custom(&root.dirs.custom_systems, &machine, &Catalog::official()).unwrap();
    emu_ui::publish_catalog(&root.dirs);
    install_core(root, "zzspec", "Emulator", "Sinclair - ZX Spectrum", "tap");
    let mut h = harness(root);
    h.set_buildbot(&bot.server.uri());
    (h, root.dirs.custom_systems.join("zzspecm.toml"))
}

fn drawn_has(h: &LibraryHarness, part: &str) -> bool {
    h.drawn().iter().any(|t| t.contains(part))
}

fn until(h: &mut LibraryHarness, what: &str, done: impl Fn(&LibraryHarness) -> bool) {
    for _ in 0..1000 {
        h.frame();
        if done(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never {what}: {:#?}", h.drawn());
}

/// The catalog checked, then the core removed from the list of the « Cores » screen.
fn check_and_remove(root: &Root, h: &mut LibraryHarness) {
    h.click("Cores");
    h.click("Vérifier les mises à jour");
    until(h, "checked", |h| drawn_has(h, "Catalogue vérifié"));
    h.click("Supprimer");
    h.click("Oui, supprimer");
    until(h, "removed", |h| {
        !zzspec_file(root).exists() && !drawn_has(h, "Suppression")
    });
}

/// Keyboard only: `Tab` to the button, then `Entrée`.
fn press(h: &mut LibraryHarness, label: &str) {
    for _ in 0..80 {
        if h.focused().as_deref() == Some(label) {
            h.key(egui::Key::Enter);
            return;
        }
        h.key(egui::Key::Tab);
    }
    panic!("the keyboard never reaches {label}: {:#?}", h.drawn());
}

#[test]
fn the_removed_core_of_an_added_machine_is_installed_again_from_the_add_view() {
    let _guard = lock();
    let root = root();
    let mut bot = bot(200, true, ZX);
    let (mut h, definition) = added_with_zzspec(&root, &bot);
    let before = std::fs::read(&definition).unwrap();
    // Put there by hand: nothing to install.
    h.click("Cores");
    h.click("Ajouter un système non testé…");
    h.wait_text("déjà ajouté");
    assert!(!drawn_has(&h, MISSING) && !drawn_has(&h, INSTALL_CORE));
    h.click("Fermer");
    h.click("Retour");

    check_and_remove(&root, &mut h);
    h.click("Ajouter un système non testé…");
    h.wait_text(MISSING);
    assert!(!drawn_has(&h, "Choisir"), "{:#?}", h.drawn());
    press(&mut h, INSTALL_CORE);
    // Running: seen, and no second install to start.
    h.wait_text("Annuler");
    assert!(!drawn_has(&h, INSTALL_CORE), "{:#?}", h.drawn());
    assert_eq!(h.focused().as_deref(), Some("Annuler"));
    h.key(egui::Key::Tab);
    bot.release = None;
    until(&mut h, "installed", |h| {
        drawn_has(h, "déjà ajouté") && !drawn_has(h, MISSING) && !drawn_has(h, "Annuler")
    });
    assert!(!drawn_has(&h, INSTALL_CORE));
    assert_eq!(std::fs::read(zzspec_file(&root)).unwrap(), b"zzspec");
    assert_eq!(bot.cores_asked(), 1);
    assert_eq!(std::fs::read(&definition).unwrap(), before);
}

#[test]
fn a_download_that_fails_is_said_in_the_add_view_and_can_be_tried_again() {
    let _guard = lock();
    let root = root();
    let bot = bot(404, false, ZX);
    let (mut h, _) = added_with_zzspec(&root, &bot);
    check_and_remove(&root, &mut h);
    h.click("Ajouter un système non testé…");
    h.click(INSTALL_CORE);
    h.wait_text("404");
    assert!(drawn_has(&h, MISSING) && drawn_has(&h, INSTALL_CORE));
    h.click(INSTALL_CORE);
    until(&mut h, "asked again", |_| bot.cores_asked() == 2);
}

#[test]
fn without_the_list_of_cores_the_button_is_disabled_and_says_why() {
    let _guard = lock();
    let root = root();
    let bot = bot(200, false, ZX);
    let (mut h, _) = added_with_zzspec(&root, &bot);
    // The list was never checked, and the core is gone.
    std::fs::remove_file(zzspec_file(&root)).unwrap();
    h.click("Cores");
    h.click("Ajouter un système non testé…");
    h.wait_text("La liste des cores n'est pas connue");
    assert!(drawn_has(&h, MISSING) && !drawn_has(&h, "Choisir"));
    h.click(INSTALL_CORE);
    for _ in 0..10 {
        h.frame();
    }
    assert_eq!(bot.cores_asked(), 0);
    assert!(!zzspec_file(&root).exists());
}

#[test]
fn a_row_with_a_machine_left_to_add_has_both_buttons_and_tells_a_failure_once() {
    let _guard = lock();
    let root = root();
    let bot = bot(404, false, "Sinclair - ZX Spectrum|Sinclair - ZX 81");
    let (mut h, _) = added_with_zzspec(&root, &bot);
    check_and_remove(&root, &mut h);
    h.click("Ajouter un système non testé…");
    h.wait_text(MISSING);
    assert!(drawn_has(&h, "Choisir") && drawn_has(&h, INSTALL_CORE));
    let told = |h: &LibraryHarness| h.drawn().iter().filter(|t| t.contains("404")).count();
    h.click("Choisir");
    h.click("Ajouter");
    h.click("Accepter et continuer");
    h.wait_text("404");
    h.frame();
    assert_eq!(told(&h), 1, "{:#?}", h.drawn());
    // Tried again from the row: still one message.
    h.click(INSTALL_CORE);
    until(&mut h, "asked again", |h| {
        bot.cores_asked() == 2 && told(h) > 0 && drawn_has(h, INSTALL_CORE)
    });
    assert_eq!(told(&h), 1, "{:#?}", h.drawn());
}
