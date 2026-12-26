//! The library page: top bar, grid, bottom pane.

use super::*;
use crate::gamepad::NavKey;
use crate::library::home_text as pane_text;
use crate::library::host::{egui_press, take_nav};
use crate::library::pane::PaneSignal;
use crate::library::tidy::{Stage, exec};
use crate::library::worker::Task;

/// No game, no folder of the player.
fn empty() -> Harness {
    let mut h = harness(true);
    h.ui.games.clear();
    h.ui.refilter(None);
    h.ui.settings.tab = SettingsTab::App;
    h.ui.cores.tab = CoresTab::Bios;
    h
}

#[test]
fn an_empty_library_opens_the_folders_and_the_cores() {
    let mut h = empty();
    h.focus(text::EMPTY_ADD_FOLDER.get(Lang::Fr), &[Key::Tab]);
    h.key(Key::Enter);
    assert_eq!(h.ui.page, Page::Settings);
    assert_eq!(h.ui.settings.tab, SettingsTab::Games);

    let mut h = empty();
    h.focus(text::EMPTY_CORES_BUTTON.get(Lang::Fr), &[Key::Tab]);
    h.key(Key::Enter);
    assert_eq!(h.ui.page, Page::Cores);
    assert_eq!(h.ui.cores.tab, CoresTab::Cores);
}

#[test]
fn a_core_installed_for_a_game_is_shown_in_the_list_of_cores() {
    let mut h = harness(true);
    // Without a manager, nothing is downloaded.
    let system = h.ui.dirs.system.clone();
    let prefs = cores_ui::preferences(&h.ui.config.cores);
    h.ui.cores = CoresUi::new(None, None, system, prefs, Lang::Fr);
    h.ui.cores.tab = CoresTab::Bios;
    let game_id = h.ui.selected_game().unwrap().id;
    h.ui.open_dialog(Dialog::Install {
        core: CoreId::new("snes9x").unwrap(),
        game: "Game".to_owned(),
        game_id,
        needs_32x: false,
    });
    h.frame(Vec::new());
    h.frame(Vec::new());
    h.key(Key::Enter);
    assert_eq!(h.ui.page, Page::Cores);
    assert_eq!(h.ui.cores.tab, CoresTab::Cores);
}

#[test]
fn the_labels_of_the_bar_are_short() {
    for (label, fr, en) in [
        (text::VIEW_RECENT, "Récents", "Recent"),
        (text::SORT_LAST_PLAYED, "Tri : récents", "Sort: recent"),
        (text::OPEN_ROM_FOLDER, "Dossier des ROMs", "ROM folder"),
    ] {
        assert_eq!(Lang::ALL.map(|l| label.get(l)), [fr, en]);
    }
}

// ---- Bottom pane and focus (8.3) ------------------------------------------------------------------------------

/// The pad gives the press and the release of a key in the same frame, the keyboard in two.
#[derive(Debug, Clone, Copy)]
pub(super) enum By {
    Keyboard,
    Pad,
}

pub(super) const DEVICES: [By; 2] = [By::Keyboard, By::Pad];
pub(super) const GRID: &str = "(grid)";

pub(super) fn press(h: &mut Harness, by: By, nav: NavKey) -> Vec<LibraryEvent> {
    let (key, modifiers) = egui_press(nav);
    let [down, up] = [true, false].map(|pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    });
    match by {
        By::Keyboard => {
            let mut events = h.frame(vec![down]);
            events.extend(h.frame(vec![up]));
            events
        }
        By::Pad => h.frame(vec![down, up]),
    }
}

/// The texts of one frame of the real window (1280 × 720), with their place.
fn draw(h: &mut Harness) -> Vec<(String, egui::Rect)> {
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
            egui::vec2(1280.0, 720.0),
        )),
        focused: true,
        time: Some(h.ctx.cumulative_pass_nr() as f64 * 0.016),
        ..RawInput::default()
    };
    let ui = &mut h.ui;
    let mut run = h.ctx.run_ui(raw, |root| {
        ui.show(root);
    });
    run.textures_delta.clear();
    let mut out = Vec::new();
    run.shapes.iter().for_each(|c| collect(&c.shape, &mut out));
    out
}

pub(super) fn settled(h: &mut Harness) -> Vec<(String, egui::Rect)> {
    draw(h);
    draw(h);
    draw(h)
}

pub(super) fn shows(h: &mut Harness, text: &str) -> bool {
    settled(h).iter().any(|(t, _)| t == text)
}

/// What has the keyboard: the grid, or the text of the widget.
pub(super) fn focused(h: &mut Harness) -> String {
    let texts = settled(h);
    let Some(id) = h.ctx.memory(|m| m.focused()) else {
        return "(nothing)".to_owned();
    };
    if id == egui::Id::unique("library-grid-focus") {
        return GRID.to_owned();
    }
    let rect = h.ctx.read_response(id).expect("drawn").rect;
    let inside: Vec<String> = texts
        .into_iter()
        .filter(|(_, r)| rect.contains(r.center()))
        .map(|(t, _)| t)
        .collect();
    inside.join(" | ")
}

pub(super) fn click_text(h: &mut Harness, text: &str) {
    let texts = settled(h);
    let place = texts.iter().find(|(t, _)| t == text);
    let place = place.unwrap_or_else(|| panic!("{text} in {texts:?}")).1;
    click_at(h, place.center());
}

fn fr(text: crate::lang::Tr) -> &'static str {
    text.get(Lang::Fr)
}

/// A scan that lasts until it is cancelled.
fn endless_scan() -> worker::ScanTask {
    Task::spawn("test", Arc::new(|| {}), |cancel, _| {
        while !cancel.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err("cancelled".to_owned())
    })
}

/// The buttons of the top bar, in order.
fn bar_labels(l: Lang, sort: SortOrder, scanning: bool) -> Vec<&'static str> {
    let sort = match sort {
        SortOrder::Title => text::SORT_TITLE,
        SortOrder::LastPlayed => text::SORT_LAST_PLAYED,
    };
    let scan = if scanning {
        text::SCAN_CANCEL
    } else {
        text::SCAN
    };
    [
        text::VIEW_ALL,
        text::VIEW_FAVORITES,
        text::VIEW_RECENT,
        sort,
        scan,
        text::OPEN_ROM_FOLDER,
        text::COMPUTERS_TITLE,
        text::CORES,
        crate::help::text::BUTTON,
        text::SETTINGS,
        text::QUIT,
    ]
    .map(|t| t.get(l))
    .to_vec()
}

#[test]
fn the_bar_holds_on_one_line_at_1280_px_during_a_scan() {
    for l in Lang::ALL {
        for sort in [SortOrder::Title, SortOrder::LastPlayed] {
            let mut h = harness(false);
            h.ui.config.ui.language = Some(l);
            h.ui.filter.sort = sort;
            h.ui.scan = Some(endless_scan());
            let texts = settled(&mut h);
            let labels = bar_labels(l, sort, true);
            let line = texts
                .iter()
                .find(|(t, _)| t == labels[0])
                .expect("first button")
                .1
                .center()
                .y;
            let mut left = 0.0;
            for label in labels {
                let place = texts
                    .iter()
                    .find(|(t, r)| t == label && (r.center().y - line).abs() < 3.0)
                    .unwrap_or_else(|| panic!("{l:?}: {label} is not on the line"))
                    .1;
                assert!(place.left() > left && place.right() <= 1272.0, "{label}");
                left = place.right();
            }
            assert!(!texts.iter().any(|(t, _)| t == fr(text::DESKTOP_BUTTON)));
        }
    }
}

#[test]
fn the_pane_is_open_at_first_and_its_state_is_kept() {
    type Fold = fn(&mut Harness);
    let ways: [Fold; 3] = [
        |h| click_text(h, fr(pane_text::PANE_FOLD)),
        |h| drop(h.key(Key::V)),
        |h| drop(press(h, By::Pad, NavKey::Pane)),
    ];
    for fold in ways {
        let mut h = harness(false);
        assert!(shows(&mut h, fr(text::HOME_HINT)));
        let grid = h.ui.grid_height;
        fold(&mut h);
        assert!(h.ui.config.ui.pane_folded);
        assert!(!shows(&mut h, fr(text::HOME_HINT)));
        assert!(shows(&mut h, fr(pane_text::PANE_UNFOLD)));
        assert!(h.ui.grid_height > grid + 20.0, "room for the games");
        assert_eq!(h.ui.status, None, "nothing to say");

        let config = Config::load(&h.ui.dirs.config_file).unwrap();
        h.ui = LibraryUi::open(h.ui.dirs.clone(), config, false);
        assert!(shows(&mut h, fr(pane_text::PANE_UNFOLD)), "after a restart");
        press(&mut h, By::Keyboard, NavKey::Pane);
        assert!(shows(&mut h, fr(text::HOME_HINT)));
        assert!(!Config::load(&h.ui.dirs.config_file).unwrap().ui.pane_folded);
    }
}

#[test]
fn a_pane_that_cannot_be_saved_says_so_at_the_right_level() {
    let mut h = harness(false);
    std::fs::write(&h.ui.dirs.config_file, "not toml [").unwrap();
    h.ui.config = Config::load_or_default(&h.ui.dirs.config_file);
    assert!(h.ui.config.is_locked());
    h.key(Key::V);
    assert!(h.ui.config.ui.pane_folded, "for this session");
    let locked = (fr(text::LOCKED).to_owned(), Level::Warn);
    assert_eq!(h.ui.status, Some(locked));
    assert_eq!(h.ui.pane_signals(), []);

    let mut h = harness(false);
    // A folder in the place of the file: the write fails.
    h.ui.dirs.config_file = h.ui.dirs.root.join("folder");
    std::fs::create_dir(&h.ui.dirs.config_file).unwrap();
    h.key(Key::V);
    assert!(matches!(h.ui.status, Some((_, Level::Error))));
    assert_eq!(h.ui.pane_signals(), [PaneSignal::Error]);
    assert!(shows(&mut h, fr(pane_text::SIGNAL_ERROR)));
}

#[test]
fn a_pane_folded_during_a_switch_is_written_after_it() {
    let mut h = harness(false);
    let task = Task::spawn("test", Arc::new(|| {}), |cancel, _| {
        while !cancel.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        exec::Outcome::new(exec::RunKind::Tidy)
    });
    h.ui.tidy.stage = Stage::Running {
        task,
        progress: None,
        undo: false,
    };
    h.key(Key::V);
    assert!(h.ui.config.ui.pane_folded);
    let written = Config::load(&h.ui.dirs.config_file).unwrap();
    assert!(!written.ui.pane_folded);
    let mut later = Config::default();
    assert_eq!(h.ui.tidy.kept_changes.len(), 1);
    for change in &h.ui.tidy.kept_changes {
        change(&mut later);
    }
    assert!(later.ui.pane_folded);
}

fn proposal() -> emu_library::SwitchProposal {
    emu_library::SwitchProposal {
        custom_id: "mine".to_owned(),
        official: systems()[0].clone(),
        kind: emu_library::SwitchKind::NeedsMove,
    }
}

pub(super) fn unknown_pad() -> crate::gamepad::UnrecognizedPad {
    crate::gamepad::UnrecognizedPad {
        id: crate::gamepad::PadId(7),
        name: "USB Gamepad".to_owned(),
        guid: "03000000790000001100000000000000".to_owned(),
    }
}

fn unread_file(h: &mut Harness) {
    let file = PathBuf::from("bad.zip");
    h.ui.report_scan_errors(&[(file, "broken".to_owned())]);
}

#[test]
fn each_cause_has_its_signal_and_the_most_urgent_comes_first() {
    use super::tidy::switch::{EndBlock, EndDue};
    let mut h = harness(false);
    assert_eq!(h.ui.pane_signals(), []);

    for level in [Level::Info, Level::Warn] {
        h.ui.set_status(Message::same("said"), level);
        assert_eq!(h.ui.pane_signals(), [], "{level:?}");
    }
    h.ui.set_status(Message::same("said"), Level::Error);
    assert_eq!(h.ui.pane_signals(), [PaneSignal::Error]);
    h.ui.status = None;
    h.ui.db_banner = Some(Message::same("base"));
    assert_eq!(h.ui.pane_signals(), [PaneSignal::Error]);
    h.ui.db_banner = None;

    let view = h.ui.custom_systems.view.as_mut().unwrap();
    view.load.pending_switches.push(proposal());
    assert_eq!(h.ui.pane_signals(), [PaneSignal::Switch]);
    h.ui.tidy.dismissed.insert("mine".to_owned());
    assert_eq!(h.ui.pane_signals(), [], "refused");
    h.ui.custom_systems.view.as_mut().unwrap().end_due = Some(EndDue {
        switch: emu_library::SwitchMove {
            custom_id: "mine".to_owned(),
            official_id: "snes".to_owned(),
        },
        retired_name: "mine-1.toml".to_owned(),
        block: EndBlock::PlaceTaken,
    });
    assert_eq!(h.ui.pane_signals(), [PaneSignal::Switch]);

    h.ui.pad_unrecognized(vec![unknown_pad()]);
    unread_file(&mut h);
    h.ui.set_status(Message::same("said"), Level::Error);
    use PaneSignal::{Error, ScanErrors, Switch, UnknownPad};
    assert_eq!(h.ui.pane_signals(), [Error, Switch, ScanErrors, UnknownPad]);
    h.ui.config.ui.pane_folded = true;
    assert!(shows(&mut h, "⚠ Erreur +3"));
    h.ui.config.ui.language = Some(Lang::En);
    assert!(shows(&mut h, "⚠ Error +3"));
}

#[test]
fn only_a_required_absent_bios_of_the_selected_game_is_a_signal() {
    let mut mega_cd = harness_with(
        vec![megacd_game(1, "Game (USA).cue", Identification::Unknown)],
        false,
    );
    assert_eq!(mega_cd.ui.pane_signals(), [PaneSignal::MissingBios]);
    mega_cd.ui.games.clear();
    mega_cd.ui.refilter(None);
    assert_eq!(mega_cd.ui.pane_signals(), [], "no game");

    // AROS stands for it.
    let mut amiga = amiga_harness("Game.adf", &[]);
    let banner = amiga.ui.firmware_banner().expect("a file that helps");
    assert!(!banner.required);
    assert_eq!(amiga.ui.pane_signals(), [], "optional");
}

#[test]
fn nothing_but_the_player_unfolds_the_pane() {
    for by_click in [true, false] {
        let mut h = harness(false);
        h.key(Key::V);
        let signal = fr(pane_text::SIGNAL_SCAN);
        assert!(!shows(&mut h, signal));
        unread_file(&mut h);
        assert!(shows(&mut h, signal));
        assert!(h.ui.config.ui.pane_folded);
        if by_click {
            click_text(&mut h, signal);
        } else {
            h.key(Key::End);
            press(&mut h, By::Pad, NavKey::Down);
            assert_eq!(focused(&mut h), fr(pane_text::PANE_UNFOLD));
            press(&mut h, By::Pad, NavKey::Right);
            assert_eq!(focused(&mut h), signal);
            press(&mut h, By::Pad, NavKey::Activate);
        }
        assert!(!h.ui.config.ui.pane_folded);
        assert_eq!(focused(&mut h), fr(pane_text::PANE_FOLD));
        assert!(shows(&mut h, fr(text::SCAN_ERRORS_SHOW)));
    }
}

#[test]
fn the_actions_of_the_pane_are_reached_with_the_pad() {
    let mut h = harness(false);
    unread_file(&mut h);
    h.frame(Vec::new());
    h.key(Key::End);
    press(&mut h, By::Pad, NavKey::Down);
    assert_eq!(focused(&mut h), fr(pane_text::PANE_FOLD));
    press(&mut h, By::Pad, NavKey::Down);
    assert_eq!(focused(&mut h), fr(text::SCAN_ERRORS_SHOW));
    press(&mut h, By::Pad, NavKey::Up);
    assert_eq!(focused(&mut h), fr(pane_text::PANE_FOLD));
    press(&mut h, By::Pad, NavKey::Down);
    press(&mut h, By::Pad, NavKey::Activate);
    assert!(matches!(h.ui.dialog, Some(Dialog::ScanErrors(_))));
}

#[test]
fn the_folded_line_tells_the_scan() {
    let mut h = harness(false);
    h.key(Key::V);
    h.ui.scan = Some(endless_scan());
    assert!(h.ui.config.ui.pane_folded);
    let line = |l, files, hashed| text::scan_running(l, files, hashed);
    assert!(shows(&mut h, &line(Lang::Fr, 0, 0)));
    h.ui.scan_progress = Some(ScanProgress {
        files_seen: 12,
        hashed: 3,
        ..ScanProgress::default()
    });
    assert!(shows(&mut h, &line(Lang::Fr, 12, 3)));
    h.ui.config.ui.language = Some(Lang::En);
    assert!(shows(&mut h, &line(Lang::En, 12, 3)));
}

#[test]
fn v_does_nothing_in_the_search_under_a_window_or_a_menu() {
    let mut h = harness(false);
    h.frame(Vec::new());
    h.key(Key::Slash);
    let (key, modifiers) = egui_press(NavKey::Pane);
    h.frame(vec![
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        },
        Event::Text("v".to_owned()),
    ]);
    assert_eq!(h.ui.filter.search, "v");
    assert!(!h.ui.config.ui.pane_folded);

    let mut h = harness(false);
    h.frame(Vec::new());
    h.ui.open_infos();
    h.frame(Vec::new());
    press(&mut h, By::Pad, NavKey::Pane);
    assert!(!h.ui.config.ui.pane_folded);
    assert!(h.ui.dialog.is_some());

    // A controller is being learned.
    let mut h = harness(false);
    let pad = unknown_pad();
    h.ui.set_learnable_pads(vec![super::pad_settings::LearnPad {
        id: pad.id,
        guid: pad.guid,
        name: pad.name,
    }]);
    assert!(h.ui.open_pad_learning(crate::gamepad::PadId(7)));
    h.ui.set_page(Page::Home);
    settled(&mut h);
    h.key(Key::V);
    assert!(!h.ui.config.ui.pane_folded);

    let mut h = harness(false);
    open_computers(&mut h, By::Pad);
    press(&mut h, By::Pad, NavKey::Pane);
    assert!(!h.ui.config.ui.pane_folded);
    assert!(shows(&mut h, fr(text::DESKTOP_BUTTON)));
}

/// From the first row of the grid to the menu, open.
pub(super) fn open_computers(h: &mut Harness, by: By) {
    settled(h);
    press(h, by, NavKey::Up);
    let menu = fr(text::COMPUTERS_TITLE);
    for _ in 0..12 {
        if focused(h) == menu {
            break;
        }
        press(h, by, NavKey::Right);
    }
    assert_eq!(focused(h), menu);
    press(h, by, NavKey::Activate);
}

#[test]
fn the_four_machines_start_from_the_menu() {
    let machines = [
        ("atarist", text::DESKTOP_BUTTON),
        ("amiga", text::AMIGA_DESKTOP_BUTTON),
        ("cpc", text::CPC_BASIC_BUTTON),
        ("c64", text::C64_BASIC_BUTTON),
    ];
    for by in DEVICES {
        for (down, (system, label)) in machines.into_iter().enumerate() {
            // What the launch itself answers, without any core.
            let mut direct = harness(false);
            direct.ui.launch_desktop(system);
            let Some(Dialog::Message(expected)) = direct.ui.dialog.take() else {
                panic!("a message for {system}");
            };

            let mut h = harness(false);
            open_computers(&mut h, by);
            assert_eq!(focused(&mut h), fr(text::DESKTOP_BUTTON), "{by:?}");
            // Left and right stay in the menu.
            press(&mut h, by, NavKey::Right);
            press(&mut h, by, NavKey::Left);
            for _ in 0..down {
                press(&mut h, by, NavKey::Down);
            }
            assert_eq!(focused(&mut h), fr(label), "{by:?}");
            press(&mut h, by, NavKey::Activate);
            let Some(Dialog::Message(message)) = &h.ui.dialog else {
                panic!("{by:?}: {system} not launched");
            };
            assert_eq!(message.log(), expected.log(), "{by:?}");
            press(&mut h, by, NavKey::Back);
            assert_eq!(focused(&mut h), GRID, "{by:?}");
        }
    }
}

#[test]
fn escape_closes_the_menu_and_keeps_the_search() {
    for by in DEVICES {
        let mut h = harness(false);
        h.ui.filter.search = "a".to_owned();
        h.ui.refilter(None);
        assert!(!h.ui.visible.is_empty());
        open_computers(&mut h, by);
        press(&mut h, by, NavKey::Down);
        press(&mut h, by, NavKey::Back);
        assert_eq!(focused(&mut h), fr(text::COMPUTERS_TITLE), "{by:?}");
        assert!(!shows(&mut h, fr(text::DESKTOP_BUTTON)), "closed");
        assert_eq!(h.ui.filter.search, "a");
        press(&mut h, by, NavKey::Back);
        assert!(h.ui.filter.search.is_empty(), "the next one clears it");
        assert_eq!(focused(&mut h), GRID, "{by:?}");
    }
}

#[test]
fn up_goes_to_the_bar_and_down_comes_back_to_the_same_game() {
    for by in DEVICES {
        for (view, label) in [
            (View::All, text::VIEW_ALL),
            (View::Favorites, text::VIEW_FAVORITES),
        ] {
            let mut h = harness(false);
            for game in &mut h.ui.games {
                game.favorite = true;
            }
            h.ui.view = view;
            h.ui.refilter(None);
            settled(&mut h);
            press(&mut h, by, NavKey::Right);
            press(&mut h, by, NavKey::Down);
            press(&mut h, by, NavKey::Up);
            assert_eq!((focused(&mut h).as_str(), h.ui.selected), (GRID, 1));
            press(&mut h, by, NavKey::Up);
            assert_eq!(focused(&mut h), fr(label), "{by:?}");
            press(&mut h, by, NavKey::Up);
            assert_eq!(focused(&mut h), fr(label), "nothing above");
            // At once: the arrow comes in the very first frame of the new focus.
            press(&mut h, by, NavKey::Down);
            press(&mut h, by, NavKey::Up);
            press(&mut h, by, NavKey::Down);
            assert_eq!((focused(&mut h).as_str(), h.ui.selected), (GRID, 1));
        }
    }
}

#[test]
fn left_and_right_go_through_the_bar_and_stop_at_its_ends() {
    for by in DEVICES {
        let mut h = harness(false);
        settled(&mut h);
        press(&mut h, by, NavKey::Up);
        let labels = bar_labels(Lang::Fr, SortOrder::Title, false);
        for label in &labels {
            assert_eq!(focused(&mut h), *label, "{by:?}");
            press(&mut h, by, NavKey::Right);
        }
        for label in labels.iter().rev() {
            assert_eq!(focused(&mut h), *label, "{by:?}");
            press(&mut h, by, NavKey::Left);
        }
        assert_eq!(focused(&mut h), labels[0], "{by:?}");
        assert_eq!(h.ui.selected, 0);
    }
}

#[test]
fn a_button_that_cannot_be_used_is_skipped() {
    // A capture cannot scan.
    let mut h = harness(true);
    settled(&mut h);
    press(&mut h, By::Pad, NavKey::Up);
    for _ in 0..4 {
        press(&mut h, By::Pad, NavKey::Right);
    }
    assert_eq!(focused(&mut h), fr(text::OPEN_ROM_FOLDER));
}

#[test]
fn down_from_the_last_row_goes_to_the_pane_and_up_comes_back() {
    for by in DEVICES {
        for folded in [false, true] {
            let mut h = harness(false);
            h.ui.config.ui.pane_folded = folded;
            settled(&mut h);
            h.key(Key::End);
            let last = h.ui.selected;
            press(&mut h, by, NavKey::Down);
            let label = if folded {
                pane_text::PANE_UNFOLD
            } else {
                pane_text::PANE_FOLD
            };
            assert_eq!(focused(&mut h), fr(label), "{by:?}");
            press(&mut h, by, NavKey::Up);
            assert_eq!((focused(&mut h).as_str(), h.ui.selected), (GRID, last));
            // Without a Square button: the cross, then Cross. The button keeps the focus, whatever folds the pane.
            press(&mut h, by, NavKey::Down);
            settled(&mut h);
            for (nav, now) in [(NavKey::Activate, !folded), (NavKey::Pane, folded)] {
                press(&mut h, by, nav);
                assert_eq!(h.ui.config.ui.pane_folded, now, "{by:?}");
                let label = if now {
                    pane_text::PANE_UNFOLD
                } else {
                    pane_text::PANE_FOLD
                };
                assert_eq!(focused(&mut h), fr(label), "{by:?}");
            }
        }
    }
}

#[test]
fn the_selected_game_stays_in_sight_when_the_pane_opens() {
    let mut h = harness(false);
    for id in 1000..1040 {
        h.ui.games.push(game(id, "gb", &format!("{id}.gb"), None));
    }
    h.ui.refilter(None);
    h.ui.config.ui.pane_folded = true;
    settled(&mut h);
    h.key(Key::End);
    settled(&mut h);
    h.key(Key::V);
    settled(&mut h);
    let fold = settled(&mut h);
    let fold = fold.iter().find(|(t, _)| t == fr(pane_text::PANE_FOLD));
    let id = h.ui.selected_game().unwrap().id;
    let card = h.ctx.read_response(egui::Id::unique(("library-card", id)));
    let card = card.expect("drawn").rect;
    assert!(card.bottom() <= fold.unwrap().1.top(), "{card:?}");
}

#[test]
fn down_leaves_the_search_for_the_grid() {
    for by in DEVICES {
        let mut h = harness(false);
        settled(&mut h);
        press(&mut h, by, NavKey::Right);
        h.key(Key::Slash);
        press(&mut h, by, NavKey::Down);
        assert_eq!(
            (focused(&mut h).as_str(), h.ui.selected),
            (GRID, 1),
            "{by:?}"
        );
        h.key(Key::Slash);
        press(&mut h, by, NavKey::Up);
        let search = h.ctx.memory(|m| m.focused());
        assert_eq!(search, Some(egui::Id::unique("library-search")));
    }
}

#[test]
fn an_empty_grid_has_its_way_too() {
    for by in DEVICES {
        let mut h = empty();
        settled(&mut h);
        assert_eq!(focused(&mut h), fr(text::EMPTY_ADD_FOLDER), "{by:?}");
        press(&mut h, by, NavKey::Up);
        assert_eq!(focused(&mut h), fr(text::VIEW_ALL), "{by:?}");
        press(&mut h, by, NavKey::Down);
        assert_eq!(focused(&mut h), fr(text::EMPTY_ADD_FOLDER), "{by:?}");
        press(&mut h, by, NavKey::Down);
        assert_eq!(focused(&mut h), fr(pane_text::PANE_FOLD), "{by:?}");
        press(&mut h, by, NavKey::Up);
        assert_eq!(focused(&mut h), fr(text::EMPTY_ADD_FOLDER), "{by:?}");

        // No game matches: the button that clears the filters.
        let mut h = harness(false);
        settled(&mut h);
        h.key(Key::Slash);
        h.frame(vec![Event::Text("zzzz".to_owned())]);
        press(&mut h, by, NavKey::Down);
        assert_eq!(focused(&mut h), fr(text::NO_MATCH_CLEAR), "{by:?}");
        press(&mut h, by, NavKey::Activate);
        assert_eq!(focused(&mut h), GRID, "{by:?}");
    }
}

#[test]
fn a_view_without_game_nor_button_is_crossed() {
    for by in DEVICES {
        let mut h = harness(false);
        settled(&mut h);
        press(&mut h, by, NavKey::Up);
        press(&mut h, by, NavKey::Right);
        press(&mut h, by, NavKey::Activate);
        assert!(h.ui.visible.is_empty());
        press(&mut h, by, NavKey::Down);
        assert_eq!(focused(&mut h), fr(pane_text::PANE_FOLD), "{by:?}");
        press(&mut h, by, NavKey::Up);
        assert_eq!(focused(&mut h), fr(text::VIEW_FAVORITES), "{by:?}");
        // Back on the games: nothing takes the focus away from the bar.
        press(&mut h, by, NavKey::Left);
        press(&mut h, by, NavKey::Activate);
        assert!(!h.ui.visible.is_empty());
        assert_eq!(focused(&mut h), fr(text::VIEW_ALL), "{by:?}");
    }
}

#[test]
fn the_last_favorite_removed_leaves_a_way_out() {
    let mut h = harness(false);
    settled(&mut h);
    h.key(Key::F);
    h.ui.view = View::Favorites;
    h.ui.refilter(None);
    settled(&mut h);
    assert_eq!(h.ui.visible.len(), 1);
    h.key(Key::F);
    assert!(h.ui.visible.is_empty());
    settled(&mut h);
    press(&mut h, By::Pad, NavKey::Down);
    assert_eq!(focused(&mut h), fr(text::VIEW_FAVORITES));
}

#[test]
fn the_cards_are_no_stop_of_their_own() {
    let mut h = harness(false);
    settled(&mut h);
    let mut drawn = 0;
    for game in &h.ui.games {
        let id = egui::Id::unique(("library-card", game.id));
        if let Some(card) = h.ctx.read_response(id) {
            assert!(!card.sense.is_focusable());
            drawn += 1;
        }
    }
    assert!(drawn > 5, "{drawn}");
}

// ---- Held keys, menus, Tab, footer ----------------------------------------------------------------------------

fn key_event(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

fn nav_event(nav: NavKey, pressed: bool) -> Event {
    let (key, modifiers) = egui_press(nav);
    key_event(key, pressed, modifiers)
}

/// One press, then `repeats` of it while it is held: the pad gives a release with each of them.
pub(super) fn hold(h: &mut Harness, by: By, nav: NavKey, repeats: usize) {
    match by {
        By::Keyboard => {
            for _ in 0..=repeats {
                h.frame(vec![nav_event(nav, true)]);
            }
            h.frame(vec![nav_event(nav, false)]);
        }
        By::Pad => {
            for i in 0..=repeats {
                h.ui.set_nav_repeat(i > 0);
                h.frame(vec![nav_event(nav, true), nav_event(nav, false)]);
            }
        }
    }
}

/// Seven rows of games.
fn many_games() -> Harness {
    let mut h = harness(false);
    for id in 1000..1030 {
        h.ui.games.push(game(id, "gb", &format!("{id}.gb"), None));
    }
    h.ui.refilter(None);
    settled(&mut h);
    h
}

#[test]
fn down_held_leaves_neither_the_grid_nor_a_button_of_the_pane() {
    for by in DEVICES {
        let mut h = many_games();
        hold(&mut h, by, NavKey::Down, 20);
        let last = h.ui.selected;
        assert_eq!(last / h.ui.columns, (h.ui.visible.len() - 1) / h.ui.columns);
        assert_eq!(focused(&mut h), GRID, "{by:?}");
        hold(&mut h, by, NavKey::Down, 20);
        assert_eq!(focused(&mut h), fr(pane_text::PANE_FOLD), "{by:?}");
        hold(&mut h, by, NavKey::Down, 20);
        assert_eq!(focused(&mut h), fr(text::COVERS_ENABLE), "{by:?}");
        // The buttons of the footer are too far on the right.
        hold(&mut h, by, NavKey::Down, 20);
        assert_eq!(focused(&mut h), fr(text::COVERS_ENABLE), "{by:?}");
        assert!(!h.ui.config.covers.download);
        assert_eq!(h.ui.selected, last);
    }
}

#[test]
fn up_held_leaves_neither_a_button_of_the_pane_nor_the_grid() {
    for by in DEVICES {
        let mut h = many_games();
        h.key(Key::End);
        for _ in 0..2 {
            press(&mut h, by, NavKey::Down);
            settled(&mut h);
        }
        assert_eq!(focused(&mut h), fr(text::COVERS_ENABLE), "{by:?}");
        hold(&mut h, by, NavKey::Up, 20);
        assert_eq!(focused(&mut h), fr(pane_text::PANE_FOLD), "{by:?}");
        // The first press leaves the pane, the others go up the grid and stop at its first row.
        hold(&mut h, by, NavKey::Up, 20);
        assert_eq!(focused(&mut h), GRID, "{by:?}");
        assert!(h.ui.selected < h.ui.columns);
        hold(&mut h, by, NavKey::Up, 20);
        assert_eq!(focused(&mut h), fr(text::VIEW_ALL), "{by:?}");
        // The other way: down the grid, not into the pane.
        hold(&mut h, by, NavKey::Down, 20);
        assert_eq!(focused(&mut h), GRID, "{by:?}");
        assert!(h.ui.selected >= h.ui.columns);
    }
}

#[test]
fn a_direction_held_on_a_pad_stays_in_the_grid() {
    use crate::gamepad::{
        GamepadInput, GamepadSettings, PadButton, PadEvent, PadEventKind, PadId, PadMap,
        ScriptedPadSource,
    };
    let event = |kind| PadEvent { id: PadId(1), kind };
    let down = |pressed| {
        event(PadEventKind::Button {
            button: PadButton::DPadDown,
            pressed,
        })
    };
    let mut source = ScriptedPadSource::new();
    source.push_batch(vec![
        event(PadEventKind::Connected {
            name: "Pad".into(),
            guid: String::new(),
            raw: false,
            guessed: false,
        }),
        down(true),
    ]);
    for _ in 0..20 {
        source.push_batch(Vec::new());
    }
    source.push_batch(vec![down(false)]);
    source.push_batch(vec![down(true)]);
    let mut pad = GamepadInput::new(
        source,
        PadMap::default_for(crate::PadStyle::MegaDrive),
        GamepadSettings::default(),
    );
    pad.set_ui_capture(true);

    let mut h = many_games();
    let mut now = std::time::Instant::now();
    let mut turn = |h: &mut Harness| {
        pad.pump_at(now);
        // Longer than the delay of the first repeat: one in each turn.
        now += std::time::Duration::from_secs(1);
        let mut events = Vec::new();
        for (key, modifiers) in take_nav(&mut pad, &mut h.ui) {
            events.extend([true, false].map(|pressed| key_event(key, pressed, modifiers)));
        }
        h.frame(events);
    };
    for _ in 0..22 {
        turn(&mut h);
    }
    assert_eq!(focused(&mut h), GRID);
    let rows = (h.ui.visible.len() - 1) / h.ui.columns;
    assert_eq!(h.ui.selected / h.ui.columns, rows, "the last one");
    turn(&mut h);
    assert_eq!(focused(&mut h), fr(pane_text::PANE_FOLD), "a new press");
}

#[test]
fn an_empty_grid_is_not_crossed_by_a_held_arrow() {
    for by in DEVICES {
        let mut h = empty();
        settled(&mut h);
        press(&mut h, by, NavKey::Up);
        settled(&mut h);
        hold(&mut h, by, NavKey::Down, 20);
        assert_eq!(focused(&mut h), fr(text::EMPTY_ADD_FOLDER), "{by:?}");
        hold(&mut h, by, NavKey::Down, 20);
        assert_eq!(focused(&mut h), fr(pane_text::PANE_FOLD), "{by:?}");
        hold(&mut h, by, NavKey::Up, 20);
        assert_eq!(focused(&mut h), fr(text::EMPTY_ADD_FOLDER), "{by:?}");
    }
}

#[test]
fn a_held_key_folds_the_pane_once() {
    let mut h = harness(false);
    settled(&mut h);
    // Each change of the settings is kept while files are tidied: they can be counted.
    let task = Task::spawn("test", Arc::new(|| {}), |cancel, _| {
        while !cancel.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        exec::Outcome::new(exec::RunKind::Tidy)
    });
    h.ui.tidy.stage = Stage::Running {
        task,
        progress: None,
        undo: false,
    };
    hold(&mut h, By::Keyboard, NavKey::Pane, 5);
    assert_eq!(h.ui.tidy.kept_changes.len(), 1, "V");
    h.key(Key::End);
    press(&mut h, By::Keyboard, NavKey::Down);
    settled(&mut h);
    hold(&mut h, By::Keyboard, NavKey::Activate, 5);
    assert_eq!(h.ui.tidy.kept_changes.len(), 2, "Enter on the button");
}

#[test]
fn the_notice_of_a_controller_is_on_the_way_of_the_arrows() {
    for by in DEVICES {
        let mut h = harness(false);
        h.ui.pad_unrecognized(vec![unknown_pad()]);
        settled(&mut h);
        h.key(Key::End);
        press(&mut h, by, NavKey::Down);
        press(&mut h, by, NavKey::Down);
        assert_eq!(focused(&mut h), fr(text::LEARN_CONFIGURE), "{by:?}");
        press(&mut h, by, NavKey::Right);
        assert_eq!(focused(&mut h), fr(text::PAD_NOTICE_DISMISS), "{by:?}");
        press(&mut h, by, NavKey::Activate);
        assert_eq!(h.ui.pane_signals(), [], "{by:?}");
    }
}

#[test]
fn the_copy_of_an_error_is_on_the_way_of_the_arrows() {
    for by in DEVICES {
        let mut h = harness(false);
        h.ui.db_banner = Some(Message::same("base"));
        h.ui.set_status(Message::same("said"), Level::Error);
        settled(&mut h);
        h.key(Key::End);
        press(&mut h, by, NavKey::Down);
        for _ in 0..2 {
            press(&mut h, by, NavKey::Down);
            let copy = crate::ui::text::COPY.get(Lang::Fr);
            assert_eq!(focused(&mut h), copy, "{by:?}");
        }
        press(&mut h, by, NavKey::Down);
        assert_eq!(focused(&mut h), fr(text::COVERS_ENABLE), "{by:?}");
    }
}

/// Right click on the selected game.
pub(super) fn open_card_menu(h: &mut Harness) {
    settled(h);
    let id = h.ui.selected_game().unwrap().id;
    let card = h.ctx.read_response(egui::Id::unique(("library-card", id)));
    let pos = card.expect("drawn").rect.center();
    h.frame(vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        h.frame(vec![Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    assert!(shows(h, fr(text::COVER_RESET)));
}

#[test]
fn the_menu_of_a_card_has_the_keyboard() {
    for by in DEVICES {
        let mut h = harness(false);
        let last = fr(text::COVER_RESET);
        open_card_menu(&mut h);
        assert_eq!(focused(&mut h), fr(pane_text::INFOS), "{by:?}");
        press(&mut h, by, NavKey::Pane);
        assert!(!h.ui.config.ui.pane_folded, "{by:?}: V");
        press(&mut h, by, NavKey::Down);
        assert_eq!(h.ui.selected, 0, "{by:?}");
        assert_eq!(focused(&mut h), last, "{by:?}");
        // Without focus either, the arrows are not for the grid: egui gives them to the menu.
        let entry = h.ctx.memory(|m| m.focused()).unwrap();
        h.ctx.memory_mut(|m| m.surrender_focus(entry));
        press(&mut h, by, NavKey::Down);
        assert_eq!(h.ui.selected, 0, "{by:?}");
        assert_eq!(focused(&mut h), fr(pane_text::INFOS), "{by:?}");
        press(&mut h, by, NavKey::Down);
        press(&mut h, by, NavKey::Right);
        press(&mut h, by, NavKey::Left);
        assert_eq!(focused(&mut h), last, "{by:?}");
        press(&mut h, by, NavKey::Back);
        assert!(!shows(&mut h, fr(text::COVER_RESET)), "{by:?}: closed");
        assert_eq!(focused(&mut h), GRID, "{by:?}");
        open_card_menu(&mut h);
        press(&mut h, by, NavKey::Down);
        assert_eq!(focused(&mut h), last, "{by:?}");
        h.frame(vec![nav_event(NavKey::Activate, true)]);
        h.frame(vec![nav_event(NavKey::Activate, false)]);
        assert!(!shows(&mut h, fr(text::COVER_RESET)), "{by:?}: chosen");
        assert!(h.ui.dialog.is_none(), "{by:?}: nothing launched");
        assert_eq!(focused(&mut h), GRID, "{by:?}");
    }
}

#[test]
fn the_search_does_not_open_under_a_menu() {
    for (key, modifiers) in [(Key::Slash, Modifiers::NONE), (Key::F, Modifiers::COMMAND)] {
        for card in [true, false] {
            let mut h = harness(false);
            let entry = if card {
                open_card_menu(&mut h);
                text::COVER_RESET
            } else {
                open_computers(&mut h, By::Keyboard);
                text::DESKTOP_BUTTON
            };
            h.frame(vec![key_event(key, true, modifiers)]);
            assert!(shows(&mut h, fr(entry)), "{key:?}");
            let search = egui::Id::unique("library-search");
            assert_ne!(h.ctx.memory(|m| m.focused()), Some(search), "{key:?}");
        }
    }
}

#[test]
fn tab_goes_from_the_grid_to_the_top_bar_and_back_through_the_page() {
    let search = Some(egui::Id::unique("library-search"));
    let mut h = harness(false);
    settled(&mut h);
    h.key(Key::Tab);
    settled(&mut h);
    assert_eq!(h.ctx.memory(|m| m.focused()), search);
    let mut seen = Vec::new();
    for _ in 0..60 {
        h.key(Key::Tab);
        seen.push(focused(&mut h));
        if seen.last().is_some_and(|s| s == GRID) {
            break;
        }
    }
    assert_eq!(seen.last().map(String::as_str), Some(GRID), "{seen:?}");
    let mut wanted = bar_labels(Lang::Fr, SortOrder::Title, false);
    wanted.extend([fr(pane_text::PANE_FOLD), fr(text::COVERS_ENABLE)]);
    for label in wanted {
        let times = seen.iter().filter(|s| *s == label).count();
        assert_eq!(times, 1, "{label}: {seen:?}");
    }
}

#[test]
fn shift_tab_from_the_grid_goes_to_the_systems() {
    let mut h = harness(false);
    settled(&mut h);
    for pressed in [true, false] {
        h.frame(vec![key_event(Key::Tab, pressed, Modifiers::SHIFT)]);
    }
    let last = grid::system_counts(&h.ui.games, systems()).pop().unwrap().0;
    let entry = super::home::system_entry_id(Some(&last));
    settled(&mut h);
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(entry));
}

#[test]
fn shift_tab_from_the_search_goes_to_the_footer() {
    let mut h = harness(false);
    settled(&mut h);
    h.key(Key::Tab);
    let mut seen = Vec::new();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.frame(vec![key_event(Key::Tab, pressed, Modifiers::SHIFT)]);
        }
        settled(&mut h);
        seen.push(focused(&mut h));
    }
    assert_eq!(seen[0], "FR / EN");
    assert!(seen[1].starts_with("Journal"), "{seen:?}");
}

#[test]
fn a_key_of_the_keyboard_is_new_after_a_direction_held_on_the_pad() {
    let mut h = many_games();
    hold(&mut h, By::Pad, NavKey::Down, 20);
    assert_eq!(focused(&mut h), GRID);
    press(&mut h, By::Keyboard, NavKey::Down);
    assert_eq!(focused(&mut h), fr(pane_text::PANE_FOLD));
}

fn card_rect(h: &Harness, pos: usize) -> egui::Rect {
    let id = h.ui.games[h.ui.visible[pos]].id;
    let card = h.ctx.read_response(egui::Id::unique(("library-card", id)));
    card.expect("drawn").rect
}

#[test]
fn a_click_that_closes_the_menu_of_a_card_gives_the_grid_its_keys_back() {
    let columns = {
        let mut h = harness(false);
        settled(&mut h);
        h.ui.columns
    };
    for by in DEVICES {
        // On another card, then beside the last one.
        for on_card in [true, false] {
            let mut h = harness(false);
            h.ui.visible.truncate(columns + 1);
            open_card_menu(&mut h);
            let place = if on_card {
                card_rect(&h, 3).center()
            } else {
                card_rect(&h, columns).right_center() + egui::vec2(200.0, 60.0)
            };
            click_at(&mut h, place);
            assert!(!shows(&mut h, fr(text::COVER_RESET)), "closed");
            assert_eq!(focused(&mut h), GRID, "{by:?}, card: {on_card}");
            assert_eq!(h.ui.selected, if on_card { 3 } else { 0 });
            let favorite = h.ui.selected_game().unwrap().favorite;
            h.key(Key::F);
            assert_ne!(h.ui.selected_game().unwrap().favorite, favorite);
            press(&mut h, by, NavKey::Activate);
            assert!(h.ui.dialog.is_some(), "{by:?}: launched, no core");
        }
    }
}

#[test]
fn a_click_that_closes_the_menu_of_a_card_keeps_its_own_target() {
    let mut h = harness(false);
    open_card_menu(&mut h);
    let search = egui::Id::unique("library-search");
    let place = h.ctx.read_response(search).unwrap().rect.center();
    click_at(&mut h, place);
    settled(&mut h);
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(search));

    // A right click on another card opens its menu, with its first entry.
    let mut h = harness(false);
    open_card_menu(&mut h);
    let first = focused(&mut h);
    let place = card_rect(&h, 3).center();
    h.frame(vec![Event::PointerMoved(place)]);
    for pressed in [true, false] {
        h.frame(vec![Event::PointerButton {
            pos: place,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    assert_eq!(h.ui.selected, 3);
    assert_eq!(focused(&mut h), first);
}

#[test]
fn a_held_enter_opens_the_computers_and_starts_none() {
    let mut h = harness(false);
    settled(&mut h);
    press(&mut h, By::Keyboard, NavKey::Up);
    while focused(&mut h) != fr(text::COMPUTERS_TITLE) {
        press(&mut h, By::Keyboard, NavKey::Right);
    }
    hold(&mut h, By::Keyboard, NavKey::Activate, 5);
    assert!(h.ui.dialog.is_none(), "no machine started");
    assert_eq!(focused(&mut h), fr(text::DESKTOP_BUTTON));
    press(&mut h, By::Keyboard, NavKey::Activate);
    assert!(h.ui.dialog.is_some(), "a new press starts it");
}

// ---- Keys around a game ---------------------------------------------------------------------------------------

/// Enter, as `EguiLayer` and `App` give it to egui: `to_ui` is false while the core has the keyboard.
#[derive(Default)]
struct EnterKey {
    keys: crate::egui_layer::UiKeys,
    /// For the next frame of egui: none is drawn during the game.
    queue: Vec<Event>,
}

impl EnterKey {
    fn is(&mut self, pressed: bool, to_ui: bool) {
        use winit::keyboard::{KeyCode, PhysicalKey};
        let key = PhysicalKey::Code(KeyCode::Enter);
        if to_ui || (!pressed && self.keys.owed(key)) {
            self.keys.sent(key, pressed);
            self.queue
                .push(key_event(Key::Enter, pressed, Modifiers::NONE));
        }
    }

    fn frame(&mut self, h: &mut Harness) {
        h.frame(std::mem::take(&mut self.queue));
    }
}

/// What a launch shows here, without any core.
fn launched(h: &mut Harness) -> bool {
    h.ui.dialog.take().is_some()
}

#[test]
fn the_first_enter_after_a_game_works() {
    for by in DEVICES {
        let mut h = harness(false);
        settled(&mut h);
        let mut enter = EnterKey::default();
        enter.is(true, true);
        enter.frame(&mut h);
        assert!(launched(&mut h));
        h.ui.focus = Some(Focus::Grid);
        // Released in the game, then used there.
        for pressed in [false, true, false] {
            enter.is(pressed, false);
        }
        assert!(enter.queue.len() <= 1, "nothing piles up during the game");
        if matches!(by, By::Pad) {
            enter.frame(&mut h);
            press(&mut h, by, NavKey::Activate);
        } else {
            enter.is(true, true);
            enter.frame(&mut h);
        }
        assert!(launched(&mut h), "{by:?}");
    }
}

#[test]
fn an_enter_still_held_after_a_game_does_not_start_it_again() {
    // Held since the launch, or since « Quitter » in the menu of the game.
    for since_launch in [true, false] {
        let mut h = harness(false);
        settled(&mut h);
        let mut enter = EnterKey::default();
        enter.is(true, true);
        enter.frame(&mut h);
        assert!(launched(&mut h));
        h.ui.focus = Some(Focus::Grid);
        if !since_launch {
            enter.is(false, false);
            // The menu is drawn: egui sees the press.
            enter.is(true, true);
            let raw = RawInput {
                events: std::mem::take(&mut enter.queue),
                ..RawInput::default()
            };
            h.ctx.run_ui(raw, |_| {}).textures_delta.clear();
        }
        for _ in 0..5 {
            enter.is(true, true);
            enter.frame(&mut h);
            assert!(!launched(&mut h), "since the launch: {since_launch}");
        }
        enter.is(false, true);
        h.ui.focus = Some(Focus::Grid);
        enter.frame(&mut h);
        enter.is(true, true);
        enter.frame(&mut h);
        assert!(launched(&mut h), "a new press");
    }
}
