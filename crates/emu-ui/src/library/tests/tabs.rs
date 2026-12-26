//! Tabs of the settings and of the « Cores » page.

use super::*;
use crate::cores_ui::text as cores_text;
use crate::cores_ui::text::NAV_HINT;
use crate::gamepad::{NavKey, PadId};
use crate::lang::Tr;
use crate::library::custom_launch::CustomDialog;
use crate::library::demo::Demo;
use crate::library::host::{egui_key, egui_press};
use crate::library::pad_settings::LearnPad;
use crate::library::wizard::WizardNav;

#[test]
fn opening_a_tab_shows_its_page_and_the_page_alone_keeps_the_tab() {
    let mut h = harness(true);
    assert_eq!(h.ui.settings.tab, SettingsTab::Games);
    assert_eq!(h.ui.cores.tab, CoresTab::Cores);
    h.ui.open_settings(SettingsTab::Storage);
    assert_eq!(h.ui.page, Page::Settings);
    h.ui.open_cores(CoresTab::Bios);
    assert_eq!(h.ui.page, Page::Cores);
    for page in [Page::Home, Page::Settings, Page::Cores] {
        h.ui.set_page(page);
        h.frame(Vec::new());
        assert_eq!(h.ui.settings.tab, SettingsTab::Storage, "{page:?}");
        assert_eq!(h.ui.cores.tab, CoresTab::Bios, "{page:?}");
    }
}

#[test]
fn the_buttons_of_the_pad_are_the_keys_of_the_keyboard() {
    // Without `command`, which Ctrl also is but on a Mac, egui would take Ctrl+Shift+Tab for Shift+Tab.
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    for (nav, key, modifiers) in [
        (NavKey::PrevTab, Key::Tab, ctrl | Modifiers::SHIFT),
        (NavKey::NextTab, Key::Tab, ctrl),
        (NavKey::Info, Key::I, Modifiers::NONE),
        (NavKey::Pane, Key::V, Modifiers::NONE),
        (NavKey::Activate, Key::Enter, Modifiers::NONE),
    ] {
        assert_eq!(egui_press(nav), (key, modifiers));
        assert_eq!(egui_key(nav), key);
    }
}

#[test]
fn the_help_lines_name_the_new_keys() {
    for l in Lang::ALL {
        for hint in [text::SETTINGS_HINT, NAV_HINT] {
            assert!(hint.get(l).contains("Ctrl+Tab"), "{}", hint.get(l));
        }
        for key in ["I", "V"] {
            let hint = text::HOME_HINT.get(l);
            let named = hint
                .split(" · ")
                .any(|part| part.split([' ', ':']).next() == Some(key));
            assert!(named, "{key}: {hint}");
        }
    }
}

const PAD: PadId = PadId(3);

impl Harness {
    /// Pressed, then released.
    fn tab_press(&mut self, (key, modifiers): (Key, Modifiers)) {
        for pressed in [true, false] {
            self.texts(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
    }

    fn tab_nav(&mut self, nav: NavKey) {
        self.tab_press(egui_press(nav));
    }

    fn tab_click(&mut self, label: &str) {
        self.texts(Vec::new());
        let texts = self.texts(Vec::new());
        let place = texts.iter().find(|(t, _)| t == label);
        let pos = place.expect(label).1.center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.texts(vec![Event::PointerMoved(pos)]);
        self.texts(vec![button(true)]);
        self.texts(vec![button(false)]);
    }

    /// Text and place of what has the focus.
    fn focused_label(&mut self) -> (String, egui::Rect) {
        let texts = self.texts(Vec::new());
        let focused = self.ctx.memory(|m| m.focused()).expect("a focus");
        let rect = self.ctx.read_response(focused).expect("drawn").rect;
        let label = texts.iter().find(|(_, r)| rect.contains(r.center()));
        (label.map_or(String::new(), |(t, _)| t.clone()), rect)
    }

    fn plug_pad(&mut self) {
        self.ui.set_learnable_pads(vec![LearnPad {
            id: PAD,
            guid: "03000000790000001100000000000000".to_owned(),
            name: "USB Gamepad".to_owned(),
        }]);
        self.ui.set_pad_status(true, vec![(0, "Pad".to_owned())]);
    }
}

fn has_line(texts: &str, line: &str) -> bool {
    texts.lines().any(|t| t == line)
}

/// Each tab shows its sections, not those of the others, and `everywhere` is on all of them.
#[track_caller]
fn sections<T: std::fmt::Debug>(
    h: &mut Harness,
    tabs: &[(T, &[Tr])],
    everywhere: &[Tr],
    open: impl Fn(&mut LibraryUi, &T),
) {
    for l in Lang::ALL {
        h.ui.config.ui.language = Some(l);
        for (i, (tab, _)) in tabs.iter().enumerate() {
            open(&mut h.ui, tab);
            let texts = h.read();
            for (j, (_, marks)) in tabs.iter().enumerate() {
                for mark in *marks {
                    let mark = mark.get(l);
                    assert_eq!(has_line(&texts, mark), i == j, "{tab:?}: {mark}\n{texts}");
                }
            }
            for text in everywhere {
                assert!(has_line(&texts, text.get(l)), "{tab:?}: {}", text.get(l));
            }
        }
    }
}

#[test]
fn each_tab_of_the_settings_shows_its_sections_only() {
    use SettingsTab as S;
    let mut h = harness(true);
    let tabs: [(S, &[Tr]); 7] = [
        (S::Games, &[text::ROOTS, text::DAT_TITLE]),
        (S::Covers, &[text::COVERS_DOWNLOAD, text::CREDENTIALS_TITLE]),
        (S::Pads, &[text::LEARN_TITLE, text::PAD_REMAP_TITLE]),
        (S::Computers, &[text::DEFAULT_INPUT_MODE]),
        (
            S::Storage,
            &[
                text::ARCHIVE_CACHE_SECTION,
                text::DISCS_CLEAR,
                text::DOS_CACHE_SECTION,
            ],
        ),
        (S::Custom, &[text::CUSTOM_OPEN_FOLDER]),
        (S::App, &[text::SHOW_TERMINAL]),
    ];
    let mut everywhere: Vec<Tr> = tabs.iter().map(|(t, _)| t.label()).collect();
    everywhere.extend([text::SAVE, text::SETTINGS_HINT]);
    sections(&mut h, &tabs, &everywhere, |ui, tab| ui.open_settings(*tab));
}

#[test]
fn each_tab_of_the_cores_shows_its_part_only() {
    use CoresTab as C;
    let mut h = harness(true);
    if h.ui.cores.manager().is_none() {
        return;
    }
    // A system with one core: shown in its tab only.
    let system = Tr::same("Super Nintendo :");
    let tabs: [(C, &[Tr]); 3] = [
        (C::Cores, &[cores_text::SCOPE_RELEASE]),
        (C::PerSystem, &[]),
        (C::Bios, &[cores_text::BIOS_SECTION]),
    ];
    let everywhere = [
        C::Cores.label(),
        C::PerSystem.label(),
        C::Bios.label(),
        cores_text::REFRESH,
        NAV_HINT,
    ];
    sections(&mut h, &tabs, &everywhere, |ui, tab| ui.open_cores(*tab));
    h.ui.config.ui.language = Some(Lang::Fr);
    for tab in C::ALL {
        h.ui.open_cores(tab);
        let shown = has_line(&h.read(), system.get(Lang::Fr));
        assert_eq!(shown, tab == C::PerSystem, "{tab:?}");
    }
}

#[test]
fn the_keys_go_round_the_tabs_and_the_focus_follows() {
    let l = Lang::Fr;
    let mut h = harness(true);
    h.ui.open_settings(SettingsTab::Games);
    h.texts(Vec::new());
    let all = SettingsTab::ALL;
    for i in 1..=all.len() {
        h.tab_nav(NavKey::NextTab);
        let tab = all[i % all.len()];
        assert_eq!(h.ui.settings.tab, tab);
        assert_eq!(h.focused_label().0, tab.label().get(l));
    }
    for i in (0..all.len()).rev() {
        h.tab_nav(NavKey::PrevTab);
        assert_eq!(h.ui.settings.tab, all[i]);
        assert_eq!(h.focused_label().0, all[i].label().get(l));
    }
    if h.ui.cores.manager().is_none() {
        return;
    }
    h.ui.open_cores(CoresTab::Cores);
    for tab in [CoresTab::PerSystem, CoresTab::Bios, CoresTab::Cores] {
        h.tab_nav(NavKey::NextTab);
        assert_eq!(h.ui.cores.tab, tab);
        assert_eq!(h.focused_label().0, tab.label().get(l));
    }
    h.tab_nav(NavKey::PrevTab);
    assert_eq!(h.ui.cores.tab, CoresTab::Bios);
}

/// From any widget of the page, here the last one of a tab.
#[test]
fn the_keys_change_tab_from_the_content() {
    let mut h = harness(true);
    h.ui.open_settings(SettingsTab::App);
    h.focus(crate::library::wizard::RELAUNCH.get(Lang::Fr), &[Key::Tab]);
    h.tab_nav(NavKey::PrevTab);
    assert_eq!(h.ui.settings.tab, SettingsTab::Custom);
    let label = SettingsTab::Custom.label().get(Lang::Fr);
    assert_eq!(h.focused_label().0, label);
}

/// The keyboard of a Mac: egui also takes these keys for Shift+Tab, and moves the focus one frame later.
#[test]
fn the_focus_goes_to_the_tab_from_a_button_above_on_a_mac_too() {
    let mut h = harness(true);
    let mac = (Key::Tab, Modifiers::CTRL | Modifiers::SHIFT);
    h.ui.open_settings(SettingsTab::Covers);
    h.focus(text::JOURNAL_LINK.get(Lang::Fr), &[Key::Tab]);
    h.tab_press(mac);
    assert_eq!(h.ui.settings.tab, SettingsTab::Games);
    let label = SettingsTab::Games.label().get(Lang::Fr);
    assert_eq!(h.focused_label().0, label);
    // In a text field, nothing moves.
    h.tab_click(text::ROOT_HINT.get(Lang::Fr));
    for _ in 0..2 {
        h.tab_press(mac);
        assert!(h.ctx.text_edit_focused());
        assert_eq!(h.ui.settings.tab, SettingsTab::Games);
    }
}

#[test]
fn the_row_of_tabs_is_one_stop_with_arrows() {
    let l = Lang::Fr;
    let mut h = harness(true);
    let all = SettingsTab::ALL;
    h.ui.open_settings(all[0]);
    h.focus(all[0].label().get(l), &[Key::Tab]);
    h.tab_nav(NavKey::Left);
    assert_eq!(h.ui.settings.tab, all[0], "the first one");
    for (i, tab) in all.into_iter().enumerate() {
        let label = tab.label().get(l);
        let (focused, row) = h.focused_label();
        assert_eq!((h.ui.settings.tab, focused.as_str()), (tab, label));
        for into in [egui_press(NavKey::Down), (Key::Tab, Modifiers::NONE)] {
            h.tab_press(into);
            let (inside, rect) = h.focused_label();
            assert!(rect.top() > row.bottom(), "{label}: {inside}");
            assert!(rect.top() < 400.0, "{label}, first widget: {inside}");
            h.tab_press((Key::Tab, Modifiers::SHIFT));
            assert_eq!(h.focused_label().0, label);
        }
        h.tab_nav(NavKey::Up);
        let journal = text::JOURNAL_LINK.get(l);
        assert_eq!(h.focused_label().0, journal, "{label}");
        h.tab_press((Key::Tab, Modifiers::NONE));
        assert_eq!(h.focused_label().0, label, "one stop");
        h.tab_nav(NavKey::Right);
        let next = all[(i + 1).min(all.len() - 1)];
        assert_eq!(h.ui.settings.tab, next, "never past the end");
    }
}

/// An arrow in the very frame after the focus came: egui does not know yet that the row keeps the arrows.
#[test]
fn arrows_in_a_row_do_not_leave_the_tabs() {
    let mut h = harness(true);
    h.ui.open_settings(SettingsTab::Games);
    h.focus(text::TAB_GAMES.get(Lang::Fr), &[Key::Tab]);
    let right = || Event::Key {
        key: Key::ArrowRight,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    for tab in &SettingsTab::ALL[1..] {
        h.texts(vec![right()]);
        assert_eq!(h.ui.settings.tab, *tab);
    }
}

#[test]
fn a_click_changes_tab_and_gives_it_the_focus() {
    let mut h = harness(true);
    h.ui.open_settings(SettingsTab::Games);
    h.tab_click(text::TAB_STORAGE.get(Lang::Fr));
    assert_eq!(h.ui.settings.tab, SettingsTab::Storage);
    let label = text::TAB_STORAGE.get(Lang::Fr);
    assert_eq!(h.focused_label().0, label);
}

/// Neither tab key does anything: `why`.
#[track_caller]
fn inert(h: &mut Harness, why: &str) {
    let before = (h.ui.settings.tab, h.ui.cores.tab);
    for nav in [NavKey::NextTab, NavKey::PrevTab, NavKey::PrevTab] {
        h.tab_nav(nav);
        assert_eq!((h.ui.settings.tab, h.ui.cores.tab), before, "{why}");
    }
}

#[test]
fn the_tab_keys_are_inert_while_something_else_has_the_keyboard() {
    let l = Lang::Fr;
    let mut h = harness(true);
    h.ui.open_settings(SettingsTab::Games);
    h.tab_click(text::ROOT_HINT.get(l));
    assert!(h.ctx.text_edit_focused());
    inert(&mut h, "text field");

    let folder = h._tmp.path().to_owned();
    h.ui.cores.import.force_builtin_browser(folder);
    for page in [Page::Settings, Page::Cores] {
        h.ui.set_page(page);
        h.ui.open_dialog(Dialog::Notice(Message::same("notice")));
        h.texts(Vec::new());
        inert(&mut h, "window");
        h.ui.dialog = None;
        h.ui.cores.import.start(None);
        h.texts(Vec::new());
        assert!(h.ui.cores.import.is_active());
        inert(&mut h, "import of a BIOS");
        h.tab_press((Key::Escape, Modifiers::NONE));
        assert!(!h.ui.cores.import.is_active());
    }

    h.ui.open_settings(SettingsTab::Pads);
    h.focus(text::PAD_REMAP_TITLE.get(l), &[Key::Tab]);
    h.tab_nav(NavKey::Activate);
    h.focus("Mega Drive", &[Key::Tab]);
    h.tab_nav(NavKey::Activate);
    assert!(egui::Popup::is_any_open(&h.ctx));
    inert(&mut h, "open list");
    h.tab_press((Key::Escape, Modifiers::NONE));
}

#[test]
fn the_tabs_are_off_while_a_controller_is_learned() {
    let l = Lang::Fr;
    let mut h = harness(true);
    h.plug_pad();
    h.ui.open_settings(SettingsTab::Games);
    h.texts(Vec::new());
    assert!(h.ui.open_pad_learning(PAD));
    h.texts(Vec::new());
    assert_eq!(h.ui.settings.tab, SettingsTab::Pads, "from the settings");
    inert(&mut h, "learning");
    h.tab_click(text::TAB_GAMES.get(l));
    assert_eq!(h.ui.settings.tab, SettingsTab::Pads, "the mouse neither");
    h.tab_nav(NavKey::Back);
    assert!(h.ui.pad_learn_target().is_none());
    assert_eq!(h.ui.page, Page::Settings);

    h.focus(text::PAD_REMAP_TITLE.get(l), &[Key::Tab]);
    h.tab_nav(NavKey::Activate);
    h.focus(text::PAD_REMAP_CHANGE.get(l), &[Key::Tab]);
    h.tab_nav(NavKey::Activate);
    assert!(h.ui.pad_wants_learning());
    inert(&mut h, "a button is waited for");
    h.tab_nav(NavKey::Back);
    h.tab_nav(NavKey::NextTab);
    assert_eq!(h.ui.settings.tab, SettingsTab::Computers, "over");
}

#[test]
fn a_change_made_in_one_tab_is_saved_from_another() {
    let l = Lang::Fr;
    let mut h = harness(false);
    let folder = h._tmp.path().join("my games");
    std::fs::create_dir(&folder).unwrap();
    h.ui.open_settings(SettingsTab::Games);
    h.tab_click(text::ROOT_HINT.get(l));
    h.texts(vec![Event::Text(folder.to_str().unwrap().to_owned())]);
    h.tab_press((Key::Enter, Modifiers::NONE));
    assert_eq!(h.ui.config.library.roots, std::slice::from_ref(&folder));
    h.tab_nav(NavKey::NextTab);
    assert_eq!(h.ui.settings.tab, SettingsTab::Covers);
    assert!(h.ui.settings.dirty, "not lost, not written yet");
    h.focus(text::SAVE.get(l), &[Key::Tab]);
    h.tab_nav(NavKey::Activate);
    let saved = Config::load(&h.ui.dirs.config_file).unwrap();
    assert_eq!(saved.library.roots, [folder]);
}

#[test]
fn a_password_being_typed_is_found_again_and_escape_drops_it_in_its_tab_only() {
    let l = Lang::Fr;
    let mut h = harness(true);
    h.ui.open_settings(SettingsTab::Covers);
    h.tab_click(text::SECRET_EDIT.get(l));
    h.texts(Vec::new());
    h.texts(vec![Event::Text("hunter2".to_owned())]);
    assert_eq!(h.ui.settings.secret_buf, "hunter2");
    inert(&mut h, "typing");
    h.tab_press((Key::Tab, Modifiers::NONE));
    h.tab_nav(NavKey::NextTab);
    assert_eq!(h.ui.settings.tab, SettingsTab::Pads);
    assert!(!has_line(&h.read(), text::SECRET_OK.get(l)));
    h.tab_nav(NavKey::PrevTab);
    assert!(has_line(&h.read(), text::SECRET_OK.get(l)), "still open");
    assert_eq!(h.ui.settings.secret_buf, "hunter2");

    h.tab_nav(NavKey::Back);
    assert_eq!(h.ui.page, Page::Settings, "only the input is dropped");
    assert!(h.ui.settings.editing.is_none());

    h.ui.settings.editing = Some(SecretField::IgdbSecret);
    h.ui.settings.secret_buf = "hunter2".to_owned();
    h.tab_nav(NavKey::NextTab);
    h.tab_nav(NavKey::Back);
    assert_eq!(h.ui.page, Page::Home, "nothing to drop here");
    assert!(h.ui.settings.secret_buf.is_empty(), "wiped when leaving");
}

#[test]
fn the_last_tabs_are_found_again_after_a_game() {
    let mut h = harness(true);
    h.ui.open_settings(SettingsTab::Games);
    h.tab_nav(NavKey::PrevTab);
    h.ui.set_page(Page::Cores);
    if h.ui.cores.manager().is_some() {
        h.tab_nav(NavKey::NextTab);
        assert_eq!(h.ui.cores.tab, CoresTab::PerSystem);
    }
    let cores = h.ui.cores.tab;
    let config = h.ui.config.clone();
    h.ui.game_over(Some(config), None);
    h.ui.set_page(Page::Settings);
    h.texts(Vec::new());
    assert_eq!(
        (h.ui.settings.tab, h.ui.cores.tab),
        (SettingsTab::App, cores)
    );
}

#[test]
fn each_link_opens_its_tab() {
    let l = Lang::Fr;
    let other = |h: &mut Harness| {
        h.ui.settings.tab = SettingsTab::Storage;
        h.ui.cores.tab = CoresTab::Bios;
    };
    let mut h = harness(true);
    h.plug_pad();
    other(&mut h);
    assert!(h.ui.open_pad_learning(PAD));
    assert_eq!(h.ui.page, Page::Settings);
    assert_eq!(h.ui.settings.tab, SettingsTab::Pads, "from the library");

    let mut h = harness(true);
    if h.ui.cores.manager().is_some() {
        other(&mut h);
        h.ui.open_wizard();
        h.ui.wizard_nav(WizardNav::Forward);
        h.ui.wizard_nav(WizardNav::Forward);
        let label = crate::library::wizard::text::CORES_OPEN_PAGE.get(l);
        h.focus(label, &[Key::Tab]);
        h.tab_nav(NavKey::Activate);
        assert_eq!(h.ui.page, Page::Cores);
        assert_eq!(h.ui.cores.tab, CoresTab::Cores, "wizard");
    }

    let mut h = harness(true);
    other(&mut h);
    h.ui.open_dialog(Dialog::Custom(CustomDialog::Crash {
        text: Message::same("stopped"),
        untested: true,
    }));
    h.texts(Vec::new());
    h.focus(text::CUSTOM_CHANGE_CORE.get(l), &[Key::Tab]);
    h.tab_nav(NavKey::Activate);
    assert_eq!(h.ui.page, Page::Cores);
    assert_eq!(h.ui.cores.tab, CoresTab::PerSystem, "« Changer de core »");
    let (status, _) = h.ui.status.as_ref().unwrap();
    assert!(status.contains("« Core par système »"), "{status}");

    for demo in [Demo::Add, Demo::Sheet] {
        let mut h = harness(true);
        other(&mut h);
        h.ui.open_custom_demo(demo);
        assert_eq!(h.ui.cores.tab, CoresTab::Cores, "{demo:?}");
        assert!(h.ui.cores.add_open());
    }
    let mut h = harness(true);
    other(&mut h);
    h.ui.open_custom_demo(Demo::Settings);
    assert_eq!(h.ui.settings.tab, SettingsTab::Custom);

    let mut h = harness(true);
    other(&mut h);
    h.ui.set_page(Page::Settings);
    h.focus(text::CORES_LINK.get(l), &[Key::Tab]);
    h.tab_nav(NavKey::Activate);
    assert_eq!(h.ui.page, Page::Cores);
    assert_eq!(h.ui.cores.tab, CoresTab::Bios, "the others: the last tab");
}

#[test]
fn the_texts_name_the_tab_of_the_controllers() {
    use crate::library::wizard::text as wizard;
    for (l, path) in [
        (Lang::Fr, "Réglages > Manettes"),
        (Lang::En, "Settings > Controllers"),
    ] {
        let notice = crate::ui::text::gamepad_unrecognized("Pad");
        for text in [
            notice.shown(l).to_owned(),
            wizard::pad_disabled(l),
            wizard::pad_none(l),
        ] {
            let after = text.split(path).nth(1).unwrap_or_else(|| panic!("{text}"));
            assert!(after.starts_with(['.', ' ']), "{text}");
        }
    }
}

/// A text that sends the player to the settings or the cores names the tab.
#[test]
fn the_texts_that_send_to_a_page_name_the_tab() {
    use crate::ui::text as common;
    for l in Lang::ALL {
        let page = |fr, en| Tr::new(fr, en).get(l);
        let settings = page("Réglages", "Settings");
        let games = format!("{settings} › {}", SettingsTab::Games.label().get(l));
        let covers = format!("{settings} › {}", SettingsTab::Covers.label().get(l));
        let storage = format!("{settings} › {}", SettingsTab::Storage.label().get(l));
        let bios = page(
            "onglet BIOS de l'écran Cores",
            "BIOS tab of the Cores screen",
        );
        let archive = || emu_runtime::RuntimeError::CacheTooSmall {
            archive: "a.7z".to_owned(),
            needed: 2,
            limit: 1,
        };
        for (shown, path) in [
            (text::NO_DAT.get(l).to_owned(), &games),
            (text::scan_failed(l, "e"), &games),
            (text::dat_failed(l, "e"), &games),
            (text::empty_hint(l, std::path::Path::new("roms")), &games),
            (text::covers_offline(l), &covers),
            (text::disc_over_limit(l, 2, 1), &storage),
            (
                common::copies_over_limit(2, 1).shown(l).to_owned(),
                &storage,
            ),
            (
                common::extraction_error(&archive())
                    .unwrap()
                    .shown(l)
                    .to_owned(),
                &storage,
            ),
            (
                common::DOS_SOUNDFONT_HINT.get(l).to_owned(),
                &bios.to_owned(),
            ),
        ] {
            assert!(shown.contains(path.as_str()), "{path}: {shown}");
        }
        let wizard = crate::library::wizard::text::roms_found(l, 0, 0);
        let tab = SettingsTab::Games.label().get(l);
        assert!(wizard.contains(&format!("{settings} > {tab}")), "{wizard}");
    }
}

/// The pane puts them in the way of its arrows.
#[test]
fn the_notice_of_a_controller_gives_its_buttons() {
    let mut h = harness(true);
    let buttons = |ui: &mut LibraryUi| {
        let mut count = None;
        let mut out = h.ctx.run_ui(egui::RawInput::default(), |root| {
            let found = ui.pad_notice_line(root, false);
            assert!(
                found
                    .windows(2)
                    .all(|w| w[0].rect.right() < w[1].rect.left())
            );
            count = Some(
                found
                    .iter()
                    .map(egui::Response::enabled)
                    .collect::<Vec<_>>(),
            );
        });
        out.textures_delta.clear();
        count.unwrap()
    };
    assert!(buttons(&mut h.ui).is_empty(), "no notice");
    h.ui.pad_unrecognized(vec![crate::gamepad::UnrecognizedPad {
        id: PAD,
        guid: "03000000790000001100000000000000".to_owned(),
        name: "USB Gamepad".to_owned(),
    }]);
    assert_eq!(
        buttons(&mut h.ui),
        [false, true],
        "« Configurer », « Ignorer »"
    );
}

#[test]
fn leaving_the_settings_ends_the_learning_of_a_controller() {
    let mut h = harness(true);
    h.plug_pad();
    assert!(h.ui.open_pad_learning(PAD));
    h.focus(text::CORES_LINK.get(Lang::Fr), &[Key::Tab]);
    h.tab_nav(NavKey::Activate);
    assert_eq!(h.ui.page, Page::Cores);
    assert!(h.ui.pad_learn_target().is_none());
    h.ui.open_settings(SettingsTab::Games);
    h.texts(Vec::new());
    h.tab_nav(NavKey::NextTab);
    assert_eq!(h.ui.settings.tab, SettingsTab::Covers, "the tabs work");
}

#[test]
fn save_takes_the_password_being_typed_and_an_empty_one_removes_nothing() {
    let l = Lang::Fr;
    let mut h = harness(false);
    h.ui.config.covers.download = false;
    let saved = |h: &Harness| {
        let config = Config::load(&h.ui.dirs.config_file).unwrap();
        config.credentials.screenscraper.unwrap().dev_password
    };
    h.ui.open_settings(SettingsTab::Covers);
    h.tab_click(text::SECRET_EDIT.get(l));
    h.texts(Vec::new());
    h.texts(vec![Event::Text("hunter2-typed".to_owned())]);
    h.tab_click(text::TAB_STORAGE.get(l));
    assert_eq!(h.ui.settings.tab, SettingsTab::Storage);
    h.tab_click(text::SAVE.get(l));
    assert!(saved(&h) == Secret::new("hunter2-typed"));
    assert!(h.ui.settings.secret_buf.is_empty(), "no copy is kept");
    assert!(h.ui.settings.editing.is_none());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let meta = std::fs::metadata(&h.ui.dirs.config_file).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    }
    h.tab_click(SettingsTab::Covers.label().get(l));
    let texts = h.read();
    assert!(!texts.contains("hunter2"), "{texts}");

    h.tab_click(text::SECRET_EDIT.get(l));
    h.tab_click(text::SAVE.get(l));
    assert!(saved(&h) == Secret::new("hunter2-typed"), "nothing typed");
}

/// Without a focus, a pad with neither L1 nor R1 would be stuck; the mouse keeps none.
#[test]
fn a_click_beside_a_field_does_not_send_the_focus_to_the_tab() {
    let mut h = harness(true);
    h.ui.open_settings(SettingsTab::Games);
    h.tab_click(text::ROOT_HINT.get(Lang::Fr));
    assert!(h.ctx.text_edit_focused());
    h.tab_click(text::SETTINGS_TITLE.get(Lang::Fr));
    h.texts(Vec::new());
    h.texts(Vec::new());
    assert!(h.ctx.memory(|m| m.focused()).is_none());
}

#[test]
fn the_games_kept_by_a_switch_are_forgotten_from_a_named_tab() {
    for l in Lang::ALL {
        let shown = crate::library::tidy::text::switch_frozen(l, 2, "NES");
        let page = Tr::new("Réglages", "Settings").get(l);
        let path = format!("({page} › {})", SettingsTab::Custom.label().get(l));
        assert!(shown.contains(&path), "{shown}");
    }
}
