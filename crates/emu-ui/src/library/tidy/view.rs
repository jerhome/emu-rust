//! Drawing of « Ranger les ROMs… »: every action is a button or a check box (keyboard and, later, gamepad focus
//! navigation; nothing needs hovering). Changes are collected during the frame and applied afterwards.

use std::path::PathBuf;

use egui::{Button, Key, RichText, ScrollArea, Ui};
use emu_library::{KeysChoice, SwitchProposal};

use super::exec::{self, Job, Outcome, RunKind, SwitchRun};
use super::switch::{self, SwitchMode, SwitchPreview};
use super::{Choice, Group, Preview, RowKind, Stage, UndoAsk, row_kind, selectable, text};
use crate::config::Config;
use crate::lang::{self, Message};
use crate::library::{ERROR, Level, LibraryUi, Page, WARNING, notify, weak};

const INFO: egui::Color32 = crate::theme::ACCENT;

enum Action {
    Back,
    Stop,
    Retry,
    Check(u32, bool),
    Choose(u32, String),
    Bulk(String, String),
    ToggleOther(u32),
    ImportBios(PathBuf),
    Apply,
    AskUndo(UndoAsk),
    ConfirmUndo,
    CancelUndo,
    StopRun,
    SwitchKeys(KeysChoice),
    SwitchStart,
    RetryEnd,
}

impl LibraryUi {
    /// « Créer les dossiers des systèmes » (ADR 0023 §4.1): nothing is moved. A few `mkdir`: done here.
    pub(in crate::library) fn create_system_folders(&mut self) {
        if self.capture {
            return;
        }
        match emu_library::create_system_folders(&self.dirs.root.join("roms")) {
            Ok(created) => self.set_status(
                Message::new(|l| text::folders_created(l, created.len())),
                Level::Info,
            ),
            Err(e) => {
                let e = e.to_string();
                let msg = self.for_user(&Message::new(|l| text::folders_failed(l, &e)));
                tracing::warn!("{}", msg.log());
                self.set_status(msg, Level::Warn);
            }
        }
    }

    fn tidy_busy_state(&self) -> super::Busy {
        super::Busy {
            scan: self.scan.is_some(),
            download: self.dat.is_some() || self.dat_download.is_some() || self.cores.installing(),
            game: self.cores.in_use().is_some(),
            no_db: self.db.is_none(),
            extraction: self.preparing(),
        }
    }

    /// « Ranger les ROMs… »: refused with a message during a scan, a download or a game; otherwise the analysis
    /// starts and the page opens.
    pub(in crate::library) fn start_tidy(&mut self, ctx: &egui::Context) {
        if let Some(msg) = super::refusal(self.tidy_busy_state()) {
            self.set_status(msg, Level::Warn);
            return;
        }
        let task = super::spawn_plan(
            self.dirs.library_db.clone(),
            self.dirs.root.join("roms"),
            self.dirs.tidy_journals.clone(),
            self.dirs.custom_systems.clone(),
            self.cores.manager().cloned(),
            crate::cores_ui::preferences(&self.config.cores),
            notify(ctx),
        );
        self.tidy.stage = Stage::Analysing {
            task,
            progress: None,
        };
        self.tidy.focus_first = true;
        self.set_page(Page::Tidy);
    }

    /// « Basculer » of the banner or of the settings: the analysis of the switch starts and the page opens. Same
    /// refusals as the tidy (a switch moves files and rewrites rows).
    pub(in crate::library) fn start_switch(&mut self, ctx: &egui::Context, custom_id: &str) {
        if self.capture || self.tidy.busy() {
            return;
        }
        if let Some(msg) = super::refusal(self.tidy_busy_state()) {
            self.set_status(msg, Level::Warn);
            return;
        }
        let Some(proposal) = self
            .custom_systems
            .view
            .as_ref()
            .and_then(|v| {
                v.load
                    .pending_switches
                    .iter()
                    .find(|p| p.custom_id == custom_id)
            })
            .cloned()
        else {
            return;
        };
        self.start_switch_analysis(ctx, proposal);
    }

    pub(in crate::library) fn start_switch_analysis(
        &mut self,
        ctx: &egui::Context,
        proposal: SwitchProposal,
    ) {
        let task = switch::spawn_switch_plan(self.dirs.clone(), proposal, notify(ctx));
        self.tidy.back_to = Some(if self.page == Page::Settings {
            Page::Settings
        } else {
            Page::Home
        });
        self.tidy.stage = Stage::SwitchAnalysing {
            task,
            progress: None,
        };
        self.tidy.focus_first = true;
        self.set_page(Page::Tidy);
    }

    /// The switch (or its undo) reached its end: the settings file changed, the catalog is to be published, then
    /// the library is scanned again under it.
    fn after_switch(&mut self) {
        self.reread_config();
        self.reload_games();
        self.request_catalog_publication(Some(
            crate::library::custom_systems::AfterPublish::Rescan,
        ));
    }

    /// The settings a run wrote, with what the user changed meanwhile, which is saved. A file that cannot be read is
    /// never written over: every later save reads it first ([`Self::read_unread_config`]).
    fn reread_config(&mut self) {
        // Neither the run nor a save writes a locked file: there is nothing to read again.
        if self.config.is_locked() {
            if !std::mem::take(&mut self.tidy.kept_changes).is_empty() {
                self.save_config();
            }
            return;
        }
        if self.tidy.unread_since.is_none() {
            self.tidy.unread_since = Some(Box::new(self.config.clone()));
        }
        let changed = !self.tidy.kept_changes.is_empty();
        match self.read_unread_config() {
            Ok(()) if changed => {
                self.save_config();
            }
            Ok(()) => {}
            Err(message) => {
                tracing::warn!("config.toml could not be read again: {}", message.log());
                if changed {
                    self.set_status(message, Level::Warn);
                }
            }
        }
    }

    /// Settings of the file, when what a run wrote was not read yet, with what the user changed since. An error leaves
    /// everything as it is, for the next try.
    pub(in crate::library) fn read_unread_config(&mut self) -> Result<(), Message> {
        self.load_unread_config()
            .map_err(|e| Message::new(|l| crate::library::text::save_failed(l, &e)))
    }

    /// [`Self::read_unread_config`]; the error is the cause alone.
    pub(in crate::library) fn load_unread_config(&mut self) -> Result<(), String> {
        let Some(before) = self.tidy.unread_since.as_deref() else {
            return Ok(());
        };
        // No file: no run wrote one.
        if self
            .dirs
            .config_file
            .try_exists()
            .is_ok_and(|exists| exists)
        {
            let mut config = Config::load(&self.dirs.config_file).map_err(|e| e.to_string())?;
            for change in &self.tidy.kept_changes {
                change(&mut config);
            }
            self.config = with_changes(config, before, &self.config).map_err(|e| e.to_string())?;
        }
        self.tidy.kept_changes.clear();
        self.tidy.unread_since = None;
        Ok(())
    }

    /// Capture mode is still analysing (the window is captured once the preview is there).
    pub(crate) fn tidy_busy(&self) -> bool {
        self.tidy.busy()
    }

    /// Window closed during « Ranger » or its undo (rv-fu2b m11): a run stops after the game being moved, an undo
    /// is let finish (stopping it would make it final); both within a bound, the journal covers the rest at the
    /// next start. The window is already gone: only the process lingers.
    pub(crate) fn finish_tidy_before_exit(&mut self) {
        const EXIT_WAIT: std::time::Duration = std::time::Duration::from_secs(30);
        if let Stage::Running { task, undo, .. } = &mut self.tidy.stage {
            if !*undo {
                task.cancel();
            }
            let ended = task.wait_end(EXIT_WAIT);
            self.tidy.stage = Stage::Idle;
            if !ended {
                tracing::warn!(
                    "the window is closed but the organizing is not finished: it will be recovered at the next start"
                );
            } else if !self.tidy.kept_changes.is_empty() {
                self.reread_config();
            }
        }
    }

    /// The end of a switch is run again (`Job::Recovery`) on the tidy page, which shows its report.
    pub(in crate::library) fn start_end_run(&mut self, ctx: &egui::Context) {
        if self.tidy.busy() {
            return;
        }
        self.tidy.back_to = Some(if self.page == Page::Home {
            Page::Home
        } else {
            Page::Settings
        });
        self.set_page(Page::Tidy);
        self.start_run(Job::Recovery, ctx);
    }

    /// « Ranger » / « Annuler le dernier rangement »: same refusals as the analysis, then the worker.
    fn start_run(&mut self, job: Job, ctx: &egui::Context) {
        self.tidy.confirm_undo = None;
        if self.tidy.busy() {
            return;
        }
        if let Some(msg) = super::refusal(self.tidy_busy_state()) {
            self.set_status(msg, Level::Warn);
            return;
        }
        // The run may write the settings: what is not saved yet would be lost. A locked file is never written, by the
        // run either.
        if (self.settings.dirty || self.tidy.unread_since.is_some())
            && !self.save_config()
            && !self.config.is_locked()
        {
            return;
        }
        self.settings.dirty = false;
        let undo = matches!(job, Job::Undo { .. });
        let task = exec::spawn_run(self.dirs.clone(), job, notify(ctx));
        self.tidy.stage = Stage::Running {
            task,
            progress: None,
            undo,
        };
        self.tidy.focus_first = true;
    }

    fn leave_tidy(&mut self) {
        let back = self.tidy.back_to.take().unwrap_or(Page::Settings);
        self.tidy.close();
        self.set_page(back);
    }

    pub(in crate::library) fn tidy_page(&mut self, ui: &mut Ui) {
        let l = lang::of(ui.ctx());
        let was_running = matches!(self.tidy.stage, Stage::Running { .. });
        let was_analysing = matches!(self.tidy.stage, Stage::Analysing { .. });
        self.tidy.poll();
        if was_analysing
            && let Stage::Failed(e) = &self.tidy.stage
            && *e != Message::from(text::ANALYSIS_STOPPED)
        {
            tracing::warn!("{}", text::journal_analysis(e.log()));
        }
        if was_running && let Stage::Report(outcome) = &self.tidy.stage {
            exec::log_outcome(outcome);
            if exec::settings_may_have_changed(outcome) {
                self.after_switch();
            } else {
                // The run may have written the settings before it failed: the undo of a switch does.
                if !self.tidy.kept_changes.is_empty() || outcome.kind == exec::RunKind::Undo {
                    self.reread_config();
                }
                // Rows were relocated by the run: reload them, then rescan so that the library matches the disk.
                self.reload_games();
                self.start_scan(ui.ctx());
            }
        }
        if let Some(analysis) = self.tidy.switch_ready.take() {
            let preview = SwitchPreview::new(*analysis, &self.config, &self.dirs);
            self.tidy.stage = Stage::Switch(Box::new(preview));
            self.tidy.focus_first = true;
        }
        let running = matches!(self.tidy.stage, Stage::Running { .. });
        if let Stage::Preview(p) = &mut self.tidy.stage
            && let Some(Err(e)) = p.poll_choice(notify(ui.ctx()))
        {
            self.set_status(e, Level::Warn);
        }
        let escape = !running
            && self.dialog.is_none()
            && !self.cores.import.is_active()
            && ui.input(|i| i.key_pressed(Key::Escape));
        let mut actions: Vec<Action> = Vec::new();
        egui::Panel::bottom("tidy-status").show(ui, |ui| {
            self.status_line(ui);
            weak(ui, text::HINT.get(l));
        });
        let focus_first = std::mem::take(&mut self.tidy.focus_first);
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                let back = ui.add_enabled(!running, Button::new(text::BACK.get(l)));
                if focus_first && !running {
                    back.request_focus();
                }
                if back.clicked() {
                    actions.push(Action::Back);
                }
                ui.heading(
                    if matches!(
                        self.tidy.stage,
                        Stage::Switch(_) | Stage::SwitchAnalysing { .. }
                    ) {
                        text::SWITCH_TITLE.get(l)
                    } else {
                        text::TITLE.get(l)
                    },
                );
            });
            ui.separator();
            match &mut self.tidy.stage {
                Stage::Idle => {}
                Stage::Analysing { progress, .. } => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(text::analysing(
                            l,
                            progress.as_ref().map_or(0, |p| p.files_seen),
                        ));
                    });
                    if ui.button(text::STOP.get(l)).clicked() {
                        actions.push(Action::Stop);
                    }
                }
                Stage::Failed(e) => {
                    crate::copyable::message(ui, WARNING, e.shown(l));
                    if ui.button(text::RETRY.get(l)).clicked() {
                        actions.push(Action::Retry);
                    }
                }
                Stage::Preview(p) => preview(ui, p, &mut self.tidy.confirm_undo, &mut actions),
                Stage::SwitchAnalysing { progress, .. } => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!(
                            "{}{}",
                            text::SWITCH_ANALYSING.get(l),
                            text::analysing(l, progress.as_ref().map_or(0, |p| p.files_seen))
                        ));
                    });
                    if ui.button(text::STOP.get(l)).clicked() {
                        actions.push(Action::Stop);
                    }
                }
                Stage::Switch(sp) => switch_preview(ui, sp, focus_first, &mut actions),
                Stage::Running {
                    progress,
                    undo,
                    task,
                } => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        let (done, total) = progress
                            .as_ref()
                            .map_or((0, 0), |p| (p.done_units, p.total_units));
                        ui.label(text::running(l, *undo, done, total));
                    });
                    if let Some(current) = progress.as_ref().and_then(|p| p.current.as_deref()) {
                        weak(ui, text::path(current));
                    }
                    // An undo is never stopped: a stopped undo is final (design v7.1 §3.4.1). The stop button of
                    // a run never gets the focus (a held Enter would press it).
                    if !*undo
                        && ui
                            .add_enabled(!task.is_cancelled(), Button::new(text::STOP_RUN.get(l)))
                            .clicked()
                    {
                        actions.push(Action::StopRun);
                    }
                }
                Stage::Report(outcome) => report(
                    ui,
                    outcome,
                    focus_first,
                    &mut self.tidy.confirm_undo,
                    &mut actions,
                ),
            }
        });
        if escape {
            actions.push(Action::Back);
        }
        for a in actions {
            match a {
                Action::Back => {
                    self.leave_tidy();
                    return;
                }
                Action::Stop => match &self.tidy.stage {
                    Stage::Analysing { task, .. } => task.cancel(),
                    Stage::SwitchAnalysing { task, .. } => task.cancel(),
                    _ => {}
                },
                Action::SwitchKeys(keys) => {
                    if let Stage::Switch(sp) = &mut self.tidy.stage {
                        sp.keys = keys;
                    }
                }
                Action::SwitchStart => {
                    if let Stage::Switch(sp) = &self.tidy.stage
                        && sp.can_start()
                        && let Some(job) = switch_job(sp, &self.config, &self.dirs)
                    {
                        let ctx = ui.ctx().clone();
                        self.start_run(job, &ctx);
                    }
                }
                Action::RetryEnd => {
                    let ctx = ui.ctx().clone();
                    self.start_run(Job::Recovery, &ctx);
                }
                Action::Retry => {
                    // Refused (scan, download…): the report stays on screen.
                    if let Some(msg) = super::refusal(self.tidy_busy_state()) {
                        self.set_status(msg, Level::Warn);
                    } else {
                        let ctx = ui.ctx().clone();
                        self.tidy.close();
                        self.start_tidy(&ctx);
                    }
                }
                Action::Check(id, on) => {
                    if let Stage::Preview(p) = &mut self.tidy.stage {
                        p.set_checked(id, on);
                    }
                }
                Action::Choose(unit, system) => {
                    if let Stage::Preview(p) = &mut self.tidy.stage {
                        p.request(Choice::Unit { unit, system }, notify(ui.ctx()));
                    }
                }
                Action::Bulk(extension, system) => {
                    if let Stage::Preview(p) = &mut self.tidy.stage {
                        p.request(Choice::Extension { extension, system }, notify(ui.ctx()));
                    }
                }
                Action::ToggleOther(id) => {
                    if let Stage::Preview(p) = &mut self.tidy.stage
                        && !p.other_open.remove(&id)
                    {
                        p.other_open.insert(id);
                    }
                }
                Action::ImportBios(path) => {
                    let ctx = ui.ctx().clone();
                    self.cores.import.start_with_file(path, &ctx);
                }
                Action::Apply => {
                    if let Stage::Preview(p) = &self.tidy.stage
                        && p.can_apply()
                    {
                        let job = Job::Apply {
                            plan: Box::new(p.plan.clone()),
                            selected: p.checked.iter().copied().collect(),
                        };
                        let ctx = ui.ctx().clone();
                        self.start_run(job, &ctx);
                    }
                }
                Action::AskUndo(ask) => self.tidy.confirm_undo = Some(ask),
                Action::CancelUndo => self.tidy.confirm_undo = None,
                Action::ConfirmUndo => {
                    if self.tidy.may_undo()
                        && let Some(ask) = self.tidy.confirm_undo.take()
                    {
                        let ctx = ui.ctx().clone();
                        self.start_run(
                            Job::Undo {
                                journal: ask.journal,
                            },
                            &ctx,
                        );
                    }
                }
                Action::StopRun => {
                    if let Stage::Running { task, .. } = &self.tidy.stage {
                        task.cancel();
                    }
                }
            }
        }
    }
}

/// `file` with what changed from `before` to `now`.
fn with_changes(file: Config, before: &Config, now: &Config) -> Result<Config, toml::ser::Error> {
    fn merge(file: &mut toml::Table, before: &toml::Table, now: &toml::Table) {
        for key in before.keys().filter(|k| !now.contains_key(*k)) {
            file.remove(key);
        }
        for (key, value) in now {
            match (file.get_mut(key), before.get(key), value) {
                (_, Some(old), _) if old == value => {}
                (
                    Some(toml::Value::Table(file)),
                    Some(toml::Value::Table(before)),
                    toml::Value::Table(now),
                ) => merge(file, before, now),
                _ => {
                    file.insert(key.clone(), value.clone());
                }
            }
        }
    }
    if before == now {
        return Ok(file);
    }
    let mut merged = toml::Table::try_from(&file)?;
    merge(
        &mut merged,
        &toml::Table::try_from(before)?,
        &toml::Table::try_from(now)?,
    );
    merged.try_into().map_err(serde::ser::Error::custom)
}

fn preview(ui: &mut Ui, p: &mut Preview, confirm: &mut Option<UndoAsk>, actions: &mut Vec<Action>) {
    let l = lang::of(ui.ctx());
    weak(ui, text::INTRO.get(l));
    ui.colored_label(WARNING, RichText::new(text::SECOND_INSTANCE.get(l)).small());
    let t = super::totals(&p.plan, &p.checked);
    ui.label(RichText::new(text::summary(l, t.units, t.files, t.bytes, t.dirs)).strong());
    weak(ui, text::counts(l, p.plan.already_tidy, p.plan.ignored));
    if !p.plan.reserved_folders.is_empty() {
        weak(ui, text::reserved_folders(l, &p.plan.reserved_folders));
    }
    let updating = p.updating();
    ui.horizontal(|ui| {
        // Disabled while a choice is pending: the plan may still change.
        if ui
            .add_enabled(p.can_apply(), Button::new(text::apply(l, p.checked.len())))
            .clicked()
        {
            actions.push(Action::Apply);
        }
        if ui.button(text::CLOSE_WITHOUT_TIDY.get(l)).clicked() {
            actions.push(Action::Back);
        }
    });
    undo_section(ui, &p.last, confirm, actions);
    end_due_section(ui, &p.last, actions);
    if updating > 0 {
        weak(ui, text::APPLY_UPDATING.get(l));
    }
    last_tidy_lines(ui, &p.last);
    if updating > 0 {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(text::updating(l, updating));
        });
    }
    if let Some(note) = &p.note {
        ui.colored_label(INFO, note.shown(l));
    }
    ui.separator();
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if p.plan.units.is_empty() && p.bios.is_empty() {
                ui.label(text::NOTHING_TO_DO.get(l));
            }
            bios_section(ui, p, actions);
            bulk_section(ui, p, actions);
            for (group, indices) in super::groups(&p.plan) {
                let title = match &group {
                    Group::System(_, id) => {
                        text::group_system(&text::system_name(id), id, indices.len())
                    }
                    Group::Choose => text::group_count(text::GROUP_CHOOSE.get(l), indices.len()),
                    Group::Left => text::group_count(text::GROUP_LEFT.get(l), indices.len()),
                };
                ui.add_space(6.0);
                ui.label(RichText::new(title).strong());
                for i in indices {
                    unit_row(ui, p, i, actions);
                }
            }
        });
}

fn bios_section(ui: &mut Ui, p: &Preview, actions: &mut Vec<Action>) {
    let l = lang::of(ui.ctx());
    if p.bios.is_empty() {
        return;
    }
    ui.label(RichText::new(text::BIOS_TITLE.get(l)).strong());
    for b in &p.bios {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(INFO, text::bios_found(l, &b.path, &b.names));
            if ui.small_button(text::BIOS_IMPORT.get(l)).clicked() {
                actions.push(Action::ImportBios(b.absolute.clone()));
            }
        });
    }
    weak(ui, crate::cores_ui::text::NEVER_DOWNLOADED.get(l));
    ui.separator();
}

fn bulk_section(ui: &mut Ui, p: &Preview, actions: &mut Vec<Action>) {
    let l = lang::of(ui.ctx());
    let choices = super::bulk_choices(&p.plan);
    if choices.is_empty() {
        return;
    }
    ui.label(RichText::new(text::BULK_TITLE.get(l)).strong());
    for b in choices {
        ui.horizontal_wrapped(|ui| {
            ui.label(text::bulk_line(l, &b.extension, b.count));
            for s in &b.systems {
                if ui.button(text::system_name(s)).clicked() {
                    actions.push(Action::Bulk(b.extension.clone(), s.clone()));
                }
            }
        });
    }
    ui.separator();
}

fn unit_row(ui: &mut Ui, p: &Preview, index: usize, actions: &mut Vec<Action>) {
    let l = lang::of(ui.ctx());
    let u = &p.plan.units[index];
    let kind = row_kind(u);
    let title = text::path(std::path::Path::new(&u.title));
    ui.horizontal_wrapped(|ui| {
        if selectable(u) {
            let mut on = p.checked.contains(&u.id);
            if ui.checkbox(&mut on, title).changed() {
                actions.push(Action::Check(u.id, on));
            }
        } else {
            ui.label(title);
        }
        let first = u.whole_dir.as_ref().or(u.moves.first());
        if let (Some(m), true) = (first, u.system.is_some() && kind != RowKind::Left) {
            let to = if u.whole_dir.is_some() || u.moves.len() == 1 {
                m.to.clone()
            } else {
                m.to.parent()
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or_default()
            };
            weak(ui, text::destination(l, &to));
        }
        match (&u.status, kind) {
            (emu_library::TidyStatus::Sure(r), _) => weak(
                ui,
                format!("{} · {}", text::SURE.get(l), text::reason(l, *r, true)),
            ),
            (emu_library::TidyStatus::Suggested(r), _) => {
                ui.colored_label(
                    INFO,
                    format!(
                        "{} · {}",
                        text::SUGGESTED.get(l),
                        text::reason(l, *r, false)
                    ),
                );
            }
            (_, RowKind::Resolved) => {
                ui.colored_label(
                    INFO,
                    text::resolved(l, u.system.as_deref().unwrap_or_default()),
                );
            }
            (_, RowKind::Choose) => {
                ui.colored_label(INFO, text::AMBIGUOUS.get(l));
            }
            (emu_library::TidyStatus::Blocked(b), _) => {
                ui.colored_label(WARNING, text::block(l, b));
            }
            _ => weak(ui, text::UNKNOWN.get(l)),
        }
    });
    if p.is_bios_unit(u.id) {
        ui.colored_label(INFO, RichText::new(text::BIOS_UNIT.get(l)).small());
    }
    if let Some((from, to)) = &u.system_change {
        ui.colored_label(
            ERROR,
            RichText::new(text::system_change(l, from, to)).small(),
        );
    }
    let known_other = u.known_game.is_some() && !u.candidates.is_empty() && kind != RowKind::Left;
    let show_candidates = matches!(kind, RowKind::Choose | RowKind::Resolved)
        || (known_other && p.other_open.contains(&u.id));
    if !show_candidates && !known_other {
        return;
    }
    // A known game sent elsewhere can come back to the system of its row.
    let mut choices: Vec<&String> = u.system_change.iter().map(|(row, _)| row).collect();
    for c in &u.candidates {
        if !choices.contains(&c) {
            choices.push(c);
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.add_space(24.0);
        if show_candidates {
            for c in choices {
                let on = u.system.as_deref() == Some(c.as_str());
                if ui.selectable_label(on, text::system_name(c)).clicked() && !on {
                    actions.push(Action::Choose(u.id, c.clone()));
                }
            }
        }
        if known_other && ui.small_button(text::OTHER_SYSTEM.get(l)).clicked() {
            actions.push(Action::ToggleOther(u.id));
        }
    });
}

/// « Annuler le dernier rangement… » on its own line, then its confirmation (date and number of files).
fn undo_section(
    ui: &mut Ui,
    last: &exec::LastTidy,
    confirm: &mut Option<UndoAsk>,
    actions: &mut Vec<Action>,
) {
    let l = lang::of(ui.ctx());
    if let (Some(reason), Some(info)) = (&last.undo_refusal, last.info.as_ref())
        && info.can_undo()
    {
        crate::copyable::message(ui, WARNING, reason.shown(l));
        return;
    }
    let (Some(_), Some(info)) = (last.undo_target(), last.info.as_ref()) else {
        return;
    };
    let switch = info.switch.is_some();
    match confirm {
        Some(ask) if ask.journal == info.path => {
            ui.group(|ui| {
                ui.colored_label(
                    WARNING,
                    if switch {
                        text::switch_undo_confirm(l, ask.moved, ask.unix)
                    } else {
                        text::undo_confirm(l, ask.moved, ask.unix)
                    },
                );
                ui.horizontal(|ui| {
                    let no = ui.button(text::UNDO_CONFIRM_NO.get(l));
                    if std::mem::take(&mut ask.focus) {
                        no.request_focus();
                    }
                    if no.clicked() {
                        actions.push(Action::CancelUndo);
                    }
                    if ui.button(text::UNDO_CONFIRM_YES.get(l)).clicked() {
                        actions.push(Action::ConfirmUndo);
                    }
                });
            });
        }
        _ => {
            if ui
                .button(if switch {
                    text::SWITCH_UNDO.get(l)
                } else {
                    text::UNDO.get(l)
                })
                .clicked()
            {
                actions.push(Action::AskUndo(UndoAsk {
                    journal: info.path.clone(),
                    moved: info.moved,
                    unix: info.created_unix,
                    focus: true,
                }));
            }
        }
    }
}

fn last_tidy_lines(ui: &mut Ui, last: &exec::LastTidy) {
    let l = lang::of(ui.ctx());
    if let Some(e) = &last.error {
        crate::copyable::message(ui, WARNING, e.shown(l));
    }
    if let Some(info) = last.info.as_ref().filter(|i| i.can_undo()) {
        weak(ui, text::last_tidy(l, info.moved, info.created_unix));
    }
}

fn report(
    ui: &mut Ui,
    out: &Outcome,
    focus_first: bool,
    confirm: &mut Option<UndoAsk>,
    actions: &mut Vec<Action>,
) {
    let l = lang::of(ui.ctx());
    let title = match out.kind {
        RunKind::Tidy => text::REPORT_TIDY.get(l),
        RunKind::Undo => text::REPORT_UNDO.get(l),
        RunKind::Recovery => text::REPORT_RECOVERY.get(l),
        RunKind::Switch => text::SWITCH_REPORT.get(l),
    };
    ui.label(RichText::new(title).strong());
    ui.horizontal(|ui| {
        let again = ui.button(text::NEW_ANALYSIS.get(l));
        if focus_first {
            again.request_focus();
        }
        if again.clicked() {
            actions.push(Action::Retry);
        }
    });
    if let Some(line) = exec::switched_line(l, out) {
        ui.colored_label(INFO, line);
    }
    undo_section(ui, &out.last, confirm, actions);
    end_due_section(ui, &out.last, actions);
    last_tidy_lines(ui, &out.last);
    for m in &out.messages {
        let m = m.shown(l);
        crate::copyable::message(ui, WARNING, &exec::shown_message(out, m));
    }
    let shown = |p: &std::path::Path| exec::shown_path(out, p);
    let sel = |ui: &mut Ui, color: egui::Color32, s: String| {
        ui.add(egui::Label::new(RichText::new(s).color(color)).selectable(true));
    };
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some(r) = &out.report {
                let lines = exec::report_lines(l, out.kind, r);
                ui.add(egui::Label::new(lines.headline).selectable(true));
                if let Some(c) = lines.cancelled {
                    sel(ui, INFO, c.to_owned());
                }
                if !r.left.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(lines.left_title).strong());
                    for (p, b) in &r.left {
                        sel(ui, WARNING, text::left(l, &shown(p), b));
                    }
                }
                if !r.extra_names.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(text::EXTRA_NAMES_TITLE.get(l)).strong());
                    for line in exec::extra_name_lines(l, out, r) {
                        sel(ui, WARNING, line);
                    }
                }
                if !r.errors.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(text::ERRORS_TITLE.get(l)).strong());
                    for (p, m) in &r.errors {
                        sel(ui, ERROR, exec::error_entry(l, out, p, m));
                    }
                }
            }
            if !out.skipped.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(text::SKIPPED_TITLE.get(l)).strong());
                for (p, m) in &out.skipped {
                    sel(ui, WARNING, exec::skipped_line(l, out, p, m));
                }
            }
            ui.add_space(6.0);
            crate::copyable::copy_button_labelled(
                ui,
                crate::ui::text::COPY_REPORT.get(l),
                &exec::report_text(l, out),
            );
        });
}

/// The job of « Basculer »: choices and what the undo gives back read from the settings now.
fn switch_job(
    sp: &SwitchPreview,
    config: &crate::config::Config,
    dirs: &crate::config::DataDirs,
) -> Option<Job> {
    let run = match sp.mode {
        SwitchMode::WithMoves => SwitchRun::WithMoves(Box::new(sp.analysis.plan.clone()?)),
        SwitchMode::NoUnits => SwitchRun::Direct { rows_move: true },
        SwitchMode::InPlace => SwitchRun::Direct { rows_move: false },
        SwitchMode::Blocked => return None,
    };
    Some(Job::Switch {
        switch: sp.switch_move(),
        official: Box::new(sp.analysis.proposal.official.clone()),
        choices: sp.choices(config, dirs),
        run,
    })
}

fn name_list(ui: &mut Ui, items: &[String]) {
    let l = lang::of(ui.ctx());
    let (shown, more) = SwitchPreview::listed(items);
    for item in shown {
        ui.label(RichText::new(text::path(std::path::Path::new(item))).monospace());
    }
    if more > 0 {
        weak(ui, text::and_more(l, more));
    }
}

/// Preview of a switch to an official system (ADR 0025 §10): what changes, then the question about the keys, then
/// the buttons. The safe button (« Plus tard ») holds the focus.
fn switch_preview(
    ui: &mut Ui,
    sp: &mut SwitchPreview,
    focus_first: bool,
    actions: &mut Vec<Action>,
) {
    let l = lang::of(ui.ctx());
    let official = sp.analysis.proposal.official.name.clone();
    let custom_id = sp.analysis.proposal.custom_id.clone();
    let kind = sp.analysis.proposal.kind;
    ui.label(RichText::new(&official).strong());
    weak(ui, text::switch_intro(l, &official, kind));
    match sp.mode {
        SwitchMode::WithMoves => {
            if let Some(plan) = &sp.analysis.plan {
                let files: usize = plan.units.iter().map(|u| u.moves.len()).sum();
                ui.label(text::switch_units(l, plan.units.len(), files));
            }
            weak(ui, text::SWITCH_UNDOABLE.get(l));
        }
        SwitchMode::NoUnits | SwitchMode::InPlace => weak(ui, text::SWITCH_DEFINITIVE.get(l)),
        SwitchMode::Blocked => {
            ui.colored_label(
                WARNING,
                RichText::new(text::SWITCH_BLOCKED_TITLE.get(l)).strong(),
            );
            if let Some(plan) = &sp.analysis.plan {
                for unit in plan
                    .units
                    .iter()
                    .filter(|u| row_kind(u) == RowKind::Left)
                    .take(20)
                {
                    if let emu_library::TidyStatus::Blocked(b) = &unit.status {
                        crate::copyable::message(
                            ui,
                            WARNING,
                            &text::left(l, std::path::Path::new(&unit.title), b),
                        );
                    }
                }
            }
            weak(ui, text::SWITCH_BLOCKED_HINT.get(l));
        }
    }
    if !sp.analysis.frozen.is_empty() {
        ui.add_space(4.0);
        ui.colored_label(
            INFO,
            text::switch_frozen(l, sp.analysis.frozen.len(), &official),
        );
        name_list(ui, &sp.analysis.frozen);
    }
    if let Some(plan) = sp.analysis.plan.as_ref().filter(|p| p.ignored > 0) {
        ui.add_space(4.0);
        weak(
            ui,
            text::switch_ignored(
                l,
                usize::try_from(plan.ignored).unwrap_or(usize::MAX),
                &custom_id,
                &official,
            ),
        );
        name_list(ui, &sp.analysis.ignored);
    }
    if sp.conflict {
        ui.add_space(4.0);
        ui.label(text::SWITCH_KEYS_TITLE.get(l));
        for (keys, label) in [
            (KeysChoice::KeepUser, text::SWITCH_KEYS_USER.get(l)),
            (KeysChoice::KeepOfficial, text::SWITCH_KEYS_OFFICIAL.get(l)),
        ] {
            if ui.radio(sp.keys == keys, label).clicked() {
                actions.push(Action::SwitchKeys(keys));
            }
        }
    }
    weak(ui, text::SWITCH_CORE_NOTE.get(l));
    end_due_section(ui, &sp.analysis.last, actions);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let later = ui.button(if kind == emu_library::SwitchKind::Uncertain {
            text::SWITCH_NOT_THIS_ONE.get(l)
        } else {
            text::SWITCH_LATER.get(l)
        });
        if focus_first {
            later.request_focus();
        }
        if later.clicked() {
            actions.push(Action::Back);
        }
        let start = if kind == emu_library::SwitchKind::Uncertain {
            text::SWITCH_UNCERTAIN_YES.get(l)
        } else {
            text::SWITCH_START.get(l)
        };
        if ui.add_enabled(sp.can_start(), Button::new(start)).clicked() {
            actions.push(Action::SwitchStart);
        }
    });
}

/// A switch whose end is due blocks the tidy and its undo: the reason, and the button that retries the end.
fn end_due_section(ui: &mut Ui, last: &exec::LastTidy, actions: &mut Vec<Action>) {
    let l = lang::of(ui.ctx());
    if !last.info.as_ref().is_some_and(|i| i.end_due) {
        return;
    }
    ui.add_space(4.0);
    ui.colored_label(WARNING, text::SWITCH_END_DUE.get(l));
    if ui.button(text::SWITCH_END_RETRY.get(l)).clicked() {
        actions.push(Action::RetryEnd);
    }
}
