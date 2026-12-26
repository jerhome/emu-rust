//! Tabs of the settings and of the « Cores » page.

use super::*;
use crate::cores_ui::text::NAV_HINT;
use crate::gamepad::NavKey;
use crate::library::host::{egui_key, egui_press};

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
    let ctrl = Modifiers::CTRL;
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
