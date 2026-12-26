//! « CD extraits » in the settings (design v8.1 §9.3.10): what the CDs taken out of their archives occupy, and their
//! deletion after a confirmation. Both run on a worker thread.

use egui::Ui;
use emu_runtime::{DiscsCleared, DiscsUsage, clear_extracted_discs, extracted_discs};

use super::prepare::swallow_held_keys;
use super::worker::Task;
use super::{LibraryUi, notify, text, weak};
use crate::lang::{self, Message};

/// The result, and what is left: an error says nothing of the CDs that were deleted before or after it.
type Cleared = (Result<DiscsCleared, String>, DiscsUsage);

#[derive(Default)]
pub(super) struct State {
    /// `None`: not measured yet.
    usage: Option<DiscsUsage>,
    /// To measure again as soon as nothing is being deleted.
    stale: bool,
    measuring: Option<Task<(), DiscsUsage>>,
    clearing: Option<Task<(), Cleared>>,
    asking: bool,
    /// The question just opened or closed: Enter and Space held since would answer it, or ask it again.
    keys_held: bool,
    /// Gives the focus to « Annuler », or back to the button that asked.
    focus: bool,
    message: Option<Message>,
}

impl State {
    /// The page opens: a game may have been played since.
    pub(super) fn open(&mut self) {
        self.stale = true;
        self.asking = false;
        self.keys_held = false;
        self.focus = false;
        self.message = None;
    }

    /// « Annuler » or Échap; `false`: nothing was asked.
    pub(super) fn refuse(&mut self) -> bool {
        self.focus |= self.asking;
        self.keys_held |= self.asking;
        std::mem::take(&mut self.asking)
    }

    /// Asks, or says why there is nothing to ask. The button is never disabled: it would lose the focus of a pad.
    fn ask(&mut self) {
        let Some(usage) = self.usage.filter(|_| self.clearing.is_none()) else {
            return;
        };
        if usage == DiscsUsage::default() {
            self.message = Some(text::DISCS_NONE.into());
        } else {
            self.message = None;
            self.asking = true;
            self.keys_held = true;
            self.focus = true;
        }
    }
}

impl LibraryUi {
    fn poll_extracted_discs(&mut self, ctx: &egui::Context) {
        let state = &mut self.extracted_discs;
        if let Some(done) = state.clearing.as_mut().and_then(|t| t.poll().1) {
            state.clearing = None;
            let message = match done {
                Some((Ok(done), left)) => {
                    state.usage = Some(left);
                    Message::new(|l| {
                        text::discs_cleared(l, done.removed, done.freed, done.in_use, done.kept)
                    })
                }
                Some((Err(e), left)) => {
                    state.usage = Some(left);
                    let message = self.for_user(&Message::new(|l| text::discs_clear_failed(l, &e)));
                    tracing::warn!("{}", message.log());
                    message
                }
                None => {
                    state.stale = true;
                    text::DISCS_CLEAR_STOPPED.into()
                }
            };
            self.extracted_discs.message = Some(message);
        }
        let state = &mut self.extracted_discs;
        if state.stale && state.clearing.is_none() {
            state.stale = false;
            state.usage = None;
            let cache = self.dirs.cache_dir();
            state.measuring = Some(Task::spawn("measure-discs", notify(ctx), move |_, _| {
                extracted_discs(&cache)
            }));
        }
        if let Some(done) = state.measuring.as_mut().and_then(|t| t.poll().1) {
            state.measuring = None;
            state.usage = Some(done.unwrap_or_default());
        }
    }

    fn clear_extracted_discs(&mut self, ctx: &egui::Context) {
        let cache = self.dirs.cache_dir();
        let state = &mut self.extracted_discs;
        state.refuse();
        // Its result would be older than the deletion.
        state.measuring = None;
        state.clearing = Some(Task::spawn("clear-discs", notify(ctx), move |_, _| {
            let done = clear_extracted_discs(&cache).map_err(|e| e.to_string());
            (done, extracted_discs(&cache))
        }));
    }

    pub(super) fn extracted_discs_rows(&mut self, ui: &mut Ui) {
        let l = lang::of(ui.ctx());
        self.poll_extracted_discs(ui.ctx());
        let capture = self.capture;
        let state = &mut self.extracted_discs;
        swallow_held_keys(ui.ctx(), &mut state.keys_held);
        let usage = state.usage;
        ui.label(usage.map_or_else(
            || text::DISCS_MEASURING.get(l).to_owned(),
            |u| text::discs_extracted(l, u.discs, u.bytes),
        ));
        let focus = std::mem::take(&mut state.focus);
        let mut clear = false;
        if let Some(usage) = usage.filter(|_| state.asking) {
            ui.label(text::discs_clear_question(l, usage.discs, usage.bytes));
            ui.horizontal(|ui| {
                // Safe default first.
                let no = ui.button(text::LAUNCH_CANCEL.get(l));
                if focus {
                    no.request_focus();
                }
                clear = ui.button(text::DISCS_CLEAR_YES.get(l)).clicked();
                if no.clicked() {
                    state.refuse();
                }
            });
        } else {
            let ask = ui.button(text::DISCS_CLEAR.get(l));
            if focus {
                ask.request_focus();
            }
            if ask.clicked() && !capture {
                state.ask();
            }
        }
        if state.clearing.is_some() {
            weak(ui, text::DISCS_CLEARING.get(l));
        } else if let Some(message) = &state.message {
            weak(ui, message.shown(l));
        }
        if clear {
            self.clear_extracted_discs(&ui.ctx().clone());
        }
    }
}
