//! Adding the arcade machine and its lists (design v8.5 sections 2 and 3). The arcade machine is published for the
//! whole process: the tests that add it run themselves again in a child process.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emu_assets::cores::{CoreId, CoreInfo, CorePreferences, parse_info};
use emu_assets::http::{HttpClient, HttpConfig};
use emu_assets::{AssetError, CoverChain, CoverFound, CoverQuery, CoverSource, CoverSourceKind};
use emu_library::{ArcadeCheck, ArcadeGame, ArcadeStatus, CustomSystemDraft, DefinitionError};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::custom::{add_rows, drafts_for};
use crate::library::arcade_lists::fetch_lists;
use crate::library::covers::{ChainFactory, CoverSettings, Worker, arcade_cover_query};
use crate::library::worker::{DatSummary, ListCount, spawn_dat_download};

const FBNEO_PATH: &str =
    "/metadat/fbneo-split/FinalBurn%20Neo%20%28ClrMame%20Pro%20XML%2C%20Arcade%20only%29.dat";
const MAME_PATH: &str = "/metadat/mame/MAME%202003-Plus%20XML.xml";
const FBNEO_LIST: &str = r#"<?xml version="1.0"?>
<datafile>
  <game name="outrun">
    <description>Out Run (FBNeo)</description>
    <rom name="epr-10380b.133" size="1" crc="1f6cadad"/>
  </game>
</datafile>
"#;
const MAME_LIST: &str = r#"<?xml version="1.0"?>
<mame>
  <game name="outrun">
    <description>Out Run (MAME)</description>
    <rom name="epr-10380b.133" size="1" crc="1f6cadad"/>
  </game>
</mame>
"#;
const SIGN_IN: &str = "<html><body>Sign in to the network</body></html>";

fn in_child(test: &str) -> bool {
    super::in_child(module_path!(), test, &[])
}

struct Server {
    rt: tokio::runtime::Runtime,
    server: MockServer,
}

impl Server {
    fn new() -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let server = rt.block_on(MockServer::start());
        Self { rt, server }
    }

    fn mount(&self, mock: Mock) {
        self.rt.block_on(mock.mount(&self.server));
    }

    fn serve(&self, at: &str, body: &str) {
        let answer = ResponseTemplate::new(200)
            .insert_header("ETag", "\"v1\"")
            .set_body_string(body);
        self.mount(
            Mock::given(method("GET"))
                .and(path(at))
                .respond_with(answer),
        );
    }

    fn with_lists() -> Self {
        let server = Self::new();
        server.serve(FBNEO_PATH, FBNEO_LIST);
        server.serve(MAME_PATH, MAME_LIST);
        server
    }

    fn base(&self) -> String {
        format!("{}/", self.server.uri())
    }
}

fn http() -> HttpConfig {
    HttpConfig {
        allow_loopback_http: true,
        timeout: Duration::from_secs(10),
        ..HttpConfig::default()
    }
}

fn use_server(h: &mut Harness, server: &Server) {
    h.ui.dat_base_url = server.base();
    h.ui.dat_http = http();
}

fn info(core: &str, extensions: &str, database: &str) -> CoreInfo {
    let text = format!(
        "display_name = \"{core}\"\ncategories = \"Emulator\"\nsupported_extensions = \"{extensions}\"\n\
         database = \"{database}\"\n"
    );
    parse_info(CoreId::new(core).unwrap(), &text).unwrap()
}

/// What « Ajouter » of the cores screen hands over for this core.
fn drafts(core: &str) -> Vec<CustomSystemDraft> {
    let info = match core {
        "fbneo" => info(core, "zip|7z", "FBNeo - Arcade Games"),
        _ => info(core, "zip", "MAME 2003-Plus"),
    };
    let infos = std::collections::BTreeMap::from([(info.id.clone(), info.clone())]);
    let prefs = CorePreferences::builtin();
    let catalog = emu_library::catalog();
    let rows = add_rows(&infos, &|_| true, &|_| true, catalog, &prefs, true, "");
    drafts_for(&info, &rows[0].machines, None, catalog, 1, "t").drafts
}

/// Frames until the publications, the downloads and the scans are over.
fn settle(h: &mut Harness) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        h.frame(Vec::new());
        h.ui.publish_if_due(&h.ctx.clone());
        h.frame(Vec::new());
        if h.ui.scan.is_none() && !h.ui.dat_work_pending() {
            break;
        }
        assert!(Instant::now() < deadline, "never settled");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn add(h: &mut Harness, core: &str) {
    h.ui.add_custom_systems(drafts(core));
    settle(h);
}

fn list_file(h: &Harness, name: &str) -> PathBuf {
    h.ui.dirs.arcade_lists().join(name)
}

fn put_game(h: &Harness) {
    let folder = h.ui.dirs.root.join("roms").join("arcade");
    std::fs::create_dir_all(&folder).unwrap();
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("epr-10380b.133", zip::write::SimpleFileOptions::default())
        .unwrap();
    std::io::Write::write_all(&mut zip, b"x").unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    std::fs::write(folder.join("outrun.zip"), bytes).unwrap();
}

#[test]
fn the_two_cores_make_one_machine_and_both_lists_are_downloaded() {
    if !in_child("the_two_cores_make_one_machine_and_both_lists_are_downloaded") {
        return;
    }
    let server = Server::with_lists();
    let mut h = harness(false);
    use_server(&mut h, &server);
    put_game(&h);
    add(&mut h, "mame2003_plus");
    assert!(list_file(&h, "mame2003_plus.xml").is_file());
    assert!(list_file(&h, "fbneo.xml").is_file());
    let title = |h: &Harness| {
        let game = h.ui.games.iter().find(|g| g.system == "arcade");
        game.map(|g| g.title.clone())
    };
    // The scan that follows the lists, not only that of the addition.
    assert_eq!(title(&h).as_deref(), Some("Out Run (MAME)"));
    add(&mut h, "fbneo");
    assert_eq!(title(&h).as_deref(), Some("Out Run (FBNeo)"));
    let catalog = emu_library::catalog();
    assert_eq!(catalog.customs().count(), 1);
    let cores = &catalog.custom("arcade").unwrap().cores;
    assert_eq!(cores, &["fbneo", "mame2003_plus"]);
    assert!(!list_file(&h, "fbneo.xml.new").exists());
    // The cover takes the name of the list of the first core installed, fbneo not being.
    std::fs::create_dir_all(&h.ui.dirs.cores).unwrap();
    let library = format!("mame2003_plus_libretro{}", std::env::consts::DLL_SUFFIX);
    std::fs::write(h.ui.dirs.cores.join(library), b"never loaded").unwrap();
    let asked = asked_for_covers(&h, None);
    let arcade = asked.iter().find(|q| q.title_screen).expect("asked");
    assert_eq!(arcade.database, "MAME");
    assert_eq!(arcade.title, "Out Run (MAME)");
}

/// A cover source that only records what it is asked.
struct Recorder(Arc<Mutex<Vec<CoverQuery>>>);

impl CoverSource for Recorder {
    fn kind(&self) -> CoverSourceKind {
        CoverSourceKind::LibretroThumbnails
    }

    fn fetch(&mut self, query: &CoverQuery) -> Result<Option<CoverFound>, AssetError> {
        self.0.lock().unwrap().push(query.clone());
        Ok(None)
    }
}

/// What the cover worker asks for the games of the library. `preferred`: « Core utilisé » of the arcade machine.
pub(super) fn asked_for_covers(h: &Harness, preferred: Option<&str>) -> Vec<CoverQuery> {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    let factory: ChainFactory = Box::new(move |_| {
        let source = Box::new(Recorder(Arc::clone(&kept))) as Box<dyn CoverSource>;
        Some(CoverChain::new(vec![source]))
    });
    let settings = CoverSettings {
        download: true,
        sources: vec![CoverSourceKind::LibretroThumbnails],
        retry_days: 30,
        screenscraper: None,
        igdb: None,
        arcade_core: preferred.and_then(CoreId::new),
    };
    let db = Library::open_existing(&h.ui.dirs.library_db).unwrap();
    let (tx, _rx) = std::sync::mpsc::channel();
    let notify = Arc::new(|| {});
    let covers = &h.ui.dirs.covers;
    let mut worker = Worker::new(db, covers, settings, factory, tx, notify, Arc::default());
    for _ in 0..h.ui.games.len() {
        worker.step();
    }
    std::mem::take(&mut *asked.lock().unwrap())
}

#[test]
fn offline_the_machine_is_added_and_the_status_line_says_the_rest() {
    if !in_child("offline_the_machine_is_added_and_the_status_line_says_the_rest") {
        return;
    }
    let mut h = harness(false);
    h.ui.dat_base_url = "http://127.0.0.1:1/".to_owned();
    h.ui.dat_http = http();
    add(&mut h, "fbneo");
    assert!(emu_library::catalog().custom("arcade").is_some());
    assert!(!list_file(&h, "fbneo.xml").exists());
    let status = h.ui.status.as_ref().map(|(m, _)| m.clone()).unwrap();
    assert!(status.contains("Arcade (fbneo)"), "{status}");
    assert!(matches!(
        h.ui.dialog,
        Some(Dialog::CustomSystems(custom_systems::Confirm::Added { .. }))
    ));
}

#[test]
fn the_database_update_takes_the_lists_of_the_arcade_machine() {
    if !in_child("the_database_update_takes_the_lists_of_the_arcade_machine") {
        return;
    }
    let server = Server::with_lists();
    let mut h = harness(false);
    h.ui.dat_base_url = "http://127.0.0.1:1/".to_owned();
    h.ui.dat_http = http();
    add(&mut h, "fbneo");
    let mut task = spawn_dat_download(
        h.ui.dirs.library_db.clone(),
        h.ui.dirs.database.clone(),
        server.base(),
        http(),
        Arc::new(|| {}),
    );
    assert!(task.wait_end(Duration::from_secs(30)));
    assert!(list_file(&h, "fbneo.xml").is_file());
    assert!(list_file(&h, "mame2003_plus.xml").is_file());
}

#[test]
fn the_sheet_of_the_arcade_machine_offers_the_lists_and_nothing_of_the_other_kinds() {
    if !in_child("the_sheet_of_the_arcade_machine_offers_the_lists_and_nothing_of_the_other_kinds")
    {
        return;
    }
    let mut h = harness(false);
    h.ui.dat_base_url = "http://127.0.0.1:1/".to_owned();
    h.ui.dat_http = http();
    add(&mut h, "fbneo");
    h.ui.dialog = None;
    h.ui.open_settings(SettingsTab::Custom);
    h.ui.open_edit("arcade");
    let shown = h.read();
    let l = h.ui.config.language();
    assert!(shown.contains(text::EDIT_UPDATE_LISTS.get(l)), "{shown}");
    for hidden in [
        text::EDIT_EXTENSIONS,
        text::EDIT_RECALC,
        text::EDIT_SEARCH_DAT,
        text::EDIT_SCREENSCRAPER,
        text::EDIT_IGDB,
        text::EDIT_NO_DATABASE,
    ] {
        assert!(!shown.contains(hidden.get(l)), "{}: {shown}", hidden.get(l));
    }
    // The button, with the keyboard: the lists are asked again.
    let server = Server::with_lists();
    use_server(&mut h, &server);
    h.focus(text::EDIT_UPDATE_LISTS.get(l), &[Key::Tab]);
    for pressed in [true, false] {
        h.texts(vec![Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
    }
    settle(&mut h);
    assert!(list_file(&h, "fbneo.xml").is_file());
}

#[test]
fn the_advice_for_an_unfiled_zip_does_not_name_the_arcade_machine() {
    if !in_child("the_advice_for_an_unfiled_zip_does_not_name_the_arcade_machine") {
        return;
    }
    let advice = || {
        let zip = std::path::Path::new("a.zip");
        [Lang::Fr, Lang::En].map(|l| text::unclassified_line(l, zip))
    };
    let before = advice();
    let mut h = harness(false);
    h.ui.dat_base_url = "http://127.0.0.1:1/".to_owned();
    h.ui.dat_http = http();
    add(&mut h, "fbneo");
    assert!(emu_library::catalog().custom("arcade").is_some());
    assert_eq!(advice(), before);
}

/// An arcade id already taken by a machine added before 8.5: refused, and the machine is named.
#[test]
fn another_machine_with_the_arcade_id_is_named() {
    let error = DefinitionError::ArcadeIdTaken("Vectrex".to_owned());
    assert!(text::definition_error(Lang::Fr, &error).contains("« Vectrex »"));
    assert!(text::definition_error(Lang::En, &error).contains("\"Vectrex\""));
    let error = DefinitionError::NotForArcade("igdb");
    assert_eq!(
        text::definition_error(Lang::En, &error),
        "the Arcade machine does not take the field \"igdb\""
    );
    assert!(text::definition_error(Lang::Fr, &error).contains("n'accepte pas"));
}

fn fetch(server: &str, dir: &std::path::Path) -> DatSummary {
    let client = HttpClient::new(http()).unwrap();
    let mut summary = DatSummary::default();
    let cancel = AtomicBool::new(false);
    fetch_lists(&client, server, dir, &cancel, &mut summary, &mut |_| {});
    summary
}

#[test]
fn a_list_in_place_stays_when_unchanged_or_replaced_by_no_list() {
    // A list fetched asks for a scan of the whole process: not beside the other tests.
    if !in_child("a_list_in_place_stays_when_unchanged_or_replaced_by_no_list") {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("arcade");
    let first = Server::with_lists();
    let summary = fetch(&first.base(), &dir);
    assert_eq!(
        summary.lists,
        Some(ListCount {
            updated: 2,
            unchanged: 0
        })
    );
    assert!(summary.scan_due);
    let list = dir.join("fbneo.xml");

    // The ETag is sent: nothing comes back.
    let unchanged = Server::new();
    unchanged.mount(
        Mock::given(method("GET"))
            .and(header("If-None-Match", "\"v1\""))
            .respond_with(ResponseTemplate::new(304)),
    );
    let summary = fetch(&unchanged.base(), &dir);
    let unchanged = Some(ListCount {
        updated: 0,
        unchanged: 2,
    });
    assert_eq!(
        (summary.lists, summary.failed.len()),
        (unchanged, 0),
        "{summary:?}"
    );
    assert_eq!(std::fs::read_to_string(&list).unwrap(), FBNEO_LIST);
    assert!(!dir.join("fbneo.xml.new").exists());

    let captive = Server::new();
    captive.serve(FBNEO_PATH, SIGN_IN);
    captive.serve(MAME_PATH, SIGN_IN);
    let summary = fetch(&captive.base(), &dir);
    assert_eq!(summary.failed.len(), 2, "{summary:?}");
    assert!(!summary.scan_due);
    let why = &summary.failed[0].1;
    assert_eq!(
        why.shown(Lang::Fr),
        "la réponse reçue n'est pas une liste de jeux"
    );
    assert_eq!(why.shown(Lang::En), "the answer is not a list of games");
    assert!(!summary.offline);
    assert_eq!(std::fs::read_to_string(&list).unwrap(), FBNEO_LIST);
    assert!(!dir.join("fbneo.xml.new").exists());

    let summary = fetch("http://127.0.0.1:1/", &dir);
    assert!(summary.offline, "{summary:?}");
    assert_eq!(std::fs::read_to_string(&list).unwrap(), FBNEO_LIST);
}

fn check(core: &str, title: Option<&str>) -> ArcadeCheck {
    ArcadeCheck {
        core: core.to_owned(),
        title: title.map(str::to_owned),
        status: ArcadeStatus::Unchecked,
        missing: Vec::new(),
        poor: false,
        samples: None,
    }
}

#[test]
fn the_cover_is_named_by_the_list_of_the_core_or_the_first_that_knows_the_game() {
    let outrun = Game {
        path: PathBuf::from("outrun.zip"),
        ..game(1, "arcade", "outrun", None)
    };
    let known = ArcadeGame {
        kept_core: None,
        checks: vec![
            check("fbneo", Some("Out Run (FBNeo)")),
            check("mame2003_plus", Some("Out Run (MAME)")),
        ],
    };
    let asked = |core| {
        let query = arcade_cover_query(&outrun, &known, core).unwrap();
        assert!(query.title_screen);
        assert_eq!(query.screenscraper_system, None);
        assert_eq!(query.igdb_platform, None);
        (query.database, query.title)
    };
    let mame = ("MAME".to_owned(), "Out Run (MAME)".to_owned());
    let fbneo = (
        "FBNeo - Arcade Games".to_owned(),
        "Out Run (FBNeo)".to_owned(),
    );
    assert_eq!(asked(Some("mame2003_plus")), mame);
    assert_eq!(asked(Some("acme_arcade")), fbneo);
    assert_eq!(asked(None), fbneo);
    let mame_only = ArcadeGame {
        kept_core: None,
        checks: vec![
            check("fbneo", None),
            check("mame2003_plus", Some("Out Run (MAME)")),
        ],
    };
    let query = arcade_cover_query(&outrun, &mame_only, Some("fbneo")).unwrap();
    assert_eq!(query.database, "MAME");
    let unknown = ArcadeGame {
        kept_core: None,
        checks: vec![check("fbneo", None)],
    };
    assert!(arcade_cover_query(&outrun, &unknown, None).is_none());
}

fn status(h: &Harness) -> String {
    h.ui.status
        .as_ref()
        .map(|(m, _)| m.clone())
        .unwrap_or_default()
}

/// The scan that follows the list received would otherwise cover what went wrong with the other.
#[test]
fn a_list_that_failed_is_still_said_after_the_scan() {
    if !in_child("a_list_that_failed_is_still_said_after_the_scan") {
        return;
    }
    let server = Server::new();
    server.serve(FBNEO_PATH, FBNEO_LIST);
    server.serve(MAME_PATH, SIGN_IN);
    let mut h = harness(false);
    use_server(&mut h, &server);
    put_game(&h);
    add(&mut h, "fbneo");
    let said = status(&h);
    assert!(
        said.contains("Arcade (mame2003_plus) (la réponse reçue n'est pas une liste de jeux)"),
        "{said}"
    );
}

#[test]
fn a_database_update_asked_during_the_lists_runs_after_them() {
    if !in_child("a_database_update_asked_during_the_lists_runs_after_them") {
        return;
    }
    let server = Server::new();
    let slow = ResponseTemplate::new(200)
        .set_body_string(FBNEO_LIST)
        .set_delay(Duration::from_millis(500));
    server.mount(
        Mock::given(method("GET"))
            .and(path(FBNEO_PATH))
            .respond_with(slow),
    );
    let mut h = harness(false);
    use_server(&mut h, &server);
    h.ui.add_custom_systems(drafts("fbneo"));
    h.frame(Vec::new());
    h.ui.publish_if_due(&h.ctx.clone());
    assert!(h.ui.dat_download.is_some(), "the lists are on their way");
    let databases = |server: &Server| {
        let requests = server
            .rt
            .block_on(server.server.received_requests())
            .unwrap();
        let dat = |r: &&wiremock::Request| r.url.path().contains("/no-intro/");
        requests.iter().filter(dat).count()
    };
    assert_eq!(databases(&server), 0);
    h.ui.start_dat_download(&h.ctx.clone());
    settle(&mut h);
    assert!(databases(&server) > 0, "never asked");
}

#[test]
fn a_core_that_joins_the_machine_is_named() {
    if !in_child("a_core_that_joins_the_machine_is_named") {
        return;
    }
    let mut h = harness(false);
    h.ui.dat_base_url = "http://127.0.0.1:1/".to_owned();
    h.ui.dat_http = http();
    add(&mut h, "fbneo");
    let first = h.read();
    assert!(first.contains("Système ajouté"), "{first}");
    h.ui.dialog = None;
    add(&mut h, "mame2003_plus");
    let shown = h.read();
    assert!(shown.contains("Core ajouté"), "{shown}");
    assert!(
        shown.contains("mame2003_plus a rejoint la machine Arcade."),
        "{shown}"
    );
    assert!(!shown.contains("existait déjà"), "{shown}");
}

/// Without the arcade machine an update of the databases asks for no scan.
#[test]
fn a_database_update_without_the_arcade_machine_asks_for_no_scan() {
    let server = Server::new();
    let mut h = harness(false);
    use_server(&mut h, &server);
    h.ui.start_dat_download(&h.ctx.clone());
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.ui.dat_download.is_some() {
        assert!(Instant::now() < deadline, "never over");
        h.frame(Vec::new());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!h.ui.publication_waits());
}

#[test]
fn the_end_of_an_update_of_the_lists_speaks_of_lists() {
    let summary = DatSummary {
        lists: Some(ListCount {
            updated: 1,
            unchanged: 1,
        }),
        lists_only: true,
        ..DatSummary::default()
    };
    assert_eq!(
        text::dat_download_done(Lang::Fr, &summary),
        "Listes d'arcade : 1 mises à jour, 1 inchangées"
    );
    assert_eq!(
        text::dat_download_done(Lang::En, &summary),
        "Arcade lists: updated: 1, unchanged: 1"
    );
}

/// The thread of a scan lets go of the catalog a moment before the interface sees that the scan is over.
#[test]
fn a_scan_asked_by_a_publication_is_not_lost_while_the_last_one_ends() {
    use crate::library::custom_systems::AfterPublish;
    if !in_child("a_scan_asked_by_a_publication_is_not_lost_while_the_last_one_ends") {
        return;
    }
    let server = Server::new();
    let added = AfterPublish::Added {
        names: Vec::new(),
        ids: Vec::new(),
        existing: Vec::new(),
        joined: None,
    };
    for after in [AfterPublish::Rescan, added] {
        let mut h = harness(false);
        use_server(&mut h, &server);
        add(&mut h, "fbneo");
        let found = |h: &Harness| h.ui.games.iter().any(|g| g.system == "arcade");
        assert!(!found(&h));
        put_game(&h);
        // Over, and not seen yet: nothing holds the catalog.
        h.ui.scan = Some(ScanTask::spawn("scan", Arc::new(|| {}), |_, _| {
            Err("the scan before".to_owned())
        }));
        // Asked twice: one scan is enough.
        h.ui.request_catalog_publication(Some(AfterPublish::Rescan));
        h.ui.request_catalog_publication(Some(after));
        h.ui.publish_if_due(&h.ctx.clone());
        assert!(!h.ui.publication_waits());
        settle(&mut h);
        assert!(found(&h));

        h.ui.request_catalog_publication(Some(AfterPublish::Rescan));
        h.ui.request_catalog_publication(Some(AfterPublish::Rescan));
        h.ui.publish_if_due(&h.ctx.clone());
        assert!(h.ui.scan.is_some());
        assert!(!h.ui.dat_work_pending(), "no other scan waits");
        settle(&mut h);
    }
}

#[test]
fn the_progress_of_the_lists_speaks_of_lists() {
    let server = Server::with_lists();
    let tmp = tempfile::tempdir().unwrap();
    let client = HttpClient::new(http()).unwrap();
    let (mut said, cancel) = (Vec::new(), AtomicBool::new(false));
    let mut summary = DatSummary::default();
    fetch_lists(
        &client,
        &server.base(),
        tmp.path(),
        &cancel,
        &mut summary,
        &mut |p| {
            said.push([Lang::Fr, Lang::En].map(|l| text::dat_downloading(l, &p)));
        },
    );
    assert_eq!(
        said[0],
        [
            "Listes d'arcade : fbneo (1/2)…",
            "Arcade lists: fbneo (1/2)…"
        ]
    );
    assert_eq!(said.len(), 2);
}
