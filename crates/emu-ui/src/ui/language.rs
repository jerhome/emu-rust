//! Choice of the language of the interface, the same row in the wizard and in the settings.

use egui::Ui;

use crate::lang::{Lang, Tr};

/// In both languages at once: whoever cannot read the interface must find it.
pub(crate) const LABEL: Tr = Tr::same("Langue / Language");

/// One button per language, focusable; `Some` when the other one is chosen.
pub(crate) fn picker(ui: &mut Ui, current: Lang) -> Option<Lang> {
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.label(LABEL.get(current));
        for lang in Lang::ALL {
            let clicked = ui.selectable_label(lang == current, lang.name()).clicked();
            if clicked && lang != current {
                chosen = Some(lang);
            }
        }
    });
    chosen
}
