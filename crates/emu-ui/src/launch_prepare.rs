//! What happens between "launch this" and `App::build` (ADR 0027, design v8.1 §3.1): the content of the launch is
//! resolved once, a `.7z` is extracted, and the result is handed to `App::build` apart from `LaunchOptions` (which is
//! `Clone + PartialEq`). Shared by the library (`library::prepare`) and the command line ([`prepare_game`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use emu_assets::cores::{CoreId, CoreInfo, CorePreferences};
use emu_library::{ARCADE_ID, DiscRegion, LibraryError, SystemInfo};
use emu_runtime::{
    AddedRules, ContentSpec, ExtractedDisc, GameIdentity, M3uLaunch, MAX_MEDIA_IMAGES, MediaPolicy,
    MediaSet, MultiDisc, PrepareOptions, PrepareProgress, PreparedLaunch, RuntimeError, SaveScope,
    UnprotectedCopy, core_id_from_path,
};

use crate::app::{launch_text, with_default_start};
use crate::archived_disc::{DiscFailure, DiscPreparer, FoundDisc};
use crate::computer::dos;
use crate::content::{
    LaunchPlan, LaunchRefusal, PlanInput, added_rules, content_spec, direct_rules, has_7z_ext,
    has_zip_ext, is_archive_in_place, is_m3u, plan_arcade_launch, plan_launch, playlist_files,
    playlist_lists_7z, with_launch,
};
use crate::game_identity::{ResolvedGame, resolve_game_with};
use crate::game_options::{GameOptions, LoadedGameOptions};
use crate::lang::Message;
use crate::sevenz_names;
use crate::ui::text;
use crate::{Config, DataDirs, FirstDisk, GameContent, LaunchOptions, UiError};

/// Shortest time between two progress reports: the runtime reports every chunk.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(50);

/// The only core that plays the 32X.
const CORE_32X: &str = "picodrive";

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
    /// Machine of the game; `None`: command line.
    pub system: Option<&'a SystemInfo>,
    /// The `.info` of the core.
    pub info: Option<&'a CoreInfo>,
    /// The disk chosen for a core that changes none.
    pub first_disk: Option<&'a FirstDisk>,
}

/// `info` is left to whoever has it, or to [`launch_info`].
impl<'a> From<&'a LaunchOptions> for ContentInput<'a> {
    fn from(o: &'a LaunchOptions) -> Self {
        Self {
            system: o.game_system.as_deref().and_then(system_of_key),
            info: None,
            first_disk: o.first_disk.as_ref(),
            core: &o.core,
            content: &o.content,
            spec: o.spec.as_ref(),
            launch: o.launch.as_deref(),
            dirs: &o.dirs,
            config: &o.config,
        }
    }
}

/// The machine of a library key (libretro name, else id).
pub(crate) fn system_of_key(key: &str) -> Option<&'static SystemInfo> {
    emu_library::systems().iter().find(|s| s.core_key() == key)
}

/// The `.info` that decides how the content of `options` reaches its core; `None` without a file, or when it decides
/// nothing (an official machine or the command line, with a core examined by emu-rust).
pub(crate) fn launch_info(options: &LaunchOptions) -> Option<CoreInfo> {
    let core = CoreId::new(&core_id_from_path(&options.core))?;
    let system = options.game_system.as_deref().and_then(system_of_key);
    let examined = crate::cores_ui::preferences(&options.config.cores).is_examined(&core);
    if examined && !system.is_some_and(SystemInfo::is_custom) {
        return None;
    }
    crate::cores_ui::open_core_manager(&options.dirs, &options.config)
        .ok()?
        .info(&core)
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
    /// `EmulatorOptions::private_content`.
    pub private_content: bool,
    pub launch_kind: M3uLaunch,
    pub launch_warning: Option<Message>,
    pub save_scope: SaveScope,
}

/// The disks of a game of an added computer: the files, those of its `.m3u`, or what its archives hold.
struct AddedDisks {
    files: Vec<PathBuf>,
    /// One for each disk image the runtime will prepare, in the same order.
    names: Vec<String>,
    /// `false`: an archive is not listed yet, its own name stands for its disks.
    listed: bool,
}

/// The files of the disks of `content`; `None`: a playlist that cannot be used, which the runtime explains.
fn disk_files(content: &GameContent) -> Option<Vec<PathBuf>> {
    match content {
        GameContent::Files(files) => match files.as_slice() {
            [playlist] if is_m3u(playlist) => playlist_files(playlist),
            files => Some(files.to_vec()),
        },
        _ => None,
    }
}

/// The system of `input` when it is an added computer, and the extensions its core accepts.
fn added_computer<'a>(input: &ContentInput<'a>) -> Option<(&'a SystemInfo, Vec<String>)> {
    let system = input.system.filter(|s| s.is_added_computer())?;
    if input.spec.is_some() {
        return None;
    }
    let extensions = core_extensions(input.info, Some(system.core_key()));
    Some((system, extensions))
}

/// `None`: not a game of an added computer.
fn added_disks(input: &ContentInput<'_>) -> Result<Option<AddedDisks>, UiError> {
    let Some((system, extensions)) = added_computer(input) else {
        return Ok(None);
    };
    let Some(files) = disk_files(input.content) else {
        return Ok(None);
    };
    let rules = added_rules(system);
    let mut names = Vec::new();
    let mut listed = true;
    for file in &files {
        if has_zip_ext(file) || has_7z_ext(file) {
            match sevenz_names::disk_names(file, &extensions, &rules) {
                Some(Ok(inside)) if !inside.is_empty() => {
                    names.extend(inside);
                    continue;
                }
                Some(Err(why)) => return Err(UiError::Content(why)),
                // The core opens it itself, or the runtime will say what is wrong.
                Some(Ok(_)) => {}
                None => {
                    tracing::debug!("archive not listed yet: its disks are unknown");
                    listed = false;
                }
            }
        }
        let name = file.file_name().unwrap_or_default();
        names.push(name.to_string_lossy().into_owned());
    }
    if names.len() > MAX_MEDIA_IMAGES {
        return Err(UiError::Content(text::too_many_disks(names.len())));
    }
    Ok(Some(AddedDisks {
        files,
        names,
        listed,
    }))
}

/// The names shown when one of the disks has to be chosen; empty when the game is not one of an added computer.
pub(crate) fn added_disk_names(input: &ContentInput<'_>) -> Result<Vec<String>, UiError> {
    Ok(added_disks(input)?.map(|d| d.names).unwrap_or_default())
}

/// The `.7z` to list off the interface thread before [`content_plan`] can name the disks, and what they are listed for.
pub(crate) type DisksToList = (Vec<PathBuf>, Vec<String>, AddedRules);

pub(crate) fn disks_to_list(input: &ContentInput<'_>) -> Option<DisksToList> {
    let (system, extensions) = added_computer(input)?;
    let rules = added_rules(system);
    let files = disk_files(input.content)?;
    let unknown = sevenz_names::disks_to_list(&files, &extensions, &rules);
    (!unknown.is_empty()).then_some((unknown, extensions, rules))
}

/// The content rules of a launch, before its identity and its launch text.
pub(crate) fn content_plan(input: &ContentInput<'_>) -> Result<LaunchPlan, UiError> {
    let ready = |spec| LaunchPlan::Ready {
        spec: Box::new(spec),
        private_content: false,
    };
    let core_id = core_id_from_path(input.core);
    let prefs = crate::cores_ui::preferences(&input.config.cores);
    // Planned by the library (`plan_disc_launch`: the discs of a CD game).
    if let Some(spec) = input.spec {
        return Ok(ready(spec.clone()));
    }
    let Some(id) = CoreId::new(&core_id) else {
        return Ok(ready(content_spec(&core_id, input.content, &prefs)));
    };
    let added = input.system.is_some_and(SystemInfo::is_custom);
    if !added || matches!(input.content, GameContent::Folder { .. }) {
        let dos_core = prefs.folder_policy(&id).is_some();
        // DOS: an archive in a list of disks is not converted (design v8.1 §3.3).
        if dos_core
            && lists_7z_among_disks(input.content)
            && !core_reads_7z(input.dirs, input.config, &core_id)
        {
            return Err(UiError::Content(text::DOS_7Z_IN_LIST.into()));
        }
        if dos_core || matches!(input.content, GameContent::Folder { .. }) {
            return dos::spec_for_content(input.content, &prefs, &id)
                .map(ready)
                .map_err(UiError::Content);
        }
    }
    let disks = added_disks(input)?;
    let mut plan = plan_launch(&PlanInput {
        core: &id,
        system: input.system,
        info: input.info,
        content: input.content,
        disks: disks.as_ref().map_or(&[], |d| d.names.as_slice()),
        prefs: &prefs,
        first_disk: input.first_disk,
    });
    if let LaunchPlan::Ready { spec, .. } = &mut plan
        && let ContentSpec::Media { set, rules } = &mut **spec
        && let Some(disks) = disks
    {
        if !disks.listed && input.first_disk.is_none() {
            rules.one_name = None;
        }
        // The interface of the core takes the disks, not their list.
        if rules.multi_disc == MultiDisc::DiskControl && set.playlist.is_some() {
            set.playlist = None;
            set.images = disks.files;
        }
    }
    Ok(plan)
}

/// A content that only names the game: nothing is opened, and the disk to start does not matter.
pub(crate) fn naming_spec(
    core: &CoreId,
    system: Option<&SystemInfo>,
    info: Option<&CoreInfo>,
    content: &GameContent,
    prefs: &CorePreferences,
) -> ContentSpec {
    let plan = plan_launch(&PlanInput {
        core,
        system,
        info,
        content,
        disks: &[],
        prefs,
        first_disk: None,
    });
    match plan {
        LaunchPlan::Ready { spec, .. } => *spec,
        LaunchPlan::AskDisk(_) => content_spec(core.as_str(), content, prefs),
    }
}

/// The disks of a playlist of the player have its name and its saves. `None`: `game` is not one, or `spec` already
/// names it.
pub(crate) fn named_by_playlist(spec: &ContentSpec, game: &Path) -> Option<ContentSpec> {
    match spec {
        ContentSpec::Media { set, rules } if is_m3u(game) && set.playlist.is_none() => {
            Some(ContentSpec::Media {
                set: MediaSet {
                    images: vec![game.to_owned()],
                    ..set.clone()
                },
                rules: rules.clone(),
            })
        }
        _ => None,
    }
}

struct SettledPlan {
    spec: ContentSpec,
    /// The core gets a copy of its own of the content: the file of the player is out of its reach.
    private_content: bool,
    /// The disk to start could not be asked: the first one is.
    first_disk_only: bool,
}

/// [`content_plan`] where nothing can be asked any more: the first disk is then started.
fn settled_plan(input: &ContentInput<'_>) -> Result<SettledPlan, UiError> {
    let any = FirstDisk {
        index: 0,
        name: None,
    };
    let first = ContentInput {
        first_disk: Some(&any),
        ..*input
    };
    match content_plan(input)? {
        LaunchPlan::Ready {
            spec,
            private_content,
        } => Ok(SettledPlan {
            spec: *spec,
            private_content,
            first_disk_only: false,
        }),
        LaunchPlan::AskDisk(_) => match content_plan(&first)? {
            LaunchPlan::Ready {
                spec,
                private_content,
            } => Ok(SettledPlan {
                spec: *spec,
                private_content,
                first_disk_only: true,
            }),
            LaunchPlan::AskDisk(_) => Err(UiError::Runtime(RuntimeError::NoDiskControl)),
        },
    }
}

/// The game engine of the command line, or chosen for an official machine: it reads the files of the player. For a
/// machine added by the user, the library asks first.
fn reads_in_place(input: &ContentInput<'_>, spec: &ContentSpec, private_content: bool) -> bool {
    let core = CoreId::new(&core_id_from_path(input.core));
    let examined =
        || core.is_some_and(|c| crate::cores_ui::preferences(&input.config.cores).is_examined(&c));
    input.spec.is_none()
        && !private_content
        && matches!(spec, ContentSpec::File(_))
        && input.info.is_some_and(CoreInfo::is_game_engine)
        && !input.system.is_some_and(SystemInfo::is_custom)
        && !examined()
}

/// Only once per launch: the notices about a homonym or inherited options come from the first resolution.
pub(crate) fn resolve_launch(input: &ContentInput<'_>) -> Result<ResolvedLaunch, UiError> {
    let core_id = core_id_from_path(input.core);
    let prefs = crate::cores_ui::preferences(&input.config.cores);
    let typed_id = CoreId::new(&core_id);
    let SettledPlan {
        spec,
        mut private_content,
        first_disk_only,
    } = settled_plan(input)?;
    let mut warning = if first_disk_only {
        Some(text::FIRST_DISK_STARTED.into())
    } else {
        reads_in_place(input, &spec, private_content).then(|| text::ENGINE_IN_PLACE.into())
    };
    let working_copy = matches!(
        &spec,
        ContentSpec::Media { rules, .. } if rules.policy == MediaPolicy::WorkingCopy
    );
    let save_scope = crate::content::save_scope(&prefs, &core_id);
    let game = input.content.first().filter(|_| input.spec.is_none());
    let discs = game.and_then(|game| named_by_playlist(&spec, game));
    let (naming, discs) = match discs {
        Some(naming) => (naming, Some(spec)),
        None => (spec, None),
    };
    let ResolvedGame {
        spec,
        identity,
        options_path,
        options_inherited,
        resolution_failed,
    } = resolve_game_with(&core_id, naming, input.dirs, save_scope);
    let spec = discs.unwrap_or(spec);
    let spec = dos::zip_copy_plan(spec, &identity, || {
        core_reads_7z(input.dirs, input.config, &core_id)
    });
    let game_options = GameOptions::load(&options_path);
    let spec = with_default_start(spec, game_options.options.dos.start.as_deref());
    let launch_kind = typed_id
        .as_ref()
        .map_or(M3uLaunch::None, |id| crate::content::m3u_launch(&prefs, id));
    let (launch, launch_warning) =
        launch_text(input.launch, &game_options.options, launch_kind).map_err(UiError::Content)?;
    let spec = with_launch(spec, launch.as_deref(), launch_kind, || {
        let mut rules = direct_rules(&prefs, &core_id);
        if private_content {
            rules.policy = MediaPolicy::WorkingCopy;
        }
        rules
    });
    private_content &= matches!(spec, ContentSpec::File(_));
    let launch_warning = launch_warning.or_else(|| warning.take());
    Ok(ResolvedLaunch {
        spec,
        identity,
        game_options,
        options_path,
        options_inherited,
        resolution_failed,
        working_copy,
        private_content,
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
    if !may_need_preparation(input.content) {
        return Ok(false);
    }
    let spec = settled_plan(input)?.spec;
    // A DOS archive is converted whatever the extensions of its core.
    Ok(
        (!extensions.is_empty() || matches!(spec, ContentSpec::ZipCopy { .. }))
            && (preparer.needs)(&spec, extensions),
    )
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
    forced_plan(input, extensions).map(Some)
}

/// The preparation of any content, whether or not something has to be extracted.
pub(crate) fn forced_plan(
    input: &ContentInput<'_>,
    extensions: Vec<String>,
) -> Result<Plan, UiError> {
    let resolved = resolve_launch(input)?;
    Ok(Plan {
        input: PrepareInput {
            core_id: core_id_from_path(input.core),
            spec: resolved.spec.clone(),
            identity: resolved.identity.clone(),
            extensions,
            options: prepare_options(input.dirs, input.config),
        },
        resolved,
    })
}

pub(crate) fn prepare_options(dirs: &DataDirs, config: &Config) -> PrepareOptions {
    PrepareOptions {
        save_dir: dirs.saves.clone(),
        cache_dir: dirs.cache_dir(),
        state_dir: dirs.states.clone(),
        archive_cache_bytes: config.library.archive_cache_bytes(),
        // The library asks, then prepares again with `UseTemporary`; the command line only refuses.
        unprotected: UnprotectedCopy::Refuse,
        decode_gate: crate::library::decode_gate(),
    }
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

/// Whether the core takes a `.7z` as it is, from its `.info`; without one, it is not known to.
fn core_reads_7z(dirs: &DataDirs, config: &Config, core_id: &str) -> bool {
    let info = CoreId::new(core_id).and_then(|id| {
        crate::cores_ui::open_core_manager(dirs, config)
            .ok()?
            .info(&id)
    });
    info.is_some_and(|i| i.extensions.iter().any(|e| e.eq_ignore_ascii_case("7z")))
}

/// Why the preparation failed. An archive that cannot be opened, whose floppies were extracted earlier, is never handed
/// over whole to the core (it would start without the progress): under another name, it would be.
pub(crate) fn preparation_failure(
    dirs: &DataDirs,
    config: &Config,
    core_id: &str,
    save_name: &str,
    spec: &ContentSpec,
    e: &RuntimeError,
) -> Message {
    if let ContentSpec::ZipCopy { archive } = spec {
        let name = archive.file_name().unwrap_or_default().to_string_lossy();
        if let Some(why) = text::dos_archive_failed(&name, e) {
            return why;
        }
    }
    let why = text::preparation_error(e);
    let unreadable = matches!(e, RuntimeError::Extraction { source, .. } if !source.is_transient());
    let extracted = dirs
        .saves
        .join(core_id)
        .join(format!("{save_name}.disks"))
        .is_dir();
    if unreadable && extracted && core_reads_7z(dirs, config, core_id) {
        Message::new(|l| format!("{}. {}", why.shown(l), text::REPLACED_ARCHIVE.get(l)))
    } else {
        why
    }
}

/// A `.7z` among several files, or listed by a `.m3u`.
fn lists_7z_among_disks(content: &GameContent) -> bool {
    matches!(content, GameContent::Files(files)
        if files.iter().any(|f| playlist_lists_7z(f) || (files.len() > 1 && has_7z_ext(f))))
}

/// A `.7z` added from the menu to a DOS game, for a core that does not read it.
pub(crate) fn refuses_added_disk(
    dirs: &DataDirs,
    config: &Config,
    core_id: &str,
    disk: &Path,
) -> bool {
    let prefs = crate::cores_ui::preferences(&config.cores);
    has_7z_ext(disk)
        && CoreId::new(core_id).is_some_and(|id| prefs.folder_policy(&id).is_some())
        && !core_reads_7z(dirs, config, core_id)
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

/// The core of `options` would crash without the system files that are missing. Asked again by `App::build`: no launch
/// goes around it.
pub(crate) fn refuse_missing_files(options: &LaunchOptions) -> Result<(), UiError> {
    let Some(core) = CoreId::new(&core_id_from_path(&options.core)) else {
        return Ok(());
    };
    let prefs = crate::cores_ui::preferences(&options.config.cores);
    let missing = crate::custom::missing_required(&prefs, &core, &options.dirs.system);
    if missing.is_empty() {
        return Ok(());
    }
    Err(UiError::Content(text::required_files_missing(
        core.as_str(),
        &missing,
    )))
}

/// The preparation of a command-line launch, before the window opens, on the calling thread. `progress(done, total)`
/// in bytes. The error is ready to show, without any full path.
pub fn prepare_game(
    options: &LaunchOptions,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<GamePreparation, Message> {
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
) -> Result<GamePreparation, Message> {
    refuse_missing_files(options).map_err(|e| text::launch_error(&e))?;
    let GameContent::Files(files) = &options.content else {
        return Ok(GamePreparation::NotNeeded);
    };
    if !may_need_preparation(&options.content) || is_archive_in_place(options.spec.as_ref()) {
        return Ok(GamePreparation::NotNeeded);
    }
    let hidden = text::HiddenFolders::of_launch(options);
    let say = |message: &Message| message.map(|m| text::display_message(m, &hidden));
    let core_id = core_id_from_path(&options.core);
    let prefs = crate::cores_ui::preferences(&options.config.cores);
    let id = CoreId::new(&core_id);
    let info = id.as_ref().and_then(|id| {
        crate::cores_ui::open_core_manager(&options.dirs, &options.config)
            .ok()?
            .info(id)
    });
    let system = options.game_system.clone().or_else(|| {
        crate::launch_firmware::content_database(&prefs, id.as_ref()?, options.content.first())
    });
    let extensions = core_extensions(info.as_ref(), system.as_deref());
    let input = ContentInput {
        info: info.as_ref(),
        ..ContentInput::from(options)
    };
    let plan = plan(preparer, &input, extensions).map_err(|e| say(&text::launch_error(&e)))?;
    let Some(Plan { input, resolved }) = plan else {
        return Ok(GamePreparation::NotNeeded);
    };
    let mut report = throttled(|p| progress(p.done, p.total));
    let save_name = input.identity.save_name.clone();
    let spec = input.spec.clone();
    match (preparer.run)(input, &mut report, cancel) {
        Ok(launch) => Ok(GamePreparation::Ready(Box::new(PreparedGame {
            launch,
            resolved,
        }))),
        Err(e) if e.is_cancelled() => Ok(GamePreparation::Cancelled),
        Err(RuntimeError::UnprotectedCopy | RuntimeError::UnprotectedSavedCopy) => Err(say(
            &text::archive_refused(files, &text::LAUNCH_UNPROTECTED.into()),
        )),
        Err(e) => Err(say(&preparation_failure(
            &options.dirs,
            &options.config,
            &core_id,
            &save_name,
            &spec,
            &e,
        ))),
    }
}

/// What the command line says before a CD out of an archive is played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiscNotice {
    /// The CD is not in the cache yet: `bytes` to extract.
    Extracting { bytes: u64 },
    /// What the cache will hold, more than its limit.
    OverLimit { bytes: u64 },
    /// A 32X CD, and the core asked for is not the one that plays the 32X.
    Cd32xOtherCore,
}

impl DiscNotice {
    pub fn message(self) -> Message {
        match self {
            Self::Extracting { bytes } => text::disc_extracting(bytes),
            Self::OverLimit { bytes } => text::disc_over_limit(bytes),
            Self::Cd32xOtherCore => text::DISC_32X_OTHER_CORE.into(),
        }
    }
}

/// For the Journal, when the game that would have shown them does not start.
pub fn log_disc_notices(notices: &[DiscNotice]) {
    for notice in notices {
        tracing::warn!("{}", notice.message().log());
    }
}

/// Outcome of [`prepare_archived_disc`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscPreparation {
    /// Neither the CD of a console in an archive for a core that plays one, nor an arcade game: the launch goes on as before.
    NotADisc,
    /// `options.spec` is set, with `options.region` for a CD, and `options.game_system` when it was not and is known.
    Ready,
    /// [`crate::request_shutdown`] was called (Ctrl+C): no incomplete CD is left.
    Cancelled,
}

/// The CD of a command line (`--rom` with one `.zip` or `.7z`, design v8.1 §9.3.7): extracted to the cache without a
/// question, before [`prepare_game`], on the calling thread. The archive of an arcade game is left where it is. The error
/// is ready to show, without any full path.
pub fn prepare_archived_disc(
    options: &mut LaunchOptions,
    notice: &mut dyn FnMut(DiscNotice),
    progress: &mut dyn FnMut(u64, u64),
) -> Result<DiscPreparation, Message> {
    prepare_disc_with(
        &DiscPreparer::default(),
        options,
        notice,
        progress,
        crate::shutdown::flag(),
    )
}

fn prepare_disc_with(
    preparer: &DiscPreparer,
    options: &mut LaunchOptions,
    notice: &mut dyn FnMut(DiscNotice),
    progress: &mut dyn FnMut(u64, u64),
    cancel: &AtomicBool,
) -> Result<DiscPreparation, Message> {
    if let Some((archive, planned)) = arcade_archive(options) {
        let spec = planned.map_err(|refusal| {
            text::archive_refused(std::slice::from_ref(&archive), &refusal.message().into())
        })?;
        options.spec = Some(spec);
        if options.game_system.is_none() {
            let machine = emu_library::system(ARCADE_ID).filter(|s| s.is_arcade());
            options.game_system = machine.map(|s| s.core_key().to_owned());
        }
        return Ok(DiscPreparation::Ready);
    }
    let Some((archive, core)) = disc_candidate(options) else {
        return Ok(DiscPreparation::NotADisc);
    };
    // An archive that cannot be read goes on as before: the usual path explains it.
    match emu_library::read_archived_disc(&archive, cancel) {
        Ok(Some(_)) => {}
        Err(LibraryError::Cancelled) => return Ok(DiscPreparation::Cancelled),
        Ok(None) | Err(_) => return Ok(DiscPreparation::NotADisc),
    }
    let files = std::slice::from_ref(&archive);
    let hidden = text::HiddenFolders::of_launch(options);
    let prepare = prepare_options(&options.dirs, &options.config);
    let mut over_limit_said = false;
    let probed = match (preparer.find)(&archive, &prepare, cancel) {
        Ok(FoundDisc::None) => return Ok(DiscPreparation::NotADisc),
        Ok(FoundDisc::Extracted(probed)) => Ok(probed),
        Ok(FoundDisc::Missing(offer)) => {
            notice(DiscNotice::Extracting { bytes: offer.bytes });
            if let Some(bytes) = offer.over_limit {
                notice(DiscNotice::OverLimit { bytes });
                over_limit_said = true;
            }
            let mut report = throttled(|p| progress(p.done, p.total));
            (preparer.extract)(&archive, &prepare, &mut report, cancel)
        }
        Err(e) => Err(e),
    };
    // A Ctrl+C that comes once the CD is whole keeps it in the cache.
    let probed = match probed {
        Ok(probed) if !cancel.load(Ordering::Relaxed) => probed,
        Ok(_) | Err(DiscFailure::Cancelled) => return Ok(DiscPreparation::Cancelled),
        Err(DiscFailure::Refused(why)) => {
            let name = archive.file_name().unwrap_or_default().to_string_lossy();
            let why = if why.log().starts_with(name.as_ref()) {
                why
            } else {
                text::archive_refused(files, &why)
            };
            return Err(why.map(|m| text::display_message(m, &hidden)));
        }
    };
    // Only the extraction may find the cache too full: the offer was an estimate.
    if let Some(bytes) = probed.over_limit.filter(|_| !over_limit_said) {
        notice(DiscNotice::OverLimit { bytes });
    }
    let prefs = crate::cores_ui::preferences(&options.config.cores);
    if is_of_another_console(options, &prefs, &core, probed.disc.content()) {
        let why = text::archive_refused(files, &LaunchRefusal::ForeignDisc.message().into());
        return Err(why.map(|m| text::display_message(m, &hidden)));
    }
    let needs_32x = probed.needs_32x
        || (name_says_32x(&archive, probed.disc.content())
            && cd_consoles(options, &prefs, &core)
                .iter()
                .any(|id| id == "megacd"));
    if options.game_system.is_none() {
        options.game_system =
            crate::launch_firmware::content_database(&prefs, &core, Some(probed.disc.content()));
    }
    settle_disc(
        options,
        archive,
        probed.disc,
        needs_32x,
        probed.region,
        notice,
    );
    Ok(DiscPreparation::Ready)
}

/// The one archive of a command line for an arcade core, and how it is handed over: where it is, as in the library. An
/// arcade core is one whose list emu-rust reads, or one of the arcade machine that announces such archives.
fn arcade_archive(
    options: &LaunchOptions,
) -> Option<(PathBuf, Result<ContentSpec, LaunchRefusal>)> {
    let GameContent::Files(files) = &options.content else {
        return None;
    };
    let [archive] = files.as_slice() else {
        return None;
    };
    if options.spec.is_some() || !(has_zip_ext(archive) || has_7z_ext(archive)) {
        return None;
    }
    let core = CoreId::new(&core_id_from_path(&options.core))?;
    let listed = emu_library::arcade_source(core.as_str()).is_some();
    let of_the_machine = || {
        let machine = emu_library::catalog().custom(ARCADE_ID);
        machine.is_some_and(|m| m.cores.iter().any(|c| c == core.as_str()))
    };
    if !listed && !of_the_machine() {
        return None;
    }
    let info = crate::cores_ui::open_core_manager(&options.dirs, &options.config)
        .ok()
        .and_then(|manager| manager.info(&core));
    let announced = |i: &CoreInfo| i.extensions.iter().any(|e| e == "zip" || e == "7z");
    if !listed && !info.as_ref().is_some_and(announced) {
        return None;
    }
    let planned = plan_arcade_launch(archive, &core, info.as_ref());
    Some((archive.clone(), planned))
}

/// The single `.zip` or `.7z` of a command line whose core plays the CDs of a console, and that core.
fn disc_candidate(options: &LaunchOptions) -> Option<(PathBuf, CoreId)> {
    let GameContent::Files(files) = &options.content else {
        return None;
    };
    let [archive] = files.as_slice() else {
        return None;
    };
    if options.spec.is_some() || !(has_zip_ext(archive) || has_7z_ext(archive)) {
        return None;
    }
    let core = CoreId::new(&core_id_from_path(&options.core))?;
    let prefs = crate::cores_ui::preferences(&options.config.cores);
    // A DOS core has its own rules for archives.
    if prefs.folder_policy(&core).is_some() {
        return None;
    }
    let plays_cds = !cd_consoles(options, &prefs, &core).is_empty();
    plays_cds.then(|| (archive.clone(), core))
}

/// The ids of the consoles with CDs that `core` plays; with `options.game_system`, that one only.
fn cd_consoles(options: &LaunchOptions, prefs: &CorePreferences, core: &CoreId) -> Vec<String> {
    let played = |database: &str| {
        options
            .game_system
            .as_deref()
            .is_none_or(|own| own == database)
            && prefs
                .systems()
                .any(|(db, cores)| db == database && cores.contains(core))
    };
    emu_library::systems()
        .iter()
        .filter(|s| s.disc && !s.is_custom() && played(s.core_key()))
        .map(|s| s.id.to_string())
        .collect()
}

/// The rule of the library: the header names a known console, and not one of this launch. An unreadable or unknown
/// header refuses nothing.
fn is_of_another_console(
    options: &LaunchOptions,
    prefs: &CorePreferences,
    core: &CoreId,
    disc: &Path,
) -> bool {
    let Some(info) = emu_library::disc_info(disc).ok().flatten() else {
        return false;
    };
    let found = info.format.system_id();
    !cd_consoles(options, prefs, core)
        .iter()
        .any(|id| id == found)
}

/// A `.chd` is never read: its name, or that of its archive, says that it is a 32X one.
fn name_says_32x(archive: &Path, disc: &Path) -> bool {
    disc.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("chd"))
        && [archive, disc].iter().any(|path| {
            path.file_stem()
                .is_some_and(|s| emu_library::name_needs_32x(&s.to_string_lossy()))
        })
}

/// Hands the extracted CD to the launch.
fn settle_disc(
    options: &mut LaunchOptions,
    archive: PathBuf,
    disc: ExtractedDisc,
    needs_32x: bool,
    region: Option<DiscRegion>,
    notice: &mut dyn FnMut(DiscNotice),
) {
    if needs_32x && core_id_from_path(&options.core) != CORE_32X {
        notice(DiscNotice::Cd32xOtherCore);
    }
    options.region = region;
    options.spec = Some(ContentSpec::ArchivedDisc { archive, disc });
}

#[cfg(test)]
mod tests;
