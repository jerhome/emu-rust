//! Library screen tests: pure helpers, then `LibraryUi` driven through an egui `Context` on a temporary data
//! root holding the `tests/data/roms` fixture (no network, no window).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use egui::{Event, Key, Modifiers, RawInput};
use emu_library::{Game, GameId, Identification, Library, ScanOptions, systems};

use super::grid::{Nav, columns_for, detect_dat_system, launch_extension, step, system_counts};
use super::settings::{SecretField, secret_label, source_rows, sources_from_rows};
use super::*;
use crate::lang::{Lang, Message};
use emu_assets::Secret;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

pub(super) fn game(id: i64, system: &str, path: &str, entry: Option<&str>) -> Game {
    Game {
        id: GameId(id),
        system: system.into(),
        path: path.into(),
        entry: entry.map(Into::into),
        title: path.into(),
        identification: Identification::Unknown,
        size: 1,
        crc32: None,
        sha1: None,
        favorite: false,
        last_played_unix: None,
        play_count: 0,
        media: Vec::new(),
        is_dir: false,
        region: None,
        needs_32x: false,
    }
}

#[test]
fn grid_navigation() {
    // 10 cards, 4 columns: rows 0-3, 4-7, 8-9.
    assert_eq!(step(0, 10, 4, 1, Nav::Left), 0);
    assert_eq!(step(3, 10, 4, 1, Nav::Right), 4);
    assert_eq!(step(9, 10, 4, 1, Nav::Right), 9);
    assert_eq!(step(1, 10, 4, 1, Nav::Up), 1);
    assert_eq!(step(5, 10, 4, 1, Nav::Up), 1);
    assert_eq!(step(1, 10, 4, 1, Nav::Down), 5);
    assert_eq!(step(7, 10, 4, 1, Nav::Down), 9, "partial last row");
    assert_eq!(step(9, 10, 4, 1, Nav::Down), 9);
    assert_eq!(step(9, 10, 4, 2, Nav::PageUp), 1);
    assert_eq!(step(0, 10, 4, 2, Nav::PageDown), 8);
    assert_eq!(step(5, 10, 4, 1, Nav::Home), 0);
    assert_eq!(step(5, 10, 4, 1, Nav::End), 9);
    assert_eq!(step(0, 0, 4, 1, Nav::Down), 0);
    assert_eq!(step(50, 3, 0, 0, Nav::Right), 2, "out of range clamped");
}

#[test]
fn columns_fit_width() {
    assert_eq!(columns_for(100.0, 168.0, 12.0), 1);
    assert_eq!(columns_for(168.0 * 2.0 + 12.0, 168.0, 12.0), 2);
    assert_eq!(columns_for(1264.0, 168.0, 12.0), 7);
}

#[test]
fn counts_and_extension() {
    let games = [
        game(1, "gb", "/r/a.gb", None),
        game(2, "gb", "/r/b.zip", Some("B.GBC")),
        game(3, "nes", "/r/c.nes", None),
    ];
    let counts = system_counts(&games, systems());
    assert!(counts.contains(&("gb".into(), 2)));
    assert!(counts.contains(&("nes".into(), 1)));
    assert!(counts.iter().all(|(_, n)| *n > 0));
    assert_eq!(launch_extension(&games[1]).as_deref(), Some("gbc"));
    assert_eq!(launch_extension(&games[0]).as_deref(), Some("gb"));
    assert_eq!(launch_extension(&game(4, "gb", "/r/noext", None)), None);
}

#[test]
fn dat_system_detection() {
    let cat = systems();
    let gb = detect_dat_system("Nintendo - Game Boy", "", cat).unwrap();
    assert_eq!(gb.id, "gb");
    let gbc = detect_dat_system("Nintendo - Game Boy Color (Parent-Clone)", "", cat).unwrap();
    assert_eq!(gbc.id, "gbc", "longest database name wins");
    let by_file = detect_dat_system("Whatever", "Sega - Game Gear", cat).unwrap();
    assert_eq!(by_file.id, "gamegear");
    assert!(detect_dat_system("Fixture - Mixed Systems", "sample", cat).is_none());
    assert!(detect_dat_system("Nintendo - Game Boyish", "", cat).is_none());
}

#[test]
fn cover_sources_rows() {
    let rows = source_rows(&["igdb".into(), "bogus".into(), "libretro".into()]);
    assert_eq!(
        rows,
        vec![
            ("igdb".into(), true),
            ("libretro".into(), true),
            ("screenscraper".into(), false)
        ]
    );
    assert_eq!(sources_from_rows(&rows), vec!["igdb", "libretro"]);
}

#[test]
fn secret_state_label() {
    assert_eq!(secret_label(&Secret::default()), text::SECRET_UNSET);
    assert_eq!(secret_label(&Secret::new("x")), text::SECRET_SET);
}

// ---- LibraryUi through egui ---------------------------------------------------------------------------------

struct Harness {
    _tmp: tempfile::TempDir,
    ctx: egui::Context,
    ui: LibraryUi,
}

/// Data root with the ROM fixture scanned; `capture` as in `--screen`.
fn harness(capture: bool) -> Harness {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = DataDirs::under(tmp.path());
    dirs.create_all().unwrap();
    {
        let (mut db, _) = Library::open(&dirs.library_db).unwrap();
        let options = ScanOptions {
            roots: vec![repo_root().join("tests").join("data").join("roms")],
            ..ScanOptions::default()
        };
        db.scan(&options, &AtomicBool::new(false), &mut |_| {})
            .unwrap();
    }
    let mut config = Config::default();
    config.library.scan_on_start = false;
    let ui = LibraryUi::open(dirs, config, capture);
    let ctx = egui::Context::default();
    crate::ui::apply_style(&ctx);
    Harness { _tmp: tmp, ctx, ui }
}

impl Harness {
    fn frame(&mut self, events: Vec<Event>) -> Vec<LibraryEvent> {
        let raw = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            focused: true,
            time: Some(self.ctx.cumulative_pass_nr() as f64 * 0.016),
            events,
            ..RawInput::default()
        };
        let mut out = Vec::new();
        let ui = &mut self.ui;
        let mut o = self.ctx.run_ui(raw, |root| out = ui.show(root));
        o.textures_delta.clear();
        out
    }

    fn key(&mut self, key: Key) -> Vec<LibraryEvent> {
        let ev = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mut out = self.frame(vec![ev(true)]);
        out.extend(self.frame(vec![ev(false)]));
        out
    }

    /// One frame and the texts it shows, with their place. The screen is tall enough for a whole tab of the settings: what
    /// is scrolled out of view is not drawn.
    fn texts(&mut self, events: Vec<Event>) -> Vec<(String, egui::Rect)> {
        fn collect(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(t) => {
                    out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let raw = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 4000.0),
            )),
            focused: true,
            time: Some(self.ctx.cumulative_pass_nr() as f64 * 0.016),
            events,
            ..RawInput::default()
        };
        let ui = &mut self.ui;
        let mut run = self.ctx.run_ui(raw, |root| {
            ui.show(root);
        });
        run.textures_delta.clear();
        let mut out = Vec::new();
        run.shapes.iter().for_each(|c| collect(&c.shape, &mut out));
        out
    }

    /// The first frame of a window only measures it.
    fn read(&mut self) -> String {
        self.texts(Vec::new());
        let texts = self.texts(Vec::new());
        texts.into_iter().map(|(t, _)| t + "\n").collect()
    }

    /// Goes to the button `label` with `keys`, pressed in turn.
    fn focus(&mut self, label: &str, keys: &[Key]) {
        for key in keys.iter().cycle().take(400) {
            let texts = self.texts(Vec::new());
            let place = texts.iter().find(|(t, _)| t == label).map(|(_, r)| *r);
            let focused = self.ctx.memory(|m| m.focused());
            if let Some(place) = place {
                if focused
                    .and_then(|id| self.ctx.read_response(id))
                    .is_some_and(|r| r.rect.contains(place.center()) && r.rect.height() < 60.0)
                {
                    return;
                }
                for pressed in [true, false] {
                    self.texts(vec![Event::Key {
                        key: *key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }]);
                }
            }
        }
        panic!("never focused: {label}\n{}", self.read());
    }

    fn selected_title(&self) -> String {
        self.ui.selected_game().unwrap().title.clone()
    }
}

/// What `emu-app` does before it opens the library.
fn started(root: &Path, system: &str, capture: bool) -> LibraryUi {
    let dirs = DataDirs::under(root);
    dirs.create_all().unwrap();
    let mut config = Config::load_or_default(&dirs.config_file);
    crate::lang::settle_language(&dirs, &mut config, Some(system));
    config.library.scan_on_start = false;
    // Already purged: the purge would write the file too.
    config.library.covers_missing_reset = COVERS_MISSING_RESET;
    LibraryUi::open(dirs, config, capture)
}

#[test]
fn a_new_installation_closed_at_once_keeps_its_language() {
    let tmp = tempfile::tempdir().unwrap();
    drop(started(tmp.path(), "en-US", false));
    let again = started(tmp.path(), "fr-FR", false);
    assert_eq!(again.config.language(), Lang::En);
}

#[test]
fn an_existing_installation_stays_in_french_without_a_first_write() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = DataDirs::under(tmp.path());
    drop(Library::open(&dirs.library_db).unwrap());
    let ui = started(tmp.path(), "en-US", false);
    assert_eq!(ui.config.language(), Lang::Fr);
    assert!(!dirs.config_file.exists());
}

#[test]
fn a_capture_does_not_write_the_language() {
    let tmp = tempfile::tempdir().unwrap();
    let ui = started(tmp.path(), "en-US", true);
    assert_eq!(ui.config.language(), Lang::En);
    assert!(!ui.dirs.config_file.exists());
}

#[test]
fn home_lists_fixture_and_navigates_with_keys() {
    let mut h = harness(true);
    assert!(h.ui.games.len() >= 10, "{}", h.ui.games.len());
    for _ in 0..3 {
        h.frame(Vec::new());
    }
    assert!(h.ui.columns > 1);
    let grid = egui::Id::unique("library-grid-focus");
    assert_eq!(
        h.ctx.memory(|m| m.focused()),
        Some(grid),
        "grid focused at start"
    );
    let first = h.selected_title();
    h.key(Key::ArrowRight);
    assert_eq!(h.ui.selected, 1);
    assert_ne!(h.selected_title(), first);
    h.key(Key::ArrowDown);
    assert_eq!(h.ui.selected, 1 + h.ui.columns);
    h.key(Key::Home);
    assert_eq!(h.ui.selected, 0);
    h.key(Key::End);
    assert_eq!(h.ui.selected, h.ui.visible.len() - 1);
}

#[test]
fn search_filters_and_escape_clears() {
    let mut h = harness(true);
    h.frame(Vec::new());
    h.key(Key::Slash);
    h.frame(vec![Event::Text("racer".into())]);
    h.frame(Vec::new());
    assert_eq!(h.ui.visible.len(), 1, "{:?}", h.ui.filter.search);
    assert!(h.selected_title().contains("Racer"));
    h.key(Key::Escape);
    assert!(h.ui.filter.search.is_empty());
    assert_eq!(h.ui.visible.len(), h.ui.games.len());
}

#[test]
fn system_filter_and_views() {
    let mut h = harness(true);
    h.ui.filter.system = Some("snes".into());
    h.ui.refilter(None);
    assert_eq!(h.ui.visible.len(), 2);
    h.ui.filter.system = None;
    h.ui.view = View::Recent;
    h.ui.refilter(None);
    assert!(h.ui.visible.is_empty(), "nothing played yet");
}

/// Left click at `pos` (move, press, release: egui needs the pointer to hover before the click lands).
fn click_at(h: &mut Harness, pos: egui::Pos2) {
    let button = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.frame(vec![Event::PointerMoved(pos)]);
    h.frame(vec![button(true)]);
    h.frame(vec![button(false)]);
}

/// Centre of the sidebar entry of `system` (`None`: « Toutes ») in the last frame.
fn sidebar_entry(h: &Harness, system: Option<&str>) -> egui::Pos2 {
    h.ctx
        .read_response(super::home::system_entry_id(system))
        .expect("sidebar entry drawn")
        .rect
        .center()
}

#[test]
fn sidebar_click_filters_the_grid_in_the_same_frame() {
    let mut h = harness(true);
    h.frame(Vec::new());
    assert!(h.ui.dialog.is_none());
    let all = h.ui.games.len();
    assert_eq!(h.ui.visible.len(), all);
    let system = h.ui.games[0].system.clone();
    let pos = sidebar_entry(&h, Some(&system));
    click_at(&mut h, pos);
    assert_eq!(h.ui.filter.system.as_deref(), Some(system.as_str()));
    let expected = h.ui.games.iter().filter(|g| g.system == system).count();
    assert!(expected < all, "fixture spans several systems");
    assert_eq!(h.ui.visible.len(), expected, "grid filtered at once");
    let pos = sidebar_entry(&h, None);
    click_at(&mut h, pos);
    assert!(h.ui.filter.system.is_none(), "« Toutes » clicked");
    assert_eq!(h.ui.visible.len(), all, "grid unfiltered at once");
}

#[test]
fn favorite_key_persists() {
    let mut h = harness(false);
    h.frame(Vec::new());
    h.frame(Vec::new());
    let id = h.ui.selected_game().unwrap().id;
    h.key(Key::F);
    let db = h.ui.db.as_ref().unwrap();
    assert!(db.game(id).unwrap().unwrap().favorite);
}

#[test]
fn enter_without_core_asks_to_install() {
    let mut h = harness(true);
    h.frame(Vec::new());
    h.frame(Vec::new());
    let events = h.key(Key::Enter);
    assert!(events.is_empty(), "no core installed: nothing to launch");
    if h.ui.cores.manager().is_some() {
        assert!(
            matches!(h.ui.dialog, Some(Dialog::Install { .. })),
            "install proposed"
        );
        h.key(Key::Escape);
        assert!(h.ui.dialog.is_none());
    } else {
        assert!(matches!(h.ui.dialog, Some(Dialog::Message(_))));
    }
}

#[test]
fn game_over_returns_home_and_records_history() {
    let mut h = harness(false);
    h.frame(Vec::new());
    let g = h.ui.selected_game().unwrap().clone();
    h.ui.set_page(Page::Settings);
    let request = LaunchRequest {
        game: Some(g.id),
        title: g.title.clone(),
        core: emu_assets::cores::CoreId::new("gambatte").unwrap(),
        core_path: "/x".into(),
        content: crate::GameContent::Files(vec![g.path.clone()]),
        computer: false,
        warnings: Vec::new(),
        system: None,
        region: None,
        spec: None,
        first_disk: None,
    };
    h.ui.game_started(&request);
    let mut config = h.ui.config.clone();
    config.video.scale = 5;
    h.ui.game_over(Some(config), Some(Message::same("boom")));
    assert_eq!(h.ui.page, Page::Home);
    assert_eq!(h.ui.config.video.scale, 5);
    assert!(matches!(&h.ui.dialog, Some(Dialog::Message(m)) if m.log() == "boom"));
    h.ui.view = View::Recent;
    h.ui.refilter(None);
    assert_eq!(h.ui.visible.len(), 1);
}

#[test]
fn secrets_are_never_prefilled_nor_drawn() {
    let mut h = harness(true);
    let ss =
        h.ui.config
            .credentials
            .screenscraper
            .get_or_insert_with(Default::default);
    ss.password = Secret::new("hunter2-ui");
    h.ui.open_settings(SettingsTab::Covers);
    h.ui.settings.editing = None;
    let raw = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            // Tall enough for the whole tab: rows scrolled out of view are not drawn.
            egui::vec2(1280.0, 2400.0),
        )),
        ..RawInput::default()
    };
    let ui = &mut h.ui;
    let mut out = h.ctx.run_ui(raw, |root| {
        ui.show(root);
    });
    out.textures_delta.clear();
    let drawn = format!("{:?}", out.shapes);
    assert!(!drawn.contains("hunter2"));
    assert!(drawn.contains(text::SECRET_SET.get(Lang::Fr)) || drawn.contains("défini"));
    // « Modifier » opens an empty masked field.
    *h.ui.secret_mut(SecretField::SsPassword) = Secret::new("hunter2-ui");
    h.ui.settings.editing = Some(SecretField::SsPassword);
    assert!(h.ui.settings.secret_buf.is_empty());
}

#[test]
fn unreadable_database_does_not_panic() {
    let tmp = tempfile::tempdir().unwrap();
    let dirs = DataDirs::under(tmp.path());
    dirs.create_all().unwrap();
    // A directory where the database file should be: cannot be opened nor quarantined as a file.
    std::fs::create_dir_all(&dirs.library_db).unwrap();
    let mut ui = LibraryUi::open(dirs, Config::default(), false);
    assert!(ui.games.is_empty());
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(RawInput::default(), |root| {
        ui.show(root);
    });
    out.textures_delta.clear();
}

#[test]
fn finished_install_relaunches_the_waiting_game() {
    let mut h = harness(true);
    h.frame(Vec::new());
    h.frame(Vec::new());
    let game = h.ui.selected_game().unwrap().clone();
    // Another core finishing does not launch anything.
    h.ui.awaiting_core = Some((CoreId::new("other").unwrap(), game.id));
    h.ui.cores
        .push_completed(CoreId::new("mgba").unwrap(), true);
    h.ui.relaunch_after_install();
    assert!(h.ui.awaiting_core.is_some());
    // A failed install forgets the game.
    h.ui.cores
        .push_completed(CoreId::new("other").unwrap(), false);
    h.ui.relaunch_after_install();
    assert!(h.ui.awaiting_core.is_none());
    // Success: the launch flow runs again (here no core is installed: the install dialog comes back).
    h.ui.awaiting_core = Some((CoreId::new("other").unwrap(), game.id));
    h.ui.cores
        .push_completed(CoreId::new("other").unwrap(), true);
    h.ui.relaunch_after_install();
    assert!(h.ui.awaiting_core.is_none());
    assert_eq!(h.ui.page, Page::Home);
    assert!(h.ui.dialog.is_some());
}

#[test]
fn dat_download_imports_then_uses_etag_only_when_the_file_exists() {
    use std::time::Duration;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let server = rt.block_on(MockServer::start());
    let dat = std::fs::read(
        repo_root()
            .join("tests")
            .join("data")
            .join("dat")
            .join("sample.dat"),
    )
    .unwrap();
    let gb = "/metadat/no-intro/Nintendo%20-%20Game%20Boy.dat";
    rt.block_on(
        Mock::given(method("GET"))
            .and(path(gb))
            .and(header("If-None-Match", "\"v1\""))
            .respond_with(ResponseTemplate::new(304))
            .with_priority(1)
            .mount(&server),
    );
    rt.block_on(
        Mock::given(method("GET"))
            .and(path(gb))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("ETag", "\"v1\"")
                    .set_body_bytes(dat),
            )
            .with_priority(2)
            .mount(&server),
    );
    rt.block_on(
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(404))
            .with_priority(3)
            .mount(&server),
    );
    let client = emu_assets::http::HttpClient::new(emu_assets::http::HttpConfig {
        allow_loopback_http: true,
        timeout: Duration::from_secs(10),
        ..emu_assets::http::HttpConfig::default()
    })
    .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut db = Library::open_in_memory().unwrap();
    let catalog: Vec<_> = systems()
        .iter()
        .filter(|s| s.id == "gb" || s.id == "nes")
        .cloned()
        .collect();
    let base = format!("{}/", server.uri());
    let run = |db: &mut Library| {
        let mut seen = Vec::new();
        let summary = worker::download_dats(
            db,
            &client,
            &base,
            tmp.path(),
            &catalog,
            &AtomicBool::new(false),
            &mut |p| seen.push(p),
        );
        assert_eq!(seen.len(), 2);
        summary
    };
    let first = run(&mut db);
    assert_eq!(first.updated.len(), 1, "{first:?}");
    assert_eq!(first.failed.len(), 1, "404 for the NES DAT: {first:?}");
    assert!(!first.offline);
    let info = db.dat_info("gb").unwrap().unwrap();
    assert_eq!(info.etag.as_deref(), Some("\"v1\""));
    let file = tmp.path().join("no-intro").join("Nintendo - Game Boy.dat");
    assert!(file.is_file());
    // Same ETag, file present: 304, nothing re-imported.
    let second = run(&mut db);
    assert_eq!(second.unchanged, 1, "{second:?}");
    // File deleted: the ETag is not sent, the DAT is downloaded again.
    std::fs::remove_file(&file).unwrap();
    let third = run(&mut db);
    assert_eq!(third.updated.len(), 1, "{third:?}");
    assert!(file.is_file());
}

#[test]
fn first_scan_without_dat_offers_the_download_once() {
    let mut h = harness(false);
    h.ui.config.library.roots = vec![repo_root().join("tests").join("data").join("roms")];
    h.frame(Vec::new());
    assert!(!h.ui.has_dat);
    h.ui.start_scan(&h.ctx.clone());
    for _ in 0..500 {
        h.frame(Vec::new());
        if h.ui.scan.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(matches!(h.ui.dialog, Some(Dialog::OfferDat)));
    // « Plus tard » (Échap): not offered again this session.
    h.key(Key::Escape);
    assert!(h.ui.dialog.is_none());
    h.ui.start_scan(&h.ctx.clone());
    for _ in 0..500 {
        h.frame(Vec::new());
        if h.ui.scan.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(h.ui.dialog.is_none());
}

#[test]
fn covers_are_off_by_default_and_never_on_in_captures() {
    let mut h = harness(true);
    assert!(!h.ui.config.covers.download);
    h.ui.enable_cover_downloads();
    assert!(!h.ui.config.covers.download, "capture: nothing changed");
    let mut h = harness(false);
    h.frame(Vec::new());
    h.ui.enable_cover_downloads();
    assert!(h.ui.config.covers.download);
}

#[test]
fn untrusted_titles_are_sanitized_in_messages() {
    let evil = format!("Jeu\u{1b}[2J\u{7}{}", "x".repeat(4000));
    for msg in [
        text::game_failed(Lang::Fr, &evil, &evil),
        text::install_question(Lang::Fr, &evil, &evil),
        text::firmware_question(Lang::Fr, &evil, std::slice::from_ref(&evil)),
        text::dat_imported(Lang::Fr, &evil, 1),
        text::dat_unknown_system(Lang::Fr, &evil),
        text::tampered(Lang::Fr, &evil),
        text::game_title(&evil),
        text::dat_download_done(
            Lang::Fr,
            &worker::DatSummary {
                failed: vec![(evil.clone(), Message::same(evil.clone()))],
                ..worker::DatSummary::default()
            },
        ),
    ] {
        assert!(!msg.contains('\u{1b}') && !msg.contains('\u{7}'), "{msg}");
        assert!(msg.len() < 2 * 512 + 400, "{}", msg.len());
    }
}

#[test]
fn captures_never_record_history() {
    let mut h = harness(true);
    h.frame(Vec::new());
    let g = h.ui.selected_game().unwrap().clone();
    let request = LaunchRequest {
        game: Some(g.id),
        title: g.title.clone(),
        core: CoreId::new("gambatte").unwrap(),
        core_path: "/x".into(),
        content: crate::GameContent::Files(vec![g.path.clone()]),
        computer: false,
        warnings: Vec::new(),
        system: None,
        region: None,
        spec: None,
        first_disk: None,
    };
    h.ui.game_started(&request);
    let played = h.ui.db.as_ref().unwrap().game(g.id).unwrap().unwrap();
    assert_eq!(played.last_played_unix, None);
    assert_eq!(played.play_count, 0);
}

#[test]
fn secret_input_state_is_wiped_after_validation() {
    let mut h = harness(true);
    h.ui.open_settings(SettingsTab::Covers);
    h.frame(Vec::new());
    let id = settings::secret_edit_id(SecretField::IgdbSecret);
    h.ctx.data_mut(|d| {
        d.insert_persisted(id, egui::text_edit::TextEditState::default());
    });
    h.ui.settings.editing = Some(SecretField::IgdbSecret);
    h.ui.settings.secret_buf = "hunter2".into();
    h.key(Key::Escape);
    assert!(h.ui.settings.editing.is_none());
    assert!(h.ui.settings.secret_buf.is_empty());
    assert!(egui::text_edit::TextEditState::load(&h.ctx, id).is_none());
}

#[test]
fn starting_a_game_forgets_the_waiting_install() {
    let mut h = harness(true);
    h.frame(Vec::new());
    let game = h.ui.selected_game().unwrap().clone();
    h.ui.awaiting_core = Some((CoreId::new("other").unwrap(), game.id));
    let request = LaunchRequest {
        game: Some(game.id),
        title: game.title.clone(),
        core: CoreId::new("mgba").unwrap(),
        core_path: PathBuf::new(),
        content: crate::GameContent::NoGame,
        computer: false,
        warnings: Vec::new(),
        system: None,
        region: None,
        spec: None,
        first_disk: None,
    };
    h.ui.game_started(&request);
    assert!(h.ui.awaiting_core.is_none());
}

// ---- BIOS manquant générique, socle Mega CD de la 2.1 porté (design v6.0 §2.1, §2.2, §10) ----------------

const MEGA_CD_DB: &str = "Sega - Mega-CD - Sega CD";

fn megacd_args(h: &Harness, file: &str, region: Option<DiscRegion>) -> LaunchArgs {
    let path = h._tmp.path().join(file);
    let mut args = LaunchArgs::new(
        None,
        "Dune".into(),
        "megacd",
        Some("cue"),
        crate::GameContent::Files(vec![path]),
        false,
    );
    args.region = region;
    args
}

/// The dialog the launch opens for genesis_plus_gx (the real check on the harness's empty `system/`).
fn open_megacd_dialog(h: &mut Harness, file: &str, region: Option<DiscRegion>) {
    let args = megacd_args(h, file, region);
    let prefs = cores_ui::preferences(&h.ui.config.cores);
    let core = CoreId::new("genesis_plus_gx").unwrap();
    let gated =
        h.ui.firmware_decision(&prefs, &core, &args, None)
            .expect("genesis_plus_gx has a Mega CD table");
    assert_ne!(gated.decision, FirmwareDecision::Launch, "no BIOS yet");
    let request = LaunchRequest {
        game: None,
        title: args.title.clone(),
        core,
        core_path: "/x".into(),
        content: args.content.clone(),
        computer: false,
        warnings: Vec::new(),
        system: Some(MEGA_CD_DB.into()),
        region,
        spec: None,
        first_disk: None,
    };
    h.ui.open_dialog(Dialog::Firmware3 {
        request,
        args: Box::new(args),
        decision: gated.decision,
        options_path: gated.options_path,
        fallback: None,
        info: Box::new(gated.info),
        retried: false,
        copied: false,
    });
}

fn firmware_dialog(h: &Harness) -> (&FirmwareDecision, &FirmwareInfo, bool) {
    match &h.ui.dialog {
        Some(Dialog::Firmware3 {
            decision,
            info,
            retried,
            ..
        }) => (decision, info, *retried),
        other => panic!("firmware dialog expected: {}", other.is_some()),
    }
}

#[test]
fn firmware_texts_name_the_file_the_region_and_the_system() {
    let title = text::firmware_missing_title(
        Lang::Fr,
        "bios_CD_E.bin",
        Some("Mega CD / Sega CD"),
        Some("Europe"),
        false,
    );
    assert_eq!(
        title,
        "BIOS manquant : bios_CD_E.bin (Mega CD / Sega CD, Europe)"
    );
    let body =
        text::firmware_missing_body(Lang::Fr, "Dune", Some("Europe"), "bios_CD_E.bin", &[], &[]);
    assert!(body.contains("« Dune » est un jeu Europe"), "{body}");
    assert!(body.contains("nom exact bios_CD_E.bin"), "{body}");
    assert!(
        body.contains("Réessayer") && body.contains("Importer un BIOS"),
        "{body}"
    );
    assert!(!body.contains("présent"), "no other BIOS: {body}");
    let body = text::firmware_missing_body(
        Lang::Fr,
        "Dune",
        Some("Europe"),
        "bios_CD_E.bin",
        &[],
        &["bios_CD_U.bin".into()],
    );
    assert!(
        body.contains("bios_CD_U.bin est présent, mais ce jeu est Europe."),
        "{body}"
    );
    // Untrusted titles are cleaned; never an offer to download a BIOS.
    let body = text::firmware_missing_body(
        Lang::Fr,
        "A\u{1b}[2J",
        Some("USA"),
        "bios_CD_U.bin",
        &[],
        &[],
    );
    assert!(!body.contains('\u{1b}'));
    assert!(
        !body.contains("Télécharg")
            && !text::FIRMWARE_NO_DOWNLOAD
                .get(Lang::Fr)
                .contains("Télécharg")
    );
    let plain = text::firmware_missing_body(Lang::Fr, "X", None, "scph5501.bin", &[], &[]);
    assert!(
        plain.contains("a besoin du fichier scph5501.bin"),
        "{plain}"
    );
}

#[test]
fn firmware_info_gives_region_system_and_other_files() {
    let mut h = harness(true);
    h.frame(Vec::new());
    std::fs::write(h.ui.dirs.system.join("bios_CD_U.bin"), b"bios").unwrap();
    open_megacd_dialog(&mut h, "Dune (Europe).cue", Some(DiscRegion::Europe));
    let (decision, info, _) = firmware_dialog(&h);
    assert_eq!(
        decision,
        &FirmwareDecision::Missing {
            wanted: "bios_CD_E.bin".into()
        }
    );
    assert_eq!(info.region, Some(DiscRegion::Europe));
    assert_eq!(info.system.as_deref(), Some("Mega CD / Sega CD"));
    assert_eq!(info.others_present, vec!["bios_CD_U.bin".to_owned()]);
    assert!(info.alternatives.is_empty());
    // Unknown region (a `.chd` without tag): the three names, in the order of the 2.1 message.
    let mut h = harness(true);
    h.frame(Vec::new());
    open_megacd_dialog(&mut h, "Dune.chd", None);
    let (_, info, _) = firmware_dialog(&h);
    assert_eq!(info.region, None);
    let alternatives: Vec<String> = (info.alternatives.iter())
        .map(|(file, r)| text::file_with_region(file, r.map(|r| text::region_name(Lang::Fr, r))))
        .collect();
    let body =
        text::firmware_missing_body(Lang::Fr, "X", None, "bios_CD_U.bin", &alternatives, &[]);
    assert!(
        body.contains("bios_CD_E.bin (Europe), bios_CD_U.bin (USA) ou bios_CD_J.bin (Japon)"),
        "{body}"
    );
    assert_eq!(
        text::firmware_missing_title(
            Lang::Fr,
            "bios_CD_U.bin",
            info.system.as_deref(),
            None,
            true
        ),
        "BIOS manquant (Mega CD / Sega CD)"
    );
}

#[test]
fn firmware_dialog_retry_with_the_keyboard_relaunches_the_check() {
    let mut h = harness(true);
    h.frame(Vec::new());
    open_megacd_dialog(&mut h, "Dune (Europe).cue", Some(DiscRegion::Europe));
    h.frame(Vec::new());
    // Focus on « Réessayer »: Enter retries; still missing.
    assert!(h.key(Key::Enter).is_empty());
    let (decision, _, retried) = firmware_dialog(&h);
    assert!(retried, "dialog kept, marked as retried");
    assert!(matches!(decision, FirmwareDecision::Missing { wanted } if wanted == "bios_CD_E.bin"));
    // Another revision under the exact name: a warning, never a block (2.1 « Different »).
    std::fs::write(h.ui.dirs.system.join("bios_CD_E.bin"), b"bios").unwrap();
    h.frame(Vec::new());
    assert!(h.key(Key::Enter).is_empty());
    let (decision, _, retried) = firmware_dialog(&h);
    assert!(
        matches!(decision, FirmwareDecision::WrongHash { .. }),
        "{decision:?}"
    );
    assert!(!retried);
    h.frame(Vec::new());
    // Focus back on « Importer un BIOS… »; « Lancer quand même » is the fifth button.
    for _ in 0..4 {
        h.key(Key::Tab);
    }
    let events = h.key(Key::Enter);
    assert!(h.ui.dialog.is_none());
    let [LibraryEvent::Launch(request)] = events.as_slice() else {
        panic!("one launch expected: {events:?}");
    };
    assert_eq!(request.title, "Dune");
}

#[test]
fn unknown_region_launches_once_any_bios_is_there() {
    let mut h = harness(true);
    h.frame(Vec::new());
    open_megacd_dialog(&mut h, "Dune.chd", None);
    h.frame(Vec::new());
    assert!(h.key(Key::Enter).is_empty());
    assert!(firmware_dialog(&h).2);
    // 2.1 rule: the core picks among the BIOS present.
    std::fs::write(h.ui.dirs.system.join("bios_CD_J.bin"), b"bios").unwrap();
    h.frame(Vec::new());
    let events = h.key(Key::Enter);
    assert!(h.ui.dialog.is_none());
    assert!(
        matches!(events.as_slice(), [LibraryEvent::Launch(r)] if r.title == "Dune"),
        "{events:?}"
    );
}

#[test]
fn firmware_dialog_escape_cancels_without_launch() {
    let mut h = harness(true);
    h.frame(Vec::new());
    open_megacd_dialog(&mut h, "Dune.chd", None);
    h.frame(Vec::new());
    assert!(h.key(Key::Escape).is_empty());
    assert!(h.ui.dialog.is_none());
}

#[test]
fn firmware_dialog_launch_anyway_is_reachable_with_tab() {
    let mut h = harness(true);
    h.frame(Vec::new());
    open_megacd_dialog(&mut h, "Dune (Japan).cue", Some(DiscRegion::Japan));
    h.frame(Vec::new());
    // Réessayer → Copier le chemin → Annuler → Lancer quand même.
    for _ in 0..3 {
        h.key(Key::Tab);
    }
    let events = h.key(Key::Enter);
    assert!(
        matches!(events.as_slice(), [LibraryEvent::Launch(_)]),
        "{events:?}"
    );
}

#[test]
fn firmware_dialog_copies_the_system_path() {
    let mut h = harness(true);
    h.frame(Vec::new());
    open_megacd_dialog(&mut h, "Dune (Japan).cue", Some(DiscRegion::Japan));
    h.frame(Vec::new());
    h.key(Key::Tab);
    assert!(h.key(Key::Enter).is_empty());
    assert!(matches!(
        h.ui.dialog,
        Some(Dialog::Firmware3 { copied: true, .. })
    ));
}

#[test]
fn zipped_cd_is_refused_before_loading() {
    let mut h = harness(true);
    h.frame(Vec::new());
    // Without an entry, the scan did not see a CD there (that of a console is asked for: `archived_disc`).
    let mut g = game(99, "megacd", "/r/Dune (Europe).zip", None);
    g.title = "Dune".into();
    h.ui.launch_game(g);
    match &h.ui.dialog {
        Some(Dialog::Message(m)) => assert!(
            m.shown(Lang::Fr)
                .contains(crate::LaunchRefusal::ArchivedDisc.message().get(Lang::Fr)),
            "{m:?}"
        ),
        _ => panic!("refusal message expected"),
    }
    assert!(h.frame(Vec::new()).is_empty());
}

#[test]
fn dat_download_fetches_megacd_from_redump() {
    use std::time::Duration;
    use wiremock::matchers::method;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let server = rt.block_on(MockServer::start());
    rt.block_on(
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&server),
    );
    let client = emu_assets::http::HttpClient::new(emu_assets::http::HttpConfig {
        allow_loopback_http: true,
        timeout: Duration::from_secs(10),
        ..emu_assets::http::HttpConfig::default()
    })
    .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut db = Library::open_in_memory().unwrap();
    let catalog: Vec<_> = systems()
        .iter()
        .filter(|s| s.id == "megacd" || s.id == "gb")
        .cloned()
        .collect();
    assert_eq!(catalog.len(), 2, "megacd is in the catalogue");
    let mut seen = Vec::new();
    let summary = worker::download_dats(
        &mut db,
        &client,
        &format!("{}/", server.uri()),
        tmp.path(),
        &catalog,
        &AtomicBool::new(false),
        &mut |p| seen.push(p),
    );
    assert_eq!(seen.len(), 2, "megacd announced like the others");
    assert_eq!(summary.failed.len(), 2, "both 404: {summary:?}");
    let requests = rt.block_on(server.received_requests()).unwrap();
    let paths: Vec<String> = requests.iter().map(|r| r.url.path().to_owned()).collect();
    assert_eq!(paths.len(), 2, "{paths:?}");
    assert!(
        paths
            .iter()
            .any(|p| p.starts_with("/metadat/redump/") && p.contains("Mega-CD")),
        "the Mega CD DAT comes from metadat/redump/: {paths:?}"
    );
    assert!(
        paths.iter().any(|p| p.starts_with("/metadat/no-intro/")),
        "{paths:?}"
    );
}

#[test]
fn dat_repo_root_matches_the_asset_constants() {
    assert_eq!(
        format!("{}metadat/no-intro/", worker::DAT_REPO_ROOT),
        emu_assets::DAT_BASE_URL
    );
    assert_eq!(
        format!("{}metadat/tosec/", worker::DAT_REPO_ROOT),
        emu_assets::DAT_TOSEC_BASE_URL
    );
    assert_eq!(
        format!("{}dat/", worker::DAT_REPO_ROOT),
        emu_assets::DAT_LIBRETRO_BASE_URL
    );
    assert_eq!(
        format!("{}metadat/redump/", worker::DAT_REPO_ROOT),
        emu_assets::DAT_REDUMP_BASE_URL
    );
}

/// Écart 2.0 corrected (design v3.0 §10 #4): each `(system, source)` is fetched from its own folder and kept in
/// its own local folder; the Atari ST gets the TOSEC DAT, the Amiga both TOSEC and WHDLoad (same file name).
#[test]
fn dat_download_fetches_each_source_of_each_system() {
    use std::time::Duration;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let server = rt.block_on(MockServer::start());
    let dat = std::fs::read(
        repo_root()
            .join("tests")
            .join("data")
            .join("dat")
            .join("sample.dat"),
    )
    .unwrap();
    for p in [
        "/metadat/tosec/Atari%20-%20ST.dat",
        "/metadat/tosec/Commodore%20-%20Amiga.dat",
        "/dat/Commodore%20-%20Amiga.dat",
    ] {
        rt.block_on(
            Mock::given(method("GET"))
                .and(path(p))
                .respond_with(ResponseTemplate::new(200).set_body_bytes(dat.clone()))
                .mount(&server),
        );
    }
    rt.block_on(
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(404))
            .with_priority(5)
            .mount(&server),
    );
    let client = emu_assets::http::HttpClient::new(emu_assets::http::HttpConfig {
        allow_loopback_http: true,
        timeout: Duration::from_secs(10),
        ..emu_assets::http::HttpConfig::default()
    })
    .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut db = Library::open_in_memory().unwrap();
    let catalog: Vec<_> = systems()
        .iter()
        .filter(|s| s.id == "atarist" || s.id == "amiga")
        .cloned()
        .collect();
    let summary = worker::download_dats(
        &mut db,
        &client,
        &format!("{}/", server.uri()),
        tmp.path(),
        &catalog,
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert!(summary.failed.is_empty(), "{summary:?}");
    assert_eq!(summary.updated.len(), 3, "{summary:?}");
    let requests = rt.block_on(server.received_requests()).unwrap();
    assert!(
        requests.iter().all(|r| !r.url.path().contains("no-intro")),
        "no No-Intro request for computers"
    );
    assert!(tmp.path().join("tosec").join("Atari - ST.dat").is_file());
    assert!(
        tmp.path()
            .join("tosec")
            .join("Commodore - Amiga.dat")
            .is_file()
    );
    assert!(
        tmp.path()
            .join("libretro")
            .join("Commodore - Amiga.dat")
            .is_file()
    );
    use emu_library::DatSource;
    assert!(
        db.dat_info_for("amiga", DatSource::Tosec)
            .unwrap()
            .is_some()
    );
    assert!(
        db.dat_info_for("amiga", DatSource::Libretro)
            .unwrap()
            .is_some()
    );
    assert!(
        db.dat_info_for("atarist", DatSource::Tosec)
            .unwrap()
            .is_some()
    );
}

#[test]
fn rom_folder_in_a_container_shows_the_path_without_opener() {
    let mut h = harness(false);
    h.ui.container = true;
    h.ui.host_roms_hint = Some("D:\\Jeux\\roms".into());
    h.ui.config.library.roots.clear();
    let roms = h.ui.dirs.root.join("roms");
    let _ = std::fs::remove_dir_all(&roms);
    h.ui.open_rom_folder();
    assert!(h.ui.folder_task.is_none(), "the opener is never called");
    assert!(roms.is_dir(), "<data>/roms created");
    match &h.ui.dialog {
        Some(Dialog::FolderPath {
            path,
            host_hint,
            container,
            ..
        }) => {
            assert_eq!(path, &roms);
            assert_eq!(host_hint.as_deref(), Some("D:\\Jeux\\roms"));
            assert!(*container);
        }
        _ => panic!("FolderPath dialog expected"),
    }
    h.frame(Vec::new());
    h.key(Key::Enter);
    assert!(h.ui.dialog.is_none(), "OK has the focus");
}

#[test]
fn several_rom_folders_ask_which_one() {
    let mut h = harness(false);
    h.ui.container = true;
    let extra = h.ui.dirs.root.join("more-roms");
    std::fs::create_dir_all(&extra).unwrap();
    h.ui.config.library.roots = vec![extra];
    h.ui.open_rom_folder();
    assert!(matches!(&h.ui.dialog, Some(Dialog::ChooseFolder(r)) if r.len() == 2));
    h.frame(Vec::new());
    h.key(Key::Enter);
    assert!(
        matches!(&h.ui.dialog, Some(Dialog::FolderPath { path, .. }) if path.ends_with("roms")),
        "first folder chosen with Entrée"
    );
}

/// Design v3.0 §2.1 / §9 q.3: no Kickstart ⇒ AROS after a warning given once per game; the game's options keep
/// `aros_acknowledged`, the second launch goes straight on.
#[test]
fn missing_kickstart_warns_once_then_launches_with_aros() {
    let mut h = harness(false);
    let game = h.ui.dirs.root.join("roms").join("amiga").join("Game.adf");
    std::fs::create_dir_all(game.parent().unwrap()).unwrap();
    std::fs::write(&game, vec![0u8; 1024]).unwrap();
    let prefs = cores_ui::preferences(&h.ui.config.cores);
    let puae = CoreId::new("puae").unwrap();
    let args = LaunchArgs::new(
        None,
        "Game".into(),
        "amiga",
        Some("adf"),
        GameContent::Files(vec![game.clone()]),
        true,
    );
    let request = |core: CoreId, core_path: PathBuf, warnings: Vec<Message>| LaunchRequest {
        game: None,
        title: "Game".into(),
        core,
        core_path,
        content: GameContent::Files(vec![game.clone()]),
        computer: true,
        warnings,
        system: None,
        region: None,
        spec: None,
        first_disk: None,
    };
    let ready = || LaunchCheck::Ready {
        id: puae.clone(),
        path: PathBuf::from("/cores/puae_libretro.so"),
        warnings: Vec::new(),
    };
    assert!(
        h.ui.gate_firmware(&prefs, ready(), &args, None, &request)
            .is_none()
    );
    let Some(Dialog::Firmware3 {
        decision,
        options_path,
        ..
    }) = &h.ui.dialog
    else {
        panic!("Kickstart dialog expected");
    };
    assert!(matches!(
        decision,
        FirmwareDecision::FallbackFirstTime { wanted, .. } if wanted == "kick34005.A500"
    ));
    let options_path = options_path.clone();
    h.frame(Vec::new());
    // Focus on « Importer un Kickstart… »; Tab reaches « Continuer avec la ROM intégrée ».
    h.key(Key::Tab);
    let events = h.key(Key::Enter);
    assert!(
        events.iter().any(|e| matches!(e, LibraryEvent::Launch(_))),
        "{events:?}"
    );
    let saved = crate::game_options::GameOptions::load(&options_path);
    assert!(saved.options.input.aros_acknowledged);
    // Second launch: no dialog.
    let again = h.ui.gate_firmware(&prefs, ready(), &args, None, &request);
    assert!(matches!(again, Some(LaunchCheck::Ready { .. })));
    assert!(h.ui.dialog.is_none());
}

#[test]
fn consoles_keep_the_info_check() {
    let mut h = harness(false);
    let prefs = cores_ui::preferences(&h.ui.config.cores);
    let args = LaunchArgs::new(
        None,
        "G".into(),
        "gb",
        Some("gb"),
        GameContent::Files(vec![PathBuf::from("/r/g.gb")]),
        false,
    );
    let request = |core: CoreId, core_path: PathBuf, warnings: Vec<Message>| LaunchRequest {
        game: None,
        title: "G".into(),
        core,
        core_path,
        content: GameContent::NoGame,
        computer: false,
        warnings,
        system: None,
        region: None,
        spec: None,
        first_disk: None,
    };
    let check = LaunchCheck::FirmwareMissing {
        id: CoreId::new("gambatte").unwrap(),
        path: PathBuf::from("/c.so"),
        missing: Vec::new(),
    };
    assert!(matches!(
        h.ui.gate_firmware(&prefs, check, &args, None, &request),
        Some(LaunchCheck::FirmwareMissing { .. })
    ));
}

#[test]
fn unclassified_files_are_listed_with_their_folders() {
    let line = text::unclassified_line(Lang::Fr, Path::new("/jeux/Game.ipf"));
    assert!(line.contains("roms/atarist/"), "{line}");
    assert!(line.contains("roms/amiga/"), "{line}");
    let mut h = harness(false);
    h.ui.unclassified = vec![PathBuf::from("/jeux/Game.ipf")];
    h.ui.open_dialog(Dialog::Unclassified(h.ui.unclassified.clone()));
    h.frame(Vec::new());
    h.key(Key::Enter);
    assert!(h.ui.dialog.is_none());
}

#[test]
fn preferred_core_is_written_and_cleared() {
    let mut h = harness(true);
    let p2021 = CoreId::new("puae2021").unwrap();
    h.ui.prefer_core("Commodore - Amiga", p2021.clone());
    assert_eq!(
        h.ui.config.cores.preferred.get("amiga").map(String::as_str),
        Some("puae2021")
    );
    assert_eq!(
        cores_ui::preferences(&h.ui.config.cores)
            .for_system("Commodore - Amiga")
            .first(),
        Some(&p2021)
    );
    h.ui.prefer_core("Commodore - Amiga", CoreId::new("puae").unwrap());
    assert!(!h.ui.config.cores.preferred.contains_key("amiga"));
}

fn dos_request(dir: &Path, start: Option<&str>) -> LaunchRequest {
    LaunchRequest {
        game: None,
        title: "Jeu".to_owned(),
        core: emu_assets::cores::CoreId::new("dosbox_pure").unwrap(),
        core_path: "/x".into(),
        content: crate::GameContent::Folder {
            dir: dir.to_path_buf(),
            start: start.map(str::to_owned),
        },
        computer: true,
        warnings: Vec::new(),
        system: None,
        region: None,
        spec: None,
        first_disk: None,
    }
}

/// Design 8.0 §0.12 point 9: a cleared launch that never reached the gate does not clear a later one.
#[test]
fn a_stale_cleared_entry_does_not_outlive_the_frame() {
    let mut h = harness(true);
    h.ui.custom
        .cleared
        .push(("acme_core".to_owned(), "Jeu".to_owned()));
    h.frame(Vec::new());
    assert!(h.ui.custom.cleared.is_empty());
}

/// Design v4.0 §2.1: a folder game is held back while its snapshot is built (job, « Préparation du jeu… »), then
/// launched; the next launch finds the snapshot current and goes straight through.
#[test]
fn dos_folder_launch_waits_for_its_snapshot() {
    let mut h = harness(true);
    h.frame(Vec::new());
    let dir = h._tmp.path().join("roms").join("dos").join("Jeu");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("GAME.EXE"), vec![1u8; 300_000]).unwrap();
    h.ui.events
        .push(LibraryEvent::Launch(Box::new(dos_request(&dir, None))));
    assert!(
        h.frame(Vec::new()).is_empty(),
        "held back during the snapshot"
    );
    assert!(h.ui.snapshot_busy());
    let mut launched = Vec::new();
    for _ in 0..500 {
        launched = h.frame(Vec::new());
        if !launched.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        matches!(launched.as_slice(), [LibraryEvent::Launch(r)] if r.title == "Jeu"),
        "{launched:?}"
    );
    assert!(!h.ui.snapshot_busy());
    assert!(
        h.ui.dirs
            .cache_dir()
            .join("dosbox_pure")
            .join("Jeu.zip")
            .is_file()
    );
    h.ui.events
        .push(LibraryEvent::Launch(Box::new(dos_request(&dir, None))));
    assert_eq!(
        h.frame(Vec::new()).len(),
        1,
        "current snapshot: immediate launch"
    );
    // A program that is not at the root: refused with a message, no launch.
    h.ui.events.push(LibraryEvent::Launch(Box::new(dos_request(
        &dir,
        Some("NOPE.EXE"),
    ))));
    assert!(h.frame(Vec::new()).is_empty());
    assert!(matches!(h.ui.dialog, Some(Dialog::Message(_))));
}

#[test]
fn dos_snapshot_can_be_cancelled_with_the_keyboard() {
    let mut h = harness(true);
    h.frame(Vec::new());
    let dir = h._tmp.path().join("roms").join("dos").join("Gros");
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..40 {
        std::fs::write(dir.join(format!("F{i}.DAT")), vec![0u8; 1 << 20]).unwrap();
    }
    std::fs::write(dir.join("GO.EXE"), b"MZ").unwrap();
    h.ui.events
        .push(LibraryEvent::Launch(Box::new(dos_request(&dir, None))));
    h.frame(Vec::new());
    assert!(h.ui.snapshot_busy());
    // « Annuler » has the focus: Escape or Enter cancels.
    h.key(Key::Escape);
    let mut events = Vec::new();
    for _ in 0..500 {
        events.extend(h.frame(Vec::new()));
        if !h.ui.snapshot_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!h.ui.snapshot_busy());
    // Either cancelled in time (no launch, no residue) or already finished (launch): never a half snapshot.
    let zip = h.ui.dirs.cache_dir().join("dosbox_pure").join("Gros.zip");
    assert_eq!(events.is_empty(), !zip.exists(), "{events:?}");
}

#[test]
fn dos_cache_size_and_clear() {
    let mut h = harness(false);
    let cache = h.ui.dirs.cache_dir().join("dosbox_pure");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("Jeu.zip"), vec![0u8; 4096]).unwrap();
    h.ui.refresh_dos_cache();
    for _ in 0..200 {
        h.ui.poll_dos_cache();
        if h.ui.dos_cache.size.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(h.ui.dos_cache.size, Some(4096));
    // Private copies of the cores (ADR 0022) live next to it and are never touched.
    let copies = h.ui.dirs.cache_dir().join("core-copies");
    std::fs::create_dir_all(&copies).unwrap();
    std::fs::write(copies.join("dosbox_pure.so"), b"core").unwrap();
    h.ui.clear_dos_cache();
    assert!(!cache.exists());
    assert!(copies.join("dosbox_pure.so").is_file());
    assert_eq!(h.ui.dos_cache.message, Some(text::DOS_CACHE_CLEARED.into()));
}

/// « Lancer un autre programme… » (design v4.0 §2.2), keyboard only: P on a folder game, Enter on a program, then
/// « Par défaut » remembers it in the game's options (`[dos] start`).
#[test]
fn dos_programs_dialog_by_keyboard() {
    let mut h = harness(false);
    h.frame(Vec::new());
    let dir = h._tmp.path().join("roms").join("dos").join("Jeu");
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["SETUP.EXE", "go.exe", "README.TXT"] {
        std::fs::write(dir.join(f), b"MZ").unwrap();
    }
    let mut g = game(9999, "dos", dir.to_str().unwrap(), None);
    g.is_dir = true;
    g.title = "Jeu".into();
    h.ui.games.push(g);
    h.ui.visible = vec![h.ui.games.len() - 1];
    h.ui.selected = 0;
    h.frame(Vec::new());
    h.key(Key::P);
    assert!(h.ui.programs_open());
    let d = h.ui.programs.as_ref().unwrap();
    assert_eq!(d.programs, ["GO.EXE", "SETUP.EXE"]);
    let options_path = d.options_path.clone();
    h.frame(Vec::new());
    h.key(Key::Enter); // GO.EXE
    assert_eq!(
        h.ui.programs.as_ref().unwrap().chosen.as_deref(),
        Some("GO.EXE")
    );
    h.frame(Vec::new());
    h.key(Key::Tab); // « Par défaut »
    h.key(Key::Enter);
    assert!(!h.ui.programs_open());
    let saved = crate::game_options::GameOptions::load(&options_path);
    assert_eq!(saved.options.dos.start.as_deref(), Some("GO.EXE"));
    // Escape closes without anything.
    h.frame(Vec::new());
    h.ui.dialog = None;
    h.key(Key::P);
    assert!(h.ui.programs_open());
    h.frame(Vec::new());
    h.key(Key::Escape);
    assert!(!h.ui.programs_open());
}

#[test]
fn footer_shows_version_and_credit() {
    assert_eq!(
        crate::ui::text::footer_credit("1.2.3", crate::CREDIT),
        "emu-rust 1.2.3 — dev by claude@jerhome"
    );
    assert_eq!(
        crate::ui::text::footer_credit(&crate::full_version(), crate::CREDIT),
        format!("emu-rust {} — dev by claude@jerhome", crate::full_version())
    );
}

#[test]
fn version_string_with_and_without_commit() {
    assert_eq!(
        crate::format_version("7.6.0", Some("abc1234")),
        "7.6.0+abc1234"
    );
    assert_eq!(
        crate::format_version("8.0.0-dev", Some("abc1234")),
        "8.0.0-dev+abc1234"
    );
    assert_eq!(crate::format_version("7.6.0", None), "7.6.0");
    assert_eq!(crate::format_version("7.6.0", Some("")), "7.6.0");
    assert!(crate::full_version().starts_with(env!("CARGO_PKG_VERSION")));
}

// ---- 7.2: unrecognized pad, learning, config, core ----------------------------------------------------------

#[test]
fn unrecognized_pad_is_noticed_learned_saved_and_played() {
    use crate::gamepad::{
        GamepadInput, GamepadSettings, PadEvent, PadEventKind, PadId, PadLayout, PadMap,
        RawInput as Raw, ScriptedPadSource,
    };
    use crate::keyboard::PadStyle;
    use emu_runtime::{InputBackend, InputFrame, JoypadButton as J};

    const ID: PadId = PadId(7);
    const GUID: &str = "03000000790000001100000000000000";
    let ev = |kind| PadEvent { id: ID, kind };
    let press = |code: u32| {
        vec![
            ev(PadEventKind::Raw {
                input: Raw::Button(code),
                value: 1.0,
            }),
            ev(PadEventKind::Raw {
                input: Raw::Button(code),
                value: 0.0,
            }),
        ]
    };
    let steps = PadLayout::Snes.steps().len() as u32;
    let mut source = ScriptedPadSource::new();
    source.push_batch(vec![ev(PadEventKind::Connected {
        name: "USB Gamepad".into(),
        guid: GUID.into(),
        raw: true,
        guessed: false,
    })]);
    source.push_batch(Vec::new());
    for code in 0..steps {
        source.push_batch(press(code));
    }
    // Played after saving: D-pad up (b0) and A (East, b5) held.
    source.push_batch(vec![
        ev(PadEventKind::Raw {
            input: Raw::Button(0),
            value: 1.0,
        }),
        ev(PadEventKind::Raw {
            input: Raw::Button(5),
            value: 1.0,
        }),
    ]);
    let mut pad = GamepadInput::new(
        source,
        PadMap::default_for(PadStyle::Snes),
        GamepadSettings::default(),
    );
    pad.set_ui_capture(true);
    let mut infos = Vec::new();

    let mut h = harness(false);
    h.frame(Vec::new());
    pad.pump();
    assert!(host::sync_pad_learning(&mut h.ui, &mut pad, &mut infos));
    assert_eq!(h.ui.pad_notice().map(|p| p.id), Some(ID), "notice shown");
    h.frame(Vec::new());
    // « Configurer » of the notice; the rest is driven with the keyboard (Enter on the focused button).
    assert!(h.ui.open_pad_learning(ID));
    assert_eq!(h.ui.page, Page::Settings);
    assert!(h.ui.pad_notice().is_none(), "one notice per connection");
    h.frame(Vec::new());
    h.key(Key::Enter);
    pad.pump();
    host::sync_pad_learning(&mut h.ui, &mut pad, &mut infos);
    assert_eq!(pad.raw_capture(), Some(ID));
    for _ in 0..steps {
        pad.pump();
        host::sync_pad_learning(&mut h.ui, &mut pad, &mut infos);
        h.frame(Vec::new());
    }
    h.frame(Vec::new());
    h.key(Key::Enter);
    assert!(host::sync_pad_learning(&mut h.ui, &mut pad, &mut infos));
    assert_eq!(pad.raw_capture(), None, "capture ends with the screen");

    let saved = crate::Config::load(&h.ui.dirs.config_file).unwrap();
    let device = &saved.input.gamepad.devices[GUID];
    assert_eq!(device.layout.as_deref(), Some("snes"));
    assert_eq!(device.map["dpad_up"], "b0");
    assert_eq!(device.map["east"], "b5");
    assert_eq!(device.map.len(), steps as usize);

    pad.set_ui_capture(false);
    let mut frame = InputFrame::default();
    pad.poll(0, &mut frame);
    assert!(frame.pads[0].is_pressed(J::Up));
    assert!(frame.pads[0].is_pressed(J::A));
    assert!(!frame.pads[0].is_pressed(J::B));
}

struct ResetSpy(std::rc::Rc<std::cell::RefCell<Vec<Option<GameId>>>>);

impl CoverProvider for ResetSpy {
    fn poll(&mut self, _ctx: &egui::Context) {}
    fn texture(&mut self, _ctx: &egui::Context, _game: &Game) -> Option<egui::TextureHandle> {
        None
    }
    fn visible(&mut self, _games: &[GameId]) {}
    fn status(&self) -> Option<Message> {
        None
    }
    fn reset(&mut self, game: Option<GameId>) {
        self.0.borrow_mut().push(game);
    }
}

#[test]
fn reset_all_covers_needs_confirmation_and_single_reset_does_not() {
    let mut h = harness(false);
    h.frame(Vec::new());
    let calls = Default::default();
    h.ui.covers = Box::new(ResetSpy(std::rc::Rc::clone(&calls)));
    h.ui.reset_all_covers(false);
    assert!(h.ui.settings.reset_all_confirm);
    assert!(
        calls.borrow().is_empty(),
        "nothing forgotten before confirming"
    );
    h.ui.reset_all_covers(true);
    assert!(!h.ui.settings.reset_all_confirm);
    assert_eq!(*calls.borrow(), vec![None]);
    h.ui.reset_selected_cover();
    assert_eq!(calls.borrow().len(), 2);
    assert!(calls.borrow()[1].is_some());
}

struct NeverFound;

impl emu_assets::CoverSource for NeverFound {
    fn kind(&self) -> emu_assets::CoverSourceKind {
        emu_assets::CoverSourceKind::LibretroThumbnails
    }
    fn fetch(
        &mut self,
        _: &emu_assets::CoverQuery,
    ) -> Result<Option<emu_assets::CoverFound>, emu_assets::AssetError> {
        Ok(None)
    }
}

#[test]
fn cover_status_counts_games_not_searches() {
    let tmp = tempfile::tempdir().unwrap();
    let mut db = Library::open_in_memory().unwrap();
    let options = ScanOptions {
        roots: vec![repo_root().join("tests").join("data").join("roms")],
        ..ScanOptions::default()
    };
    db.scan(&options, &AtomicBool::new(false), &mut |_| {})
        .unwrap();
    let ids: Vec<GameId> = db.games().unwrap().into_iter().map(|g| g.id).collect();
    assert!(ids.len() > 1);
    let settings = covers::CoverSettings {
        download: true,
        sources: vec![emu_assets::CoverSourceKind::LibretroThumbnails],
        retry_days: 7,
        screenscraper: None,
        igdb: None,
        arcade_core: None,
    };
    let factory: covers::ChainFactory = Box::new(|_| {
        Some(emu_assets::CoverChain::new(vec![
            Box::new(NeverFound) as Box<dyn emu_assets::CoverSource>
        ]))
    });
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut w = covers::Worker::new(
        db,
        tmp.path(),
        settings,
        factory,
        tx,
        Arc::new(|| {}),
        Arc::default(),
    );
    let drain = |w: &mut covers::Worker| {
        for _ in 0..200 {
            w.step();
        }
    };
    drain(&mut w);
    let n = ids.len() as u32;
    assert_eq!((w.status().found, w.status().missing), (0, n));
    for _ in 0..5 {
        w.handle(covers::Command::Reset(Some(ids[0])));
        drain(&mut w);
    }
    assert_eq!((w.status().found, w.status().missing), (0, n));
    w.handle(covers::Command::Reset(None));
    assert_eq!(w.status().missing, 0);
    drain(&mut w);
    assert_eq!((w.status().found, w.status().missing), (0, n));
}

#[test]
fn badge_32x_only_on_32x_discs() {
    let mut g = game(1, "megacd", "/roms/megacd/Night Trap.cue", None);
    assert!(grid::badges(&g, &[]).is_empty());
    // Manual mark (`[library] cd32x`): same badge.
    assert_eq!(
        grid::badges(&g, &["night trap.cue".to_owned()]),
        vec![grid::BADGE_32X]
    );
    g.needs_32x = true;
    assert_eq!(grid::badges(&g, &[]), vec![grid::BADGE_32X]);
    let q = text::install_question_32x(Lang::Fr, "PicoDrive", "Night Trap");
    assert!(q.contains("32X") && q.contains("PicoDrive"));
}

// ---- Sega CD 32X manual mark and Journal page (design v7.5 §3, §5) ------------------------------------------

fn megacd_game(id: i64, path: &str, identification: Identification) -> Game {
    let mut g = game(id, "megacd", path, None);
    g.title = Path::new(path)
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    g.identification = identification;
    g
}

/// A harness whose library holds exactly `games`, the first one selected.
fn harness_with(games: Vec<Game>, capture: bool) -> Harness {
    let mut h = harness(capture);
    h.ui.games = games;
    h.ui.refilter(None);
    h.frame(Vec::new());
    h
}

fn saved_list(h: &Harness) -> Vec<String> {
    Config::load(&h.ui.dirs.config_file).unwrap().library.cd32x
}

#[test]
fn cd32x_key_marks_saves_and_unmarks() {
    let mut h = harness_with(
        vec![megacd_game(
            1,
            "/r/megacd/Fake Trap.chd",
            Identification::Name,
        )],
        false,
    );
    assert_eq!(h.ui.cd32x_help(), Some(text::CD32X_INVITE));
    h.key(Key::X);
    assert_eq!(h.ui.config.library.cd32x, ["fake trap.chd"]);
    assert_eq!(saved_list(&h), ["fake trap.chd"], "written to config.toml");
    let Some(Dialog::Notice(m)) = &h.ui.dialog else {
        panic!("message expected");
    };
    let m = m.shown(Lang::Fr);
    assert!(m.contains("picodrive") && m.contains(".brm"), "{m}");
    assert!(m.contains("autres disques"), "{m}");
    assert_eq!(h.ui.cd32x_help(), Some(text::CD32X_KEY_OFF));
    let game = h.ui.selected_game().unwrap().clone();
    assert_eq!(
        grid::badges(&game, &h.ui.config.library.cd32x),
        [grid::BADGE_32X]
    );
    h.key(Key::Escape);
    assert!(h.ui.dialog.is_none());
    h.key(Key::X);
    assert!(h.ui.config.library.cd32x.is_empty());
    assert!(saved_list(&h).is_empty());
    assert_eq!(h.ui.cd32x_help(), Some(text::CD32X_INVITE));
}

#[test]
fn cd32x_message_counts_games_sharing_the_file_name() {
    let mut h = harness_with(
        vec![
            megacd_game(1, "/r/megacd/a/disc1.cue", Identification::Unknown),
            megacd_game(2, "/r/megacd/b/Disc1.cue", Identification::Unknown),
        ],
        false,
    );
    h.key(Key::X);
    let Some(Dialog::Notice(m)) = &h.ui.dialog else {
        panic!("message expected");
    };
    let m = m.shown(Lang::Fr);
    assert!(
        m.contains("2 jeux Mega CD portent ce nom de fichier"),
        "{m}"
    );
}

#[test]
fn cd32x_failed_write_undoes_the_mark_and_says_so() {
    let mut h = harness_with(
        vec![megacd_game(
            1,
            "/r/megacd/Fake Trap.chd",
            Identification::Name,
        )],
        false,
    );
    // A directory where the file should be: the write fails.
    let _ = std::fs::remove_file(&h.ui.dirs.config_file);
    std::fs::create_dir_all(&h.ui.dirs.config_file).unwrap();
    h.key(Key::X);
    assert!(
        h.ui.config.library.cd32x.is_empty(),
        "mark undone in memory"
    );
    assert!(h.ui.dialog.is_none());
    let Some((msg, level)) = &h.ui.status else {
        panic!("status expected");
    };
    assert_eq!(*level, Level::Error);
    assert!(msg.contains("annulée"), "{msg}");
}

#[test]
fn cd32x_is_not_offered_for_detected_games_or_other_systems() {
    let mut detected = megacd_game(
        1,
        "/r/megacd/Fake Trap (USA) (Sega CD 32X).chd",
        Identification::Name,
    );
    detected.needs_32x = true;
    let mut h = harness_with(vec![detected, game(2, "gb", "/r/a.gb", None)], false);
    assert_eq!(h.ui.cd32x_help(), None);
    h.key(Key::X);
    assert!(h.ui.config.library.cd32x.is_empty());
    assert!(h.ui.dialog.is_none());
    h.key(Key::ArrowRight);
    assert_eq!(h.ui.cd32x_help(), None);
    h.key(Key::X);
    assert!(h.ui.config.library.cd32x.is_empty());
}

#[test]
fn cd32x_help_is_a_plain_key_hint_once_identified_by_content() {
    let h = harness_with(
        vec![megacd_game(
            1,
            "/r/megacd/Fake Trap.cue",
            Identification::Crc32Size,
        )],
        true,
    );
    assert_eq!(h.ui.cd32x_help(), Some(text::CD32X_KEY_ON));
}

/// Launch of a game marked by hand with no core installed: picodrive is proposed, with the 32X reason; an
/// unmarked game gets the usual core. Never a fallback on genesis_plus_gx.
#[test]
fn cd32x_manual_mark_routes_to_picodrive_and_unmarked_games_are_unchanged() {
    let mut h = harness_with(
        vec![
            megacd_game(1, "/r/megacd/Marked.chd", Identification::Name),
            megacd_game(2, "/r/megacd/Plain.chd", Identification::Name),
        ],
        true,
    );
    if h.ui.cores.manager().is_none() {
        return;
    }
    h.ui.config.library.cd32x = vec!["MARKED.CHD".into()];
    h.key(Key::Enter);
    match &h.ui.dialog {
        Some(Dialog::Install {
            core, needs_32x, ..
        }) => {
            assert_eq!(core.as_str(), "picodrive");
            assert!(*needs_32x);
        }
        _ => panic!("install dialog expected"),
    }
    h.key(Key::Escape);
    h.key(Key::ArrowRight);
    h.key(Key::Enter);
    match &h.ui.dialog {
        Some(Dialog::Install {
            core, needs_32x, ..
        }) => {
            assert_eq!(core.as_str(), "genesis_plus_gx");
            assert!(!*needs_32x);
        }
        _ => panic!("install dialog expected"),
    }
}

#[test]
fn journal_opens_from_settings_and_escape_returns() {
    let mut h = harness(true);
    h.ui.set_page(Page::Settings);
    h.frame(Vec::new());
    h.ui.open_journal();
    h.frame(Vec::new());
    assert_eq!(h.ui.page, Page::Journal);
    h.key(Key::Escape);
    assert_eq!(h.ui.page, Page::Settings, "back to the page it came from");
    h.ui.set_page(Page::Home);
    h.ui.open_journal();
    h.key(Key::Escape);
    assert_eq!(h.ui.page, Page::Home);
}

// ---- Custom systems: settings, publication, add flow (design 8.0 §0.12) ---------------------------------------

#[test]
fn the_dat_download_holds_the_catalog_like_a_scan() {
    let h = harness(true);
    let ctx = egui::Context::default();
    let download = worker::spawn_dat_download(
        h.ui.dirs.library_db.clone(),
        h.ui.dirs.database.clone(),
        // Nothing listens there: the task fails fast, but the pin is taken when it is spawned.
        "http://127.0.0.1:9/".to_owned(),
        emu_assets::http::HttpConfig::default(),
        notify(&ctx),
    );
    assert!(download.pins_catalog());
    let arcade = worker::ArcadeDirs {
        lists: h.ui.dirs.arcade_lists(),
        system: h.ui.dirs.system.clone(),
    };
    let scan = worker::spawn_scan(
        h.ui.dirs.library_db.clone(),
        Vec::new(),
        arcade,
        notify(&ctx),
    );
    assert!(scan.pins_catalog());
    // A plain DAT import reads one system only and never held the catalog.
    let import = worker::spawn_dat_import(
        h.ui.dirs.library_db.clone(),
        PathBuf::from("/nowhere.dat"),
        None,
        notify(&ctx),
    );
    assert!(!import.pins_catalog());
}

fn bare_definition(id: &str) -> String {
    format!(
        "format = 1\nrender = \"software\"\n[system]\nid = \"{id}\"\nname = \"System {id}\"\nextensions = [\"fic\"]\n\
         [cores]\nlist = [\"fic_core\"]\n[origin]\ncore = \"fic_core\"\ncreated_by = \"t\"\ncreated_unix = 1\n"
    )
}

#[test]
fn three_hundred_definitions_make_one_line_and_a_folded_list_of_forty_four_names() {
    let mut h = harness(true);
    let dir = h.ui.dirs.custom_systems.clone();
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..300 {
        std::fs::write(
            dir.join(format!("d{i:03}.toml")),
            bare_definition(&format!("d{i:03}")),
        )
        .unwrap();
    }
    std::fs::write(dir.join("broken.toml"), "not = [toml").unwrap();
    h.ui.refresh_custom_systems();
    let view = h.ui.custom_systems.view.as_ref().unwrap();
    // 256 files were read, the 44 others are grouped (the broken one sorts among the first).
    let summary = &view.summary;
    assert_eq!(
        summary.too_many.len(),
        301 - 256,
        "{}",
        summary.too_many.len()
    );
    assert!(
        summary
            .lines
            .iter()
            .any(|l| l.log().starts_with("broken.toml: "))
    );
    assert!(
        summary.lines.len() <= 2,
        "one line per refused file: {:?}",
        summary.lines
    );
    assert_eq!(
        text::too_many_definitions(Lang::Fr, summary.too_many.len(), 256),
        "45 définitions ignorées au-delà de 256"
    );
    // The page draws without panicking, the list folded.
    h.ui.open_settings(SettingsTab::Custom);
    h.frame(Vec::new());
}

#[test]
fn the_settings_open_with_a_system_in_error_and_a_retired_one() {
    let mut h = harness(true);
    let dir = h.ui.dirs.custom_systems.clone();
    std::fs::create_dir_all(dir.join(".retired")).unwrap();
    std::fs::write(dir.join("broken.toml"), "not = [toml").unwrap();
    std::fs::write(dir.join("fine.toml"), bare_definition("fine")).unwrap();
    std::fs::write(
        dir.join(".retired").join("old-1.toml"),
        bare_definition("old"),
    )
    .unwrap();
    h.ui.open_settings(SettingsTab::Custom);
    for _ in 0..3 {
        h.frame(Vec::new());
    }
    let view = h.ui.custom_systems.view.as_ref().unwrap();
    assert_eq!(view.load.catalog.customs().count(), 1);
    assert_eq!(view.summary.lines.len(), 1);
    assert_eq!(view.retired.len(), 1);
}

#[test]
fn editing_a_definition_validates_it_before_writing_and_asks_for_the_publication() {
    let mut h = harness(false);
    let dir = h.ui.dirs.custom_systems.clone();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fine.toml"), bare_definition("fine")).unwrap();
    h.ui.refresh_custom_systems();
    // The catalog of this test is the official one: `fine` is not published, so the edit works on the view.
    h.ui.open_settings(SettingsTab::Custom);
    h.ui.open_edit("fine");
    // The form draws (focus on the name, then free).
    h.frame(Vec::new());
    h.frame(Vec::new());
    let edit = h.ui.custom_systems.edit.as_mut().expect("the form opens");
    edit.name = "Renamed / fine".to_owned();
    edit.extensions = ".FIC, new ,fic".to_owned();
    edit.igdb = "12".to_owned();
    h.ui.save_edit(None);
    assert!(h.ui.custom_systems.edit.is_none(), "saved");
    assert!(h.ui.publication_waits());
    let written = std::fs::read_to_string(dir.join("fine.toml")).unwrap();
    assert!(written.contains("Renamed - fine"), "{written}");
    assert!(written.contains("igdb = 12"), "{written}");
    assert!(
        written.contains(r#"extensions = ["fic", "new"]"#),
        "{written}"
    );

    // A refused value stays in the form with its reason; nothing is written.
    h.ui.open_edit("fine");
    let edit = h.ui.custom_systems.edit.as_mut().unwrap();
    edit.extensions = "zip".to_owned();
    h.ui.save_edit(None);
    let edit = h.ui.custom_systems.edit.as_ref().expect("still open");
    assert!(edit.error.is_some());
    assert!(
        std::fs::read_to_string(dir.join("fine.toml"))
            .unwrap()
            .contains(r#"["fic", "new"]"#)
    );
}

#[test]
fn a_form_saved_after_its_system_was_deleted_writes_nothing() {
    let mut h = harness(false);
    let dir = h.ui.dirs.custom_systems.clone();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fine.toml"), bare_definition("fine")).unwrap();
    h.ui.refresh_custom_systems();
    h.ui.open_settings(SettingsTab::Custom);
    h.ui.open_edit("fine");
    // The system is deleted while the form is open (the end of a search of the form would save it again).
    emu_library::retire_custom(&dir, "fine", emu_library::Retirement::Removed, 5).unwrap();
    h.ui.refresh_custom_systems();
    h.ui.save_edit(None);
    let edit =
        h.ui.custom_systems
            .edit
            .as_ref()
            .expect("the form stays open");
    assert_eq!(edit.error, Some(text::EDIT_DEFINITION_GONE.into()));
    assert!(
        !dir.join("fine.toml").exists(),
        "the definition is not written back"
    );
    assert!(!h.ui.publication_waits());
}

#[test]
fn a_switch_journal_blocks_only_its_own_definition_and_unreadable_journals_block_everything() {
    use super::custom_systems::switch_refusal;
    use emu_library::SwitchMove;
    let open = |custom: &str| {
        Ok(Some(SwitchMove {
            custom_id: custom.to_owned(),
            official_id: "snes".to_owned(),
        }))
    };
    assert!(
        switch_refusal(open("mine"), "mine")
            .unwrap()
            .shown(Lang::Fr)
            .contains("bascule")
    );
    assert!(switch_refusal(open("mine"), "other").is_none());
    assert!(switch_refusal(Ok(None), "mine").is_none());
    let failed = Err(emu_library::LibraryError::UnknownSystem("x".to_owned()));
    assert!(
        switch_refusal(failed, "mine")
            .unwrap()
            .shown(Lang::Fr)
            .contains("pas pu être lu")
    );
    // No journal folder at all: nothing blocks.
    let h = harness(true);
    let options = emu_library::TidyOptions::new(&h.ui.dirs.root, &h.ui.dirs.tidy_journals).unwrap();
    assert_eq!(emu_library::open_switch(&options).unwrap(), None);
}

#[test]
fn retiring_the_definition_in_the_way_asks_for_the_catalog_publication() {
    use super::tidy::switch::{EndBlock, EndDue};
    let mut h = harness(false);
    let systems = h.ui.dirs.custom_systems.clone();
    std::fs::create_dir_all(&systems).unwrap();
    std::fs::write(systems.join("mine.toml"), "format = 1\n").unwrap();
    h.ui.refresh_custom_systems();
    h.ui.custom_systems.view.as_mut().unwrap().end_due = Some(EndDue {
        switch: emu_library::SwitchMove {
            custom_id: "mine".to_owned(),
            official_id: "snes".to_owned(),
        },
        retired_name: "mine-1.toml".to_owned(),
        block: EndBlock::PlaceTaken,
    });
    assert!(!h.ui.publication_waits());
    let ctx = h.ctx.clone();
    h.ui.remove_and_end_switch(&ctx, "mine");
    assert!(!systems.join("mine.toml").exists(), "definition retired");
    assert!(h.ui.publication_waits(), "the catalog is to be published");
}

fn mock_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

fn loopback_client() -> emu_assets::http::HttpClient {
    emu_assets::http::HttpClient::new(emu_assets::http::HttpConfig {
        allow_loopback_http: true,
        timeout: std::time::Duration::from_secs(10),
        ..emu_assets::http::HttpConfig::default()
    })
    .unwrap()
}

/// « Chercher la base d'identification »: one request per source at most, a 404 is an absence, the DAT found in a
/// single source is kept where the DAT update puts its files.
#[test]
fn the_database_search_finds_a_dat_in_one_source_only_and_asks_three_times_at_most() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let rt = mock_runtime();
    let server = rt.block_on(MockServer::start());
    let dat = std::fs::read(
        repo_root()
            .join("tests")
            .join("data")
            .join("dat")
            .join("sample.dat"),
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
    let tmp = tempfile::tempdir().unwrap();
    let base = format!("{}/", server.uri());
    let found = worker::search_dats(
        &loopback_client(),
        &base,
        tmp.path(),
        "Zz - Fictional",
        &|| false,
    )
    .unwrap();
    assert_eq!(
        found.iter().map(|f| f.0).collect::<Vec<_>>(),
        [emu_library::DatSource::Tosec]
    );
    assert!(
        tmp.path()
            .join("tosec")
            .join("Zz - Fictional.dat")
            .is_file()
    );
    let requests = rt.block_on(server.received_requests()).unwrap();
    assert_eq!(requests.len(), 3, "one request per source, no more");

    // Nothing anywhere: an empty answer, not an error.
    let rt2 = mock_runtime();
    let empty = rt2.block_on(MockServer::start());
    rt2.block_on(
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(404))
            .mount(&empty),
    );
    let none = worker::search_dats(
        &loopback_client(),
        &format!("{}/", empty.uri()),
        tmp.path(),
        "Zz - Nothing",
        &|| false,
    )
    .unwrap();
    assert!(none.is_empty());

    // A server error concludes nothing: the search fails and says so.
    let rt3 = mock_runtime();
    let broken = rt3.block_on(MockServer::start());
    rt3.block_on(
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&broken),
    );
    let failed = worker::search_dats(
        &loopback_client(),
        &format!("{}/", broken.uri()),
        tmp.path(),
        "Zz - Broken",
        &|| false,
    );
    assert!(failed.is_err());
}

/// Only a 404 means « not there »: a refusal, a limit, a full disk conclude nothing and the search fails.
#[test]
fn only_a_404_is_an_absence_in_the_database_search() {
    use wiremock::matchers::method;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let tmp = tempfile::tempdir().unwrap();
    for status in [403, 429] {
        let rt = mock_runtime();
        let server = rt.block_on(MockServer::start());
        rt.block_on(
            Mock::given(method("GET"))
                .respond_with(ResponseTemplate::new(status))
                .mount(&server),
        );
        let outcome = worker::search_dats(
            &loopback_client(),
            &format!("{}/", server.uri()),
            tmp.path(),
            "Zz - Refused",
            &|| false,
        );
        assert!(outcome.is_err(), "{status} must not read as « absent »");
    }
    // A full disk: the DAT cannot be written (the destination folder is a file).
    let rt = mock_runtime();
    let server = rt.block_on(MockServer::start());
    rt.block_on(
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"x".to_vec()))
            .mount(&server),
    );
    let blocker = tmp.path().join("blocker");
    std::fs::write(&blocker, b"file").unwrap();
    let outcome = worker::search_dats(
        &loopback_client(),
        &format!("{}/", server.uri()),
        &blocker,
        "Zz - Disk",
        &|| false,
    );
    assert!(outcome.is_err(), "an I/O error must not read as « absent »");
}

#[test]
fn the_edit_form_turns_into_a_draft_or_says_what_is_wrong() {
    use super::custom_systems::apply_edit;
    let draft = emu_library::CustomSystemDraft {
        id: "fic".into(),
        name: "Fic".into(),
        database: None,
        extensions: vec!["fic".into()],
        dats: Vec::new(),
        screenscraper: Some(9),
        igdb: None,
        cores: vec!["fic_core".into()],
        ignored_firmware: Vec::new(),
        computer: false,
        origin: emu_library::DefinitionOrigin {
            core: "fic_core".into(),
            info_name: None,
            created_by: "t".into(),
            created_unix: 1,
        },
    };
    let done = apply_edit(draft.clone(), "A/B", " .BIN; Rom ,bin", "", " 42 ").unwrap();
    assert_eq!(done.name, "A-B");
    assert_eq!(done.extensions, ["bin", "rom"]);
    assert_eq!((done.screenscraper, done.igdb), (None, Some(42)));
    assert!(apply_edit(draft.clone(), "A", "fic", "x1", "").is_err());
    assert!(apply_edit(draft.clone(), "A", "fic", "", "-3").is_err());
    let mut without_core = draft;
    without_core.cores.clear();
    assert!(apply_edit(without_core, "A", "fic", "", "").is_err());
}

/// The same failure: in the language of the player on screen, in English in the Journal, without the data folder.
#[test]
fn a_failure_is_shown_in_the_language_of_the_player_and_logged_in_english() {
    let mut h = harness(true);
    let root = h.ui.dirs.root.clone();
    let game = root.join("roms").join("snes").join("lost-game.sfc");
    let failure = Message::new(|l| {
        crate::lang::tr!(
            l,
            "Lecture impossible : {}",
            "Cannot read the file: {}",
            game.display()
        )
    });
    let journal = archived_disc::journal_of(|| {
        h.ui.set_status(failure.clone(), Level::Error);
    });
    let line = journal
        .iter()
        .find(|l| l.message.contains("lost-game.sfc"))
        .expect("logged");
    assert!(line.message.starts_with("Cannot read the file: "));
    let hidden = root.to_string_lossy().into_owned();
    assert!(!line.message.contains(&hidden), "{}", line.message);
    let shown = h.ui.status.clone().unwrap().0;
    assert!(shown.starts_with("Lecture impossible : "), "{shown}");
    assert!(!shown.contains(&hidden), "{shown}");

    h.ui.config.ui.language = Some(Lang::En);
    h.ui.set_status(failure, Level::Error);
    let shown = &h.ui.status.as_ref().unwrap().0;
    assert!(shown.starts_with("Cannot read the file: "), "{shown}");
}

#[test]
fn messages_shown_to_the_user_leave_out_the_data_folder() {
    let mut h = harness(true);
    let root = h.ui.dirs.root.clone();
    let inside = root.join("roms").join("snes").join("a.sfc");
    let msg = format!("{} : illisible", inside.display());
    h.ui.set_status(Message::same(msg.clone()), Level::Warn);
    let shown = h.ui.status.as_ref().unwrap().0.clone();
    assert!(
        !shown.contains(&root.to_string_lossy().into_owned()),
        "{shown}"
    );
    assert!(shown.contains("a.sfc"), "{shown}");
    h.ui.open_dialog(Dialog::Message(Message::same(msg)));
    let Some(Dialog::Message(shown)) = &h.ui.dialog else {
        panic!("message expected");
    };
    let shown = shown.shown(Lang::Fr);
    assert!(
        !shown.contains(&root.to_string_lossy().into_owned()),
        "{shown}"
    );
}

/// For the tests that change what the whole process shares: `true` in the child process, where the test goes on. The
/// parent runs `test` of `module` there, with `envs`, and checks that it did run.
fn in_child(module: &str, test: &str, envs: &[(&str, &str)]) -> bool {
    const CHILD: &str = "EMU_UI_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let module = module.split_once("::").unwrap().1;
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("{module}::{test}"), "--test-threads=1"])
        .env(CHILD, "1")
        .envs(envs.iter().copied())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    print!("{said}");
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "child test failed");
    assert!(said.contains("test result: ok. 1 passed"), "no test ran");
    false
}

#[test]
fn a_child_that_runs_no_test_is_a_failure() {
    let run = || in_child(module_path!(), "no_such_test", &[]);
    assert!(std::panic::catch_unwind(run).is_err());
}

// The mock core only builds on Unix.
#[cfg(unix)]
mod added_computers;
#[cfg(unix)]
mod added_discs;
#[cfg(unix)]
mod added_machines;
mod arcade_add;
mod arcade_choice;
mod arcade_extras;
mod arcade_launch;
mod archived_disc;
#[cfg(unix)]
mod e2e;
mod home_screen;
mod infos;
mod language;
mod prepare;
mod tabs;
mod tidy_7z;
#[cfg(unix)]
mod work_folders;

// ---- « Fichiers d'origine » banner of an Amiga game (#21) ---------------------------------------------------

/// One Amiga game (`file`, a blank disk) selected, `kickstarts` in `system/`. No reference md5: a file that is
/// present counts as suitable.
fn amiga_harness(file: &str, kickstarts: &[&str]) -> Harness {
    let mut h = harness(false);
    let path = h._tmp.path().join(file);
    std::fs::write(&path, vec![0u8; 1024]).unwrap();
    for name in kickstarts {
        std::fs::write(h.ui.dirs.system.join(name), b"fake").unwrap();
    }
    let mut amiga = game(1, "amiga", "unused", None);
    amiga.path = path;
    amiga.title = "Game".into();
    h.ui.known_firmware = KnownFirmware::default();
    h.ui.games = vec![amiga];
    h.ui.refilter(None);
    h.ui.forget_firmware_banner();
    h
}

/// The file the banner asks for first, and the number of files it lists.
fn asked(h: &mut Harness) -> Option<(String, usize)> {
    h.ui.firmware_banner().map(|b| (b.wanted, b.lines.len()))
}

fn one(name: &str) -> Option<(String, usize)> {
    Some((name.to_owned(), 1))
}

#[test]
fn amiga_banner_is_silent_when_the_kickstart_of_the_model_is_there() {
    let mut h = amiga_harness("Game.adf", &["kick34005.A500"]);
    assert_eq!(asked(&mut h), None);
}

#[test]
fn amiga_banner_names_the_kickstart_of_the_model_only() {
    let mut h = amiga_harness("Game.adf", &["kick40068.A1200"]);
    assert_eq!(asked(&mut h), one("kick34005.A500"));
    let mut aga = amiga_harness("Game (AGA).adf", &["kick34005.A500"]);
    assert_eq!(asked(&mut aga), one("kick40068.A1200"));
}

#[test]
fn amiga_banner_tells_a_wrong_kickstart() {
    let mut h = amiga_harness("Game.adf", &["kick34005.A500"]);
    h.ui.known_firmware = KnownFirmware::builtin();
    let banner = h.ui.firmware_banner().expect("unexpected hash");
    assert_eq!(banner.wanted, "kick34005.A500");
    assert_eq!(banner.lines.len(), 1);
    assert!(
        banner.lines[0]
            .shown(Lang::Fr)
            .contains("empreinte inattendue"),
        "{:?}",
        banner.lines[0]
    );
}

fn amiga_core() -> CoreId {
    CoreId::new("puae").unwrap()
}

/// Writes `puae_model = model` in the options file of the game named `save_name`.
fn write_model_option(dirs: &DataDirs, save_name: &str, model: &str) {
    let path = crate::game_options::game_options_path(&dirs.game_options, "puae", save_name);
    let mut options = crate::game_options::GameOptions::default();
    options
        .core_options
        .insert("puae_model".into(), model.into());
    options.save(&path, false).unwrap();
}

/// The file the launch of the selected game asks for.
fn launch_wants(h: &mut Harness) -> Option<String> {
    let game = h.ui.selected_game().unwrap().clone();
    let content = crate::computer::dos::game_content(&game, true, None);
    let args = LaunchArgs::new(
        Some(game.id),
        game.title.clone(),
        "amiga",
        Some("adf"),
        content,
        true,
    );
    let prefs = cores_ui::preferences(&h.ui.config.cores);
    let gated =
        h.ui.firmware_decision(&prefs, &amiga_core(), &args, None)
            .expect("puae has a Kickstart table");
    match gated.decision {
        FirmwareDecision::FallbackFirstTime { wanted, .. } => Some(wanted),
        _ => None,
    }
}

#[test]
fn amiga_banner_and_launch_agree_on_the_model_of_the_options() {
    // Global settings.
    let mut h = amiga_harness("Game.adf", &[]);
    h.ui.config
        .core_options
        .entry("puae".into())
        .or_default()
        .insert("puae_model".into(), "A4030".into());
    assert_eq!(asked(&mut h), one("kick40068.A4000"));
    assert_eq!(launch_wants(&mut h).as_deref(), Some("kick40068.A4000"));

    // The game's own options win.
    let mut h = amiga_harness("Game.adf", &[]);
    write_model_option(&h.ui.dirs, "Game", "A600");
    assert_eq!(asked(&mut h), one("kick40063.A600"));
    assert_eq!(launch_wants(&mut h).as_deref(), Some("kick40063.A600"));
}

#[test]
fn amiga_banner_reads_the_options_of_a_homonym_under_its_own_name() {
    let mut h = amiga_harness("Game.adf", &[]);
    // Another game of the same name was launched first: this one is « Game (2) ».
    let other = h._tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let other = other.join("Game.adf");
    std::fs::write(&other, vec![1u8; 2048]).unwrap();
    let prefs = cores_ui::preferences(&h.ui.config.cores);
    for path in [other, h.ui.games[0].path.clone()] {
        let spec = crate::content::content_spec("puae", &GameContent::Files(vec![path]), &prefs);
        crate::game_identity::resolve_game("puae", spec, &h.ui.dirs);
    }
    write_model_option(&h.ui.dirs, "Game", "A600");
    write_model_option(&h.ui.dirs, "Game (2)", "A4030");
    assert_eq!(asked(&mut h), one("kick40068.A4000"));
}

#[test]
fn amiga_banner_of_a_game_never_launched_registers_nothing() {
    let mut h = amiga_harness("Game.adf", &[]);
    write_model_option(&h.ui.dirs, "Another game", "A600");
    assert_eq!(asked(&mut h), one("kick34005.A500"));
    assert!(!h.ui.dirs.saves.join("puae").exists());
}

#[test]
fn amiga_banner_follows_the_options_changed_after_it_was_computed() {
    // Global core options edited from the in-game menu, the game restarting.
    let mut h = amiga_harness("Game.adf", &[]);
    assert_eq!(asked(&mut h), one("kick34005.A500"));
    let mut config = h.ui.config.clone();
    config
        .core_options
        .entry("puae".into())
        .or_default()
        .insert("puae_model".into(), "A600".into());
    h.ui.config_from_game(config);
    assert_eq!(asked(&mut h), one("kick40063.A600"));

    // The game's options, changed by a launch dialog of the library.
    let path = crate::game_options::game_options_path(&h.ui.dirs.game_options, "puae", "Game");
    h.ui.update_game_options(&path, |o| {
        o.core_options.insert("puae_model".into(), "A4030".into());
    });
    assert_eq!(asked(&mut h), one("kick40068.A4000"));

    // Back from a game whose menu changed them.
    write_model_option(&h.ui.dirs, "Game", "A1200");
    // Without a database the game list would be emptied on the way back: keep the harness's one.
    let amiga = h.ui.games[0].clone();
    h.ui.db = None;
    h.ui.game_over(None, None);
    h.ui.games = vec![amiga];
    h.ui.refilter(None);
    assert_eq!(asked(&mut h), one("kick40068.A1200"));
}

#[test]
fn amiga_banner_goes_away_after_the_import() {
    let mut h = amiga_harness("Game.adf", &[]);
    assert_eq!(asked(&mut h), one("kick34005.A500"));
    std::fs::write(h.ui.dirs.system.join("kick34005.A500"), b"fake").unwrap();
    h.ui.import_closed(true);
    assert_eq!(asked(&mut h), None);
}

/// One PlayStation game, selected, its core having per-game options; no BIOS.
fn psx_harness(path: &str, is_dir: bool) -> Harness {
    let mut h = harness(false);
    let mut psx = game(1, "psx", "unused", None);
    psx.path = h._tmp.path().join(path);
    psx.title = "Game".into();
    psx.is_dir = is_dir;
    if is_dir {
        std::fs::create_dir_all(&psx.path).unwrap();
    } else {
        std::fs::write(&psx.path, b"fake").unwrap();
    }
    let options = h.ui.dirs.game_options.join("pcsx_rearmed");
    std::fs::create_dir_all(options).unwrap();
    h.ui.games = vec![psx];
    h.ui.refilter(None);
    h.ui.forget_firmware_banner();
    h
}

#[test]
fn region_banner_never_touches_the_identity_registry() {
    let mut h = psx_harness("Game (Japan).chd", false);
    assert_eq!(asked(&mut h), one("scph5500.bin"));
    assert!(!h.ui.dirs.saves.join("pcsx_rearmed").exists());
}

#[test]
fn region_banner_takes_no_region_from_a_folder_name() {
    let mut h = psx_harness("Game (Japan)", true);
    assert_eq!(asked(&mut h).map(|(_, files)| files), Some(3));
}

/// Every file under `saves/`, `states/` and `game-options/`, with its content.
fn tree(dirs: &DataDirs) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                out.push((path.clone(), Vec::new()));
                walk(&path, out);
            } else {
                out.push((path.clone(), std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    for dir in [&dirs.saves, &dirs.states, &dirs.game_options] {
        walk(dir, &mut out);
    }
    out.sort();
    out
}

/// Registers another `Game.adf`, then gives it the `A600` model in its options.
fn register_another_game_of_the_same_name(h: &Harness) {
    let other = h._tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    let other = other.join("Game.adf");
    std::fs::write(&other, vec![1u8; 2048]).unwrap();
    let prefs = cores_ui::preferences(&h.ui.config.cores);
    let spec = crate::content::content_spec("puae", &GameContent::Files(vec![other]), &prefs);
    crate::game_identity::resolve_game("puae", spec, &h.ui.dirs);
    write_model_option(&h.ui.dirs, "Game", "A600");
}

#[test]
fn amiga_banner_of_a_game_played_with_another_core_writes_nothing() {
    let mut h = amiga_harness("Game.adf", &[]);
    h.ui.games[0].play_count = 3;
    write_model_option(&h.ui.dirs, "Another game", "A600");
    let before = tree(&h.ui.dirs);
    assert_eq!(asked(&mut h), one("kick34005.A500"));
    assert_eq!(tree(&h.ui.dirs), before);
}

#[test]
fn amiga_banner_of_a_new_homonym_ignores_the_options_of_the_other_game() {
    let mut h = amiga_harness("Game.adf", &[]);
    register_another_game_of_the_same_name(&h);
    assert_eq!(asked(&mut h), one("kick34005.A500"));
    assert_eq!(launch_wants(&mut h).as_deref(), Some("kick34005.A500"));
}

/// Files of the bare name older than the registry were shared: the launch copies their options to the homonym.
#[test]
fn amiga_banner_of_a_new_homonym_reads_the_options_it_will_inherit() {
    let mut h = amiga_harness("Game.adf", &[]);
    let saves = h.ui.dirs.saves.join("puae");
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(saves.join("Game.srm"), b"sram").unwrap();
    register_another_game_of_the_same_name(&h);
    assert_eq!(asked(&mut h), one("kick40063.A600"));
    assert_eq!(launch_wants(&mut h).as_deref(), Some("kick40063.A600"));
}

/// `CD32` is no model of the Kickstart table: the launch takes the default of the table.
#[test]
fn amiga_banner_of_a_model_without_kickstart_asks_the_default_one() {
    let mut h = amiga_harness("Game (CD32).adf", &[]);
    assert_eq!(asked(&mut h), one("kick34005.A500"));
    assert_eq!(launch_wants(&mut h).as_deref(), Some("kick34005.A500"));
}

#[test]
fn amiga_banner_is_computed_again_after_a_scan() {
    let mut h = harness(false);
    h.ui.known_firmware = KnownFirmware::default();
    let root = h._tmp.path().join("amiga");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("Game.adf"), vec![7u8; 1024]).unwrap();
    let options = ScanOptions {
        roots: vec![root.clone()],
        ..ScanOptions::default()
    };
    let scan = |h: &mut Harness| {
        let db = h.ui.db.as_mut().unwrap();
        db.scan(&options, &AtomicBool::new(false), &mut |_| {})
            .unwrap();
        h.ui.reload_games();
    };
    scan(&mut h);
    let amiga = h.ui.games.iter().find(|g| g.system == "amiga").unwrap().id;
    h.ui.refilter(Some(amiga));
    assert_eq!(asked(&mut h), one("kick34005.A500"));

    std::fs::rename(root.join("Game.adf"), root.join("Game (AGA).adf")).unwrap();
    scan(&mut h);
    assert_eq!(h.ui.selected_game().unwrap().id, amiga, "same game");
    assert_eq!(asked(&mut h), one("kick40068.A1200"));
}
