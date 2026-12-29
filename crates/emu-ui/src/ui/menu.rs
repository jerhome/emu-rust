//! In-game menu (menu key).

use egui::{Button, Context, RichText, ScrollArea, Ui};
use emu_runtime::StateSlot;

use super::footer::{self, FooterAction};
use super::{
    CopyKind, OsdLevel, Overlay, StateAction, UiAction, UiData, focus_arrived, nav, screen_window,
    state_view, stepper, text, warn_last_copies,
};
use crate::Screen;
use crate::computer::eightbit::TapeAction;
use crate::hotkeys::step_slot;
use crate::lang;

const ROW_HEIGHT: f32 = 28.0;

pub(super) fn show(
    ctx: &Context,
    overlay: &mut Overlay,
    data: &UiData<'_>,
    actions: &mut Vec<UiAction>,
) {
    let l = lang::of(ctx);
    let title = format!("{} — {}", text::MENU_TITLE.get(l), data.game);
    scrolling_window(ctx, &title, |ui| {
        let w = ui.available_width();
        let button = |ui: &mut egui::Ui, label: &str, enabled: bool, focus: &mut bool| {
            let resp = ui.add_enabled(enabled, Button::new(label).min_size([w, ROW_HEIGHT].into()));
            nav(&resp, focus);
            resp.clicked()
        };

        if let Some(confirm) = overlay.confirm_load {
            ui.label(RichText::new(text::STATE_CONFIRM_TITLE.get(l)).strong());
            ui.colored_label(crate::theme::WARN, text::state_confirm(l, &confirm));
            state_view::show(ui, data);
            // The safe answer comes first and has the focus.
            if button(ui, text::NO.get(l), true, &mut overlay.focus_first) {
                overlay.confirm_load = None;
                if confirm.from_menu {
                    overlay.focus_first = true;
                } else {
                    actions.push(UiAction::Resume);
                }
            }
            if button(ui, text::STATE_LOAD_YES.get(l), true, &mut false) {
                overlay.confirm_load = None;
                actions.push(UiAction::State(StateAction::ConfirmLoad(confirm.slot)));
            }
            ui.label(RichText::new(text::NAV_HINT.get(l)).small().weak());
            return;
        }

        if let Some(slot) = overlay.confirm_save {
            ui.label(RichText::new(text::STATE_REPLACE_TITLE.get(l)).strong());
            ui.colored_label(crate::theme::WARN, text::state_replace(l, slot));
            state_view::show(ui, data);
            if button(ui, text::NO.get(l), true, &mut overlay.focus_first) {
                overlay.confirm_save = None;
                overlay.focus_first = true;
            }
            if button(ui, text::STATE_REPLACE_YES.get(l), true, &mut false) {
                overlay.confirm_save = None;
                overlay.focus_first = true;
                actions.push(UiAction::State(StateAction::ConfirmSave(slot)));
            }
            ui.label(RichText::new(text::NAV_HINT.get(l)).small().weak());
            return;
        }

        if overlay.confirm_dos_reset {
            ui.label(RichText::new(text::DOS_RESET_TITLE.get(l)).strong());
            ui.colored_label(crate::theme::WARN, text::DOS_RESET_CONFIRM.get(l));
            warn_last_copies(ui, data.last_copies);
            if button(ui, text::NO.get(l), true, &mut overlay.focus_first) {
                overlay.confirm_dos_reset = false;
                overlay.focus_first = true;
            }
            if button(ui, text::DOS_RESET_YES.get(l), true, &mut false) {
                overlay.confirm_dos_reset = false;
                actions.push(UiAction::ResetDisks);
            }
            ui.label(RichText::new(text::NAV_HINT.get(l)).small().weak());
            return;
        }

        if overlay.confirm_reset
            && let Some(kind) = data.kept_copy
        {
            let title = text::reset_entry(kind).get(l).trim_end_matches('…');
            ui.label(RichText::new(title).strong());
            ui.colored_label(crate::theme::WARN, text::reset_confirm(kind).get(l));
            warn_last_copies(ui, data.last_copies);
            // The question about an official machine says it already.
            if kind != CopyKind::Official {
                ui.label(text::GAME_RESTARTS.get(l));
            }
            if button(ui, text::NO.get(l), true, &mut overlay.focus_first) {
                overlay.confirm_reset = false;
                overlay.focus_first = true;
            }
            if button(ui, text::reset_yes(kind).get(l), true, &mut false) {
                overlay.confirm_reset = false;
                actions.push(UiAction::ResetDisks);
            }
            ui.label(RichText::new(text::NAV_HINT.get(l)).small().weak());
            return;
        }

        if button(ui, text::RESUME.get(l), true, &mut overlay.focus_first) {
            actions.push(UiAction::Resume);
        }
        if button(ui, text::RESET.get(l), true, &mut false) {
            actions.push(UiAction::Reset);
        }
        ui.separator();

        let resp = ui.add(
            Button::new(crate::cores_ui::text::labeled(
                l,
                text::SLOT.get(l),
                &format!("  <  {}  >", text::slot_value(data.slot)),
            ))
            .min_size([w, ROW_HEIGHT].into()),
        );
        let delta = stepper(ui, &resp);
        if delta != 0 {
            let step = i8::try_from(delta.clamp(-1, 1)).unwrap_or(0);
            actions.push(UiAction::State(StateAction::SelectSlot(step_slot(
                data.slot, step,
            ))));
        }
        let block = state_view::show(ui, data);
        if focus_arrived(&resp) {
            ui.scroll_to_rect(resp.rect.union(block.rect), None);
        }
        let saved = matches!(
            data.slots.get(usize::from(data.slot)),
            Some(StateSlot::Saved { .. })
        );
        let states = !data.states_refused;
        if button(ui, text::SAVE_STATE.get(l), states, &mut false) {
            actions.push(UiAction::State(StateAction::Save));
        }
        if button(ui, text::LOAD_STATE.get(l), states && saved, &mut false) {
            actions.push(UiAction::State(StateAction::Load));
        }
        if !states {
            ui.label(RichText::new(text::STATES_REFUSED.get(l)).weak());
        }
        ui.separator();

        if data.dos {
            if button(ui, text::DOS_CHANGE_PROGRAM.get(l), true, &mut false) {
                actions.push(UiAction::ChangeStartProgram);
            }
            // Restarting goes through the library (the game is stopped before its files are deleted).
            if data.hosted && button(ui, text::DOS_RESET.get(l), true, &mut false) {
                overlay.confirm_dos_reset = true;
                overlay.focus_first = true;
            }
        }
        if let Some(disks) = data.disks
            && button(ui, text::disks_menu(disks.disc).get(l), true, &mut false)
        {
            actions.push(UiAction::Open(Screen::Disks));
        }
        // No disk menu to reset the copy from.
        if let Some(kind) = data.kept_copy
            && !data.disks.is_some_and(|d| d.can_reset)
            && button(ui, text::reset_entry(kind).get(l), true, &mut false)
        {
            overlay.confirm_reset = true;
            overlay.focus_first = true;
        }
        if data.eightbit.tape {
            ui.horizontal(|ui| {
                ui.label(text::TAPE.get(l));
                for (action, label) in [
                    (TapeAction::Play, text::TAPE_PLAY),
                    (TapeAction::Stop, text::TAPE_STOP),
                    (TapeAction::Rewind, text::TAPE_REWIND),
                ] {
                    let resp = ui.add(Button::new(label.get(l)).min_size([0.0, ROW_HEIGHT].into()));
                    nav(&resp, &mut false);
                    if resp.clicked() {
                        actions.push(UiAction::Tape(action));
                    }
                }
            });
        }
        if let Some(joy) = data.eightbit.joyport {
            let label = text::joyport_row(l, joy.forced.unwrap_or(joy.port), joy.forced.is_some());
            if button(ui, &label, joy.forced.is_none(), &mut false) {
                actions.push(UiAction::ToggleJoyport);
            }
        }
        if let Some(dualshock) = data.pad_dualshock
            && button(ui, &text::pad_mode_row(l, dualshock), true, &mut false)
        {
            actions.push(UiAction::TogglePadMode);
        }
        if data.computer.is_some() {
            if button(ui, text::VKBD.get(l), true, &mut false) {
                actions.push(UiAction::ToggleVirtualKeyboard);
            }
            if button(ui, text::COMPUTER.get(l), true, &mut false) {
                actions.push(UiAction::Open(Screen::Computer));
            }
        }
        if button(ui, text::KEYS.get(l), true, &mut false) {
            actions.push(UiAction::Open(Screen::Keys));
        }
        if button(ui, text::CORE_OPTIONS.get(l), true, &mut false) {
            actions.push(UiAction::Open(Screen::CoreOptions));
        }
        if button(ui, text::HELP.get(l), true, &mut false) {
            actions.push(UiAction::Open(Screen::Help));
        }
        ui.separator();
        let quit = if data.hosted {
            text::BACK_TO_LIBRARY
        } else {
            text::QUIT
        };
        if button(ui, quit.get(l), true, &mut false) {
            actions.push(UiAction::Quit);
        }
        ui.label(RichText::new(text::NAV_HINT.get(l)).small().weak());
        follow_focus(ui, |ui| recent_messages(ui, &overlay.osd));
        ui.separator();
        match follow_focus(ui, footer::contents) {
            Some(FooterAction::OpenLog) => actions.push(UiAction::Open(Screen::Journal)),
            Some(FooterAction::SetLanguage(lang)) => actions.push(UiAction::SetLanguage(lang)),
            None => {}
        }
    });
}

/// The menu is taller than a small window: it then scrolls, over all the height there is.
fn scrolling_window(ctx: &Context, title: &str, add: impl FnOnce(&mut Ui)) {
    screen_window(ctx, title, |ui, max_height| {
        ScrollArea::vertical()
            .auto_shrink([false, true])
            .max_height(max_height)
            .min_scrolled_height(max_height)
            .show(ui, add);
    });
}

/// Buttons shared with screens that do not scroll: the one that takes the focus is made visible here.
fn follow_focus<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let shown = ui.scope(add);
    let focused = ui.memory(|m| m.focused());
    if let Some(button) = focused.and_then(|id| ui.ctx().read_response(id))
        && shown.response.rect.contains(button.rect.center())
        && focus_arrived(&button)
    {
        button.scroll_to_me(None);
    }
    shown.inner
}

/// Latest toasts, selectable, with one « Copier » for all of them; hidden when there is none.
fn recent_messages(ui: &mut egui::Ui, osd: &super::Osd) {
    if osd.history().next().is_none() {
        return;
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(RichText::new(text::RECENT_MESSAGES.get(lang::of(ui.ctx()))).strong());
        crate::copyable::copy_button(ui, &osd.history_text());
    });
    for entry in osd.history() {
        let color = match entry.level {
            OsdLevel::Info => crate::theme::TEXT_WEAK,
            OsdLevel::Warn => crate::theme::WARN,
            OsdLevel::Error => crate::theme::ERROR,
        };
        ui.add(egui::Label::new(RichText::new(entry.line()).small().color(color)).selectable(true));
    }
}
