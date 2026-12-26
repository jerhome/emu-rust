//! The library page: top bar, grid, bottom pane.

use super::*;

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
