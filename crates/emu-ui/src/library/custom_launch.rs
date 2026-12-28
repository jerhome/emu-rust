//! Launch of a game of a custom system (ADR 0025 §5 to §7, design 8.0 §1): hardware rendering refused, the
//! unverified content of a core accepted once, then, at the first launch of each game, the « non testé » warning
//! and the dry run in a child process. Every step is a dialog polled once per frame; the dry run runs in a job,
//! so the interface never waits for it, and abandoning the wait (or closing the window) kills the child.
//!
//! The gate sits on the launch events of the library (`gate_custom_launches`), after every other check: a launch
//! that comes back from a BIOS dialog goes through it too. Official systems pass untouched.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use egui::{Key, ProgressBar, RichText, ScrollArea};
use emu_assets::cores::{CoreId, CoreInfo, CorePreferences};
use emu_assets::jobs::{Job, JobEvent};
use emu_library::{Catalog, CustomSystemDraft, SystemInfo, TidyOptions, open_switch, write_custom};
use emu_runtime::{
    ContentSpec, DryRunRequest, LibretroError, MediaRules, MediaSet, MultiDisc, RuntimeError,
    prepare_media_for_try,
};

use super::arcade::CoreOffer;
use super::custom_systems::switch_refusal;
use super::{
    Dialog, Focus, LaunchArgs, LaunchRequest, Level, LibraryEvent, LibraryUi, arcade_text,
    disc_text, notify, text,
};
use crate::content::{
    DiscChange, LaunchPlan, content_spec, disc_change, has_7z_ext, has_zip_ext, playlist_files,
    plays_a_copy, spec_naming_the_game,
};
use crate::cores_ui::{self, CustomLaunchState, CustomStep, custom_launch_steps};
use crate::crash_guard::CrashNotice;
use crate::custom::machine_of;
use crate::dry_run::{
    DRY_RUN_FRAMES, DRY_RUN_TIMEOUT, DryRunCommand, DryRunDir, DryRunVerdict, GameCopyError,
    MAX_DISKS_COPY_BYTES, run_dry_run_until,
};
use crate::dry_run_log::{DryRunKey, DryRunLog, core_sha256};
use crate::lang::{self, Message, Tr};
use crate::launch_firmware::{GameFacts, is_added_disc_machine, launch_variables};
use crate::launch_prepare::{added_disk_names, content_plan};
use crate::ui::tabs::CoresTab;
use crate::ui::text::runtime_detail;
use crate::{FirstDisk, GameContent, UiError};

/// What a dry run came to.
#[derive(Debug)]
pub(super) enum Tried {
    Verdict(DryRunVerdict),
    /// The game was not tried (the reason is shown); the launch goes on after the warning.
    NotTried(Tr),
}

pub(super) struct TryTask {
    request: LaunchRequest,
    /// The try and the SHA-256 of the core it was made with (hashed on the job thread, empty when unreadable).
    job: Job<(Tried, String)>,
    key: DryRunKey,
    focus: bool,
}

/// State of the custom launches of the library.
#[derive(Default)]
pub(super) struct State {
    task: Option<TryTask>,
    /// `(core, title)` of the launches the user or the dry run cleared: not gated a second time.
    pub(super) cleared: Vec<(String, String)>,
    /// SHA-256 of cores already hashed, by (path, size, modification time): a core is hashed once, not at every launch.
    sha_cache: HashMap<(PathBuf, u64, SystemTime), String>,
    /// The dry-run child: this executable unless a test gives its own (`test_support`).
    pub(super) command: Option<DryRunCommand>,
}

impl State {
    /// SHA-256 of the core file (`None` when unreadable), from the cache while the file has not changed.
    fn core_sha256(&mut self, path: &Path) -> Option<String> {
        let meta = std::fs::metadata(path).ok()?;
        let key = (path.to_owned(), meta.len(), meta.modified().ok()?);
        if let Some(sha) = self.sha_cache.get(&key) {
            return Some(sha.clone());
        }
        let sha = core_sha256(path)?;
        self.sha_cache.insert(key, sha.clone());
        Some(sha)
    }
}

/// The button pressed in a dialog of [`CustomDialog`]: the first one, the second one, or « Annuler ».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    Primary,
    Secondary,
    Cancel,
}

/// A dialog of the launch of a custom system.
pub(super) enum CustomDialog {
    /// A machine with CDs whose core finds none of its BIOS `files`: the launch anyway, or that and no more warning.
    NoBios {
        request: LaunchRequest,
        files: Vec<String>,
    },
    /// Another core suits an arcade game better, or the one asked for is not installed: installed or added to the machine
    /// (`offer`), or the launch with the `other` one, of this name.
    ArcadeCore {
        args: Box<LaunchArgs>,
        core: CoreId,
        offer: CoreOffer,
        other: Option<(CoreId, String)>,
        text: Message,
    },
    /// Files of an arcade game are missing: the launch anyway.
    ArcadeFiles {
        request: LaunchRequest,
        text: Message,
    },
    /// « Contenu non vérifié » (the core is not in `cores.toml`).
    Accept { request: LaunchRequest },
    /// Which disc to start, or which disk for a computer added by the user (its content is not planned yet). `names`: of
    /// their files, in order. `refused`: `None` when the core changes no disc during the game; else why it did not take
    /// them all, every other question being already answered.
    Disc {
        request: LaunchRequest,
        names: Vec<String>,
        refused: Option<Message>,
    },
    /// « Système non testé »: `tried` is the key of the dry run, or why the game cannot be tried.
    Untested {
        request: LaunchRequest,
        tried: Result<DryRunKey, Tr>,
    },
    /// The dry run failed: another core (default) or the launch anyway.
    Failed {
        request: LaunchRequest,
        reason: Message,
    },
    /// The previous run stopped during a launch.
    Crash { text: Message, untested: bool },
}

/// The custom system of a library key (libretro name, else id); `None` for an official one.
fn custom_system(key: &str) -> Option<&'static SystemInfo> {
    emu_library::systems()
        .iter()
        .find(|s| s.core_key() == key)
        .filter(|s| s.is_custom())
}

/// The discs of a game given to the core as a set, in order; empty for any other content.
fn discs(request: &LaunchRequest) -> &[PathBuf] {
    match &request.spec {
        Some(ContentSpec::Media { set, .. }) => &set.images,
        _ => &[],
    }
}

fn disc_names(request: &LaunchRequest) -> Vec<String> {
    let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into();
    discs(request).iter().map(name).collect()
}

/// A machine whose game is one file read by the core: neither CDs, nor arcade, nor a computer.
fn is_cartridge_machine(system: &SystemInfo) -> bool {
    !system.disc && !system.is_arcade() && !system.is_added_computer()
}

fn needs_vfs(prefs: &CorePreferences, core: &CoreId, system: &SystemInfo) -> bool {
    machine_of(prefs, core, Some(system)).is_some_and(|m| m.vfs)
}

/// The machines of [`try_in_place`].
fn is_tried_in_place(system: &SystemInfo) -> bool {
    system.is_arcade() || is_added_disc_machine(system)
}

/// The folder of one try, removed with the value.
fn try_folder(cache: &Path) -> Option<DryRunDir> {
    DryRunDir::create(cache)
        .inspect_err(|e| tracing::warn!("dry run folder not created: {e}"))
        .ok()
}

/// The dry run of one game in a folder of its own: the game is copied there (the original is never given to the
/// child), the core writes only there, and the folder goes away when the child is over. Runs on a job thread.
pub(super) fn try_game(
    command: &DryRunCommand,
    cache: &Path,
    system_dir: &Path,
    core: &Path,
    game: TryFile,
    cancelled: &dyn Fn() -> bool,
) -> Tried {
    let Some(dir) = try_folder(cache) else {
        return Tried::NotTried(text::NOT_TRIED_FAILED);
    };
    let copy = match dir.copy_game(&game.file) {
        Ok(copy) => copy,
        Err(GameCopyError::TooBig(_)) => return Tried::NotTried(text::NOT_TRIED_TOO_BIG),
        Err(e) => {
            tracing::warn!("cannot copy the game for the dry run: {e:?}");
            return Tried::NotTried(text::NOT_TRIED_FAILED);
        }
    };
    let request = DryRunRequest {
        core: core.to_owned(),
        content: Some(copy),
        system_dir: system_dir.to_owned(),
        scratch_dir: dir.path().to_owned(),
        copy_dir: Some(dir.copy_dir()),
        options: game.options,
        provide_vfs: false,
        frames: DRY_RUN_FRAMES,
    };
    Tried::Verdict(run_dry_run_until(
        command,
        &request,
        DRY_RUN_TIMEOUT,
        cancelled,
    ))
}

/// A game of one file to try: the file of the player and the options of its launch.
pub(super) struct TryFile {
    pub file: PathBuf,
    pub options: Vec<(String, String)>,
    /// For a game read where it is ([`AddedMachine::vfs`]).
    pub provide_vfs: bool,
}

/// The dry run of a game read where it is: a copy of the sheet of a CD would leave its tracks behind, one of an arcade
/// archive the BIOS and the parent next to it, and a CD is too large to copy. The core still writes only in the folder of
/// the try. Runs on a job thread.
fn try_in_place(
    command: &DryRunCommand,
    cache: &Path,
    system_dir: &Path,
    core: &Path,
    game: TryFile,
    cancelled: &dyn Fn() -> bool,
) -> Tried {
    let Some(dir) = try_folder(cache) else {
        return Tried::NotTried(text::NOT_TRIED_FAILED);
    };
    let request = DryRunRequest {
        core: core.to_owned(),
        content: Some(game.file),
        system_dir: system_dir.to_owned(),
        scratch_dir: dir.path().to_owned(),
        copy_dir: None,
        options: game.options,
        provide_vfs: game.provide_vfs,
        frames: DRY_RUN_FRAMES,
    };
    Tried::Verdict(run_dry_run_until(
        command,
        &request,
        DRY_RUN_TIMEOUT,
        cancelled,
    ))
}

/// The disks of a computer added by the user, as its launch would prepare them.
struct TryDisks {
    set: MediaSet,
    rules: MediaRules,
    extensions: Vec<String>,
    /// Of the launch.
    options: Vec<(String, String)>,
}

impl TryDisks {
    /// What there is to copy, the archives by what they say they hold; `None`: something cannot be read.
    fn bytes(&self) -> Option<u64> {
        let files = match &self.set.playlist {
            Some(playlist) => playlist_files(playlist)?,
            None => self.set.images.clone(),
        };
        files.iter().try_fold(0u64, |total, file| {
            let bytes = if has_zip_ext(file) || has_7z_ext(file) {
                let entries = emu_library::archive::list_entries(file).ok()?;
                let sizes = entries.iter().map(|e| e.size);
                sizes.fold(0u64, u64::saturating_add)
            } else {
                std::fs::metadata(file).ok()?.len()
            };
            Some(total.saturating_add(bytes))
        })
    }
}

/// Calls `work` with a flag raised as soon as `cancelled` is true.
fn with_stop_flag<T>(
    cancelled: &(dyn Fn() -> bool + Sync),
    work: impl FnOnce(&AtomicBool) -> T,
) -> T {
    /// The watcher ends even if `work` panics.
    struct Over<'a>(&'a AtomicBool);
    impl Drop for Over<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let (stop, over) = (AtomicBool::new(cancelled()), AtomicBool::new(false));
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                if cancelled() {
                    stop.store(true, Ordering::Relaxed);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        });
        let _over = Over(&over);
        work(&stop)
    })
}

/// The dry run of a computer added by the user: all its disks are prepared in the folder of the try, by the rules of its
/// launch. A playlist copied alone would lead the core to the files of the player. Runs on a job thread.
fn try_disks(
    command: &DryRunCommand,
    cache: &Path,
    system_dir: &Path,
    core: &Path,
    game: &TryDisks,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Tried {
    match game.bytes() {
        Some(bytes) if bytes <= MAX_DISKS_COPY_BYTES => {}
        Some(_) => return Tried::NotTried(text::NOT_TRIED_TOO_BIG),
        None => return Tried::NotTried(text::NOT_TRIED_FAILED),
    }
    let Some(dir) = try_folder(cache) else {
        return Tried::NotTried(text::NOT_TRIED_FAILED);
    };
    let copies = dir.path().join("disks");
    let gate = super::decode_gate();
    let prepared = with_stop_flag(cancelled, |stop| {
        let (set, rules, extensions) = (&game.set, &game.rules, &game.extensions);
        prepare_media_for_try(set, rules, extensions, &copies, &gate, stop)
    });
    // Kept until the child is over.
    let media = match prepared {
        Ok(media) => media,
        Err(e) if e.is_cancelled() => return Tried::Verdict(DryRunVerdict::Cancelled),
        Err(e) => {
            tracing::warn!("disks not ready for the dry run: {}", runtime_detail(&e));
            return Tried::NotTried(text::NOT_TRIED_FAILED);
        }
    };
    let request = DryRunRequest {
        core: core.to_owned(),
        content: Some(media.content.clone()),
        system_dir: system_dir.to_owned(),
        scratch_dir: dir.path().to_owned(),
        copy_dir: Some(dir.copy_dir()),
        options: game.options.clone(),
        provide_vfs: false,
        frames: DRY_RUN_FRAMES,
    };
    Tried::Verdict(run_dry_run_until(
        command,
        &request,
        DRY_RUN_TIMEOUT,
        cancelled,
    ))
}

/// Key of the dry run of `request` (its `core_sha256` empty: the try fills it in, off the interface thread), or why the
/// game cannot be tried (an archive may need extracting, except that of an arcade game; several files or a folder are not
/// one file to copy). A CD is known by the file of the library, its archive if it has one, and several CDs by the first.
/// So are the disks of a computer, which are all prepared for the try.
fn try_key(request: &LaunchRequest, system: &SystemInfo) -> Result<DryRunKey, Tr> {
    let whole = system.disc || system.is_added_computer();
    let game = match &request.content {
        GameContent::Files(files) if files.len() == 1 => &files[0],
        GameContent::Files(files) if whole && !files.is_empty() => &files[0],
        GameContent::NoGame => return Err(text::NOT_TRIED_NO_GAME),
        _ => return Err(text::NOT_TRIED_SEVERAL_FILES),
    };
    let archive = game
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip") || e.eq_ignore_ascii_case("7z"));
    if archive && !whole && !system.is_arcade() {
        return Err(text::NOT_TRIED_ARCHIVE);
    }
    let game = game.to_str().ok_or(text::NOT_TRIED_FAILED)?;
    Ok(DryRunKey {
        system: system.id.clone(),
        core: request.core.to_string(),
        core_sha256: String::new(),
        game: game.to_owned(),
    })
}

impl LibraryUi {
    /// Launch events of custom systems go through the steps first; the others pass as they are.
    pub(super) fn gate_custom_launches(&mut self) {
        let events = std::mem::take(&mut self.events);
        for event in events {
            match event {
                LibraryEvent::Launch(request) => {
                    if let Some(request) = self.custom_gate(*request) {
                        self.events.push(LibraryEvent::Launch(Box::new(request)));
                    }
                }
                other => self.events.push(other),
            }
        }
        // A cleared launch is filtered in this very pass; one that did not reach the gate must not clear another
        // game of the same title later.
        self.custom.cleared.clear();
    }

    /// The BIOS files to announce for a game of `system`, a machine with CDs added by the user, played with `core`.
    pub(super) fn missing_disc_bios(
        &self,
        core: &CoreId,
        system: &SystemInfo,
    ) -> Option<Vec<String>> {
        let info = self.cores.manager()?.info(core)?;
        // As last read from the disk: the catalog in use may wait for the end of a scan to follow.
        let read = self.custom_systems.view.as_ref();
        let ignored = read
            .and_then(|view| view.load.catalog.custom(&system.id))
            .or_else(|| emu_library::catalog().custom(&system.id))
            .map_or(&[][..], |c| c.ignored_firmware.as_slice());
        cores_ui::missing_disc_bios(&info, system.libretro_name(), ignored, &self.dirs.system)
    }

    /// `Some` when the launch can go on; `None` when a dialog or the dry run took over (or the launch ended).
    fn custom_gate(&mut self, request: LaunchRequest) -> Option<LaunchRequest> {
        let Some(system) = request.system.as_deref().and_then(custom_system) else {
            return Some(request);
        };
        let who = (request.core.to_string(), request.title.clone());
        if let Some(i) = self.custom.cleared.iter().position(|c| *c == who) {
            self.custom.cleared.remove(i);
            return Some(request);
        }
        if self.custom.task.is_some() {
            self.abort_launch(text::CUSTOM_BUSY);
            return None;
        }
        let request = self.list_disks_first(request)?;
        let info = self.cores.manager().and_then(|m| m.info(&request.core));
        if let Some(check) = cores_ui::hardware_check(info.as_ref(), &request.core) {
            let message = check
                .blocking_message()
                .unwrap_or_else(|| text::LAUNCH_FAILED_TITLE.into());
            self.abort_launch(message);
            return None;
        }
        let prefs = cores_ui::preferences(&self.config.cores);
        let custom = &self.config.custom_systems;
        let engine =
            is_cartridge_machine(system) && info.as_ref().is_some_and(CoreInfo::is_game_engine);
        let tried = if engine {
            // A copy of its file alone would not start.
            Err(crate::ui::text::ENGINE_IN_PLACE)
        } else if needs_vfs(&prefs, &request.core, system) && !is_tried_in_place(system) {
            // The VFS of a dry run is not limited to the copy: the core could write on the other disks of the player.
            Err(text::NOT_TRIED_FAILED)
        } else {
            try_key(&request, system)
        };
        let works_for_me = custom
            .works_for_me
            .contains(&format!("{}@{}", request.core, system.id));
        let state = CustomLaunchState {
            content_accepted: prefs.is_examined(&request.core)
                || custom.content_accepted.contains(request.core.as_str()),
            works_for_me,
            dry_run_passed: !works_for_me && self.dry_run_passed(&request, &tried),
        };
        // Before the warning, which is about what is going to be tried. A disc already chosen is alone in its set.
        let names = if system.is_added_computer() {
            match self.with_input(&request, |input, _| content_plan(input)) {
                Ok(LaunchPlan::AskDisk(names)) => names,
                Ok(LaunchPlan::Ready { .. }) => Vec::new(),
                Err(e) => {
                    let why = crate::ui::text::launch_error(&e);
                    let message = self.for_user(&Message::new(|l| {
                        text::launch_failed(l, &request.title, why.shown(l))
                    }));
                    tracing::warn!("{}", message.log());
                    self.abort_launch(message);
                    return None;
                }
            }
        } else if is_added_disc_machine(system)
            && disc_change(&prefs, &request.core, info.as_ref()) == DiscChange::AskAtLaunch
        {
            disc_names(&request)
        } else {
            Vec::new()
        };
        if state.content_accepted && names.len() > 1 {
            self.open_dialog(Dialog::Custom(CustomDialog::Disc {
                request,
                names,
                refused: None,
            }));
            return None;
        }
        for step in custom_launch_steps(system, &request.core, &state) {
            match step {
                CustomStep::AcceptContent => {
                    self.open_dialog(Dialog::Custom(CustomDialog::Accept { request }));
                    return None;
                }
                CustomStep::UntestedWarning => {
                    self.open_dialog(Dialog::Custom(CustomDialog::Untested { request, tried }));
                    return None;
                }
                // Made by « Essayer puis lancer » of the warning.
                CustomStep::DryRun => {}
                CustomStep::Launch => return Some(request),
            }
        }
        Some(request)
    }

    /// Whether the game already passed with this very core file. The core is hashed (once, see [`State`]) only
    /// when a pass of this game and core is remembered; otherwise the hash is made by the try itself.
    fn dry_run_passed(&mut self, request: &LaunchRequest, tried: &Result<DryRunKey, Tr>) -> bool {
        let Ok(key) = tried else {
            return false;
        };
        let log = DryRunLog::load(&self.dirs.cache_dir());
        if !log.knows(key) {
            return false;
        }
        let Some(sha) = self.custom.core_sha256(&request.core_path) else {
            return false;
        };
        log.passed(&DryRunKey {
            core_sha256: sha,
            ..key.clone()
        })
    }

    /// The launch of `request` goes on, without the gate asking again.
    fn clear_and_launch(&mut self, request: LaunchRequest) {
        self.custom
            .cleared
            .push((request.core.to_string(), request.title.clone()));
        self.events.push(LibraryEvent::Launch(Box::new(request)));
    }

    fn start_try(&mut self, request: LaunchRequest, key: DryRunKey, ctx: &egui::Context) {
        let cache = self.dirs.cache_dir();
        let system_dir = self.dirs.system.clone();
        let core = request.core_path.clone();
        let command = self.custom.command.clone();
        let in_place = self.try_where_it_is(&request);
        let disks = self.disks_to_try(&request);
        let game = PathBuf::from(&key.game);
        let copied = ContentSpec::File(game.clone());
        let game = TryFile {
            file: game,
            options: self.options_to_try(&request, &copied, true),
            provide_vfs: false,
        };
        let computer = request.system.as_deref().and_then(custom_system);
        let computer = computer.is_some_and(SystemInfo::is_added_computer);
        let job = Job::spawn("dry-run", notify(ctx), move |_, cancel| {
            let Some(sha) = core_sha256(&core) else {
                return (Tried::NotTried(text::NOT_TRIED_FAILED), String::new());
            };
            let command = match command {
                Some(command) => Ok(command),
                None => DryRunCommand::current_exe(),
            };
            let tried = match command {
                Ok(command) => {
                    let cancelled = || cancel.is_cancelled();
                    match (in_place, disks) {
                        (Some(game), _) => {
                            try_in_place(&command, &cache, &system_dir, &core, game, &cancelled)
                        }
                        (None, Some(disks)) => {
                            try_disks(&command, &cache, &system_dir, &core, &disks, &cancelled)
                        }
                        // One file alone may lead the core to those of the player (a playlist).
                        (None, None) if computer => Tried::NotTried(text::NOT_TRIED_FAILED),
                        (None, None) => {
                            try_game(&command, &cache, &system_dir, &core, game, &cancelled)
                        }
                    }
                }
                Err(e) => Tried::Verdict(DryRunVerdict::SpawnFailed(e.to_string())),
            };
            (tried, sha)
        });
        self.custom.task = Some(TryTask {
            request,
            job,
            key,
            focus: true,
        });
    }

    /// The disks to prepare for the try of a game of an added computer; `None` for the others, or when they cannot be
    /// used.
    fn disks_to_try(&self, request: &LaunchRequest) -> Option<TryDisks> {
        custom_system(request.system.as_deref()?).filter(|s| s.is_added_computer())?;
        let (spec, extensions) = self.with_input(request, |input, extensions| {
            let Ok(LaunchPlan::Ready { spec, .. }) = content_plan(input) else {
                return None;
            };
            Some((*spec, extensions))
        })?;
        let options = self.options_to_try(request, &spec, plays_a_copy(&spec, false));
        let ContentSpec::Media { set, rules } = spec else {
            return None;
        };
        Some(TryDisks {
            set,
            rules,
            extensions,
            options,
        })
    }

    /// The options of the launch of `request`, for its try.
    fn options_to_try(
        &self,
        request: &LaunchRequest,
        spec: &ContentSpec,
        on_copy: bool,
    ) -> Vec<(String, String)> {
        let naming = spec_naming_the_game(request.system.as_deref(), Some(spec), &request.content);
        let mut game =
            self.unregistered_game_options(&request.core, naming.as_ref().unwrap_or(spec));
        let facts = GameFacts {
            database: request.system.as_deref(),
            region: request.region,
            on_copy,
            guessed: false,
        };
        let launch = launch_variables(
            request.core.as_str(),
            request.content.first(),
            facts,
            &self.dirs,
            &self.config,
            &cores_ui::preferences(&self.config.cores),
            &mut game,
        );
        launch.options
    }

    /// What to try for a game of the arcade machine or of one with CDs added by the user; `None` for the others, tried on
    /// a copy.
    fn try_where_it_is(&self, request: &LaunchRequest) -> Option<TryFile> {
        let system = custom_system(request.system.as_deref()?).filter(|s| is_tried_in_place(s))?;
        let prefs = cores_ui::preferences(&self.config.cores);
        let spec = request
            .spec
            .clone()
            .unwrap_or_else(|| content_spec(request.core.as_str(), &request.content, &prefs));
        let first = request.content.first()?;
        let file = match &spec {
            ContentSpec::ArchivedDisc { disc, .. } => disc.content(),
            ContentSpec::Media { set, .. } => set.images.first().map_or(first, PathBuf::as_path),
            _ => first,
        };
        Some(TryFile {
            file: file.to_owned(),
            options: self.options_to_try(request, &spec, false),
            provide_vfs: prefs.provides_vfs(&request.core)
                || needs_vfs(&prefs, &request.core, system),
        })
    }

    pub(super) fn custom_trying(&self) -> bool {
        self.custom.task.is_some()
    }

    /// « Essai du jeu » window while the child runs; the result is handled as soon as it arrives.
    pub(super) fn try_dialog(&mut self, ctx: &egui::Context) {
        let l = lang::of(ctx);
        let Some(task) = &mut self.custom.task else {
            return;
        };
        let mut result = None;
        for event in task.job.poll() {
            if let JobEvent::Done(done) = event {
                result = Some(Some(done));
            }
        }
        if result.is_none() && task.job.is_finished() {
            // The worker ended without a result (panic): a failed try.
            result = Some(None);
        }
        if let Some(result) = result {
            if let Some(task) = self.custom.task.take() {
                self.finish_try(task, result);
            }
            return;
        }
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let focus = std::mem::take(&mut task.focus);
        let mut cancel = escape;
        egui::Modal::new(egui::Id::unique("library-custom-try")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.heading(text::CUSTOM_TRY_TITLE.get(l));
            ui.label(text::custom_try_body(l, &task.request.title));
            ui.add(ProgressBar::new(0.0).animate(true));
            let c = ui.button(text::LAUNCH_CANCEL.get(l));
            if focus {
                c.request_focus();
            }
            cancel |= c.clicked();
            ui.label(RichText::new(text::CUSTOM_TRY_NOTE.get(l)).small().weak());
        });
        if cancel {
            task.job.cancel();
        }
    }

    fn finish_try(&mut self, task: TryTask, result: Option<(Tried, String)>) {
        let TryTask {
            mut request,
            mut key,
            ..
        } = task;
        let failed = |request: LaunchRequest, reason: Message| {
            Dialog::Custom(CustomDialog::Failed { request, reason })
        };
        let Some((tried, sha)) = result else {
            let dialog = failed(
                request,
                Message::new(|l| text::custom_failed_crashed(l, None)),
            );
            self.open_dialog(dialog);
            return;
        };
        key.core_sha256 = sha;
        match tried {
            Tried::NotTried(why) => {
                request
                    .warnings
                    .push(Message::new(|l| text::custom_not_tried(l, why)));
                self.clear_and_launch(request);
            }
            Tried::Verdict(DryRunVerdict::Passed(report)) => {
                if !self.capture {
                    // What the core calls its buttons, for the keys screen of the game that follows.
                    if let Err(e) = crate::input_descriptors::save(
                        &self.dirs.cache_dir(),
                        request.core.as_str(),
                        &report.descriptors,
                    ) {
                        tracing::warn!("button names not kept: {e}");
                    }
                    let mut log = DryRunLog::load(&self.dirs.cache_dir());
                    if let Err(e) = log.record(key, super::now_unix().try_into().unwrap_or(0)) {
                        tracing::warn!("dry run not remembered: {e}");
                    }
                }
                self.clear_and_launch(request);
            }
            Tried::Verdict(DryRunVerdict::HardwareRender(_)) => {
                let core = request.core.as_str();
                self.abort_launch(Message::new(|l| cores_ui::text::hardware_render(l, core)));
            }
            Tried::Verdict(DryRunVerdict::Crashed { code }) => {
                let dialog = failed(
                    request,
                    Message::new(|l| text::custom_failed_crashed(l, code)),
                );
                self.open_dialog(dialog);
            }
            Tried::Verdict(DryRunVerdict::TimedOut) => {
                let dialog = failed(request, text::CUSTOM_FAILED_TIMEOUT.into());
                self.open_dialog(dialog);
            }
            Tried::Verdict(DryRunVerdict::LoadFailed(message)) => {
                let message = self.for_user(&Message::same(message));
                let reason = Message::new(|l| text::custom_failed_load(l, message.shown(l)));
                let dialog = failed(request, reason);
                self.open_dialog(dialog);
            }
            Tried::Verdict(DryRunVerdict::Cancelled) => {
                if let Some(m) = self.cores.manager() {
                    cores_ui::release(m);
                }
                self.set_status(text::CUSTOM_TRY_CANCELLED, Level::Info);
                self.focus = Some(Focus::Grid);
            }
            // The child could not even start, or the verdict is one this version does not know: the warning was
            // given, the game is not tried.
            Tried::Verdict(other) => {
                tracing::warn!("dry run without a result: {other:?}");
                request.warnings.push(Message::new(|l| {
                    text::custom_not_tried(l, text::NOT_TRIED_FAILED)
                }));
                self.clear_and_launch(request);
            }
        }
    }

    /// « Quel disque lancer ? »: one button for each disc, the first one with the focus.
    fn disc_dialog(&mut self, ctx: &egui::Context) {
        let l = lang::of(ctx);
        let Some(Dialog::Custom(CustomDialog::Disc {
            request,
            names,
            refused,
        })) = &self.dialog
        else {
            return;
        };
        let floppies = request.spec.is_none();
        let (which, no_change) = if floppies {
            (crate::ui::text::WHICH_DISK, crate::ui::text::NO_DISK_CHANGE)
        } else {
            (disc_text::WHICH_DISC, disc_text::NO_DISC_CHANGE)
        };
        let focus = std::mem::take(&mut self.focus_dialog);
        let mut cancel = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut chosen = None;
        egui::Modal::new(egui::Id::unique("library-disc-choice")).show(ctx, |ui| {
            ui.set_max_width(560.0);
            ui.heading(which.get(l));
            ui.label(&request.title);
            ui.label(match refused {
                Some(why) => why.shown(l),
                None => no_change.get(l),
            });
            ui.add_space(8.0);
            ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (i, file) in names.iter().enumerate() {
                    let button = ui.button(if floppies {
                        crate::ui::text::disk_choice(l, i + 1, file)
                    } else {
                        disc_text::disc(l, i + 1, file)
                    });
                    if focus && i == 0 {
                        button.request_focus();
                    }
                    if button.gained_focus() {
                        button.scroll_to_me(None);
                    }
                    if button.clicked() {
                        chosen = Some(i);
                    }
                }
            });
            ui.add_space(8.0);
            cancel |= ui.button(text::LAUNCH_CANCEL.get(l)).clicked();
        });
        if cancel {
            self.resolve_custom(Pick::Cancel, ctx);
        } else if let Some(i) = chosen
            && let Some(Dialog::Custom(CustomDialog::Disc {
                request,
                mut names,
                refused,
            })) = self.dialog.take()
        {
            self.focus = Some(Focus::Grid);
            let name = names.swap_remove(i);
            self.start_with_disc(request, refused.is_some(), i, name);
        }
    }

    /// The launch goes on with the disc `index` alone, or with the disk `index` in the drive. `cleared`: without any other
    /// question.
    fn start_with_disc(
        &mut self,
        mut request: LaunchRequest,
        cleared: bool,
        index: usize,
        name: String,
    ) {
        if let Some(ContentSpec::Media { set, .. }) = &mut request.spec
            && let Some(disc) = set.images.get(index).cloned()
        {
            set.images = vec![disc];
        }
        if request.spec.is_none() {
            let name = Some(name);
            request.first_disk = Some(FirstDisk { index, name });
        }
        if cleared {
            self.clear_and_launch(request);
        } else {
            self.events.push(LibraryEvent::Launch(Box::new(request)));
        }
    }

    /// The launch of `request` failed with `error`. `true`: the core did not take all the discs, and which one to start is
    /// asked for instead of showing the error; the core stays marked in use.
    pub(super) fn ask_disc_after(&mut self, request: &LaunchRequest, error: &UiError) -> bool {
        let UiError::Runtime(error) = error else {
            return false;
        };
        let refused = matches!(
            error,
            RuntimeError::NoDiskControl
                | RuntimeError::InvalidMediaSet(_)
                | RuntimeError::Libretro(
                    LibretroError::DiskControlUnsupported | LibretroError::DiskControlFailed(_)
                )
        );
        let system = request.system.as_deref().and_then(custom_system);
        if system.is_some_and(SystemInfo::is_added_computer) {
            return self.ask_disk_after(request, error);
        }
        let one_after_the_other = matches!(
            &request.spec,
            Some(ContentSpec::Media { rules, .. }) if rules.multi_disc == MultiDisc::DiskControl
        );
        if !refused
            || !one_after_the_other
            || discs(request).len() < 2
            || !system.is_some_and(is_added_disc_machine)
        {
            return false;
        }
        let cause = runtime_detail(error);
        tracing::warn!(
            "\"{}\": {} did not take all the discs ({cause}), one has to be chosen",
            request.title,
            request.core
        );
        let why = self.for_user(&Message::new(|l| disc_text::discs_refused(l, &cause)));
        self.open_dialog(Dialog::Custom(CustomDialog::Disc {
            request: request.clone(),
            names: disc_names(request),
            refused: Some(why),
        }));
        true
    }

    /// [`Self::ask_disc_after`] for an added computer: the core did not take the disks, their playlist or the game. Asked
    /// once, but for a disk that is not the chosen one: the question then has the disks that were found.
    fn ask_disk_after(&mut self, request: &LaunchRequest, error: &RuntimeError) -> bool {
        if let RuntimeError::DiskChanged { names } = error {
            tracing::warn!("\"{}\": {error}", request.title);
            if names.len() < 2 {
                let why = disc_text::DISKS_CHANGED;
                let message = self.for_user(&Message::new(|l| {
                    text::game_failed(l, &request.title, why.get(l))
                }));
                self.abort_preparation(message);
            } else {
                self.open_dialog(Dialog::Custom(CustomDialog::Disc {
                    request: request.clone(),
                    names: names.clone(),
                    refused: Some(disc_text::DISKS_CHANGED.into()),
                }));
            }
            return true;
        }
        let interface = matches!(
            error,
            RuntimeError::NoDiskControl
                | RuntimeError::Libretro(
                    LibretroError::DiskControlUnsupported | LibretroError::DiskControlFailed(_)
                )
        );
        let content = matches!(
            error,
            RuntimeError::PreparedFileRefused { .. }
                | RuntimeError::Libretro(LibretroError::LoadGameFailed { .. })
        );
        if !(interface || content) || request.first_disk.is_some() {
            return false;
        }
        let names = self.with_input(request, |input, _| added_disk_names(input));
        let names = names.unwrap_or_default();
        if names.len() < 2 {
            return false;
        }
        let cause = runtime_detail(error);
        tracing::warn!(
            "\"{}\": {} did not start with all the disks ({cause}), one has to be chosen",
            request.title,
            request.core
        );
        let why = Message::new(|l| {
            let detail = if interface {
                crate::ui::text::disks_refused(l, &cause)
            } else {
                disc_text::cause(l, &cause)
            };
            format!("{} {detail}", disc_text::NOT_STARTED_WITH_ALL_DISKS.get(l))
        });
        let why = self.for_user(&why);
        self.open_dialog(Dialog::Custom(CustomDialog::Disc {
            request: request.clone(),
            names,
            refused: Some(why),
        }));
        true
    }

    /// Dialogs of [`CustomDialog`]. The safe choice has the focus: the try, « Changer de core », « Annuler ».
    pub(super) fn custom_dialog(&mut self, ctx: &egui::Context) {
        let l = lang::of(ctx);
        let Some(Dialog::Custom(dialog)) = &self.dialog else {
            return;
        };
        if matches!(dialog, CustomDialog::Disc { .. }) {
            return self.disc_dialog(ctx);
        }
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let focus = std::mem::take(&mut self.focus_dialog);
        let mut pick = escape.then_some(Pick::Cancel);
        egui::Modal::new(egui::Id::unique("library-custom-dialog")).show(ctx, |ui| {
            ui.set_max_width(560.0);
            let (title, body) = match dialog {
                CustomDialog::NoBios { files, .. } => (
                    text::LAUNCH_FIRMWARE_TITLE.get(l),
                    format!(
                        "{}\n{}\n{}",
                        disc_text::NO_BIOS.get(l),
                        disc_text::accepted_files(l, files),
                        text::FIRMWARE_NOTE.get(l)
                    ),
                ),
                CustomDialog::ArcadeCore { text, .. } => {
                    (arcade_text::OFFER_TITLE.get(l), text.shown(l).to_owned())
                }
                CustomDialog::ArcadeFiles { text, .. } => (
                    arcade_text::INCOMPLETE_TITLE.get(l),
                    text.shown(l).to_owned(),
                ),
                CustomDialog::Disc { .. } => (disc_text::WHICH_DISC.get(l), String::new()),
                CustomDialog::Accept { request } => (
                    text::CUSTOM_ACCEPT_TITLE.get(l),
                    text::custom_accept_body(l, request.core.as_str()),
                ),
                CustomDialog::Untested { request, tried } => {
                    let system = request
                        .system
                        .as_deref()
                        .and_then(custom_system)
                        .map_or_else(String::new, |s| s.name.clone());
                    let mut body = text::custom_untested_body(
                        l,
                        &request.title,
                        &system,
                        request.core.as_str(),
                    );
                    match tried {
                        Ok(_) => {
                            body.push(' ');
                            body.push_str(text::CUSTOM_TRY_NOTE.get(l));
                        }
                        Err(why) if *why == crate::ui::text::ENGINE_IN_PLACE => {
                            body.push(' ');
                            body.push_str(why.get(l));
                        }
                        Err(why) => {
                            body.push(' ');
                            body.push_str(&text::custom_not_tried(l, *why));
                        }
                    }
                    (text::CUSTOM_UNTESTED_TITLE.get(l), body)
                }
                CustomDialog::Failed { reason, .. } => {
                    (text::CUSTOM_FAILED_TITLE.get(l), reason.shown(l).to_owned())
                }
                CustomDialog::Crash { text, .. } => {
                    (text::CRASH_NOTICE_TITLE.get(l), text.shown(l).to_owned())
                }
            };
            ui.heading(title);
            // Selectable: a message can be copied into a report.
            ui.add(egui::Label::new(&body).selectable(true));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let other_core = match dialog {
                    CustomDialog::ArcadeCore { other, .. } => other
                        .as_ref()
                        .map(|(_, name)| arcade_text::launch_with_core(l, name)),
                    _ => None,
                };
                let (primary, secondary, cancel_label) = match dialog {
                    CustomDialog::NoBios { .. } => (
                        Some(text::LAUNCH_ANYWAY.get(l)),
                        Some(disc_text::STOP_WARNING.get(l)),
                        text::LAUNCH_CANCEL.get(l),
                    ),
                    CustomDialog::ArcadeCore { offer, .. } => (
                        Some(if offer.installed {
                            arcade_text::ADD_AND_LAUNCH.get(l)
                        } else {
                            arcade_text::INSTALL_AND_LAUNCH.get(l)
                        }),
                        other_core.as_deref(),
                        text::LAUNCH_CANCEL.get(l),
                    ),
                    CustomDialog::ArcadeFiles { .. } => (
                        Some(text::LAUNCH_ANYWAY.get(l)),
                        None,
                        text::LAUNCH_CANCEL.get(l),
                    ),
                    CustomDialog::Disc { .. } => (None, None, text::LAUNCH_CANCEL.get(l)),
                    CustomDialog::Accept { .. } => (
                        Some(text::CUSTOM_ACCEPT_YES.get(l)),
                        None,
                        text::LAUNCH_CANCEL.get(l),
                    ),
                    CustomDialog::Untested { tried, .. } => (
                        Some(if tried.is_ok() {
                            text::CUSTOM_TRY_AND_LAUNCH.get(l)
                        } else {
                            text::CUSTOM_LAUNCH.get(l)
                        }),
                        Some(text::CUSTOM_WORKS_FOR_ME.get(l)),
                        text::LAUNCH_CANCEL.get(l),
                    ),
                    CustomDialog::Failed { .. } => (
                        Some(text::CUSTOM_CHANGE_CORE.get(l)),
                        Some(text::LAUNCH_ANYWAY.get(l)),
                        text::LAUNCH_CANCEL.get(l),
                    ),
                    CustomDialog::Crash { untested, .. } => (
                        untested.then_some(text::CUSTOM_CHANGE_CORE.get(l)),
                        None,
                        text::OK.get(l),
                    ),
                };
                let first = primary.map(|label| {
                    let r = ui.button(label);
                    if r.clicked() {
                        pick = Some(Pick::Primary);
                    }
                    r
                });
                if let Some(label) = secondary
                    && ui.button(label).clicked()
                {
                    pick = Some(Pick::Secondary);
                }
                let cancel = ui.button(cancel_label);
                if cancel.clicked() {
                    pick = Some(Pick::Cancel);
                }
                if focus {
                    // As in the other BIOS dialog, a launch without a BIOS is never the default.
                    let without = matches!(
                        dialog,
                        CustomDialog::NoBios { .. } | CustomDialog::ArcadeFiles { .. }
                    );
                    first.filter(|_| !without).unwrap_or(cancel).request_focus();
                }
            });
        });
        if let Some(pick) = pick {
            self.resolve_custom(pick, ctx);
        }
    }

    /// The answer to the open dialog of [`CustomDialog`] (a button, or Échap = « Annuler »).
    pub(super) fn resolve_custom(&mut self, pick: Pick, ctx: &egui::Context) {
        let Some(Dialog::Custom(dialog)) = self.dialog.take() else {
            return;
        };
        self.focus = Some(Focus::Grid);
        match (dialog, pick) {
            (
                CustomDialog::NoBios { request, .. } | CustomDialog::ArcadeFiles { request, .. },
                Pick::Primary,
            ) => {
                self.events.push(LibraryEvent::Launch(Box::new(request)));
            }
            (
                CustomDialog::ArcadeCore {
                    args, core, offer, ..
                },
                Pick::Primary,
            ) => self.accept_arcade_core(*args, core, offer, ctx),
            (
                CustomDialog::ArcadeCore {
                    args,
                    other: Some((other, _)),
                    ..
                },
                Pick::Secondary,
            ) => self.launch_with_core(*args, other),
            // Nothing was started.
            (CustomDialog::ArcadeCore { .. }, _) => {}
            (CustomDialog::NoBios { mut request, files }, Pick::Secondary) => {
                if let Err(why) = self.ignore_bios(request.system.as_deref(), files) {
                    // Shown in the game: the library is about to leave the screen.
                    request.warnings.push(self.for_user(&why));
                }
                self.events.push(LibraryEvent::Launch(Box::new(request)));
            }
            (CustomDialog::Accept { request }, Pick::Primary) => {
                self.config
                    .custom_systems
                    .content_accepted
                    .insert(request.core.to_string());
                self.save_config();
                self.cores
                    .set_content_accepted(self.config.custom_systems.content_accepted.clone());
                self.events.push(LibraryEvent::Launch(Box::new(request)));
            }
            (
                CustomDialog::Disc {
                    request,
                    mut names,
                    refused,
                },
                Pick::Primary,
            ) => {
                let name = names.swap_remove(0);
                self.start_with_disc(request, refused.is_some(), 0, name);
            }
            (CustomDialog::Untested { request, tried }, Pick::Primary) => match tried {
                Ok(key) => self.start_try(request, key, ctx),
                Err(why) => {
                    let mut request = request;
                    if why != crate::ui::text::ENGINE_IN_PLACE {
                        request
                            .warnings
                            .push(Message::new(|l| text::custom_not_tried(l, why)));
                    }
                    self.clear_and_launch(request);
                }
            },
            (CustomDialog::Untested { request, .. }, Pick::Secondary) => {
                if let Some(system) = request.system.as_deref().and_then(custom_system) {
                    self.config
                        .custom_systems
                        .works_for_me
                        .insert(format!("{}@{}", request.core, system.id));
                    self.save_config();
                }
                self.clear_and_launch(request);
            }
            (CustomDialog::Failed { request, .. }, Pick::Primary) => {
                drop(request);
                self.release_core();
                self.change_core();
            }
            (CustomDialog::Failed { request, .. }, Pick::Secondary) => {
                self.clear_and_launch(request);
            }
            (CustomDialog::Crash { untested: true, .. }, Pick::Primary) => self.change_core(),
            (CustomDialog::Crash { .. }, _) => {}
            // « Annuler » after a failed launch, which may be the one of a game started again: as for any failure.
            (
                CustomDialog::Disc {
                    refused: Some(_), ..
                },
                _,
            ) => self.game_over(None, None),
            // « Annuler »: the launch stops, the core marked in use is released.
            (
                CustomDialog::Accept { .. }
                | CustomDialog::ArcadeFiles { .. }
                | CustomDialog::Disc { .. }
                | CustomDialog::Untested { .. },
                _,
            )
            | (CustomDialog::Failed { .. } | CustomDialog::NoBios { .. }, Pick::Cancel) => {
                self.release_core()
            }
        }
    }

    /// « Ne plus avertir »: `files` join the ignored ones of the definition of `system`, unless a switch holds it.
    fn ignore_bios(&mut self, system: Option<&str>, files: Vec<String>) -> Result<(), Message> {
        let Some(system) = system.and_then(custom_system) else {
            return Ok(());
        };
        let open = TidyOptions::new(&self.dirs.root, &self.dirs.tidy_journals)
            .and_then(|options| open_switch(&options));
        if let Some(refusal) = switch_refusal(open, &system.id) {
            return Err(refusal);
        }
        let catalog = Catalog::load(&self.dirs.custom_systems).catalog;
        let Some(mut draft) = CustomSystemDraft::from_custom(&catalog, &system.id) else {
            return Err(disc_text::DEFINITION_GONE.into());
        };
        let ignore = |ignored: &mut Vec<String>| {
            for file in &files {
                if !ignored.contains(file) {
                    ignored.push(file.clone());
                }
            }
        };
        ignore(&mut draft.ignored_firmware);
        write_custom(&self.dirs.custom_systems, &draft, &catalog)
            .map_err(|e| Message::new(|l| text::custom_write_failed(l, &e.to_string())))?;
        // An open form would otherwise write its old list back; its other choices stay.
        if let Some(edit) = &mut self.custom_systems.edit
            && edit.draft.id == system.id
        {
            ignore(&mut edit.draft.ignored_firmware);
        }
        self.request_catalog_publication(None);
        self.forget_firmware_banner();
        Ok(())
    }

    fn release_core(&mut self) {
        if let Some(m) = self.cores.manager() {
            cores_ui::release(m);
        }
    }

    /// « Changer de core »: where the core of each system is chosen.
    fn change_core(&mut self) {
        self.cores.show_tabs();
        self.open_cores(CoresTab::PerSystem);
        self.set_status(Message::new(text::custom_change_core_hint), Level::Info);
    }

    /// At start-up: the notice of a previous run that stopped during a launch (the most recent one).
    pub(super) fn show_crash_notices(&mut self) {
        if self.capture {
            return;
        }
        let notices: Vec<CrashNotice> = crate::crash_guard::take_crash_notices();
        if let Some(last) = notices.last() {
            let text = Message::new(|l| {
                text::crash_notice(l, &last.what.game, &last.what.core, last.what.untested)
            });
            self.open_dialog(Dialog::Custom(CustomDialog::Crash {
                text,
                untested: last.what.untested,
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use emu_assets::cores::CoreId;
    use emu_library::{SystemInfo, SystemOrigin};

    use super::*;

    fn system() -> SystemInfo {
        SystemInfo::synthetic("acme", "Acme", "acm", SystemOrigin::Custom)
    }

    fn request(content: GameContent, core_path: PathBuf) -> LaunchRequest {
        LaunchRequest {
            game: None,
            title: "Jeu".to_owned(),
            core: CoreId::new("acme_core").unwrap(),
            core_path,
            content,
            computer: false,
            warnings: Vec::new(),
            system: Some("acme".to_owned()),
            region: None,
            spec: None,
            first_disk: None,
        }
    }

    #[test]
    fn a_single_plain_file_is_tried_with_a_key_made_of_its_four_parts() {
        let dir = tempfile::tempdir().unwrap();
        let (core, game) = (dir.path().join("core.so"), dir.path().join("a.acm"));
        fs::write(&core, b"abc").unwrap();
        fs::write(&game, b"rom").unwrap();
        let key = try_key(
            &request(GameContent::Files(vec![game.clone()]), core),
            &system(),
        )
        .unwrap();
        assert_eq!(key.system, "acme");
        assert_eq!(key.core, "acme_core");
        assert_eq!(
            key.core_sha256, "",
            "the core is hashed by the try, not here"
        );
        assert_eq!(key.game, game.to_str().unwrap());
    }

    #[test]
    fn archives_several_files_folders_and_unreadable_cores_are_not_tried() {
        let dir = tempfile::tempdir().unwrap();
        let core = dir.path().join("core.so");
        fs::write(&core, b"abc").unwrap();
        let tried = |content: GameContent, core: &Path| {
            try_key(&request(content, core.to_owned()), &system())
        };
        for archive in ["a.zip", "a.ZIP", "a.7z"] {
            let content = GameContent::Files(vec![dir.path().join(archive)]);
            assert_eq!(
                tried(content, &core),
                Err(text::NOT_TRIED_ARCHIVE),
                "{archive}"
            );
        }
        let two = GameContent::Files(vec![dir.path().join("a.acm"), dir.path().join("b.acm")]);
        assert_eq!(tried(two, &core), Err(text::NOT_TRIED_SEVERAL_FILES));
        let folder = GameContent::Folder {
            dir: dir.path().to_owned(),
            start: None,
        };
        assert_eq!(tried(folder, &core), Err(text::NOT_TRIED_SEVERAL_FILES));
        assert_eq!(
            tried(GameContent::NoGame, &core),
            Err(text::NOT_TRIED_NO_GAME)
        );
    }

    #[test]
    fn the_core_hash_is_cached_until_the_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let core = dir.path().join("core.so");
        fs::write(&core, b"abc").unwrap();
        let mut state = State::default();
        let first = state.core_sha256(&core).unwrap();
        assert_eq!(state.sha_cache.len(), 1);
        assert_eq!(state.core_sha256(&core), Some(first.clone()));
        assert_eq!(state.sha_cache.len(), 1, "second call from the cache");
        fs::write(&core, b"abcd").unwrap();
        assert_ne!(state.core_sha256(&core).unwrap(), first);
        assert_eq!(state.core_sha256(&dir.path().join("absent.so")), None);
    }

    #[cfg(unix)]
    mod with_shell {
        use std::ffi::OsString;

        use super::*;

        fn one_file(game: &Path) -> TryFile {
            TryFile {
                file: game.to_owned(),
                options: Vec::new(),
                provide_vfs: false,
            }
        }

        fn shell(script: &str) -> DryRunCommand {
            DryRunCommand {
                program: PathBuf::from("sh"),
                args: ["-c", script, "child"].map(OsString::from).to_vec(),
                env: Vec::new(),
            }
        }

        /// `<cache>/dry-run` entries left behind.
        fn left_over(cache: &Path) -> usize {
            fs::read_dir(cache.join("dry-run")).map_or(0, |d| d.flatten().count())
        }

        #[test]
        fn the_child_sees_a_copy_and_the_folder_is_gone_afterwards() {
            let root = tempfile::tempdir().unwrap();
            let base = root.path().canonicalize().unwrap();
            let game = base.join("a.acm");
            fs::write(&game, b"rom").unwrap();
            let cache = base.join("cache");
            // `$1` is the request file: the copy of the game is in `game/` next to it, and the result goes there.
            let script = r#"d="$(dirname "$1")"; test "$(cat "$d/game/a.acm")" = rom || exit 9;
                echo 'outcome = "ran"' > "$d/result.toml""#;
            let tried = try_game(
                &shell(script),
                &cache,
                &base.join("system"),
                &base.join("core.so"),
                one_file(&game),
                &|| false,
            );
            assert!(
                matches!(tried, Tried::Verdict(DryRunVerdict::Passed(_))),
                "{tried:?}"
            );
            assert_eq!(left_over(&cache), 0, "the dry-run folder was removed");
            assert_eq!(fs::read(&game).unwrap(), b"rom");
        }

        #[test]
        fn a_game_too_big_to_copy_is_not_tried_and_leaves_nothing() {
            let root = tempfile::tempdir().unwrap();
            let base = root.path().canonicalize().unwrap();
            let game = base.join("big.acm");
            fs::File::create(&game)
                .unwrap()
                .set_len(crate::dry_run::MAX_GAME_COPY_BYTES + 1)
                .unwrap();
            let cache = base.join("cache");
            let tried = try_game(
                &shell("exit 0"),
                &cache,
                &base,
                &base.join("core.so"),
                one_file(&game),
                &|| false,
            );
            assert!(matches!(tried, Tried::NotTried(m) if m == text::NOT_TRIED_TOO_BIG));
            assert_eq!(left_over(&cache), 0);
        }

        #[test]
        fn giving_up_the_wait_ends_the_try_without_waiting_for_the_timeout() {
            let root = tempfile::tempdir().unwrap();
            let base = root.path().canonicalize().unwrap();
            let game = base.join("a.acm");
            fs::write(&game, b"rom").unwrap();
            let cache = base.join("cache");
            let started = std::time::Instant::now();
            let tried = try_game(
                &shell("exec sleep 60"),
                &cache,
                &base,
                &base.join("core.so"),
                one_file(&game),
                &|| started.elapsed() > std::time::Duration::from_millis(300),
            );
            assert!(
                matches!(tried, Tried::Verdict(DryRunVerdict::Cancelled)),
                "{tried:?}"
            );
            assert!(started.elapsed() < std::time::Duration::from_secs(10));
            assert_eq!(left_over(&cache), 0);
        }
    }
}
