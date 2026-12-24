//! Extraction of a `.7z` before its launch (ADR 0027, design v8.1 §3.1), on the model of the DOS snapshot (`dos`): a
//! task on a worker thread, « Préparation du jeu… » with its progress and « Annuler », then the launch goes on with the
//! extracted game. The archive is listed first, also off the interface thread: the choice of the content and of the
//! BIOS needs to know what it holds.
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
use emu_runtime::{ContentSpec, PreparedLaunch, RuntimeError, UnprotectedCopy};

use super::worker::Task;
use super::{Focus, LaunchArgs, LaunchRequest, Level, LibraryEvent, LibraryUi, notify, text};
use crate::GameContent;
use crate::content::{has_7z_ext, playlist_lists_7z};
use crate::cores_ui;
use crate::launch_prepare::{
    ContentInput, Plan, PrepareInput, PreparedGame, ResolvedLaunch, core_extensions,
    may_need_preparation, needs_plan, plan, throttled,
};
use crate::sevenz_names;

/// Longest wait for a cancelled extraction when the window closes; what it leaves is then swept after 24 h.
const EXIT_WAIT: Duration = Duration::from_secs(15);

/// What waits for the list of an archive.
pub(super) enum Next {
    /// The core is not chosen yet.
    Decide(Box<LaunchArgs>),
    /// The core is marked in use.
    Prepare(Box<LaunchRequest>),
}

impl Next {
    fn title(&self) -> &str {
        match self {
            Next::Decide(args) => &args.title,
            Next::Prepare(request) => &request.title,
        }
    }

    fn files(&self) -> &[PathBuf] {
        match self {
            Next::Decide(args) => files_of(&args.content),
            Next::Prepare(request) => files_of(&request.content),
        }
    }
}

struct Progress {
    done: u64,
    total: u64,
    entry: String,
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
}

/// The one preparation of the library, a window of its own.
pub(super) struct Preparation {
    stage: Stage,
    focus: bool,
    /// Enter and Space are ignored until released: held since the launch, their repetition would press a button.
    keys_held: bool,
}

/// Removes the presses of Enter and Space as long as one of them is still down since the window opened.
fn swallow_held_keys(ctx: &egui::Context, keys_held: &mut bool) {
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

    /// `true`: the launch of `args` waits for its archive to be listed, then comes back through `launch_listed`.
    pub(super) fn list_before_launch(&mut self, args: &LaunchArgs) -> bool {
        if sevenz_names::to_list(files_of(&args.content)).is_empty() {
            return false;
        }
        self.to_list = Some(Next::Decide(Box::new(args.clone())));
        true
    }

    /// Whether starting `request` again needs this gate (the extracted game went away with the core).
    pub(super) fn must_prepare_again(&self, request: &LaunchRequest) -> bool {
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
                self.start_listing(next, ctx);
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
    fn with_input<T>(
        &self,
        request: &LaunchRequest,
        f: impl FnOnce(&ContentInput<'_>, Vec<String>) -> T,
    ) -> T {
        let info = self.cores.manager().and_then(|m| m.info(&request.core));
        f(
            &ContentInput {
                core: &request.core_path,
                content: &request.content,
                spec: request.spec.as_ref(),
                launch: None,
                dirs: &self.dirs,
                config: &self.config,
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
        if !may_need_preparation(&request.content) {
            return Some(request);
        }
        if self.preparation.is_some() {
            // The core in use is the one of the game being prepared: it is not released.
            self.set_status(text::PREPARE_BUSY.to_owned(), Level::Warn);
            return None;
        }
        // Whoever extracts it: without the extensions of the core, it is `App::build`.
        if self.tidy.busy() && plays_7z(&request.content) {
            self.refuse_during_tidy(&request.title);
            return None;
        }
        if !sevenz_names::to_list(files_of(&request.content)).is_empty() {
            self.start_listing(Next::Prepare(Box::new(request)), ctx);
            return None;
        }
        let Plan { input, resolved } =
            match self.with_input(&request, |input, ext| plan(&self.preparer, input, ext)) {
                Ok(Some(plan)) => plan,
                Ok(None) => return Some(request),
                Err(e) => {
                    let why = crate::ui::text::launch_error(&e);
                    let message = self.for_user(&text::launch_failed(&request.title, &why));
                    self.abort_preparation(message);
                    return None;
                }
            };
        self.start_extraction(Box::new(request), Box::new(resolved), Box::new(input), ctx);
        None
    }

    /// The archive may be the next one to move (ADR 0027 « Rangement »).
    fn refuse_during_tidy(&mut self, title: &str) {
        let message = self.for_user(&text::game_failed(title, text::PREPARE_DURING_TIDY));
        tracing::info!("{message}");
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
            let mut report = throttled(|p| {
                progress(Progress {
                    done: p.done,
                    total: p.total,
                    entry: p.entry.to_owned(),
                });
            });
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

    fn start_listing(&mut self, next: Next, ctx: &egui::Context) {
        let files = sevenz_names::to_list(next.files());
        let task = Task::spawn("list-7z", notify(ctx), move |cancel, _| {
            for file in &files {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                sevenz_names::extensions(file);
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
        let scanning = self.scan.is_some();
        let Some(Preparation {
            stage,
            focus,
            keys_held,
        }) = &mut self.preparation
        else {
            return false;
        };
        swallow_held_keys(ctx, keys_held);
        let (body, progress, cancelling) = match stage {
            Stage::Listing { next, .. } => (text::prepare_body(next.title()), None, false),
            Stage::Extracting {
                request,
                input,
                task,
                progress,
                ..
            } => (
                if matches!(input.spec, ContentSpec::ZipCopy { .. }) {
                    text::prepare_dos_body(&request.title)
                } else {
                    text::prepare_body(&request.title)
                },
                progress.as_ref(),
                task.is_cancelled(),
            ),
            Stage::Unprotected { .. } => return false,
        };
        let focus = std::mem::take(focus);
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        egui::Modal::new(egui::Id::unique("library-prepare")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.heading(text::PREPARE_TITLE);
            ui.label(body);
            match progress.filter(|p| p.total > 0 && !cancelling) {
                #[allow(clippy::cast_precision_loss)] // display only
                Some(p) => {
                    ui.add(
                        ProgressBar::new(p.done as f32 / p.total as f32)
                            .text(cores_ui::text::progress(p.done, Some(p.total))),
                    );
                    let entry = crate::ui::text::sanitize_core_line(&p.entry);
                    ui.add(Label::new(RichText::new(entry).small().weak()).truncate());
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if cancelling {
                            text::PREPARE_CANCELLING
                        } else if scanning {
                            text::PREPARE_WAITS_SCAN
                        } else {
                            text::PREPARE_READING
                        });
                    });
                }
            }
            let c = ui.button(text::LAUNCH_CANCEL);
            if focus {
                c.request_focus();
            }
            cancel |= c.clicked();
            ui.label(RichText::new(text::PREPARE_NOTE).small().weak());
        });
        cancel
    }

    /// `Some(true)`: « Jouer quand même ». `Some(false)`: « Annuler » (button or Échap), which has the focus.
    fn draw_unprotected(&mut self, ctx: &egui::Context) -> Option<bool> {
        let Some(Preparation {
            stage:
                Stage::Unprotected {
                    request,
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
            ui.heading(text::UNPROTECTED_TITLE);
            ui.label(text::unprotected_body(&request.title));
            if *saved_disks {
                ui.label(text::UNPROTECTED_SAVED_KEPT);
            }
            ui.label(text::UNPROTECTED_NO_STATES);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(text::UNPROTECTED_ANYWAY).clicked() {
                    answer = Some(true);
                }
                let c = ui.button(text::LAUNCH_CANCEL);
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
            // Nothing is written by a listing, which cannot be interrupted: it ends alone.
            Some(_) => self.end_cancelled(),
            None => {}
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
            None => self.fail_preparation(&request.title, text::PREPARE_STOPPED),
        }
    }

    fn fail_preparation(&mut self, title: &str, why: &str) {
        let message = self.for_user(&text::game_failed(title, why));
        tracing::error!("lancement impossible : {message}");
        self.abort_preparation(message);
    }

    fn abort_preparation(&mut self, message: String) {
        self.cores.set_in_use(None);
        self.abort_launch(message);
        // After a game that was to start again.
        self.reload_games();
    }

    /// Back to the grid: not an error.
    fn end_cancelled(&mut self) {
        self.preparation = None;
        if let Some(m) = self.cores.manager() {
            cores_ui::release(m);
        }
        self.cores.set_in_use(None);
        tracing::info!("préparation du jeu annulée");
        self.reload_games();
        self.set_status(text::PREPARE_CANCELLED.to_owned(), Level::Info);
        self.focus = Some(Focus::Grid);
    }

    /// Window closed during an extraction: cancelled, and the process waits for it to remove what it wrote.
    pub(crate) fn finish_preparation_before_exit(&mut self) {
        self.to_list = None;
        self.past_gates = None;
        if let Some(Preparation {
            stage: Stage::Extracting { mut task, .. },
            ..
        }) = self.preparation.take()
        {
            task.cancel();
            if !task.wait_end(EXIT_WAIT) {
                tracing::warn!("{}", text::PREPARE_EXIT_UNFINISHED);
            }
        }
    }
}
