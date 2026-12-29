//! « Ajouter un système non testé… » (ADR 0025 §9, design 8.0 §1): the list of the cores libretro offers for
//! machines emu-rust has not tested, the sheet of one core, the acceptance of unexamined content (§7), the install
//! of the core (the existing manager), the probe in a child process, then « computer or console » (design v8.6 §4).
//! The definitions are built here and handed to the host as an [`AddEvent`]: it writes them, publishes the catalog,
//! creates `roms/<id>/`, scans.
//! Nothing here blocks the interface thread: the install and the probe are jobs, polled once per frame.

use std::collections::BTreeSet;
use std::path::PathBuf;

use egui::{Button, RichText, ScrollArea, TextEdit, Ui};
use emu_assets::cores::{CoreId, CoreInfo, CorePreferences, Pretested};
use emu_assets::jobs::{Job, JobEvent};
use emu_library::CustomSystemDraft;
use emu_runtime::DryRunReport;

use super::rows::Checks;
use super::{CoresUi, InstallState, RowAction, Snapshot, install_progress, page_area, text};
use crate::custom::{
    AddRow, AddWarning, Addability, Machine, MachineState, ProbeFailure, ProposedNature, Support,
    add_rows, drafts_for, pretested, probe_core, probe_outcome, proposed_nature, row_pretested,
};
use crate::dry_run::DryRunCommand;
use crate::lang::{self, Message};
use crate::ui::text::sanitize_core_text;

/// `machines`: named after the label unless empty.
fn pretested_label(ui: &mut Ui, label: Pretested, machines: &str) {
    let l = lang::of(ui.ctx());
    let (color, label) = match label {
        Pretested::Manual => (super::GOOD, text::PRETESTED_MANUAL),
        Pretested::Automatic => (super::WARNING, text::PRETESTED_AUTOMATIC),
    };
    if machines.is_empty() {
        ui.colored_label(color, label.get(l));
    } else {
        ui.colored_label(color, text::labeled(l, label.get(l), machines));
    }
}

/// The core of an added machine is not installed: what its row offers.
struct Repair {
    install: InstallState,
    /// Why it cannot be downloaded, `None` when it can.
    blocked: Option<String>,
}

#[derive(Clone, Copy)]
enum RepairClick {
    Install,
    Cancel,
}

/// The install button of a row, its progress, why it cannot work or how it failed. `focus`: the keyboard goes to
/// the button drawn. Returns the click and whether the keyboard is on `Cancel`.
fn repair_ui(ui: &mut Ui, repair: &Repair, focus: bool) -> (Option<RepairClick>, bool) {
    let l = lang::of(ui.ctx());
    let mut click = None;
    let mut on_cancel = false;
    match &repair.install {
        InstallState::Running(progress) => {
            install_progress(ui, *progress);
            let cancel = ui.button(text::CANCEL.get(l));
            if focus {
                cancel.request_focus();
            }
            on_cancel = cancel.has_focus();
            if cancel.clicked() {
                click = Some(RepairClick::Cancel);
            }
        }
        InstallState::Queued => {
            ui.spinner();
        }
        state => {
            if let InstallState::Failed(why) = state {
                crate::copyable::message(ui, super::ERROR, why.shown(l));
            }
            let enabled = repair.blocked.is_none();
            let button = ui.add_enabled(enabled, Button::new(text::ADD_INSTALL_CORE.get(l)));
            if focus && enabled {
                button.request_focus();
            }
            if button.clicked() {
                click = Some(RepairClick::Install);
            }
            if let Some(why) = &repair.blocked {
                ui.colored_label(super::WARNING, why);
            }
        }
    }
    (click, on_cancel)
}

/// What the add flow asks of its host.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum AddEvent {
    /// The user accepted the unexamined content of this core: `[custom_systems] content_accepted` to write.
    ContentAccepted(CoreId),
    /// The definitions to write (one per machine), the core installed and probed.
    Drafts(Vec<CustomSystemDraft>),
}

type ProbeJob = Job<Result<DryRunReport, ProbeFailure>>;

/// The box « this is a computer » of one machine (design v8.6 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NatureBox {
    /// In [`Probed::machines`].
    machine: usize,
    /// Nothing answered: the question is asked, and « Ajouter » waits.
    asked: bool,
    computer: Option<bool>,
}

/// A core installed and probed, its definitions still to write.
struct Probed {
    info: CoreInfo,
    machines: Vec<Machine>,
    report: Option<DryRunReport>,
}

enum Stage {
    Closed,
    List,
    /// One core: `checked` follows `AddRow::machines`.
    Sheet {
        core: CoreId,
        checked: Vec<bool>,
    },
    Accept {
        core: CoreId,
        machines: Vec<Machine>,
    },
    Installing {
        core: CoreId,
        machines: Vec<Machine>,
    },
    Probing {
        core: CoreId,
        machines: Vec<Machine>,
        job: ProbeJob,
    },
    /// Computer or console, before writing: cartridge machines and computers only.
    Nature {
        probed: Box<Probed>,
        boxes: Vec<NatureBox>,
    },
}

pub(super) struct AddUi {
    stage: Stage,
    show_all: bool,
    search: String,
    focus: bool,
    /// The keyboard goes to the repair button of this row at the next frame.
    focus_repair: Option<CoreId>,
    /// The keyboard is on the `Cancel` of this row's install: it must not be lost when the button goes.
    on_cancel: Option<CoreId>,
    error: Option<Message>,
    /// The core whose install failure `error` tells: its row does not repeat it.
    error_core: Option<CoreId>,
    /// `content_accepted` of the configuration, kept in step by the host.
    accepted: BTreeSet<String>,
    events: Vec<AddEvent>,
    /// The probe command: this executable with the hidden child argument; tests give their own.
    command: Option<DryRunCommand>,
    /// `<data>/cache`: where the probe's folder is made. Without it the probe is not run.
    cache_dir: Option<PathBuf>,
    /// Sample cores of a capture (`--screen custom-add`): every core counts as downloadable.
    demo: bool,
}

impl Default for AddUi {
    fn default() -> Self {
        Self {
            stage: Stage::Closed,
            show_all: false,
            search: String::new(),
            focus: false,
            focus_repair: None,
            on_cancel: None,
            error: None,
            error_core: None,
            accepted: BTreeSet::new(),
            events: Vec::new(),
            command: None,
            cache_dir: None,
            demo: false,
        }
    }
}

/// Why a machine cannot be ticked.
fn machine_note(l: lang::Lang, state: MachineState) -> Option<&'static str> {
    match state {
        MachineState::Available => None,
        MachineState::AlreadyAdded { .. } => Some(text::MACHINE_ADDED.get(l)),
        MachineState::NoDiscFormat => Some(text::MACHINE_NO_DISC_FORMAT.get(l)),
        MachineState::JoinsArcade => Some(text::MACHINE_JOINS_ARCADE.get(l)),
    }
}

/// The first available machine is ticked, the others are not.
fn default_checked(machines: &[Machine]) -> Vec<bool> {
    let mut first = true;
    machines
        .iter()
        .map(|m| {
            let on = first && m.state.tickable();
            first &= !on;
            on
        })
        .collect()
}

/// A core `cores.toml` does not list, and that the user has not accepted yet, asks for the acceptance first
/// (ADR 0025 §7).
fn needs_accept(prefs: &CorePreferences, accepted: &BTreeSet<String>, core: &CoreId) -> bool {
    !prefs.is_examined(core) && !accepted.contains(core.as_str())
}

/// The machines of `row` ticked and still available.
fn chosen(machines: &[Machine], checked: &[bool]) -> Vec<Machine> {
    machines
        .iter()
        .zip(checked)
        .filter(|(m, on)| **on && m.state.tickable())
        .map(|(m, _)| m.clone())
        .collect()
}

impl CoresUi {
    pub(crate) fn open_add(&mut self) {
        self.add.stage = Stage::List;
        self.add.focus = true;
        self.add.focus_repair = None;
        self.add.on_cancel = None;
        self.add.error = None;
    }

    /// `--screen custom-add` / `custom-sheet`: sample cores (nothing is installed, no network), the list or the
    /// sheet of the first one.
    pub(crate) fn open_add_demo(&mut self, sheet: bool) {
        let infos = demo_infos();
        self.snapshot = Some(Snapshot {
            installed: Vec::new(),
            infos,
            catalog: None,
            checks: Checks::default(),
            missing_bios: Vec::new(),
            better_cores: Vec::new(),
        });
        self.dirty = false;
        self.add.demo = true;
        self.open_add();
        if sheet && let Some(row) = self.add_rows_now(true).into_iter().next() {
            let checked = default_checked(&row.machines);
            self.add.stage = Stage::Sheet {
                core: row.core,
                checked,
            };
        }
    }

    /// Nothing is chosen yet in the list.
    pub(super) fn close_add_list(&mut self) {
        if matches!(self.add.stage, Stage::List) {
            self.add.stage = Stage::Closed;
        }
    }

    pub(crate) fn add_open(&self) -> bool {
        !matches!(self.add.stage, Stage::Closed)
    }

    pub(crate) fn set_content_accepted(&mut self, accepted: BTreeSet<String>) {
        self.add.accepted = accepted;
    }

    pub(crate) fn set_cache_dir(&mut self, dir: PathBuf) {
        self.add.cache_dir = Some(dir);
    }

    #[cfg(all(test, unix))]
    pub(crate) fn set_probe_command(&mut self, command: DryRunCommand) {
        self.add.command = Some(command);
    }

    pub(crate) fn take_add_events(&mut self) -> Vec<AddEvent> {
        std::mem::take(&mut self.add.events)
    }

    /// Rows of the list with the screen's filter, or (`all`) every row of every core for the sheet.
    fn add_rows_now(&self, all: bool) -> Vec<AddRow> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        let installed: BTreeSet<&CoreId> = snapshot.installed.iter().map(|c| &c.id).collect();
        let demo = self.add.demo;
        let catalog = emu_library::catalog();
        // The core of an added machine keeps its row when it cannot be downloaded: the row says why.
        let listed = |id: &CoreId| {
            demo || installed.contains(id)
                || snapshot
                    .catalog
                    .as_ref()
                    .is_some_and(|c| c.cores.contains_key(id))
                || catalog
                    .customs()
                    .any(|c| c.cores.iter().any(|x| x == id.as_str()))
        };
        add_rows(
            &snapshot.infos,
            &listed,
            &|id| installed.contains(id),
            catalog,
            &self.prefs,
            self.add.show_all || all,
            if all { "" } else { &self.add.search },
        )
    }

    fn core_installed(&self, core: &CoreId) -> bool {
        self.manager
            .as_ref()
            .is_some_and(|m| m.installed().iter().any(|c| &c.id == core))
    }

    /// Whether `core` is installed or can be: the list also holds cores that are neither (see `add_rows_now`).
    fn obtainable(&self, core: &CoreId) -> bool {
        self.add.demo
            || self.snapshot.as_ref().is_some_and(|s| {
                s.installed.iter().any(|c| &c.id == core)
                    || s.catalog
                        .as_ref()
                        .is_some_and(|c| c.cores.contains_key(core))
            })
    }

    /// `Some` when a machine of the row was added with this core and the core is not installed.
    fn repair_of(&self, l: lang::Lang, row: &AddRow) -> Option<Repair> {
        let snapshot = self.snapshot.as_ref()?;
        let needed = row
            .machines
            .iter()
            .any(|m| m.state == MachineState::AlreadyAdded { with_core: true });
        if !needed || snapshot.installed.iter().any(|c| c.id == row.core) {
            return None;
        }
        let blocked = match &snapshot.catalog {
            None => Some(text::add_core_list_unknown(l)),
            Some(c) if !c.cores.contains_key(&row.core) => {
                Some(text::ADD_CORE_NOT_OFFERED.get(l).to_owned())
            }
            Some(_) => None,
        };
        let told_above =
            self.add.error.is_some() && self.add.error_core.as_ref() == Some(&row.core);
        let install = match self.install_state(&row.core) {
            InstallState::Failed(_) if told_above => InstallState::Idle,
            state => state,
        };
        Some(Repair { install, blocked })
    }

    /// Once per frame (from `poll`): the install in progress, the probe in progress.
    pub(super) fn drive_add(&mut self, ctx: &egui::Context) {
        let stage = std::mem::replace(&mut self.add.stage, Stage::Closed);
        self.add.stage = match stage {
            Stage::Installing { core, machines } => self.drive_installing(core, machines, ctx),
            Stage::Probing {
                core,
                machines,
                job,
            } => self.drive_probing(core, machines, job),
            other => other,
        };
    }

    fn back_to_list(&mut self, error: Option<Message>) -> Stage {
        self.add.error = error;
        self.add.error_core = None;
        self.add.focus = true;
        Stage::List
    }

    fn drive_installing(
        &mut self,
        core: CoreId,
        machines: Vec<Machine>,
        ctx: &egui::Context,
    ) -> Stage {
        match self.install_state(&core) {
            InstallState::Queued | InstallState::Running(_) => Stage::Installing { core, machines },
            InstallState::Failed(why) => {
                let list = self.back_to_list(Some(Message::new(|l| {
                    text::add_install_failed(l, why.shown(l))
                })));
                self.add.error_core = Some(core);
                list
            }
            InstallState::Idle if self.core_installed(&core) => {
                self.start_probe(core, machines, ctx)
            }
            // Cancelled by the user, or refused without a message.
            InstallState::Idle => self.back_to_list(None),
        }
    }

    fn start_probe(&mut self, core: CoreId, machines: Vec<Machine>, ctx: &egui::Context) -> Stage {
        let Some(manager) = self.manager.clone() else {
            return self.back_to_list(None);
        };
        let cache = self.add.cache_dir.clone();
        let command = self.add.command.clone();
        let system_dir = self.system_dir.clone();
        let target = core.clone();
        let job = Job::spawn(
            &format!("probe-{core}"),
            Self::notify(ctx),
            move |_, cancel| {
                let path = manager
                    .verified_path(&target)
                    .map_err(|e| ProbeFailure::Failed(text::error(&e)))?;
                let Some(cache) = cache else {
                    return Err(ProbeFailure::NotRun(text::cause(&"no cache folder")));
                };
                let command = match command {
                    Some(command) => command,
                    None => DryRunCommand::current_exe()
                        .map_err(|e| ProbeFailure::NotRun(text::cause(&e)))?,
                };
                probe_outcome(probe_core(&command, &cache, &system_dir, &path, &|| {
                    cancel.is_cancelled()
                }))
            },
        );
        self.add.focus = true;
        Stage::Probing {
            core,
            machines,
            job,
        }
    }

    fn drive_probing(&mut self, core: CoreId, machines: Vec<Machine>, mut job: ProbeJob) -> Stage {
        let mut result = None;
        for event in job.poll() {
            if let JobEvent::Done(done) = event {
                result = Some(done);
            }
        }
        if result.is_none() && job.is_finished() {
            result = Some(Err(ProbeFailure::Failed(text::cause(&"task interrupted"))));
        }
        let Some(result) = result else {
            return Stage::Probing {
                core,
                machines,
                job,
            };
        };
        let report = match result {
            Ok(report) => Some(report),
            // The child could not even start: the `.info` alone is used, the core is not at fault.
            Err(ProbeFailure::NotRun(why)) => {
                tracing::warn!("probe of the core {core} not started: {}", why.log());
                None
            }
            Err(ProbeFailure::HardwareRender) => {
                return self.back_to_list(Some(Message::new(|l| {
                    text::hardware_render(l, core.as_str())
                })));
            }
            Err(ProbeFailure::Failed(why)) => {
                return self.back_to_list(Some(Message::new(|l| {
                    text::add_failed_probe(l, why.shown(l))
                })));
            }
            Err(ProbeFailure::Cancelled) => return self.back_to_list(None),
        };
        let Some(info) = self.manager.as_ref().and_then(|m| m.info(&core)) else {
            return self.back_to_list(Some(Message::new(|l| {
                text::add_failed_probe(l, text::ADD_NO_SHEET.get(l))
            })));
        };
        let probed = Probed {
            info,
            machines,
            report,
        };
        let boxes = self.nature_boxes(&probed);
        if boxes.is_empty() {
            return self.write_drafts(probed);
        }
        self.add.focus = true;
        Stage::Nature {
            probed: Box::new(probed),
            boxes,
        }
    }

    /// None for a game engine, a CD or the arcade machine.
    fn nature_boxes(&self, probed: &Probed) -> Vec<NatureBox> {
        let info = &probed.info;
        if info.is_game_engine() {
            return Vec::new();
        }
        probed
            .machines
            .iter()
            .enumerate()
            .filter(|(_, m)| m.support == Support::Cartridge)
            .map(|(machine, m)| {
                let database = m.database.as_deref();
                let computer = match proposed_nature(database, probed.report.as_ref(), info) {
                    ProposedNature::Computer => Some(true),
                    ProposedNature::Console => Some(false),
                    ProposedNature::Ask => None,
                };
                NatureBox {
                    machine,
                    asked: computer.is_none(),
                    computer,
                }
            })
            .collect()
    }

    fn write_drafts(&mut self, probed: Probed) -> Stage {
        let Probed {
            info,
            machines,
            report,
        } = probed;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let drafted = drafts_for(
            &info,
            &machines,
            report.as_ref(),
            emu_library::catalog(),
            now,
            &format!("emu-rust {}", crate::VERSION),
        );
        if !drafted.drafts.is_empty() {
            self.add.events.push(AddEvent::Drafts(drafted.drafts));
        }
        if drafted.left_out.is_empty() {
            return Stage::Closed;
        }
        // The list stays, to say which machine was not added.
        let names = drafted.left_out.join(", ");
        self.back_to_list(Some(Message::new(|l| text::add_left_out(l, &names))))
    }

    /// The add view, in place of the core list. `escape`: Échap went unused by a dialog.
    pub(super) fn add_view(&mut self, ui: &mut Ui, escape: bool) {
        let ctx = ui.ctx().clone();
        let stage = std::mem::replace(&mut self.add.stage, Stage::Closed);
        self.add.stage = match stage {
            Stage::Closed => Stage::Closed,
            Stage::List => self.add_list(ui, escape),
            Stage::Sheet { core, checked } => self.add_sheet(ui, escape, core, checked, &ctx),
            Stage::Accept { core, machines } => self.add_accept(ui, escape, core, machines, &ctx),
            Stage::Installing { core, machines } => self.add_installing(ui, escape, core, machines),
            Stage::Probing {
                core,
                machines,
                job,
            } => self.add_probing(ui, escape, core, machines, job),
            Stage::Nature { probed, boxes } => self.add_nature(ui, escape, probed, boxes),
        };
    }

    fn add_list(&mut self, ui: &mut Ui, escape: bool) -> Stage {
        let l = lang::of(ui.ctx());
        ui.heading(text::ADD_TITLE.get(l));
        ui.label(RichText::new(text::ADD_INTRO.get(l)).small().weak());
        if let Some(error) = &self.add.error {
            crate::copyable::message(ui, super::ERROR, error.shown(l));
        }
        let mut next = None;
        ui.horizontal_wrapped(|ui| {
            let close = ui.button(text::ADD_CLOSE.get(l));
            if std::mem::take(&mut self.add.focus) {
                close.request_focus();
            }
            if close.clicked() {
                next = Some(Stage::Closed);
            }
            ui.checkbox(&mut self.add.show_all, text::ADD_SHOW_ALL.get(l));
            ui.label(text::SEARCH.get(l));
            ui.add(TextEdit::singleline(&mut self.add.search).desired_width(220.0));
        });
        ui.separator();
        let rows = self.add_rows_now(false);
        if self.snapshot.as_ref().is_none_or(|s| s.infos.is_empty()) {
            ui.label(text::add_no_info(l));
        } else if rows.is_empty() {
            ui.label(text::ADD_NO_MATCH.get(l));
        }
        let repairs: Vec<(Option<Repair>, bool)> = rows
            .iter()
            .map(|row| (self.repair_of(l, row), self.obtainable(&row.core)))
            .collect();
        let focus_repair = self.add.focus_repair.take();
        let on_cancel = self.add.on_cancel.take();
        // Installed before its `Cancel` was ever drawn: no button left to give the keyboard to.
        if let Some(core) = &focus_repair
            && !rows
                .iter()
                .zip(&repairs)
                .any(|(row, (repair, _))| repair.is_some() && row.core == *core)
        {
            self.add.focus = true;
            ui.ctx().request_repaint();
        }
        let mut clicked: Option<(CoreId, RepairClick)> = None;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (row, (repair, obtainable)) in rows.iter().zip(&repairs) {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(sanitize_core_text(&row.name)).strong());
                            let names: Vec<&str> =
                                row.machines.iter().map(|m| m.name.as_str()).collect();
                            ui.label(
                                RichText::new(sanitize_core_text(&names.join(", ")))
                                    .small()
                                    .weak(),
                            );
                            ui.label(
                                RichText::new(text::add_row_line(l, row.license.as_deref()))
                                    .small()
                                    .weak(),
                            );
                        });
                        if let Some((label, names)) = row_pretested(&self.prefs, row) {
                            let names = sanitize_core_text(&names.join(", "));
                            pretested_label(ui, label, &names);
                        }
                        ui.horizontal_wrapped(|ui| {
                            let (label, ok) = match &row.verdict {
                                Addability::Ok { .. } => (None, true),
                                Addability::HardwareRender => {
                                    (Some(text::ADD_HARDWARE.get(l)), false)
                                }
                                Addability::NoDiscFormat => {
                                    (Some(text::ADD_NO_DISC_FORMAT.get(l)), false)
                                }
                                _ => (None, false),
                            };
                            if let Some(label) = label {
                                ui.colored_label(super::WARNING, label);
                            }
                            let any = row.machines.iter().any(|m| m.state.tickable());
                            if repair.is_some() {
                                let missing = text::MACHINE_ADDED_NO_CORE.get(l);
                                // Among machines still to tick, which one is meant.
                                if any {
                                    let names: Vec<&str> = row
                                        .machines
                                        .iter()
                                        .filter(|m| {
                                            m.state
                                                == MachineState::AlreadyAdded { with_core: true }
                                        })
                                        .map(|m| m.name.as_str())
                                        .collect();
                                    let names = sanitize_core_text(&names.join(", "));
                                    ui.colored_label(
                                        super::WARNING,
                                        text::labeled(l, &names, missing),
                                    );
                                } else {
                                    ui.colored_label(super::WARNING, missing);
                                }
                            }
                            // An addable core with nothing left to tick says why, once per reason.
                            if ok && !any {
                                let mut notes: Vec<&str> = row
                                    .machines
                                    .iter()
                                    .filter(|m| {
                                        repair.is_none()
                                            || !matches!(m.state, MachineState::AlreadyAdded { .. })
                                    })
                                    .filter_map(|m| machine_note(l, m.state))
                                    .collect();
                                notes.sort_unstable();
                                notes.dedup();
                                for note in notes {
                                    ui.colored_label(super::WARNING, note);
                                }
                            }
                            // With the core to install and nothing to tick, « Choisir » has no use.
                            if (repair.is_none() || any)
                                && ui
                                    .add_enabled(
                                        ok && any && *obtainable,
                                        Button::new(text::ADD_CHOOSE.get(l)),
                                    )
                                    .clicked()
                            {
                                next = Some(Stage::Sheet {
                                    core: row.core.clone(),
                                    checked: default_checked(&row.machines),
                                });
                            }
                            if let Some(repair) = repair {
                                let focus = focus_repair.as_ref() == Some(&row.core);
                                let (click, cancel_focused) = repair_ui(ui, repair, focus);
                                if cancel_focused {
                                    self.add.on_cancel = Some(row.core.clone());
                                }
                                if let Some(click) = click {
                                    clicked = Some((row.core.clone(), click));
                                }
                            }
                        });
                    });
                }
            });
        // The `Cancel` that had the keyboard is gone: to the retry button after a failure, else to « Fermer ».
        if let Some(core) = on_cancel {
            match self.install_state(&core) {
                InstallState::Running(_) => {}
                InstallState::Failed(_) => self.add.focus_repair = Some(core),
                _ => self.add.focus = true,
            }
            ui.ctx().request_repaint();
        }
        if let Some((core, click)) = clicked {
            match click {
                RepairClick::Install => {
                    // The row tells what comes of it: no older message stays above.
                    self.add.error = None;
                    self.add.focus_repair = Some(core.clone());
                    self.apply(RowAction::Install(core), ui.ctx());
                }
                RepairClick::Cancel => self.apply(RowAction::CancelInstall(core), ui.ctx()),
            }
            ui.ctx().request_repaint();
        }
        if escape && next.is_none() {
            next = Some(Stage::Closed);
        }
        match next {
            Some(Stage::Sheet { core, checked }) => {
                self.add.focus = true;
                self.add.error = None;
                Stage::Sheet { core, checked }
            }
            Some(stage) => stage,
            None => Stage::List,
        }
    }

    fn add_sheet(
        &mut self,
        ui: &mut Ui,
        escape: bool,
        core: CoreId,
        mut checked: Vec<bool>,
        ctx: &egui::Context,
    ) -> Stage {
        let l = lang::of(ui.ctx());
        let Some(row) = self.add_rows_now(true).into_iter().find(|r| r.core == core) else {
            return Stage::List;
        };
        let info: Option<CoreInfo> = self.manager.as_ref().and_then(|m| m.info(&core));
        ui.heading(sanitize_core_text(&row.name));
        let page = egui::Id::unique(("add-sheet", &core));
        let area = page_area(ui, page, true, |ui| {
            if let Some(license) = &row.license {
                ui.label(text::labeled(
                    l,
                    text::ADD_LICENSE.get(l),
                    &sanitize_core_text(license),
                ));
            }
            if let Addability::Ok { warnings } = &row.verdict {
                for warning in warnings {
                    ui.colored_label(
                        super::WARNING,
                        match warning {
                            AddWarning::Experimental => text::WARN_EXPERIMENTAL.get(l),
                            AddWarning::NoSavestates => text::WARN_NO_SAVESTATES.get(l),
                            AddWarning::UnverifiedContent => text::WARN_UNVERIFIED.get(l),
                            AddWarning::NoFileCheck => text::WARN_NO_FILE_CHECK.get(l),
                        },
                    );
                }
            }
            ui.label(RichText::new(text::ADD_MACHINES.get(l)).strong());
            let mut boxes = Vec::new();
            for (i, machine) in row.machines.iter().enumerate() {
                let note = machine_note(l, machine.state);
                ui.horizontal_wrapped(|ui| {
                    let enabled = machine.state.tickable();
                    let mut on = checked.get(i).copied().unwrap_or(false) && enabled;
                    let first = ui.add_enabled(
                        enabled,
                        egui::Checkbox::new(&mut on, sanitize_core_text(&machine.name)),
                    );
                    if i == 0 && std::mem::take(&mut self.add.focus) {
                        first.request_focus();
                    }
                    if let Some(slot) = checked.get_mut(i) {
                        *slot = on;
                    }
                    if let Some(note) = note {
                        ui.label(RichText::new(note).small().weak());
                    }
                    if let Some(label) = pretested(&self.prefs, &core, machine) {
                        pretested_label(ui, label, "");
                    }
                    boxes.push(first);
                });
            }
            if let Some(info) = &info
                && !info.firmware.is_empty()
            {
                ui.label(RichText::new(text::ADD_FIRMWARE.get(l)).strong());
                for file in &info.firmware {
                    let kind = if file.optional {
                        text::ADD_OPTIONAL.get(l)
                    } else {
                        text::ADD_REQUIRED.get(l)
                    };
                    ui.label(format!("{} ({kind})", sanitize_core_text(&file.path)));
                }
                ui.label(RichText::new(text::add_firmware_note(l)).small().weak());
            }
            boxes
        });
        let picked = chosen(&row.machines, &checked);
        let mut next = None;
        let mut below = Vec::new();
        ui.horizontal(|ui| {
            let back = ui.button(text::ADD_BACK.get(l));
            if back.clicked() {
                next = Some(Stage::List);
            }
            let confirm = ui.add_enabled(!picked.is_empty(), Button::new(text::ADD_CONFIRM.get(l)));
            if confirm.clicked() {
                next = Some(if needs_accept(&self.prefs, &self.add.accepted, &core) {
                    Stage::Accept {
                        core: core.clone(),
                        machines: picked.clone(),
                    }
                } else {
                    self.begin_install(core.clone(), picked.clone(), ctx)
                });
            }
            below = vec![back, confirm];
        });
        self.page_keys(ui, page, &area, &[], &area.inner, &below);
        if escape && next.is_none() {
            next = Some(Stage::List);
        }
        match next {
            Some(Stage::Accept { core, machines }) => {
                self.add.focus = true;
                Stage::Accept { core, machines }
            }
            Some(Stage::List) => self.back_to_list(None),
            Some(stage) => stage,
            None => Stage::Sheet { core, checked },
        }
    }

    /// Installs the core when it is not there, then probes it.
    fn begin_install(
        &mut self,
        core: CoreId,
        machines: Vec<Machine>,
        ctx: &egui::Context,
    ) -> Stage {
        self.add.error = None;
        self.add.focus = true;
        if self.core_installed(&core) {
            return self.start_probe(core, machines, ctx);
        }
        self.request_install(core.clone(), ctx);
        Stage::Installing { core, machines }
    }

    fn add_accept(
        &mut self,
        ui: &mut Ui,
        escape: bool,
        core: CoreId,
        machines: Vec<Machine>,
        ctx: &egui::Context,
    ) -> Stage {
        let l = lang::of(ui.ctx());
        ui.heading(text::ACCEPT_TITLE.get(l));
        let page = egui::Id::unique(("add-accept", &core));
        let area = page_area(ui, page, true, |ui| {
            ui.label(text::accept_body(l, core.as_str()));
        });
        let mut next = None;
        let mut below = Vec::new();
        ui.horizontal(|ui| {
            // The safe choice first.
            let cancel = ui.button(text::ADD_CANCEL.get(l));
            if std::mem::take(&mut self.add.focus) {
                cancel.request_focus();
            }
            if cancel.clicked() {
                next = Some(false);
            }
            let yes = ui.button(text::ACCEPT_YES.get(l));
            if yes.clicked() {
                next = Some(true);
            }
            below = vec![cancel, yes];
        });
        self.page_keys(ui, page, &area, &[], &[], &below);
        if escape && next.is_none() {
            next = Some(false);
        }
        match next {
            Some(true) => {
                self.add.accepted.insert(core.to_string());
                self.add
                    .events
                    .push(AddEvent::ContentAccepted(core.clone()));
                self.begin_install(core, machines, ctx)
            }
            Some(false) => self.back_to_list(None),
            None => Stage::Accept { core, machines },
        }
    }

    fn add_nature(
        &mut self,
        ui: &mut Ui,
        escape: bool,
        mut probed: Box<Probed>,
        mut boxes: Vec<NatureBox>,
    ) -> Stage {
        let l = lang::of(ui.ctx());
        ui.heading(text::ADD_TITLE.get(l));
        ui.label(sanitize_core_text(&probed.info.display_name));
        let page = egui::Id::unique(("add-nature", &probed.info.id));
        let area = page_area(ui, page, true, |ui| {
            let mut focus = std::mem::take(&mut self.add.focus);
            let mut stops = Vec::new();
            for nature in &mut boxes {
                let Some(machine) = probed.machines.get(nature.machine) else {
                    continue;
                };
                ui.label(RichText::new(sanitize_core_text(&machine.name)).strong());
                let first = if nature.asked {
                    ui.label(text::NATURE_QUESTION.get(l));
                    let computer = text::NATURE_COMPUTER.get(l);
                    let first = ui.radio_value(&mut nature.computer, Some(true), computer);
                    let second = ui.radio_value(
                        &mut nature.computer,
                        Some(false),
                        text::NATURE_CONSOLE.get(l),
                    );
                    stops.extend([first.clone(), second]);
                    first
                } else {
                    let mut on = nature.computer == Some(true);
                    let first = ui.checkbox(&mut on, text::COMPUTER_BOX.get(l));
                    nature.computer = Some(on);
                    stops.push(first.clone());
                    first
                };
                if std::mem::take(&mut focus) {
                    first.request_focus();
                }
            }
            stops
        });
        let answered = boxes.iter().all(|b| b.computer.is_some());
        let mut next = None;
        let mut below = Vec::new();
        ui.horizontal(|ui| {
            let cancel = ui.button(text::ADD_CANCEL.get(l));
            if cancel.clicked() {
                next = Some(false);
            }
            let confirm = ui.add_enabled(answered, Button::new(text::ADD_CONFIRM.get(l)));
            if confirm.clicked() {
                next = Some(true);
            }
            below = vec![cancel, confirm];
        });
        self.page_keys(ui, page, &area, &[], &area.inner, &below);
        if escape && next.is_none() {
            next = Some(false);
        }
        match next {
            Some(true) => {
                for nature in &boxes {
                    if let Some(machine) = probed.machines.get_mut(nature.machine) {
                        machine.computer = nature.computer == Some(true);
                    }
                }
                self.write_drafts(*probed)
            }
            Some(false) => self.back_to_list(None),
            None => Stage::Nature { probed, boxes },
        }
    }

    fn add_installing(
        &mut self,
        ui: &mut Ui,
        escape: bool,
        core: CoreId,
        machines: Vec<Machine>,
    ) -> Stage {
        let l = lang::of(ui.ctx());
        ui.heading(text::ADD_TITLE.get(l));
        ui.horizontal(|ui| {
            match self.install_state(&core) {
                InstallState::Queued => {
                    ui.spinner();
                    ui.label(text::ADD_WAITING_CATALOG.get(l));
                }
                InstallState::Running(Some((done, total))) => {
                    ui.label(text::ADD_INSTALLING.get(l));
                    ui.label(text::progress(l, done, total));
                }
                _ => {
                    ui.spinner();
                    ui.label(text::ADD_INSTALLING.get(l));
                }
            };
        });
        let cancel = ui.button(text::ADD_CANCEL.get(l));
        if std::mem::take(&mut self.add.focus) {
            cancel.request_focus();
        }
        if cancel.clicked() || escape {
            let ctx = ui.ctx().clone();
            self.queued.retain(|c| c != &core);
            self.apply(RowAction::CancelInstall(core), &ctx);
            return self.back_to_list(None);
        }
        Stage::Installing { core, machines }
    }

    fn add_probing(
        &mut self,
        ui: &mut Ui,
        escape: bool,
        core: CoreId,
        machines: Vec<Machine>,
        job: ProbeJob,
    ) -> Stage {
        let l = lang::of(ui.ctx());
        ui.heading(text::ADD_TITLE.get(l));
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(text::ADD_PROBING.get(l));
        });
        let cancel = ui.button(text::ADD_CANCEL.get(l));
        if std::mem::take(&mut self.add.focus) {
            cancel.request_focus();
        }
        if cancel.clicked() || escape {
            job.cancel();
            return self.back_to_list(None);
        }
        Stage::Probing {
            core,
            machines,
            job,
        }
    }
}

/// `.info` files of the sample cores of a capture: machines emu-rust has not tested, one with the hardware rendering
/// refusal, one with a BIOS.
fn demo_infos() -> std::collections::BTreeMap<CoreId, CoreInfo> {
    const SAMPLES: [(&str, &str); 4] = [
        (
            "vecx",
            "display_name = \"GCE - Vectrex (VecX)\"\nlicense = \"GPLv3\"\ncategories = \"Emulator\"\n\
             database = \"GCE - Vectrex\"\nsupported_extensions = \"bin|vec\"\n",
        ),
        (
            "o2em",
            "display_name = \"Magnavox - Odyssey2 (O2EM)\"\nlicense = \"Artistic License\"\n\
             categories = \"Emulator\"\ndatabase = \"Magnavox - Odyssey2\"\nsupported_extensions = \"bin\"\n\
             firmware_count = 1\nfirmware0_desc = \"o2rom.bin\"\nfirmware0_path = \"o2rom.bin\"\n\
             firmware0_opt = \"false\"\n",
        ),
        (
            "fuse",
            "display_name = \"Sinclair - ZX Spectrum (Fuse)\"\nlicense = \"GPLv3\"\ncategories = \"Emulator\"\n\
             database = \"Sinclair - ZX Spectrum\"\nsupported_extensions = \"tzx|tap|z80\"\n",
        ),
        (
            "pcsx2",
            "display_name = \"Sony - PlayStation 2 (LRPS2)\"\nlicense = \"GPLv2\"\ncategories = \"Emulator\"\n\
             database = \"Sony - PlayStation 2\"\nsupported_extensions = \"iso|chd\"\n\
             required_hw_api = \"OpenGL Core >= 3.3\"\n",
        ),
    ];
    SAMPLES
        .iter()
        .filter_map(|(id, text)| {
            let id = CoreId::new(id)?;
            Some((id.clone(), emu_assets::cores::parse_info(id, text).ok()?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(name: &str, state: MachineState) -> Machine {
        Machine {
            database: Some(name.to_owned()),
            name: name.to_owned(),
            state,
            support: Support::Cartridge,
            computer: false,
        }
    }

    #[test]
    fn the_first_available_machine_is_ticked() {
        let machines = [
            machine("Disc", MachineState::NoDiscFormat),
            machine("A", MachineState::Available),
            machine("B", MachineState::Available),
        ];
        assert_eq!(default_checked(&machines), [false, true, false]);
        assert_eq!(chosen(&machines, &[true, true, true]).len(), 2);
        assert!(chosen(&machines, &[true, false, false]).is_empty());
    }

    /// Every text one pass of the screen draws.
    fn drawn(ctx: &egui::Context, ui: &mut CoresUi) -> Vec<String> {
        fn collect(shape: &egui::Shape, texts: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => texts.push(t.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, texts)),
                _ => {}
            }
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..egui::RawInput::default()
        };
        let mut out = ctx.run_ui(input, |root| {
            ui.show(root);
        });
        out.textures_delta.clear();
        let mut texts = Vec::new();
        out.shapes
            .iter()
            .for_each(|s| collect(&s.shape, &mut texts));
        texts
    }

    /// The add view listing one core of these machines, in French.
    fn list_of(databases: &str) -> (tempfile::TempDir, egui::Context, CoresUi) {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = crate::config::DataDirs::under(tmp.path());
        dirs.create_all().unwrap();
        let mut ui = CoresUi::open(&dirs, &crate::Config::default());
        ui.open_add_demo(false);
        let id = CoreId::new("mixed").unwrap();
        let info = format!(
            "display_name = \"Mixed core\"\ncategories = \"Emulator\"\n\
             database = \"{databases}\"\nsupported_extensions = \"sfc|ccd\"\n"
        );
        let info = emu_assets::cores::parse_info(id.clone(), &info).unwrap();
        ui.snapshot.as_mut().unwrap().infos = [(id, info)].into();
        (tmp, egui::Context::default(), ui)
    }

    #[test]
    fn a_core_left_with_greyed_machines_says_why_it_cannot_be_chosen() {
        let (_tmp, ctx, mut ui) = list_of(
            "Nintendo - Super Nintendo Entertainment System|NEC - PC Engine CD - TurboGrafx-CD",
        );
        drawn(&ctx, &mut ui);
        let texts = drawn(&ctx, &mut ui);
        let has = |wanted: &str| texts.iter().any(|t| t == wanted);
        assert!(has("NEC - PC Engine CD - TurboGrafx-CD"), "{texts:?}");
        assert!(has("Formats de CD non pris en charge"), "{texts:?}");
        assert!(
            !texts.iter().any(|t| t.contains("Super Nintendo")),
            "{texts:?}"
        );
    }

    /// Every text of one pass with its colour.
    fn painted(ctx: &egui::Context, ui: &mut CoresUi) -> Vec<(String, egui::Color32)> {
        fn collect(shape: &egui::Shape, out: &mut Vec<(String, egui::Color32)>) {
            match shape {
                egui::Shape::Text(t) => {
                    let color = t.galley.job.sections.first().map(|s| s.format.color);
                    out.push((t.galley.text().to_owned(), color.unwrap_or_default()));
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..egui::RawInput::default()
        };
        let mut out = ctx.run_ui(input, |root| {
            ui.show(root);
        });
        out.textures_delta.clear();
        let mut texts = Vec::new();
        out.shapes
            .iter()
            .for_each(|s| collect(&s.shape, &mut texts));
        texts
    }

    #[test]
    fn a_machine_already_tried_has_one_label() {
        use crate::lang::Lang;
        use emu_assets::cores::{AddedMachine, Pretested};
        const PCE: &str = "NEC - PC Engine - TurboGrafx 16";
        const CD: &str = "NEC - PC Engine CD - TurboGrafx-CD";
        let (manual, automatic) = (Some(Pretested::Manual), Some(Pretested::Automatic));
        let labels_of = |pce, cd, lang: Lang| {
            let (_tmp, ctx, mut ui) = list_of(&format!("{PCE}|{CD}"));
            lang::set(&ctx, lang);
            let info = "display_name = \"Mixed core\"\ncategories = \"Emulator\"\n\
                 database = \"NEC - PC Engine - TurboGrafx 16|NEC - PC Engine CD - TurboGrafx-CD\"\n\
                 supported_extensions = \"pce|cue\"\n";
            let id = CoreId::new("mixed").unwrap();
            let info = emu_assets::cores::parse_info(id.clone(), info).unwrap();
            ui.snapshot.as_mut().unwrap().infos = [(id.clone(), info)].into();
            let entry = |database: &str, pretested| AddedMachine {
                core: "mixed".into(),
                database: Some(database.into()),
                pretested,
                ..AddedMachine::default()
            };
            ui.prefs = ui
                .prefs
                .clone()
                .with_added_machines(vec![entry(PCE, pce), entry(CD, cd)]);
            let labels = |ui: &mut CoresUi| -> Vec<(String, egui::Color32)> {
                painted(&ctx, ui);
                let mut texts = painted(&ctx, ui);
                texts.retain(|(t, _)| t.starts_with("Pré-testé") || t.contains("pre-tested"));
                texts
            };
            let list = labels(&mut ui);
            ui.add.stage = Stage::Sheet {
                core: id,
                checked: vec![true, false],
            };
            (list, labels(&mut ui))
        };
        let label = |text: &str, color| vec![(text.to_owned(), color)];
        let (green, yellow) = (crate::theme::OK, crate::theme::WARN);
        let one = |text: &str| label(text, yellow);
        assert_eq!(
            labels_of(automatic, automatic, Lang::Fr).0,
            one("Pré-testé automatiquement")
        );
        assert_eq!(
            labels_of(manual, manual, Lang::En).0,
            label("Manually pre-tested", green)
        );
        // Only one of them: named in the list, beside its name on the sheet.
        let (list, sheet) = labels_of(None, automatic, Lang::Fr);
        assert_eq!(list, one(&format!("Pré-testé automatiquement : {CD}")));
        assert_eq!(sheet, one("Pré-testé automatiquement"));
        let (list, _) = labels_of(None, automatic, Lang::En);
        assert_eq!(list, one(&format!("Automatically pre-tested: {CD}")));
        // Both: the manual one alone in the list.
        let (list, sheet) = labels_of(manual, automatic, Lang::Fr);
        assert_eq!(
            list,
            label(&format!("Pré-testé manuellement : {PCE}"), green)
        );
        assert_eq!(
            sheet,
            [
                ("Pré-testé manuellement".to_owned(), green),
                ("Pré-testé automatiquement".to_owned(), yellow)
            ]
        );
        assert_eq!(labels_of(None, None, Lang::Fr), (vec![], vec![]));
    }

    #[test]
    fn only_a_core_outside_cores_toml_asks_for_the_acceptance_once() {
        let prefs = CorePreferences::builtin();
        let listed = prefs
            .systems()
            .flat_map(|(_, cores)| cores.iter())
            .next()
            .unwrap()
            .clone();
        let unknown = CoreId::new("fictional").unwrap();
        let mut accepted = BTreeSet::new();
        assert!(!needs_accept(&prefs, &accepted, &listed));
        assert!(needs_accept(&prefs, &accepted, &unknown));
        accepted.insert("fictional".to_owned());
        assert!(!needs_accept(&prefs, &accepted, &unknown));
    }

    #[cfg(unix)]
    mod with_shell {
        use std::fs;

        use emu_assets::cores::Platform;

        use super::*;
        use crate::Config;
        use crate::config::DataDirs;

        /// A data root with one core installed by hand (`fictional`) and its `.info`: no network.
        fn fixture() -> Option<(tempfile::TempDir, DataDirs)> {
            let platform = Platform::current()?;
            let tmp = tempfile::tempdir().unwrap();
            let dirs = DataDirs::under(tmp.path());
            dirs.create_all().unwrap();
            fs::write(
                dirs.cores.join(format!(
                    "fictional_libretro.{}",
                    platform.library_extension()
                )),
                b"x",
            )
            .unwrap();
            let info = dirs.cores.join("info");
            fs::create_dir_all(&info).unwrap();
            fs::write(
                info.join("fictional_libretro.info"),
                "display_name = \"Acme - Fictional Console (Fictional)\"\ncategories = \"Emulator\"\n\
                 database = \"Acme - Fictional Console\"\nsupported_extensions = \"fic|zip\"\n\
                 hw_render = \"false\"\n",
            )
            .unwrap();
            Some((tmp, dirs))
        }

        fn run_pass(ctx: &egui::Context, ui: &mut CoresUi) {
            let mut out = ctx.run_ui(egui::RawInput::default(), |root| {
                ui.show(root);
            });
            out.textures_delta.clear();
        }

        fn shell(script: &str) -> DryRunCommand {
            DryRunCommand {
                program: PathBuf::from("sh"),
                args: ["-c", script, "child"]
                    .map(std::ffi::OsString::from)
                    .to_vec(),
                env: Vec::new(),
            }
        }

        /// Opens the add view on the fixture, starts the add of its only machine with `child` as the probe, and
        /// drives the screen until the probe ends (or gives up after a few seconds).
        fn add_with(child: &str) -> Option<(tempfile::TempDir, CoresUi, Vec<AddEvent>)> {
            let (tmp, dirs) = fixture()?;
            let mut ui = CoresUi::open(&dirs, &Config::default());
            ui.set_probe_command(shell(child));
            let ctx = egui::Context::default();
            run_pass(&ctx, &mut ui);
            ui.open_add();
            let rows = ui.add_rows_now(false);
            assert_eq!(rows.len(), 1, "{rows:?}");
            let core = rows[0].core.clone();
            let machines = chosen(&rows[0].machines, &default_checked(&rows[0].machines));
            assert_eq!(machines.len(), 1);
            ui.add.stage = ui.begin_install(core, machines, &ctx);
            let mut events = Vec::new();
            for _ in 0..500 {
                ui.drive_add(&ctx);
                events.extend(ui.take_add_events());
                if !matches!(ui.add.stage, Stage::Probing { .. }) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            // Nothing is known of the fictional machine: answered « a console ».
            ui.add.stage = match std::mem::replace(&mut ui.add.stage, Stage::Closed) {
                Stage::Nature { probed, boxes } => {
                    assert!(boxes.iter().all(|b| b.asked), "{boxes:?}");
                    ui.write_drafts(*probed)
                }
                other => other,
            };
            events.extend(ui.take_add_events());
            Some((tmp, ui, events))
        }

        #[test]
        fn a_probed_core_hands_over_a_definition_with_the_extensions_it_reports() {
            // `$1` is the request file: the result goes next to it.
            let child = r#"d="$(dirname "$1")"; printf 'outcome = "probed"\nextensions = ["fic", "new"]\n' > "$d/result.toml""#;
            let Some((_tmp, ui, events)) = add_with(child) else {
                return;
            };
            let [AddEvent::Drafts(drafts)] = events.as_slice() else {
                panic!("{events:?}");
            };
            assert_eq!(drafts.len(), 1);
            let draft = &drafts[0];
            assert_eq!(draft.database.as_deref(), Some("Acme - Fictional Console"));
            assert_eq!(
                draft.extensions,
                ["fic", "new"],
                "the probe replaces the .info"
            );
            assert_eq!(draft.cores, ["fictional"]);
            assert!(
                draft.dats.is_empty(),
                "no DAT is asked for before the user searches"
            );
            assert!(matches!(ui.add.stage, Stage::Closed));
            assert!(ui.add.error.is_none());
        }

        #[test]
        fn a_core_that_asks_for_hardware_rendering_adds_nothing() {
            let child = r#"d="$(dirname "$1")"; printf 'outcome = "hardware_render_required"\n' > "$d/result.toml""#;
            let Some((_tmp, ui, events)) = add_with(child) else {
                return;
            };
            assert!(events.is_empty(), "{events:?}");
            assert!(matches!(ui.add.stage, Stage::List));
            assert!(ui.add.error.as_ref().unwrap().log().contains("11.0"));
        }

        /// The view draws in every stage, with the keyboard focus set once and Échap stepping back.
        #[test]
        fn every_stage_of_the_add_view_draws_and_escape_steps_back() {
            let Some((_tmp, dirs)) = fixture() else {
                return;
            };
            let mut ui = CoresUi::open(&dirs, &Config::default());
            ui.set_probe_command(shell("sleep 5"));
            let ctx = egui::Context::default();
            run_pass(&ctx, &mut ui);
            ui.open_add();
            run_pass(&ctx, &mut ui);
            let rows = ui.add_rows_now(false);
            let core = rows[0].core.clone();
            let machines = chosen(&rows[0].machines, &default_checked(&rows[0].machines));
            ui.add.stage = Stage::Sheet {
                core: core.clone(),
                checked: default_checked(&rows[0].machines),
            };
            run_pass(&ctx, &mut ui);
            ui.add.stage = Stage::Accept {
                core: core.clone(),
                machines: machines.clone(),
            };
            run_pass(&ctx, &mut ui);
            ui.add.stage = ui.begin_install(core, machines, &ctx);
            assert!(matches!(ui.add.stage, Stage::Probing { .. }));
            run_pass(&ctx, &mut ui);
            // Échap while probing gives up: the child is killed, back to the list, nothing handed over.
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..egui::RawInput::default()
                },
                |root| {
                    ui.show(root);
                },
            );
            out.textures_delta.clear();
            assert!(matches!(ui.add.stage, Stage::List));
            assert!(ui.take_add_events().is_empty());
        }

        #[test]
        fn a_machine_left_without_extension_is_named_and_not_added() {
            let child = r#"d="$(dirname "$1")"; printf 'outcome = "probed"\nextensions = ["zip", "m3u"]\n' > "$d/result.toml""#;
            let Some((_tmp, ui, events)) = add_with(child) else {
                return;
            };
            assert!(events.is_empty(), "{events:?}");
            assert!(matches!(ui.add.stage, Stage::List));
            let said = ui.add.error.as_ref().unwrap().log().to_owned();
            assert!(
                said.starts_with("Not added: Acme - Fictional Console."),
                "{said}"
            );
        }

        #[test]
        fn a_core_that_crashes_in_the_probe_adds_nothing() {
            let Some((_tmp, ui, events)) = add_with("exit 3") else {
                return;
            };
            assert!(events.is_empty(), "{events:?}");
            assert!(matches!(ui.add.stage, Stage::List));
            assert!(ui.add.error.is_some());
        }

        /// The whole path against a simulated buildbot: catalog and `.info` fetched, the core installed by the
        /// manager (nothing is loaded), probed by a shell child, the definitions handed over. Linux x86-64 only: the
        /// URLs of the buildbot are those of that platform.
        #[cfg(all(unix, target_os = "linux", target_arch = "x86_64"))]
        #[test]
        fn adding_a_core_the_buildbot_offers_installs_it_then_probes_it() {
            use std::io::{Cursor, Write};
            use std::sync::Arc;
            use std::time::Duration;

            use emu_assets::cores::{BuildbotSource, CoreDirs, CoreManager};
            use emu_assets::http::{HttpClient, HttpConfig};
            use wiremock::matchers::{method, path};
            use wiremock::{Mock, MockServer, ResponseTemplate};
            use zip::write::SimpleFileOptions;

            fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
                let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
                for (name, data) in entries {
                    writer
                        .start_file(*name, SimpleFileOptions::default())
                        .unwrap();
                    writer.write_all(data).unwrap();
                }
                writer.finish().unwrap().into_inner()
            }

            let core_bytes: &[u8] = b"not a real core: the probe is a shell script";
            let core_zip = zip_of(&[("fictional_libretro.so", core_bytes)]);
            let crc = zip::ZipArchive::new(Cursor::new(core_zip.clone()))
                .unwrap()
                .by_index(0)
                .unwrap()
                .crc32();
            let info = "display_name = \"Acme - Fictional Console (Fictional)\"\ncategories = \"Emulator\"\n\
                        database = \"Acme - Fictional Console\"\nsupported_extensions = \"fic|zip\"\nlicense = \"MIT\"\n";
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap();
            let server = rt.block_on(MockServer::start());
            let serve = |at: &str, response: ResponseTemplate| {
                rt.block_on(
                    Mock::given(method("GET"))
                        .and(path(at.to_owned()))
                        .respond_with(response)
                        .mount(&server),
                );
            };
            serve(
                "/assets/frontend/info.zip",
                ResponseTemplate::new(200)
                    .set_body_bytes(zip_of(&[("fictional_libretro.info", info.as_bytes())])),
            );
            serve(
                "/nightly/linux/x86_64/latest/.index-extended",
                ResponseTemplate::new(200)
                    .set_body_string(format!("2026-11-20 {crc:08x} fictional_libretro.so.zip\n")),
            );
            serve(
                "/nightly/linux/x86_64/latest/fictional_libretro.so.zip",
                ResponseTemplate::new(200).set_body_bytes(core_zip),
            );

            let tmp = tempfile::tempdir().unwrap();
            let dirs = DataDirs::under(tmp.path());
            dirs.create_all().unwrap();
            let http = HttpClient::new(HttpConfig {
                allow_loopback_http: true,
                timeout: Duration::from_secs(20),
                ..HttpConfig::default()
            })
            .unwrap();
            let manager = CoreManager::open(
                CoreDirs {
                    cores: dirs.cores.clone(),
                    system: dirs.system.clone(),
                },
                Platform::LinuxX86_64,
                BuildbotSource::custom(&server.uri()).unwrap(),
                http,
            )
            .unwrap();
            let mut ui = CoresUi::new(
                Some(Arc::new(manager)),
                None,
                dirs.system.clone(),
                CorePreferences::builtin(),
                crate::lang::Lang::Fr,
            );
            ui.set_cache_dir(dirs.cache_dir());
            ui.set_probe_command(shell(
                r#"d="$(dirname "$1")"; printf 'outcome = "probed"\nextensions = ["fic"]\n' > "$d/result.toml""#,
            ));
            let ctx = egui::Context::default();
            let wait = |ui: &mut CoresUi, until: &dyn Fn(&CoresUi) -> bool| {
                for _ in 0..1000 {
                    run_pass(&ctx, ui);
                    if until(ui) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                panic!("the screen never got there");
            };
            // Nothing is offered before the catalog is known.
            run_pass(&ctx, &mut ui);
            ui.open_add();
            assert!(ui.add_rows_now(false).is_empty());
            ui.start_refresh(&ctx);
            wait(&mut ui, &|ui| ui.refresh.is_none());
            run_pass(&ctx, &mut ui);
            let rows = ui.add_rows_now(false);
            assert_eq!(rows.len(), 1, "{rows:?}");
            assert!(!ui.core_installed(&rows[0].core));

            // The core is not examined by cores.toml: the acceptance comes first, once.
            assert!(needs_accept(&ui.prefs, &ui.add.accepted, &rows[0].core));
            let machines = chosen(&rows[0].machines, &default_checked(&rows[0].machines));
            ui.add.stage = ui.begin_install(rows[0].core.clone(), machines, &ctx);
            assert!(matches!(ui.add.stage, Stage::Installing { .. }));
            wait(&mut ui, &|ui| matches!(ui.add.stage, Stage::Nature { .. }));
            let Stage::Nature { probed, .. } = std::mem::replace(&mut ui.add.stage, Stage::Closed)
            else {
                panic!("no question");
            };
            ui.add.stage = ui.write_drafts(*probed);
            assert!(ui.core_installed(&rows[0].core));
            let events = ui.take_add_events();
            let [AddEvent::Drafts(drafts)] = events.as_slice() else {
                panic!("{events:?}");
            };
            assert_eq!(
                drafts[0].database.as_deref(),
                Some("Acme - Fictional Console")
            );
            assert_eq!(drafts[0].extensions, ["fic"]);
            assert_eq!(drafts[0].cores, ["fictional"]);
            assert!(ui.add.error.is_none());
        }
    }

    /// The stages of the add view in a window too low for them.
    mod long_stages {
        use std::fs;

        use emu_assets::cores::Platform;

        use super::*;
        use crate::Config;
        use crate::config::DataDirs;
        use crate::cores_ui::tests::{
            LOW, focused_on_screen, frame, frame_in, press, sees, settled, wheel,
        };
        use crate::lang::Lang;

        const NAME: &str = "Fictional core";

        /// A core installed by hand whose `.info` declares 40 BIOS, and the add view open.
        fn long_add() -> Option<(tempfile::TempDir, egui::Context, CoresUi, CoreId)> {
            let platform = Platform::current()?;
            let tmp = tempfile::tempdir().unwrap();
            let dirs = DataDirs::under(tmp.path());
            dirs.create_all().unwrap();
            let file = format!("fictional_libretro.{}", platform.library_extension());
            fs::write(dirs.cores.join(file), b"x").unwrap();
            let mut info = format!(
                "display_name = \"{NAME}\"\ncategories = \"Emulator\"\ndatabase = \"Acme - Fictional\"\n\
                 supported_extensions = \"fic\"\nfirmware_count = 40\n"
            );
            for i in 0..40 {
                info.push_str(&format!(
                    "firmware{i}_path = \"fw{i:02}.bin\"\nfirmware{i}_opt = \"true\"\n"
                ));
            }
            let dir = dirs.cores.join("info");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("fictional_libretro.info"), info).unwrap();
            let mut cores = CoresUi::open(&dirs, &Config::default());
            let ctx = egui::Context::default();
            frame(&ctx, &mut cores, Vec::new());
            cores.open_add();
            Some((tmp, ctx, cores, CoreId::new("fictional").unwrap()))
        }

        fn sheet() -> Option<(tempfile::TempDir, egui::Context, CoresUi)> {
            let (tmp, ctx, mut cores, core) = long_add()?;
            cores.add.stage = Stage::Sheet {
                core,
                checked: vec![true],
            };
            settled(&ctx, &mut cores);
            Some((tmp, ctx, cores))
        }

        fn nature_stage(info: CoreInfo) -> Stage {
            let machines = (0..30)
                .map(|i| machine(&format!("Machine {i:02}"), MachineState::Available))
                .collect();
            let boxes = (0..30)
                .map(|machine| NatureBox {
                    machine,
                    asked: true,
                    computer: None,
                })
                .collect();
            Stage::Nature {
                probed: Box::new(Probed {
                    info,
                    machines,
                    report: None,
                }),
                boxes,
            }
        }

        fn nature() -> Option<(tempfile::TempDir, egui::Context, CoresUi)> {
            let (tmp, ctx, mut cores, core) = long_add()?;
            let info = cores.manager().unwrap().info(&core).unwrap();
            cores.add.stage = nature_stage(info);
            settled(&ctx, &mut cores);
            Some((tmp, ctx, cores))
        }

        fn assert_sheet_frame(texts: &[String]) {
            for wanted in [
                NAME,
                text::ADD_BACK.get(Lang::Fr),
                text::ADD_CONFIRM.get(Lang::Fr),
            ] {
                assert!(sees(texts, wanted), "{wanted}: {texts:?}");
            }
        }

        #[test]
        fn the_sheet_scrolls_with_the_wheel() {
            let Some((_tmp, ctx, mut cores)) = sheet() else {
                return;
            };
            let note = text::add_firmware_note(Lang::Fr);
            let texts = settled(&ctx, &mut cores);
            assert!(!sees(&texts, &note), "{texts:?}");
            assert_sheet_frame(&texts);
            frame(&ctx, &mut cores, wheel(-100_000.0));
            let texts = settled(&ctx, &mut cores);
            assert!(sees(&texts, &note), "{texts:?}");
            assert_sheet_frame(&texts);
        }

        #[test]
        fn the_sheet_scrolls_with_the_keys() {
            let note = text::add_firmware_note(Lang::Fr);
            for (down, up) in [
                (egui::Key::ArrowDown, egui::Key::ArrowUp),
                (egui::Key::PageDown, egui::Key::PageUp),
            ] {
                let Some((_tmp, ctx, mut cores)) = sheet() else {
                    return;
                };
                for _ in 0..60 {
                    frame(&ctx, &mut cores, vec![press(down)]);
                }
                let texts = settled(&ctx, &mut cores);
                assert!(sees(&texts, &note), "{down:?} {texts:?}");
                assert_sheet_frame(&texts);
                // A page at a time leaves the focus where it was.
                if down == egui::Key::ArrowDown {
                    assert!(focused_on_screen(&ctx).is_some(), "focus");
                }
                for _ in 0..60 {
                    frame(&ctx, &mut cores, vec![press(up)]);
                }
                let texts = settled(&ctx, &mut cores);
                assert!(
                    sees(&texts, text::ADD_MACHINES.get(Lang::Fr)),
                    "{up:?} {texts:?}"
                );
            }
        }

        #[test]
        fn the_nature_questions_follow_the_focus() {
            for key in [egui::Key::ArrowDown, egui::Key::Tab] {
                let Some((_tmp, ctx, mut cores)) = nature() else {
                    return;
                };
                let texts = settled(&ctx, &mut cores);
                assert!(!sees(&texts, "Machine 29"), "{texts:?}");
                // Two radios per machine, then « Annuler »: « Ajouter » waits for the answers.
                for _ in 0..60 {
                    frame(&ctx, &mut cores, vec![press(key)]);
                    settled(&ctx, &mut cores);
                    assert!(focused_on_screen(&ctx).is_some(), "{key:?}");
                }
                let texts = settled(&ctx, &mut cores);
                assert!(sees(&texts, "Machine 29"), "{key:?} {texts:?}");
                assert!(sees(&texts, text::ADD_CANCEL.get(Lang::Fr)), "{texts:?}");
                assert!(sees(&texts, text::ADD_CONFIRM.get(Lang::Fr)), "{texts:?}");
                if key == egui::Key::ArrowDown {
                    for _ in 0..90 {
                        frame(&ctx, &mut cores, vec![press(egui::Key::ArrowUp)]);
                        frame(&ctx, &mut cores, Vec::new());
                    }
                    let texts = settled(&ctx, &mut cores);
                    assert!(sees(&texts, "Machine 00"), "{texts:?}");
                }
            }
        }

        #[test]
        fn the_nature_questions_of_another_core_start_at_the_top() {
            let Some((_tmp, ctx, mut cores)) = nature() else {
                return;
            };
            let core = CoreId::new("fictional").unwrap();
            let mut other = cores.manager().unwrap().info(&core).unwrap();
            other.id = CoreId::new("other").unwrap();
            frame(&ctx, &mut cores, wheel(-100_000.0));
            let texts = settled(&ctx, &mut cores);
            assert!(sees(&texts, "Machine 29"), "{texts:?}");
            frame(&ctx, &mut cores, vec![press(egui::Key::Escape)]);
            settled(&ctx, &mut cores);
            assert!(matches!(cores.add.stage, Stage::List));
            cores.add.stage = nature_stage(other);
            let texts = settled(&ctx, &mut cores);
            assert!(sees(&texts, "Machine 00"), "{texts:?}");
        }

        #[test]
        fn the_acceptance_scrolls_with_the_wheel_and_the_arrows() {
            let long = "x".repeat(60);
            let size = egui::vec2(LOW.x / 3.0, 230.0);
            for by_wheel in [true, false] {
                let Some((_tmp, ctx, mut cores, _)) = long_add() else {
                    return;
                };
                let core = CoreId::new(&long).unwrap();
                let body = format!("END {}", text::accept_body(Lang::Fr, &long));
                cores.add.stage = Stage::Accept {
                    core,
                    machines: Vec::new(),
                };
                let mut texts = Vec::new();
                for _ in 0..30 {
                    texts = frame_in(size, &ctx, &mut cores, Vec::new());
                }
                assert!(!sees(&texts, &body), "{texts:?}");
                let events = || {
                    if by_wheel {
                        wheel(-100_000.0)
                    } else {
                        vec![press(egui::Key::ArrowDown)]
                    }
                };
                for _ in 0..30 {
                    frame_in(size, &ctx, &mut cores, events());
                }
                for _ in 0..30 {
                    texts = frame_in(size, &ctx, &mut cores, Vec::new());
                }
                assert!(sees(&texts, &body), "{by_wheel} {texts:?}");
                assert!(sees(&texts, text::ADD_CANCEL.get(Lang::Fr)), "{texts:?}");
                assert!(sees(&texts, text::ACCEPT_YES.get(Lang::Fr)), "{texts:?}");
            }
        }
    }
}
