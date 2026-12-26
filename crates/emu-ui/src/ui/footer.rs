//! Footer shown on every screen outside the game (library, settings, cores, help, journal, wizard, captures) and at
//! the bottom of the in-game menu
//! (ADR 0023 §1): `emu-rust <version> — dev by claude@jerhome`, the button that changes the language and the « Journal »
//! button with its unread counter.

use egui::text::{LayoutJob, TextFormat};
use egui::{Button, RichText, TextStyle, Ui};

use super::text;
use crate::lang::{self, Lang};
use crate::log::LogBuffer;
use crate::{CREDIT, full_version};

/// A button of the footer was used (click, or Enter / Space while focused).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FooterAction {
    OpenLog,
    SetLanguage(Lang),
}

/// « FR / EN », the language in use highlighted.
fn language_label(ui: &Ui, current: Lang) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (i, lang) in Lang::ALL.into_iter().enumerate() {
        let format = |color| TextFormat {
            font_id: TextStyle::Small.resolve(ui.style()),
            color,
            ..TextFormat::default()
        };
        if i > 0 {
            job.append(" / ", 0.0, format(crate::theme::TEXT_WEAK));
        }
        let color = if lang == current {
            crate::theme::ACCENT
        } else {
            crate::theme::TEXT_WEAK
        };
        job.append(lang.short_name(), 0.0, format(color));
    }
    job
}

/// Content of the footer: credit line (left), then the language and the « Journal » buttons (right).
pub(crate) fn contents(ui: &mut Ui) -> Option<FooterAction> {
    let (errors, warnings) = LogBuffer::global().unread();
    let l = lang::of(ui.ctx());
    let mut action = None;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(text::footer_credit(&full_version(), CREDIT))
                .small()
                .weak(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = text::log_button_label(l, errors, warnings);
            let label = if errors > 0 {
                RichText::new(label).color(crate::theme::ERROR)
            } else if warnings > 0 {
                RichText::new(label).color(crate::theme::WARN)
            } else {
                RichText::new(label)
            };
            if ui.small_button(label).clicked() {
                action = Some(FooterAction::OpenLog);
            }
            let label = language_label(ui, l);
            if ui.add(Button::new(label).small()).clicked() {
                action = Some(FooterAction::SetLanguage(l.other()));
            }
        });
    });
    action
}

/// Bottom panel of a full-window screen. Add it before the other panels so it stays the lowest one.
pub(crate) fn panel(ui: &mut Ui) -> Option<FooterAction> {
    egui::Panel::bottom("footer").show(ui, contents).inner
}
