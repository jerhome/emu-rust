//! Library settings: ROM folders, scan, DAT import, cover sources, credentials, link to the cores screen.
//! Secrets are never pre-filled nor shown: « défini / non défini » with « Modifier » (masked field) and
//! « Effacer ». Changes are written by `Config::save` (0600, atomic) on « Enregistrer » and when leaving.

use std::path::PathBuf;

use egui::{Button, Key, RichText, ScrollArea, TextEdit, Ui};
use emu_assets::Secret;
use emu_library::{SystemInfo, systems};

use super::{Level, LibraryUi, Page, text, weak};
use crate::config_library::{IgdbConfig, MIN_ARCHIVE_CACHE_MB, ScreenScraperConfig};
use crate::cores_ui::text::field_label;
use crate::lang::{self, Message, Tr};
use crate::ui::tabs::{self, SettingsTab, Tab};

const KNOWN_SOURCES: [&str; 3] = ["libretro", "screenscraper", "igdb"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum SecretField {
    SsDevPassword,
    SsPassword,
    IgdbSecret,
}

#[derive(Default)]
pub(super) struct State {
    pub focus_first: bool,
    /// Tab shown; kept while the program runs.
    pub(super) tab: SettingsTab,
    new_root: String,
    dat_path: String,
    /// 0 = automatic detection, else `dat_systems()[n - 1]`.
    dat_system: usize,
    pub(super) editing: Option<SecretField>,
    /// Masked input of the secret being edited; cleared as soon as it is stored or cancelled.
    pub(super) secret_buf: String,
    focus_secret: bool,
    pub(super) dirty: bool,
    /// « Réinitialiser toutes les jaquettes » waits for an explicit confirmation.
    pub(super) reset_all_confirm: bool,
    focus_reset_no: bool,
    /// File system and database reads, refreshed when the page opens and after each action (not per frame).
    root_exists: Vec<bool>,
    /// `(system name, (entries, date of the import))`, `None` = no DAT.
    dat_rows: Vec<(String, Option<(u64, String)>)>,
    /// Last context the page was drawn with: lets `leave_settings` wipe the secret field's egui state.
    ctx: Option<egui::Context>,
}

/// The systems a DAT can be given to: all but the arcade machine, which has lists instead.
fn dat_systems() -> Vec<&'static SystemInfo> {
    systems().iter().filter(|s| !s.is_arcade()).collect()
}

const SECRET_FIELDS: [SecretField; 3] = [
    SecretField::SsDevPassword,
    SecretField::SsPassword,
    SecretField::IgdbSecret,
];

pub(super) fn secret_edit_id(field: SecretField) -> egui::Id {
    egui::Id::unique(("library-secret-edit", field))
}

/// egui keeps a `TextEditState` per field (cursor and undo history, i.e. copies of the typed text): dropped as
/// soon as the input is validated or cancelled.
pub(super) fn forget_secret_edits(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        for field in SECRET_FIELDS {
            d.remove::<egui::text_edit::TextEditState>(secret_edit_id(field));
        }
    });
}

/// Every known source, in configured order, with its enabled flag (unknown names dropped).
pub(super) fn source_rows(configured: &[String]) -> Vec<(String, bool)> {
    let mut rows: Vec<(String, bool)> = configured
        .iter()
        .filter(|s| KNOWN_SOURCES.contains(&s.as_str()))
        .map(|s| (s.clone(), true))
        .collect();
    rows.dedup();
    for k in KNOWN_SOURCES {
        if !rows.iter().any(|(s, _)| s == k) {
            rows.push((k.to_owned(), false));
        }
    }
    rows
}

pub(super) fn sources_from_rows(rows: &[(String, bool)]) -> Vec<String> {
    rows.iter()
        .filter(|(_, on)| *on)
        .map(|(s, _)| s.clone())
        .collect()
}

pub(super) fn secret_label(s: &Secret) -> Tr {
    if s.is_empty() {
        text::SECRET_UNSET
    } else {
        text::SECRET_SET
    }
}

/// Manual anchors targeted by the « ? » buttons (checked against the manual by a test).
pub(super) mod help_anchor {
    pub const ROMS: &str = "rom-folder";
    pub const SETTINGS: &str = "settings";
    pub const IN_GAME: &str = "in-game";
    pub const PADS: &str = "controllers";
    pub const CUSTOM: &str = "custom-systems";
    #[cfg(test)]
    pub const ALL: [&str; 5] = [ROMS, SETTINGS, IN_GAME, PADS, CUSTOM];
}

impl LibraryUi {
    /// Section title followed by a small « ? » button that opens the matching manual section.
    pub(super) fn section_title(&mut self, ui: &mut Ui, title: &str, anchor: &str) {
        let l = lang::of(ui.ctx());
        let mut help = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(title).strong());
            help = ui
                .add(Button::new(RichText::new(text::HELP_MARK.get(l)).small()).small())
                .on_hover_text(text::HELP_HINT.get(l))
                .clicked();
        });
        if help {
            self.leave_settings();
            self.open_help(Some(anchor));
        }
    }

    pub(super) fn secret_mut(&mut self, field: SecretField) -> &mut Secret {
        let creds = &mut self.config.credentials;
        match field {
            SecretField::SsDevPassword => {
                &mut creds
                    .screenscraper
                    .get_or_insert_with(ScreenScraperConfig::default)
                    .dev_password
            }
            SecretField::SsPassword => {
                &mut creds
                    .screenscraper
                    .get_or_insert_with(ScreenScraperConfig::default)
                    .password
            }
            SecretField::IgdbSecret => {
                &mut creds
                    .igdb
                    .get_or_insert_with(IgdbConfig::default)
                    .client_secret
            }
        }
    }

    fn end_secret_edit(&mut self) {
        self.settings.secret_buf.clear();
        self.settings.editing = None;
        if let Some(ctx) = &self.settings.ctx {
            forget_secret_edits(ctx);
        }
    }

    /// Takes the password typed in `field`; no copy is kept.
    fn take_secret_edit(&mut self, field: SecretField) {
        let value = std::mem::take(&mut self.settings.secret_buf);
        *self.secret_mut(field) = Secret::new(value);
        self.end_secret_edit();
        self.settings.dirty = true;
    }

    pub(super) fn leave_settings(&mut self) {
        self.end_secret_edit();
        // Its screen is in one tab, and it turns the row of tabs off.
        self.cancel_pad_learning();
        if std::mem::take(&mut self.settings.dirty) {
            self.save_config();
        }
        self.covers.configure(&self.config);
    }

    /// Re-reads what the page shows from disk and the database.
    pub(super) fn refresh_settings_cache(&mut self) {
        self.refresh_dos_cache();
        self.refresh_custom_systems();
        self.settings.root_exists = self
            .config
            .library
            .roots
            .iter()
            .map(|r| r.is_dir())
            .collect();
        self.settings.dat_rows = match &self.db {
            Some(db) => dat_systems()
                .into_iter()
                .map(|s| {
                    let info = db.dat_info(&s.id).ok().flatten().map(|info| {
                        let date = crate::ui::text::format_unix_utc(
                            u64::try_from(info.imported_unix).unwrap_or(0),
                        );
                        (info.entries, date)
                    });
                    (s.name.clone(), info)
                })
                .collect(),
            None => Vec::new(),
        };
    }

    /// Something is drawn over the page and has the keyboard.
    fn window_open(&self) -> bool {
        self.dialog.is_some()
            || self.cores.import.is_active()
            || self.snapshot_busy()
            || self.preparing()
            || self.custom_trying()
            || self.programs_open()
    }

    pub(super) fn settings_page(&mut self, ui: &mut Ui) {
        let l = lang::of(ui.ctx());
        let ctx = ui.ctx().clone();
        self.settings.ctx = Some(ctx.clone());
        let escape = self.dialog.is_none() && ui.input(|i| i.key_pressed(Key::Escape));
        egui::Panel::bottom("settings-status").show(ui, |ui| {
            let enabled = self.dialog.is_none();
            self.pad_notice_line(ui, enabled);
            self.status_line(ui);
            weak(ui, text::SETTINGS_HINT.get(l));
        });
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                let back = ui.button(crate::ui::text::BACK.get(l));
                if std::mem::take(&mut self.settings.focus_first) {
                    back.request_focus();
                }
                if back.clicked() {
                    self.leave_settings();
                    self.set_page(Page::Home);
                }
                if ui
                    .add_enabled(!self.capture, Button::new(text::SAVE.get(l)))
                    .clicked()
                {
                    // A password typed but not confirmed, in whatever tab; an empty field removes nothing.
                    if let Some(field) = self.settings.editing
                        && !self.settings.secret_buf.is_empty()
                    {
                        self.take_secret_edit(field);
                    }
                    self.settings.dirty = false;
                    self.save_config();
                }
                if ui.button(text::CORES_LINK.get(l)).clicked() {
                    self.leave_settings();
                    self.set_page(Page::Cores);
                }
                if ui.button(text::JOURNAL_LINK.get(l)).clicked() {
                    self.leave_settings();
                    self.open_journal();
                }
                ui.heading(text::SETTINGS_TITLE.get(l));
            });
            if self.config.is_locked() {
                ui.colored_label(super::WARNING, text::LOCKED.get(l));
            }
            let all = SettingsTab::ALL.map(|id| Tab {
                id,
                label: id.label(),
                signal: 0,
            });
            let enabled = !self.window_open() && !self.pad_learning();
            // What was changed or typed is in `config` and `settings`: nothing to save nor to drop here.
            if let Some(tab) = tabs::bar(ui, "settings", &all, self.settings.tab, enabled) {
                self.settings.tab = tab;
            }
            ui.separator();
            ScrollArea::vertical()
                .id_salt(self.settings.tab)
                .auto_shrink([false, false])
                .show(ui, |ui| match self.settings.tab {
                    SettingsTab::Games => {
                        self.roots_section(ui, &ctx);
                        ui.separator();
                        self.dat_section(ui, &ctx);
                    }
                    SettingsTab::Covers => {
                        self.covers_section(ui);
                        ui.separator();
                        self.credentials_section(ui);
                    }
                    SettingsTab::Pads => self.gamepad_section(ui),
                    SettingsTab::Computers => self.computers_section(ui),
                    SettingsTab::Storage => {
                        self.archive_cache_section(ui);
                        ui.separator();
                        self.dos_cache_section(ui);
                    }
                    SettingsTab::Custom => self.custom_systems_section(ui, &ctx),
                    SettingsTab::App => self.app_section(ui),
                });
        });
        if escape {
            if self.cancel_pad_learning() {
                // Remap cancelled: stay on the page.
            } else if self.settings.tab == SettingsTab::Covers && self.settings.editing.is_some() {
                self.end_secret_edit();
            } else if self.settings.tab == SettingsTab::Storage && self.extracted_discs.refuse() {
                // The question about the extracted CDs is over: stay on the page.
            } else {
                self.leave_settings();
                self.set_page(Page::Home);
            }
        }
    }

    fn roots_section(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let l = lang::of(ui.ctx());
        self.section_title(ui, text::ROOTS.get(l), help_anchor::ROMS);
        let fixed = self.dirs.root.join("roms");
        ui.horizontal(|ui| {
            ui.label(RichText::new(fixed.display().to_string()).monospace());
            weak(ui, text::ROOT_FIXED.get(l));
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.capture,
                    Button::new(super::tidy::text::CREATE_FOLDERS.get(l)),
                )
                .clicked()
            {
                self.create_system_folders();
            }
            if ui.button(super::tidy::text::OPEN_TIDY.get(l)).clicked() {
                self.start_tidy(ctx);
            }
        });
        weak(ui, super::tidy::text::TIDY_SETTINGS_NOTE.get(l));
        let mut remove = None;
        for (i, root) in self.config.library.roots.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(root.display().to_string()).monospace());
                if !self.settings.root_exists.get(i).copied().unwrap_or(true) {
                    ui.colored_label(super::WARNING, text::ROOT_MISSING.get(l));
                }
                if ui.button(text::ROOT_REMOVE.get(l)).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.config.library.roots.remove(i);
            self.settings.dirty = true;
            self.refresh_settings_cache();
        }
        ui.horizontal(|ui| {
            let edit = ui.add(
                TextEdit::singleline(&mut self.settings.new_root)
                    .hint_text(text::ROOT_HINT.get(l))
                    .desired_width(380.0),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let add = ui.add_enabled(
                !self.settings.new_root.trim().is_empty(),
                Button::new(text::ROOT_ADD.get(l)),
            );
            if (add.clicked() || enter) && !self.settings.new_root.trim().is_empty() {
                let path = PathBuf::from(self.settings.new_root.trim());
                let path = std::path::absolute(&path).unwrap_or(path);
                if path == fixed || self.config.library.roots.contains(&path) {
                    let path = path.display().to_string();
                    self.set_status(
                        Message::new(|l| text::root_duplicate(l, &path)),
                        Level::Warn,
                    );
                } else {
                    self.config.library.roots.push(path);
                    self.settings.dirty = true;
                    self.refresh_settings_cache();
                }
                self.settings.new_root.clear();
            }
        });
        if ui
            .checkbox(
                &mut self.config.library.scan_on_start,
                text::SCAN_ON_START.get(l),
            )
            .changed()
        {
            self.settings.dirty = true;
        }
        if ui
            .add_enabled(
                self.scan.is_none() && self.db.is_some() && !self.capture,
                Button::new(text::SCAN_NOW.get(l)),
            )
            .clicked()
        {
            if std::mem::take(&mut self.settings.dirty) {
                self.save_config();
            }
            self.start_scan(ctx);
        }
    }

    fn dat_section(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let l = lang::of(ui.ctx());
        self.section_title(ui, text::DAT_TITLE.get(l), help_anchor::SETTINGS);
        if !self.settings.dat_rows.is_empty() {
            egui::Grid::new("dat-info").num_columns(2).show(ui, |ui| {
                for (name, info) in &self.settings.dat_rows {
                    ui.label(name);
                    match info {
                        Some((entries, date)) => {
                            ui.label(text::dat_info(l, *entries, date));
                        }
                        None => weak(ui, text::DAT_NONE.get(l)),
                    }
                    ui.end_row();
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.settings.dat_path)
                    .hint_text(text::DAT_PATH_HINT.get(l))
                    .desired_width(380.0),
            );
        });
        ui.horizontal(|ui| {
            ui.label(field_label(l, text::DAT_SYSTEM.get(l)));
            let n = dat_systems().len() + 1;
            if ui.button("<").clicked() {
                self.settings.dat_system = (self.settings.dat_system + n - 1) % n;
            }
            let current = match self.settings.dat_system {
                0 => text::DAT_AUTO.get(l).to_owned(),
                i => dat_systems()[i - 1].name.clone(),
            };
            ui.label(current);
            if ui.button(">").clicked() {
                self.settings.dat_system = (self.settings.dat_system + 1) % n;
            }
        });
        ui.horizontal(|ui| {
            let ready = !self.settings.dat_path.trim().is_empty()
                && self.dat.is_none()
                && self.db.is_some()
                && !self.capture;
            if ui
                .add_enabled(ready, Button::new(text::DAT_IMPORT.get(l)))
                .clicked()
            {
                let system = match self.settings.dat_system {
                    0 => None,
                    i => Some(dat_systems()[i - 1].id.clone()),
                };
                let path = PathBuf::from(self.settings.dat_path.trim());
                self.start_dat_import(ctx, path, system);
            }
            if self.dat.is_some() {
                ui.spinner();
            }
            if ui
                .add_enabled(
                    self.dat_download.is_none() && self.db.is_some() && !self.capture,
                    Button::new(text::DAT_DOWNLOAD.get(l)),
                )
                .clicked()
            {
                self.start_dat_download(ctx);
            }
            if self.dat_download.is_some() {
                ui.spinner();
            }
        });
        weak(ui, text::DAT_DOWNLOAD_NOTE.get(l));
    }

    fn covers_section(&mut self, ui: &mut Ui) {
        let l = lang::of(ui.ctx());
        self.section_title(ui, text::COVERS_TITLE.get(l), help_anchor::SETTINGS);
        if ui
            .checkbox(
                &mut self.config.covers.download,
                text::COVERS_DOWNLOAD.get(l),
            )
            .changed()
        {
            self.settings.dirty = true;
        }
        let mut rows = source_rows(&self.config.covers.sources);
        let mut changed = false;
        let count = rows.len();
        let mut swap = None;
        for (i, (name, on)) in rows.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let label = text::source_name(name).to_owned();
                if ui.checkbox(on, label).changed() {
                    changed = true;
                }
                if ui
                    .add_enabled(i > 0, Button::new(text::SOURCE_UP.get(l)))
                    .clicked()
                {
                    swap = Some((i - 1, i));
                }
                if ui
                    .add_enabled(i + 1 < count, Button::new(text::SOURCE_DOWN.get(l)))
                    .clicked()
                {
                    swap = Some((i, i + 1));
                }
            });
        }
        if let Some((a, b)) = swap {
            rows.swap(a, b);
            changed = true;
        }
        if changed {
            self.config.covers.sources = sources_from_rows(&rows);
            self.settings.dirty = true;
        }
        if ui
            .add_enabled(!self.capture, Button::new(text::COVERS_RETRY.get(l)))
            .clicked()
        {
            self.covers.retry_missing();
            self.set_status(text::COVERS_RETRY_DONE, Level::Info);
        }
        if self.settings.reset_all_confirm {
            ui.label(text::COVERS_RESET_ALL_ASK.get(l));
            ui.horizontal(|ui| {
                // Safe default first: the cancel button takes the focus.
                let no = ui.button(text::COVERS_RESET_ALL_NO.get(l));
                if std::mem::take(&mut self.settings.focus_reset_no) {
                    no.request_focus();
                }
                if no.clicked() {
                    self.settings.reset_all_confirm = false;
                }
                if ui.button(text::COVERS_RESET_ALL_YES.get(l)).clicked() {
                    self.reset_all_covers(true);
                }
            });
        } else if ui
            .add_enabled(!self.capture, Button::new(text::COVERS_RESET_ALL.get(l)))
            .clicked()
        {
            self.reset_all_covers(false);
        }
    }

    /// T8: the first call (`confirmed == false`) only asks; nothing is forgotten without the confirmation.
    pub(super) fn reset_all_covers(&mut self, confirmed: bool) {
        if self.capture {
            return; // capture mode never touches the cover cache
        }
        if !confirmed {
            self.settings.reset_all_confirm = true;
            self.settings.focus_reset_no = true;
            return;
        }
        self.settings.reset_all_confirm = false;
        self.covers.reset(None);
        self.set_status(text::COVERS_RESET_ALL_DONE, Level::Info);
    }

    /// T8: explicit reset of the selected game's cover (no confirmation: one cover, found again by itself).
    pub(super) fn reset_selected_cover(&mut self) {
        if self.capture {
            return;
        }
        let Some(id) = self.selected_game().map(|g| g.id) else {
            return;
        };
        self.covers.reset(Some(id));
        self.set_status(text::COVER_RESET_DONE, Level::Info);
    }

    /// Computers (design v5.0 §4): initial input mode of a game without a remembered one, automatic fast loading.
    fn app_section(&mut self, ui: &mut Ui) {
        let l = lang::of(ui.ctx());
        self.section_title(ui, text::APP_TITLE.get(l), help_anchor::SETTINGS);
        if let Some(lang) = crate::ui::language::picker(ui, l) {
            self.set_language(lang, ui.ctx());
        }
        if ui
            .checkbox(
                &mut self.config.app.show_terminal,
                text::SHOW_TERMINAL.get(l),
            )
            .changed()
        {
            self.settings.dirty = true;
        }
        if ui.button(super::wizard::RELAUNCH.get(l)).clicked() {
            self.open_wizard();
        }
    }

    fn computers_section(&mut self, ui: &mut Ui) {
        let l = lang::of(ui.ctx());
        use crate::config_computer::KeyboardModeSetting as Mode;
        self.section_title(ui, text::COMPUTERS_TITLE.get(l), help_anchor::IN_GAME);
        ui.horizontal_wrapped(|ui| {
            ui.label(text::DEFAULT_INPUT_MODE.get(l));
            for (mode, label) in [
                (Mode::Auto, text::INPUT_MODE_AUTO.get(l)),
                (Mode::Keyboard, text::INPUT_MODE_KEYBOARD.get(l)),
                (Mode::Joystick, text::INPUT_MODE_JOYSTICK.get(l)),
            ] {
                let current = self.config.computer.keyboard_mode == mode;
                if ui.selectable_label(current, label).clicked() && !current {
                    self.config.computer.keyboard_mode = mode;
                    self.settings.dirty = true;
                }
            }
        });
        weak(ui, text::DEFAULT_INPUT_MODE_NOTE.get(l));
        if ui
            .checkbox(
                &mut self.config.computer.auto_fast_load,
                text::AUTO_FAST_LOAD.get(l),
            )
            .changed()
        {
            self.settings.dirty = true;
        }
        weak(ui, text::AUTO_FAST_LOAD_NOTE.get(l));
    }

    /// `[library] archive_cache_mb` (ADR 0027). Two buttons, never disabled: a field to type in, or a button that
    /// loses the focus at the minimum, would stop a pad.
    fn archive_cache_section(&mut self, ui: &mut Ui) {
        let l = lang::of(ui.ctx());
        self.section_title(
            ui,
            text::ARCHIVE_CACHE_SECTION.get(l),
            help_anchor::SETTINGS,
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(text::ARCHIVE_CACHE_LABEL.get(l));
            let mb = self.config.library.archive_cache_mb;
            let mut wanted = mb;
            if ui.button("-").clicked() {
                wanted = less_cache(mb);
            }
            ui.label(text::archive_cache_size(l, mb));
            if ui.button("+").clicked() {
                wanted = more_cache(mb);
            }
            if wanted != mb {
                self.config.library.archive_cache_mb = wanted;
                self.settings.dirty = true;
            }
        });
        weak(ui, text::archive_cache_note(l, MIN_ARCHIVE_CACHE_MB));
        self.extracted_discs_rows(ui);
    }

    fn credentials_section(&mut self, ui: &mut Ui) {
        let l = lang::of(ui.ctx());
        self.section_title(ui, text::CREDENTIALS_TITLE.get(l), help_anchor::SETTINGS);
        weak(ui, text::CREDENTIALS_NOTE.get(l));
        let mut dirty = false;
        {
            let ss = self
                .config
                .credentials
                .screenscraper
                .get_or_insert_with(ScreenScraperConfig::default);
            dirty |= plain_field(ui, text::SS_DEV_ID.get(l), &mut ss.dev_id);
        }
        self.secret_row(ui, text::SS_DEV_PASSWORD.get(l), SecretField::SsDevPassword);
        {
            let ss = self
                .config
                .credentials
                .screenscraper
                .get_or_insert_with(ScreenScraperConfig::default);
            dirty |= plain_field(ui, text::SS_USER.get(l), &mut ss.user);
        }
        self.secret_row(ui, text::SS_PASSWORD.get(l), SecretField::SsPassword);
        {
            let igdb = self
                .config
                .credentials
                .igdb
                .get_or_insert_with(IgdbConfig::default);
            dirty |= plain_field(ui, text::IGDB_CLIENT_ID.get(l), &mut igdb.client_id);
        }
        self.secret_row(ui, text::IGDB_SECRET.get(l), SecretField::IgdbSecret);
        // Empty sections are not written (no `[credentials.x]` with blanks).
        let creds = &mut self.config.credentials;
        if creds
            .screenscraper
            .as_ref()
            .is_some_and(|s| *s == ScreenScraperConfig::default())
        {
            creds.screenscraper = None;
        }
        if creds
            .igdb
            .as_ref()
            .is_some_and(|s| *s == IgdbConfig::default())
        {
            creds.igdb = None;
        }
        if dirty {
            self.settings.dirty = true;
        }
    }

    fn secret_row(&mut self, ui: &mut Ui, label: &str, field: SecretField) {
        let l = lang::of(ui.ctx());
        let state = secret_label(self.secret_mut(field));
        let editing = self.settings.editing == Some(field);
        let mut action = None;
        ui.horizontal(|ui| {
            ui.label(field_label(l, label));
            if editing {
                let edit = ui.add(
                    TextEdit::singleline(&mut self.settings.secret_buf)
                        .id(secret_edit_id(field))
                        .password(true)
                        .desired_width(220.0),
                );
                if std::mem::take(&mut self.settings.focus_secret) {
                    edit.request_focus();
                }
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.button(text::SECRET_OK.get(l)).clicked() || enter {
                    action = Some(true);
                }
                if ui.button(text::SECRET_CANCEL.get(l)).clicked() {
                    action = Some(false);
                }
            } else {
                ui.label(RichText::new(state.get(l)).italics());
                if ui.button(text::SECRET_EDIT.get(l)).clicked() {
                    self.settings.editing = Some(field);
                    self.settings.secret_buf.clear();
                    self.settings.focus_secret = true;
                }
                if ui
                    .add_enabled(
                        state == text::SECRET_SET,
                        Button::new(text::SECRET_CLEAR.get(l)),
                    )
                    .clicked()
                {
                    *self.secret_mut(field) = Secret::default();
                    self.settings.dirty = true;
                }
            }
        });
        match action {
            Some(true) => {
                self.take_secret_edit(field);
            }
            Some(false) => self.end_secret_edit(),
            None => {}
        }
    }
}

/// Step of the buttons: a value typed in `config.toml` goes to the nearest multiple on its way.
const CACHE_STEP_MB: u64 = 500;

fn less_cache(mb: u64) -> u64 {
    (mb.saturating_sub(1) / CACHE_STEP_MB * CACHE_STEP_MB).max(MIN_ARCHIVE_CACHE_MB)
}

fn more_cache(mb: u64) -> u64 {
    // A TOML integer is signed.
    (mb / CACHE_STEP_MB * CACHE_STEP_MB)
        .saturating_add(CACHE_STEP_MB)
        .min(i64::MAX.unsigned_abs())
}

fn plain_field(ui: &mut Ui, label: &str, value: &mut String) -> bool {
    let l = lang::of(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(field_label(l, label));
        ui.add(TextEdit::singleline(value).desired_width(220.0))
            .changed()
    })
    .inner
}

#[cfg(test)]
mod help_tests {
    use super::help_anchor;

    #[test]
    fn help_anchors_exist_in_the_manual() {
        for a in help_anchor::ALL {
            for l in crate::lang::Lang::ALL {
                assert!(crate::help::manual(l).find(a).is_some(), "{l:?}: {a}");
            }
        }
    }
}

#[cfg(test)]
mod cache_tests {
    use super::{less_cache, more_cache};

    #[test]
    fn the_room_goes_by_steps_from_any_value() {
        assert_eq!((less_cache(2000), more_cache(2000)), (1500, 2500));
        assert_eq!((less_cache(1234), more_cache(1234)), (1000, 1500));
        assert_eq!(less_cache(1000), 1000);
        let most = i64::MAX.unsigned_abs();
        assert_eq!(more_cache(most), most, "still writable in the file");
    }
}
