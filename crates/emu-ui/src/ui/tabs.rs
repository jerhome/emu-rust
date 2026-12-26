//! Tabs of the settings and of the « Cores » page (8.3): which ones exist, and the row that shows them.

use egui::{Button, Ui};

use crate::cores_ui::text as cores_text;
use crate::lang::{self, Tr};
use crate::library::text as library_text;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Games,
    Covers,
    Pads,
    Computers,
    Storage,
    Custom,
    App,
}

impl SettingsTab {
    /// Name of the tab after `--screen library-settings=`.
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "games" => Self::Games,
            "covers" => Self::Covers,
            "pads" => Self::Pads,
            "computers" => Self::Computers,
            "storage" => Self::Storage,
            "custom" => Self::Custom,
            "app" => Self::App,
            _ => return None,
        })
    }

    #[cfg_attr(not(test), expect(dead_code, reason = "drawn with the tabs (#30)"))]
    pub(crate) fn label(self) -> Tr {
        match self {
            Self::Games => library_text::TAB_GAMES,
            Self::Covers => library_text::COVERS_TITLE,
            Self::Pads => library_text::TAB_PADS,
            Self::Computers => library_text::COMPUTERS_TITLE,
            Self::Storage => library_text::TAB_STORAGE,
            Self::Custom => library_text::CUSTOM_SYSTEMS_TITLE,
            Self::App => library_text::APP_TITLE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoresTab {
    #[default]
    Cores,
    PerSystem,
    Bios,
}

impl CoresTab {
    /// Name of the tab after `--screen cores=`.
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "cores" => Self::Cores,
            "per-system" => Self::PerSystem,
            "bios" => Self::Bios,
            _ => return None,
        })
    }

    #[cfg_attr(not(test), expect(dead_code, reason = "drawn with the tabs (#30)"))]
    pub(crate) fn label(self) -> Tr {
        match self {
            Self::Cores => cores_text::TITLE,
            Self::PerSystem => cores_text::CORE_CHOICE_TITLE,
            Self::Bios => cores_text::TAB_BIOS,
        }
    }
}

#[cfg_attr(not(test), expect(dead_code, reason = "drawn with the tabs (#30)"))]
pub(crate) struct Tab<T> {
    pub id: T,
    pub label: Tr,
    /// How many things wait for an action in this tab.
    pub signal: usize,
}

/// The tab to show from now on. `enabled: false`: drawn, but neither mouse nor keys act.
#[cfg_attr(not(test), expect(dead_code, reason = "drawn with the tabs (#30)"))]
pub(crate) fn bar<T: Copy + PartialEq>(
    ui: &mut Ui,
    salt: &str,
    tabs: &[Tab<T>],
    current: T,
    enabled: bool,
) -> Option<T> {
    let l = lang::of(ui.ctx());
    let mut picked = None;
    ui.push_id(salt, |ui| {
        ui.horizontal_wrapped(|ui| {
            for tab in tabs {
                let label = signal_label(tab.label.get(l), tab.signal);
                let button = Button::selectable(tab.id == current, label);
                if ui.add_enabled(enabled, button).clicked() && tab.id != current {
                    picked = Some(tab.id);
                }
            }
        });
    });
    picked
}

/// « BIOS ⚠ 2 »; the label alone for 0.
pub(crate) fn signal_label(label: &str, n: usize) -> String {
    match n {
        0 => label.to_owned(),
        n => format!("{label} ⚠ {n}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Lang;
    use egui::{Event, PointerButton, Pos2, RawInput, Rect, vec2};

    #[test]
    fn the_signal_follows_the_label() {
        assert_eq!(signal_label("BIOS", 2), "BIOS ⚠ 2");
        assert_eq!(signal_label("BIOS", 0), "BIOS");
    }

    #[test]
    fn each_tab_has_its_two_labels() {
        use SettingsTab as S;
        for (label, fr, en) in [
            (S::Games.label(), "Jeux", "Games"),
            (S::Covers.label(), "Jaquettes", "Covers"),
            (S::Pads.label(), "Manettes", "Controllers"),
            (S::Computers.label(), "Ordinateurs", "Computers"),
            (S::Storage.label(), "Stockage", "Storage"),
            (S::Custom.label(), "Systèmes non testés", "Custom systems"),
            (S::App.label(), "Application", "Application"),
            (CoresTab::Cores.label(), "Cores", "Cores"),
            (CoresTab::Bios.label(), "BIOS", "BIOS"),
        ] {
            assert_eq!([label.get(Lang::Fr), label.get(Lang::En)], [fr, en]);
        }
        assert_eq!(CoresTab::PerSystem.label(), cores_text::CORE_CHOICE_TITLE);
    }

    /// What `bar` answers to a click in the middle of the tab `label`.
    fn click(label: &str, enabled: bool) -> Option<CoresTab> {
        let ctx = egui::Context::default();
        let tabs = [CoresTab::Cores, CoresTab::Bios].map(|id| Tab {
            id,
            label: id.label(),
            signal: 0,
        });
        let frame = |events: Vec<Event>| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 100.0))),
                events,
                ..RawInput::default()
            };
            let mut picked = None;
            let mut out = ctx.run_ui(raw, |ui| {
                picked = bar(ui, "test", &tabs, CoresTab::Cores, enabled);
            });
            out.textures_delta.clear();
            let place = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            });
            (picked, place)
        };
        frame(Vec::new());
        let pos = frame(Vec::new()).1.expect("drawn");
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(pos)]);
        let pressed = frame(vec![button(true)]).0;
        pressed.or(frame(vec![button(false)]).0)
    }

    #[test]
    fn a_click_picks_another_tab_unless_the_row_is_disabled() {
        assert_eq!(click("BIOS", true), Some(CoresTab::Bios));
        assert_eq!(click("Cores", true), None, "already shown");
        assert_eq!(click("BIOS", false), None);
    }
}
