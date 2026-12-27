//! Bottom pane of the library (8.3): actions that wait, what is running, notes on the selected game, help of the keys.
//! Folded, one line: what is running, and a signal when something waits. Only the player folds or unfolds it.

use egui::{Align, Button, Key, Label, Layout, Response, Ui};

use super::home::{ARROWS, step_aside, take_arrow};
use super::{Focus, Level, LibraryUi, grid, home_text, text};
use crate::lang::{self, Lang, Tr};
use crate::theme;

/// Something waits for the player, most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PaneSignal {
    Error,
    MissingBios,
    Switch,
    ScanErrors,
    UnknownPad,
}

impl PaneSignal {
    fn label(self) -> Tr {
        match self {
            Self::Error => home_text::SIGNAL_ERROR,
            Self::MissingBios => home_text::SIGNAL_BIOS,
            Self::Switch => home_text::SIGNAL_SWITCH,
            Self::ScanErrors => home_text::SIGNAL_SCAN,
            Self::UnknownPad => home_text::SIGNAL_PAD,
        }
    }
}

/// The first signal and how many others there are: « ⚠ Erreur +2 ».
fn signals_label(l: Lang, signals: &[PaneSignal]) -> Option<String> {
    let first = signals.first()?.label().get(l);
    Some(match signals.len() - 1 {
        0 => first.to_owned(),
        more => format!("{first} +{more}"),
    })
}

/// What the player asked in the pane, done once it is drawn.
#[derive(Default)]
struct Asked {
    toggle: bool,
    infos: bool,
    end_switch: Option<String>,
    /// `(custom system, start the switch)`; `false`: banner closed.
    switch: Option<(String, bool)>,
}

impl LibraryUi {
    pub(super) fn pane(&mut self, ui: &mut Ui, dialog_open: bool) {
        let l = lang::of(ui.ctx());
        // The buttons, in the order of the screen: the arrows go from one to the other.
        let mut stops = Vec::new();
        let mut asked = Asked::default();
        egui::Panel::bottom("library-status").show(ui, |ui| {
            ui.add_space(2.0);
            let folded = self.config.ui.pane_folded;
            // The same row in both states: the button keeps its id, hence the focus.
            ui.horizontal(|ui| {
                let label = if folded {
                    home_text::PANE_UNFOLD
                } else {
                    home_text::PANE_FOLD
                };
                let fold = ui.button(label.get(l));
                asked.toggle = fold.clicked();
                stops.push(fold);
                // For a pad without Triangle.
                if !folded {
                    let enabled = !dialog_open && self.selected_game().is_some();
                    let infos = ui.add_enabled(enabled, Button::new(home_text::INFOS.get(l)));
                    asked.infos = infos.clicked();
                    stops.push(infos);
                }
                if folded && self.folded_line(ui, l, &mut stops) {
                    asked.toggle = true;
                    // The signal goes away: the button next to it takes over.
                    self.focus = Some(Focus::Pane);
                }
            });
            if !folded {
                self.open_pane(ui, l, dialog_open, &mut stops, &mut asked);
            }
        });
        if !dialog_open {
            self.pane_focus(ui, &stops);
        }

        if asked.toggle {
            self.toggle_pane();
            ui.ctx().request_repaint();
        }
        if asked.infos {
            self.open_infos();
        }
        let ctx = ui.ctx().clone();
        if let Some(id) = asked.end_switch {
            self.remove_and_end_switch(&ctx, &id);
        }
        match asked.switch {
            Some((id, true)) => self.start_switch(&ctx, &id),
            Some((id, false)) => {
                self.tidy.dismissed.insert(id);
            }
            None => {}
        }
    }

    /// The signal on the right, the text cut short before it: one line, whatever they say. `true`: signal pressed.
    fn folded_line(&mut self, ui: &mut Ui, l: Lang, stops: &mut Vec<Response>) -> bool {
        let signals = self.pane_signals();
        let mut pressed = false;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(label) = signals_label(l, &signals) {
                let color = match signals[0] {
                    PaneSignal::Error | PaneSignal::MissingBios => super::ERROR,
                    _ => super::WARNING,
                };
                let signal = ui.button(egui::RichText::new(label).color(color));
                pressed = signal.clicked();
                stops.push(signal);
            }
            if let Some(line) = self.activity(l) {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(Label::new(line).truncate());
                });
            }
        });
        pressed
    }

    fn open_pane(
        &mut self,
        ui: &mut Ui,
        l: Lang,
        dialog_open: bool,
        stops: &mut Vec<Response>,
        asked: &mut Asked,
    ) {
        let enabled = !dialog_open && !self.capture;
        if let Some(due) = self
            .custom_systems
            .view
            .as_ref()
            .and_then(|v| v.end_due.as_ref())
        {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    super::WARNING,
                    super::tidy::text::switch_end_banner(
                        l,
                        &due.switch.custom_id,
                        due.block,
                        &due.retired_name,
                    ),
                );
                if due.block == super::tidy::switch::EndBlock::PlaceTaken {
                    let end = ui.add_enabled(
                        enabled,
                        Button::new(super::tidy::text::SWITCH_REMOVE_AND_END.get(l)),
                    );
                    if end.clicked() {
                        asked.end_switch = Some(due.switch.custom_id.clone());
                    }
                    stops.push(end);
                }
            });
        }
        for proposal in &self.visible_switch_proposals() {
            if let Some(pick) = switch_banner(ui, proposal, enabled, stops) {
                asked.switch = Some((proposal.custom_id.clone(), pick));
            }
        }
        if let Some(banner) = self.firmware_banner() {
            ui.horizontal_wrapped(|ui| {
                let color = if banner.required {
                    super::ERROR
                } else {
                    super::WARNING
                };
                ui.colored_label(color, banner.text.shown(l));
                let import =
                    ui.add_enabled(!dialog_open, Button::new(text::FIRMWARE_IMPORT.get(l)));
                if import.clicked() {
                    self.cores.import.start(Some(banner.wanted.clone()));
                }
                stops.push(import);
            });
            for line in &banner.lines {
                super::weak(ui, line.shown(l));
            }
        }
        if let Some(game) = self
            .selected_game()
            .filter(|g| super::cd32x::effective_needs_32x(g, &self.config.library.cd32x))
        {
            let labels = grid::badges(game, &self.config.library.cd32x);
            ui.horizontal_wrapped(|ui| {
                for label in labels {
                    badge(ui, label);
                }
                super::weak(ui, text::NOTE_32X.get(l));
            });
        }
        stops.extend(self.pad_notice_line(ui, !dialog_open));
        stops.extend(self.status_line(ui));
        if !self.unclassified.is_empty() {
            let show = ui.small_button(text::UNCLASSIFIED_SHOW.get(l));
            if show.clicked() {
                let list = self.unclassified.clone();
                self.open_dialog(super::Dialog::Unclassified(list));
            }
            stops.push(show);
        }
        if self.scan_errors.total > 0 {
            let show = ui.small_button(text::SCAN_ERRORS_SHOW.get(l));
            if show.clicked() {
                self.open_dialog(super::Dialog::ScanErrors(self.scan_errors.clone()));
            }
            stops.push(show);
        }
        if !self.has_dat && !self.games.is_empty() {
            super::weak(ui, text::NO_DAT.get(l));
        }
        if !self.config.covers.download && !self.capture {
            ui.horizontal(|ui| {
                super::weak(ui, text::COVERS_DISABLED.get(l));
                let enable = ui.small_button(text::COVERS_ENABLE.get(l));
                if enable.clicked() {
                    self.enable_cover_downloads();
                }
                stops.push(enable);
            });
        } else if let Some(status) = self.covers.status() {
            super::weak(ui, status.shown(l));
        }
        super::weak(ui, text::HOME_HINT.get(l));
        if self.selected_game().is_some_and(|g| g.is_dir) {
            super::weak(ui, text::DOS_FOLDER_HINT.get(l));
        }
        if self
            .selected_game()
            .is_some_and(|g| self.arcade_pick(g.id).is_some())
        {
            super::weak(ui, super::arcade_text::LAUNCH_WITH_KEY.get(l));
        }
        if let Some(line) = self.cd32x_help() {
            super::weak(ui, line.get(l));
        }
    }

    /// The arrows between the buttons of the pane: Up from the first line goes back to the grid.
    fn pane_focus(&mut self, ui: &Ui, stops: &[Response]) {
        if self.focus == Some(Focus::Pane)
            && let Some(first) = stops.first()
        {
            first.request_focus();
            self.focus = None;
        }
        let Some(at) = stops.iter().position(Response::has_focus) else {
            return;
        };
        self.drop_held(ui, &ARROWS);
        step_aside(ui, stops, at);
        let here = stops[at].rect;
        if take_arrow(ui, Key::ArrowUp) {
            let above = stops[..at]
                .iter()
                .rev()
                .find(|s| s.enabled() && s.rect.bottom() <= here.top());
            // The first button of that line, as on the way down.
            let first = above.and_then(|last| {
                stops
                    .iter()
                    .find(|s| s.enabled() && last.rect.y_range().contains(s.rect.center().y))
            });
            match first {
                Some(button) => button.request_focus(),
                None => self.focus = Some(self.above_pane()),
            }
        }
        // Below the last button, the arrow is left to egui, which only looks within 45°: the buttons of the footer, far
        // on the right, are mostly out of its reach. Shift+Tab from the search goes there.
        let below = stops[at + 1..]
            .iter()
            .find(|s| s.enabled() && s.rect.top() >= here.bottom());
        if let Some(button) = below
            && take_arrow(ui, Key::ArrowDown)
        {
            button.request_focus();
        }
    }

    pub(super) fn pane_signals(&mut self) -> Vec<PaneSignal> {
        let error = self.db_banner.is_some() || matches!(self.status, Some((_, Level::Error)));
        let missing_bios = self.firmware_banner().is_some_and(|b| b.missing);
        let end_due = self
            .custom_systems
            .view
            .as_ref()
            .is_some_and(|v| v.end_due.is_some());
        [
            (error, PaneSignal::Error),
            (missing_bios, PaneSignal::MissingBios),
            (
                end_due || !self.visible_switch_proposals().is_empty(),
                PaneSignal::Switch,
            ),
            (self.scan_errors.total > 0, PaneSignal::ScanErrors),
            (self.pad_notice().is_some(), PaneSignal::UnknownPad),
        ]
        .into_iter()
        .filter_map(|(on, signal)| on.then_some(signal))
        .collect()
    }

    /// What is running, for the folded pane: the update of the DATs, the scan, then the covers.
    fn activity(&self, l: Lang) -> Option<String> {
        if let Some(p) = &self.dat_progress {
            return Some(text::dat_downloading(l, p));
        }
        if self.dat_download.is_some() {
            return Some(text::DAT_DOWNLOAD.get(l).to_owned());
        }
        if let Some(p) = &self.scan_progress {
            return Some(text::scan_running(l, p.files_seen, p.hashed));
        }
        if self.scan.is_some() {
            return Some(text::scan_running(l, 0, 0));
        }
        if !self.config.covers.download && !self.capture {
            return None;
        }
        self.covers.status().map(|s| s.shown(l).to_owned())
    }

    /// Kept in `config.toml` without a word; only a failure is told.
    pub(super) fn toggle_pane(&mut self) {
        let folded = !self.config.ui.pane_folded;
        self.config.ui.pane_folded = folded;
        if self.tidy.running() {
            self.tidy
                .kept_changes
                .push(Box::new(move |c| c.ui.pane_folded = folded));
        } else if let Err(message) = self.write_config() {
            let level = if self.config.is_locked() {
                Level::Warn
            } else {
                Level::Error
            };
            self.set_status(message, level);
        }
    }
}

/// The badge of the cards, as a widget (selected game).
fn badge(ui: &mut Ui, label: &str) {
    ui.label(
        egui::RichText::new(format!(" {label} "))
            .strong()
            .color(theme::TEXT)
            .background_color(theme::ACCENT_DIM),
    );
}

/// One line of the switch banner (ADR 0025 §10): « emu-rust prend désormais en charge … officiellement », or the
/// question of an uncertain conflict. `Some(true)`: the user asks for the switch; `Some(false)`: closed.
fn switch_banner(
    ui: &mut Ui,
    proposal: &emu_library::SwitchProposal,
    enabled: bool,
    stops: &mut Vec<Response>,
) -> Option<bool> {
    use super::tidy::text as t;
    let l = lang::of(ui.ctx());
    let uncertain = proposal.kind == emu_library::SwitchKind::Uncertain;
    let line = if uncertain {
        t::switch_banner_uncertain(l, &proposal.official.name)
    } else {
        t::switch_banner(l, &proposal.official.name)
    };
    let mut pick = None;
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(theme::ACCENT, line);
        let (yes, no) = if uncertain {
            (t::SWITCH_UNCERTAIN_YES, t::SWITCH_NOT_THIS_ONE)
        } else {
            (t::SWITCH_START_RECOMMENDED, t::SWITCH_BANNER_DISMISS)
        };
        let yes = ui.add_enabled(enabled, egui::Button::new(yes.get(l)));
        if yes.clicked() {
            pick = Some(true);
        }
        let no = ui.button(no.get(l));
        if no.clicked() {
            pick = Some(false);
        }
        stops.extend([yes, no]);
    });
    pick
}
