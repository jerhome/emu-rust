//! Tabs of the settings and of the « Cores » page (8.3): which ones exist, and the row that shows them.

use egui::{Button, Context, EventFilter, FocusDirection, Id, Key, Modifiers, Popup, Sense, Ui};

use crate::cores_ui::text as cores_text;
use crate::lang::{self, Tr};
use crate::library::text as library_text;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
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
    /// In the order of the row.
    pub(crate) const ALL: [Self; 7] = [
        Self::Games,
        Self::Covers,
        Self::Pads,
        Self::Computers,
        Self::Storage,
        Self::Custom,
        Self::App,
    ];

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CoresTab {
    #[default]
    Cores,
    PerSystem,
    Bios,
}

impl CoresTab {
    /// In the order of the row.
    pub(crate) const ALL: [Self; 3] = [Self::Cores, Self::PerSystem, Self::Bios];

    /// Name of the tab after `--screen cores=`.
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "cores" => Self::Cores,
            "per-system" => Self::PerSystem,
            "bios" => Self::Bios,
            _ => return None,
        })
    }

    pub(crate) fn label(self) -> Tr {
        match self {
            Self::Cores => cores_text::TITLE,
            Self::PerSystem => cores_text::CORE_CHOICE_TITLE,
            Self::Bios => cores_text::TAB_BIOS,
        }
    }
}

pub(crate) struct Tab<T> {
    pub id: T,
    pub label: Tr,
    /// How many things wait for an action in this tab.
    pub signal: usize,
}

/// The tab to show from now on. `enabled: false`: drawn, but neither mouse nor keys act.
///
/// One stop of Tab, the active tab: left and right change tab, down enters the content (what is drawn next), up goes
/// back to what was drawn before. Ctrl+Tab and Ctrl+Shift+Tab work from the whole page.
pub(crate) fn bar<T: Copy + PartialEq>(
    ui: &mut Ui,
    salt: &str,
    tabs: &[Tab<T>],
    current: T,
    enabled: bool,
) -> Option<T> {
    let ctx = ui.ctx().clone();
    let l = lang::of(&ctx);
    let at = tabs.iter().position(|t| t.id == current)?;
    // The id of the active tab in the last frame: the keys are read before the row is drawn.
    let known = Id::unique(("tabs", salt));
    let wanted = if enabled {
        wanted_by_keys(&ctx, known, at, tabs.len())
    } else {
        None
    };
    let active = wanted.unwrap_or(at);
    // On a Mac, Ctrl+Shift+Tab from a button above also moved the focus, which egui carries out one frame later.
    let again = known.with("again");
    let claimed = ctx.data_mut(|d| d.remove_temp::<()>(again)).is_some();
    if wanted.is_some() {
        ctx.data_mut(|d| d.insert_temp(again, ()));
        ctx.request_repaint();
    }
    let orphan = enabled && lost_focus(&ctx, known.with("focused"));
    let mut clicked = None;
    ui.push_id(salt, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (i, tab) in tabs.iter().enumerate() {
                let label = signal_label(tab.label.get(l), tab.signal);
                // Only the active tab takes the focus.
                let sense = if i == active {
                    Sense::click()
                } else {
                    Sense::CLICK
                };
                let button = Button::selectable(i == active, label).sense(sense);
                let tab = ui.add_enabled(enabled, button);
                if tab.clicked() && i != active {
                    clicked = Some(i);
                    // This frame still shows the other one as active.
                    ctx.request_repaint();
                }
                if clicked == Some(i) || (i == active && (wanted.is_some() || claimed || orphan)) {
                    tab.request_focus();
                }
                if i == active {
                    let arrows = EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..EventFilter::default()
                    };
                    ctx.memory_mut(|m| m.set_focus_lock_filter(tab.id, arrows));
                }
                if i == clicked.unwrap_or(active) {
                    ctx.data_mut(|d| d.insert_temp(known, tab.id));
                }
            }
        });
    });
    clicked
        .or(wanted)
        .map(|i| tabs[i].id)
        .filter(|id| *id != current)
}

/// What had the focus is gone (a button that did its work, a window): the arrows would have nothing to start from.
/// Not after a click, which takes the focus away on purpose.
pub(crate) fn lost_focus(ctx: &Context, had: Id) -> bool {
    let focused = ctx.memory(|m| m.focused()).is_some();
    let clicked = ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
    ctx.data_mut(|d| {
        let before = d.get_temp(had).unwrap_or(false);
        d.insert_temp(had, focused && !clicked);
        before && !focused && !clicked
    })
}

/// The tab the keys ask for, `at` being shown. Up and down only move the focus.
fn wanted_by_keys(ctx: &Context, known: Id, at: usize, count: usize) -> Option<usize> {
    let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
    let moves = |direction| ctx.memory_mut(|m| m.move_focus(direction));
    // `consume_key` ignores a Shift too many: the longer shortcut first.
    let previous = pressed(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    if previous {
        // On a Mac, egui takes it for Shift+Tab.
        moves(FocusDirection::None);
    }
    if ctx.text_edit_focused() || Popup::is_any_open(ctx) {
        return None;
    }
    if previous {
        return Some((at + count - 1) % count);
    }
    if pressed(Modifiers::CTRL, Key::Tab) {
        return Some((at + 1) % count);
    }
    let focused = ctx.memory(|m| m.focused())?;
    if ctx.data(|d| d.get_temp::<Id>(known)) != Some(focused) {
        return None;
    }
    // egui moves the focus by itself in the frame that follows its arrival, before the filter of `bar` applies: each
    // arrow says what it does. Next and Previous are carried out when the active tab is drawn.
    if pressed(Modifiers::NONE, Key::ArrowDown) {
        moves(FocusDirection::Next);
    } else if pressed(Modifiers::NONE, Key::ArrowUp) {
        moves(FocusDirection::Previous);
    } else if pressed(Modifiers::NONE, Key::ArrowLeft) {
        moves(FocusDirection::None);
        return at.checked_sub(1);
    } else if pressed(Modifiers::NONE, Key::ArrowRight) {
        moves(FocusDirection::None);
        return Some(at + 1).filter(|i| *i < count);
    }
    None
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

    /// Asked to the fonts themselves: a missing glyph shows as an empty square.
    #[test]
    fn the_sign_of_a_signal_is_in_the_fonts() {
        let ctx = Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        for style in [egui::TextStyle::Button, egui::TextStyle::Small] {
            let font = style.resolve(&ctx.global_style());
            for c in signal_label("BIOS", 2).chars() {
                assert!(ctx.fonts_mut(|f| f.has_glyph(&font, c)), "{c:?}");
            }
        }
    }
}
