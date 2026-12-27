//! Extraction of a `.7z` before its launch (ADR 0027, design v8.1 §3.1), on the model of the DOS snapshot (`dos`): a
//! task on a worker thread, « Préparation du jeu… » with its progress and « Annuler », then the launch goes on with the
//! extracted game. The archive is listed first, also off the interface thread: the choice of the content and of the
//! BIOS needs to know what it holds.
//!
//! The CD of a console in an archive has its own steps before the core is chosen (§9.3.7): looked for in the cache, asked
//! for when it is not there, extracted.
//!
//! When the runtime cannot lock the working copy, this window asks before playing on a temporary one (design §3.2).
//!
//! This gate is the last one: BIOS, DOS and custom system dialogs are over, and only `App::build` (which writes the
//! launch witness) follows.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use egui::{Event, Key, Label, ProgressBar, RichText};
use emu_library::SystemInfo;
use emu_runtime::{
    ContentSpec, DiscOffer, PrepareProgress, PreparedLaunch, RuntimeError, UnprotectedCopy,
};

use super::worker::Task;
use super::{Focus, LaunchArgs, LaunchRequest, Level, LibraryEvent, LibraryUi, notify, text};
use crate::archived_disc::{DiscFailure, FoundDisc, ProbedDisc};
use crate::content::{has_7z_ext, has_zip_ext, is_archive_in_place, playlist_lists_7z};
use crate::cores_ui;
use crate::lang::{self, Message, Tr};
use crate::launch_prepare::{
    ContentInput, DisksToList, Plan, PrepareInput, PreparedGame, ResolvedLaunch, core_extensions,
    disks_to_list, forced_plan, may_need_preparation, needs_plan, plan, prepare_options,
    system_of_key, throttled,
};
use crate::sevenz_names;
use crate::{GameContent, UiError};

/// Longest wait for a cancelled extraction when the window closes; what it leaves is then swept after 24 h.
const EXIT_WAIT: Duration = Duration::from_secs(15);

/// Files a launch hands over for a CD, those an archive may hold (not a `.m3u`).
pub(crate) const DISC_CONTENTS: [&str; 4] = ["cue", "iso", "chd", "pbp"];

/// What waits for the list of an archive.
pub(super) enum Next {
    /// The core is not chosen yet.
    Decide(Box<LaunchArgs>),
    /// The core is marked in use.
    Prepare(Box<LaunchRequest>),
    /// The same, before the other questions: one may be about the disks of the archive.
    Gate(Box<LaunchRequest>),
}

impl Next {
    fn title(&self) -> &str {
        match self {
            Next::Decide(args) => &args.title,
            Next::Prepare(request) | Next::Gate(request) => &request.title,
        }
    }

    fn files(&self) -> &[PathBuf] {
        match self {
            Next::Decide(args) => files_of(&args.content),
            Next::Prepare(request) | Next::Gate(request) => files_of(&request.content),
        }
    }

    fn request(&self) -> Option<&LaunchRequest> {
        match self {
            Next::Decide(_) => None,
            Next::Prepare(request) | Next::Gate(request) => Some(request),
        }
    }
}

struct Progress {
    done: u64,
    total: u64,
    entry: String,
}

impl From<PrepareProgress<'_>> for Progress {
    fn from(p: PrepareProgress<'_>) -> Self {
        Self {
            done: p.done,
            total: p.total,
            entry: p.entry.to_owned(),
        }
    }
}

enum Stage {
    Listing {
        next: Next,
        task: Task<(), ()>,
    },
    Extracting {
        request: Box<LaunchRequest>,
        resolved: Box<ResolvedLaunch>,
        /// Kept to prepare again after « Jouer quand même ».
        input: Box<PrepareInput>,
        task: Task<Progress, Result<PreparedLaunch, RuntimeError>>,
        progress: Option<Progress>,
    },
    /// The working copy cannot be locked: nothing runs until the player answers.
    Unprotected {
        request: Box<LaunchRequest>,
        resolved: Box<ResolvedLaunch>,
        input: Box<PrepareInput>,
        /// Disks are already saved for this game: kept, but not used by this session.
        saved_disks: bool,
    },
    /// The CD of the archive is looked for in the cache.
    FindingDisc {
        args: Box<LaunchArgs>,
        task: Task<(), Result<FoundDisc, DiscFailure>>,
    },
    /// It is not there: nothing runs until the player answers.
    AskingDisc {
        args: Box<LaunchArgs>,
        offer: DiscOffer,
    },
    ExtractingDisc {
        args: Box<LaunchArgs>,
        task: Task<Progress, Result<ProbedDisc, DiscFailure>>,
        progress: Option<Progress>,
    },
}

/// The one preparation of the library, a window of its own.
pub(super) struct Preparation {
    stage: Stage,
    focus: bool,
    /// Enter and Space are ignored until released: held since the launch, their repetition would press a button.
    keys_held: bool,
}

/// Removes the presses of Enter and Space as long as one of them is still down since the window opened.
pub(super) fn swallow_held_keys(ctx: &egui::Context, keys_held: &mut bool) {
    if *keys_held {
        let press = [Key::Enter, Key::Space];
        *keys_held = ctx.input_mut(|i| {
            i.events
                .retain(|e| !matches!(e, Event::Key { key, .. } if press.contains(key)));
            press.iter().any(|k| i.key_down(*k))
        });
    }
}

fn files_of(content: &GameContent) -> &[PathBuf] {
    match content {
        GameContent::Files(files) => files,
        _ => &[],
    }
}

/// A `.7z`, by itself or listed by a `.m3u`.
fn plays_7z(content: &GameContent) -> bool {
    files_of(content)
        .iter()
        .any(|f| has_7z_ext(f) || playlist_lists_7z(f))
}

/// The archive of a game that has to be the CD of a machine (design v8.1 §9.3.7), not extracted yet. Nothing is opened.
fn archived_disc(args: &LaunchArgs) -> Option<&PathBuf> {
    let game = args.disc.as_ref()?;
    let [archive] = files_of(&args.content) else {
        return None;
    };
    let holds_disc = game.entry.is_some()
        && args
            .ext
            .as_deref()
            .is_some_and(|e| DISC_CONTENTS.contains(&e));
    (args.extracted.is_none() && holds_disc && (has_zip_ext(archive) || has_7z_ext(archive)))
        .then_some(archive)
}

impl LibraryUi {
    pub(super) fn preparing(&self) -> bool {
        self.preparation.is_some() || self.to_list.is_some()
    }

    #[cfg(test)]
    pub(super) fn asking_unprotected(&self) -> bool {
        matches!(
            self.preparation,
            Some(Preparation {
                stage: Stage::Unprotected { .. },
                ..
            })
        )
    }

    /// `true`: the launch of `args` waits for its archive to be read, then comes back through `launch_listed`.
    pub(super) fn list_before_launch(&mut self, args: &LaunchArgs) -> bool {
        // The archive of an arcade game is never opened.
        if emu_library::system(&args.system_id).is_some_and(SystemInfo::is_arcade) {
            return false;
        }
        // Nothing to learn from the list of a CD, which may be larger than the archives listed there.
        let listed = || {
            args.extracted.is_some() || sevenz_names::to_list(files_of(&args.content)).is_empty()
        };
        if archived_disc(args).is_none() && listed() {
            return false;
        }
        self.to_list = Some(Next::Decide(Box::new(args.clone())));
        true
    }

    /// Whether starting `request` again needs this gate (the extracted game went away with the core).
    pub(super) fn must_prepare_again(&self, request: &LaunchRequest) -> bool {
        if let Some(ContentSpec::ArchivedDisc { disc, .. }) = &request.spec {
            return !disc.content().is_file();
        }
        if is_archive_in_place(request.spec.as_ref()) {
            return false;
        }
        !sevenz_names::to_list(files_of(&request.content)).is_empty()
            || self.with_input(request, |input, extensions| {
                needs_plan(&self.preparer, input, &extensions).unwrap_or(false)
            })
    }

    /// The host closed the game to start it again: this gate, and no other dialog.
    pub(super) fn restart(&mut self, request: LaunchRequest) {
        self.past_gates = Some(request);
    }

    /// Launch events that need an extraction are held back; the others pass as they are.
    pub(super) fn gate_prepared_launches(&mut self, ctx: &egui::Context) {
        if let Some(next) = self.to_list.take() {
            // Listed for an extraction, and an archive that is open cannot be moved on Windows.
            if self.tidy.busy() {
                self.refuse_during_tidy(next.title());
            } else {
                match next {
                    Next::Decide(args) if archived_disc(&args).is_some() => {
                        self.start_finding(args, ctx);
                    }
                    next => self.start_listing(next, ctx),
                }
            }
        }
        let mut requests: Vec<LaunchRequest> = self.past_gates.take().into_iter().collect();
        let mut events = Vec::new();
        for event in std::mem::take(&mut self.events) {
            match event {
                LibraryEvent::Launch(request) => requests.push(*request),
                other => events.push(other),
            }
        }
        for request in requests {
            if let Some(request) = self.prepare_gate(request, ctx) {
                events.push(LibraryEvent::Launch(Box::new(request)));
            }
        }
        self.events = events;
    }

    /// Calls `f` with what the preparation of `request` looks at, and the extensions of its core.
    pub(super) fn with_input<T>(
        &self,
        request: &LaunchRequest,
        f: impl FnOnce(&ContentInput<'_>, Vec<String>) -> T,
    ) -> T {
        let info = self.cores.manager().and_then(|m| m.info(&request.core));
        let first_disk = self.first_disk(request);
        f(
            &ContentInput {
                core: &request.core_path,
                content: &request.content,
                spec: request.spec.as_ref(),
                launch: None,
                dirs: &self.dirs,
                config: &self.config,
                system: request.system.as_deref().and_then(system_of_key),
                info: info.as_ref(),
                first_disk: first_disk.as_ref(),
            },
            core_extensions(info.as_ref(), request.system.as_deref()),
        )
    }

    /// `Some`: nothing to extract, launch now. `None`: a task or an error took over.
    fn prepare_gate(
        &mut self,
        request: LaunchRequest,
        ctx: &egui::Context,
    ) -> Option<LaunchRequest> {
        if let Some(ContentSpec::ArchivedDisc { disc, .. }) = &request.spec {
            let gone = !disc.content().is_file();
            let game = self.games.iter().find(|g| Some(g.id) == request.game);
            let Some(game) = game.filter(|_| gone).cloned() else {
                return Some(request);
            };
            // Deleted by hand. The lock is released first: the extraction waits for it.
            drop(request);
            self.launch_game(game);
            ctx.request_repaint();
            return None;
        }
        if is_archive_in_place(request.spec.as_ref()) || !may_need_preparation(&request.content) {
            return Some(request);
        }
        if self.preparation.is_some() {
            // The core in use is the one of the game being prepared: it is not released.
            self.set_status(text::PREPARE_BUSY, Level::Warn);
            return None;
        }
        // Whoever extracts it: without the extensions of the core, it is `App::build`.
        if self.tidy.busy() && plays_7z(&request.content) {
            self.refuse_during_tidy(&request.title);
            return None;
        }
        if !sevenz_names::to_list(files_of(&request.content)).is_empty()
            || self.disks_to_list(&request).is_some()
        {
            self.start_listing(Next::Prepare(Box::new(request)), ctx);
            return None;
        }
        let Plan { input, resolved } =
            match self.with_input(&request, |input, ext| plan(&self.preparer, input, ext)) {
                Ok(Some(plan)) => plan,
                Ok(None) => return Some(request),
                Err(e) => {
                    let why = crate::ui::text::launch_error(&e);
                    let message = self.for_user(&Message::new(|l| {
                        text::launch_failed(l, &request.title, why.shown(l))
                    }));
                    self.abort_preparation(message);
                    return None;
                }
            };
        self.start_extraction(Box::new(request), Box::new(resolved), Box::new(input), ctx);
        None
    }

    /// The archive may be the next one to move (ADR 0027 « Rangement »).
    fn refuse_during_tidy(&mut self, title: &str) {
        let message = self.for_user(&Message::new(|l| {
            text::game_failed(l, title, text::PREPARE_DURING_TIDY.get(l))
        }));
        tracing::info!("{}", message.log());
        self.cores.set_in_use(None);
        self.abort_launch(message);
    }

    fn start_extraction(
        &mut self,
        request: Box<LaunchRequest>,
        resolved: Box<ResolvedLaunch>,
        input: Box<PrepareInput>,
        ctx: &egui::Context,
    ) {
        let run = Arc::clone(&self.preparer.run);
        let given = PrepareInput::clone(&input);
        let task = Task::spawn("prepare", notify(ctx), move |cancel, progress| {
            let mut report = throttled(|p| progress(p.into()));
            run(given, &mut report, cancel)
        });
        self.start_stage(
            Stage::Extracting {
                request,
                resolved,
                input,
                task,
                progress: None,
            },
            ctx,
        );
    }

    fn start_finding(&mut self, args: Box<LaunchArgs>, ctx: &egui::Context) {
        let Some(archive) = archived_disc(&args).cloned() else {
            return;
        };
        let find = Arc::clone(&self.disc_preparer.find);
        let options = prepare_options(&self.dirs, &self.config);
        let task = Task::spawn("find-disc", notify(ctx), move |cancel, _| {
            find(&archive, &options, cancel)
        });
        self.start_stage(Stage::FindingDisc { args, task }, ctx);
    }

    /// « Extraire ».
    fn start_disc_extraction(&mut self, ctx: &egui::Context) {
        let Some(Preparation {
            stage: Stage::AskingDisc { args, .. },
            ..
        }) = self.preparation.take()
        else {
            return;
        };
        let Some(archive) = archived_disc(&args).cloned() else {
            return;
        };
        // It may be the same CD, whose lock would stop the extraction.
        self.kept_disc = None;
        let extract = Arc::clone(&self.disc_preparer.extract);
        let options = prepare_options(&self.dirs, &self.config);
        let task = Task::spawn("extract-disc", notify(ctx), move |cancel, progress| {
            let mut report = throttled(|p| progress(p.into()));
            extract(&archive, &options, &mut report, cancel)
        });
        self.start_stage(
            Stage::ExtractingDisc {
                args,
                task,
                progress: None,
            },
            ctx,
        );
    }

    /// The archives of an added computer whose disks are not known yet.
    fn disks_to_list(&self, request: &LaunchRequest) -> Option<DisksToList> {
        self.with_input(request, |input, _| disks_to_list(input))
    }

    /// `None`: the disks of `request` are being listed; it comes back as a new launch event.
    pub(super) fn list_disks_first(&mut self, request: LaunchRequest) -> Option<LaunchRequest> {
        if self.disks_to_list(&request).is_none() {
            return Some(request);
        }
        if self.preparing() {
            self.set_status(text::PREPARE_BUSY, Level::Warn);
            return None;
        }
        self.to_list = Some(Next::Gate(Box::new(request)));
        None
    }

    fn start_listing(&mut self, next: Next, ctx: &egui::Context) {
        let files = sevenz_names::to_list(next.files());
        let disks = next.request().and_then(|r| self.disks_to_list(r));
        let task = Task::spawn("list-7z", notify(ctx), move |cancel, _| {
            for file in &files {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                sevenz_names::extensions(file);
            }
            if let Some((archives, extensions, rules)) = &disks {
                for archive in archives {
                    if cancel.load(Ordering::Relaxed) {
                        return;
                    }
                    sevenz_names::disk_names(archive, extensions, rules);
                }
            }
        });
        self.start_stage(Stage::Listing { next, task }, ctx);
    }

    fn start_stage(&mut self, stage: Stage, ctx: &egui::Context) {
        self.preparation = Some(Preparation {
            stage,
            focus: true,
            keys_held: true,
        });
        // The window is drawn by the next frame, whatever the task does.
        ctx.request_repaint();
    }

    /// « Préparation du jeu… » or the question about the working copy, and what follows.
    pub(super) fn prepare_dialog(&mut self, ctx: &egui::Context) {
        let Some(preparation) = &mut self.preparation else {
            return;
        };
        let over = match &mut preparation.stage {
            Stage::Listing { task, .. } => task.poll().1.is_some(),
            Stage::Extracting { task, progress, .. } => {
                let (reports, done) = task.poll();
                if let Some(last) = reports.into_iter().last() {
                    *progress = Some(last);
                }
                if let Some(result) = done {
                    self.finish_extraction(result, ctx);
                    return;
                }
                false
            }
            Stage::Unprotected { .. } => {
                match self.draw_unprotected(ctx) {
                    Some(true) => self.play_unprotected(ctx),
                    Some(false) => self.cancel_preparation(),
                    None => {}
                }
                return;
            }
            Stage::FindingDisc { task, .. } => {
                if let Some(result) = task.poll().1 {
                    self.finish_finding(result, ctx);
                    return;
                }
                false
            }
            Stage::AskingDisc { .. } => {
                match self.draw_disc_question(ctx) {
                    Some(true) => self.start_disc_extraction(ctx),
                    Some(false) => self.cancel_preparation(),
                    None => {}
                }
                return;
            }
            Stage::ExtractingDisc { task, progress, .. } => {
                let (reports, done) = task.poll();
                if let Some(last) = reports.into_iter().last() {
                    *progress = Some(last);
                }
                if let Some(result) = done {
                    self.finish_disc_extraction(result);
                    return;
                }
                false
            }
        };
        if over {
            if let Some(Preparation {
                stage: Stage::Listing { next, .. },
                ..
            }) = self.preparation.take()
            {
                match next {
                    Next::Decide(args) => self.launch_listed(*args),
                    // Not an event: the other gates have already let it through.
                    Next::Prepare(request) => self.past_gates = Some(*request),
                    Next::Gate(request) => self.events.push(LibraryEvent::Launch(request)),
                }
            }
            return;
        }
        if self.draw_preparation(ctx) {
            self.cancel_preparation();
        }
    }

    /// `true`: « Annuler » (button, Échap, or the same keys sent by a pad).
    fn draw_preparation(&mut self, ctx: &egui::Context) -> bool {
        let l = lang::of(ctx);
        let scan_runs = self.scan.is_some();
        let Some(Preparation {
            stage,
            focus,
            keys_held,
        }) = &mut self.preparation
        else {
            return false;
        };
        swallow_held_keys(ctx, keys_held);
        // The search of a CD decodes nothing: it does not wait for the scan.
        let scanning = scan_runs && !matches!(stage, Stage::FindingDisc { .. });
        let mut note = text::PREPARE_NOTE.get(l);
        let (body, progress, cancelling) = match stage {
            Stage::Listing { next, .. } => (text::prepare_body(l, next.title()), None, false),
            Stage::FindingDisc { args, .. } => {
                note = text::DISC_NOTE.get(l);
                (text::finding_body(l, &args.title), None, false)
            }
            Stage::ExtractingDisc {
                args,
                task,
                progress,
            } => {
                note = text::DISC_NOTE.get(l);
                (
                    text::prepare_body(l, &args.title),
                    progress.as_ref(),
                    task.is_cancelled(),
                )
            }
            Stage::Extracting {
                request,
                input,
                task,
                progress,
                ..
            } => (
                if matches!(input.spec, ContentSpec::ZipCopy { .. }) {
                    text::prepare_dos_body(l, &request.title)
                } else {
                    text::prepare_body(l, &request.title)
                },
                progress.as_ref(),
                task.is_cancelled(),
            ),
            Stage::Unprotected { .. } | Stage::AskingDisc { .. } => return false,
        };
        let focus = std::mem::take(focus);
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        egui::Modal::new(egui::Id::unique("library-prepare")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.heading(text::PREPARE_TITLE.get(l));
            ui.label(body);
            // One widget whatever it shows: the id of the button after it, thus its focus, depends on their number.
            ui.vertical(|ui| match progress.filter(|p| p.total > 0 && !cancelling) {
                #[allow(clippy::cast_precision_loss)] // display only
                Some(p) => {
                    ui.add(
                        ProgressBar::new(p.done as f32 / p.total as f32)
                            .text(cores_ui::text::progress(l, p.done, Some(p.total))),
                    );
                    let entry = crate::ui::text::sanitize_core_line(&p.entry);
                    ui.add(Label::new(RichText::new(entry).small().weak()).truncate());
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if cancelling {
                            text::PREPARE_CANCELLING.get(l)
                        } else if scanning {
                            text::PREPARE_WAITS_SCAN.get(l)
                        } else {
                            text::PREPARE_READING.get(l)
                        });
                    });
                }
            });
            let c = ui.button(text::LAUNCH_CANCEL.get(l));
            if focus {
                c.request_focus();
            }
            cancel |= c.clicked();
            ui.label(RichText::new(note).small().weak());
        });
        cancel
    }

    /// `Some(true)`: « Jouer quand même ». `Some(false)`: « Annuler » (button or Échap), which has the focus.
    fn draw_unprotected(&mut self, ctx: &egui::Context) -> Option<bool> {
        let l = lang::of(ctx);
        let Some(Preparation {
            stage:
                Stage::Unprotected {
                    request,
                    resolved,
                    saved_disks,
                    ..
                },
            focus,
            keys_held,
        }) = &mut self.preparation
        else {
            return None;
        };
        swallow_held_keys(ctx, keys_held);
        let focus = std::mem::take(focus);
        let mut answer = ctx.input(|i| i.key_pressed(Key::Escape)).then_some(false);
        egui::Modal::new(egui::Id::unique("library-unprotected")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.heading(text::UNPROTECTED_TITLE.get(l));
            if resolved.private_content {
                ui.label(crate::ui::text::unprotected_game(l, &request.title));
            } else {
                ui.label(text::unprotected_body(l, &request.title));
            }
            if *saved_disks && resolved.private_content {
                ui.label(crate::ui::text::UNPROTECTED_COPY_KEPT.get(l));
            } else if *saved_disks {
                ui.label(text::UNPROTECTED_SAVED_KEPT.get(l));
            }
            ui.label(text::UNPROTECTED_NO_STATES.get(l));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(text::UNPROTECTED_ANYWAY.get(l)).clicked() {
                    answer = Some(true);
                }
                let c = ui.button(text::LAUNCH_CANCEL.get(l));
                if focus {
                    c.request_focus();
                }
                if c.clicked() {
                    answer = Some(false);
                }
            });
        });
        answer
    }

    /// `Some(true)`: « Extraire », which has the focus. `Some(false)`: « Annuler » (button or Échap).
    fn draw_disc_question(&mut self, ctx: &egui::Context) -> Option<bool> {
        let l = lang::of(ctx);
        let limit = self.config.library.archive_cache_bytes();
        let Some(Preparation {
            stage: Stage::AskingDisc { args, offer },
            focus,
            keys_held,
        }) = &mut self.preparation
        else {
            return None;
        };
        swallow_held_keys(ctx, keys_held);
        let focus = std::mem::take(focus);
        let mut answer = ctx.input(|i| i.key_pressed(Key::Escape)).then_some(false);
        egui::Modal::new(egui::Id::unique("library-disc")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.heading(text::DISC_TITLE.get(l));
            ui.label(text::disc_question(l, &args.title, offer.bytes));
            if let Some(total) = offer.over_limit {
                ui.label(text::disc_will_be_over_limit(l, total, limit));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let extract = ui.button(text::DISC_EXTRACT.get(l));
                if focus {
                    extract.request_focus();
                }
                if extract.clicked() {
                    answer = Some(true);
                }
                if ui.button(text::LAUNCH_CANCEL.get(l)).clicked() {
                    answer = Some(false);
                }
            });
        });
        answer
    }

    /// The launch of `request` failed with `error`. `true`: its working copy, made by the runtime when it loads the core,
    /// cannot be protected; the question replaces the error, and the core stays marked in use.
    pub(super) fn ask_unprotected_after(
        &mut self,
        request: &LaunchRequest,
        error: &UiError,
    ) -> bool {
        let saved_disks = match error {
            UiError::Runtime(RuntimeError::UnprotectedCopy) => false,
            UiError::Runtime(RuntimeError::UnprotectedSavedCopy) => true,
            _ => return false,
        };
        if self.preparation.is_some() {
            return false;
        }
        let Ok(Plan { input, resolved }) = self.with_input(request, forced_plan) else {
            return false;
        };
        tracing::warn!(
            "the working copy of \"{}\" cannot be protected",
            request.title
        );
        self.preparation = Some(Preparation {
            stage: Stage::Unprotected {
                request: Box::new(request.clone()),
                resolved: Box::new(resolved),
                input: Box::new(input),
                saved_disks,
            },
            focus: true,
            keys_held: true,
        });
        true
    }

    /// The same preparation, on a temporary copy.
    fn play_unprotected(&mut self, ctx: &egui::Context) {
        let Some(Preparation {
            stage:
                Stage::Unprotected {
                    request,
                    resolved,
                    mut input,
                    ..
                },
            ..
        }) = self.preparation.take()
        else {
            return;
        };
        input.options.unprotected = UnprotectedCopy::UseTemporary;
        self.start_extraction(request, resolved, input, ctx);
    }

    pub(super) fn cancel_preparation(&mut self) {
        match &self.preparation {
            // The window stays until the task has removed what it wrote.
            Some(Preparation {
                stage: Stage::Extracting { task, .. },
                ..
            }) => task.cancel(),
            Some(Preparation {
                stage: Stage::ExtractingDisc { task, .. },
                ..
            }) => task.cancel(),
            Some(Preparation {
                stage: Stage::AskingDisc { .. },
                ..
            }) => self.end_cancelled_with(text::DISC_CANCELLED),
            // Nothing is written by a listing, which cannot be interrupted: it ends alone.
            Some(_) => self.end_cancelled(),
            None => {}
        }
    }

    /// `None`: the task stopped without a result.
    fn finish_finding(
        &mut self,
        result: Option<Result<FoundDisc, DiscFailure>>,
        ctx: &egui::Context,
    ) {
        let Some(Preparation {
            stage: Stage::FindingDisc { args, .. },
            ..
        }) = self.preparation.take()
        else {
            return;
        };
        match result {
            Some(Ok(FoundDisc::None)) => self.launch_listed(*args),
            Some(Ok(FoundDisc::Extracted(found))) => self.launch_disc(*args, found),
            Some(Ok(FoundDisc::Missing(offer))) => {
                self.start_stage(Stage::AskingDisc { args, offer }, ctx);
            }
            Some(Err(failure)) => self.disc_failed(&args.title, &failure),
            None => self.fail_preparation(&args.title, &text::PREPARE_STOPPED.into()),
        }
    }

    /// `None`: the task stopped without a result.
    fn finish_disc_extraction(&mut self, result: Option<Result<ProbedDisc, DiscFailure>>) {
        let Some(Preparation {
            stage: Stage::ExtractingDisc { args, task, .. },
            ..
        }) = self.preparation.take()
        else {
            return;
        };
        if let Some(Ok(made)) = &result
            && let Some(total) = made.over_limit
        {
            let message = self.over_limit_text(total);
            self.cache_advice_given = true;
            tracing::warn!("{}", message.log());
            self.set_status(message, Level::Warn);
        }
        match result {
            // « Annuler » came too late: the CD stays in the cache, whole.
            Some(Ok(_)) if task.is_cancelled() => self.end_cancelled_with(text::DISC_CANCELLED),
            Some(Ok(made)) => self.launch_disc(*args, made),
            Some(Err(failure)) => self.disc_failed(&args.title, &failure),
            None => self.fail_preparation(&args.title, &text::PREPARE_STOPPED.into()),
        }
    }

    fn launch_disc(&mut self, mut args: LaunchArgs, found: ProbedDisc) {
        args.set_extracted(found);
        self.store_32x(&args);
        self.launch_listed(args);
    }

    /// Keeps what the disc said for the badge and the next launches. A failure does not stop this one, which knows.
    fn store_32x(&mut self, args: &LaunchArgs) {
        let (Some(game), Some(found)) = (&args.disc, &args.extracted) else {
            return;
        };
        if !found.needs_32x || game.needs_32x {
            return;
        }
        let why = match self.db.as_mut().map(|db| db.set_needs_32x(game.id)) {
            Some(Ok(true)) => {
                if let Some(row) = self.games.iter_mut().find(|g| g.id == game.id) {
                    row.needs_32x = true;
                }
                self.forget_firmware_banner();
                return;
            }
            Some(Err(e)) => Message::same(e.to_string()),
            Some(Ok(false)) | None => text::CD32X_FILE_CHANGED.into(),
        };
        let message = self.for_user(&Message::new(|l| {
            text::cd32x_not_stored(l, &args.title, why.shown(l))
        }));
        tracing::warn!("{}", message.log());
    }

    /// `total`: what the cache holds, not what it has too much.
    pub(super) fn over_limit_text(&self, total: u64) -> Message {
        let limit = self.config.library.archive_cache_bytes();
        Message::new(|l| text::disc_over_limit(l, total, limit))
    }

    fn disc_failed(&mut self, title: &str, failure: &DiscFailure) {
        match failure {
            DiscFailure::Cancelled => self.end_cancelled_with(text::DISC_CANCELLED),
            DiscFailure::Refused(why) => self.fail_preparation(title, why),
        }
    }

    /// `None`: the task stopped without a result.
    fn finish_extraction(
        &mut self,
        result: Option<Result<PreparedLaunch, RuntimeError>>,
        ctx: &egui::Context,
    ) {
        let Some(Preparation {
            stage:
                Stage::Extracting {
                    request,
                    resolved,
                    input,
                    task,
                    ..
                },
            ..
        }) = self.preparation.take()
        else {
            return;
        };
        match result {
            // Dropped when « Annuler » came too late: its files go away.
            Some(Ok(_)) if task.is_cancelled() => self.end_cancelled(),
            Some(Ok(launch)) => {
                let game = PreparedGame {
                    launch,
                    resolved: *resolved,
                };
                self.events
                    .push(LibraryEvent::LaunchPrepared(request, Box::new(game)));
            }
            Some(Err(e)) if e.is_cancelled() => self.end_cancelled(),
            // Too late for « Annuler » too: no question then.
            Some(Err(RuntimeError::UnprotectedCopy | RuntimeError::UnprotectedSavedCopy))
                if task.is_cancelled() =>
            {
                self.end_cancelled()
            }
            // Asked once: a refusal after the answer is an error.
            Some(Err(e @ (RuntimeError::UnprotectedCopy | RuntimeError::UnprotectedSavedCopy)))
                if input.options.unprotected == UnprotectedCopy::Refuse =>
            {
                self.start_stage(
                    Stage::Unprotected {
                        request,
                        resolved,
                        input,
                        saved_disks: matches!(e, RuntimeError::UnprotectedSavedCopy),
                    },
                    ctx,
                );
            }
            Some(Err(RuntimeError::DiskChanged { .. })) if task.is_cancelled() => {
                self.end_cancelled();
            }
            Some(Err(e @ RuntimeError::DiskChanged { .. })) => {
                self.ask_disc_after(&request, &UiError::Runtime(e));
            }
            Some(Err(e)) => {
                let why = crate::launch_prepare::preparation_failure(
                    &self.dirs,
                    &self.config,
                    &input.core_id,
                    &input.identity.save_name,
                    &input.spec,
                    &e,
                );
                self.fail_preparation(&request.title, &why);
            }
            None => self.fail_preparation(&request.title, &text::PREPARE_STOPPED.into()),
        }
    }

    fn fail_preparation(&mut self, title: &str, why: &Message) {
        let message = self.for_user(&Message::new(|l| text::game_failed(l, title, why.shown(l))));
        tracing::error!("cannot launch: {}", message.log());
        self.abort_preparation(message);
    }

    pub(super) fn abort_preparation(&mut self, message: Message) {
        self.cores.set_in_use(None);
        self.abort_launch(message);
        // After a game that was to start again.
        self.reload_games();
    }

    /// Back to the grid: not an error.
    fn end_cancelled(&mut self) {
        self.end_cancelled_with(text::PREPARE_CANCELLED);
    }

    fn end_cancelled_with(&mut self, status: Tr) {
        self.preparation = None;
        if let Some(m) = self.cores.manager() {
            cores_ui::release(m);
        }
        self.cores.set_in_use(None);
        tracing::info!("game preparation canceled");
        self.reload_games();
        self.set_status(status, Level::Info);
        self.focus = Some(Focus::Grid);
    }

    /// Window closed during an extraction: cancelled, and the process waits for it to remove what it wrote.
    pub(crate) fn finish_preparation_before_exit(&mut self) {
        self.to_list = None;
        self.past_gates = None;
        let ended = match self.preparation.take().map(|p| p.stage) {
            Some(Stage::Extracting { mut task, .. }) => {
                task.cancel();
                task.wait_end(EXIT_WAIT)
            }
            Some(Stage::ExtractingDisc { mut task, .. }) => {
                task.cancel();
                task.wait_end(EXIT_WAIT)
            }
            _ => true,
        };
        if !ended {
            tracing::warn!(
                "the window is closed but the extraction is not finished: its files will be deleted later"
            );
        }
    }
}
