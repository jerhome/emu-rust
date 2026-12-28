//! Window, event loop and egui interface. No `unsafe` here: GL lives in emu-runtime (ADR 0008).

mod app;
mod arcade_free_play;
mod archived_disc;
mod bios_import;
mod computer;
mod config;
mod config_app;
mod config_computer;
mod config_gamepad;
mod config_library;
mod content;
mod copyable;
mod cores_ui;
mod crash_guard;
mod custom;
mod dos_launch;
mod dry_run;
mod dry_run_log;
mod egui_layer;
mod file_picker;
mod firmware_hints;
mod game_identity;
mod game_options;
mod gamepad;
mod help;
mod hotkeys;
mod input_descriptors;
mod keyboard;
/// The two languages of the interface (ADR 0028).
pub mod lang;
mod launch_firmware;
mod launch_prepare;
mod library;
/// Log capture for the « Journal » page and `logs/emu-rust.log` (ADR 0023 §3).
pub mod log;
pub mod native_text;
mod pad_mode;
mod platform;
mod ps1_bios;
#[cfg(test)]
#[path = "../../../tests/support/sevenz.rs"]
mod sevenz;
mod sevenz_names;
mod shutdown;
#[cfg(test)]
mod test_archive;
#[cfg(test)]
#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;
mod theme;
mod ui;
mod window_icon;

use std::path::PathBuf;

pub use crate::bios_import::{
    BiosIdentified, BiosImportItem, BiosImportReport, ROM_KEY_NAME, firmware_catalogue,
    identify_bios, import_bios, import_error, known_import_items, unverified_item,
};
pub use crate::config::{
    AudioSettings, Config, ConfigError, CustomSystemsConfig, DEFAULT_PROFILE, DataDirs, Hotkeys,
    InputConfig, MAX_SCALE, MIN_SCALE, ScalingChoice, SpeedConfig, SyncChoice, VideoConfig,
};
pub use crate::config_app::{AppConfig, UiConfig};
pub use crate::config_computer::{
    ComputerConfig, KeyboardModeChoice, KeyboardModeSetting, emutos_variant_or_system,
    variant_for_locale,
};
pub use crate::config_gamepad::{GamepadConfig, GamepadDeviceConfig, HotkeyButton};
pub use crate::config_library::{
    CoresConfig, CoversConfig, CredentialsConfig, IgdbConfig, LibraryConfig, ScreenScraperConfig,
};
pub use crate::content::{GameContent, LaunchRefusal, content_spec, media_set_name};
pub use crate::cores_ui::{open_core_manager, open_free_bios_manager};
pub use crate::crash_guard::check_previous_launches;
pub use crate::custom::{AddWarning, Addability, addability, addability_with};
pub use crate::dos_launch::{
    DosCacheCleared, clear_dos_cache, dos_cli_content, invalidate_core_caches,
    prepare_dos_snapshot, system_cache_names,
};
pub use crate::dry_run::{
    DRY_RUN_FRAMES, DRY_RUN_TIMEOUT, DryRunCommand, DryRunDir, DryRunVerdict, GameCopyError,
    MAX_GAME_COPY_BYTES, SkipReason, clean_stale_dry_runs, dry_run_child_main, run_dry_run,
    run_dry_run_until,
};
pub use crate::game_identity::{ResolvedGame, resolve_game, state_load_needs_confirmation};
#[cfg(feature = "gamepad")]
pub use crate::gamepad::GilrsSource;
pub use crate::gamepad::{
    GamepadError, GamepadInput, GamepadNotice, GamepadSettings, GamepadSource, LearnProgress,
    LearnSession, LearnStep, LearnedMap, NavKey, PadAxis, PadBackend, PadButton, PadEvent,
    PadEventKind, PadId, PadInfo, PadLayout, PadMap, PadStatus, RawBinding, RawInput,
    RawTranslator, ScriptedPadSource, UnrecognizedPad, retropad_from_name, retropad_name,
};
pub use crate::hotkeys::{HotkeyAction, SpeedState, core_fast_forward_ratio, step_slot};
pub use crate::keyboard::{KeyMap, KeyboardInput, PadStyle, is_computer_profile, profile_key_for};
pub use crate::lang::{Lang, Message, Tr};
pub use crate::launch_firmware::{FirmwareSetup, prepare_launch_firmware};
pub use crate::launch_prepare::{
    DiscNotice, DiscPreparation, GamePreparation, PreparedGame, log_disc_notices,
    prepare_archived_disc, prepare_game,
};
/// Headless driver of the library screen for the tests of `tests/` (not part of the program).
#[doc(hidden)]
pub use crate::library::test_support;
pub use crate::platform::{FolderOutcome, open_folder};
pub use crate::shutdown::request_shutdown;
pub use crate::ui::tabs::{CoresTab, SettingsTab};
pub use crate::ui::text::sanitize_core_line;
pub use crate::window_icon::window_icon;
/// The asset crate, re-exported so `emu-app` reaches the core manager through `emu-ui`.
pub use emu_assets as assets;
/// The library crate, re-exported so `emu-app` reaches it through `emu-ui`.
pub use emu_library as library_db;
/// Native error box before any window exists (Windows without a console; elsewhere stderr only). ADR 0023 §3.
pub use emu_runtime::fatal_dialog;

/// Loads the official systems and `<data>/systems/*.toml` and publishes them for `systems()` / `system()` (ADR 0025
/// §1). First step of the start-up, before [`finish_pending_identities`]; problems of definitions go to the
/// journal (a broken definition never stops the program). Returns the load for the callers that show the problems.
pub fn publish_catalog(dirs: &DataDirs) -> library_db::CatalogLoad {
    let load = library_db::Catalog::load(&dirs.custom_systems);
    for problem in &load.problems {
        tracing::warn!(
            "custom system {} ignored: {}",
            ui::text::shown_file_name(&problem.file),
            problem.error
        );
    }
    library_db::install_catalog(load.catalog.clone());
    load
}

/// Number of live tasks (scan, tidying) that read the catalog of systems.
static CATALOG_PINS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Held by a scan or a tidying task while it runs: the catalog it started with must not change under it
/// (rows classified under two catalogs, files moved by a plan made with another one; design 8.0 §7).
pub(crate) struct CatalogPin(());

impl CatalogPin {
    pub(crate) fn new() -> Self {
        CATALOG_PINS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self(())
    }
}

impl Drop for CatalogPin {
    fn drop(&mut self) {
        CATALOG_PINS.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// [`publish_catalog`] for a running application (after a system was added, removed or restored): `None`, and
/// nothing changed, while a scan or a tidying runs; the caller asks again once it is over. Tasks are started by
/// the interface thread, which is also the one that publishes: nothing starts between the check and the
/// publication.
pub fn try_publish_catalog(dirs: &DataDirs) -> Option<library_db::CatalogLoad> {
    if catalog_pinned() {
        return None;
    }
    Some(publish_catalog(dirs))
}

/// A scan, a tidying or a DAT update is reading the catalog right now.
pub(crate) fn catalog_pinned() -> bool {
    CATALOG_PINS.load(std::sync::atomic::Ordering::SeqCst) > 0
}

/// Finishes the ROM tidying of earlier runs (ADR 0023 §4.5): `Library::recover_tidy`, then
/// `emu_runtime::relocate_identities` + `Library::mark_tidy_identities` for every journal of
/// `Library::pending_tidy_identities`, and the end of a switch to an official system that was cut (`pending_switch`:
/// keys and core from the journal header, then `complete_switch`, never a question). Called before the library opens
/// and before a direct launch; problems go to the journal, never fatal. Runs on the calling thread, before the window
/// exists, on purpose. The settings file may have changed: read it after this call.
pub fn finish_pending_identities(dirs: &DataDirs) {
    use crate::library::tidy::exec;
    if !exec::recovery_needed(dirs) {
        return;
    }
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let out = exec::run_job(dirs, exec::Job::Recovery, &cancel, &mut |_| {});
    exec::log_outcome(&out);
    if let Some(done) = &out.switched {
        // The end of a switch changed the definitions and the settings file: the catalog is published again, and the
        // caller reads the settings after this call.
        tracing::info!("switch to {} finished at startup", done.switch.official_id);
        publish_catalog(dirs);
    }
}

/// Version shown by the footer and `--version` (workspace version).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Short commit of the build (build.rs); `None` without git.
pub const COMMIT: Option<&str> = option_env!("EMU_GIT_SHA");

/// `<version>+<commit>` (semver build metadata), or the bare version without commit.
pub fn format_version(version: &str, commit: Option<&str>) -> String {
    match commit.filter(|c| !c.is_empty()) {
        Some(c) => format!("{version}+{c}"),
        None => version.to_owned(),
    }
}

/// Version of this build with its commit: shown by the footer and `--version`.
pub fn full_version() -> String {
    format_version(VERSION, COMMIT)
}
/// Credit line of the footer (ADR 0023 §1): `emu-rust <VERSION> — <CREDIT>`.
pub const CREDIT: &str = "dev by claude@jerhome";

/// Screen to open for a deterministic capture (`--screen`); rendered by the egui layer (task U2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Menu,
    Keys,
    CoreOptions,
    /// Disk menu (computer systems, cores with a disk control interface).
    Disks,
    /// Keyboard and mouse settings of a computer game.
    Computer,
    /// Built-in manual, opened from the menu.
    Help,
    /// « Journal » panel, opened from the footer of the menu (game paused).
    Journal,
    /// Not a menu screen: the virtual keyboard over the running game (`--screen vkbd` captures).
    VirtualKeyboard,
}

/// What `emu-app` (or the library) asks the UI to launch: one core and its content.
#[derive(Debug, Clone, PartialEq)]
pub struct LaunchOptions {
    pub core: PathBuf,
    /// Files of one game (disks in order), or nothing (computer desktop).
    pub content: GameContent,
    /// Computer system (ADR 0015: host key, full keyboard, mouse). Also implied by computer cores (`hatari`…).
    pub computer: bool,
    pub dirs: DataDirs,
    pub config: Config,
    /// Overrides `config.video.scale` for this run only (not persisted).
    pub scale: Option<u32>,
    /// `false` (`--no-audio`): silent `AudioOutput::null()` without probing a device.
    pub audio: bool,
    /// `false` (`--no-gamepad`): no pad backend is opened, whatever `[input.gamepad] enabled` says.
    pub gamepad: bool,
    /// Quit cleanly after this many emulated frames (Xvfb captures, smoke tests).
    pub exit_after_frames: Option<u64>,
    /// On exit, write the last emulated frame as PNG.
    pub dump_last_frame: Option<PathBuf>,
    /// Open this screen after `exit_after_frames` (default 30) frames, then capture and quit.
    pub screen: Option<Screen>,
    /// On exit, write the window contents (back buffer, after drawing) as PNG.
    pub dump_window: Option<PathBuf>,
    /// `--launch` (design v5.0 §4): launch text of this run, over the game's `[media] launch`; refused when the
    /// core takes none.
    pub launch: Option<String>,
    /// `false` (`--no-auto-fast-load`): the core's fast-forward requests are refused for this run, whatever
    /// `[computer] auto_fast_load` says.
    pub auto_fast_load: bool,
    /// `--pad-device` (`digital` | `dualshock`): pad mode of this run, over the game's and the config's; `None`:
    /// the usual rule (design v7.0 §2.4).
    pub pad_device: Option<String>,
    /// libretro database name of the game's system (library entry); `None` (CLI): found from the content's
    /// extension and header. Chooses the firmware table, the « Réglages » section and the « CD » menu.
    pub game_system: Option<String>,
    /// Region of the game (`Game::region`); `None`: probed from the disc header, then the file name.
    pub region: Option<emu_library::DiscRegion>,
    /// Content already planned by the library (`plan_disc_launch`: several discs of a `disc = true` system);
    /// `None`: built from `content`.
    pub spec: Option<emu_runtime::ContentSpec>,
    /// The disk to start when the core changes none (computers added by the user); `None`: not chosen.
    pub first_disk: Option<FirstDisk>,
}

/// One of the disks of a game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstDisk {
    /// Counted from 0.
    pub index: usize,
    /// The name it was chosen by: another disk at this place is never started. `None`: nobody chose, any will do.
    pub name: Option<String>,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum UiError {
    #[error(transparent)]
    Runtime(#[from] emu_runtime::RuntimeError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Library(#[from] emu_library::LibraryError),
    #[error("event loop error: {0}")]
    EventLoop(String),
    /// Content refused before loading (DOS: `.conf`, folder for a core that does not read folders, bad start
    /// program). The message is ready to show.
    #[error("{}", .0.log())]
    Content(lang::Message),
}

impl UiError {
    /// Last error the core logged while refusing the game (`LibretroError::core_error`, design v6.0 §2.1): shown
    /// instead of the generic advice (« Unable to open CD BIOS: …/bios_CD_U.bin »). Untrusted text: clean it
    /// before display (`launch_error` does).
    pub fn core_error(&self) -> Option<&str> {
        match self {
            UiError::Runtime(emu_runtime::RuntimeError::Libretro(e)) => e.core_error(),
            _ => None,
        }
    }
}

/// Screen to capture in library mode (`--screen library|library-settings`, Xvfb).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryScreen {
    Home,
    Settings,
    /// One tab of the settings (`--screen library-settings=covers`).
    SettingsTab(SettingsTab),
    /// Core manager screen (`--screen cores`, no network).
    Cores,
    /// One tab of the core manager (`--screen cores=bios`).
    CoresTab(CoresTab),
    /// « Infos » window of the first game (`--screen library-infos`).
    Infos,
    /// Built-in manual (`--screen library-help`).
    Help,
    /// « Journal » page (`--screen library-log`).
    Journal,
    /// « Ranger les ROMs… » preview (`--screen library-tidy`): read-only analysis of `roms/`, nothing moved.
    Tidy,
    /// Report of a tidying with sample content (`--screen library-tidy-report`): nothing is read or moved.
    TidyReport,
    /// The same sample report with the « Annuler le dernier rangement » confirmation open
    /// (`--screen library-tidy-undo`).
    TidyUndo,
    /// « Ajouter un système non testé » : la liste des cores, avec des cores d'exemple (`--screen custom-add`).
    CustomAdd,
    /// La fiche d'un core d'exemple (`--screen custom-sheet`).
    CustomSheet,
    /// Réglages > Systèmes non testés, avec des définitions d'exemple (`--screen custom-settings`).
    CustomSettings,
    /// Le bandeau de proposition de bascule vers un système officiel (`--screen switch-banner`).
    SwitchBanner,
    /// L'aperçu d'une bascule (`--screen switch-preview`).
    SwitchPreview,
    /// Launches the first game of the library (`--screen library-launch`) and captures the game window after a
    /// few frames, or the launch dialog (core to install, BIOS missing…) when the game cannot start.
    Launch,
    /// First-run wizard, first step (`--screen wizard`).
    Wizard,
}

/// Library mode (no `--core/--rom`, e.g. a double-click): the window opens on the game library; a launched game
/// runs in the same window and quitting it returns to the library (ADR 0014 §8).
#[derive(Debug, Clone, PartialEq)]
pub struct LibraryOptions {
    pub dirs: DataDirs,
    pub config: Config,
    /// `false` (`--no-audio`): every launched game is silent.
    pub audio: bool,
    /// `false` (`--no-gamepad`): games are played with the keyboard only.
    pub gamepad: bool,
    /// Capture mode: open this screen, render a few egui frames, write `dump_window`, quit. No scan, no network.
    pub screen: Option<LibraryScreen>,
    pub dump_window: Option<PathBuf>,
    /// `--wizard`: open the first-run wizard even when it was done (design v7.3 §4).
    pub wizard: bool,
}

/// Runs the library until the window is closed. Must be called on the main thread.
pub fn run_library(options: LibraryOptions) -> Result<(), UiError> {
    match options.screen {
        Some(LibraryScreen::Cores | LibraryScreen::CoresTab(_))
            if options.dump_window.is_some() =>
        {
            cores_ui::run_capture(options)
        }
        _ => library::run(options),
    }
}

/// Opens the window and runs the emulator until the window is closed, the quit shortcut is pressed, the core
/// requests shutdown, or `exit_after_frames` is reached. Must be called on the main thread.
/// `notices`: what [`prepare_archived_disc`] had to say, shown at the start of the game.
pub fn run(options: LaunchOptions, notices: &[DiscNotice]) -> Result<(), UiError> {
    app::run(options, None, notices)
}

/// [`run`] with the game made ready by [`prepare_game`] from the same `options`.
pub fn run_prepared(
    options: LaunchOptions,
    prepared: PreparedGame,
    notices: &[DiscNotice],
) -> Result<(), UiError> {
    app::run(options, Some(prepared), notices)
}

/// `message` without the data, ROM, temporary, core and content folders, for what the command line shows.
pub fn user_message(
    dirs: &DataDirs,
    config: &config::Config,
    core: Option<&std::path::Path>,
    content: &GameContent,
    message: &lang::Message,
) -> lang::Message {
    let hidden = ui::text::HiddenFolders::of_game(dirs, config, core, content);
    message.map(|m| ui::text::display_message(m, &hidden))
}

/// Message, ready to show, for an error about the file taken out of an archive; `None` for the other errors.
pub fn extraction_error(e: &UiError) -> Option<lang::Message> {
    match e {
        UiError::Runtime(e) => ui::text::extraction_error(e),
        _ => None,
    }
}

#[cfg(test)]
mod catalog_pin_tests {
    use super::*;

    #[test]
    fn the_catalog_is_not_published_while_a_scan_or_tidying_task_pins_it() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = DataDirs::under(dir.path());
        let pin = CatalogPin::new();
        // Other tests may pin too: only the held pin matters here.
        assert!(try_publish_catalog(&dirs).is_none());
        drop(pin);
    }
}
