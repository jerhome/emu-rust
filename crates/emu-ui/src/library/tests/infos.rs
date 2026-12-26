//! « Infos » window of the selected game.

use super::*;

#[test]
fn the_window_names_the_game_and_gives_the_grid_back() {
    let mut h = harness(true);
    h.frame(Vec::new());
    let title = h.selected_title();
    for close in [Key::Enter, Key::Escape] {
        h.ui.open_infos();
        assert!(matches!(h.ui.dialog, Some(Dialog::Infos(_))));
        assert!(h.read().contains(&title));
        h.key(close);
        assert!(h.ui.dialog.is_none(), "{close:?}");
        h.frame(Vec::new());
        assert_eq!(h.selected_title(), title);
        let grid = egui::Id::unique("library-grid-focus");
        assert_eq!(h.ctx.memory(|m| m.focused()), Some(grid));
    }
}

#[test]
fn nothing_opens_without_a_game() {
    let mut h = harness(true);
    h.ui.games.clear();
    h.ui.refilter(None);
    h.ui.open_infos();
    assert!(h.ui.dialog.is_none());
}
