//! The library window (ADR 0014 §8): one winit event loop and one GL window for the whole session. In library
//! mode it draws `LibraryUi`; a launched game borrows the window and egui layer (`App::attach`) and gives them
//! back when it ends (`App::detach`), so quitting a game returns to the library. Background jobs wake the loop
//! through egui's repaint callback → `EventLoopProxy` (no polling).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emu_runtime::{GlWindow, Scaling};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{WindowAttributes, WindowId};

use super::demo::Demo;
use super::pad_settings::LearnPad;
use super::{LaunchRequest, Level, LibraryEvent, LibraryUi, Page, text};
use crate::app::{App, open_gamepad, pad_poll_interval};
use crate::egui_layer::EguiLayer;
use crate::gamepad::{GamepadInput, GamepadSettings, GamepadSource, NavKey, PadBackend, PadInfo};
use crate::lang::{Message, Tr};
use crate::launch_prepare::PreparedGame;
use crate::{LaunchOptions, LibraryOptions, LibraryScreen, UiError};

const WINDOW: (u32, u32) = (1280, 720);
/// egui passes before a `--screen` capture (layout settles in two or three).
const CAPTURE_PASSES: u32 = 4;
/// Frames emulated before the window is captured in `--screen library-launch`.
const LAUNCH_CAPTURE_FRAMES: u64 = 90;
/// A `--screen` capture waits this long at most for cached covers to be decoded.
const CAPTURE_COVER_WAIT: Duration = Duration::from_secs(5);

/// Longest wait for the tidy analysis of `--screen library-tidy`.
const CAPTURE_TIDY_WAIT: Duration = Duration::from_secs(8);

/// Wakes the event loop from another thread.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wake;

struct Host {
    // Drop order: a game (which may hold the window) first, then the egui painter, then the window.
    game: Option<Box<App>>,
    egui: Option<EguiLayer>,
    window: Option<GlWindow>,
    library: LibraryUi,
    audio: bool,
    /// `--no-gamepad` absent. The backend is opened at the first launch and lent to each game.
    gamepad_allowed: bool,
    gamepad_opened: bool,
    gamepad: Option<PadBackend>,
    /// Last pad lists given to the settings page (a change redraws).
    last_pads: Vec<(usize, String)>,
    last_infos: Vec<PadInfo>,
    screen: Option<LibraryScreen>,
    dump_window: Option<std::path::PathBuf>,
    proxy: Arc<Mutex<EventLoopProxy<Wake>>>,
    /// Request of the running game, kept to start it again (`Restart`).
    current: Option<LaunchRequest>,
    passes_left: u32,
    launch_tried: bool,
    started: Instant,
    repaint_at: Option<Instant>,
    error: Option<UiError>,
}

pub(crate) fn run(options: LibraryOptions) -> Result<(), UiError> {
    let event_loop = EventLoop::<Wake>::with_user_event()
        .build()
        .map_err(|e| UiError::EventLoop(e.to_string()))?;
    let proxy = Arc::new(Mutex::new(event_loop.create_proxy()));
    let first_run = super::wizard::should_start(&options.config);
    let mut library = LibraryUi::open(options.dirs, options.config, options.screen.is_some());
    match options.screen {
        Some(LibraryScreen::Settings) => library.set_page(Page::Settings),
        Some(LibraryScreen::SettingsTab(tab)) => library.open_settings(tab),
        Some(LibraryScreen::Cores) => library.set_page(Page::Cores),
        Some(LibraryScreen::CoresTab(tab)) => library.open_cores(tab),
        Some(LibraryScreen::Infos) => library.open_infos(),
        Some(LibraryScreen::Help) => library.open_help(None),
        Some(LibraryScreen::Journal) => library.open_journal(),
        Some(LibraryScreen::Tidy) => library.open_tidy_on_first_frame(),
        Some(LibraryScreen::TidyReport) => library.open_tidy_report_demo(false),
        Some(LibraryScreen::TidyUndo) => library.open_tidy_report_demo(true),
        Some(LibraryScreen::Wizard) => library.open_wizard(),
        Some(LibraryScreen::CustomAdd) => library.open_custom_demo(Demo::Add),
        Some(LibraryScreen::CustomSheet) => library.open_custom_demo(Demo::Sheet),
        Some(LibraryScreen::CustomSettings) => library.open_custom_demo(Demo::Settings),
        Some(LibraryScreen::SwitchBanner) => library.open_custom_demo(Demo::Banner),
        Some(LibraryScreen::SwitchPreview) => library.open_custom_demo(Demo::SwitchPreview),
        None if options.wizard || first_run => library.open_wizard(),
        _ => {}
    }
    let mut host = Host {
        game: None,
        egui: None,
        window: None,
        library,
        audio: options.audio,
        gamepad_allowed: options.gamepad,
        gamepad_opened: false,
        gamepad: None,
        last_pads: Vec::new(),
        last_infos: Vec::new(),
        screen: options.screen,
        dump_window: options.dump_window,
        proxy,
        current: None,
        passes_left: CAPTURE_PASSES,
        launch_tried: false,
        started: Instant::now(),
        repaint_at: None,
        error: None,
    };
    let wake = Arc::clone(&host.proxy);
    crate::shutdown::set_waker(Some(Box::new(move || {
        if let Ok(p) = wake.lock() {
            // Only fails once the loop is gone: nothing left to wake.
            let _ = p.send_event(Wake);
        }
    })));
    let result = event_loop.run_app(&mut host);
    crate::shutdown::set_waker(None);
    host.shutdown();
    result.map_err(|e| UiError::EventLoop(e.to_string()))?;
    host.error.map_or(Ok(()), Err)
}

impl Host {
    /// Ends the game (saves written, core unloaded) and frees egui's GL objects before the window. Idempotent:
    /// called from `exiting` (macOS ⌘Q may end the process there) and again after `run_app`.
    fn shutdown(&mut self) {
        self.end_game(None);
        if let (Some(egui), Some(w)) = (&mut self.egui, &self.window) {
            egui.destroy(w);
        }
        self.egui = None;
        self.library.finish_tidy_before_exit();
        self.library.finish_preparation_before_exit();
        self.window = None;
    }

    fn capturing(&self) -> bool {
        self.dump_window.is_some() && self.screen.is_some()
    }

    fn request_redraw(&self) {
        if let Some(w) = &self.window {
            w.window().request_redraw();
        }
    }

    /// `prepared`: the content of `request`, already extracted (`prepare`).
    fn start_game(
        &mut self,
        event_loop: &ActiveEventLoop,
        request: LaunchRequest,
        prepared: Option<PreparedGame>,
    ) {
        let launch_capture = self.screen == Some(LibraryScreen::Launch);
        let options = LaunchOptions {
            core: request.core_path.clone(),
            content: request.content.clone(),
            computer: request.computer,
            dirs: self.library.dirs().clone(),
            config: self.library.config().clone(),
            scale: None,
            audio: self.audio,
            gamepad: self.gamepad_allowed,
            exit_after_frames: launch_capture.then_some(LAUNCH_CAPTURE_FRAMES),
            dump_last_frame: None,
            screen: None,
            dump_window: if launch_capture {
                self.dump_window.clone()
            } else {
                None
            },
            launch: None,
            auto_fast_load: true,
            pad_device: None,
            game_system: request.system.clone(),
            region: request.region,
            spec: request.spec.clone(),
            first_disk: self.library.first_disk(&request),
        };
        tracing::info!("launching \"{}\" with {}", request.title, request.core);
        match App::build(options, prepared, true) {
            Ok(mut app) => {
                let Some(window) = self.window.take() else {
                    // Request dropped: its core was marked in use by `prepare_launch`.
                    self.library.game_over(None, None);
                    return;
                };
                self.library.game_started(&request);
                for w in &request.warnings {
                    app.warn(w.clone());
                }
                if let Some(notice) = self.open_pad_if_needed() {
                    app.warn(notice);
                }
                self.library.advise_cache_in(&mut app);
                app.set_gamepad(self.gamepad.take());
                app.attach(event_loop, window, self.egui.take());
                self.game = Some(Box::new(app));
                self.current = Some(request);
            }
            Err(e) => {
                if self.library.ask_unprotected_after(&request, &e)
                    || self.library.ask_disc_after(&request, &e)
                {
                    self.request_redraw();
                    return;
                }
                // The core's own explanation when it gave one (design v6.0 §2.1), else the error itself.
                let why = crate::ui::text::launch_error(&e);
                let extraction = crate::extraction_error(&e).is_some();
                let msg = self.library.for_user(&Message::new(|l| {
                    if extraction {
                        text::game_failed(l, &request.title, why.shown(l))
                    } else {
                        text::launch_failed(l, &request.title, why.shown(l))
                    }
                }));
                tracing::warn!("{}", msg.log());
                self.library.game_over(None, Some(msg));
                self.request_redraw();
            }
        }
    }

    /// Opens the pad backend once. Only a real attempt (backend enabled) counts as "opened": a disabled pad is
    /// retried once it is enabled in the settings.
    fn open_pad_if_needed(&mut self) -> Option<Tr> {
        if !should_open_gamepad(
            self.gamepad_allowed,
            self.library.config().input.gamepad.enabled,
            self.gamepad_opened,
        ) {
            return None;
        }
        self.gamepad_opened = true;
        let (pad, notice) = open_gamepad(self.gamepad_allowed, self.library.config());
        self.gamepad = pad;
        notice.map(|_| crate::ui::text::GAMEPAD_UNAVAILABLE)
    }

    /// Library navigation from the pad (D-pad / stick, Cross = Enter, Circle = Escape, with auto-repeat), the
    /// settings page's pad status and the remap capture. Runs on every loop turn while no game is running.
    fn poll_pad(&mut self) {
        if self.game.is_some() || self.screen.is_some() {
            return;
        }
        let mut redraw = false;
        if let Some(notice) = self.open_pad_if_needed() {
            self.library.set_status(notice, Level::Warn);
            redraw = true;
        }
        let settings_changed = self.library.take_pad_settings_changed();
        let Some(pad) = &mut self.gamepad else {
            return;
        };
        if settings_changed {
            pad.set_settings(GamepadSettings::from_config(
                &self.library.config().input.gamepad,
            ));
        }
        pad.set_ui_capture(true);
        pad.set_learning(self.library.pad_wants_learning());
        pad.pump();
        // Game shortcuts mean nothing in the library.
        let _ = pad.take_hotkeys();
        redraw |= !pad.take_notices().is_empty();
        let nav = take_nav(pad, &mut self.library);
        let learned = pad.take_learned();
        let pads = pad.attached_names();
        self.library.set_pad_status(true, pads.clone());
        if pads != self.last_pads {
            self.last_pads = pads;
            redraw = true;
        }
        if let Some(button) = learned {
            self.library.pad_learned(button);
            redraw = true;
        }
        redraw |= sync_pad_learning(&mut self.library, pad, &mut self.last_infos);
        if let Some(egui) = &mut self.egui {
            for (key, modifiers) in nav {
                egui.inject_press(key, modifiers);
                redraw = true;
            }
        }
        if redraw {
            self.request_redraw();
        }
    }

    /// Ends the running game (if any): window and egui back, core released, library refreshed.
    fn end_game(&mut self, event_loop: Option<&ActiveEventLoop>) {
        let Some(mut game) = self.game.take() else {
            return;
        };
        self.library.cache_advice_from(&game);
        let back = game.detach();
        // The core is unloaded here: working copies can be deleted and the game loaded again.
        drop(game);
        tracing::info!("game closed, saves written");
        self.window = back.window;
        self.egui = back.egui;
        self.gamepad = back.gamepad;
        self.library.pad_unrecognized(back.unrecognized_pads);
        if let (Some(egui), Some(w)) = (&mut self.egui, &self.window) {
            egui.assume_focused(w.window());
        }
        let current = self.current.take();
        let mut reset_failed = None;
        if let (Some(restart), Some(request), Some(event_loop), None) =
            (back.restart, current, event_loop, &back.error)
        {
            // Before any new preparation: a `PreparedLaunch` holds the lock the reset needs.
            reset_failed = restart.reset_and_report(&request.title, |m| self.library.for_user(m));
            if reset_failed.is_none() {
                self.library.config_from_game(back.config);
                if self.library.must_prepare_again(&request) {
                    event_loop.set_control_flow(ControlFlow::Wait);
                    self.library.restart(request);
                    self.request_redraw();
                    return;
                }
                return self.start_game(event_loop, request, None);
            }
        }
        let error = back
            .error
            .map(|e| crate::ui::text::launch_error(&e))
            .or(reset_failed)
            .map(|m| self.library.for_user(&m));
        self.library.game_over(Some(back.config), error);
        if let Some(event_loop) = event_loop {
            event_loop.set_control_flow(ControlFlow::Wait);
            if self.screen == Some(LibraryScreen::Launch) {
                event_loop.exit();
            }
        }
        self.request_redraw();
    }

    fn render(&mut self, event_loop: &ActiveEventLoop) {
        if self.screen == Some(LibraryScreen::Launch) && !self.launch_tried {
            self.launch_tried = true;
            self.library.wants_launch_capture();
        }
        let (Some(egui), Some(window)) = (&mut self.egui, &mut self.window) else {
            return;
        };
        if self.screen.is_some() {
            // Xvfb without a window manager may report the window unfocused: keep the focus ring visible.
            egui.assume_focused(window.window());
        }
        let library = &mut self.library;
        let mut events = Vec::new();
        let delay = egui.run_ui(window.window(), |ui| events = library.show(ui));
        self.repaint_at = (delay < Duration::from_secs(1)).then(|| Instant::now() + delay);
        let size = window.physical_size();
        if size.width > 0 && size.height > 0 {
            if let Err(e) = window.draw_frame(size, 4.0 / 3.0, Scaling::Fit) {
                tracing::warn!("draw failed: {e}");
            }
            egui.paint(window);
            if self.dump_window.is_some() && self.screen.is_some() && self.game.is_none() {
                let waiting_covers =
                    self.library.covers_busy() && self.started.elapsed() < CAPTURE_COVER_WAIT;
                let waiting_tidy =
                    self.library.tidy_busy() && self.started.elapsed() < CAPTURE_TIDY_WAIT;
                if !waiting_covers && !waiting_tidy && !self.library.preparing() {
                    self.passes_left = self.passes_left.saturating_sub(1);
                }
                if self.passes_left == 0
                    && let Some(path) = &self.dump_window
                {
                    match window.capture().and_then(|f| f.write_png(path)) {
                        Ok(()) => tracing::info!("window captured"),
                        Err(e) => {
                            let e = self.library.for_user(&Message::new(|_| e.to_string()));
                            tracing::warn!("cannot capture the window: {}", e.log());
                        }
                    }
                    event_loop.exit();
                }
            }
            if let Err(e) = window.swap_buffers() {
                tracing::warn!("swap_buffers failed: {e}");
            }
        }
        for event in events {
            let (request, prepared) = match event {
                LibraryEvent::Quit => {
                    event_loop.exit();
                    continue;
                }
                LibraryEvent::Launch(request) => (request, None),
                LibraryEvent::LaunchPrepared(request, game) => (request, Some(*game)),
            };
            if self.game.is_none() && !event_loop.exiting() {
                self.start_game(event_loop, *request, prepared);
            } else if self.game.is_none() {
                // Exiting: the request is dropped (with what was extracted for it), release its core.
                self.library.game_over(None, None);
            }
            // A game already running keeps its core marked in use (one slot in the manager).
        }
        if self.game.is_none() && self.capturing() && !event_loop.exiting() {
            self.request_redraw();
        }
    }
}

impl ApplicationHandler<Wake> for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() || self.game.is_some() {
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title("emu-rust")
            .with_inner_size(LogicalSize::new(WINDOW.0, WINDOW.1));
        let attrs = crate::window_icon::with_icons(attrs);
        let window = match GlWindow::new(event_loop, attrs) {
            Ok(w) => w,
            Err(e) => {
                self.error = Some(e.into());
                return event_loop.exit();
            }
        };
        match EguiLayer::new(&window) {
            Ok(mut layer) => {
                // A bare Xvfb has no window manager, hence no focus: egui would hide the focus ring.
                layer.assume_focused(window.window());
                let proxy = Arc::clone(&self.proxy);
                layer.context().set_request_repaint_callback(move |info| {
                    if info.delay.is_zero()
                        && let Ok(p) = proxy.lock()
                    {
                        // Only fails once the loop is gone: nothing left to wake.
                        let _ = p.send_event(Wake);
                    }
                });
                self.egui = Some(layer);
            }
            Err(e) => {
                self.error = Some(UiError::EventLoop(format!("egui interface: {e}")));
                return event_loop.exit();
            }
        }
        window.window().request_redraw();
        self.window = Some(window);
        event_loop.set_control_flow(ControlFlow::Wait);
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _event: Wake) {
        if self.game.is_none() {
            self.request_redraw();
        }
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        // The pad poll also wakes the loop: only redraw when egui asked for it.
        if self.game.is_none()
            && matches!(cause, StartCause::ResumeTimeReached { .. })
            && self.repaint_at.is_some_and(|t| t <= Instant::now())
        {
            self.repaint_at = None;
            self.request_redraw();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(game) = &mut self.game {
            if matches!(event, WindowEvent::CloseRequested) {
                self.end_game(None);
                return event_loop.exit();
            }
            game.window_event(event_loop, id, event);
            if game.ended() {
                self.end_game(Some(event_loop));
            }
            return;
        }
        match &event {
            WindowEvent::CloseRequested => return event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(w) = &self.window {
                    w.resize(*size);
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(w) = &self.window {
                    w.scale_factor_changed();
                }
            }
            WindowEvent::RedrawRequested => return self.render(event_loop),
            _ => {}
        }
        if let (Some(egui), Some(w)) = (&mut self.egui, &self.window)
            && egui.on_window_event(w.window(), &event)
        {
            w.window().request_redraw();
        }
    }

    fn device_event(&mut self, event_loop: &ActiveEventLoop, id: DeviceId, event: DeviceEvent) {
        if let Some(game) = &mut self.game {
            game.device_event(event_loop, id, event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if crate::shutdown::requested() {
            if !event_loop.exiting() {
                tracing::info!("stop requested: closing the library");
                // Same path as closing the window.
                self.end_game(None);
                event_loop.exit();
            }
            return;
        }
        if let Some(game) = &mut self.game {
            game.about_to_wait(event_loop);
            if game.ended() {
                self.end_game(Some(event_loop));
            }
            return;
        }
        if event_loop.exiting() {
            return;
        }
        self.poll_pad();
        let pad_at = self
            .gamepad
            .as_ref()
            .filter(|_| self.screen.is_none())
            .map(|p| Instant::now() + pad_poll_interval(!p.attached().is_empty()));
        let wake = match (self.repaint_at, pad_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let flow = wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        event_loop.set_control_flow(flow);
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.shutdown();
    }
}

/// The navigation of the last `pump`, as keys for egui; the library is told when a held direction gave it.
pub(super) fn take_nav<S: GamepadSource>(
    pad: &mut GamepadInput<S>,
    library: &mut LibraryUi,
) -> Vec<(egui::Key, egui::Modifiers)> {
    let nav = pad.take_nav();
    if !nav.is_empty() {
        library.set_nav_repeat(pad.nav_is_repeat());
    }
    nav.into_iter().map(egui_press).collect()
}

/// The keys a pad button stands for in the library. `COMMAND`, as for the Ctrl of a keyboard but on a Mac: without it,
/// egui takes Ctrl+Shift+Tab for Shift+Tab and moves the focus.
pub(super) fn egui_press(key: NavKey) -> (egui::Key, egui::Modifiers) {
    use egui::{Key, Modifiers};
    let key = match key {
        NavKey::Up => Key::ArrowUp,
        NavKey::Down => Key::ArrowDown,
        NavKey::Left => Key::ArrowLeft,
        NavKey::Right => Key::ArrowRight,
        NavKey::Activate => Key::Enter,
        NavKey::Back => Key::Escape,
        NavKey::PrevTab => {
            return (
                Key::Tab,
                Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT,
            );
        }
        NavKey::NextTab => return (Key::Tab, Modifiers::CTRL | Modifiers::COMMAND),
        NavKey::Info => Key::I,
        NavKey::Pane => Key::V,
    };
    (key, Modifiers::NONE)
}

/// The key alone of [`egui_press`].
#[cfg(test)]
pub(super) fn egui_key(key: NavKey) -> egui::Key {
    egui_press(key).0
}

/// Opens only on a real attempt: a disabled pad is retried once it is enabled.
/// Learning of unrecognized pads (7.2), after `pump`: raw inputs of the pad being learned go to the screen,
/// the pad list and the « non reconnue » notices are refreshed, a saved or forgotten map is applied to the
/// backend and written at once, and the capture follows the screen for the next pump. `true`: redraw.
pub(super) fn sync_pad_learning<S: GamepadSource>(
    library: &mut LibraryUi,
    pad: &mut GamepadInput<S>,
    last_infos: &mut Vec<PadInfo>,
) -> bool {
    let mut redraw = false;
    for (input, value) in pad.take_raw() {
        library.pad_raw_input(input, value);
        redraw = true;
    }
    let infos = pad.pads();
    let learnable: Vec<LearnPad> = infos
        .iter()
        .map(|p| LearnPad {
            id: p.id,
            guid: p.guid.clone(),
            name: p.name.clone(),
        })
        .collect();
    library.set_wizard_pads(&learnable);
    library.set_learnable_pads(learnable);
    if infos != *last_infos {
        *last_infos = infos;
        redraw = true;
    }
    let unrecognized = pad.take_unrecognized();
    if !unrecognized.is_empty() {
        library.pad_unrecognized(unrecognized);
        redraw = true;
    }
    if library.take_learned_changed() {
        pad.set_learned_maps(library.learned_maps());
        library.save_pad_config();
        redraw = true;
    }
    pad.set_raw_capture(library.pad_learn_target());
    redraw
}

fn should_open_gamepad(allowed: bool, enabled: bool, opened: bool) -> bool {
    allowed && enabled && !opened
}

#[cfg(test)]
mod gamepad_open_tests {
    use super::should_open_gamepad;

    #[test]
    fn disabled_pad_is_retried_when_enabled() {
        assert!(!should_open_gamepad(true, false, false));
        assert!(!should_open_gamepad(false, true, false));
        assert!(should_open_gamepad(true, true, false));
        assert!(!should_open_gamepad(true, true, true));
    }
}
