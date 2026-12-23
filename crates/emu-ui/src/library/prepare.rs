//! Extraction of a `.7z` before its launch (ADR 0027, design v8.1 §3.1), on the model of the DOS snapshot (`dos`): a
//! task on a worker thread, « Préparation du jeu… » with its progress and « Annuler », then the launch goes on with the
//! extracted game. The archive is listed first, also off the interface thread: the choice of the content and of the
//! BIOS needs to know what it holds.
//!
//! This gate is the last one: BIOS, DOS and custom system dialogs are over, and only `App::build` (which writes the
//! launch witness) follows.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use egui::{Event, Key, Label, ProgressBar, RichText};
use emu_runtime::{PreparedLaunch, RuntimeError};

use super::worker::Task;
use super::{Focus, LaunchArgs, LaunchRequest, Level, LibraryEvent, LibraryUi, notify, text};
use crate::GameContent;
use crate::cores_ui;
use crate::launch_prepare::{
    ContentInput, Plan, PreparedGame, ResolvedLaunch, core_extensions, may_need_preparation,
    needs_plan, plan, throttled,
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
        task: Task<Progress, Result<PreparedLaunch, RuntimeError>>,
        progress: Option<Progress>,
    },
}

/// The one preparation of the library, a window of its own.
pub(super) struct Preparation {
    stage: Stage,
    focus: bool,
    /// Enter and Space are ignored until released: held since the launch, their repetition would press « Annuler ».
    keys_held: bool,
}

fn files_of(content: &GameContent) -> &[PathBuf] {
    match content {
        GameContent::Files(files) => files,
        _ => &[],
    }
}

impl LibraryUi {
    pub(super) fn preparing(&self) -> bool {
        self.preparation.is_some() || self.to_list.is_some()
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
            self.start_listing(next, ctx);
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
                    self.abort_preparation(text::launch_failed(&request.title, &why));
                    return None;
                }
            };
        let run = Arc::clone(&self.preparer.run);
        let task = Task::spawn("prepare", notify(ctx), move |cancel, progress| {
            let mut report = throttled(|p| {
                progress(Progress {
                    done: p.done,
                    total: p.total,
                    entry: p.entry.to_owned(),
                });
            });
            run(input, &mut report, cancel)
        });
        self.start_stage(
            Stage::Extracting {
                request: Box::new(request),
                resolved: Box::new(resolved),
                task,
                progress: None,
            },
            ctx,
        );
        None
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

    /// « Préparation du jeu… », and what follows once the task is over.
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
                    self.finish_extraction(result);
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
        if *keys_held {
            let press = [Key::Enter, Key::Space];
            *keys_held = ctx.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, Event::Key { key, .. } if press.contains(key)));
                press.iter().any(|k| i.key_down(*k))
            });
        }
        let (title, progress, cancelling) = match stage {
            Stage::Listing { next, .. } => (next.title(), None, false),
            Stage::Extracting {
                request,
                task,
                progress,
                ..
            } => (
                request.title.as_str(),
                progress.as_ref(),
                task.is_cancelled(),
            ),
        };
        let focus = std::mem::take(focus);
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        egui::Modal::new(egui::Id::unique("library-prepare")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.heading(text::PREPARE_TITLE);
            ui.label(text::prepare_body(title));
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
    fn finish_extraction(&mut self, result: Option<Result<PreparedLaunch, RuntimeError>>) {
        let Some(Preparation {
            stage:
                Stage::Extracting {
                    request,
                    resolved,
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
            Some(Err(e)) => {
                let why = crate::ui::text::preparation_error(&e);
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
