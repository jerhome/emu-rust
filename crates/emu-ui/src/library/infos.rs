//! « Infos » window of the selected game (8.3).

use egui::Key;

use super::{Dialog, Focus, LibraryUi, text};
use crate::lang;

pub(super) struct Infos {
    title: String,
}

impl LibraryUi {
    /// Does nothing without a selected game.
    pub(super) fn open_infos(&mut self) {
        if let Some(game) = self.selected_game() {
            let title = text::game_title(&game.title);
            self.open_dialog(Dialog::Infos(Box::new(Infos { title })));
        }
    }

    pub(super) fn infos_dialog(&mut self, ctx: &egui::Context) {
        let Some(Dialog::Infos(infos)) = &self.dialog else {
            return;
        };
        let l = lang::of(ctx);
        let focus = std::mem::take(&mut self.focus_dialog);
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        egui::Modal::new(egui::Id::unique("library-infos")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.heading(&infos.title);
            ui.add_space(8.0);
            let button = ui.button(crate::help::text::CLOSE.get(l));
            if focus {
                button.request_focus();
            }
            close |= button.clicked();
        });
        if close {
            self.dialog = None;
            self.focus = Some(Focus::Grid);
        }
    }
}
