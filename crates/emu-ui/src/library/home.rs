//! Home screen: top bar (search, views, sort, actions), systems column, cover grid; the bottom pane is in `pane`.
//! The grid is one focusable widget: arrows / Page / Home / End move the selection, Enter plays, F toggles the
//! favorite. Up from its first row goes to the bar, Down from its last one to the pane; both come back to the same
//! game. `/` or Ctrl+F jumps to the search field, Escape clears the search.

use std::collections::BTreeMap;

use crate::cores_ui;
use crate::custom::machine_of;
use crate::lang::{self, Tr};
use crate::theme;
use crate::ui::tabs::{CoresTab, SettingsTab};
use egui::{
    Align2, Color32, CornerRadius, EventFilter, FocusDirection, FontId, Id, Key, Modifiers, Popup,
    Rect, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, pos2,
    vec2,
};
use emu_assets::cores::{CoreChoice, CoreId};
use emu_library::{SortOrder, systems};

use super::cd32x::{self, Cd32xMark};
use super::grid::{self, Nav};
use super::{AddedComputer, Focus, LibraryEvent, LibraryUi, Page, View, text};

const FAVORITE_MARK: &str = "★";
/// The whole bar holds on one line at 1280 px, in both languages.
const SEARCH_W: f32 = 180.0;
pub(super) const ARROWS: [Key; 4] = [
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::ArrowUp,
    Key::ArrowDown,
];

const CARD_W: f32 = 168.0;
const COVER_H: f32 = 210.0;
const TITLE_H: f32 = 44.0;
const CARD_H: f32 = COVER_H + TITLE_H;
const GAP: f32 = theme::SP_M;

impl LibraryUi {
    pub(super) fn home(&mut self, ui: &mut Ui) {
        let l = lang::of(ui.ctx());
        let dialog_open = self.dialog.is_some()
            || self.cores.import.is_active()
            || self.snapshot_busy()
            || self.preparing()
            || self.programs_open()
            || self.custom_trying();
        let mut refilter = false;
        let search_id = Id::unique("library-search");
        // An open menu has the keyboard: read before the bar, which may close its own.
        let menu_open = Popup::is_any_open(ui.ctx());

        // Tab from the grid goes to the bar, not to the footer that egui draws first; Shift+Tab is left to egui.
        if !dialog_open
            && !menu_open
            && ui.memory(|m| m.has_focus(grid_focus_id()))
            && take_plain_tab(ui)
        {
            ui.memory_mut(|m| m.move_focus(FocusDirection::None));
            self.focus = Some(Focus::Search);
        }

        egui::Panel::top("library-top").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                self.search_field(ui, search_id, &mut refilter);
                ui.separator();
                self.bar_buttons(ui, dialog_open, &mut refilter);
            });
            ui.add_space(2.0);
        });

        self.pane(ui, dialog_open);

        // Keys that work wherever the focus is (not while typing, not under a dialog).
        if !dialog_open {
            let typing = ui.ctx().text_edit_focused();
            let menu_open = menu_open || Popup::is_any_open(ui.ctx());
            let learning = self.pad_wants_learning() || self.pad_learn_target().is_some();
            // Held, V and I do their work once.
            let (new_v, new_i) = (new_press(ui, Key::V), new_press(ui, Key::I));
            let own_key = !typing && !menu_open && !learning;
            let (slash, ctrl_f, escape, pane, infos) = ui.input_mut(|i| {
                (
                    !typing && !menu_open && i.consume_key(Modifiers::NONE, Key::Slash),
                    !menu_open && i.consume_key(Modifiers::COMMAND, Key::F),
                    !menu_open && i.key_pressed(Key::Escape),
                    own_key && i.consume_key(Modifiers::NONE, Key::V),
                    own_key && i.consume_key(Modifiers::NONE, Key::I),
                )
            });
            if pane && new_v {
                self.toggle_pane();
                ui.ctx().request_repaint();
            }
            if infos && new_i {
                self.open_infos();
            }
            if slash || ctrl_f {
                self.focus = Some(Focus::Search);
            }
            if escape {
                // egui takes the focus away on Escape.
                self.focus = Some(Focus::Grid);
                if !self.filter.search.is_empty() {
                    self.filter.search.clear();
                    refilter = true;
                }
            }
        }

        egui::Panel::left("library-systems")
            .exact_size(180.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(theme::SP_S),
            )
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("library-systems-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = theme::SP_XS;
                        let all = self.games.len();
                        if system_entry(
                            ui,
                            system_entry_id(None),
                            self.filter.system.is_none(),
                            text::ALL_SYSTEMS.get(l),
                            all,
                            None,
                        )
                        .clicked()
                        {
                            self.filter.system = None;
                            refilter = true;
                        }
                        for (id, n) in grid::system_counts(&self.games, systems()) {
                            let name = emu_library::system(&id).map_or(id.as_str(), |s| &s.name);
                            let on = self.filter.system.as_deref() == Some(id.as_str());
                            let entry = system_entry_id(Some(&id));
                            if system_entry(ui, entry, on, name, n, Some(theme::system_color(&id)))
                                .clicked()
                            {
                                self.filter.system = if on { None } else { Some(id.clone()) };
                                refilter = true;
                            }
                        }
                    });
            });
        // After the sidebar, so a click there filters the grid drawn below in the same frame.
        if refilter {
            let keep = self.selected_game().map(|g| g.id);
            self.refilter(keep);
        }

        egui::CentralPanel::default().show(ui, |ui| self.grid(ui, dialog_open));
    }

    fn search_field(&mut self, ui: &mut Ui, id: Id, refilter: &mut bool) {
        let l = lang::of(ui.ctx());
        let search = ui.add(
            TextEdit::singleline(&mut self.filter.search)
                .id(id)
                .hint_text(text::SEARCH_HINT.get(l))
                .desired_width(SEARCH_W),
        );
        if self.focus == Some(Focus::Search) {
            search.request_focus();
            self.focus = None;
        }
        if search.changed() {
            *refilter = true;
        }
        if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.focus = Some(Focus::Grid);
        }
        // The field keeps its focus on the arrows.
        if search.has_focus() {
            self.drop_held(ui, &UP_DOWN);
            take_arrow(ui, Key::ArrowUp);
            if take_arrow(ui, Key::ArrowDown) {
                self.focus = Some(self.below_bar());
            }
        }
    }

    /// The buttons of the top bar: one list for the arrows, left and right from one to the next.
    fn bar_buttons(&mut self, ui: &mut Ui, dialog_open: bool, refilter: &mut bool) {
        let l = lang::of(ui.ctx());
        let mut bar = Vec::new();
        let mut current = 0;
        for (view, label) in [
            (View::All, text::VIEW_ALL),
            (View::Favorites, text::VIEW_FAVORITES),
            (View::Recent, text::VIEW_RECENT),
        ] {
            let button = ui.selectable_label(self.view == view, label.get(l));
            if button.clicked() {
                self.view = view;
                *refilter = true;
            }
            if self.view == view {
                current = bar.len();
            }
            bar.push(button);
        }
        let sort = ui.button(if self.filter.sort == SortOrder::Title {
            text::SORT_TITLE.get(l)
        } else {
            text::SORT_LAST_PLAYED.get(l)
        });
        if sort.clicked() {
            self.filter.sort = match self.filter.sort {
                SortOrder::Title => SortOrder::LastPlayed,
                SortOrder::LastPlayed => SortOrder::Title,
            };
            *refilter = true;
        }
        bar.push(sort);
        ui.separator();
        let scan_label = if self.scan.is_some() {
            text::SCAN_CANCEL.get(l)
        } else {
            text::SCAN.get(l)
        };
        let scan = ui.add_enabled(
            self.db.is_some() && !self.capture,
            egui::Button::new(scan_label),
        );
        if scan.clicked() {
            if let Some(t) = &self.scan {
                t.cancel();
            } else {
                self.start_scan(ui.ctx());
            }
        }
        bar.push(scan);
        let folder = ui.button(text::OPEN_ROM_FOLDER.get(l));
        if folder.clicked() {
            self.open_rom_folder();
        }
        bar.push(folder);
        bar.push(self.computers_menu(ui));
        let cores = ui.button(text::CORES.get(l));
        if cores.clicked() {
            self.set_page(Page::Cores);
        }
        bar.push(cores);
        let help = ui.button(crate::help::text::BUTTON.get(l));
        if help.clicked() {
            self.open_help(None);
        }
        bar.push(help);
        let settings = ui.button(text::SETTINGS.get(l));
        if settings.clicked() {
            self.set_page(Page::Settings);
        }
        bar.push(settings);
        let quit = ui.button(text::QUIT.get(l));
        if quit.clicked() {
            self.events.push(LibraryEvent::Quit);
        }
        bar.push(quit);

        if dialog_open {
            return;
        }
        if self.focus == Some(Focus::Bar) {
            bar[current].request_focus();
            self.focus = None;
        }
        let Some(at) = bar.iter().position(Response::has_focus) else {
            return;
        };
        step_aside(ui, &bar, at);
        self.drop_held(ui, &UP_DOWN);
        take_arrow(ui, Key::ArrowUp);
        if take_arrow(ui, Key::ArrowDown) {
            self.focus = Some(self.below_bar());
        }
    }

    /// The added machines that start without a game, their core being installed, by name.
    fn added_computers(&self) -> Vec<AddedComputer> {
        let Some(manager) = self.cores.manager() else {
            return Vec::new();
        };
        let installed: Vec<CoreId> = manager.installed().into_iter().map(|c| c.id).collect();
        let prefs = cores_ui::preferences(&self.config.cores);
        let infos = BTreeMap::new();
        let mut found: Vec<AddedComputer> = emu_library::catalog()
            .customs()
            .filter_map(|custom| {
                let system = emu_library::system(&custom.id)?;
                let explicit = self.explicit_core(&custom.id);
                let needs = cores_ui::GameNeeds {
                    needs_32x: false,
                    explicit: explicit.as_ref(),
                };
                let key = Some(system.core_key());
                let CoreChoice::Installed(core) =
                    cores_ui::choose_game_core(key, None, &installed, &infos, &prefs, needs)
                else {
                    return None;
                };
                let starts = machine_of(&prefs, &core, Some(system)).is_some_and(|m| m.no_game);
                starts.then(|| AddedComputer {
                    id: custom.id.clone(),
                    name: system.name.clone(),
                })
            })
            .collect();
        found.sort_by_key(|c| c.name.to_lowercase());
        found
    }

    /// The machines without a game: four official ones, then those the player added. egui moves
    /// the focus up and down in an open menu.
    fn computers_menu(&mut self, ui: &mut Ui) -> Response {
        let l = lang::of(ui.ctx());
        let mut picked = None;
        let just_opened = !self.computers_open;
        let menu = ui.menu_button(text::COMPUTERS_TITLE.get(l), |ui| {
            if just_opened {
                self.computers_added = self.added_computers();
            }
            for (i, (system, label)) in [
                ("atarist", text::DESKTOP_BUTTON),
                ("amiga", text::AMIGA_DESKTOP_BUTTON),
                ("cpc", text::CPC_BASIC_BUTTON),
                ("c64", text::C64_BASIC_BUTTON),
            ]
            .into_iter()
            .enumerate()
            {
                let entry = ui.button(label.get(l));
                if i == 0 && just_opened {
                    entry.request_focus();
                }
                if entry.clicked() {
                    picked = Some(system.to_owned());
                    ui.close();
                }
            }
            for computer in &self.computers_added {
                if ui.button(&computer.name).clicked() {
                    picked = Some(computer.id.clone());
                    ui.close();
                }
            }
            // Nothing beside the entries.
            take_arrow(ui, Key::ArrowLeft);
            take_arrow(ui, Key::ArrowRight);
        });
        self.computers_open = menu.inner.is_some();
        let escape = self.computers_open && ui.input(|i| i.key_pressed(Key::Escape));
        if escape || picked.is_some() {
            self.computers_open = false;
            menu.response.request_focus();
            ui.ctx().request_repaint();
        }
        if let Some(system) = picked {
            self.launch_desktop(&system);
        }
        menu.response
    }

    /// The empty grid shows at least one button that can be used.
    fn empty_has_button(&self) -> bool {
        self.games.is_empty() || !self.filter.search.is_empty() || self.filter.system.is_some()
    }

    /// Where Down goes from the top bar: a view without game nor button is crossed.
    fn below_bar(&self) -> Focus {
        if self.visible.is_empty() && !self.empty_has_button() {
            Focus::Pane
        } else {
            Focus::Grid
        }
    }

    /// Where Up goes from the bottom pane.
    pub(super) fn above_pane(&self) -> Focus {
        if self.visible.is_empty() && !self.empty_has_button() {
            Focus::Bar
        } else {
            Focus::Grid
        }
    }

    /// Nothing to show: one short sentence + the action that fixes it, as buttons (keyboard reachable).
    fn empty_state(&mut self, ui: &mut Ui, dialog_open: bool) {
        let l = lang::of(ui.ctx());
        let filtered = !self.filter.search.is_empty() || self.filter.system.is_some();
        let (title, hint) = if self.games.is_empty() {
            if self.scan.is_some() {
                (text::EMPTY_LIBRARY.get(l), String::new())
            } else if self.config.library.roots.is_empty() {
                (
                    text::EMPTY_LIBRARY.get(l),
                    text::empty_hint(l, &self.dirs.root.join("roms")),
                )
            } else {
                (
                    text::EMPTY_NO_FILES.get(l),
                    text::EMPTY_NO_FILES_HINT.get(l).to_owned(),
                )
            }
        } else if filtered {
            (text::NO_MATCH.get(l), text::NO_MATCH_HINT.get(l).to_owned())
        } else if self.view == View::Favorites {
            (
                text::EMPTY_FAVORITES.get(l),
                text::EMPTY_FAVORITES_HINT.get(l).to_owned(),
            )
        } else {
            (
                text::EMPTY_RECENT.get(l),
                text::EMPTY_RECENT_HINT.get(l).to_owned(),
            )
        };
        let no_games = self.games.is_empty();
        let scanning = self.scan.is_some();
        let (mut clear, mut settings, mut scan, mut cores) = (false, false, false, false);
        let mut buttons = Vec::new();
        ui.add_space(theme::SP_L * 2.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(title)
                    .size(theme::FONT_SECTION)
                    .color(theme::TEXT),
            );
            if scanning && no_games {
                ui.label(RichText::new(text::scan_running(l, 0, 0)).color(theme::TEXT_WEAK));
            } else {
                ui.label(RichText::new(hint).color(theme::TEXT_WEAK));
                if no_games {
                    ui.label(RichText::new(text::EMPTY_CORES_HINT.get(l)).color(theme::TEXT_WEAK));
                }
            }
            ui.add_space(theme::SP_M);
            ui.horizontal(|ui| {
                // Centre the button row without a fixed width.
                ui.add_space((ui.available_width() / 2.0 - 160.0).max(0.0));
                if no_games {
                    if self.config.library.roots.is_empty() {
                        let button = ui.button(text::EMPTY_ADD_FOLDER.get(l));
                        settings = button.clicked();
                        buttons.push(button);
                    }
                    let label = if self.config.library.roots.is_empty() {
                        text::EMPTY_SCAN.get(l)
                    } else {
                        text::EMPTY_RESCAN.get(l)
                    };
                    let button = ui.add_enabled(!scanning, egui::Button::new(label));
                    scan = button.clicked();
                    buttons.push(button);
                    let button = ui.button(text::EMPTY_CORES_BUTTON.get(l));
                    cores = button.clicked();
                    buttons.push(button);
                } else if filtered {
                    let button = ui.button(text::NO_MATCH_CLEAR.get(l));
                    clear = button.clicked();
                    buttons.push(button);
                }
            });
        });
        if !dialog_open {
            self.empty_state_focus(ui, &buttons);
        }
        if clear {
            self.filter.search.clear();
            self.filter.system = None;
            self.refilter(None);
        }
        if settings {
            self.open_settings(SettingsTab::Games);
        }
        if scan {
            self.start_scan(ui.ctx());
        }
        if cores {
            self.open_cores(CoresTab::Cores);
        }
    }

    /// The buttons of the empty grid stand for the grid: a pad without focus would have no way out.
    fn empty_state_focus(&mut self, ui: &Ui, buttons: &[Response]) {
        let nothing_focused = ui.memory(|m| m.focused().is_none());
        let arrow = ui.input(|i| ARROWS.iter().any(|&key| i.key_pressed(key)));
        if self.focus == Some(Focus::Grid) || (nothing_focused && arrow) {
            self.focus = None;
            if let Some(first) = buttons.iter().find(|b| b.enabled()) {
                first.request_focus();
                ui.memory_mut(|m| m.move_focus(FocusDirection::None));
            } else if nothing_focused {
                self.focus = Some(Focus::Bar);
                ui.ctx().request_repaint();
            }
        } else if buttons.iter().any(Response::has_focus) {
            self.drop_held(ui, &UP_DOWN);
            if take_arrow(ui, Key::ArrowUp) {
                self.focus = Some(Focus::Bar);
            } else if take_arrow(ui, Key::ArrowDown) {
                self.focus = Some(Focus::Pane);
            }
        }
        self.empty_focus = buttons.iter().find(|b| b.has_focus()).map(|b| b.id);
    }

    fn grid(&mut self, ui: &mut Ui, dialog_open: bool) {
        let l = lang::of(ui.ctx());
        if self.visible.is_empty() {
            self.empty_state(ui, dialog_open);
            return;
        }
        // The games arrive (scan, filters cleared) while a button of the empty grid has the focus: it was for them.
        if let Some(button) = self.empty_focus.take()
            && ui.memory(|m| m.has_focus(button))
        {
            self.focus = Some(Focus::Grid);
        }
        let width = ui.available_width();
        self.columns = grid::columns_for(width, CARD_W, GAP);
        let rows = self.visible.len().div_ceil(self.columns);
        let row_step = CARD_H + ui.spacing().item_spacing.y;

        // Focus widget over the whole grid; it never takes clicks (cards do).
        let grid_id = grid_focus_id();
        let focus_resp = ui.interact(
            ui.available_rect_before_wrap(),
            grid_id,
            Sense::focusable_noninteractive(),
        );
        if self.focus == Some(Focus::Grid) && !dialog_open {
            focus_resp.request_focus();
            self.focus = None;
        }
        let nothing_focused = ui.memory(|m| m.focused().is_none());
        let focused = focus_resp.has_focus();
        if focused {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    grid_id,
                    EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..EventFilter::default()
                    },
                );
            });
        }
        // An open menu has the keys.
        let menu_open = Popup::is_any_open(ui.ctx());
        if !dialog_open && !menu_open && (focused || nothing_focused) {
            let page = self.page_rows;
            let (navs, enter, fav, programs, reset, mark, cores) = ui.input(|i| {
                let mut navs = Vec::new();
                for (key, nav) in [
                    (Key::ArrowLeft, Nav::Left),
                    (Key::ArrowRight, Nav::Right),
                    (Key::ArrowUp, Nav::Up),
                    (Key::ArrowDown, Nav::Down),
                    (Key::PageUp, Nav::PageUp),
                    (Key::PageDown, Nav::PageDown),
                    (Key::Home, Nav::Home),
                    (Key::End, Nav::End),
                ] {
                    if i.key_pressed(key) {
                        navs.push(nav);
                    }
                }
                (
                    navs,
                    focused && (i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)),
                    focused && i.key_pressed(Key::F) && i.modifiers.is_none(),
                    focused && i.key_pressed(Key::P) && i.modifiers.is_none(),
                    focused && i.key_pressed(Key::R) && i.modifiers.is_none(),
                    focused && i.key_pressed(Key::X) && i.modifiers.is_none(),
                    focused && i.key_pressed(Key::C) && i.modifiers.is_none(),
                )
            });
            if !navs.is_empty() {
                if !focused {
                    focus_resp.request_focus();
                }
                // The filter above is not set yet in the first frame of the focus: egui would move it.
                ui.memory_mut(|m| m.move_focus(FocusDirection::None));
            }
            for nav in navs {
                let edge = grid::leaves(self.selected, self.visible.len(), self.columns, nav);
                if focused && edge {
                    // Held, an arrow stops at the edge.
                    let key = if nav == Nav::Up {
                        Key::ArrowUp
                    } else {
                        Key::ArrowDown
                    };
                    if !self.new_arrow(ui, key) {
                        break;
                    }
                    self.focus = Some(if nav == Nav::Up {
                        Focus::Bar
                    } else {
                        Focus::Pane
                    });
                    ui.ctx().request_repaint();
                    break;
                }
                self.selected =
                    grid::step(self.selected, self.visible.len(), self.columns, page, nav);
                self.scroll_to_selected = true;
            }
            if enter {
                self.launch_selected();
            }
            if fav {
                self.toggle_favorite();
            }
            if programs {
                self.open_programs();
            }
            if reset {
                self.reset_selected_cover();
            }
            if mark {
                self.toggle_cd32x();
            }
            if cores {
                self.open_arcade_cores();
            }
        }

        let mut area = ScrollArea::vertical()
            .id_salt("library-grid")
            .auto_shrink([false, false]);
        #[allow(clippy::cast_precision_loss)] // row counts are small
        let top = (self.selected / self.columns) as f32 * row_step;
        let height = ui.available_height();
        // The pane was folded, unfolded or says something else: a selected game that was in sight stays there.
        let resized = (height - self.grid_height).abs() > 0.5
            && top >= self.grid_offset - 0.5
            && top + CARD_H <= self.grid_offset + self.grid_height + 0.5;
        if (std::mem::take(&mut self.scroll_to_selected) || resized) && self.grid_height > 0.0 {
            let mut offset = self.grid_offset;
            if top < offset {
                offset = top;
            } else if top + CARD_H > offset + height {
                offset = top + CARD_H - height;
            }
            area = area.vertical_scroll_offset(offset.max(0.0));
        }
        let mut clicked = None;
        let mut double = false;
        let mut infos_pos = None;
        let mut reset_pos = None;
        let mut mark_pos = None;
        let mut cores_pos = None;
        let mut card_menu = Vec::new();
        let mut on_screen = Vec::new();
        let out = area.show_rows(ui, CARD_H, rows, |ui, range| {
            for row in range {
                let (row_rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), CARD_H), Sense::hover());
                for col in 0..self.columns {
                    let pos = row * self.columns + col;
                    let Some(&gi) = self.visible.get(pos) else {
                        break;
                    };
                    #[allow(clippy::cast_precision_loss)]
                    let x = row_rect.left() + col as f32 * (CARD_W + GAP);
                    let rect = Rect::from_min_size(pos2(x, row_rect.top()), vec2(CARD_W, CARD_H));
                    let game = &self.games[gi];
                    on_screen.push(game.id);
                    // Not focusable: the grid has the focus for all of them.
                    let resp =
                        ui.interact(rect, Id::unique(("library-card", game.id)), Sense::CLICK);
                    if resp.clicked() {
                        clicked = Some(pos);
                    }
                    if resp.double_clicked() {
                        clicked = Some(pos);
                        double = true;
                    }
                    if resp.secondary_clicked() {
                        clicked = Some(pos);
                    }
                    // One menu for every card (design v7.5 §3, v8.3 §5, v8.5 §7): the window, the cores of an arcade
                    // game, the cover, then the CD 32X mark when offered.
                    let manual = &self.config.library.cd32x;
                    let toggle = cd32x::can_toggle(game, manual)
                        .then(|| cd32x::cd32x_mark(game, manual) == Cd32xMark::Manual);
                    resp.context_menu(|ui| {
                        let infos = ui.button(super::home_text::INFOS.get(l));
                        // Just opened, here or on another card.
                        if !self.card_menu.contains(&infos.id) {
                            infos.request_focus();
                        }
                        card_menu.push(infos.id);
                        if infos.clicked() {
                            infos_pos = Some(pos);
                            ui.close();
                        }
                        if self.arcade_pick(game.id).is_some() {
                            let cores = ui.button(super::arcade_text::LAUNCH_WITH.get(l));
                            card_menu.push(cores.id);
                            if cores.clicked() {
                                cores_pos = Some(pos);
                                ui.close();
                            }
                        }
                        let reset = ui.button(text::COVER_RESET.get(l));
                        card_menu.push(reset.id);
                        if reset.clicked() {
                            reset_pos = Some(pos);
                            ui.close();
                        }
                        if let Some(marked) = toggle {
                            let label = if marked {
                                text::CD32X_MENU_OFF.get(l)
                            } else {
                                text::CD32X_MENU_ON.get(l)
                            };
                            let mark = ui.button(label);
                            card_menu.push(mark.id);
                            if mark.clicked() {
                                mark_pos = Some(pos);
                                ui.close();
                            }
                        }
                        // Nothing beside the entries.
                        take_arrow(ui, Key::ArrowLeft);
                        take_arrow(ui, Key::ArrowRight);
                    });
                    let mut badges = grid::badges(game, manual);
                    badges.extend(self.arcade_mark(game.id).map(|mark| mark.get(l)));
                    let texture = self.covers.texture(ui.ctx(), game);
                    paint_card(
                        ui,
                        rect,
                        game,
                        &badges,
                        texture.as_ref(),
                        pos == self.selected,
                        focused,
                    );
                }
            }
        });
        let open = !card_menu.is_empty();
        let escape = open && ui.input(|i| i.key_pressed(Key::Escape));
        // Closed by a click elsewhere: the grid takes the focus, unless the click gave it to something.
        let left = !open
            && !self.card_menu.is_empty()
            && ui.memory(|m| m.focused().is_none_or(|id| self.card_menu.contains(&id)));
        self.card_menu = card_menu;
        let chosen = infos_pos.or(cores_pos).or(reset_pos).or(mark_pos);
        if escape || left || chosen.is_some() {
            self.card_menu.clear();
            focus_resp.request_focus();
            ui.ctx().request_repaint();
        }
        self.grid_offset = out.state.clamped_offset().y;
        self.grid_height = out.inner_rect.height();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // small positive
        {
            self.page_rows = ((self.grid_height / row_step).floor() as usize).max(1);
        }
        self.covers.visible(&on_screen);
        if let Some(pos) = infos_pos {
            self.selected = pos;
            self.open_infos();
        }
        if let Some(pos) = cores_pos {
            self.selected = pos;
            self.open_arcade_cores();
        }
        if let Some(pos) = reset_pos {
            self.selected = pos;
            self.reset_selected_cover();
        }
        if let Some(pos) = mark_pos {
            self.selected = pos;
            self.toggle_cd32x();
        }
        if let Some(pos) = clicked {
            self.selected = pos;
            // Unless the click opened the menu of the card, whose first entry has the focus.
            if !open {
                focus_resp.request_focus();
            }
            if double {
                self.launch_selected();
            }
        }
    }
}

impl LibraryUi {
    /// `false`: `key` is held since an earlier frame, on the keyboard or on the pad.
    fn new_arrow(&self, ui: &Ui, key: Key) -> bool {
        !self.nav_repeat && new_press(ui, key)
    }

    /// A held arrow does not leave the zone or the button it is in: its repeats are taken and do nothing.
    pub(super) fn drop_held(&self, ui: &Ui, keys: &[Key]) {
        for &key in keys {
            if !self.new_arrow(ui, key) {
                take_arrow(ui, key);
            }
        }
    }
}

const UP_DOWN: [Key; 2] = [Key::ArrowUp, Key::ArrowDown];

fn grid_focus_id() -> Id {
    Id::unique("library-grid-focus")
}

/// Tab without Shift: `consume_key` would take Shift+Tab too.
fn take_plain_tab(ui: &Ui) -> bool {
    ui.input_mut(|i| {
        let before = i.events.len();
        i.events.retain(|e| {
            !matches!(e, egui::Event::Key { key: Key::Tab, pressed: true, modifiers, .. } if modifiers.is_none())
        });
        i.events.len() < before
    })
}

/// `key` was pressed in this frame, not repeated by the keyboard.
fn new_press(ui: &Ui, key: Key) -> bool {
    ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(e, egui::Event::Key { key: k, pressed: true, repeat: false, .. } if *k == key)
        })
    })
}

/// An arrow for the widget that has the focus: nobody else sees it, and egui does not move the focus with it.
pub(crate) fn take_arrow(ui: &Ui, key: Key) -> bool {
    let pressed = ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    if pressed {
        ui.memory_mut(|m| m.move_focus(FocusDirection::None));
        ui.ctx().request_repaint();
    }
    pressed
}

/// Left / Right from `row[at]` to the next button that can be used; they stop at the ends.
pub(super) fn step_aside(ui: &Ui, row: &[Response], at: usize) {
    if take_arrow(ui, Key::ArrowLeft)
        && let Some(button) = row[..at].iter().rev().find(|b| b.enabled())
    {
        button.request_focus();
    } else if take_arrow(ui, Key::ArrowRight)
        && let Some(button) = row[at + 1..].iter().find(|b| b.enabled())
    {
        button.request_focus();
    }
}

/// One row of the systems column: name left, count right; focusable, so reachable with Tab.
/// Id of a sidebar entry: `None` for « Toutes », else the system id. Stable, so tests find the entry.
pub(super) fn system_entry_id(system: Option<&str>) -> egui::Id {
    egui::Id::unique(("library-system-entry", system))
}

fn system_entry(
    ui: &mut Ui,
    id: egui::Id,
    selected: bool,
    name: &str,
    count: usize,
    color: Option<Color32>,
) -> egui::Response {
    let (_, rect) = ui.allocate_space(vec2(
        ui.available_width(),
        theme::FONT_BODY + 2.0 * theme::SP_S,
    ));
    let resp = ui.interact(rect, id, Sense::click());
    let painter = ui.painter_at(rect.expand(theme::FOCUS_WIDTH));
    let radius = CornerRadius::same(theme::RADIUS);
    if selected {
        painter.rect_filled(rect, radius, theme::ACCENT_DIM);
    } else if resp.hovered() {
        painter.rect_filled(rect, radius, theme::CARD_HOVER);
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(theme::FOCUS_WIDTH, theme::ACCENT),
            StrokeKind::Inside,
        );
    }
    let mid = rect.left_center() + vec2(theme::SP_S + 4.0, 0.0);
    if let Some(color) = color {
        theme::badge(&painter, mid, 4.0, color);
    }
    let fg = if selected {
        Color32::WHITE
    } else {
        theme::TEXT
    };
    let count_galley = painter.layout_no_wrap(
        count.to_string(),
        FontId::proportional(theme::FONT_SMALL),
        theme::TEXT_WEAK,
    );
    let count_w = count_galley.size().x;
    let name_x = rect.left() + theme::SP_S + 14.0;
    let mut job = egui::text::LayoutJob::simple(
        name.to_owned(),
        FontId::proportional(theme::FONT_BODY),
        fg,
        (rect.right() - theme::SP_S - count_w - theme::SP_XS - name_x).max(10.0),
    );
    job.wrap.max_rows = 1;
    let name_galley = painter.layout_job(job);
    painter.galley(
        pos2(name_x, mid.y - name_galley.size().y / 2.0),
        name_galley,
        fg,
    );
    painter.galley(
        pos2(
            rect.right() - theme::SP_S - count_w,
            mid.y - count_galley.size().y / 2.0,
        ),
        count_galley,
        theme::TEXT_WEAK,
    );
    resp
}

impl LibraryUi {
    /// Help line about the « CD 32X » mark of the selected game: the invitation (ADR 0024 §4) or the key.
    pub(super) fn cd32x_help(&self) -> Option<Tr> {
        let game = self.selected_game()?;
        let manual = &self.config.library.cd32x;
        if !cd32x::can_toggle(game, manual) {
            return None;
        }
        Some(if cd32x::invites_marking(game, manual) {
            text::CD32X_INVITE
        } else if cd32x::cd32x_mark(game, manual) == Cd32xMark::Manual {
            text::CD32X_KEY_OFF
        } else {
            text::CD32X_KEY_ON
        })
    }
}

fn paint_card(
    ui: &Ui,
    rect: Rect,
    game: &emu_library::Game,
    badges: &[&str],
    texture: Option<&egui::TextureHandle>,
    selected: bool,
    focused: bool,
) {
    let painter = ui.painter_at(rect.expand(theme::FOCUS_WIDTH + 2.0));
    let cover = Rect::from_min_size(rect.min, vec2(rect.width(), COVER_H));
    let radius = CornerRadius::same(theme::RADIUS);
    let hovered = ui.rect_contains_pointer(rect);
    painter.rect_filled(rect, radius, theme::card_fill(selected || hovered));
    match texture {
        Some(t) => {
            painter.image(
                t.id(),
                fit_rect(cover, t.size_vec2()),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            let galley = painter.layout_no_wrap(
                theme::initials(&game.title),
                FontId::proportional(36.0),
                theme::TEXT_WEAK,
            );
            painter.galley(
                cover.center() - galley.size() / 2.0,
                galley,
                theme::TEXT_WEAK,
            );
            let system =
                emu_library::system(&game.system).map_or(game.system.as_str(), |s| &s.name);
            let badge = pos2(cover.left() + theme::SP_M, cover.bottom() - theme::SP_M);
            theme::badge(&painter, badge, 5.0, theme::system_color(&game.system));
            let label = painter.layout_no_wrap(
                system.to_owned(),
                FontId::proportional(theme::FONT_SMALL),
                theme::TEXT_WEAK,
            );
            painter.galley(
                pos2(badge.x + 10.0, badge.y - label.size().y / 2.0),
                label,
                theme::TEXT_WEAK,
            );
        }
    }
    if game.favorite {
        painter.text(
            cover.right_top() + Vec2::new(-8.0, 6.0),
            Align2::RIGHT_TOP,
            FAVORITE_MARK,
            FontId::proportional(18.0),
            theme::WARN,
        );
    }
    let mut left = cover.left_top() + Vec2::splat(theme::SP_XS + 2.0);
    for label in badges {
        left.x += paint_badge(&painter, left, label) + theme::SP_XS;
    }
    let mut job = egui::text::LayoutJob::simple(
        text::game_title(&game.title),
        FontId::proportional(13.0),
        theme::TEXT,
        rect.width() - 2.0 * theme::SP_XS,
    );
    job.wrap.max_rows = 2;
    job.halign = egui::Align::Center;
    let galley = painter.layout_job(job);
    painter.galley(
        pos2(rect.center().x, cover.bottom() + theme::SP_XS),
        galley,
        theme::TEXT,
    );
    if selected {
        // Same accent whether or not the grid has focus; an unfocused grid gets the dimmer shade.
        let color = if focused {
            theme::ACCENT
        } else {
            theme::ACCENT_DIM
        };
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(theme::FOCUS_WIDTH, color),
            StrokeKind::Outside,
        );
    }
}

/// Small framed label (theme tokens) with its top-left corner at `at`; returns its width.
fn paint_badge(painter: &egui::Painter, at: egui::Pos2, label: &str) -> f32 {
    let galley = painter.layout_no_wrap(
        label.to_owned(),
        FontId::proportional(theme::FONT_SMALL),
        theme::TEXT,
    );
    let pad = vec2(theme::SP_XS + 1.0, 2.0);
    let rect = Rect::from_min_size(at, galley.size() + 2.0 * pad);
    painter.rect_filled(
        rect,
        CornerRadius::same(theme::RADIUS / 2),
        theme::ACCENT_DIM,
    );
    painter.galley(at + pad, galley, theme::TEXT);
    rect.width()
}

/// Largest rectangle of `size`'s aspect ratio centred in `frame`.
pub(super) fn fit_rect(frame: Rect, size: Vec2) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return frame;
    }
    let scale = (frame.width() / size.x).min(frame.height() / size.y);
    Rect::from_center_size(frame.center(), size * scale)
}
