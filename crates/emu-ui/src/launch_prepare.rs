//! What happens between "launch this" and `App::build` (ADR 0027, design v8.1 §3.1): the content of the launch is
//! resolved once, a `.7z` is extracted, and the result is handed to `App::build` apart from `LaunchOptions` (which is
//! `Clone + PartialEq`). Shared by the library (`library::prepare`) and the command line ([`prepare_game`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use emu_assets::cores::{CoreId, CoreInfo, CorePreferences};
use emu_library::SystemKind;
use emu_runtime::{
    ContentSpec, GameIdentity, M3uLaunch, MediaPolicy, PrepareOptions, PrepareProgress,
    PreparedLaunch, RuntimeError, SaveScope, UnprotectedCopy, core_id_from_path,
};

use crate::app::{launch_text, with_default_start};
use crate::computer::dos;
use crate::content::{
    content_spec, direct_rules, has_7z_ext, is_m3u, playlist_lists_7z, with_launch,
};
use crate::game_identity::{ResolvedGame, resolve_game_with};
use crate::game_options::{GameOptions, LoadedGameOptions};
use crate::ui::text;
use crate::{Config, DataDirs, GameContent, LaunchOptions, UiError};

/// Room for the working copies. TODO(#18): `[library] archive_cache_mb`.
pub(crate) const ARCHIVE_CACHE_BYTES: u64 = 2_000_000_000;

/// Shortest time between two progress reports: the runtime reports every chunk.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

/// What names the content of a launch.
pub(crate) struct ContentInput<'a> {
    pub core: &'a Path,
    pub content: &'a GameContent,
    /// Content already planned by the library (`plan_disc_launch`).
    pub spec: Option<&'a ContentSpec>,
    /// `--launch`.
    pub launch: Option<&'a str>,
    pub dirs: &'a DataDirs,
    pub config: &'a Config,
}

impl<'a> From<&'a LaunchOptions> for ContentInput<'a> {
    fn from(o: &'a LaunchOptions) -> Self {
        Self {
            core: &o.core,
            content: &o.content,
            spec: o.spec.as_ref(),
            launch: o.launch.as_deref(),
            dirs: &o.dirs,
            config: &o.config,
        }
    }
}

/// The content of a launch and what is named after it.
#[derive(Debug)]
pub(crate) struct ResolvedLaunch {
    /// Ready for the runtime: default program and launch text applied.
    pub spec: ContentSpec,
    pub identity: GameIdentity,
    pub game_options: LoadedGameOptions,
    pub options_path: PathBuf,
    pub options_inherited: bool,
    pub resolution_failed: bool,
    pub working_copy: bool,
    pub launch_kind: M3uLaunch,
    pub launch_warning: Option<String>,
    pub save_scope: SaveScope,
}

/// The content rules of a launch, before its identity and its launch text.
fn plain_spec(input: &ContentInput<'_>) -> Result<ContentSpec, UiError> {
    let core_id = core_id_from_path(input.core);
    let prefs = crate::cores_ui::preferences(&input.config.cores);
    match (input.spec, CoreId::new(&core_id)) {
        // Planned by the library (`plan_disc_launch`: the discs of a CD game).
        (Some(spec), _) => Ok(spec.clone()),
        (None, Some(id)) => {
            dos::spec_for_content(input.content, &prefs, &id).map_err(UiError::Content)
        }
        (None, None) => Ok(content_spec(&core_id, input.content, &prefs)),
    }
}

/// Only once per launch: the notices about a homonym or inherited options come from the first resolution.
pub(crate) fn resolve_launch(input: &ContentInput<'_>) -> Result<ResolvedLaunch, UiError> {
    let core_id = core_id_from_path(input.core);
    let prefs = crate::cores_ui::preferences(&input.config.cores);
    let typed_id = CoreId::new(&core_id);
    let spec = plain_spec(input)?;
    let working_copy = matches!(
        &spec,
        ContentSpec::Media { rules, .. } if rules.policy == MediaPolicy::WorkingCopy
    );
    let save_scope = crate::content::save_scope(&prefs, &core_id);
    let ResolvedGame {
        spec,
        identity,
        options_path,
        options_inherited,
        resolution_failed,
    } = resolve_game_with(&core_id, spec, input.dirs, save_scope);
    let game_options = GameOptions::load(&options_path);
    let spec = with_default_start(spec, game_options.options.dos.start.as_deref());
    let launch_kind = typed_id
        .as_ref()
        .map_or(M3uLaunch::None, |id| crate::content::m3u_launch(&prefs, id));
    let (launch, launch_warning) =
        launch_text(input.launch, &game_options.options, launch_kind).map_err(UiError::Content)?;
    let spec = with_launch(spec, launch.as_deref(), launch_kind, || {
        direct_rules(&prefs, &core_id)
    });
    Ok(ResolvedLaunch {
        spec,
        identity,
        game_options,
        options_path,
        options_inherited,
        resolution_failed,
        working_copy,
        launch_kind,
        launch_warning,
        save_scope,
    })
}

/// A game ready for `App::build`. Dropped instead of launched, it removes what was extracted.
#[derive(Debug)]
pub struct PreparedGame {
    pub(crate) launch: PreparedLaunch,
    /// Resolved before the extraction and not again: the notices of the first resolution are kept.
    pub(crate) resolved: ResolvedLaunch,
}

/// Input of one preparation, owned by its thread.
#[derive(Debug, Clone)]
pub(crate) struct PrepareInput {
    pub core_id: String,
    pub spec: ContentSpec,
    pub identity: GameIdentity,
    pub extensions: Vec<String>,
    pub options: PrepareOptions,
}

type Run = dyn Fn(
        PrepareInput,
        &mut dyn FnMut(PrepareProgress<'_>),
        &AtomicBool,
    ) -> Result<PreparedLaunch, RuntimeError>
    + Send
    + Sync;

/// The preparation of `emu-runtime`; the tests of the screens put a fake one instead.
#[derive(Clone)]
pub(crate) struct Preparer {
    pub needs: fn(&ContentSpec, &[String]) -> bool,
    pub run: Arc<Run>,
}

impl Default for Preparer {
    fn default() -> Self {
        Self {
            needs: emu_runtime::needs_preparation,
            run: Arc::new(|input, progress, cancel| {
                emu_runtime::prepare_launch(
                    &input.core_id,
                    input.spec,
                    &input.identity,
                    &input.extensions,
                    &input.options,
                    progress,
                    cancel,
                )
            }),
        }
    }
}

/// A launch that has to be prepared.
pub(crate) struct Plan {
    pub input: PrepareInput,
    pub resolved: ResolvedLaunch,
}

/// Only these contents may need a preparation: any other launch (`.zip` included) goes on as before 8.1, without
/// being resolved twice.
pub(crate) fn may_need_preparation(content: &GameContent) -> bool {
    matches!(content, GameContent::Files(files) if files.iter().any(|f| has_7z_ext(f) || is_m3u(f)))
}

/// Whether [`plan`] gives a plan; resolves nothing. `extensions`: see [`core_extensions`]; empty, the runtime prepares
/// the content when it loads the core, whose binary then says what it accepts.
pub(crate) fn needs_plan(
    preparer: &Preparer,
    input: &ContentInput<'_>,
    extensions: &[String],
) -> Result<bool, UiError> {
    Ok(may_need_preparation(input.content)
        && !extensions.is_empty()
        && (preparer.needs)(&plain_spec(input)?, extensions))
}

/// `None`: launch as is; the content is then not resolved, `App::build` does it.
pub(crate) fn plan(
    preparer: &Preparer,
    input: &ContentInput<'_>,
    extensions: Vec<String>,
) -> Result<Option<Plan>, UiError> {
    if !needs_plan(preparer, input, &extensions)? {
        return Ok(None);
    }
    let resolved = resolve_launch(input)?;
    Ok(Some(Plan {
        input: PrepareInput {
            core_id: core_id_from_path(input.core),
            spec: resolved.spec.clone(),
            identity: resolved.identity.clone(),
            extensions,
            options: PrepareOptions {
                save_dir: input.dirs.saves.clone(),
                cache_dir: input.dirs.cache_dir(),
                archive_cache_bytes: ARCHIVE_CACHE_BYTES,
                // The library asks, then prepares again with `UseTemporary`; the command line only refuses.
                unprotected: UnprotectedCopy::Refuse,
                decode_gate: crate::library::decode_gate(),
            },
        },
        resolved,
    }))
}

/// Extensions `core` accepts, from its `.info`; without one, those of the system of the game (`system`: library key).
/// Empty when neither is known.
pub(crate) fn core_extensions(info: Option<&CoreInfo>, system: Option<&str>) -> Vec<String> {
    if let Some(info) = info.filter(|i| !i.extensions.is_empty()) {
        return info.extensions.clone();
    }
    let system = system.and_then(|key| emu_library::systems().iter().find(|s| s.core_key() == key));
    system
        .map(|s| s.extensions.clone())
        .unwrap_or_default()
        .into_iter()
        // What the core does with an archive is not known: it is extracted.
        .filter(|e| e != "7z" && e != "zip")
        .collect()
}

/// Whether the core takes a `.7z` as it is, from its `.info`.
pub(crate) fn reads_7z(info: &CoreInfo) -> bool {
    info.extensions.iter().any(|e| e.eq_ignore_ascii_case("7z"))
}

/// TODO(#17): remove with `text::LAUNCH_7Z_DISKS` once floppies and DOS games are taken out of a `.7z`. Until then the
/// runtime would hand the archive itself to the core.
pub(crate) fn is_7z_of_disks(files: &[PathBuf], spec: &ContentSpec, computer: bool) -> bool {
    let archives = files.iter().any(|f| has_7z_ext(f) || playlist_lists_7z(f));
    archives && (computer || matches!(spec, ContentSpec::Media { .. }))
}

/// Whether `core` runs a computer (`cores.toml`).
fn is_computer_core(prefs: &CorePreferences, core: &CoreId) -> bool {
    prefs.systems().any(|(db, cores)| {
        cores.contains(core)
            && emu_library::systems()
                .iter()
                .any(|s| s.core_key() == db && s.kind == SystemKind::Computer)
    })
}

/// `report`, at most every [`PROGRESS_INTERVAL`]; the first and the last one always pass.
pub(crate) fn throttled(
    mut report: impl FnMut(PrepareProgress<'_>),
) -> impl FnMut(PrepareProgress<'_>) {
    let mut last: Option<Instant> = None;
    move |p| {
        let now = Instant::now();
        if p.done < p.total && last.is_some_and(|t| now.duration_since(t) < PROGRESS_INTERVAL) {
            return;
        }
        last = Some(now);
        report(p);
    }
}

/// Outcome of [`prepare_game`].
#[derive(Debug)]
pub enum GamePreparation {
    /// Nothing to extract: launch as is.
    NotNeeded,
    Ready(Box<PreparedGame>),
    /// [`crate::request_shutdown`] was called (Ctrl+C); nothing is left behind.
    Cancelled,
}

/// The preparation of a command-line launch, before the window opens, on the calling thread. `progress(done, total)`
/// in bytes. The error is in French, ready to show, without any full path.
pub fn prepare_game(
    options: &LaunchOptions,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<GamePreparation, String> {
    prepare_with(
        &Preparer::default(),
        options,
        progress,
        crate::shutdown::flag(),
    )
}

fn prepare_with(
    preparer: &Preparer,
    options: &LaunchOptions,
    progress: &mut dyn FnMut(u64, u64),
    cancel: &AtomicBool,
) -> Result<GamePreparation, String> {
    let GameContent::Files(files) = &options.content else {
        return Ok(GamePreparation::NotNeeded);
    };
    if !may_need_preparation(&options.content) {
        return Ok(GamePreparation::NotNeeded);
    }
    let hidden = text::HiddenFolders::for_files(&options.dirs, &options.config, files);
    let say = |message: &str| text::display_message(message, &hidden);
    let core_id = core_id_from_path(&options.core);
    let prefs = crate::cores_ui::preferences(&options.config.cores);
    let id = CoreId::new(&core_id);
    let info = id.as_ref().and_then(|id| {
        crate::cores_ui::open_core_manager(&options.dirs, &options.config)
            .ok()?
            .info(id)
    });
    // Without an `.info`, nothing says that the core reads the archive: refused, as in the library.
    if !info.as_ref().is_some_and(reads_7z) {
        let spec = content_spec(&core_id, &options.content, &prefs);
        let computer = id.as_ref().is_some_and(|id| is_computer_core(&prefs, id));
        if is_7z_of_disks(files, &spec, computer) {
            return Err(say(&text::archive_refused(files, text::LAUNCH_7Z_DISKS)));
        }
    }
    let system = options.game_system.clone().or_else(|| {
        crate::launch_firmware::content_database(&prefs, id.as_ref()?, options.content.first())
    });
    let extensions = core_extensions(info.as_ref(), system.as_deref());
    let plan = plan(preparer, &ContentInput::from(options), extensions)
        .map_err(|e| say(&text::launch_error(&e)))?;
    let Some(Plan { input, resolved }) = plan else {
        return Ok(GamePreparation::NotNeeded);
    };
    let mut report = throttled(|p| progress(p.done, p.total));
    match (preparer.run)(input, &mut report, cancel) {
        Ok(launch) => Ok(GamePreparation::Ready(Box::new(PreparedGame {
            launch,
            resolved,
        }))),
        Err(e) if e.is_cancelled() => Ok(GamePreparation::Cancelled),
        Err(RuntimeError::UnprotectedCopy | RuntimeError::UnprotectedSavedCopy) => {
            Err(say(&text::archive_refused(files, text::LAUNCH_UNPROTECTED)))
        }
        Err(e) => Err(say(&text::preparation_error(&e))),
    }
}

#[cfg(test)]
mod tests;
