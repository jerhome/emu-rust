//! Key configuration screen: one row per libretro button, re-bound by pressing a key.

use egui::{Button, Context, Grid, RichText, ScrollArea};
use emu_runtime::MAX_PORTS;

use crate::cores_ui::text::labeled;
use crate::lang::{self, Message};

use super::{
    Overlay, Profile, UiAction, UiData, locked_banner, nav, profile_map, screen_window, stepper,
    text,
};

const ROW_HEIGHT: f32 = 24.0;
pub(super) fn show(
    ctx: &Context,
    overlay: &mut Overlay,
    data: &UiData<'_>,
    actions: &mut Vec<UiAction>,
) {
    let l = lang::of(ctx);
    screen_window(ctx, text::KEYS.get(l), |ui, max_height| {
        locked_banner(ui, data, overlay, actions);
        let w = ui.available_width();
        let profile_text = match overlay.profile {
            Profile::Core => format!("{} ({})", text::PROFILE_CORE.get(l), data.core_id),
            Profile::Default => text::PROFILE_DEFAULT.get(l).to_owned(),
        };
        let resp = ui.add(
            Button::new(labeled(
                l,
                text::KEYS_PROFILE.get(l),
                &format!("  <  {profile_text}  >"),
            ))
            .min_size([w, ROW_HEIGHT].into()),
        );
        nav(&resp, &mut overlay.focus_first);
        if stepper(ui, &resp) != 0 && overlay.capture.is_none() {
            overlay.profile = match overlay.profile {
                Profile::Core => Profile::Default,
                Profile::Default => Profile::Core,
            };
        }
        let resp = ui.add(
            Button::new(labeled(
                l,
                text::KEYS_PLAYER.get(l),
                &format!("  <  {}  >", text::port_label(l, overlay.port)),
            ))
            .min_size([w, ROW_HEIGHT].into()),
        );
        nav(&resp, &mut false);
        let delta = stepper(ui, &resp);
        if delta != 0 && overlay.capture.is_none() {
            let n = i32::try_from(MAX_PORTS).unwrap_or(1);
            let port = (i32::try_from(overlay.port).unwrap_or(0) + delta).rem_euclid(n);
            overlay.port = usize::try_from(port).unwrap_or(0);
        }
        ui.separator();

        let map = profile_map(data.config, data.core_id, data.style, overlay.profile);
        let port = overlay.port;
        let style = data.style;
        ScrollArea::vertical()
            .max_height((max_height - 220.0).max(80.0))
            .show(ui, |ui| {
                Grid::new("keys-grid")
                    .num_columns(2)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        let mut unused_header_shown = false;
                        for row in crate::input_descriptors::key_rows(l, style, data.pad_names) {
                            let button = row.button;
                            if !row.used_by_core && !unused_header_shown {
                                unused_header_shown = true;
                                ui.label(RichText::new(text::KEYS_UNUSED_BY_CORE.get(l)).strong());
                                ui.end_row();
                            }
                            if row.used_by_core {
                                ui.label(row.label);
                            } else {
                                ui.label(RichText::new(row.label).weak());
                            }
                            let label = if overlay.capture == Some(button) {
                                "…".to_owned()
                            } else {
                                let keys = map.keys_for(port, button);
                                if keys.is_empty() {
                                    text::KEYS_UNBOUND.get(l).to_owned()
                                } else {
                                    keys.into_iter()
                                        .map(|k| text::key_label(l, k))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                }
                            };
                            let resp =
                                ui.add(Button::new(label).min_size([w * 0.6, ROW_HEIGHT].into()));
                            nav(&resp, &mut false);
                            if resp.clicked() {
                                overlay.capture = Some(button);
                                overlay.notice = Some(Message::new(|l| {
                                    text::keys_capture(l, style, port, button)
                                }));
                            }
                            ui.end_row();
                        }
                    });
            });
        ui.separator();
        let notice = overlay
            .notice
            .as_ref()
            .map_or(text::KEYS_HINT.get(l), |n| n.shown(l));
        ui.label(RichText::new(notice).strong());
        let resp = ui.add(Button::new(text::KEYS_RESTORE.get(l)).min_size([w, ROW_HEIGHT].into()));
        nav(&resp, &mut false);
        if resp.clicked() {
            actions.push(UiAction::RestoreKeys(overlay.profile));
        }
        let resp = ui.add(Button::new(text::BACK.get(l)).min_size([w, ROW_HEIGHT].into()));
        nav(&resp, &mut false);
        if resp.clicked() {
            actions.push(UiAction::Back);
        }
        ui.label(RichText::new(text::NAV_HINT.get(l)).small().weak());
    });
}
