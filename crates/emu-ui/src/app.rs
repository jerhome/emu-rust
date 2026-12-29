//! winit `ApplicationHandler` driving the emulator: `Pacer` scheduling, shortcuts, SRAM flushing, and the egui
//! overlay (menu open ⇒ emulation paused, keys go to egui instead of the game).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use emu_assets::cores::{AddedMachine, CoreActions, CoreId, PadDevices};
use emu_runtime::{
    AudioConfig, AudioOutput, ContentSpec, CoreOption, CoreOptionCategory, Emulator,
    EmulatorOptions, FolderSources, GlWindow, InputBackend, InputFrame, LogLevel, M3uLaunch,
    MAX_BURST, PULSE_FRAMES, PaceDecision, Pacer, STATE_SLOTS, Scaling, StateSlot, SyncMode,
    core_id_from_path,
};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::monitor::MonitorHandle;
use winit::window::{CursorGrabMode, Fullscreen, WindowAttributes, WindowId};

use crate::computer::dos;
use crate::computer::drives::second_drive;
use crate::computer::eightbit::{
    TapeAction, initial_keyboard_mode, joyport_forced_by_name, tape_key, toggle_joyport,
    validate_launch,
};
use crate::computer::input::{CaptureEffect, CaptureEvent, CaptureState, KeyboardMode, map_button};
use crate::computer::keymap::KeyRemap;
use crate::computer::session::{ComputerInputs, ComputerSession, KeyOutcome};
use crate::computer::vkbd::{
    KeyboardLayout, VirtualKeyboard, legend_for_layout_value, legend_for_variant,
};
use crate::computer::withheld::{Withheld, WithheldInputs};
use crate::config::{MAX_SCALE, MIN_SCALE};
use crate::config_computer::KeyboardModeChoice;
use crate::content::{is_m3u, playlist_files};
use crate::cores_ui::text::labeled;
use crate::custom::{machine_input, machine_ports};
use crate::egui_layer::EguiLayer;
use crate::game_identity::{StateLoad, state_load_plan};
use crate::game_options::{GameOptions, LoadedGameOptions};
use crate::gamepad::{GamepadNotice, GamepadSettings, NavKey, PadBackend, PadMap, UnrecognizedPad};
use crate::hotkeys::{HotkeyAction, SpeedState, core_fast_forward_ratio, step_slot};
use crate::keyboard::{KeyMap, PadStyle, is_computer_profile, profile_key_for};
use crate::lang::{self, Lang, Message, Tr};
use crate::launch_firmware::{GameFacts, LaunchVariables, is_added_disc_machine, launch_variables};
use crate::launch_prepare::{
    ContentInput, DiscNotice, PreparedGame, ResolvedLaunch, launch_info, resolve_launch,
};
use crate::pad_mode::{PAD_PORTS, PadMode};
use crate::shutdown;
use crate::ui::{
    self, AddedDiskView, CaptureOutcome, ComputerView, ConfirmLoad, CopyKind, DisksView,
    EightBitView, Featured, JoyportView, LaunchView, OsdLevel, Overlay, StateAction, StatePicture,
    StatsView, UiAction, UiData, apply_capture, profile_map, text,
};
use crate::{KeyboardInput, LaunchOptions, ScalingChoice, Screen, SyncChoice, UiError};

const SRAM_FLUSH_INTERVAL: Duration = Duration::from_secs(10);
/// Frames emulated before a `--screen` capture when `--frames` is absent.
const DEFAULT_SCREEN_FRAMES: u64 = 30;
/// egui passes rendered before a `--screen` capture (window auto-sizing needs a couple of passes).
const SCREEN_CAPTURE_PASSES: u32 = 4;
/// The initial window is grown (by whole scale steps) up to this size so the menu fits.
const MIN_WINDOW: (u32, u32) = (640, 480);
/// Kept free around the window a game starts in: borders, title bar, menu bar or task bar (logical pixels).
const SCREEN_MARGIN: (u32, u32) = (16, 80);

/// What a hosted game hands back to the library.
pub(crate) struct Detached {
    pub window: Option<GlWindow>,
    pub egui: Option<EguiLayer>,
    pub config: crate::Config,
    pub error: Option<UiError>,
    /// The game asked to be started again (library only).
    pub restart: Option<Restart>,
    /// The pad backend, kept by the library for the next game (gilrs is opened once per session).
    pub gamepad: Option<PadBackend>,
    /// Unrecognized pads plugged in during the game: the library offers « Configurer » for them.
    pub unrecognized_pads: Vec<UnrecognizedPad>,
}

/// What is drawn over the game in one frame, in the language of the configuration.
pub(crate) fn game_frame(
    ctx: &egui::Context,
    overlay: &mut Overlay,
    data: &UiData<'_>,
    vkbd: Option<&mut VirtualKeyboard>,
) -> Vec<UiAction> {
    lang::set(ctx, data.config.language());
    let actions = ui::show(ctx, overlay, data);
    if let Some(vkbd) = vkbd {
        vkbd.show(ctx);
    }
    actions
}

// For the tests with the mock core, which only builds on Unix.
#[cfg(all(test, unix))]
impl App {
    pub(crate) fn set_game_scope(&mut self, this_game_only: bool) {
        self.game_scope = this_game_only;
    }

    /// Input mode and virtual keyboard of the session; `None`: no computer session.
    #[cfg(all(test, unix))]
    pub(crate) fn session(&self) -> Option<(KeyboardMode, String)> {
        let c = self.computer.as_ref()?;
        Some((c.mode, c.vkbd.layout_id()))
    }

    #[cfg(all(test, unix))]
    pub(crate) fn switch_keyboard_mode(&mut self) {
        self.toggle_keyboard_mode();
    }

    /// Those keys held for one frame of the core.
    pub(crate) fn frame_with_keys(&mut self, keys: &[KeyCode]) {
        let session = self.computer.as_mut().expect("a computer session");
        for key in keys {
            session.on_key(*key, true, false, None, &mut self.keyboard);
        }
        self.run_core_frame().unwrap();
    }

    /// Option keys shown first.
    pub(crate) fn featured_keys(&self) -> &[String] {
        self.featured.as_ref().map_or(&[], |f| &f.keys)
    }

    /// Everything said on the screen so far.
    pub(crate) fn said(&self) -> String {
        self.overlay.osd.history_text()
    }

    pub(crate) fn plays_arcade(&self) -> bool {
        self.arcade
    }

    pub(crate) fn emulator(&mut self) -> &mut Emulator {
        &mut self.emulator
    }

    pub(crate) fn add_disk_from_menu(&mut self, path: PathBuf) -> Option<&str> {
        self.add_disk(path);
        self.overlay.notice()
    }

    pub(crate) fn can_reset_disks(&mut self) -> bool {
        self.refresh_disks();
        self.disks_view.as_ref().is_some_and(|d| d.can_reset) || self.kept_copy().is_some()
    }

    /// As for a core that writes save files of its own beside the copies.
    #[cfg(test)]
    pub(crate) fn set_core_saves(&mut self, files: CoreGameFiles) {
        self.core_files = Some(files);
    }

    /// As a DOS core: the mock core is not one.
    #[cfg(test)]
    pub(crate) fn pretend_dos(&mut self) {
        self.dos = true;
    }

    pub(crate) fn messages(&self) -> Vec<String> {
        self.overlay.osd.history().map(|e| e.text.clone()).collect()
    }

    /// « Charger l'état » of the menu, or the shortcut; what is said since the launch, newest first.
    pub(crate) fn ask_to_load(&mut self, from_menu: bool) -> (bool, Vec<String>) {
        let loaded = self.request_load_state(from_menu);
        (loaded, self.messages())
    }

    /// The menu, although nothing can draw it here.
    pub(crate) fn open_menu(&mut self) {
        self.menu_without_window = true;
        self.open_screen(Screen::Menu);
    }

    /// Keys pressed in the menu, drawn by `screen`; what they ask for is done. The pictures seen at the end, with their
    /// last pixel.
    pub(crate) fn press_in_menu(
        &mut self,
        screen: &ui::tests::Fixture,
        keys: &[egui::Key],
    ) -> Vec<(egui::Vec2, egui::Color32)> {
        let keys = keys.iter().copied().map(Some);
        let mut seen = Vec::new();
        for key in [None, None].into_iter().chain(keys).chain([None]) {
            let key = if key == Some(egui::Key::Escape) {
                self.go_back();
                None
            } else {
                key
            };
            let data = UiData {
                states_refused: self.emulator.is_unprotected(),
                slot: self.slot,
                slots: &self.slots,
                picture: self.picture.as_ref(),
                ..screen.data(0)
            };
            let (actions, pictures) = screen.press(&mut self.overlay, &data, key);
            seen = pictures;
            for action in actions {
                match action {
                    UiAction::Resume => self.close_overlay(),
                    UiAction::State(action) => self.state_action(action),
                    other => panic!("not a state row: {other:?}"),
                }
            }
        }
        seen
    }

    /// The save and load keys of the config; what they said.
    pub(crate) fn try_states(&mut self) -> Vec<String> {
        let keys = [
            self.options.config.hotkeys.save_state,
            self.options.config.hotkeys.load_state,
        ];
        for code in keys {
            let action = self.options.config.hotkeys.action_for(code);
            self.state_hotkey(action.expect("bound"));
        }
        self.messages()
    }
}

/// Why a hosted game ends to be started again by the library.
#[derive(Debug, Clone, PartialEq, Eq)]
// One at a time: the size difference between variants costs nothing.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Restart {
    /// Options that need a restart.
    Plain,
    /// « Réinitialiser les disquettes »: delete `<saves_core_dir>/<game>.disks` first.
    ResetDisks {
        saves_core_dir: PathBuf,
        /// Folder actually used by this session (`<game> (n).disks` for a same-name game). `None` (nothing copied,
        /// or a temporary copy): no folder of disks is touched, none is guessed from the name of the game.
        work_dir: Option<PathBuf>,
        /// Save files the core wrote for this game (`game_saves`, design v3.0 §3.5.3); `None` when the core
        /// declares none or the game has no content name.
        core_files: Option<CoreGameFiles>,
        /// Files of the player the game was made from: without them, a copy may be the last one.
        originals: Vec<PathBuf>,
        /// Copies of unknown origin that the player was told he loses ([`last_copies`]).
        told: Vec<String>,
    },
}

/// Files of `reset_core_game_files`: folder given to the core for this game (`GameIdentity::core_save_dir`, never
/// `<saves>/<core_id>` rebuilt here), name of the content handed to the core, `game_saves` patterns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoreGameFiles {
    pub dir: PathBuf,
    pub content_name: String,
    pub patterns: Vec<String>,
    /// Marker written by the reset when the core has a `save_family`, so that the next launch does not adopt
    /// another core's memory card again (`content::no_adopt_marker`).
    pub adopt_marker: Option<PathBuf>,
}

/// A reset that stopped.
#[derive(Debug)]
pub(crate) struct ResetFailed {
    /// The floppies were already reset.
    pub disks_reset: bool,
    pub error: emu_runtime::RuntimeError,
}

impl Restart {
    /// [`Self::apply`] for the host: deletes, then `Some` with what to tell the player, through `clean`, when the
    /// reset failed. The game is then not started again.
    pub(crate) fn reset_and_report(
        &self,
        title: &str,
        clean: impl Fn(&Message) -> Message,
    ) -> Option<Message> {
        let reset = matches!(self, Self::ResetDisks { .. });
        // The runtime looks at the copies again, once no other window uses them.
        if self.may_lose_the_last_copy() {
            let message = clean(&text::reset_failed(title, &text::ORIGINAL_MISSING.into()));
            tracing::warn!("{}", message.log());
            return Some(message);
        }
        match self.apply() {
            Ok(_) => {
                if reset {
                    tracing::info!("disks reset");
                }
                None
            }
            Err(ResetFailed { disks_reset, error }) => {
                let why = crate::ui::text::preparation_error(&error);
                let message = clean(&if disks_reset {
                    text::reset_partly_failed(title, &why)
                } else {
                    text::reset_failed(title, &why)
                });
                tracing::warn!("{}", message.log());
                Some(message)
            }
        }
    }

    /// A file of the player that was copied is gone, or nothing tells which one it was, and the player was not told.
    fn may_lose_the_last_copy(&self) -> bool {
        let Self::ResetDisks {
            work_dir,
            originals,
            told,
            ..
        } = self
        else {
            return false;
        };
        let told = |dir: &PathBuf| {
            emu_runtime::work_folder_sources(dir)
                .and_then(last_copies)
                .is_some_and(|names| names.iter().all(|n| told.contains(n)))
        };
        !originals_there(originals) || !work_dir.as_ref().is_none_or(told)
    }

    /// Deletes the working copies of the game and the save files the core wrote for it (`ResetDisks` only). The
    /// core must be unloaded. `true` when something was deleted.
    pub(crate) fn apply(&self) -> Result<bool, ResetFailed> {
        match self {
            Restart::Plain => Ok(false),
            Restart::ResetDisks {
                saves_core_dir,
                work_dir,
                core_files,
                told,
                ..
            } => {
                // First: a refusal (another window) must leave everything in place.
                let copies =
                    match work_dir {
                        Some(dir) => emu_runtime::reset_work_dir(saves_core_dir, dir, told)
                            .map_err(|error| ResetFailed {
                                disks_reset: false,
                                error,
                            })?,
                        None => false,
                    };
                let files = match core_files {
                    Some(f) => {
                        emu_runtime::reset_core_game_files(&f.dir, &f.content_name, &f.patterns)
                    }
                    None => Ok(Vec::new()),
                };
                for path in files.as_deref().unwrap_or_default() {
                    tracing::info!("save of the core deleted: {}", text::shown_file_name(path));
                }
                if let Some(marker) = core_files.as_ref().and_then(|f| f.adopt_marker.as_ref()) {
                    if let Some(parent) = marker.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if let Err(e) = std::fs::write(marker, b"") {
                        tracing::warn!(
                            "marker that keeps a memory card from being copied again not written: {e}"
                        );
                    }
                }
                let deleted_files = !files
                    .map_err(|error| ResetFailed {
                        disks_reset: copies,
                        error,
                    })?
                    .is_empty();
                Ok(copies || deleted_files)
            }
        }
    }
}

/// Whether every one of these files is still there, the disks a playlist lists included.
pub(crate) fn originals_there(originals: &[PathBuf]) -> bool {
    let there = |path: &PathBuf| path.metadata().is_ok();
    originals.iter().all(|path| {
        there(path)
            && (!is_m3u(path) || playlist_files(path).is_some_and(|disks| disks.iter().all(there)))
    })
}

/// The copies of a folder that only the player can give up, for the question to name them: their origin is unknown.
/// `None`: nothing may be deleted, a file they were made from is gone.
pub(crate) fn last_copies(folder: FolderSources) -> Option<Vec<String>> {
    let there = originals_there(&folder.game) && originals_there(&folder.added);
    there.then_some(folder.unknown)
}

/// Pad polling period while nothing else wakes the loop (paused game, open menu): gilrs does not wake winit.
const PAD_POLL_INTERVAL: Duration = Duration::from_millis(16);

/// Polling period while the backend exists but no pad is plugged in (hotplug detection only).
const PAD_IDLE_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Loop wake-up period for the pad backend: fast with a pad attached, slow otherwise.
pub(crate) fn pad_poll_interval(has_pad: bool) -> Duration {
    if has_pad {
        PAD_POLL_INTERVAL
    } else {
        PAD_IDLE_POLL_INTERVAL
    }
}

/// Opens the pad backend for `run` or the library. On failure the app goes on with the keyboard alone and the
/// returned notice is shown once.
pub(crate) fn open_gamepad(
    allowed: bool,
    config: &crate::Config,
) -> (Option<PadBackend>, Option<Tr>) {
    match crate::gamepad::open_backend(allowed, &config.input.gamepad) {
        Ok(pad) => (pad, None),
        Err(e) => {
            tracing::warn!("controllers not available: {e}");
            (None, Some(text::GAMEPAD_UNAVAILABLE))
        }
    }
}

/// The game's input backend plus the pad, OR-combined (the pad never replaces the keyboard).
struct WithPad<'a> {
    inner: &'a mut dyn InputBackend,
    pad: Option<&'a mut PadBackend>,
}

impl InputBackend for WithPad<'_> {
    fn poll(&mut self, frame_index: u64, state: &mut InputFrame) {
        self.inner.poll(frame_index, state);
        if let Some(pad) = &mut self.pad {
            pad.poll(frame_index, state);
        }
    }
}

/// Mouse wheel: pixels per notch for touchpads reporting pixel deltas.
const WHEEL_PIXELS_PER_NOTCH: f64 = 40.0;

/// By its extension, one that only a CD has.
fn is_cd(image: &Path) -> bool {
    image.extension().is_some_and(|ext| {
        crate::library::DISC_CONTENTS
            .iter()
            .any(|cd| ext.eq_ignore_ascii_case(cd))
    })
}

/// Most images listed by « ajouter une image du même dossier ».
const MAX_ADDABLE: usize = 64;

// Field order is the drop order: egui painter, window/context (with its renderer), then the emulator
// (ADR 0008). The painter is also destroyed explicitly while its context is alive (`teardown`).
pub(crate) struct App {
    egui: Option<EguiLayer>,
    window: Option<GlWindow>,
    emulator: Emulator,
    pacer: Option<Pacer>,
    keyboard: KeyboardInput,
    /// Pad backend (ADR 0016), next to the keyboard; `None` without pad support or with `--no-gamepad`.
    gamepad: Option<PadBackend>,
    /// PS + R2 held on the previous poll (fast-forward is a held action).
    pad_fast_forward: bool,
    /// Unrecognized pads plugged in during the game (toast shown), handed back to the library by `detach`.
    unrecognized_pads: Vec<UnrecognizedPad>,
    /// The active keymap binds Ctrl/Alt/Super to a button: Ctrl/Alt shortcuts are disabled.
    modifier_bound: bool,
    /// Ctrl held (tracked from `ModifiersChanged`); enables the F-key-free shortcuts.
    ctrl: bool,
    /// Alt held (Alt+Enter = fullscreen).
    alt: bool,
    options: LaunchOptions,
    audio: AudioOutput,
    error: Option<UiError>,
    core_id: String,
    style: PadStyle,
    /// Key of the keyboard profile (core id, plus system suffix on multi-system cores).
    profile: String,
    speed: SpeedState,
    slot: u8,
    next_flush: Instant,
    fullscreen: bool,
    pub(crate) overlay: Overlay,
    /// What each slot holds; refreshed when the menu opens and after a save.
    slots: Vec<StateSlot>,
    /// Picture of the state in `slot`, from the same read as `slots[slot]` ([`Self::refresh_slot`]).
    picture: Option<StatePicture>,
    core_options: Vec<CoreOption>,
    categories: Vec<CoreOptionCategory>,
    config_dirty: bool,
    fps: FpsMeter,
    /// `--screen` / `--dump-window`: egui passes left before capturing and quitting; emulation is stopped.
    finishing: Option<u32>,
    /// Next repaint wanted by egui or the OSD while the game is not driving redraws.
    ui_repaint_at: Option<Instant>,
    /// Launched from the library: the window belongs to the host and quitting returns to the library.
    hosted: bool,
    /// Hosted game over (quit, core shutdown, error): the host detaches the window and drops the game.
    ended: bool,
    restart: Option<Restart>,
    /// Computer system (ADR 0015): host key, machine keyboard, mouse, virtual keyboard.
    computer: Option<ComputerSession>,
    withheld: Withheld,
    /// Console: the host key is held (it acts as Ctrl for the 1.0 shortcuts).
    host_held: bool,
    game_options: LoadedGameOptions,
    game_options_path: PathBuf,
    game_options_dirty: bool,
    /// Core option changes go to this game's options.
    pub(crate) game_scope: bool,
    /// Global overrides + frontend defaults: what a game override is compared with.
    frontend_options: Vec<(String, String)>,
    /// Those of an added machine, also in `frontend_options`: its defaults, above those of the core.
    machine_options: BTreeMap<String, String>,
    /// [`crate::custom::shared_options`].
    shared_options: BTreeSet<String>,
    /// Options of this machine above the global overrides ([`crate::launch_firmware::imposed_options`]).
    pub(crate) imposed_options: Vec<(String, String)>,
    /// Board settings that turn arcade free play on: above the defaults, under the settings of the user.
    free_play: BTreeMap<String, String>,
    disks_view: Option<DisksView>,
    /// Copies whose origin is unknown: named by the question before a reset.
    pub(crate) last_copies: Vec<String>,
    working_copy: bool,
    /// The files the game was launched with (disk menu: « ajouter une image du même dossier »).
    content_files: Vec<PathBuf>,
    /// The folder of a game folder, which `content_files` does not have.
    game_folder: Option<PathBuf>,
    /// Save files of the core deleted with the working copies (« Réinitialiser »).
    core_files: Option<CoreGameFiles>,
    states_warned: bool,
    /// [`Self::advise_cache`] has nothing more to say; the library sets it for a session that was told already.
    pub(crate) cache_advice_given: bool,
    /// Room taken by the copies made before the load, when it is over the limit: the emulator only knows of its own.
    prepared_over_limit: Option<u64>,
    /// Tests: the overlay opens although nothing can draw it here.
    #[cfg(test)]
    pub(crate) menu_without_window: bool,
    /// Core reading DOS game folders (dosbox_pure): boot program and reset entries of the menu.
    dos: bool,
    /// The core reads the sticks (`cores.toml` `analog`, ADR 0016 amended; DualShock mode for `pad_devices`).
    analog: bool,
    /// `cores.toml` `pad_devices` of the core (PlayStation): the menu offers « Manette : Numérique / DualShock ».
    pad_devices: Option<PadDevices>,
    /// Current pad mode on ports 0 and 1; `None` without `pad_devices`.
    pad_mode: Option<PadMode>,
    /// Names the core gave to the buttons of its pad (the keys screen shows them for a generic pad).
    pad_names: Vec<(emu_runtime::JoypadButton, String)>,
    /// The game belongs to a custom system: the names of the buttons are kept in the cache at the end.
    custom_system: bool,
    /// The core plays on a private copy of a single file.
    private_content: bool,
    featured: Option<Featured>,
    soundfont_hint: bool,
    /// System of CDs (`disc = true`): the disk menu and its messages say « CD ».
    disc: bool,
    /// Keys of the « Cassette » menu (`cores.toml` `actions`).
    tape_actions: CoreActions,
    /// CPC / C64 entries of the menus.
    eightbit: EightBitView,
    /// The core's fast-forward request forbids the user's toggle (`inhibit_toggle`).
    fast_load_inhibit: bool,
    /// A game of the arcade machine: the keys screen and the help say how to insert a coin.
    arcade: bool,
    /// Launch witness, removed when the game ends cleanly. Last field on purpose: it is dropped after the
    /// emulator, whose unload (saves, `retro_unload_game`) is part of the clean end.
    _launch_marker: Option<crate::crash_guard::LaunchMarker>,
}

struct FpsMeter {
    since: Instant,
    frames_at: u64,
    fps: f64,
}

impl FpsMeter {
    fn update(&mut self, now: Instant, frames: u64) {
        let elapsed = now.duration_since(self.since);
        if elapsed >= Duration::from_secs(1) {
            #[allow(clippy::cast_precision_loss)] // frame counts are far below 2^52
            let n = frames.saturating_sub(self.frames_at) as f64;
            self.fps = n / elapsed.as_secs_f64();
            self.since = now;
            self.frames_at = frames;
        }
    }
}

/// Window size in logical pixels: height = `base_height × scale`, width from the display aspect (like the
/// renderer), so there are no black bars at the initial size.
fn window_size(base_height: u32, aspect: f32, scale: u32) -> (u32, u32) {
    // A core announcing an absurd aspect must not produce a gigantic window.
    let aspect = if aspect.is_finite() {
        aspect.clamp(0.25, 4.0)
    } else {
        1.0
    };
    let height = base_height.max(1).saturating_mul(scale);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to the u32 range
    let width = (f64::from(height) * f64::from(aspect))
        .round()
        .clamp(1.0, 16384.0) as u32;
    (width, height)
}

/// Initial scale: the configured one, grown until the window reaches `MIN_WINDOW` (bounded by `MAX_SCALE`).
fn initial_scale(base_height: u32, aspect: f32, wanted: u32) -> u32 {
    let mut scale = wanted.clamp(MIN_SCALE, MAX_SCALE);
    while scale < MAX_SCALE && {
        let (w, h) = window_size(base_height, aspect, scale);
        w < MIN_WINDOW.0 || h < MIN_WINDOW.1
    } {
        scale += 1;
    }
    scale
}

/// Logical size of the window a game starts in: [`initial_scale`], bounded so that the window stays on the screen
/// (`screen`: its physical size and HiDPI factor, `None` when unknown). A vertical arcade game would not otherwise.
fn start_window_size(
    base_height: u32,
    aspect: f32,
    wanted: u32,
    screen: Option<((u32, u32), f64)>,
) -> (u32, u32) {
    let scale = initial_scale(base_height, aspect, wanted);
    let asked = window_size(base_height, aspect, scale);
    let Some(((width, height), factor)) = screen else {
        return asked;
    };
    if width == 0 || height == 0 || !factor.is_finite() || factor <= 0.0 {
        return asked;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // positive and saturating
    let logical = |pixels: u32| (f64::from(pixels) / factor).round() as u32;
    let room = (
        logical(width).saturating_sub(SCREEN_MARGIN.0).max(1),
        logical(height).saturating_sub(SCREEN_MARGIN.1).max(1),
    );
    let fits = |(w, h): (u32, u32)| w <= room.0 && h <= room.1;
    if fits(asked) {
        return asked;
    }
    // A smaller scale, counted in screen pixels: a HiDPI screen has steps between two logical scales.
    // Bounded by MAX_SCALE × 8.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let largest = (f64::from(scale) * factor.min(8.0)).floor() as u32;
    let smaller = (1..=largest).rev().map(|n| {
        let (w, h) = window_size(base_height, aspect, n);
        (logical(w), logical(h))
    });
    if let Some(size) = smaller.into_iter().find(|size| fits(*size)) {
        return size;
    }
    // Not even one screen pixel for one: the same shape, as large as the room.
    let (w, h) = asked;
    let ratio = (f64::from(room.0) / f64::from(w)).min(f64::from(room.1) / f64::from(h));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // smaller than `asked`
    let shrunk = |side: u32| ((f64::from(side) * ratio).round() as u32).max(1);
    (shrunk(w), shrunk(h))
}

/// The screen the window of a game is bounded to: the primary one, else (Wayland names none) the largest known, so
/// that a game that fits keeps its size.
fn screen_to_fit(
    primary: Option<((u32, u32), f64)>,
    known: impl Iterator<Item = ((u32, u32), f64)>,
) -> Option<((u32, u32), f64)> {
    #[allow(clippy::cast_precision_loss)] // screen sizes
    let room = |((w, h), factor): ((u32, u32), f64)| w as f64 * h as f64 / (factor * factor);
    primary.or_else(|| known.max_by(|a, b| room(*a).total_cmp(&room(*b))))
}

/// Whether the game opens a computer session (keyboard, mouse, virtual keyboard): asked for, or played by the core
/// of a computer.
fn opens_computer_session(
    asked: bool,
    core_id: &str,
    system: Option<&emu_library::SystemInfo>,
    machine: Option<&AddedMachine>,
) -> bool {
    // A machine with CDs that is played with the keyboard and the mouse.
    if machine.is_some_and(|m| m.session) {
        return true;
    }
    // A CD32 shares its core with the Amiga, but it is a console.
    let disc_machine = system.is_some_and(is_added_disc_machine);
    !disc_machine && (asked || is_computer_profile(core_id))
}

/// What the launch witness records: core, system, the game's file name (never a full path), and whether the pair
/// is an untried one (a custom system whose « Ça marche chez moi » was not said).
fn launch_what(
    options: &LaunchOptions,
    core_id: &str,
    system: Option<&emu_library::SystemInfo>,
) -> crate::crash_guard::LaunchWhat {
    let untested = system.is_some_and(|s| {
        s.is_custom()
            && !options
                .config
                .custom_systems
                .works_for_me
                .contains(&format!("{core_id}@{}", s.id))
    });
    let game = options
        .content
        .first()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    crate::crash_guard::LaunchWhat {
        core: core_id.to_owned(),
        system: system.map_or_else(String::new, |s| s.id.clone()),
        game,
        untested,
    }
}

pub(crate) fn run(
    options: LaunchOptions,
    prepared: Option<PreparedGame>,
    notices: &[DiscNotice],
) -> Result<(), UiError> {
    let started = EventLoop::new()
        .map_err(|e| UiError::EventLoop(e.to_string()))
        .and_then(|event_loop| Ok((event_loop, App::build(options, prepared, false)?)));
    let (event_loop, mut app) =
        started.inspect_err(|_| crate::launch_prepare::log_disc_notices(notices))?;
    let (pad, notice) = open_gamepad(app.options.gamepad, &app.options.config);
    app.set_gamepad(pad);
    if let Some(notice) = notice {
        app.warn(notice);
    }
    app.say_disc_notices(notices);
    app.advise_cache();
    let proxy = event_loop.create_proxy();
    shutdown::set_waker(Some(Box::new(move || {
        // Only fails once the loop is gone: nothing left to wake.
        let _ = proxy.send_event(());
    })));
    let mut standalone = Standalone {
        app: Some(app),
        outcome: None,
    };
    let result = event_loop.run_app(&mut standalone);
    shutdown::set_waker(None);
    standalone.shutdown();
    result.map_err(|e| UiError::EventLoop(e.to_string()))?;
    standalone.outcome.unwrap_or(Ok(()))
}

/// Standalone window (`--core/--rom`). It owns the game so that `exiting` can unload it: on macOS, ⌘Q / « Quitter »
/// ends the process from `applicationWillTerminate` without returning from `run_app`, and the core writes some
/// files only in `retro_unload_game` (Mega CD `.brm`).
struct Standalone {
    app: Option<App>,
    outcome: Option<Result<(), UiError>>,
}

impl Standalone {
    /// Writes everything and unloads the game; idempotent (`exiting`, then again after `run_app`).
    fn shutdown(&mut self) {
        let Some(mut app) = self.app.take() else {
            return;
        };
        app.teardown();
        app.flush_sram();
        app.save_input_descriptors();
        app.save_config();
        app.log_audio_stats();
        let mut outcome = app.error.take().map_or(Ok(()), Err);
        if outcome.is_ok()
            && let Some(path) = &app.options.dump_last_frame
        {
            outcome = app.emulator.frame().write_png(path).map_err(UiError::from);
        }
        // `Drop for Emulator`: last SRAM flush, then `retro_unload_game`.
        drop(app);
        tracing::info!("game closed, saves written");
        self.outcome = Some(outcome);
    }
}

impl ApplicationHandler for Standalone {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(app) = &mut self.app {
            app.resumed(event_loop);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(app) = &mut self.app {
            app.window_event(event_loop, id, event);
        }
    }

    fn device_event(&mut self, event_loop: &ActiveEventLoop, id: DeviceId, event: DeviceEvent) {
        if let Some(app) = &mut self.app {
            app.device_event(event_loop, id, event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if shutdown::requested() {
            if !event_loop.exiting() {
                tracing::info!("stop requested: closing the game");
                event_loop.exit();
            }
            return;
        }
        if let Some(app) = &mut self.app {
            app.about_to_wait(event_loop);
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.shutdown();
    }
}

impl App {
    /// Loads the core and the game; no window yet (`resumed` creates one, or the library host lends its own
    /// through [`App::attach`]).
    ///
    /// `prepared`: the content of `options` already extracted. The witness of the launch is written here, hence after
    /// that extraction.
    pub(crate) fn build(
        mut options: LaunchOptions,
        prepared: Option<PreparedGame>,
        hosted: bool,
    ) -> Result<Self, UiError> {
        crate::launch_prepare::refuse_missing_files(&options)?;
        let core_id = core_id_from_path(&options.core);
        let prefs = crate::cores_ui::preferences(&options.config.cores);
        let typed_id = CoreId::new(&core_id);
        let (prepared, resolved) = match prepared {
            Some(game) => (Some(game.launch), game.resolved),
            None => {
                let naming = crate::content::spec_naming_the_game(
                    options.game_system.as_deref(),
                    options.spec.as_ref(),
                    &options.content,
                );
                let info = launch_info(&options);
                let mut resolved = resolve_launch(&ContentInput {
                    spec: naming.as_ref().or(options.spec.as_ref()),
                    info: info.as_ref(),
                    ..ContentInput::from(&options)
                })?;
                if let (Some(_), Some(discs)) = (naming, &options.spec) {
                    resolved.spec = discs.clone();
                }
                (None, resolved)
            }
        };
        let ResolvedLaunch {
            spec,
            identity,
            mut game_options,
            options_path: game_options_path,
            options_inherited,
            resolution_failed,
            working_copy,
            private_content,
            launch_kind,
            launch_warning,
            save_scope,
        } = resolved;
        // The game's system (library entry, else the content's extension and header for the CLI): firmware
        // table, « Réglages » section, default input mode and « CD » menu (design v6.0 §3.5).
        let game_database = options.game_system.clone().or_else(|| {
            typed_id.as_ref().and_then(|id| {
                crate::launch_firmware::content_database(&prefs, id, options.content.first())
            })
        });
        let facts = GameFacts {
            database: game_database.as_deref(),
            region: options.region,
            on_copy: crate::content::plays_a_copy(&spec, private_content),
            guessed: options.game_system.is_none(),
        };
        let no_game = spec == ContentSpec::NoGame;
        // What the core plays says which pad: the names in an archive do not (the `.bin` of a CD).
        let played = match &spec {
            ContentSpec::ArchivedDisc { disc, .. } => Some(disc.content().to_owned()),
            _ => options.content.first().map(Path::to_owned),
        }
        .unwrap_or_default();
        let LaunchVariables {
            table_system,
            system: system_info,
            firmware,
            imposed: imposed_options,
            machine,
            several_machines,
            machine_options,
            frontend: frontend_options,
            options: core_variables,
        } = launch_variables(
            &core_id,
            options.content.first(),
            facts,
            &options.dirs,
            &options.config,
            &prefs,
            &mut game_options.options,
        );
        let game_options_dirty = firmware.acknowledged_now;
        let core_variables_for_legend = core_variables.clone();
        let identity_banners =
            identity_banners(&identity, &core_id, options_inherited, resolution_failed);
        // Memory card of another core of the family (design v7.0 §2.3), before the core reads its `.srm`.
        let adopted_card = match (&typed_id, no_game) {
            (Some(id), false) => crate::content::adopt_memory_card(
                &prefs,
                id,
                &options.dirs.saves,
                &identity.save_name,
            ),
            _ => None,
        };
        let pad_devices = typed_id.as_ref().and_then(|id| prefs.pad_devices(id));
        let launch_pad = crate::pad_mode::launch_pad_mode(
            pad_devices.as_ref(),
            options.pad_device.as_deref(),
            game_options.options.input.pad_device.as_deref(),
            options
                .config
                .input
                .pad_device
                .get(&core_id)
                .map(String::as_str),
        );
        if options.pad_device.is_some() && launch_pad.is_none() {
            tracing::warn!("--pad-device has no effect: {core_id} declares no controller type");
        }
        // The witness of the launch (ADR 0025 §5) exists from here to the clean end of the game: a crash in
        // `retro_load_game` or later leaves it behind, and the next start reports it. Never blocks a launch.
        let launch_marker = crate::crash_guard::begin_launch(
            &options.dirs.cache_dir(),
            &launch_what(&options, &core_id, system_info),
        );
        let emulator_options = EmulatorOptions {
            system_dir: options.dirs.system.clone(),
            save_dir: options.dirs.saves.clone(),
            state_dir: options.dirs.states.clone(),
            assets_dir: options.dirs.assets.clone(),
            core_variables,
            cache_dir: options.dirs.cache_dir(),
            provide_vfs: typed_id.as_ref().is_some_and(|id| prefs.provides_vfs(id))
                || machine.as_ref().is_some_and(|m| m.vfs),
            restore_added_disks: true,
            core_save_scope: save_scope,
            fastforward_override: options.auto_fast_load
                && options.config.computer.auto_fast_load
                && typed_id
                    .as_ref()
                    .is_some_and(|id| prefs.fastforward_override(id)),
            variable_state_size: typed_id
                .as_ref()
                .is_some_and(|id| prefs.variable_state_size(id)),
            // Pad mode of the game (design v7.0 §2.4), then the ports of an added machine; empty = JOYPAD on every
            // port, as in 6.0.
            port_devices: machine_ports(
                launch_pad
                    .map(|(_, id)| crate::pad_mode::port_devices(id))
                    .unwrap_or_default(),
                machine.as_ref(),
            ),
            // Both for a `.7z` the emulator extracts itself. Written out: a default gate would be another one.
            archive_cache_bytes: options.config.library.archive_cache_bytes(),
            decode_gate: crate::library::decode_gate(),
            private_content,
        };
        let prepared_over_limit = prepared.as_ref().and_then(|game| game.over_limit());
        let mut emulator = match prepared {
            Some(game) => Emulator::load_prepared(&options.core, game, identity, emulator_options)?,
            None => Emulator::load_content_as(&options.core, spec, identity, emulator_options)?,
        };
        let withheld = Withheld::of(&core_id);
        withheld.apply(&mut emulator);
        // Arcade free play (design v8.5 §12), before the first image and anything done to the game.
        let free_play = typed_id.as_ref().map_or_else(BTreeMap::new, |id| {
            let of_core = options.config.core_options.get(&core_id);
            crate::arcade_free_play::apply(
                &mut emulator,
                id,
                &|key| of_core.is_some_and(|set| set.contains_key(key)),
                &|key| game_options.options.core_options.contains_key(key),
            )
        });
        let arcade = typed_id.as_ref().is_some_and(|id| {
            crate::arcade_free_play::plays_arcade(
                &prefs,
                id,
                options.game_system.as_deref(),
                options.content.first(),
            )
        });
        let dos_core = typed_id
            .as_ref()
            .is_some_and(|id| prefs.folder_policy(id).is_some());
        // A DualShock id the core did not accept (`port_devices` refused, JOYPAD kept): back to the digital pad.
        let mut pad_refused = false;
        let pad_mode = launch_pad.map(|(mode, id)| {
            if mode == PadMode::DualShock
                && !emulator.controller_types(0).iter().any(|t| t.id == id)
            {
                tracing::warn!(
                    "{core_id}: DualShock controller ({id}) refused, back to the digital controller"
                );
                pad_refused = true;
                PadMode::Digital
            } else {
                mode
            }
        });
        let featured = typed_id.as_ref().and_then(|id| {
            let mut keys = table_system
                .as_deref()
                .map(|system| prefs.featured_options(id, system))
                .unwrap_or_default();
            keys.extend(machine.iter().flat_map(|m| m.featured_options.clone()));
            let system = match &machine {
                Some(_) => system_info?.name.clone(),
                None => table_system.clone()?,
            };
            (!keys.is_empty()).then(|| Featured {
                title: Message::new(|l| text::featured_title(l, &system)),
                keys,
            })
        });
        let soundfont_hint = dos_core && !options.dirs.system.join(dos::SOUNDFONT_FILE).exists();
        let dos_first_launch = dos_core
            && emulator
                .content_name()
                .is_some_and(|n| dos::first_launch(&emulator.identity().core_save_dir, n));
        let core_files = typed_id.as_ref().and_then(|id| {
            let patterns = prefs.game_save_patterns(id);
            let content_name = emulator.content_name()?.to_owned();
            let adopt_marker = prefs.save_family(id).map(|_| {
                crate::content::no_adopt_marker(
                    &options.dirs.saves,
                    id,
                    &emulator.identity().save_name,
                )
            });
            (!patterns.is_empty() || adopt_marker.is_some()).then(|| CoreGameFiles {
                dir: emulator.identity().core_save_dir.clone(),
                content_name,
                patterns,
                adopt_marker,
            })
        });
        let audio = if options.audio && options.config.audio.enabled {
            let cfg = AudioConfig {
                latency: Duration::from_millis(u64::from(options.config.audio.latency_ms.max(1))),
                ..AudioConfig::default()
            };
            AudioOutput::open_or_null(emulator.av_info().timing.sample_rate, &cfg)
        } else {
            AudioOutput::null()
        };
        // A custom system plays with the generic pad whatever the core (ADR 0025 §11).
        let style = match system_info {
            Some(system) if system.is_custom() => PadStyle::for_system(system, &core_id),
            _ => PadStyle::detect(&core_id, &played),
        };
        let custom_system = system_info.is_some_and(|s| s.is_custom());
        let (pad_names, names_line) = crate::input_descriptors::names_at_launch(
            custom_system,
            style,
            emulator.input_descriptors(),
            &options.dirs.cache_dir(),
            &core_id,
            &text::HiddenFolders::of_launch(&options),
        );
        if let Some(line) = names_line {
            tracing::info!("{line}");
        }
        let profile = system_info.map_or_else(
            || style.profile_key(&core_id),
            |system| profile_key_for(system, style, &core_id),
        );
        let keymap = options.config.keymap_for(&profile, style);
        tracing::info!(
            "{} keys bound (profile {profile}, controller {style:?}): {}",
            keymap.bindings().len(),
            style.describe(&keymap)
        );
        if options.dump_window.is_some() || options.screen.is_some() {
            options
                .exit_after_frames
                .get_or_insert(DEFAULT_SCREEN_FRAMES);
        }
        let now = Instant::now();
        let mut overlay = Overlay::default();
        let shared_options = typed_id
            .as_ref()
            .map(|id| crate::custom::shared_options(&prefs, id))
            .unwrap_or_default();
        let system_input = machine_input(machine.as_ref(), system_info);
        let disc = system_info.is_some_and(|s| s.disc);
        let opens =
            opens_computer_session(options.computer, &core_id, system_info, machine.as_ref());
        let computer = opens.then(|| {
            let input = &game_options.options.input;
            let mode = initial_keyboard_mode(
                input.keyboard_mode,
                options.config.computer.keyboard_mode,
                system_input,
                no_game,
            );
            let added = system_info.is_some_and(|s| s.is_custom());
            let layout_id = keyboard_layout_id(&core_id, added, machine.as_ref());
            // The PC legend follows the layout the core types with (computed from the language, or chosen).
            let layout_value = typed_id
                .as_ref()
                .and_then(|id| prefs.layout_option(id))
                .and_then(|opt| emulator_layout_value(&core_variables_for_legend, &opt.option));
            let legend = input
                .extra
                .get("keyboard_layout")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .or_else(|| layout_value.map(|v| legend_for_layout_value(&v).to_owned()))
                .unwrap_or_else(|| {
                    legend_for_variant(
                        options
                            .config
                            .computer
                            .emutos_variant_or_system()
                            .as_deref(),
                    )
                    .to_owned()
                });
            let mut session = ComputerSession::new(
                options.config.hotkeys.host_key,
                KeyboardMode::from(mode),
                VirtualKeyboard::new(layout_id, &legend),
            );
            if let Some(layout) = KeyboardLayout::load(layout_id) {
                let user = options.config.computer.remap.get(layout_id);
                session.keyboard.set_remap(KeyRemap::for_layout(
                    &layout,
                    user.unwrap_or(&BTreeMap::new()),
                ));
            }
            session.auto_capture = input
                .auto_capture
                .unwrap_or(options.config.computer.auto_capture);
            session.grab_allowed = options.config.computer.grab_pointer;
            session
                .mouse
                .set_sensitivity(options.config.computer.mouse_sensitivity);
            session
        });
        let hint = if computer.is_some() {
            Message::new(|l| text::host_hint(l, options.config.hotkeys.host_key))
        } else {
            text::menu_hint(options.config.hotkeys.menu)
        };
        overlay.osd.set_language(options.config.language());
        overlay.osd.info(hint, now);
        if computer
            .as_ref()
            .is_some_and(|c| c.mode == KeyboardMode::Joystick)
        {
            overlay.osd.push(
                text::joystick_launch_hint(options.config.hotkeys.host_key),
                OsdLevel::Info,
                Duration::from_secs(8),
                now,
            );
        }
        if several_machines {
            overlay.osd.push(
                text::SEVERAL_MACHINES,
                OsdLevel::Warn,
                Duration::from_secs(10),
                now,
            );
        }
        if let Some(warning) = launch_warning {
            overlay
                .osd
                .push(warning, OsdLevel::Warn, Duration::from_secs(10), now);
        }
        if dos_first_launch {
            overlay.osd.push(
                text::DOS_FIRST_LAUNCH,
                OsdLevel::Info,
                Duration::from_secs(12),
                now,
            );
        }
        if let Some(notice) = firmware.notice {
            overlay
                .osd
                .push(notice, OsdLevel::Warn, Duration::from_secs(12), now);
        }
        if let Some(source) = adopted_card {
            overlay.osd.push(
                text::memory_card_adopted(&source),
                OsdLevel::Info,
                Duration::from_secs(8),
                now,
            );
        }
        if pad_refused {
            overlay.osd.push(
                text::PAD_MODE_REFUSED,
                OsdLevel::Warn,
                Duration::from_secs(8),
                now,
            );
        }
        for banner in identity_banners {
            overlay
                .osd
                .push(banner, OsdLevel::Warn, Duration::from_secs(12), now);
        }
        if emulator.added_disks_not_restored() {
            overlay.osd.push(
                text::ADDED_DISKS_NOT_RESTORED,
                OsdLevel::Warn,
                Duration::from_secs(10),
                now,
            );
        }
        if let Some(notice) = emulator.work_dir_notice() {
            let hidden = text::HiddenFolders::of_launch(&options);
            let computer = !private_content && !system_info.is_some_and(|s| s.is_custom());
            overlay.osd.push(
                text::work_dir_notice(notice, computer).map(|m| text::display_message(m, &hidden)),
                OsdLevel::Warn,
                Duration::from_secs(10),
                now,
            );
        }
        // A core with two drives has already filled them.
        if second_drive(&core_id).is_none()
            && let Some(disk) = game_options.options.media.last_disk.filter(|d| *d > 0)
            && let Some(mut disks) = emulator.disks()
            && let Err(e) = disks.insert(disk)
        {
            tracing::warn!(
                "disk {} not inserted again: {}",
                disk + 1,
                text::runtime_detail(&e)
            );
        }
        let game_folder = match &options.content {
            crate::GameContent::Folder { .. } => options.content.first().map(Path::to_owned),
            _ => None,
        };
        let content_files = match &options.content {
            crate::GameContent::Files(f) => f.clone(),
            crate::GameContent::NoGame | crate::GameContent::Folder { .. } => Vec::new(),
        };
        let tape_actions = typed_id
            .as_ref()
            .map(|id| prefs.actions(id))
            .unwrap_or_default();
        let joyport_core = core_id.starts_with("vice_");
        let eightbit = EightBitView {
            tape: !tape_actions.is_empty(),
            joyport: (joyport_core && !no_game).then(|| JoyportView {
                port: joyport_value(&core_variables_for_legend),
                forced: content_files
                    .first()
                    .and_then(|f| joyport_forced_by_name(f)),
            }),
            launch: (launch_kind != M3uLaunch::None && !no_game).then(|| LaunchView {
                kind: launch_kind,
                current: game_options.options.media.launch.clone(),
            }),
        };
        Ok(Self {
            egui: None,
            window: None,
            emulator,
            pacer: None,
            modifier_bound: keymap.binds_modifier(),
            keyboard: KeyboardInput::new(keymap),
            gamepad: None,
            pad_fast_forward: false,
            unrecognized_pads: Vec::new(),
            ctrl: false,
            alt: false,
            options,
            audio,
            error: None,
            core_id,
            style,
            profile,
            speed: SpeedState::default(),
            slot: 0,
            next_flush: now + SRAM_FLUSH_INTERVAL,
            fullscreen: false,
            overlay,
            slots: Vec::new(),
            picture: None,
            core_options: Vec::new(),
            categories: Vec::new(),
            config_dirty: false,
            fps: FpsMeter {
                since: now,
                frames_at: 0,
                fps: 0.0,
            },
            finishing: None,
            ui_repaint_at: None,
            hosted,
            ended: false,
            restart: None,
            withheld,
            computer,
            host_held: false,
            game_options,
            game_options_path,
            game_options_dirty,
            game_scope: false,
            frontend_options,
            machine_options,
            shared_options,
            imposed_options,
            free_play,
            disks_view: None,
            last_copies: Vec::new(),
            working_copy,
            content_files,
            game_folder,
            core_files,
            states_warned: false,
            cache_advice_given: false,
            prepared_over_limit,
            #[cfg(test)]
            menu_without_window: false,
            dos: dos_core,
            // A core with `pad_devices` reads the sticks in DualShock mode only (design v7.0 §3.5).
            analog: match pad_mode {
                Some(mode) => mode == PadMode::DualShock,
                None => typed_id.as_ref().is_some_and(|id| prefs.analog(id)),
            },
            pad_devices,
            pad_mode,
            pad_names,
            custom_system,
            private_content,
            featured,
            soundfont_hint,
            disc,
            tape_actions,
            eightbit,
            fast_load_inhibit: false,
            arcade,
            _launch_marker: launch_marker,
        })
    }

    fn log_audio_stats(&self) {
        let stats = self.audio.stats();
        tracing::info!(
            "audio stats: underruns={} dropped_samples={} stream_failed={} recoveries={}",
            stats.underruns,
            stats.dropped_samples,
            stats.stream_failed,
            stats.recoveries
        );
    }

    /// Hosted mode: takes the library's window (and egui layer) and starts pacing. The window keeps its size.
    pub(crate) fn attach(
        &mut self,
        event_loop: &ActiveEventLoop,
        window: GlWindow,
        egui: Option<EguiLayer>,
    ) {
        if let Err(e) = window.set_vsync(self.options.config.video.vsync) {
            tracing::warn!("vsync cannot be set: {e}");
        }
        let fps = self.emulator.av_info().timing.fps;
        window.window().request_redraw();
        self.window = Some(window);
        self.egui = egui;
        let mode = match self.options.config.audio.sync {
            SyncChoice::Audio => SyncMode::Audio,
            SyncChoice::Clock => SyncMode::Clock,
        };
        self.pacer = Some(Pacer::new(fps, mode, Instant::now()));
        self.apply_speed();
        event_loop.set_control_flow(ControlFlow::Poll);
    }

    /// Hosted mode, game over: SRAM and config written, window and egui handed back with the (possibly edited)
    /// configuration and the error that ended the game, if any. The emulator is dropped by the caller.
    pub(crate) fn detach(&mut self) -> Detached {
        self.release_inputs();
        self.capture(CaptureEvent::FocusLost);
        self.audio.set_paused(true);
        self.flush_sram();
        self.save_input_descriptors();
        self.save_config();
        self.save_game_options();
        self.log_audio_stats();
        self.pacer = None;
        Detached {
            window: self.window.take(),
            egui: self.egui.take(),
            config: self.options.config.clone(),
            error: self.error.take(),
            restart: self.restart.take(),
            gamepad: self.gamepad.take(),
            unrecognized_pads: std::mem::take(&mut self.unrecognized_pads),
        }
    }

    /// Gives the game the pad backend (opened by `run`, or lent by the library) with this game's map and the
    /// current settings. Presses made before the game started are dropped; connection notices are kept.
    pub(crate) fn set_gamepad(&mut self, pad: Option<PadBackend>) {
        let config = &self.options.config.input.gamepad;
        self.gamepad = pad.map(|mut pad| {
            pad.set_settings(GamepadSettings::from_config(config));
            pad.set_map(PadMap::from_config(self.style, &self.profile, config));
            pad.set_ui_capture(false);
            pad.set_analog(self.analog);
            pad.pump();
            let _ = pad.take_hotkeys();
            let _ = pad.take_nav();
            pad
        });
        self.pad_fast_forward = false;
    }

    pub(crate) fn ended(&self) -> bool {
        self.ended
    }

    #[cfg(all(test, unix))]
    pub(crate) fn pad_style(&self) -> PadStyle {
        self.style
    }

    /// OSD message shown when the game starts (BIOS warnings from the library launch).
    pub(crate) fn warn(&mut self, message: impl Into<Message>) {
        self.overlay.osd.push(
            message,
            OsdLevel::Warn,
            Duration::from_secs(6),
            Instant::now(),
        );
    }

    /// Keys, buttons and held host actions released (menu, focus lost, pause, end of game).
    fn release_inputs(&mut self) {
        self.keyboard.release_all();
        self.host_held = false;
        if let Some(c) = &mut self.computer {
            for action in c.release_all(&mut self.keyboard) {
                if action == HotkeyAction::FastForward {
                    self.speed.fast_forward = false;
                }
            }
        }
    }

    /// Pointer capture transition, applied to the window.
    fn capture(&mut self, event: CaptureEvent) {
        let Some(c) = &mut self.computer else {
            return;
        };
        let effect = c.capture_event(event);
        self.apply_capture_effect(effect);
    }

    /// Said like the other warnings of a launch; the cache only once ([`Self::advise_cache`]).
    pub(crate) fn say_disc_notices(&mut self, notices: &[DiscNotice]) {
        for notice in notices {
            self.cache_advice_given |= matches!(notice, DiscNotice::OverLimit { .. });
            self.warn(notice.message());
        }
    }

    /// The copies to keep are over the limit of the cache: said once, whether the preparation, the load or an added
    /// disk went over it.
    pub(crate) fn advise_cache(&mut self) {
        let total = self
            .emulator
            .cache_over_limit()
            .or(self.prepared_over_limit);
        let limit = self.options.config.library.archive_cache_bytes();
        if let Some(advice) = cache_advice(&mut self.cache_advice_given, total, limit) {
            self.overlay.osd.push(
                advice,
                OsdLevel::Warn,
                Duration::from_secs(12),
                Instant::now(),
            );
        }
    }

    fn apply_capture_effect(&mut self, effect: CaptureEffect) {
        let now = Instant::now();
        let (Some(c), Some(w)) = (&mut self.computer, &self.window) else {
            return;
        };
        let window = w.window();
        match effect {
            CaptureEffect::None => {}
            CaptureEffect::Grab => {
                let locked = if !c.grab_allowed {
                    None
                } else if window.set_cursor_grab(CursorGrabMode::Locked).is_ok() {
                    Some(true)
                } else if window.set_cursor_grab(CursorGrabMode::Confined).is_ok() {
                    Some(false)
                } else {
                    None
                };
                // Hidden in the fallback too: the machine draws its own pointer.
                window.set_cursor_visible(false);
                c.grab_result(locked);
                tracing::info!("mouse: {:?}", c.capture);
                let msg = if c.capture == CaptureState::Fallback {
                    text::MOUSE_FALLBACK.into()
                } else {
                    text::mouse_captured(self.options.config.hotkeys.host_key)
                };
                self.overlay.osd.info(msg, now);
            }
            CaptureEffect::Ungrab => {
                if let Err(e) = window.set_cursor_grab(CursorGrabMode::None) {
                    tracing::warn!("mouse not released: {e}");
                }
                window.set_cursor_visible(true);
                self.overlay.osd.info(text::MOUSE_RELEASED, now);
            }
        }
    }

    /// Disk menu: « ajouter une image ».
    fn add_disk(&mut self, path: PathBuf) {
        if crate::launch_prepare::refuses_added_disk(
            &self.options.dirs,
            &self.options.config,
            &self.core_id,
            &path,
        ) {
            self.overlay.set_notice(text::DOS_7Z_ADDED);
        } else {
            match self.emulator.disks().map(|mut d| d.add(&path)) {
                Some(Ok(_)) => {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.content_files.push(path);
                    self.overlay.set_notice(text::disk_added(&name));
                    self.advise_cache();
                }
                Some(Err(e)) => self
                    .overlay
                    .set_notice(self.for_user(&text::disk_error(&e))),
                None => self.overlay.set_notice(text::NO_DISK_CONTROL),
            }
        }
        self.refresh_disks();
    }

    /// Writes `game-options/<core>/<game>.toml` if something changed; an invalid file is never overwritten.
    fn save_game_options(&mut self) {
        if !std::mem::take(&mut self.game_options_dirty) {
            return;
        }
        let loaded = &self.game_options;
        match loaded.options.save(&self.game_options_path, loaded.locked) {
            Ok(()) => tracing::info!(
                "game options saved: {}",
                text::shown_file_name(&self.game_options_path)
            ),
            Err(e) => {
                tracing::warn!("game options not saved: {e}");
                let msg = if loaded.locked {
                    text::GAME_OPTIONS_LOCKED.into()
                } else {
                    text::game_options_failed(&e)
                };
                self.overlay.osd.error(msg, Instant::now());
            }
        }
    }

    /// What « reset » throws away, `None` when there is nothing to reset (design v8.6 section 5.5).
    pub(crate) fn kept_copy(&self) -> Option<CopyKind> {
        // DOS has its own entry, and nothing of a temporary session is kept.
        let kept = self.hosted && !self.dos && !self.emulator.is_unprotected();
        if !kept || !self.emulator.has_kept_copy() {
            return None;
        }
        Some(match (self.private_content, self.custom_system) {
            (true, _) => CopyKind::Cartridge,
            (false, true) => CopyKind::Computer,
            (false, false) => CopyKind::Official,
        })
    }

    /// Disk menu content; `None` without a disk control interface.
    fn refresh_disks(&mut self) {
        let extensions: Vec<String> = self
            .emulator
            .system_info()
            .valid_extensions
            .iter()
            .map(|e| e.to_ascii_lowercase())
            .collect();
        // The disks saved for the game are not those of a temporary session: nothing of them to reset there.
        let can_reset = self.hosted && self.working_copy && !self.emulator.is_unprotected();
        let saves_core_dir = self.options.dirs.saves.join(&self.core_id);
        let work_dir = self.emulator.work_dir();
        let orphans = work_dir.as_ref().filter(|d| d.is_dir()).map(|dir| {
            emu_runtime::orphan_copies(&saves_core_dir, dir).unwrap_or_else(|e| {
                tracing::warn!("unused copies not listed: {}", text::runtime_detail(&e));
                Vec::new()
            })
        });
        let mut content = self.content_files.clone();
        self.disks_view = self.emulator.disks().map(|mut d| {
            let current = d.current();
            let other_drive = d.other_drive();
            let added: Vec<AddedDiskView> = d
                .added()
                .into_iter()
                .map(|a| {
                    // A restored disk's source is in the list already: not proposed again.
                    content.extend(a.source.clone());
                    AddedDiskView {
                        name: a
                            .copy
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        modified: a.modified,
                        size: a.size,
                        source_missing: a.source.is_some() && !a.source_present,
                        inserted: a.index.is_some()
                            && (a.index == current || a.index == other_drive),
                        copy: a.copy,
                    }
                })
                .collect();
            DisksView {
                slots: d.slots(),
                current,
                other_drive,
                addable: addable_images(&content, &extensions),
                can_reset,
                added,
                orphans,
                disc: self.disc,
            }
        });
        self.last_copies = work_dir
            .as_deref()
            .and_then(emu_runtime::work_folder_sources)
            .map_or_else(Vec::new, |folder| folder.unknown);
    }

    pub(crate) fn forget_disk(&mut self, copy: &Path, delete: bool) {
        let name = copy
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let result = self
            .emulator
            .disks()
            .map(|mut d| d.forget_added(copy, delete));
        match result {
            Some(Ok(())) => {
                tracing::info!("added disk removed: {name}");
                self.overlay.end_disk_dialog();
                self.overlay.set_notice(if delete {
                    text::disk_copy_deleted(&name)
                } else {
                    text::disk_forgotten(&name)
                });
            }
            Some(Err(e)) => {
                tracing::warn!("added disk not removed: {}", text::runtime_detail(&e));
                self.overlay.end_disk_dialog();
                self.overlay
                    .set_notice(self.for_user(&text::disk_error(&e)));
            }
            None => self.overlay.set_notice(text::NO_DISK_CONTROL),
        }
        // Indexes after the removed disk moved down by one.
        self.reset_last_disk();
        self.refresh_disks();
    }

    /// `media.last_disk` follows the inserted disk after the list changed.
    fn reset_last_disk(&mut self) {
        let current = self.emulator.disks().and_then(|mut d| d.current());
        let media = &mut self.game_options.options.media;
        if media.last_disk.is_some() && media.last_disk != current {
            media.last_disk = current;
            self.game_options_dirty = true;
        }
    }

    /// A message about to be shown in game: one clean line, no absolute path ([`text::display_message`]).
    fn for_user(&self, message: &Message) -> Message {
        let hidden = text::HiddenFolders::of_launch(&self.options);
        message.map(|m| text::display_message(m, &hidden))
    }

    pub(crate) fn adopt_orphan(&mut self, name: &str) {
        let result = self.emulator.disks().map(|mut d| d.adopt_orphan(name));
        match result {
            Some(Ok(_)) => {
                self.overlay.end_disk_dialog();
                self.overlay.set_notice(text::disk_adopted(name));
            }
            Some(Err(e)) => {
                tracing::warn!(
                    "copy {name} not put back in the list: {}",
                    text::runtime_detail(&e)
                );
                self.overlay
                    .set_notice(self.for_user(&text::disk_error(&e)));
            }
            None => self.overlay.set_notice(text::NO_DISK_CONTROL),
        }
        self.refresh_disks();
    }

    fn clean_copies(&mut self, names: &[String]) {
        let saves_core_dir = self.options.dirs.saves.join(&self.core_id);
        let Some(dir) = self.emulator.work_dir() else {
            return;
        };
        match emu_runtime::remove_orphan_copies(&saves_core_dir, &dir, names) {
            Ok(bytes) => {
                tracing::info!("unused copies deleted: {}", names.len());
                self.overlay.end_disk_dialog();
                self.overlay
                    .set_notice(text::copies_removed(names.len(), bytes));
            }
            Err(e) => {
                tracing::warn!("unused copies not cleaned up: {}", text::runtime_detail(&e));
                let shown = self.for_user(&text::clean_failed(&text::runtime_reason(&e)));
                self.overlay.set_notice(shown);
            }
        }
        self.refresh_disks();
    }

    fn computer_view(&self) -> Option<ComputerView> {
        let c = self.computer.as_ref()?;
        Some(ComputerView {
            mode: c.mode,
            auto_capture: c.auto_capture,
            sensitivity: self.options.config.computer.mouse_sensitivity,
            host_key: self.options.config.hotkeys.host_key,
        })
    }

    pub(crate) fn insert_disk(&mut self, index: Option<u32>) {
        let now = Instant::now();
        let Some(mut disks) = self.emulator.disks() else {
            self.overlay.osd.push(
                text::NO_DISK_CONTROL,
                OsdLevel::Warn,
                Duration::from_secs(3),
                now,
            );
            return;
        };
        let result = match index {
            Some(i) => disks.insert(i).map(|()| i),
            None => disks.insert_next(),
        };
        match result {
            Ok(i) => {
                let slots = disks.slots();
                if let Some(slot) = slots.iter().find(|s| s.index == i) {
                    let inserted =
                        Message::new(|l| text::media_inserted(l, self.disc, slot, slots.len()));
                    self.overlay.osd.info(inserted, now);
                }
                if self.game_options.options.media.last_disk != Some(i) {
                    self.game_options.options.media.last_disk = Some(i);
                    self.game_options_dirty = true;
                }
            }
            Err(e) => {
                let shown = self.for_user(&text::disk_error(&e));
                self.overlay.osd.error(shown, now);
            }
        }
    }

    fn toggle_keyboard_mode(&mut self) {
        let Some(c) = &mut self.computer else {
            return;
        };
        let mode = c.toggle_mode(&mut self.keyboard);
        let (choice, msg) = match mode {
            KeyboardMode::Keyboard => (KeyboardModeChoice::Keyboard, text::MODE_SWITCHED_KEYBOARD),
            KeyboardMode::Joystick => (KeyboardModeChoice::Joystick, text::MODE_SWITCHED_JOYSTICK),
        };
        self.game_options.options.input.keyboard_mode = Some(choice);
        self.game_options_dirty = true;
        self.overlay.osd.info(msg, Instant::now());
    }

    /// « Cassette » (design v5.0 §2.3): the core's key is held a few frames once the game runs again.
    fn tape(&mut self, action: TapeAction) {
        let Some(key) = tape_key(&self.tape_actions, action) else {
            return;
        };
        self.emulator.pulse_key(key, PULSE_FRAMES);
        let msg = match action {
            TapeAction::Play => text::TAPE_PLAYING,
            TapeAction::Stop => text::TAPE_STOPPED,
            TapeAction::Rewind => text::TAPE_REWOUND,
        };
        self.overlay.osd.info(msg, Instant::now());
    }

    /// « Port joystick » (design v5.0 §2.5): applied by the core at its next variable update, kept for this game.
    fn toggle_joyport(&mut self) {
        let Some(joy) = &mut self.eightbit.joyport else {
            return;
        };
        if joy.forced.is_some() {
            return;
        }
        let next = toggle_joyport(if joy.port == 1 { "1" } else { "2" });
        if let Err(e) = self.emulator.set_option(JOYPORT_OPTION, next) {
            let shown = self.for_user(&Message::new(|l| text::option_failed(l, &e)));
            self.overlay.osd.error(shown, Instant::now());
            return;
        }
        joy.port = if next == "1" { 1 } else { 2 };
        self.game_options
            .options
            .core_options
            .insert(JOYPORT_OPTION.to_owned(), next.to_owned());
        self.game_options_dirty = true;
        self.save_game_options();
        if !self.core_options.is_empty() {
            self.refresh_options();
        }
        self.overlay
            .osd
            .info(text::joyport_switched(next), Instant::now());
    }

    /// « Manette : Numérique / DualShock » (design v7.0 §2.4): applied at once to ports 0 and 1, kept for this game.
    /// A device the core refuses changes nothing (OSD).
    fn toggle_pad_mode(&mut self) {
        let (Some(devices), Some(current)) = (&self.pad_devices, self.pad_mode) else {
            return;
        };
        let next = current.toggled();
        let now = Instant::now();
        let Some(&id) = devices.modes.get(next.key()) else {
            self.overlay.osd.error(text::PAD_MODE_REFUSED, now);
            return;
        };
        for port in PAD_PORTS {
            if let Err(e) = self.emulator.set_port_device(port, id) {
                tracing::debug!("port {port}: device {id} refused: {e}");
                if port == PAD_PORTS[0] {
                    self.overlay.osd.error(text::PAD_MODE_REFUSED, now);
                    return;
                }
            }
        }
        self.pad_mode = Some(next);
        self.analog = next == PadMode::DualShock;
        if let Some(pad) = &mut self.gamepad {
            pad.set_analog(self.analog);
        }
        self.game_options.options.input.pad_device = Some(next.key().to_owned());
        self.game_options_dirty = true;
        self.save_game_options();
        self.overlay
            .osd
            .info(text::pad_mode_switched(self.analog), now);
    }

    /// « Commande de démarrage… » / « Programme à lancer… »: `[media] launch` of this game, used from the next
    /// launch (the running content keeps its playlist).
    fn set_launch(&mut self, launch: String) {
        let Some(view) = &mut self.eightbit.launch else {
            return;
        };
        if let Err(e) = validate_launch(view.kind, &launch) {
            self.overlay.set_notice(e);
            return;
        }
        let value = (!launch.is_empty()).then_some(launch);
        let notice = if value.is_some() {
            text::LAUNCH_SAVED
        } else {
            text::LAUNCH_CLEARED
        };
        view.current.clone_from(&value);
        self.game_options.options.media.launch = value;
        self.game_options_dirty = true;
        self.save_game_options();
        self.overlay.set_notice(notice);
    }

    /// The core asked for fast-forward or gave it back (env 64, design v5.0 §2.4).
    fn core_fast_forward_changed(&mut self) {
        let now = Instant::now();
        match self.emulator.fastforward_override() {
            Some(o) if o.fastforward => {
                let was = self.speed.core_fast_forward_ratio.is_some();
                self.speed.core_fast_forward_ratio = Some(core_fast_forward_ratio(o.ratio));
                self.fast_load_inhibit = o.inhibit_toggle;
                if o.inhibit_toggle {
                    self.speed.fast_forward = false;
                }
                if !was {
                    self.overlay.osd.info(text::FAST_LOAD_ON, now);
                }
            }
            _ => {
                if self.speed.core_fast_forward_ratio.take().is_some() {
                    self.overlay.osd.info(text::FAST_LOAD_OFF, now);
                }
                self.fast_load_inhibit = false;
            }
        }
        self.apply_speed();
    }

    fn toggle_virtual_keyboard(&mut self) {
        if self.egui.is_none() {
            return;
        }
        let Some(c) = &mut self.computer else {
            return;
        };
        let open = !c.vkbd.is_open();
        c.vkbd.set_open(open);
        if open {
            c.keyboard.release_all();
            self.keyboard.release_all();
            self.capture(CaptureEvent::MenuOpened);
        }
        self.request_redraw();
    }

    /// Hosted only: the library starts the game again (after deleting the working copies for `ResetDisks`).
    fn restart_game(&mut self, event_loop: &ActiveEventLoop, reset_disks: bool) {
        if !self.hosted {
            return;
        }
        let restart = if reset_disks {
            match self.reset_restart() {
                Ok(restart) => restart,
                Err(why) => {
                    self.overlay.set_notice(why);
                    // The next question names what this one did not.
                    self.refresh_disks();
                    return;
                }
            }
        } else {
            Restart::Plain
        };
        self.restart = Some(restart);
        self.exit(event_loop);
    }

    /// What the library does once this game is closed, to reset its disks; refused with what to tell the player.
    pub(crate) fn reset_restart(&self) -> Result<Restart, Message> {
        let work_dir = self
            .emulator
            .work_dir_to_reset()
            .map_err(|_| Message::from(text::RESET_UNPROTECTED))?;
        let mut originals = self.content_files.clone();
        originals.extend(self.game_folder.clone());
        let restart = Restart::ResetDisks {
            saves_core_dir: self.options.dirs.saves.join(&self.core_id),
            work_dir,
            // « The other saves are kept »: nothing the core wrote beside the copy of an added game is deleted. A DOS
            // core says it erases its saves, and does whatever the machine.
            core_files: self
                .core_files
                .clone()
                .filter(|_| self.dos || (!self.custom_system && !self.private_content)),
            originals,
            told: self.last_copies.clone(),
        };
        if restart.may_lose_the_last_copy() {
            return Err(text::ORIGINAL_MISSING.into());
        }
        Ok(restart)
    }

    fn warn_states_once(&mut self) {
        // Nothing writes to a CD, except DOS: its changed files are outside the state (ADR 0018 §3). `images` has the
        // disks added from the menu; `work_dir` ignores them, and is `None` for a DOS `.zip`.
        let dos = self.dos;
        let may_change = |p: &emu_runtime::PreparedMedia| {
            dos || p.images.is_empty() || !p.images.iter().all(|i| is_cd(i))
        };
        if self.emulator.prepared_media().is_some_and(may_change)
            && !self.emulator.is_unprotected()
            && !std::mem::replace(&mut self.states_warned, true)
        {
            self.overlay.osd.push(
                text::STATES_DISKS_WARNING,
                OsdLevel::Warn,
                Duration::from_secs(8),
                Instant::now(),
            );
        }
    }

    /// Standalone: quits the program. Hosted: hands control back to the library.
    fn exit(&mut self, event_loop: &ActiveEventLoop) {
        if self.hosted {
            self.ended = true;
            self.finishing = None;
        } else {
            event_loop.exit();
        }
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: impl Into<UiError>) {
        self.error = Some(error.into());
        self.exit(event_loop);
    }

    /// egui's GL objects go before the context (ADR 0008 drop order).
    fn teardown(&mut self) {
        if let (Some(egui), Some(window)) = (&mut self.egui, &self.window) {
            egui.destroy(window);
        }
        self.egui = None;
        self.window = None;
    }

    /// End of a game of a custom system: the names the core gave to its buttons are kept (cache; never an error).
    fn save_input_descriptors(&self) {
        if !self.custom_system
            || self.options.dump_window.is_some()
            || self.options.screen.is_some()
        {
            return;
        }
        let core = &self.core_id;
        if let Err(e) = crate::input_descriptors::save(
            &self.options.dirs.cache_dir(),
            core,
            self.emulator.input_descriptors(),
        ) {
            tracing::warn!("button names not kept: {e}");
        }
    }

    pub(crate) fn flush_sram(&mut self) {
        match self.emulator.flush_sram() {
            Ok(true) => tracing::info!(
                "SRAM written: {}",
                text::shown_file_name(&self.emulator.sram_path())
            ),
            Ok(false) => {}
            Err(e) => tracing::warn!("cannot write the SRAM: {}", text::runtime_detail(&e)),
        }
    }

    /// Writes `config.toml` if something changed; a locked (invalid) file is never touched.
    fn save_config(&mut self) {
        if !std::mem::take(&mut self.config_dirty) {
            return;
        }
        let now = Instant::now();
        match self.options.config.save(&self.options.dirs.config_file) {
            Ok(()) => {
                tracing::info!("configuration saved");
                self.overlay.osd.info(text::CONFIG_SAVED, now);
            }
            Err(e) => {
                let msg = if self.options.config.is_locked() {
                    text::CONFIG_LOCKED.into()
                } else {
                    Message::new(|l| text::config_save_failed(l, &e))
                };
                self.overlay.osd.error(msg, now);
            }
        }
    }

    /// Interface in `lang` from the next frame on, saved at once; the library gets it back with the configuration.
    pub(crate) fn set_language(&mut self, lang: Lang) {
        self.options.config.ui.language = Some(lang);
        self.overlay.osd.set_language(lang);
        self.config_dirty = true;
        self.save_config();
    }

    fn effective_speed(&self) -> SpeedState {
        SpeedState {
            paused: self.speed.paused || self.overlay.is_open() || self.finishing.is_some(),
            ..self.speed
        }
    }

    /// Pushes the effective speed to the pacer, the audio device and the core.
    fn apply_speed(&mut self) {
        let now = Instant::now();
        let speed = self.effective_speed();
        if let Some(pacer) = &mut self.pacer {
            pacer.set_speed(
                speed.speed(self.options.config.speed.fast_forward_ratio),
                now,
            );
        }
        self.audio.set_paused(speed.audio_paused());
        if let Some(c) = &mut self.computer {
            c.keyboard.set_paused(self.speed.paused);
        }
        self.emulator.set_fast_forwarding(speed.core_fast_forward());
    }

    fn request_redraw(&self) {
        if let Some(w) = &self.window {
            w.window().request_redraw();
        }
    }

    fn refresh_slots(&mut self) {
        let chosen = self.read_picture();
        self.slots = (0..STATE_SLOTS)
            .map(|s| {
                if s == self.slot {
                    chosen
                } else {
                    self.emulator.state_slot(s)
                }
            })
            .collect();
    }

    /// Reads the chosen slot again, with its picture: the date and the picture shown are always those of one file.
    fn refresh_slot(&mut self) {
        let held = self.read_picture();
        if let Some(slot) = self.slots.get_mut(usize::from(self.slot)) {
            *slot = held;
        }
    }

    /// Replaces the picture by the one of the chosen slot; what this slot holds, from the same read.
    fn read_picture(&mut self) -> StateSlot {
        let (held, picture) = self.emulator.state_preview(self.slot);
        self.picture = picture.map(StatePicture::new);
        held
    }

    fn refresh_options(&mut self) {
        self.core_options = self.withheld.shown(self.emulator.options());
        self.categories = self.emulator.option_categories();
    }

    /// Without egui (GL too old for it), no screen can be opened.
    fn has_menu(&self) -> bool {
        #[cfg(test)]
        if self.menu_without_window {
            return true;
        }
        self.egui.is_some()
    }

    fn open_screen(&mut self, screen: Screen) {
        if !self.has_menu() {
            return;
        }
        if screen == Screen::VirtualKeyboard {
            if !self.computer.as_ref().is_some_and(|c| c.vkbd.is_open()) {
                self.toggle_virtual_keyboard();
            }
            return;
        }
        if !self.overlay.is_open() {
            // The game must not keep a key held, nor fast-forward, while the menu has the keyboard.
            self.release_inputs();
            self.capture(CaptureEvent::MenuOpened);
            if let Some(c) = &mut self.computer {
                c.vkbd.set_open(false);
            }
            self.speed.fast_forward = false;
            self.flush_sram();
        }
        match screen {
            Screen::Menu => {
                self.refresh_slots();
                self.refresh_disks();
            }
            Screen::CoreOptions => self.refresh_options(),
            Screen::Disks => self.refresh_disks(),
            Screen::Keys
            | Screen::Computer
            | Screen::Help
            | Screen::Journal
            | Screen::VirtualKeyboard => {}
        }
        self.overlay.open(screen);
        self.apply_speed();
        self.request_redraw();
    }

    pub(crate) fn close_overlay(&mut self) {
        self.overlay.close();
        self.save_config();
        self.save_game_options();
        self.apply_speed();
        self.request_redraw();
    }

    fn go_back(&mut self) {
        let before = self.overlay.screen();
        self.overlay.back();
        let after = self.overlay.screen();
        if before != after {
            self.save_config();
            self.save_game_options();
        }
        match after {
            None => self.close_overlay(),
            Some(Screen::Menu) if before != after => self.refresh_slots(),
            _ => {}
        }
        self.request_redraw();
    }

    fn rebuild_keyboard(&mut self) {
        let map = self.options.config.keymap_for(&self.profile, self.style);
        self.modifier_bound = map.binds_modifier();
        self.keyboard = KeyboardInput::new(map);
    }

    fn finish_capture(&mut self, key: KeyCode) {
        let Some((profile, port, button)) = self.overlay.capture() else {
            return;
        };
        let style = self.style;
        let config = &self.options.config;
        let mut map = profile_map(config, &self.profile, style, profile);
        let outcome = apply_capture(&mut map, &config.hotkeys, key, port, button);
        let notice: Message = match outcome {
            CaptureOutcome::Cancelled => text::KEYS_CANCELLED.into(),
            CaptureOutcome::Cleared => text::KEYS_CLEARED.into(),
            CaptureOutcome::Refused(action) => Message::new(|l| text::keys_refused(l, key, action)),
            CaptureOutcome::RefusedModifier => text::KEYS_REFUSED_MODIFIER.into(),
            CaptureOutcome::Bound {
                moved_from: Some(from),
            } => Message::new(|l| text::keys_moved(l, style, key, from, (port, button))),
            CaptureOutcome::Bound { moved_from: None } => {
                Message::new(|l| text::keys_bound(l, style, key, port, button))
            }
        };
        if matches!(
            outcome,
            CaptureOutcome::Cleared | CaptureOutcome::Bound { .. }
        ) {
            let profile_key = profile.key(&self.profile).to_owned();
            self.options.config.set_keymap(&profile_key, map);
            self.config_dirty = true;
            self.rebuild_keyboard();
        }
        self.overlay.end_capture(notice);
        self.request_redraw();
    }

    fn save_state(&mut self) {
        self.warn_states_once();
        let now = Instant::now();
        match self.emulator.save_state(self.slot) {
            Ok(path) => {
                tracing::info!(
                    "state {} saved ({})",
                    self.slot,
                    text::shown_file_name(&path)
                );
                let slot = self.slot;
                self.overlay
                    .osd
                    .info(Message::new(|l| text::state_saved(l, slot)), now);
            }
            Err(emu_runtime::RuntimeError::UnprotectedSession) => self.refuse_states(),
            Err(e) => {
                let shown = self.for_user(&text::state_save_failed(self.slot, &e));
                self.overlay.osd.error(shown, now);
            }
        }
        if self.overlay.is_open() {
            self.refresh_slots();
        }
    }

    /// Load of the selected slot asked from the menu (`from_menu`), a keyboard shortcut or the pad. A state that
    /// may come from another file of the same name, or write to the floppies of another game (ADR 0027), asks first
    /// (default « Non »). `true` if the state was loaded.
    fn request_load_state(&mut self, from_menu: bool) -> bool {
        // Before any question about the state.
        if self.emulator.is_unprotected() {
            self.refuse_states();
            return false;
        }
        let prefs = crate::cores_ui::preferences(&self.options.config.cores);
        let keeps_paths = CoreId::new(&self.core_id)
            .is_some_and(|id| crate::content::keeps_disk_paths(&prefs, &id));
        let doubts = match state_load_plan(
            self.emulator.state_origin(self.slot),
            self.emulator.state_work_dir(self.slot),
            keeps_paths,
        ) {
            StateLoad::Now => return self.load_state(),
            StateLoad::Ask(doubts) => doubts,
        };
        if !self.has_menu() {
            // No menu to ask in (GL too old for egui): the safe answer.
            self.overlay
                .osd
                .error(text::state_unconfirmed(doubts), Instant::now());
            return false;
        }
        if !from_menu {
            self.open_screen(Screen::Menu);
        }
        let has_disks = self.emulator.disks().is_some();
        self.overlay.ask_load_confirmation(ConfirmLoad {
            slot: self.slot,
            from_menu,
            has_disks,
            doubts,
        });
        self.request_redraw();
        false
    }

    /// « Oui, charger ».
    pub(crate) fn confirm_load_state(&mut self, slot: u8) {
        self.slot = slot;
        if self.load_state() {
            self.close_overlay();
        } else {
            self.refresh_slots();
        }
    }

    /// The save and load shortcuts, from the keyboard or the pad.
    pub(crate) fn state_hotkey(&mut self, action: HotkeyAction) {
        match action {
            HotkeyAction::SaveState => self.save_state(),
            HotkeyAction::LoadState => {
                self.request_load_state(false);
            }
            _ => {}
        }
    }

    pub(crate) fn state_action(&mut self, action: StateAction) {
        match action {
            StateAction::SelectSlot(slot) => {
                self.slot = slot;
                self.refresh_slot();
            }
            StateAction::Save => self.request_save_state(),
            StateAction::ConfirmSave(slot) => {
                self.slot = slot;
                self.save_state();
            }
            StateAction::Load => {
                self.refresh_slot();
                if self.request_load_state(true) {
                    self.close_overlay();
                }
            }
            StateAction::ConfirmLoad(slot) => self.confirm_load_state(slot),
        }
    }

    /// « Sauvegarder l'état » of the menu: asks before it replaces anything.
    fn request_save_state(&mut self) {
        // Before any question about the state.
        if self.emulator.is_unprotected() {
            self.refuse_states();
            return;
        }
        self.refresh_slot();
        if self.slots.get(usize::from(self.slot)) == Some(&StateSlot::Empty) {
            self.save_state();
        } else {
            self.overlay.ask_save_confirmation(self.slot);
        }
    }

    fn refuse_states(&mut self) {
        self.overlay.osd.error(text::STATES_REFUSED, Instant::now());
    }

    fn load_state(&mut self) -> bool {
        let now = Instant::now();
        match self.emulator.load_state(self.slot) {
            Ok(()) => {
                self.warn_states_once();
                tracing::info!("state {} loaded", self.slot);
                self.overlay
                    .osd
                    .info(Message::new(|l| text::state_loaded(l, self.slot)), now);
                true
            }
            Err(e) => {
                let shown = self.for_user(&text::state_load_failed(self.slot, &e));
                self.overlay.osd.error(shown, now);
                false
            }
        }
    }

    /// Value an option has without this game's override: imposed, else global setting, else arcade free play, else
    /// frontend default, else core default.
    fn value_without_game(&self, key: &str) -> Option<String> {
        self.imposed_options
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .or_else(|| {
                self.options
                    .config
                    .core_options
                    .get(&self.core_id)
                    .and_then(|m| m.get(key))
                    .cloned()
            })
            .or_else(|| self.free_play.get(key).cloned())
            .or_else(|| {
                // The last one wins, as in the variables of the launch.
                self.frontend_options
                    .iter()
                    .rev()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.clone())
            })
            .or_else(|| {
                self.core_options
                    .iter()
                    .find(|o| o.key == key)
                    .map(|o| o.default.clone())
            })
            .map(|value| self.withheld.allowed(key, &value).to_owned())
    }

    /// Keys of the options the core told of.
    fn announced_options(&self) -> BTreeSet<String> {
        self.core_options.iter().map(|o| o.key.clone()).collect()
    }

    /// « Réglages par défaut » for this game: no value of its own any more.
    pub(crate) fn default_game_options(&mut self) {
        self.refresh_options();
        let announced = self.announced_options();
        let keys: Vec<String> = self
            .game_options
            .options
            .core_options
            .keys()
            .filter(|k| announced.contains(*k))
            .cloned()
            .collect();
        for k in keys {
            if let Some(v) = self.value_without_game(&k) {
                self.set_option(&k, &v);
            }
        }
        self.game_options.options.core_options.clear();
        self.game_options_dirty = true;
        // Half a pair may have been left unset at the launch, the other being the player's.
        let of_core = self.options.config.core_options.get(&self.core_id);
        let free: Vec<(String, String)> = self
            .free_play
            .iter()
            .filter(|(k, _)| !of_core.is_some_and(|set| set.contains_key(*k)))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (k, v) in free {
            self.set_option(&k, &v);
        }
        self.refresh_options();
    }

    /// « Rétablir les valeurs par défaut », for the scope of the options screen.
    pub(crate) fn restore_default_options(&mut self) {
        if self.game_scope {
            return self.default_game_options();
        }
        self.refresh_options();
        // For free play the default is not the value of the core: set as such, no choice of the user remains.
        self.free_play = CoreId::new(&self.core_id)
            .map(|id| crate::arcade_free_play::free_play(&id, &self.core_options, &|_| false))
            .unwrap_or_default()
            .into_iter()
            .collect();
        let announced = self.announced_options();
        let changes: Vec<(String, String)> = self
            .core_options
            .iter()
            .filter(|o| {
                o.current != o.default
                    && !self.free_play.contains_key(&o.key)
                    && !self.machine_options.contains_key(&o.key)
            })
            .map(|o| (o.key.clone(), o.default.clone()))
            .chain(self.machine_options.clone())
            .chain(self.free_play.clone())
            .filter(|(k, _)| announced.contains(k))
            .collect();
        for (k, v) in changes {
            self.set_option(&k, &v);
        }
        // Not left to [`Self::set_option`], which keeps a choice equal to the default of this machine.
        let of_core = &mut self.options.config.core_options;
        if let Some(saved) = of_core.get_mut(&self.core_id) {
            saved.retain(|k, _| !announced.contains(k));
            if saved.is_empty() {
                of_core.remove(&self.core_id);
            }
            self.config_dirty = true;
        }
        self.refresh_options();
    }

    /// The disks as the screen shows them.
    #[cfg(all(test, unix))]
    pub(crate) fn shown_disks(&mut self) -> &crate::ui::DisksView {
        self.refresh_disks();
        self.disks_view.as_ref().expect("a drive")
    }

    /// The options as the screen shows them.
    #[cfg(all(test, unix))]
    pub(crate) fn shown_options(&mut self) -> &[CoreOption] {
        self.refresh_options();
        &self.core_options
    }

    /// The options of this game, as they will be saved.
    // For the tests with the mock core, which only builds on Unix.
    #[cfg(all(test, unix))]
    pub(crate) fn own_options(&self) -> &std::collections::BTreeMap<String, String> {
        &self.game_options.options.core_options
    }

    pub(crate) fn set_option(&mut self, key: &str, value: &str) {
        let value = self.withheld.allowed(key, value);
        if let Err(e) = self.emulator.set_option(key, value) {
            let shown = self.for_user(&Message::new(|l| text::option_failed(l, &e)));
            self.overlay.osd.error(shown, Instant::now());
            return;
        }
        if self.game_scope {
            let base = self.value_without_game(key);
            let overrides = &mut self.game_options.options.core_options;
            if base.as_deref() == Some(value) {
                overrides.remove(key);
            } else {
                overrides.insert(key.to_owned(), value.to_owned());
            }
            self.game_options_dirty = true;
            return;
        }
        // « Tous les jeux »: this game follows the global value from now on.
        if self.game_options.options.core_options.remove(key).is_some() {
            self.game_options_dirty = true;
        }
        // Free play counts as the default: the value of the core is then a choice, to be kept. Where the machines of the
        // core differ, every value is one.
        let default = self
            .free_play
            .get(key)
            .cloned()
            .or_else(|| {
                self.core_options
                    .iter()
                    .find(|o| o.key == key)
                    .map(|o| o.default.clone())
            })
            .filter(|_| !self.shared_options.contains(key));
        let saved = self
            .options
            .config
            .core_options
            .entry(self.core_id.clone())
            .or_default();
        // Only overrides are persisted, so a new core default is picked up later.
        if default.as_deref() == Some(value) {
            saved.remove(key);
        } else {
            saved.insert(key.to_owned(), value.to_owned());
        }
        if saved.is_empty() {
            self.options.config.core_options.remove(&self.core_id);
        }
        self.config_dirty = true;
    }

    fn apply_actions(&mut self, event_loop: &ActiveEventLoop, actions: Vec<UiAction>) {
        for action in actions {
            match action {
                UiAction::Resume => self.close_overlay(),
                UiAction::Reset => {
                    self.emulator.reset();
                    self.overlay.osd.info(text::RESET_DONE, Instant::now());
                    self.close_overlay();
                }
                UiAction::ChangeStartProgram => {
                    // dosbox_pure reads Shift in `retro_reset`: its boot menu shows even with an autoboot.
                    if let Some(shift) = emu_runtime::RetroKey::from_name("lshift") {
                        self.emulator.reset_with_keys(&[shift]);
                    }
                    self.overlay
                        .osd
                        .info(text::DOS_CHANGE_PROGRAM_DONE, Instant::now());
                    self.close_overlay();
                }
                UiAction::State(action) => self.state_action(action),
                UiAction::Open(screen) => self.open_screen(screen),
                UiAction::SetLanguage(lang) => self.set_language(lang),
                UiAction::Back => self.go_back(),
                UiAction::Quit => self.exit(event_loop),
                UiAction::SetOption { key, value } => {
                    self.set_option(&key, &value);
                    self.refresh_options();
                }
                UiAction::DefaultOptions => self.restore_default_options(),
                UiAction::RestoreKeys(profile) => {
                    let key = profile.key(&self.profile).to_owned();
                    self.options
                        .config
                        .set_keymap(&key, KeyMap::builtin_for(&key, self.style));
                    self.config_dirty = true;
                    self.rebuild_keyboard();
                    self.overlay.set_notice(text::KEYS_RESTORED);
                }
                UiAction::InsertDisk(i) => {
                    self.insert_disk(Some(i));
                    self.close_overlay();
                }
                UiAction::EjectDisk => {
                    if let Some(mut d) = self.emulator.disks()
                        && let Err(e) = d.eject()
                    {
                        let shown = self.for_user(&text::disk_error(&e));
                        self.overlay.osd.error(shown, Instant::now());
                    }
                    self.refresh_disks();
                }
                UiAction::AddDisk(path) => self.add_disk(path),
                UiAction::ForgetDisk { copy, delete } => self.forget_disk(&copy, delete),
                UiAction::AdoptOrphan(name) => self.adopt_orphan(&name),
                UiAction::CleanCopies(names) => self.clean_copies(&names),
                UiAction::ResetDisks => self.restart_game(event_loop, true),
                UiAction::Restart => self.restart_game(event_loop, false),
                UiAction::ToggleVirtualKeyboard => {
                    self.close_overlay();
                    self.toggle_virtual_keyboard();
                }
                UiAction::ToggleKeyboardMode => self.toggle_keyboard_mode(),
                UiAction::SetAutoCapture(on) => {
                    if let Some(c) = &mut self.computer {
                        c.auto_capture = on;
                        self.game_options.options.input.auto_capture = Some(on);
                        self.game_options_dirty = true;
                    }
                }
                UiAction::StepSensitivity(delta) => {
                    let cfg = &mut self.options.config.computer;
                    #[allow(clippy::cast_precision_loss)] // delta is -1..=1
                    let next = (cfg.mouse_sensitivity + 0.1 * delta.clamp(-1, 1) as f32).clamp(
                        crate::computer::input::MIN_SENSITIVITY,
                        crate::computer::input::MAX_SENSITIVITY,
                    );
                    cfg.mouse_sensitivity = (next * 10.0).round() / 10.0;
                    if let Some(c) = &mut self.computer {
                        c.mouse.set_sensitivity(cfg.mouse_sensitivity);
                    }
                    self.config_dirty = true;
                }
                UiAction::SetGameScope(on) => self.game_scope = on,
                UiAction::Tape(action) => {
                    self.tape(action);
                    self.close_overlay();
                }
                UiAction::ToggleJoyport => self.toggle_joyport(),
                UiAction::TogglePadMode => self.toggle_pad_mode(),
                UiAction::SetLaunch(launch) => self.set_launch(launch),
                UiAction::UnlockConfig => {
                    self.options.config.unlock();
                    self.config_dirty = true;
                    self.save_config();
                    if !self.options.config.is_locked() {
                        self.overlay.osd.info(text::UNLOCK_DONE, Instant::now());
                    }
                }
            }
        }
    }

    fn hotkey(&mut self, event_loop: &ActiveEventLoop, action: HotkeyAction, pressed: bool) {
        let now = Instant::now();
        if action == HotkeyAction::FastForward {
            if pressed && self.fast_load_inhibit {
                self.overlay.osd.info(text::FAST_FORWARD_INHIBITED, now);
                return;
            }
            if self.speed.fast_forward != pressed && pressed {
                self.overlay.osd.info(text::FAST_FORWARD_ON, now);
            }
            self.speed.fast_forward = pressed;
            self.apply_speed();
            return;
        }
        if !pressed {
            return;
        }
        match action {
            HotkeyAction::Menu => {
                if self.egui.is_some() {
                    self.open_screen(Screen::Menu);
                } else {
                    // No egui (GL too old for it): keep the phase 1 behaviour.
                    self.exit(event_loop);
                }
            }
            HotkeyAction::TogglePause => {
                self.speed.paused = !self.speed.paused;
                if self.speed.paused {
                    self.release_inputs();
                    self.flush_sram();
                }
                let msg = if self.speed.paused {
                    text::PAUSED
                } else {
                    text::RESUMED
                };
                self.overlay.osd.info(msg, now);
                self.apply_speed();
            }
            HotkeyAction::Reset => {
                self.emulator.reset();
                self.overlay.osd.info(text::RESET_DONE, now);
            }
            HotkeyAction::SaveState | HotkeyAction::LoadState => self.state_hotkey(action),
            HotkeyAction::PrevSlot | HotkeyAction::NextSlot => {
                let delta = if action == HotkeyAction::NextSlot {
                    1
                } else {
                    -1
                };
                self.slot = step_slot(self.slot, delta);
                let saved = self
                    .emulator
                    .state_info(self.slot)
                    .map(|(h, _)| text::format_unix_utc(h.created_unix));
                self.overlay
                    .osd
                    .info(text::slot_selected(self.slot, saved.as_deref()), now);
            }
            HotkeyAction::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                if let Some(w) = &self.window {
                    w.window()
                        .set_fullscreen(self.fullscreen.then_some(Fullscreen::Borderless(None)));
                }
            }
            HotkeyAction::ToggleStats => self.overlay.show_stats = !self.overlay.show_stats,
            HotkeyAction::ToggleVirtualKeyboard => self.toggle_virtual_keyboard(),
            HotkeyAction::ToggleMouseCapture => self.capture(CaptureEvent::Toggle),
            HotkeyAction::ToggleKeyboardMode => self.toggle_keyboard_mode(),
            HotkeyAction::NextDisk => self.insert_disk(None),
            HotkeyAction::FastForward => {}
        }
        self.request_redraw();
    }

    /// Drains the pad on every loop turn (also while paused or in a menu): notices, hotkeys, held
    /// fast-forward, and menu / virtual keyboard navigation.
    fn poll_gamepad(&mut self, event_loop: &ActiveEventLoop) {
        let vkbd_open = self.computer.as_ref().is_some_and(|c| c.vkbd.is_open());
        let menu_open = self.overlay.is_open();
        let Some(pad) = &mut self.gamepad else {
            return;
        };
        pad.set_ui_capture(menu_open || vkbd_open);
        pad.pump();
        let notices = pad.take_notices();
        let unrecognized = pad.take_unrecognized();
        let hotkeys = pad.take_hotkeys();
        let nav = pad.take_nav();
        let fast_forward = pad.fast_forward_held();
        let pause_on_disconnect = pad.settings().pause_on_disconnect;
        let now = Instant::now();
        // A toast only: learning needs the library's settings, which offer « Configurer » once the game ends.
        for pad in unrecognized {
            self.overlay.osd.push(
                text::gamepad_unrecognized(&pad.name),
                OsdLevel::Info,
                Duration::from_secs(6),
                now,
            );
            self.unrecognized_pads.push(pad);
            self.request_redraw();
        }
        for notice in notices {
            match notice {
                GamepadNotice::Connected { name, port } => {
                    tracing::info!("controller connected on port {port}");
                    self.overlay
                        .osd
                        .info(text::gamepad_connected(&name, port), now);
                }
                GamepadNotice::Disconnected { port } => {
                    tracing::info!("controller of port {port} disconnected");
                    let paused_now = pause_on_disconnect && !self.speed.paused && !menu_open;
                    self.overlay.osd.push(
                        if paused_now {
                            text::GAMEPAD_PAUSED.into()
                        } else {
                            text::gamepad_disconnected(port)
                        },
                        OsdLevel::Warn,
                        Duration::from_secs(4),
                        now,
                    );
                    if paused_now {
                        self.speed.paused = true;
                        self.release_inputs();
                        self.flush_sram();
                        self.apply_speed();
                    }
                }
            }
            self.request_redraw();
        }
        if fast_forward != self.pad_fast_forward {
            self.pad_fast_forward = fast_forward;
            self.hotkey(event_loop, HotkeyAction::FastForward, fast_forward);
        }
        for action in hotkeys {
            if event_loop.exiting() || self.ended {
                return;
            }
            // PS + L3: next disk on computers and on CD systems (design v7.0 §3.5; the 3DO core has no disk
            // interface: nothing to change).
            let allowed = match action {
                HotkeyAction::ToggleVirtualKeyboard => self.computer.is_some(),
                HotkeyAction::NextDisk => {
                    self.computer.is_some() || (self.disc && self.emulator.disks().is_some())
                }
                _ => true,
            };
            if !allowed {
                continue;
            }
            if self.overlay.is_open() {
                // Like the keyboard: in a menu only the menu shortcut acts (back / close).
                if action == HotkeyAction::Menu && self.overlay.capture().is_none() {
                    self.go_back();
                }
                continue;
            }
            self.hotkey(event_loop, action, true);
        }
        if nav.is_empty() || self.overlay.capture().is_some() {
            return;
        }
        for key in nav {
            let egui_key = match key {
                NavKey::Up => egui::Key::ArrowUp,
                NavKey::Down => egui::Key::ArrowDown,
                NavKey::Left => egui::Key::ArrowLeft,
                NavKey::Right => egui::Key::ArrowRight,
                NavKey::Activate => egui::Key::Enter,
                NavKey::Back => {
                    if self.overlay.is_open() {
                        self.go_back();
                    } else if let Some(c) = &mut self.computer {
                        c.vkbd.set_open(false);
                    }
                    continue;
                }
                // Only the library has tabs, « Infos » and a pane.
                NavKey::PrevTab | NavKey::NextTab | NavKey::Info | NavKey::Pane => continue,
            };
            if let Some(egui) = &mut self.egui {
                egui.inject_key(egui_key);
            }
        }
        self.request_redraw();
    }

    /// One frame of the core, with what every device gives it.
    fn run_core_frame(&mut self) -> Result<emu_runtime::FrameStatus, emu_runtime::RuntimeError> {
        let pad = self.gamepad.as_mut();
        let withheld = &self.withheld;
        match &mut self.computer {
            Some(session) => {
                let mut inputs = ComputerInputs {
                    pad: &mut self.keyboard,
                    session,
                };
                let mut all = WithPad {
                    inner: &mut inputs,
                    pad,
                };
                let mut all = WithheldInputs {
                    inner: &mut all,
                    withheld,
                };
                self.emulator.run_frame(&mut all, &mut self.audio)
            }
            None => {
                let mut all = WithPad {
                    inner: &mut self.keyboard,
                    pad,
                };
                let mut all = WithheldInputs {
                    inner: &mut all,
                    withheld,
                };
                self.emulator.run_frame(&mut all, &mut self.audio)
            }
        }
    }

    fn step(&mut self, event_loop: &ActiveEventLoop) {
        let status = match self.run_core_frame() {
            Ok(s) => s,
            Err(e) => return self.fail(event_loop, e),
        };
        if status.av_info_changed {
            if let Some(pacer) = &mut self.pacer {
                pacer.set_fps(self.emulator.av_info().timing.fps);
            }
            self.audio
                .set_input_rate(self.emulator.av_info().timing.sample_rate);
        }
        if status.fastforward_changed {
            self.core_fast_forward_changed();
        }
        let now = Instant::now();
        if status.options_changed {
            tracing::info!("core options changed by the core");
            if !self.core_options.is_empty() {
                self.refresh_options();
            }
        }
        for m in self.emulator.take_messages() {
            let level = match m.level {
                LogLevel::Error => OsdLevel::Error,
                LogLevel::Warn => OsdLevel::Warn,
                _ => OsdLevel::Info,
            };
            // Warnings and errors reach the Journal through the OSD (once).
            if level == OsdLevel::Info {
                tracing::info!("core: {}", m.text);
            }
            // The words of the core, in no language of ours.
            let message = Message::same(m.text.clone());
            self.overlay.osd.push(message, level, m.duration, now);
        }
        if status.video_updated
            && let Some(w) = &mut self.window
            && let Err(e) = w.upload_frame(self.emulator.frame())
        {
            tracing::warn!("frame upload failed: {e}");
        }
        self.fps.update(now, self.emulator.frame_count());
        self.request_redraw();
        if now >= self.next_flush {
            self.next_flush = now + SRAM_FLUSH_INTERVAL;
            self.flush_sram();
        }
        let done = self
            .options
            .exit_after_frames
            .is_some_and(|n| self.emulator.frame_count() >= n);
        if status.shutdown_requested {
            self.exit(event_loop);
        } else if done {
            self.finish(event_loop);
        }
    }

    /// `--frames` reached: quit, or first open `--screen` and render a few egui passes for `--dump-window`.
    fn finish(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(screen) = self.options.screen {
            if self.egui.is_none() {
                tracing::warn!(
                    "egui interface not available: capture without the {screen:?} screen"
                );
            }
            if let (Some(egui), Some(w)) = (&mut self.egui, &self.window) {
                egui.assume_focused(w.window());
            }
            if screen == Screen::VirtualKeyboard && self.computer.is_none() {
                tracing::warn!("virtual keyboard: not a computer system");
            }
            self.open_screen(screen);
            self.finishing = Some(SCREEN_CAPTURE_PASSES);
        } else if self.options.dump_window.is_some() {
            self.finishing = Some(1);
        } else {
            self.exit(event_loop);
            return;
        }
        self.apply_speed();
    }

    fn scaling(&self) -> Scaling {
        match self.options.config.video.scaling {
            ScalingChoice::Integer => Scaling::Integer,
            ScalingChoice::Fit => Scaling::Fit,
        }
    }

    fn stats_view(&self) -> StatsView {
        let level = self.audio.level();
        let s = self.audio.stats();
        StatsView {
            fps: self.fps.fps,
            frame: self.emulator.frame_count(),
            buffered_ms: level.map(|l| l.buffered.as_millis()),
            target_ms: level.map(|l| l.target.as_millis()),
            underruns: s.underruns,
            dropped_samples: s.dropped_samples,
            audio_status: self.audio.status(),
            recoveries: s.recoveries,
        }
    }

    /// One presented frame: egui pass → actions → `draw_frame` → egui paint → (capture) → `swap_buffers`.
    fn render(&mut self, event_loop: &ActiveEventLoop, capture: bool) {
        let now = Instant::now();
        self.overlay.osd.prune(now);
        self.ui_repaint_at = None;
        let mut actions = Vec::new();
        let mut painted = false;
        let stats = self.overlay.show_stats.then(|| self.stats_view());
        let computer_view = self.computer_view();
        let kept_copy = self.kept_copy();
        let vkbd_open = self.computer.as_ref().is_some_and(|c| c.vkbd.is_open());
        if (self.overlay.visible() || vkbd_open)
            && let (Some(egui), Some(window)) = (&mut self.egui, &self.window)
        {
            let data = UiData {
                states_refused: self.emulator.is_unprotected(),
                game: self.emulator.game_name(),
                core_id: &self.profile,
                style: self.style,
                config: &self.options.config,
                slot: self.slot,
                slots: &self.slots,
                picture: self.picture.as_ref(),
                options: &self.core_options,
                categories: &self.categories,
                hosted: self.hosted,
                stats,
                now,
                computer: computer_view.as_ref(),
                disks: self.disks_view.as_ref(),
                game_scope: self.game_scope,
                game_overrides: &self.game_options.options.core_options,
                dos: self.dos,
                featured: self.featured.as_ref(),
                soundfont_hint: self.soundfont_hint,
                eightbit: &self.eightbit,
                pad_dualshock: self.pad_mode.map(|m| m == PadMode::DualShock),
                pad_names: &self.pad_names,
                kept_copy,
                last_copies: &self.last_copies,
            };
            self.overlay.vkbd_open = vkbd_open;
            let overlay = &mut self.overlay;
            let mut vkbd = self.computer.as_mut().map(|c| &mut c.vkbd);
            let coin_keys = self.arcade.then(|| {
                let keys = data.config.keymap_for(data.core_id, data.style);
                crate::arcade_free_play::CoinKeys {
                    coin: keys.keys_for(0, emu_runtime::JoypadButton::Select),
                    start: keys.keys_for(0, emu_runtime::JoypadButton::Start),
                }
            });
            let delay = egui.run(window.window(), |ctx| {
                crate::arcade_free_play::publish(ctx, coin_keys.clone());
                actions = game_frame(ctx, overlay, &data, vkbd.as_deref_mut());
            });
            painted = true;
            let mut next = self.overlay.osd.next_expiry();
            if delay < Duration::from_secs(1) {
                let t = now + delay;
                next = Some(next.map_or(t, |n| n.min(t)));
            }
            self.ui_repaint_at = next;
        }
        self.apply_actions(event_loop, actions);

        let scaling = self.scaling();
        let aspect = self.emulator.av_info().geometry.display_aspect();
        let Some(w) = &mut self.window else {
            return;
        };
        let size = w.physical_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        if let Err(e) = w.draw_frame(size, aspect, scaling) {
            tracing::warn!("draw failed: {e}");
            return;
        }
        if painted && let Some(egui) = &mut self.egui {
            egui.paint(w);
        }
        if capture && let Some(path) = &self.options.dump_window {
            match w.capture().and_then(|f| f.write_png(path)) {
                Ok(()) => tracing::info!("window captured: {}", text::shown_file_name(path)),
                Err(e) => tracing::warn!("cannot capture the window: {}", text::runtime_detail(&e)),
            }
        }
        if let Err(e) = w.swap_buffers() {
            tracing::warn!("swap_buffers failed: {e}");
        }
    }
}

impl App {
    /// Mouse events of a computer game (not over a menu or the virtual keyboard).
    fn computer_pointer(&mut self, event: &WindowEvent) {
        let uses_mouse = self.emulator.uses_mouse();
        let Some(c) = &mut self.computer else {
            return;
        };
        let effect = match event {
            WindowEvent::MouseInput { state, button, .. } => match map_button(*button) {
                Some(b) => c.on_button(b, *state == ElementState::Pressed, uses_mouse),
                None => CaptureEffect::None,
            },
            WindowEvent::CursorMoved { position, .. } => {
                c.on_cursor_moved(position.x, position.y);
                CaptureEffect::None
            }
            WindowEvent::CursorLeft { .. } => {
                c.mouse.cursor_left();
                CaptureEffect::None
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (f64::from(*x), f64::from(*y)),
                    MouseScrollDelta::PixelDelta(p) => {
                        (p.x / WHEEL_PIXELS_PER_NOTCH, p.y / WHEEL_PIXELS_PER_NOTCH)
                    }
                };
                c.on_wheel(y, x);
                CaptureEffect::None
            }
            _ => CaptureEffect::None,
        };
        self.apply_capture_effect(effect);
    }
}

/// OSD banners of a launch (design v2.1-identite-disques §3.2): failed resolution, identity notice (homonym
/// separated, registry unusable), options inherited from the shared 2.0 name.
fn identity_banners(
    identity: &emu_runtime::GameIdentity,
    core_id: &str,
    options_inherited: bool,
    resolution_failed: bool,
) -> Vec<Message> {
    let mut out = Vec::new();
    if resolution_failed {
        out.push(text::IDENTITY_FALLBACK.into());
    }
    if let Some(notice) = &identity.notice {
        out.push(text::identity_notice(notice, identity.base_name(), core_id));
    }
    if options_inherited {
        out.push(text::options_inherited(identity.base_name()));
    }
    out
}

/// Directory entries examined at most (the folder may be huge).
const MAX_SCANNED: usize = 4096;

/// Images next to the game's files that the core accepts and that are not in the set yet (sorted, bounded).
fn addable_images(content: &[PathBuf], extensions: &[String]) -> Vec<PathBuf> {
    let Some(dir) = content.first().and_then(|f| f.parent()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .take(MAX_SCANNED)
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && !content.contains(p))
        .filter(|p| {
            p.extension().is_some_and(|e| {
                let e = e.to_string_lossy().to_ascii_lowercase();
                e != "m3u" && extensions.contains(&e)
            })
        })
        .collect();
    out.sort();
    out.truncate(MAX_ADDABLE);
    out
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let av = self.emulator.av_info();
        let base_height = av.geometry.base_height.max(1);
        let aspect = av.geometry.display_aspect();
        let size_of = |m: MonitorHandle| ((m.size().width, m.size().height), m.scale_factor());
        let screen = screen_to_fit(
            event_loop.primary_monitor().map(size_of),
            event_loop.available_monitors().map(size_of),
        );
        // Logical pixels: the window keeps the same apparent size on HiDPI screens.
        let (width, height) = start_window_size(
            base_height,
            aspect,
            self.options
                .scale
                .unwrap_or(self.options.config.video.scale),
            screen,
        );
        let size = LogicalSize::new(width, height);
        let attrs = WindowAttributes::default()
            .with_title("emu-rust")
            .with_inner_size(size);
        let attrs = crate::window_icon::with_icons(attrs);
        let fps = av.timing.fps;
        let window = match GlWindow::new(event_loop, attrs) {
            Ok(w) => w,
            Err(e) => return self.fail(event_loop, e),
        };
        if let Err(e) = window.set_vsync(self.options.config.video.vsync) {
            tracing::warn!("vsync cannot be set: {e}");
        }
        match EguiLayer::new(&window) {
            Ok(layer) => self.egui = Some(layer),
            Err(e) => tracing::warn!("egui interface not available (no menu): {e}"),
        }
        self.window = Some(window);
        let mode = match self.options.config.audio.sync {
            SyncChoice::Audio => SyncMode::Audio,
            SyncChoice::Clock => SyncMode::Clock,
        };
        self.pacer = Some(Pacer::new(fps, mode, Instant::now()));
        self.apply_speed();
        event_loop.set_control_flow(ControlFlow::Poll);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let WindowEvent::ModifiersChanged(m) = &event {
            self.ctrl = m.state().control_key();
            self.alt = m.state().alt_key();
            if let Some(c) = &mut self.computer {
                c.set_modifiers(m.state());
            }
        }
        if let WindowEvent::KeyboardInput { event: key, .. } = &event {
            let code = match key.physical_key {
                PhysicalKey::Code(c) => Some(c),
                PhysicalKey::Unidentified(_) => None,
            };
            let pressed = key.state == ElementState::Pressed;
            let host_key = self.options.config.hotkeys.host_key;
            // Whoever this release is for: the press may date from the library or from the menu.
            let finished = match (&mut self.egui, &self.window) {
                (Some(egui), Some(w)) => egui.finish_key(w.window(), &event),
                _ => false,
            };
            if self.overlay.is_open() && self.computer.is_some() && code == Some(host_key) {
                // Host key alone closes the menu it opened (its press went to the state machine before).
                if !pressed && self.overlay.capture().is_none() {
                    self.close_overlay();
                }
                return;
            }
            if self.overlay.is_open() {
                if let Some(code) = code
                    && pressed
                {
                    if self.overlay.capture().is_some() {
                        if !key.repeat {
                            self.finish_capture(code);
                        }
                        return;
                    }
                    if code == self.options.config.hotkeys.menu {
                        if !key.repeat {
                            self.go_back();
                        }
                        return;
                    }
                }
                if !finished
                    && self.overlay.capture().is_none()
                    && let (Some(egui), Some(w)) = (&mut self.egui, &self.window)
                {
                    egui.on_window_event(w.window(), &event);
                }
                self.request_redraw();
            } else if let (Some(code), Some(c)) = (code, &mut self.computer) {
                if c.vkbd.is_open() && code == KeyCode::Escape && pressed {
                    c.vkbd.set_open(false);
                    self.request_redraw();
                    return;
                }
                let outcomes = c.on_key(
                    code,
                    pressed,
                    key.repeat,
                    key.text.as_deref(),
                    &mut self.keyboard,
                );
                for outcome in outcomes {
                    match outcome {
                        KeyOutcome::Action(action, down) => self.hotkey(event_loop, action, down),
                        KeyOutcome::ToUi => {
                            if !finished
                                && let (Some(egui), Some(w)) = (&mut self.egui, &self.window)
                            {
                                egui.on_window_event(w.window(), &event);
                            }
                            self.request_redraw();
                        }
                    }
                }
            } else if let Some(code) = code {
                if code == host_key {
                    self.host_held = pressed;
                }
                let ctrl = self.ctrl || self.host_held;
                let ctrl_action =
                    modifier_shortcut(ctrl, self.alt, self.modifier_bound, pressed, code);
                if let Some(action) = ctrl_action {
                    if !key.repeat {
                        self.hotkey(event_loop, action, pressed);
                    }
                } else if let Some(action) = self.options.config.hotkeys.action_for(code) {
                    if !key.repeat {
                        self.hotkey(event_loop, action, pressed);
                    }
                } else if !key.repeat || !pressed {
                    self.keyboard.handle_key(code, pressed);
                }
            }
            return;
        }
        // Pointer events are never consumed while nothing is drawn: forwarding them would queue them forever.
        let forward = self.overlay.visible()
            || matches!(
                event,
                WindowEvent::Resized(_)
                    | WindowEvent::ScaleFactorChanged { .. }
                    | WindowEvent::Focused(_)
            );
        let vkbd_open = self.computer.as_ref().is_some_and(|c| c.vkbd.is_open());
        let forward = forward || vkbd_open;
        let mut over_ui = false;
        if forward && let (Some(egui), Some(w)) = (&mut self.egui, &self.window) {
            if egui.on_window_event(w.window(), &event) && (self.overlay.is_open() || vkbd_open) {
                w.window().request_redraw();
            }
            over_ui = vkbd_open && egui.context().is_pointer_over_egui();
        }
        if !self.overlay.is_open() && !over_ui {
            self.computer_pointer(&event);
        }
        match event {
            WindowEvent::CloseRequested => self.exit(event_loop),
            WindowEvent::Resized(size) => {
                if let Some(w) = &self.window {
                    w.resize(size);
                    w.window().request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(w) = &self.window {
                    w.scale_factor_changed();
                    w.window().request_redraw();
                }
            }
            WindowEvent::Focused(false) => {
                self.release_inputs();
                self.capture(CaptureEvent::FocusLost);
                // Not every backend sends ModifiersChanged on focus loss.
                self.ctrl = false;
                self.alt = false;
            }
            WindowEvent::RedrawRequested if self.finishing.is_none() => {
                self.render(event_loop, false);
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event
            && !self.overlay.is_open()
            && let Some(c) = &mut self.computer
        {
            c.on_device_motion(dx, dy);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(c) = &mut self.computer {
            c.flush_keys();
        }
        if self.pacer.is_none() || event_loop.exiting() || self.ended {
            return;
        }
        // Deterministic capture: render directly, without relying on RedrawRequested timing.
        if let Some(left) = self.finishing {
            let last = left <= 1;
            self.render(event_loop, last);
            if last {
                self.exit(event_loop);
            } else {
                self.finishing = Some(left - 1);
            }
            event_loop.set_control_flow(ControlFlow::Poll);
            return;
        }
        self.poll_gamepad(event_loop);
        if event_loop.exiting() || self.ended || self.pacer.is_none() {
            return;
        }
        let now = Instant::now();
        if let Some(t) = self.ui_repaint_at
            && t <= now
        {
            self.ui_repaint_at = None;
            self.request_redraw();
        }
        // The pacer caps consecutive `Run`s at MAX_BURST; the counter is only a safety net.
        for _ in 0..=MAX_BURST {
            let now = Instant::now();
            let level = self.audio.level();
            let Some(pacer) = &mut self.pacer else {
                return;
            };
            let pad_at = self
                .gamepad
                .as_ref()
                .map(|p| now + pad_poll_interval(!p.attached().is_empty()));
            let wake = |t: Instant| {
                let t = self.ui_repaint_at.map_or(t, |u| u.min(t));
                pad_at.map_or(t, |p| p.min(t))
            };
            match pacer.poll(now, level) {
                PaceDecision::Run => {
                    self.step(event_loop);
                    if event_loop.exiting() || self.finishing.is_some() || self.ended {
                        return;
                    }
                }
                PaceDecision::WaitUntil(t) => {
                    event_loop
                        .set_control_flow(ControlFlow::WaitUntil(wake(t.min(self.next_flush))));
                    return;
                }
                PaceDecision::Idle => {
                    let flow = self
                        .ui_repaint_at
                        .map_or(pad_at, |u| Some(pad_at.map_or(u, |p| p.min(u))))
                        .map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
                    event_loop.set_control_flow(flow);
                    return;
                }
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now()));
    }
}

/// Virtual keyboard and key overrides of a computer core (`data/keyboards/<id>.toml`). Only the layouts of the
/// released systems: PC, CPC and C64 come with their versions. `added`: a machine of the player, PC by default;
/// `machine`: what `cores.toml` says of it.
fn keyboard_layout_id<'a>(
    core_id: &str,
    added: bool,
    machine: Option<&'a AddedMachine>,
) -> &'a str {
    if let Some(id) = machine.and_then(|m| m.keyboard.as_deref()) {
        if KeyboardLayout::load(id).is_some() {
            return id;
        }
        tracing::warn!("{core_id}: unknown virtual keyboard {id}, that of a PC is shown");
        return "pc";
    }
    match core_id {
        "puae" | "puae2021" => "amiga",
        "dosbox_pure" => "pc",
        "cap32" => "cpc",
        "vice_x64" | "vice_x64sc" => "c64",
        "hatari" | "hatarib" | "hatari2014" => "atari_st",
        _ if added => "pc",
        _ => "atari_st",
    }
}

/// VICE option of the port the RetroPad drives (design v5.0 §2.5).
const JOYPORT_OPTION: &str = "vice_joyport";

/// `vice_joyport` among the effective core options; the core's default is port 2.
fn joyport_value(variables: &[(String, String)]) -> u8 {
    match emulator_layout_value(variables, JOYPORT_OPTION).as_deref() {
        Some("1") => 1,
        _ => 2,
    }
}

/// Launch text of this session (design v5.0 §4): `--launch` (refused when invalid: the message is the error),
/// else `[media] launch` of the game (an invalid one is ignored with a warning, the game still starts).
pub(crate) fn launch_text(
    cli: Option<&str>,
    game: &GameOptions,
    kind: M3uLaunch,
) -> Result<(Option<String>, Option<Message>), Message> {
    if let Some(text) = cli {
        validate_launch(kind, text.trim())
            .map_err(|e| Message::new(|l| labeled(l, "--launch", e.shown(l))))?;
        return Ok((Some(text.trim().to_owned()), None));
    }
    let Some(text) = game.media.launch.as_deref().map(str::trim) else {
        return Ok((None, None));
    };
    match validate_launch(kind, text) {
        Ok(()) => Ok((Some(text.to_owned()), None)),
        Err(e) => {
            tracing::warn!("[media] launch ignored: {}", e.log());
            Ok((None, Some(text::launch_ignored(&e))))
        }
    }
}

/// Value of the layout option among the effective core options (`None` when absent).
fn emulator_layout_value(variables: &[(String, String)], key: &str) -> Option<String> {
    variables
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
}

/// `[dos] start` of the game's options for a folder launched without an explicit program (« pour cette fois »
/// wins). A remembered program that left the folder is ignored (the core's menu then shows).
pub(crate) fn with_default_start(spec: ContentSpec, start: Option<&str>) -> ContentSpec {
    match spec {
        ContentSpec::Folder {
            dir,
            name,
            start: None,
        } => {
            let start = start
                .filter(|s| {
                    dos::root_executables(&dir)
                        .iter()
                        .any(|e| e.eq_ignore_ascii_case(s))
                })
                .map(str::to_owned);
            ContentSpec::Folder { dir, name, start }
        }
        other => other,
    }
}

/// Ctrl+key / Alt+Enter shortcut for a press, off while the keymap binds a modifier to a game button.
fn modifier_shortcut(
    ctrl: bool,
    alt: bool,
    modifier_bound: bool,
    pressed: bool,
    code: KeyCode,
) -> Option<HotkeyAction> {
    if modifier_bound || !pressed {
        return None;
    }
    if ctrl {
        HotkeyAction::from_ctrl_key(code)
    } else if alt && code == KeyCode::Enter {
        Some(HotkeyAction::ToggleFullscreen)
    } else {
        None
    }
}

/// What to say of copies that take `total` bytes when it is over `limit`, unless it was already `given`.
fn cache_advice(given: &mut bool, total: Option<u64>, limit: u64) -> Option<Message> {
    let total = total?;
    (!std::mem::replace(given, true)).then(|| text::copies_over_limit(total, limit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_custom_disc_machine_never_opens_a_computer_session() {
        use emu_library::{SystemInfo, SystemOrigin};
        let system = |disc, origin| {
            let mut s = SystemInfo::synthetic("cd32", "Amiga CD32", "cue", origin);
            s.disc = disc;
            s
        };
        let cd32 = system(true, SystemOrigin::Custom);
        for core in ["puae", "puae2021"] {
            assert!(
                !opens_computer_session(false, core, Some(&cd32), None),
                "{core}"
            );
            assert!(
                !opens_computer_session(true, core, Some(&cd32), None),
                "{core}"
            );
        }
        // The floppies of the Amiga, a custom cartridge machine and a core without system stay as they were.
        let floppies = system(false, SystemOrigin::Official);
        let cartridges = system(false, SystemOrigin::Custom);
        for s in [Some(&floppies), Some(&cartridges), None] {
            assert!(opens_computer_session(false, "puae", s, None));
            assert!(!opens_computer_session(false, "genesis_plus_gx", s, None));
            assert!(opens_computer_session(true, "genesis_plus_gx", s, None));
        }
        // An official CD system keeps its rule.
        let official = system(true, SystemOrigin::Official);
        assert!(opens_computer_session(
            true,
            "genesis_plus_gx",
            Some(&official),
            None
        ));
        // Played with the keyboard and the mouse, as the FM Towns.
        let towns = AddedMachine {
            session: true,
            ..AddedMachine::default()
        };
        let session = opens_computer_session(false, "geartowns", Some(&cd32), Some(&towns));
        assert!(session);
    }

    #[test]
    fn a_cache_too_small_is_said_once() {
        let mut given = false;
        assert_eq!(cache_advice(&mut given, None, 500_000_000), None);
        let advice = cache_advice(&mut given, Some(700_000_000), 500_000_000).unwrap();
        let (fr, en) = (advice.shown(Lang::Fr), advice.shown(Lang::En));
        assert!(fr.contains("(700 Mo sur 500 Mo)"), "{fr}");
        assert!(en.contains("(700 MB of 500 MB)"), "{en}");
        // A disk added later goes over it again.
        assert_eq!(
            cache_advice(&mut given, Some(800_000_000), 500_000_000),
            None
        );
    }

    #[test]
    fn identity_banners_of_a_launch() {
        let mut id = emu_runtime::GameIdentity::legacy("Game", Path::new("/s/hatari"));
        assert!(identity_banners(&id, "hatari", false, false).is_empty());
        assert_eq!(
            identity_banners(&id, "hatari", false, true),
            vec![text::IDENTITY_FALLBACK.into()]
        );
        id.notice = Some(emu_runtime::IdentityNotice::Homonym {
            first: PathBuf::from("/jeux/a/Game.st"),
            sram_copied: true,
            legacy_states: true,
        });
        let banners = identity_banners(&id, "hatari", true, false);
        assert_eq!(banners.len(), 2);
        assert!(
            banners[0]
                .shown(Lang::Fr)
                .starts_with("Deux jeux portent le même nom")
        );
        assert_eq!(banners[1], text::options_inherited("Game"));
    }

    #[test]
    fn amiga_cores_get_the_amiga_keyboard_and_its_remap() {
        use crate::computer::input::ComputerKeyboard;
        use emu_runtime::RetroKey;
        // A machine added by the user types on a PC keyboard, unless its core has its own.
        assert_eq!(keyboard_layout_id("px68k", true, None), "pc");
        assert_eq!(keyboard_layout_id("px68k", false, None), "atari_st");
        for (core, layout) in [("hatari", "atari_st"), ("puae", "amiga"), ("cap32", "cpc")] {
            assert_eq!(keyboard_layout_id(core, true, None), layout, "{core}");
        }
        assert_eq!(keyboard_layout_id("puae", false, None), "amiga");
        assert_eq!(keyboard_layout_id("puae2021", false, None), "amiga");
        assert_eq!(keyboard_layout_id("hatari", false, None), "atari_st");
        let layout = KeyboardLayout::load("amiga").unwrap();
        let key = |name| RetroKey::from_name(name).unwrap();
        let mut kb = ComputerKeyboard::default();
        kb.set_remap(KeyRemap::for_layout(&layout, &BTreeMap::new()));
        kb.handle_key(KeyCode::AltLeft, true, None);
        kb.handle_key(KeyCode::AltRight, true, None);
        assert!(kb.is_held(key("lsuper")) && kb.is_held(key("rsuper")));
        assert!(!kb.is_held(key("lalt")) && !kb.is_held(key("ralt")));
        // The user's table wins; other keys keep their positional default.
        let user = BTreeMap::from([("ContextMenu".to_owned(), "ralt".to_owned())]);
        let mut kb = ComputerKeyboard::default();
        kb.set_remap(KeyRemap::for_layout(&layout, &user));
        kb.handle_key(KeyCode::ContextMenu, true, None);
        kb.handle_key(KeyCode::KeyA, true, None);
        assert!(kb.is_held(key("ralt")) && kb.is_held(key("a")));
    }

    #[test]
    fn a_keyboard_of_an_added_machine_is_one_of_emu_rust() {
        let with = |id: &str| AddedMachine {
            keyboard: Some(id.into()),
            ..AddedMachine::default()
        };
        let id = |machine: &AddedMachine| {
            keyboard_layout_id("vice_xvic", true, Some(machine)).to_owned()
        };
        for known in ["zx_spectrum", "atari800", "thomson", "apple2", "c64"] {
            assert_eq!(id(&with(known)), known);
        }
        assert_eq!(id(&with("vic20")), "pc");
        assert_eq!(id(&AddedMachine::default()), "pc");
    }

    /// Design v5.0 §6: CPC and C64 keyboards and their `[remap]` (F1-F10 ⇒ CPC keypad, AltGr ⇒ RESTORE, `<` ⇒ £),
    /// identical on the three OSes; the positional map keeps the other keys.
    #[test]
    fn eight_bit_cores_get_their_keyboards_and_remaps() {
        use emu_runtime::RetroKey;
        assert_eq!(keyboard_layout_id("cap32", false, None), "cpc");
        assert_eq!(keyboard_layout_id("vice_x64", false, None), "c64");
        assert_eq!(keyboard_layout_id("vice_x64sc", false, None), "c64");
        let key = |name| RetroKey::from_name(name).unwrap();
        let cpc = KeyboardLayout::load("cpc").unwrap();
        let remap = KeyRemap::for_layout(&cpc, &BTreeMap::new());
        assert_eq!(remap.map(KeyCode::F1), Some(key("kp1")));
        assert_eq!(remap.map(KeyCode::F10), Some(key("kp0")));
        assert_eq!(remap.map(KeyCode::AltLeft), Some(key("lalt")));
        assert_eq!(remap.map(KeyCode::KeyQ), Some(key("q")));
        let q = cpc
            .rows
            .iter()
            .flatten()
            .find(|k| k.key == key("q"))
            .unwrap();
        assert_eq!(q.legend("fr", Lang::En), "A");
        let c64 = KeyboardLayout::load("c64").unwrap();
        let user = BTreeMap::from([("Backquote".to_owned(), "end".to_owned())]);
        let remap = KeyRemap::for_layout(&c64, &user);
        assert_eq!(remap.map(KeyCode::AltRight), Some(key("pageup")));
        assert_eq!(remap.map(KeyCode::IntlBackslash), Some(key("end")));
        assert_eq!(remap.map(KeyCode::Backquote), Some(key("end")));
        assert_eq!(remap.map(KeyCode::Escape), Some(key("escape")));
    }

    #[test]
    fn launch_text_from_cli_or_game_options() {
        let mut game = GameOptions::default();
        assert_eq!(
            launch_text(Some(" RUN\"X "), &game, M3uLaunch::Command).unwrap(),
            (Some("RUN\"X".to_owned()), None)
        );
        assert!(
            launch_text(Some("RUN"), &game, M3uLaunch::None)
                .unwrap_err()
                .log()
                .starts_with("--launch")
        );
        assert_eq!(
            launch_text(None, &game, M3uLaunch::Program).unwrap(),
            (None, None)
        );
        game.media.launch = Some("INTRO".into());
        assert_eq!(
            launch_text(None, &game, M3uLaunch::Program).unwrap(),
            (Some("INTRO".to_owned()), None)
        );
        // A hand-edited invalid text never blocks the game.
        game.media.launch = Some("A:B".into());
        let (text, warning) = launch_text(None, &game, M3uLaunch::Program).unwrap();
        assert!(text.is_none() && warning.is_some());
        assert_eq!(joyport_value(&[("vice_joyport".into(), "1".into())]), 1);
        assert_eq!(joyport_value(&[]), 2);
    }

    #[test]
    fn pad_poll_is_slow_without_pad() {
        assert_eq!(pad_poll_interval(true), PAD_POLL_INTERVAL);
        assert!(pad_poll_interval(false) > PAD_POLL_INTERVAL);
    }

    #[test]
    fn reset_disks_deletes_only_the_session_work_dir() {
        let root = tempfile::tempdir().unwrap();
        let core = root.path().join("core");
        let own = core.join("Jeu (2).disks");
        let other = core.join("Jeu.disks");
        for d in [&own, &other] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("a.st"), b"x").unwrap();
            std::fs::write(d.join(".emu-rust-disks"), b"emu-rust working copies 1\n").unwrap();
        }
        std::fs::write(core.join("disk1.save0.adf"), b"s").unwrap();
        std::fs::write(core.join("other.save0.adf"), b"s").unwrap();
        let restart = Restart::ResetDisks {
            saves_core_dir: core.clone(),
            work_dir: Some(own.clone()),
            core_files: Some(CoreGameFiles {
                dir: core.clone(),
                content_name: "disk1".to_owned(),
                patterns: vec!["{game}.save*.adf".to_owned()],
                adopt_marker: None,
            }),
            originals: Vec::new(),
            told: vec!["a.st".to_owned()],
        };
        assert!(restart.apply().unwrap());
        assert!(!own.exists());
        assert!(other.join("a.st").exists());
        assert!(!core.join("disk1.save0.adf").exists());
        assert!(core.join("other.save0.adf").exists());
    }

    /// Without a folder of its own (temporary copy, or nothing copied), no folder is looked for by the game name.
    #[test]
    fn a_reset_never_guesses_the_folder_from_the_game_name() {
        let root = tempfile::tempdir().unwrap();
        let core = root.path().join("core");
        let kept = core.join("Jeu.disks");
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join("a.st"), b"x").unwrap();
        let restart = Restart::ResetDisks {
            saves_core_dir: core.clone(),
            work_dir: None,
            core_files: None,
            originals: Vec::new(),
            told: Vec::new(),
        };
        assert!(!restart.apply().unwrap());
        assert!(kept.join("a.st").is_file());
    }

    #[test]
    fn a_failure_after_the_disks_says_they_were_reset() {
        let root = tempfile::tempdir().unwrap();
        let core = root.path().join("core");
        let folder = core.join("Jeu.disks");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.st"), b"x").unwrap();
        let manifest = b"emu-rust working copies 1\n";
        std::fs::write(folder.join(".emu-rust-disks"), manifest).unwrap();
        let restart = Restart::ResetDisks {
            saves_core_dir: core.clone(),
            work_dir: Some(folder.clone()),
            core_files: Some(CoreGameFiles {
                dir: core.clone(),
                // Refused by the runtime: the core's files are not looked for.
                content_name: "a/b".to_owned(),
                patterns: vec!["{game}.save".to_owned()],
                adopt_marker: None,
            }),
            originals: Vec::new(),
            told: vec!["a.st".to_owned()],
        };
        let why = restart
            .reset_and_report("Jeu", |m| m.map(|m| format!("{m} [net]")))
            .expect("failed");
        let why = why.shown(Lang::Fr);
        assert!(why.ends_with(" [net]"), "{why}");
        assert!(!folder.exists());
        assert!(
            why.starts_with("Les disquettes de « Jeu » ont bien été réinitialisées"),
            "{why}"
        );
    }

    #[test]
    fn a_refused_reset_deletes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let core = root.path().join("core");
        std::fs::create_dir(&core).unwrap();
        let save = core.join("disk1.save0.adf");
        std::fs::write(&save, b"s").unwrap();
        let marker = core.join("Jeu.no-adopt");
        let restart = Restart::ResetDisks {
            saves_core_dir: core.clone(),
            // Refused by the runtime: not a folder of this core.
            work_dir: Some(root.path().join("elsewhere.disks")),
            core_files: Some(CoreGameFiles {
                dir: core.clone(),
                content_name: "disk1".to_owned(),
                patterns: vec!["{game}.save*.adf".to_owned()],
                adopt_marker: Some(marker.clone()),
            }),
            originals: Vec::new(),
            told: Vec::new(),
        };
        let why = restart
            .reset_and_report("Jeu\u{202E}x", Message::clone)
            .expect("refused");
        let why = why.shown(Lang::Fr);
        assert!(
            why.starts_with("La réinitialisation de « Jeu x » a échoué : "),
            "{why}"
        );
        assert!(save.is_file() && !marker.exists());
    }

    #[test]
    fn modifier_shortcuts_follow_keymap() {
        assert_eq!(
            modifier_shortcut(false, true, false, true, KeyCode::Enter),
            Some(HotkeyAction::ToggleFullscreen)
        );
        assert!(modifier_shortcut(true, false, false, true, KeyCode::KeyL).is_some());
        assert_eq!(
            modifier_shortcut(true, false, true, true, KeyCode::KeyL),
            None
        );
        assert_eq!(
            modifier_shortcut(false, true, true, true, KeyCode::Enter),
            None
        );
        assert_eq!(
            modifier_shortcut(true, false, false, false, KeyCode::KeyL),
            None
        );
    }

    #[test]
    fn initial_scale_fits_menu_and_is_bounded() {
        let a = 320.0 / 224.0;
        assert_eq!(initial_scale(224, a, 3), 3);
        assert_eq!(initial_scale(224, a, 1), 3);
        assert_eq!(initial_scale(48, 4.0 / 3.0, 3), 10);
        assert_eq!(initial_scale(1, 1.0, 99), MAX_SCALE);
        assert_eq!(initial_scale(u32::MAX, 1.0, 0), MIN_SCALE);
    }

    /// A screen as winit gives it: physical pixels and HiDPI factor.
    const FULL_HD: Option<((u32, u32), f64)> = Some(((1920, 1080), 1.0));
    const RETINA: Option<((u32, u32), f64)> = Some(((2560, 1600), 2.0));

    #[test]
    fn a_vertical_arcade_game_stays_on_the_screen() {
        // 384x224 turned upright: 224x384 at 3:4, asked at 864x1152 by the default scale.
        assert_eq!(start_window_size(384, 0.75, 3, FULL_HD), (576, 768));
        // 1280x800 logical: three screen pixels for one of the game.
        assert_eq!(start_window_size(384, 0.75, 3, RETINA), (432, 576));
        // Unknown screen: as before.
        assert_eq!(start_window_size(384, 0.75, 3, None), (864, 1152));
        for unusable in [
            ((0, 1080), 1.0),
            ((1920, 1080), 0.0),
            ((1920, 1080), f64::NAN),
        ] {
            assert_eq!(start_window_size(384, 0.75, 3, Some(unusable)), (864, 1152));
        }
        // Not even one pixel for one: shrunk to what is left, same shape.
        assert_eq!(
            start_window_size(384, 0.75, 3, Some(((200, 200), 1.0))),
            (90, 120)
        );
    }

    #[test]
    fn a_game_that_already_fits_keeps_its_size() {
        let md = 320.0 / 224.0;
        for screen in [None, FULL_HD, RETINA] {
            assert_eq!(start_window_size(224, md, 3, screen), (960, 672));
            assert_eq!(start_window_size(240, 8.0 / 7.0, 3, screen), (823, 720));
            assert_eq!(start_window_size(192, 4.0 / 3.0, 3, screen), (768, 576));
        }
        // A configured scale too large for the screen comes down too.
        assert_eq!(start_window_size(224, md, 6, FULL_HD), (1280, 896));
    }

    #[test]
    fn without_a_primary_screen_the_largest_one_counts() {
        let small = ((1280, 720), 1.0);
        let large = ((1920, 1080), 1.0);
        // 3840x2160 at 300 % is 1280x720 logical: more pixels, less room.
        let dense = ((3840, 2160), 3.0);
        for known in [[small, large, dense], [dense, large, small]] {
            assert_eq!(screen_to_fit(None, known.into_iter()), Some(large));
        }
        assert_eq!(screen_to_fit(Some(small), [large].into_iter()), Some(small));
        assert_eq!(screen_to_fit(None, std::iter::empty()), None);
    }

    #[test]
    fn window_follows_display_aspect() {
        // NES: 256x240 pixels shown at 8:7 → 274 px wide per 240, not 256.
        assert_eq!(window_size(240, 8.0 / 7.0, 3), (823, 720));
        // Master System: 256x192 at 4:3.
        assert_eq!(window_size(192, 4.0 / 3.0, 3), (768, 576));
        // Mega Drive 320x224 at its own aspect: unchanged.
        assert_eq!(window_size(224, 320.0 / 224.0, 3), (960, 672));
        assert_eq!(window_size(0, 0.0, 1), (1, 1));
        assert_eq!(window_size(240, 1000.0, 1), (960, 240));
        assert_eq!(window_size(240, f32::NAN, 1), (240, 240));
        assert!(window_size(240, 4.0, 16).0 <= 16384);
    }
}
