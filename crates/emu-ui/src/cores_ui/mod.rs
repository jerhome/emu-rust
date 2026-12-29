//! « Cores » screen: installed cores and catalog, install / update / remove / rollback / pin, BIOS state
//! (ADR 0013, design v1.0-cores §4). Network work runs in `Job`s polled once per frame; nothing blocks the UI
//! thread except `installed()`, `verified_path()` and `firmware_status()` (a few files, snapshot refreshed only
//! after an action). BIOS files are only checked, never downloaded.

mod add;
mod bios;
mod capture;
mod import;
mod launch;
mod rows;
pub(crate) mod text;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use egui::scroll_area::ScrollAreaOutput;
use egui::{Button, Color32, Key, Modifiers, Response, RichText, ScrollArea, Ui};
use emu_assets::cores::{
    BuildbotSource, CoreDirs, CoreError, CoreId, CoreInfo, CoreManager, CorePreferences,
    FirmwareHash, FirmwareState, FirmwareStatus, InstalledCore, KnownFirmware, Origin, Platform,
    RemoteCatalog, check_core_firmware,
};
use emu_assets::http::{HttpClient, HttpConfig, Progress};
use emu_assets::jobs::{Job, JobEvent, Notify};

pub(crate) use self::add::AddEvent;
pub(crate) use self::bios::BiosUi;
pub use self::bios::open_free_bios_manager;
pub(crate) use self::capture::run_capture;
pub(crate) use self::import::ImportUi;
#[cfg(test)]
use self::launch::prepare_launch;
pub(crate) use self::launch::{
    CustomLaunchState, CustomStep, GameNeeds, LaunchCheck, choose_game_core, custom_launch_steps,
    hardware_check, missing_disc_bios, plan_launch, release, without_ignored,
};
use self::rows::{
    Checks, CoreRow, CoreState, MissingBios, RowFilter, Scope, better_core_systems,
    ignored_firmware, missing_bios, recommended_missing, rows,
};
use crate::Config;
use crate::config::DataDirs;
use crate::config_library::CoresConfig;
use crate::lang::{self, Lang, Message, Tr};
use crate::library::take_arrow;
use crate::theme::SCROLL_STEP;
use crate::ui::tabs::{self, CoresTab, Tab};
use crate::ui::text::sanitize_core_text;

/// Core zips are large: the default 60 s of cover downloads is too short.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const WARNING: Color32 = crate::theme::WARN;
const ERROR: Color32 = crate::theme::ERROR;
const GOOD: Color32 = crate::theme::OK;
const INFO: Color32 = crate::theme::ACCENT;

/// Bar, size or spinner of a running install; `progress`: `(done, total)` bytes once known.
fn install_progress(ui: &mut Ui, progress: Option<(u64, Option<u64>)>) {
    let l = lang::of(ui.ctx());
    match progress {
        Some((done, Some(t))) if t > 0 => {
            #[allow(clippy::cast_precision_loss)] // display only
            let f = (done as f32 / t as f32).clamp(0.0, 1.0);
            ui.add(
                egui::ProgressBar::new(f)
                    .desired_width(240.0)
                    .text(text::progress(l, done, Some(t))),
            );
        }
        Some((done, total)) => {
            ui.label(text::progress(l, done, total));
        }
        None => {
            ui.spinner();
        }
    }
}

/// Opens the core manager for `dirs` / `config` (no network). Shared with the CLI.
pub fn open_core_manager(dirs: &DataDirs, config: &Config) -> Result<Arc<CoreManager>, Message> {
    let platform = Platform::current().ok_or(text::NO_MANAGER_HERE)?;
    let source = match &config.cores.buildbot_url {
        Some(url) => BuildbotSource::custom(url)
            .map_err(|e| Message::new(|l| text::invalid_buildbot_url(l, &e)))?,
        None => BuildbotSource::official(),
    };
    let http = HttpClient::new(HttpConfig {
        timeout: DOWNLOAD_TIMEOUT,
        ..HttpConfig::default()
    })
    .map_err(|e| Message::new(|l| text::http_client_failed(l, &e)))?;
    let core_dirs = CoreDirs {
        cores: dirs.cores.clone(),
        system: dirs.system.clone(),
    };
    CoreManager::open(core_dirs, platform, source, http)
        .map(Arc::new)
        .map_err(|e| Message::new(|l| text::core_manager_failed(l, &e)))
}

/// Built-in preferences plus `[cores.preferred]` (keys are library system ids, converted to database names).
pub(crate) fn preferences(config: &CoresConfig) -> CorePreferences {
    let mut overrides = BTreeMap::new();
    for (system, core) in &config.preferred {
        match emu_library::system(system) {
            Some(info) => {
                overrides.insert(info.core_key().to_owned(), core.clone());
            }
            None => tracing::warn!("[cores.preferred] {system}: unknown system, ignored"),
        }
    }
    let catalog = emu_library::catalog();
    let customs: Vec<(String, Vec<CoreId>)> = catalog
        .customs()
        .filter_map(|custom| {
            let system = catalog.system(&custom.id)?;
            let cores = custom.cores.iter().filter_map(|c| CoreId::new(c)).collect();
            Some((system.core_key().to_owned(), cores))
        })
        .collect();
    let masked: Vec<String> = catalog
        .masked_official()
        .iter()
        .map(|s| s.core_key().to_owned())
        .collect();
    let prefs = CorePreferences::builtin()
        .with_overrides(&overrides)
        .with_custom_systems(&customs, &masked);
    #[cfg(all(test, unix))]
    let prefs = test_machines::replace(prefs);
    prefs
}

/// `[[added_machines]]` of a test, for its thread only.
#[cfg(all(test, unix))]
pub(crate) mod test_machines {
    use std::cell::RefCell;

    use emu_assets::cores::{AddedMachine, CorePreferences};

    thread_local! {
        static MACHINES: RefCell<Option<Vec<AddedMachine>>> = const { RefCell::new(None) };
    }

    pub(crate) fn set(machines: Vec<AddedMachine>) {
        MACHINES.with_borrow_mut(|m| *m = Some(machines));
    }

    pub(super) fn replace(prefs: CorePreferences) -> CorePreferences {
        match MACHINES.with_borrow(Clone::clone) {
            Some(machines) => prefs.with_added_machines(machines),
            None => prefs,
        }
    }
}

/// VICE option switching the JiffyDOS ROMs on.
const JIFFYDOS_OPTION: &str = "vice_jiffydos";

/// What the screen asks its host to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CoresEvent {
    Back,
    /// The core of a system (libretro database name) changed: `[cores.preferred]` to write.
    PreferCore {
        system: String,
        core: CoreId,
    },
    /// « Utiliser pour tous les jeux DOS »: `[core_options.<core>] <key> = <value>` to write.
    SetCoreOption {
        core: String,
        key: String,
        value: String,
    },
}

struct Snapshot {
    installed: Vec<InstalledCore>,
    infos: BTreeMap<CoreId, CoreInfo>,
    catalog: Option<RemoteCatalog>,
    checks: Checks,
    /// Signal of the « BIOS » tab.
    missing_bios: Vec<MissingBios>,
    /// Signal of « Core par système »: libretro database names.
    better_cores: Vec<String>,
}

struct Running {
    job: Job<Result<InstalledCore, CoreError>>,
    progress: Option<Progress>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpKind {
    Remove,
    Rollback,
    Pin(bool),
}

/// A manager call that may wait for the cross-process folder lock: always run in a job.
struct Op {
    kind: OpKind,
    job: Job<Result<(), CoreError>>,
}

enum RowAction {
    Install(CoreId),
    AskRemove(CoreId),
    Remove(CoreId),
    CancelRemove,
    Rollback(CoreId),
    Pin(CoreId, bool),
    Details(CoreId),
    CancelInstall(CoreId),
}

/// See [`CoresUi::install_state`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InstallState {
    /// Nothing running (installed or not: ask the manager).
    Idle,
    /// Waiting for the catalog.
    Queued,
    /// Downloading: `(done, total)` bytes once known.
    Running(Option<(u64, Option<u64>)>),
    /// The last attempt failed; message ready to show.
    Failed(Message),
}

pub(crate) struct CoresUi {
    manager: Option<Arc<CoreManager>>,
    init_error: Option<Message>,
    system_dir: std::path::PathBuf,
    prefs: CorePreferences,
    /// `[cores.preferred]` as written, for [`Self::ignored_preferences`].
    preferred: BTreeMap<String, String>,
    snapshot: Option<Snapshot>,
    dirty: bool,
    filter: RowFilter,
    refresh: Option<Job<Result<RemoteCatalog, CoreError>>>,
    refresh_progress: Option<Progress>,
    refresh_error: Option<Message>,
    installs: BTreeMap<CoreId, Running>,
    ops: BTreeMap<CoreId, Op>,
    /// Cores whose rollback found an altered file: the row offers « Réinstaller ».
    offer_reinstall: BTreeSet<CoreId>,
    /// Installs finished since the last [`CoresUi::take_completed`] (`true` = success).
    completed: Vec<(CoreId, bool)>,
    /// Installs waiting for the first catalog.
    queued: Vec<CoreId>,
    errors: BTreeMap<CoreId, Message>,
    confirm_remove: Option<CoreId>,
    detail: Option<CoreId>,
    /// Firmware of the core shown in `detail`, computed once when it opens (MD5 of BIOS files: not per frame).
    detail_firmware: Vec<FirmwareStatus>,
    /// « Activer JiffyDOS pour tous les jeux C64 » clicked: `(core, option, value)` for `[core_options]`.
    detail_option: Option<(String, String, String)>,
    /// Message shown after `detail_option`.
    detail_note: Option<Tr>,
    /// A dialog of the host is open over this screen: Échap belongs to it.
    modal_open: bool,
    in_use: Option<CoreId>,
    /// Where the cores run (tests: another one).
    platform: Option<Platform>,
    focus_first: bool,
    focus_confirm: bool,
    /// Tab shown; kept while the program runs.
    pub(crate) tab: CoresTab,
    /// Free BIOS section (EmuTOS).
    pub(crate) bios: BiosUi,
    /// « Importer un BIOS… » dialog; drawn by the library over any page.
    pub(crate) import: ImportUi,
    /// « Ajouter un système non testé… ».
    add: add::AddUi,
}

impl CoresUi {
    pub(crate) fn open(dirs: &DataDirs, config: &Config) -> Self {
        let (manager, init_error) = match open_core_manager(dirs, config) {
            Ok(m) => (Some(m), None),
            Err(e) => (None, Some(e)),
        };
        let mut ui = Self::new(
            manager,
            init_error,
            dirs.system.clone(),
            preferences(&config.cores),
            config.language(),
        );
        let bios = open_free_bios_manager(dirs)
            .inspect_err(|e| tracing::warn!("{}", e.log()))
            .ok();
        ui.bios = BiosUi::new(bios, config.computer.emutos_variant.as_deref());
        ui.preferred.clone_from(&config.cores.preferred);
        ui.set_cache_dir(dirs.cache_dir());
        ui.set_content_accepted(config.custom_systems.content_accepted.clone());
        ui
    }

    pub(crate) fn new(
        manager: Option<Arc<CoreManager>>,
        init_error: Option<Message>,
        system_dir: std::path::PathBuf,
        prefs: CorePreferences,
        lang: Lang,
    ) -> Self {
        let system_dir_for_import = system_dir.clone();
        let manager_for_import = manager.clone();
        Self {
            manager,
            init_error,
            system_dir,
            prefs,
            preferred: BTreeMap::new(),
            snapshot: None,
            dirty: true,
            filter: RowFilter::default(),
            refresh: None,
            refresh_progress: None,
            refresh_error: None,
            installs: BTreeMap::new(),
            ops: BTreeMap::new(),
            offer_reinstall: BTreeSet::new(),
            completed: Vec::new(),
            queued: Vec::new(),
            errors: BTreeMap::new(),
            confirm_remove: None,
            detail: None,
            detail_firmware: Vec::new(),
            detail_option: None,
            detail_note: None,
            modal_open: false,
            in_use: None,
            platform: crate::platform::current_platform(),
            focus_first: true,
            focus_confirm: false,
            tab: CoresTab::default(),
            bios: BiosUi::new(None, None),
            import: ImportUi::new(system_dir_for_import, manager_for_import, lang),
            add: add::AddUi::default(),
        }
    }

    /// `[cores.preferred]` changed (« Core par système »).
    pub(crate) fn set_preferences(&mut self, config: &CoresConfig) {
        self.prefs = preferences(config);
        self.preferred.clone_from(&config.preferred);
        self.dirty = true;
    }

    /// Before a link to a tab: closes what replaces the tabs. A system being added is kept: its choices would be lost.
    pub(crate) fn show_tabs(&mut self) {
        self.detail = None;
        self.close_add_list();
    }

    /// The core being played (its actions are disabled), `None` back in the library.
    pub(crate) fn set_in_use(&mut self, id: Option<CoreId>) {
        self.in_use = id;
    }

    /// Core of the game being played, if any.
    pub(crate) fn in_use(&self) -> Option<&CoreId> {
        self.in_use.as_ref()
    }

    /// A core install is running (a download).
    pub(crate) fn installing(&self) -> bool {
        !self.installs.is_empty()
    }

    /// Installs that finished (or failed) since the last call, for the library launch flow.
    pub(crate) fn take_completed(&mut self) -> Vec<(CoreId, bool)> {
        std::mem::take(&mut self.completed)
    }

    #[cfg(test)]
    pub(crate) fn push_completed(&mut self, id: CoreId, ok: bool) {
        self.completed.push((id, ok));
    }

    /// Firmware states changed (free BIOS installed or removed).
    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
        self.bios.mark_dirty();
    }

    pub(crate) fn manager(&self) -> Option<&Arc<CoreManager>> {
        self.manager.as_ref()
    }

    /// Where an install of `id` stands, for screens other than this one (first-run wizard).
    pub(crate) fn install_state(&self, id: &CoreId) -> InstallState {
        if let Some(run) = self.installs.get(id) {
            return InstallState::Running(run.progress.map(|p| (p.done, p.total)));
        }
        if self.queued.contains(id) {
            return InstallState::Queued;
        }
        match self.errors.get(id) {
            Some(e) => InstallState::Failed(e.clone()),
            None => InstallState::Idle,
        }
    }

    /// Last failed catalog refresh (no network, server down): queued installs were dropped.
    pub(crate) fn refresh_error(&self) -> Option<&Message> {
        self.refresh_error.as_ref()
    }

    /// Installs `id` now, or as soon as the catalog is known (checked first when there is none).
    pub(crate) fn request_install(&mut self, id: CoreId, ctx: &egui::Context) {
        let Some(manager) = self.manager.clone() else {
            return;
        };
        if manager.catalog().is_some_and(|c| c.cores.contains_key(&id)) {
            self.start_install(id, ctx);
        } else {
            if !self.queued.contains(&id) {
                self.queued.push(id);
            }
            self.start_refresh(ctx);
        }
    }

    fn notify(ctx: &egui::Context) -> Notify {
        let ctx = ctx.clone();
        Arc::new(move || ctx.request_repaint())
    }

    fn start_refresh(&mut self, ctx: &egui::Context) {
        let Some(manager) = self.manager.clone() else {
            return;
        };
        if self.refresh.is_some() {
            return;
        }
        self.refresh_error = None;
        self.refresh_progress = None;
        self.refresh = Some(Job::spawn(
            "cores-refresh",
            Self::notify(ctx),
            move |progress, cancel| manager.refresh(progress, cancel),
        ));
    }

    fn start_install(&mut self, id: CoreId, ctx: &egui::Context) {
        let Some(manager) = self.manager.clone() else {
            return;
        };
        if self.installs.contains_key(&id) {
            return;
        }
        self.errors.remove(&id);
        self.offer_reinstall.remove(&id);
        let target = id.clone();
        let job = Job::spawn(
            &format!("core-{id}"),
            Self::notify(ctx),
            move |progress, cancel| manager.install(&target, progress, cancel),
        );
        self.installs.insert(
            id,
            Running {
                job,
                progress: None,
            },
        );
    }

    fn start_op(&mut self, id: CoreId, kind: OpKind, ctx: &egui::Context) {
        let Some(manager) = self.manager.clone() else {
            return;
        };
        if self.ops.contains_key(&id) || self.installs.contains_key(&id) {
            return;
        }
        self.errors.remove(&id);
        self.offer_reinstall.remove(&id);
        let target = id.clone();
        let job = Job::spawn(
            &format!("core-op-{id}"),
            Self::notify(ctx),
            move |_progress, _cancel| match kind {
                OpKind::Remove => manager.remove(&target),
                OpKind::Rollback => manager.rollback(&target).map(|_| ()),
                OpKind::Pin(p) => manager.set_pinned(&target, p),
            },
        );
        self.ops.insert(id, Op { kind, job });
    }

    /// Drains job events of the refresh, installs and manager operations (also called while another page is
    /// shown, so that an install started from the library finishes and is reported).
    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        self.import.set_language(lang::of(ctx));
        self.bios.poll();
        let mut refreshed = None;
        if let Some(job) = &mut self.refresh {
            for ev in job.poll() {
                match ev {
                    JobEvent::Progress(p) => self.refresh_progress = Some(p),
                    JobEvent::Done(r) => refreshed = Some(r),
                }
            }
        }
        if let Some(result) = refreshed {
            self.refresh = None;
            self.refresh_progress = None;
            self.dirty = true;
            match result {
                Ok(_) => {
                    for id in std::mem::take(&mut self.queued) {
                        self.start_install(id, ctx);
                    }
                }
                Err(e) => {
                    self.queued.clear();
                    self.refresh_error = Some(text::error(&e));
                }
            }
        }
        let mut done: Vec<(CoreId, Result<InstalledCore, CoreError>)> = Vec::new();
        for (id, run) in &mut self.installs {
            for ev in run.job.poll() {
                match ev {
                    JobEvent::Progress(p) => run.progress = Some(p),
                    JobEvent::Done(r) => done.push((id.clone(), r)),
                }
            }
            if run.job.is_finished() && !done.iter().any(|(d, _)| d == id) {
                // Worker ended without a result (panic): do not wait forever.
                done.push((
                    id.clone(),
                    Err(CoreError::Manifest("task interrupted".to_owned())),
                ));
            }
        }
        for (id, result) in done {
            self.installs.remove(&id);
            self.dirty = true;
            self.completed.push((id.clone(), result.is_ok()));
            if let Err(e) = result {
                self.errors.insert(id, text::error(&e));
            }
        }
        let mut finished: Vec<(CoreId, OpKind, Result<(), CoreError>)> = Vec::new();
        for (id, op) in &mut self.ops {
            for ev in op.job.poll() {
                if let JobEvent::Done(r) = ev {
                    finished.push((id.clone(), op.kind, r));
                }
            }
            if op.job.is_finished() && !finished.iter().any(|(d, ..)| d == id) {
                finished.push((
                    id.clone(),
                    op.kind,
                    Err(CoreError::Manifest("task interrupted".to_owned())),
                ));
            }
        }
        for (id, kind, result) in finished {
            self.ops.remove(&id);
            self.dirty = true;
            match result {
                Ok(()) => {}
                Err(CoreError::Tampered { .. }) if kind == OpKind::Rollback => {
                    self.errors
                        .insert(id.clone(), text::ROLLBACK_TAMPERED.into());
                    self.offer_reinstall.insert(id);
                }
                Err(e) => {
                    self.errors.insert(id, text::error(&e));
                }
            }
        }
        self.drive_add(ctx);
    }

    /// From the snapshot (installed cores); otherwise computed once (cores not installed).
    fn firmware_for(&self, id: &CoreId) -> Vec<FirmwareStatus> {
        if let Some(f) = self
            .snapshot
            .as_ref()
            .and_then(|s| s.checks.firmware.get(id))
        {
            return f.clone();
        }
        self.manager
            .as_ref()
            .map(|m| m.firmware_status(id))
            .unwrap_or_default()
    }

    /// Set by the host each frame: while its dialog is open, Échap does not leave this screen.
    pub(crate) fn set_modal_open(&mut self, open: bool) {
        self.modal_open = open;
    }

    fn rebuild_snapshot(&mut self) {
        let Some(manager) = &self.manager else {
            return;
        };
        let installed = manager.installed();
        let mut checks = Checks::default();
        for core in &installed {
            if matches!(core.origin, Origin::Buildbot { .. })
                && let Err(CoreError::Tampered { .. }) = manager.verified_path(&core.id)
            {
                checks.tampered.insert(core.id.clone());
            }
            checks
                .firmware
                .insert(core.id.clone(), manager.firmware_status(&core.id));
        }
        let known = KnownFirmware::builtin();
        let wanted: BTreeSet<&CoreId> = self.prefs.systems().flat_map(|(_, c)| c.iter()).collect();
        for id in wanted {
            // No game here: the system of the core's table (Mega CD for genesis_plus_gx), default variant.
            let Some(system) = crate::launch_firmware::firmware_system_for(&self.prefs, id, None)
            else {
                continue;
            };
            match check_core_firmware(&self.system_dir, &self.prefs, id, &system, None, &known) {
                Some(Ok(check)) => {
                    checks.required.insert(id.clone(), check);
                }
                Some(Err(e)) => tracing::warn!("BIOS check of {id}: {e}"),
                None => {}
            }
        }
        let infos = manager.infos();
        let ids: Vec<CoreId> = installed.iter().map(|c| c.id.clone()).collect();
        checks.enhancements = crate::firmware_hints::installed_enhancements(
            &ids,
            &infos,
            &self.prefs,
            &self.system_dir,
        );
        checks.ps1 = crate::ps1_bios::scan(&self.system_dir);
        let ignored = ignored_firmware(&self.prefs, emu_library::catalog().customs());
        self.snapshot = Some(Snapshot {
            missing_bios: missing_bios(&self.prefs, &installed, &checks, &ignored),
            better_cores: better_core_systems(&self.prefs, &installed, self.platform),
            installed,
            infos,
            catalog: manager.catalog(),
            checks,
        });
        self.dirty = false;
        if let Some(id) = self.detail.clone() {
            self.detail_firmware = self.firmware_for(&id);
        }
    }

    fn apply(&mut self, action: RowAction, ctx: &egui::Context) {
        match action {
            RowAction::Install(id) => self.start_install(id, ctx),
            RowAction::AskRemove(id) => {
                self.confirm_remove = Some(id);
                self.focus_confirm = true;
            }
            RowAction::CancelRemove => self.confirm_remove = None,
            RowAction::Remove(id) => {
                self.confirm_remove = None;
                self.start_op(id, OpKind::Remove, ctx);
            }
            RowAction::Rollback(id) => self.start_op(id, OpKind::Rollback, ctx),
            RowAction::Pin(id, pinned) => self.start_op(id, OpKind::Pin(pinned), ctx),
            RowAction::Details(id) => {
                self.detail_firmware = self.firmware_for(&id);
                self.detail = Some(id);
                self.detail_note = None;
                self.focus_first = true;
            }
            RowAction::CancelInstall(id) => {
                if let Some(run) = self.installs.get(&id) {
                    run.job.cancel();
                }
            }
        }
    }

    /// Draws the screen; returns what the host must do.
    pub(crate) fn show(&mut self, ui: &mut Ui) -> Option<CoresEvent> {
        let l = lang::of(ui.ctx());
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        if self.dirty {
            self.rebuild_snapshot();
            // The focus of a button that is gone moves in the next frame.
            ctx.request_repaint();
        }
        let mut event = None;
        let escape = !self.modal_open
            && !self.import.is_active()
            && ui.input(|i| i.key_pressed(egui::Key::Escape));

        ui.horizontal(|ui| {
            ui.heading(text::TITLE.get(l));
        });
        if self.manager.is_none() {
            ui.colored_label(ERROR, text::NO_MANAGER.get(l));
            if let Some(e) = &self.init_error {
                ui.label(e.shown(l));
            }
            if ui.button(text::BACK.get(l)).clicked() || escape {
                event = Some(CoresEvent::Back);
            }
            return event;
        }
        // Before the content, which takes all the height left.
        egui::Panel::bottom("cores-hint")
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                ui.label(RichText::new(text::NAV_HINT.get(l)).small().weak());
            });
        self.header(ui, &ctx, &mut event);

        if let Some(id) = self.detail.clone() {
            if escape {
                self.detail = None;
            } else {
                self.detail_view(ui, &id);
                if let Some((core, key, value)) = self.detail_option.take() {
                    event = Some(CoresEvent::SetCoreOption { core, key, value });
                }
            }
        } else if self.add_open() {
            self.add_view(ui, escape);
        } else {
            let confirming = self.tab == CoresTab::Cores && self.confirm_remove.is_some();
            if escape && confirming {
                self.confirm_remove = None;
            } else if escape {
                event = Some(CoresEvent::Back);
            }
            let enabled = !self.modal_open && !self.import.is_active();
            if let Some(tab) = tabs::bar(ui, "cores", &self.tabs(), self.tab, enabled) {
                self.tab = tab;
            }
            ui.separator();
            match self.tab {
                CoresTab::Cores => {
                    self.filter_bar(ui);
                    ui.separator();
                    for a in self.list(ui) {
                        self.apply(a, &ctx);
                    }
                }
                CoresTab::PerSystem => {
                    if let Some(e) = self.tab_area(ui, Self::core_choice) {
                        event = Some(e);
                    }
                }
                CoresTab::Bios => {
                    self.tab_area(ui, |cores, ui| {
                        cores.missing_bios_lines(ui);
                        cores.bios.show(ui, &ctx);
                    });
                    if let Some((core, key, value)) = self.bios.use_for_all.take() {
                        event = Some(CoresEvent::SetCoreOption { core, key, value });
                    }
                }
            }
        }
        if event == Some(CoresEvent::Back) {
            // The next visit starts from the tabs, with a focus a pad can move.
            self.show_tabs();
            self.focus_first = true;
        }
        event
    }

    fn tabs(&self) -> [Tab<CoresTab>; 3] {
        let signals = self.snapshot.as_ref();
        CoresTab::ALL.map(|id| Tab {
            id,
            label: id.label(),
            signal: signals.map_or(0, |s| match id {
                CoresTab::Cores => 0,
                CoresTab::PerSystem => s.better_cores.len(),
                CoresTab::Bios => s.missing_bios.len(),
            }),
        })
    }

    /// The content of the tab shown, which scrolls on its own.
    fn tab_area<R>(&mut self, ui: &mut Ui, content: impl FnOnce(&mut Self, &mut Ui) -> R) -> R {
        ScrollArea::vertical()
            .id_salt(self.tab)
            .auto_shrink([false, false])
            .show(ui, |ui| content(self, ui))
            .inner
    }

    fn core_name(&self, id: &CoreId) -> String {
        self.snapshot
            .as_ref()
            .and_then(|s| s.infos.get(id))
            .map_or_else(|| id.to_string(), |i| sanitize_core_text(&i.display_name))
    }

    /// Top of the « BIOS » tab: what its signal counts, one line per file.
    fn missing_bios_lines(&mut self, ui: &mut Ui) {
        let l = lang::of(ui.ctx());
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        if snapshot.missing_bios.is_empty() {
            return;
        }
        ui.label(RichText::new(text::MISSING_BIOS_TITLE.get(l)).strong());
        let mut import = None;
        for MissingBios { file, cores } in &snapshot.missing_bios {
            let names: Vec<String> = cores.iter().map(|c| self.core_name(c)).collect();
            ui.horizontal_wrapped(|ui| {
                let line = text::missing_bios(l, &sanitize_core_text(file), &names.join(", "));
                ui.colored_label(WARNING, line);
                if ui.small_button(text::IMPORT_ONE.get(l)).clicked() {
                    import = Some(file.clone());
                }
            });
        }
        ui.separator();
        if import.is_some() {
            self.import.start(import);
        }
    }

    /// Lines of `[cores.preferred]` that change nothing: the player wrote them, only the player can correct them.
    fn ignored_preferences(&self) -> Vec<Message> {
        self.preferred
            .iter()
            .filter_map(|(system, core)| {
                if emu_library::system(system).is_none() {
                    Some(Message::new(|l| text::preferred_unknown_system(l, system)))
                } else if CoreId::new(core.trim()).is_none() {
                    Some(Message::new(|l| {
                        text::preferred_invalid_core(l, system, core)
                    }))
                } else {
                    None
                }
            })
            .collect()
    }

    fn visible_rows(&self) -> Vec<CoreRow> {
        let Some(s) = &self.snapshot else {
            return Vec::new();
        };
        rows(
            &s.installed,
            s.catalog.as_ref(),
            &s.infos,
            &self.prefs,
            &self.filter,
            self.in_use.as_ref(),
            &s.checks,
        )
    }

    fn header(&mut self, ui: &mut Ui, ctx: &egui::Context, event: &mut Option<CoresEvent>) {
        let l = lang::of(ui.ctx());
        let Some(manager) = self.manager.clone() else {
            return;
        };
        let source = manager.source();
        if source.is_official() {
            ui.label(RichText::new(text::OFFICIAL_SOURCE.get(l)).small().weak());
        } else {
            ui.colored_label(WARNING, text::source_custom(l, source.base()));
        }
        for line in self.ignored_preferences() {
            ui.colored_label(WARNING, line.shown(l));
        }
        let fetched = self
            .snapshot
            .as_ref()
            .and_then(|s| s.catalog.as_ref())
            .map(|c| c.fetched_unix);
        let checked = match fetched {
            Some(t) => {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                text::checked_ago(l, now.saturating_sub(t))
            }
            None => text::NEVER_CHECKED.get(l).to_owned(),
        };
        ui.label(RichText::new(checked).small());

        let rows = self.visible_rows();
        let updatable: Vec<CoreId> = rows
            .iter()
            .filter(|r| r.can_update() && !self.installs.contains_key(&r.id))
            .map(|r| r.id.clone())
            .collect();
        let recommended = self
            .snapshot
            .as_ref()
            .map(|s| recommended_missing(&self.prefs, &s.installed))
            .unwrap_or_default();
        let refreshing = self.refresh.is_some();
        ui.horizontal_wrapped(|ui| {
            let back = ui.button(text::BACK.get(l));
            if std::mem::take(&mut self.focus_first) {
                back.request_focus();
            }
            if back.clicked() {
                *event = Some(CoresEvent::Back);
            }
            if ui
                .add_enabled(!refreshing, Button::new(text::REFRESH.get(l)))
                .clicked()
            {
                self.start_refresh(ctx);
            }
            if ui.button(text::IMPORT_BUTTON.get(l)).clicked() {
                self.import.start(None);
            }
            if ui.button(text::ADD_BUTTON.get(l)).clicked() {
                self.open_add();
            }
            if ui
                .add_enabled(
                    !updatable.is_empty(),
                    Button::new(text::update_all(l, updatable.len())),
                )
                .clicked()
            {
                for id in updatable {
                    self.start_install(id, ctx);
                }
            }
            if ui
                .add_enabled(
                    !recommended.is_empty() && !refreshing,
                    Button::new(text::INSTALL_RECOMMENDED.get(l)),
                )
                .clicked()
            {
                for id in recommended {
                    self.request_install(id, ctx);
                }
            }
        });
        if refreshing {
            ui.horizontal(|ui| {
                ui.label(text::REFRESHING.get(l));
                match self.refresh_progress {
                    Some(p) => ui.label(text::progress(l, p.done, p.total)),
                    None => ui.spinner(),
                };
            });
            if !self.queued.is_empty() {
                ui.label(RichText::new(text::queued_waiting(l, self.queued.len())).small());
            }
        }
        if let Some(e) = &self.refresh_error {
            crate::copyable::message(ui, ERROR, e.shown(l));
        }
    }

    /// 3.0 check of a row: fallback in blue (never red), problems in orange, with the import button.
    /// `notice`: licence notice of ROMs built into the core (`builtin_firmware`), shown under a `Builtin` state.
    /// `files`: every file of a region table (PlayStation: one BIOS per region), empty otherwise.
    fn required_line(
        &mut self,
        ui: &mut Ui,
        check: &emu_assets::cores::FirmwareCheck,
        notice: Option<&str>,
        files: &[String],
    ) {
        let l = lang::of(ui.ctx());
        let wanted = check.wanted.as_deref().unwrap_or_default();
        let seen = self
            .snapshot
            .as_ref()
            .and_then(|s| s.checks.ps1.get(wanted))
            .cloned();
        ui.horizontal_wrapped(|ui| {
            let importable = match &check.state {
                FirmwareState::Ok | FirmwareState::Free { .. } | FirmwareState::Unverified => {
                    ui.label(
                        RichText::new(text::required_ok(l, wanted, seen.as_ref()))
                            .small()
                            .weak(),
                    );
                    false
                }
                FirmwareState::Builtin { label } => {
                    ui.label(
                        RichText::new(text::firmware_state(
                            l,
                            &FirmwareState::Builtin {
                                label: label.clone(),
                            },
                        ))
                        .small()
                        .weak(),
                    );
                    false
                }
                FirmwareState::CoreFallback { label } => {
                    ui.colored_label(
                        INFO,
                        RichText::new(text::core_fallback_files(
                            l,
                            l.pick(label),
                            wanted,
                            files,
                            &check.others_present,
                        ))
                        .small(),
                    );
                    true
                }
                state => {
                    ui.colored_label(
                        WARNING,
                        RichText::new(text::required_problem(l, wanted, state)).small(),
                    );
                    true
                }
            };
            if let (FirmwareState::Builtin { .. }, Some(notice)) = (&check.state, notice) {
                ui.label(
                    RichText::new(text::builtin_notice(l, notice))
                        .small()
                        .weak(),
                );
            }
            if importable {
                let label = if wanted.to_ascii_lowercase().starts_with("kick") {
                    text::IMPORT_KICKSTART
                } else {
                    text::IMPORT_BUTTON
                };
                if ui.small_button(label.get(l)).clicked() {
                    self.import.start(Some(wanted.to_owned()));
                }
            }
        });
    }

    /// `Optional` original files of an installed core (ADR 0023 §5): state, benefit and « Importer un BIOS… » when
    /// the file is not verified. `Fallback` files are already on the 3.0 line (`required_line`).
    fn enhancement_lines(&mut self, ui: &mut Ui, id: &CoreId) {
        let l = lang::of(ui.ctx());
        use crate::firmware_hints::{HintState, hint_state, system_name};
        use emu_assets::cores::EnhancementKind;
        let Some(list) = self
            .snapshot
            .as_ref()
            .and_then(|s| s.checks.enhancements.get(id))
        else {
            return;
        };
        let lines: Vec<(String, String, HintState)> = list
            .iter()
            .filter(|e| e.enhancement.kind == EnhancementKind::Optional)
            .map(|e| {
                let f = &e.enhancement;
                (
                    f.file.clone(),
                    text::enhancement_line(
                        l,
                        &f.file,
                        &system_name(&e.database),
                        hint_state(&f.state),
                        l.pick(&f.benefit),
                    ),
                    hint_state(&f.state),
                )
            })
            .collect();
        if lines.is_empty() {
            return;
        }
        ui.label(RichText::new(text::ENHANCED_BY.get(l)).small());
        let mut import = None;
        for (file, line, state) in &lines {
            ui.horizontal_wrapped(|ui| {
                let label = RichText::new(line).small();
                if *state == HintState::Present {
                    ui.label(label.weak());
                } else {
                    ui.colored_label(INFO, label);
                    if ui.small_button(text::IMPORT_BUTTON.get(l)).clicked() {
                        import = Some(file.clone());
                    }
                }
            });
        }
        if lines.iter().any(|(_, _, s)| *s != HintState::Present) {
            ui.label(RichText::new(text::NEVER_DOWNLOADED.get(l)).small().weak());
        }
        if let Some(file) = import {
            self.import.start(Some(file));
        }
    }

    /// « Core par système »: the core of each system (design v3.0 §3.3). Writes nothing itself: the library
    /// saves `[cores.preferred]`. A core that is not installed can be chosen; its row offers « Installer ».
    fn core_choice(&mut self, ui: &mut Ui) -> Option<CoresEvent> {
        let l = lang::of(ui.ctx());
        // Single-core systems are listed too (« 3DO : Opera »), without a choice: the user sees which core runs
        // each system and whether it is installed.
        let systems = choice_systems(&self.prefs);
        if systems.is_empty() {
            return None;
        }
        let installed: BTreeSet<CoreId> = self
            .snapshot
            .as_ref()
            .map(|s| s.installed.iter().map(|c| c.id.clone()).collect())
            .unwrap_or_default();
        let mut event = None;
        for (system, cores) in systems {
            let name = emu_library::systems()
                .iter()
                .find(|s| s.core_key() == system)
                .map_or_else(|| system.clone(), |s| s.name.clone());
            let current = self.prefs.for_system(&system).first().cloned();
            ui.horizontal_wrapped(|ui| {
                ui.label(text::field_label(l, &name));
                let mut sorted = cores.clone();
                sorted.sort();
                for core in sorted {
                    let mut label = self.core_name(&core);
                    if let Some(hint) = text::core_choice_hint(core.as_str()) {
                        label.push_str(&format!(" ({})", hint.get(l)));
                    }
                    let on = self.prefs.recommended_on(&core);
                    if let Some(r) = text::recommended_on(l, &on) {
                        label.push_str(&format!(" ({r})"));
                    }
                    if !installed.contains(&core) {
                        label.push_str(&format!(" — {}", text::CORE_NOT_INSTALLED.get(l)));
                    }
                    let mut rich = RichText::new(label);
                    if self.platform.is_some_and(|p| on.contains(&p)) {
                        rich = rich.strong();
                    }
                    let selected = current.as_ref() == Some(&core);
                    if cores.len() == 1 {
                        // Nothing to choose: shown, not focusable.
                        ui.label(rich);
                    } else if ui.selectable_label(selected, rich).clicked() && !selected {
                        event = Some(CoresEvent::PreferCore {
                            system: system.clone(),
                            core: core.clone(),
                        });
                    }
                }
            });
            let better = self.snapshot.as_ref().map(|s| &s.better_cores);
            if better.is_some_and(|b| b.contains(&system)) {
                ui.colored_label(WARNING, text::BETTER_CORE.get(l));
            }
            // The chosen core is not installed: install it from here (7.0: one click for SwanStation or
            // Beetle PSX), its row in the « Cores » tab offers the same.
            let Some(core) = current.filter(|c| !installed.contains(c)) else {
                continue;
            };
            if let Some(run) = self.installs.get(&core) {
                ui.horizontal(|ui| {
                    ui.spinner();
                    if let Some(p) = run.progress {
                        ui.label(text::progress(l, p.done, p.total));
                    }
                });
                continue;
            }
            if let Some(e) = self.errors.get(&core) {
                crate::copyable::message(ui, ERROR, e.shown(l));
            }
            if ui
                .small_button(text::install_chosen(l, core.as_str()))
                .clicked()
            {
                let ctx = ui.ctx().clone();
                self.request_install(core, &ctx);
            }
        }
        event
    }

    fn filter_bar(&mut self, ui: &mut Ui) {
        let l = lang::of(ui.ctx());
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.filter.scope,
                Scope::Release,
                text::SCOPE_RELEASE.get(l),
            );
            ui.selectable_value(&mut self.filter.scope, Scope::All, text::SCOPE_ALL.get(l));
            if self.filter.scope == Scope::All {
                ui.label(text::SEARCH.get(l));
                ui.text_edit_singleline(&mut self.filter.search);
            }
        });
    }

    fn list(&mut self, ui: &mut Ui) -> Vec<RowAction> {
        let l = lang::of(ui.ctx());
        let rows = self.visible_rows();
        let mut actions = Vec::new();
        if rows.is_empty() {
            ui.label(text::nothing_to_show(l));
        }
        if self.snapshot.as_ref().is_some_and(|s| s.catalog.is_none()) {
            ui.label(RichText::new(text::no_catalog_hint(l)).small().weak());
        }
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for row in &rows {
                    self.row_ui(ui, row, &mut actions);
                }
            });
        actions
    }

    fn row_ui(&mut self, ui: &mut Ui, row: &CoreRow, actions: &mut Vec<RowAction>) {
        let l = lang::of(ui.ctx());
        let running = self.installs.get(&row.id).map(|r| r.progress);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&row.name).strong());
                let (label, color) = match row.state {
                    CoreState::NotInstalled => (text::STATE_NOT_INSTALLED.get(l), Color32::GRAY),
                    CoreState::UpToDate => (text::STATE_UP_TO_DATE.get(l), GOOD),
                    CoreState::UpdateAvailable => (text::STATE_UPDATE.get(l), INFO),
                    CoreState::Manual => (text::STATE_MANUAL.get(l), Color32::LIGHT_GRAY),
                    CoreState::Tampered => (text::STATE_TAMPERED.get(l), ERROR),
                };
                ui.colored_label(color, label);
                if row.pinned {
                    ui.colored_label(WARNING, text::STATE_PINNED.get(l));
                }
                if row.recommended {
                    ui.label(RichText::new(text::RECOMMENDED.get(l)).small().weak());
                }
                if row.in_use {
                    ui.colored_label(WARNING, text::IN_USE.get(l));
                }
            });
            ui.horizontal_wrapped(|ui| {
                let mut parts: Vec<String> = Vec::new();
                if !row.systems.is_empty() {
                    parts.push(row.systems.join(", "));
                }
                if let Some(l) = &row.license {
                    parts.push(l.clone());
                }
                match (row.state, row.installed) {
                    (CoreState::Manual, _) => parts.push(text::MANUAL.get(l).to_owned()),
                    (_, Some(d)) => parts.push(text::installed(l, d)),
                    _ => {}
                }
                if let Some(d) = row.available {
                    parts.push(text::available(l, d));
                }
                ui.label(RichText::new(parts.join(" · ")).small().weak());
            });
            let fw = text::firmware_summary(l, row.firmware_missing, row.firmware_wrong);
            if !fw.is_empty() {
                ui.colored_label(WARNING, RichText::new(fw).small());
            }
            if let Some(check) = &row.required {
                let notice = self
                    .prefs
                    .builtin_firmware(&row.id)
                    .map(|b| l.pick(&b.notice).to_owned());
                let files = region_files(&self.prefs, &row.id);
                self.required_line(ui, check, notice.as_deref(), &files);
            }
            self.enhancement_lines(ui, &row.id);
            if let Some(e) = self.errors.get(&row.id) {
                crate::copyable::message(ui, ERROR, e.shown(l));
            }
            let op = self.ops.get(&row.id).map(|o| o.kind);
            if op.is_none()
                && running.is_none()
                && self.offer_reinstall.contains(&row.id)
                && ui.button(text::REINSTALL.get(l)).clicked()
            {
                actions.push(RowAction::Install(row.id.clone()));
            }
            if let Some(progress) = running {
                ui.horizontal(|ui| {
                    install_progress(ui, progress.map(|p| (p.done, p.total)));
                    if ui.button(text::CANCEL.get(l)).clicked() {
                        actions.push(RowAction::CancelInstall(row.id.clone()));
                    }
                });
            } else if let Some(kind) = op {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(text::op_running(
                        l,
                        match kind {
                            OpKind::Remove => text::OP_REMOVING,
                            OpKind::Rollback => text::OP_ROLLING_BACK,
                            OpKind::Pin(_) => text::OP_PINNING,
                        },
                    ));
                });
            } else if self.confirm_remove.as_ref() == Some(&row.id) {
                ui.horizontal(|ui| {
                    ui.label(text::confirm_remove(l, &row.name));
                    let no = ui.button(text::CONFIRM_REMOVE_NO.get(l));
                    if std::mem::take(&mut self.focus_confirm) {
                        no.request_focus();
                    }
                    if no.clicked() {
                        actions.push(RowAction::CancelRemove);
                    }
                    if ui.button(text::CONFIRM_REMOVE_YES.get(l)).clicked() {
                        actions.push(RowAction::Remove(row.id.clone()));
                    }
                });
            } else {
                self.row_buttons(ui, row, actions);
            }
        });
    }

    fn row_buttons(&self, ui: &mut Ui, row: &CoreRow, actions: &mut Vec<RowAction>) {
        let l = lang::of(ui.ctx());
        let idle = !row.in_use;
        ui.horizontal_wrapped(|ui| {
            let primary = match row.state {
                CoreState::NotInstalled => Some((text::INSTALL.get(l), row.downloadable)),
                CoreState::UpdateAvailable => Some((text::UPDATE.get(l), true)),
                CoreState::Tampered => Some((text::REINSTALL.get(l), row.downloadable)),
                CoreState::Manual => Some((text::INSTALL.get(l), row.downloadable)),
                CoreState::UpToDate => None,
            };
            if let Some((label, available)) = primary
                && ui
                    .add_enabled(available && idle, Button::new(label))
                    .clicked()
            {
                actions.push(RowAction::Install(row.id.clone()));
            }
            if row.is_installed() {
                if row.has_previous
                    && ui
                        .add_enabled(idle, Button::new(text::ROLLBACK.get(l)))
                        .clicked()
                {
                    actions.push(RowAction::Rollback(row.id.clone()));
                }
                if matches!(
                    row.state,
                    CoreState::UpToDate | CoreState::UpdateAvailable | CoreState::Tampered
                ) {
                    let label = if row.pinned {
                        text::UNPIN.get(l)
                    } else {
                        text::PIN.get(l)
                    };
                    if ui.button(label).clicked() {
                        actions.push(RowAction::Pin(row.id.clone(), !row.pinned));
                    }
                }
                if ui
                    .add_enabled(idle, Button::new(text::REMOVE.get(l)))
                    .clicked()
                {
                    actions.push(RowAction::AskRemove(row.id.clone()));
                }
            }
            if ui.button(text::DETAILS.get(l)).clicked() {
                actions.push(RowAction::Details(row.id.clone()));
            }
        });
    }

    fn detail_view(&mut self, ui: &mut Ui, id: &CoreId) {
        let l = lang::of(ui.ctx());
        let Some(manager) = self.manager.clone() else {
            return;
        };
        let info = manager.info(id);
        let name = info.as_ref().map_or_else(
            || id.as_str().to_owned(),
            |i| sanitize_core_text(&i.display_name),
        );
        let close = ui.button(text::DETAIL_CLOSE.get(l));
        if std::mem::take(&mut self.focus_first) {
            close.request_focus();
        }
        if close.clicked() {
            self.detail = None;
        }
        ui.heading(name);
        let Some(info) = info else {
            ui.label(text::no_catalog_hint(l));
            return;
        };
        // What does not fit scrolls; the button and the name above stay.
        let page = egui::Id::unique(("core-details", id));
        let area = page_area(ui, page, false, |ui| self.detail_body(ui, id, &info));
        self.page_keys(ui, page, &area, &[close], &area.inner, &[]);
    }

    /// [`scroll_keys`], unless a window over the page has the keys.
    fn page_keys<R>(
        &self,
        ui: &Ui,
        page: egui::Id,
        area: &ScrollAreaOutput<R>,
        above: &[Response],
        inside: &[Response],
        below: &[Response],
    ) {
        if !self.modal_open && !self.import.is_active() {
            scroll_keys(ui, page, area, above, inside, below);
        }
    }

    /// What scrolls under the name of the core; returns its buttons, in order.
    fn detail_body(&mut self, ui: &mut Ui, id: &CoreId, info: &CoreInfo) -> Vec<Response> {
        let l = lang::of(ui.ctx());
        if let Some(d) = &info.description {
            ui.label(sanitize_core_text(d));
        }
        if !info.extensions.is_empty() {
            ui.label(text::labeled(
                l,
                text::DETAIL_EXTENSIONS.get(l),
                &info.extensions.join(", "),
            ));
        }
        let mut buttons = Vec::new();
        ui.separator();
        ui.label(RichText::new(text::DETAIL_FIRMWARE.get(l)).strong());
        let statuses = &self.detail_firmware;
        if statuses.is_empty() {
            ui.label(text::DETAIL_NO_FIRMWARE.get(l));
        }
        for f in statuses {
            let kind = if f.spec.optional {
                text::FIRMWARE_OPTIONAL.get(l)
            } else {
                text::FIRMWARE_REQUIRED.get(l)
            };
            let color = match f.state {
                emu_assets::cores::FirmwareState::Ok => GOOD,
                emu_assets::cores::FirmwareState::Unverified => Color32::LIGHT_GRAY,
                _ if f.spec.optional => WARNING,
                _ => ERROR,
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(sanitize_core_text(&f.spec.path)).monospace());
                ui.label(
                    RichText::new(format!(
                        "({kind}) {}",
                        sanitize_core_text(&f.spec.description)
                    ))
                    .small()
                    .weak(),
                );
                let seen = self
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.checks.ps1.get(&f.spec.path));
                let sha1_only = matches!(f.spec.hash, Some(FirmwareHash::Sha1(_)))
                    && matches!(f.state, FirmwareState::WrongHash { .. })
                    && KnownFirmware::builtin().md5_for(&f.spec.path).is_empty();
                ui.colored_label(
                    color,
                    text::firmware_detail_state(l, &f.spec.path, &f.state, seen, sha1_only),
                );
                if !matches!(f.state, FirmwareState::Ok) {
                    let button = ui.small_button(text::IMPORT_ONE.get(l));
                    if button.clicked() {
                        self.import.start(Some(f.spec.path.clone()));
                    }
                    buttons.push(button);
                }
            });
        }
        let jiffy_present = statuses.iter().any(|f| {
            f.spec.path.starts_with("vice/JiffyDOS_") && matches!(f.state, FirmwareState::Ok)
        });
        if jiffy_present && id.as_str().starts_with("vice_x64") {
            let button = ui.button(text::JIFFYDOS_USE_FOR_ALL.get(l));
            if button.clicked() {
                self.detail_option = Some((
                    id.as_str().to_owned(),
                    JIFFYDOS_OPTION.to_owned(),
                    "enabled".to_owned(),
                ));
                self.detail_note = Some(text::JIFFYDOS_USED_FOR_ALL);
            }
            buttons.push(button);
            if let Some(note) = &self.detail_note {
                ui.colored_label(GOOD, note.get(l));
            }
        }
        ui.label(text::labeled(
            l,
            text::DETAIL_SYSTEM_DIR.get(l),
            &self.system_dir.display().to_string(),
        ));
        ui.label(
            RichText::new(text::DETAIL_FIRMWARE_NOTE.get(l))
                .small()
                .weak(),
        );
        buttons
    }
}

/// What scrolls on a page, at the offset [`scroll_keys`] asked for. `buttons`: a row of them follows, which stays on
/// screen; the area is then no taller than its content.
fn page_area<R>(
    ui: &mut Ui,
    page: egui::Id,
    buttons: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    let mut area = ScrollArea::vertical()
        .id_salt(page)
        .auto_shrink([false, buttons]);
    if buttons {
        let row = ui.spacing().interact_size.y + 2.0 * ui.spacing().item_spacing.y;
        area = area
            .max_height((ui.available_height() - row).max(0.0))
            .min_scrolled_height(SCROLL_STEP);
    }
    if let Some(offset) = ui.data_mut(|d| d.remove_temp::<f32>(page)) {
        area = area.vertical_scroll_offset(offset);
    }
    area.show(ui, content)
}

/// Keyboard and pad on a page whose middle scrolls: `inside` are the buttons of `area`, `above` and `below` those
/// that stay in sight. Up and down go to the next button when it is near, else they scroll, so that lines without a
/// button are reached too; at both ends they are left to egui, which moves the focus out of the page. A button or a
/// window that goes takes the focus with it: it is given back, without moving the page.
fn scroll_keys<R>(
    ui: &Ui,
    page: egui::Id,
    area: &ScrollAreaOutput<R>,
    above: &[Response],
    inside: &[Response],
    below: &[Response],
) {
    let ctx = ui.ctx();
    let usable = |all: &[Response]| all.iter().filter(|r| r.enabled()).cloned().collect();
    let [above, inside, below]: [Vec<Response>; 3] = [above, inside, below].map(usable);
    let view = area.inner_rect;
    let max = (area.content_size.y - view.height()).max(0.0);
    let start = area.state.clamped_offset().y;
    let mut offset = start;
    let in_view =
        |r: &Response| r.rect.top() >= view.top() - 1.0 && r.rect.bottom() <= view.bottom() + 1.0;
    // The least scroll that shows all of `r`.
    let reveal = |offset: &mut f32, r: &Response| {
        let margin = crate::theme::SP_XS;
        if r.rect.top() < view.top() {
            *offset = start - (view.top() - r.rect.top() + margin);
        } else if r.rect.bottom() > view.bottom() {
            *offset = start + (r.rect.bottom() - view.bottom() + margin);
        }
    };

    let screenful = (view.height() - SCROLL_STEP).max(SCROLL_STEP);
    for (key, step) in [(Key::PageUp, -screenful), (Key::PageDown, screenful)] {
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
            offset += step;
        }
    }
    // A button that `Tab` or left and right reached.
    for button in inside.iter().filter(|b| b.gained_focus()) {
        reveal(&mut offset, button);
    }

    let at = inside.iter().position(Response::has_focus);
    let on_above = above.iter().any(Response::has_focus);
    let on_below = below.iter().any(Response::has_focus);
    let remembered = page.with("focus-at");
    if let Some(at) = at {
        ctx.data_mut(|d| d.insert_temp(remembered, at));
    } else if on_above || on_below {
        ctx.data_mut(|d| d.remove_temp::<usize>(remembered));
    }
    if tabs::lost_focus(ctx, page.with("focused")) {
        // The button at the same place (the next one when it went), else the one that closes the page.
        let same = ctx
            .data(|d| d.get_temp::<usize>(remembered))
            .and_then(|at| inside.get(at));
        let target = same
            .filter(|r| in_view(r))
            .or_else(|| above.first())
            .or_else(|| inside.iter().find(|r| in_view(r)))
            .or_else(|| below.first());
        if let Some(button) = target {
            button.request_focus();
            ctx.request_repaint();
        }
    } else if at.is_some() || on_above || on_below {
        if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
            let from = match at {
                Some(at) => at + 1,
                None if on_above => 0,
                None => inside.len(),
            };
            // The first one that is not already scrolled past.
            let next = inside[from..].iter().find(|b| b.rect.bottom() > view.top());
            if let Some(button) = next.filter(|b| b.rect.top() <= view.bottom() + SCROLL_STEP) {
                take_arrow(ui, Key::ArrowDown);
                button.request_focus();
                reveal(&mut offset, button);
            } else if start < max - 0.5 && take_arrow(ui, Key::ArrowDown) {
                offset += SCROLL_STEP;
            } else if at.is_some()
                && let Some(button) = below.first()
                && take_arrow(ui, Key::ArrowDown)
            {
                button.request_focus();
            }
        } else if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
            let to = at.unwrap_or(if on_above { 0 } else { inside.len() });
            let previous = inside[..to]
                .iter()
                .rev()
                .find(|b| b.rect.top() < view.bottom());
            if let Some(button) = previous.filter(|b| b.rect.bottom() >= view.top() - SCROLL_STEP) {
                take_arrow(ui, Key::ArrowUp);
                button.request_focus();
                reveal(&mut offset, button);
            } else if start > 0.5 && take_arrow(ui, Key::ArrowUp) {
                offset -= SCROLL_STEP;
            } else if !on_above
                && let Some(button) = above.last()
                && take_arrow(ui, Key::ArrowUp)
            {
                button.request_focus();
            }
        }
    }

    let offset = offset.clamp(0.0, max);
    if (offset - start).abs() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(page, offset));
        ctx.request_repaint();
    }
}

/// Distinct files of the core's region table (Europe, USA, Japan order), when there are several (PlayStation);
/// empty for a table with one file (3DO) or keyed by model (Amiga).
pub(crate) fn region_files(prefs: &CorePreferences, core: &CoreId) -> Vec<String> {
    let Some(system) = crate::launch_firmware::firmware_system_for(prefs, core, None) else {
        return Vec::new();
    };
    let Some(req) = prefs.required_firmware(core, &system) else {
        return Vec::new();
    };
    if req.variant != emu_assets::cores::FirmwareVariant::Region {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    for key in ["europe", "usa", "japan"] {
        if let Some(f) = req.files.get(key)
            && !out.contains(f)
        {
            out.push(f.clone());
        }
    }
    for f in req.files.values() {
        if !out.contains(f) {
            out.push(f.clone());
        }
    }
    if out.len() > 1 { out } else { Vec::new() }
}

/// Systems of « Core par système », in the order of `cores.toml`, single-core ones included.
pub(crate) fn choice_systems(prefs: &CorePreferences) -> Vec<(String, Vec<CoreId>)> {
    prefs
        .systems()
        .filter(|(_, cores)| !cores.is_empty())
        .map(|(s, c)| (s.to_owned(), c.to_vec()))
        .collect()
}

#[cfg(test)]
mod tests;
