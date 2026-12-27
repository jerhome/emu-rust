//! The `emu-rust` program: assembles CLI, data directories (ADR 0011) and `config.toml`, then runs the UI.
//! A library (ADR 0023 §3): `emu-rust` and, on Windows, `emu-rust-cli` are thin binaries calling [`run`].

mod cli;
mod cores_cli;
mod diagnostics;
mod logging;
#[cfg(any(test, target_os = "macos"))]
mod terminal_macos;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use emu_ui::lang::{Lang, Message};
use emu_ui::native_text;

/// Exit code of a command-line usage error (unknown option, missing value...), in both flavors.
const USAGE_ERROR_CODE: u8 = 2;

/// Variable set on the `emu-rust-cli.exe` relaunched by `emu-rust.exe` for `[app] show_terminal = true`: the
/// child never relaunches itself (ADR 0023 §3).
pub const CONSOLE_CHILD_ENV: &str = "EMU_RUST_CONSOLE_CHILD";

/// Which executable runs the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// `emu-rust.exe` on Windows: graphical subsystem, no console of its own.
    Gui,
    /// `emu-rust-cli.exe` on Windows, and the only `emu-rust` binary on Linux / macOS.
    Console,
}

/// Outcome of [`console_plan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsolePlan {
    /// Run in this process.
    Stay,
    /// Spawn the sibling `emu-rust-cli.exe` with the same arguments and [`CONSOLE_CHILD_ENV`]`=1`, then exit 0
    /// (Windows gives the child a console). A failed spawn is logged and the program stays.
    Relaunch,
}

/// Pure decision (ADR 0023 §3): `Relaunch` only for `Gui` + window mode (library or game, not a subcommand) +
/// no standard output (not redirected) + « Afficher le terminal » (`[app] show_terminal`, alias
/// `[interface] console`) + not already a relaunched child.
pub fn console_plan(
    flavor: Flavor,
    has_stdout: bool,
    window_mode: bool,
    wanted: bool,
    is_child: bool,
) -> ConsolePlan {
    if flavor == Flavor::Gui && !has_stdout && window_mode && wanted && !is_child {
        ConsolePlan::Relaunch
    } else {
        ConsolePlan::Stay
    }
}

/// `true` when standard output leads somewhere (console, pipe, file). A graphical-subsystem Windows process
/// started from the Explorer has a null or invalid handle; everywhere else the handle always exists.
fn has_stdout() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle as _;
        let handle = std::io::stdout().as_raw_handle();
        !handle.is_null() && handle as isize != -1
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// The console executable next to this one.
fn console_sibling() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let sibling = exe.with_file_name(format!("emu-rust-cli{}", std::env::consts::EXE_SUFFIX));
    if sibling.is_file() {
        Ok(sibling)
    } else {
        Err("emu-rust-cli not found next to this program".to_owned())
    }
}

/// Starts `emu-rust-cli` with the same arguments; Windows gives it a console. The caller then exits.
fn relaunch_with_console() -> Result<(), String> {
    let sibling = console_sibling()?;
    std::process::Command::new(sibling)
        .args(std::env::args_os().skip(1))
        .env(CONSOLE_CHILD_ENV, "1")
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

/// What a graphical executable without standard output says to a command-line use.
fn cli_refused(flavor: Flavor, lang: Lang, code: ExitCode) -> ExitCode {
    if flavor == Flavor::Gui && !has_stdout() {
        emu_ui::fatal_dialog(
            native_text::TITLE.get(lang),
            native_text::USE_CLI_EXECUTABLE.get(lang),
        );
    }
    code
}

fn standard_root() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "emu-rust").map(|d| d.data_dir().to_path_buf())
}

/// Data root of a command, before tracing is set up (language, log file, `[app] show_terminal`). `command`: `None` when
/// it could not be read; without a folder of its own, that of the user, for the language. Nothing is created.
fn early_root(
    command: Option<&cli::Command>,
    env: Option<OsString>,
    standard: Option<PathBuf>,
) -> Option<PathBuf> {
    let data_dir = match command {
        Some(cli::Command::Cores(c)) => c.data_dir.clone(),
        Some(cli::Command::Library(l)) => l.data_dir.clone(),
        Some(cli::Command::Run(c)) => c.data_dir.clone(),
        Some(cli::Command::Help | cli::Command::Version) | None => None,
    };
    cli::resolve_root(data_dir, env, standard).ok()
}

/// Data directories (overrides applied, folders created) and `config.toml`.
fn prepare(
    data_dir: Option<PathBuf>,
    system_dir: Option<PathBuf>,
    save_dir: Option<PathBuf>,
) -> Result<(emu_ui::DataDirs, emu_ui::Config), Message> {
    let root = cli::resolve_root(data_dir, std::env::var_os("EMU_DATA_DIR"), standard_root())?;
    let mut dirs = emu_ui::DataDirs::under(&root);
    if let Some(d) = system_dir {
        dirs.system =
            std::path::absolute(&d).map_err(|e| native_text::folder_refused("--system-dir", &e))?;
    }
    if let Some(d) = save_dir {
        dirs.saves =
            std::path::absolute(&d).map_err(|e| native_text::folder_refused("--save-dir", &e))?;
    }
    dirs.create_all()
        .map_err(|e| native_text::data_folder_not_created(&e))?;
    let config = emu_ui::Config::load_or_default(&dirs.config_file);
    Ok((dirs, config))
}

fn build_options(cli: cli::Cli, lang: Lang) -> Result<emu_ui::LaunchOptions, Message> {
    let (dirs, config) = prepare(cli.data_dir, cli.system_dir, cli.save_dir)?;
    // The game's path may be one an interrupted ROM tidying moved (ADR 0023 §4.5); a capture never moves files.
    start_up(&dirs, cli.dump_window.is_none());
    let config = settled_config(&dirs, config, lang);
    let core = match cli.core {
        cli::CoreSpec::Path(path) => path,
        cli::CoreSpec::Managed(id) => cores_cli::managed_core_path(&id, &dirs, &config)?,
    };
    diagnostics::check_core(&core)?;
    let content = match cli.roms.as_slice() {
        [] => emu_ui::GameContent::NoGame,
        // DOS: a game folder (snapshot built here, with progress) or `JEU/START.EXE`; `.conf` refused.
        [one] => match emu_ui::dos_cli_content(one, &core, &config) {
            Some(content) => {
                let content = content?;
                let mut percent = Percent::default();
                let built = emu_ui::prepare_dos_snapshot(
                    &core,
                    &content,
                    &dirs,
                    &config,
                    &mut |done, total| percent.show(done, total),
                );
                percent.end();
                built?;
                content
            }
            None => emu_ui::GameContent::Files(cli.roms),
        },
        _ => emu_ui::GameContent::Files(cli.roms),
    };
    Ok(emu_ui::LaunchOptions {
        core,
        content,
        // Computer cores (hatari…) are recognised by the UI from their id.
        computer: false,
        dirs,
        config,
        scale: cli.scale,
        audio: cli.audio,
        gamepad: cli.gamepad,
        exit_after_frames: cli.frames,
        dump_last_frame: cli.dump_frame,
        screen: cli.screen,
        dump_window: cli.dump_window,
        launch: cli.launch,
        auto_fast_load: cli.auto_fast_load,
        pad_device: cli.pad_device,
        game_system: None,
        region: None,
        spec: None,
        first_disk: None,
    })
}

/// Progress of the preparation of a game, on one line of stderr.
#[derive(Default)]
struct Percent(Option<u64>);

impl Percent {
    /// Nothing while `total` is unknown (0).
    fn show(&mut self, done: u64, total: u64) {
        let Some(percent) = done.saturating_mul(100).checked_div(total) else {
            return;
        };
        if self.0.replace(percent) != Some(percent) {
            eprint!("\rPreparing the game: {percent}%   ");
        }
    }

    /// Ends the line, if there is one.
    fn end(self) {
        if self.0.is_some() {
            eprintln!();
        }
    }
}

/// Exit code after Ctrl+C before the game started (128 + SIGINT).
const INTERRUPTED_CODE: u8 = 130;

/// Stopped before the game started: not an error.
fn interrupted() -> ExitCode {
    tracing::info!("preparation of the game canceled");
    ExitCode::from(INTERRUPTED_CODE)
}

/// Extracts the game if it is the CD of a console in an archive, or in a `.7z` (percentage on stderr), then opens its
/// window.
fn run_game(flavor: Flavor, mut options: emu_ui::LaunchOptions) -> ExitCode {
    let lang = options.config.language();
    let mut percent = Percent::default();
    let mut notices = Vec::new();
    let disc = emu_ui::prepare_archived_disc(
        &mut options,
        &mut |notice| match notice {
            // Before a wait; the others are said once the game is shown, like every warning of a launch.
            emu_ui::DiscNotice::Extracting { .. } => eprintln!("{}", notice.message().log()),
            other => notices.push(other),
        },
        &mut |done, total| percent.show(done, total),
    );
    percent.end();
    match disc {
        Ok(emu_ui::DiscPreparation::Cancelled) => return interrupted(),
        Ok(_) => {}
        Err(e) => {
            emu_ui::log_disc_notices(&notices);
            return fail(flavor, lang, &e);
        }
    }
    let mut percent = Percent::default();
    let prepared = emu_ui::prepare_game(&options, &mut |done, total| percent.show(done, total));
    percent.end();
    let shown = options.clone();
    let clean = |message: &Message| {
        emu_ui::user_message(
            &shown.dirs,
            &shown.config,
            Some(&shown.core),
            &shown.content,
            message,
        )
    };
    match prepared {
        Ok(emu_ui::GamePreparation::NotNeeded) => {
            report(flavor, lang, emu_ui::run(options, &notices), clean)
        }
        Ok(emu_ui::GamePreparation::Ready(game)) => report(
            flavor,
            lang,
            emu_ui::run_prepared(options, *game, &notices),
            clean,
        ),
        Ok(emu_ui::GamePreparation::Cancelled) => interrupted(),
        Err(e) => {
            emu_ui::log_disc_notices(&notices);
            fail(flavor, lang, &e)
        }
    }
}

/// SIGINT / SIGTERM / SIGHUP (Ctrl+C, `kill`, closed terminal; console events on Windows): the window quits
/// through its normal path, so the game is unloaded and its saves are written. A second signal forces the exit.
/// Installed only for the window modes: the CLI subcommands keep the default behaviour.
fn install_signal_handler() {
    let result = ctrlc::set_handler(|| {
        if emu_ui::request_shutdown() {
            eprintln!("forced stop");
            std::process::exit(130);
        }
        eprintln!("stopping: closing cleanly and writing the saves (Ctrl+C again to force)");
    });
    if let Err(e) = result {
        tracing::warn!("stop handler not installed: {e}");
    }
}

/// Fatal error: journal (hence the log file) and stderr in English, and a native box in the language of the interface
/// when nobody can read stderr.
fn fail(flavor: Flavor, lang: Lang, message: &Message) -> ExitCode {
    // The tracing stderr layer already prints it when it is active: print once.
    tracing::error!("{}", message.log());
    if !logging::stderr_layer_active() {
        eprintln!("error: {}", message.log());
    }
    if flavor == Flavor::Gui && !has_stdout() {
        emu_ui::fatal_dialog(native_text::TITLE.get(lang), message.shown(lang));
    }
    ExitCode::FAILURE
}

fn report(
    flavor: Flavor,
    lang: Lang,
    result: Result<(), emu_ui::UiError>,
    clean: impl Fn(&Message) -> Message,
) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(flavor, lang, &failure_message(&e, clean)),
    }
}

/// What a game or the library that ended on an error says; `clean` leaves the folders of the user out.
fn failure_message(e: &emu_ui::UiError, clean: impl Fn(&Message) -> Message) -> Message {
    if let Some(message) = emu_ui::extraction_error(e) {
        return message;
    }
    let message = match e {
        emu_ui::UiError::Content(message) => message.clone(),
        // The cause stays in English in both languages; the advice does not.
        emu_ui::UiError::Runtime(_) => Message::new(|l| {
            let hint = native_text::failure_hint(l, diagnostics::CORE_EXTENSION, e.core_error());
            format!("{e}\n{hint}")
        }),
        other => Message::same(other.to_string()),
    };
    clean(&message)
}

/// « Afficher le terminal » before anything else: Windows relaunches `emu-rust-cli.exe` for a window mode, macOS
/// restarts inside Terminal.app. `Ok(true)`: this process must exit. `Err`: message to log once tracing is up.
fn relaunch_for_terminal(
    flavor: Flavor,
    command: Option<&cli::Command>,
    args: &[OsString],
    show_terminal: bool,
) -> Result<bool, String> {
    let window_mode = matches!(
        command,
        Some(cli::Command::Library(_) | cli::Command::Run(_))
    );
    let plan = console_plan(
        flavor,
        has_stdout(),
        window_mode,
        show_terminal,
        std::env::var_os(CONSOLE_CHILD_ENV).is_some(),
    );
    if plan == ConsolePlan::Relaunch {
        return relaunch_with_console()
            .map(|()| true)
            .map_err(|e| format!("console not opened, starting without it: {e}"));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = args;
    // Only an argument-less launch (Finder, Dock) may move to Terminal.app: `open` cannot forward arguments.
    #[cfg(target_os = "macos")]
    if terminal_macos::is_restart_candidate(command, args) {
        return terminal_macos::restart_in_terminal(show_terminal);
    }
    Ok(false)
}

/// The exit code of the dry-run child: `0` when the result was written, else the (small, positive) code.
fn child_exit_code(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

/// First steps of every start-up with the data directories known (ADR 0025 §1): the catalog of systems is
/// published, then the interrupted ROM tidying is finished (`recover`), because both read it, then the witnesses
/// of a launch that stopped are read (ADR 0025 §5). A capture (`--dump-window`) never moves the user's files nor
/// consumes a witness, so it does not recover.
fn start_up(dirs: &emu_ui::DataDirs, recover: bool) {
    emu_ui::publish_catalog(dirs);
    if recover {
        emu_ui::finish_pending_identities(dirs);
        // Before any launch of this process: a marker of the same pid belongs to a dead instance (containers).
        emu_ui::check_previous_launches(dirs);
    }
}

/// The end of a cut switch (`start_up`) rewrites the settings file: what the interface keeps in memory must be what is
/// on the disk, or its next save would undo the switch. A file that cannot be read keeps the configuration loaded
/// before (locked defaults).
fn reread_config(dirs: &emu_ui::DataDirs, loaded: emu_ui::Config) -> emu_ui::Config {
    if loaded.is_locked() {
        return loaded;
    }
    emu_ui::Config::load(&dirs.config_file).unwrap_or(loaded)
}

/// `config.toml` as it is before anything writes under `root`, with the language settled (ADR 0028).
fn early_config(root: &Path, system_locale: Option<&str>) -> emu_ui::Config {
    let dirs = emu_ui::DataDirs::under(root);
    let mut config = emu_ui::Config::load_or_default(&dirs.config_file);
    emu_ui::lang::settle_language(&dirs, &mut config, system_locale);
    config
}

/// [`reread_config`], with the language of [`early_config`] when the file does not say: by now the folder no longer
/// tells a new installation from an old one.
fn settled_config(dirs: &emu_ui::DataDirs, loaded: emu_ui::Config, lang: Lang) -> emu_ui::Config {
    let mut config = reread_config(dirs, loaded);
    config.ui.language.get_or_insert(lang);
    config
}

/// The whole program; `flavor` says which executable runs it.
pub fn run(flavor: Flavor) -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    // The child of a dry run (ADR 0025 §5) before anything else: no panic hook (it writes to the journal), no
    // data directories, no configuration, no tracing (the log file is locked by the parent), no relaunch, no
    // signal handler, and never a message box. Every failure is an exit code.
    if let Some(request) = cli::dry_run_child_request(&args) {
        return child_exit_code(emu_ui::dry_run_child_main(&request));
    }
    emu_ui::log::install_panic_hook();
    let parsed = cli::parse(args.clone());
    let root = early_root(
        parsed.as_ref().ok(),
        std::env::var_os("EMU_DATA_DIR"),
        standard_root(),
    );
    // Read again by `prepare`; a broken file is reported there, once tracing is up. The 7.1.0-rc.1 key
    // `[interface] console` is read as `show_terminal` by `Config::load`.
    let locale = emu_ui::lang::system_locale();
    let early = root.as_deref().map(|r| early_config(r, locale.as_deref()));
    let lang = early.as_ref().map_or_else(
        || Lang::of_system(locale.as_deref()),
        emu_ui::Config::language,
    );
    let show_terminal = early.is_some_and(|c| c.app.show_terminal);
    let relaunch = relaunch_for_terminal(flavor, parsed.as_ref().ok(), &args, show_terminal);
    if relaunch == Ok(true) {
        return ExitCode::SUCCESS;
    }
    // Only the window modes own the log file (and its rotation): a CLI command must not push the trace of a
    // crash to `.1` and then overwrite it.
    let log_root = root
        .as_deref()
        .filter(|_| logging::owns_log_file(parsed.as_ref().ok()));
    logging::init_tracing(log_root, show_terminal);
    if let Err(e) = relaunch {
        tracing::warn!("{e}");
    }
    match parsed {
        Ok(cli::Command::Help) => {
            println!("{}", cli::USAGE);
            cli_refused(flavor, lang, ExitCode::SUCCESS)
        }
        Ok(cli::Command::Version) => {
            println!("{}", cli::version_line());
            cli_refused(flavor, lang, ExitCode::SUCCESS)
        }
        Ok(cli::Command::Cores(c)) => {
            if flavor == Flavor::Gui && !has_stdout() {
                // Unlike --help/--version (informational, SUCCESS), the requested action was not run: FAILURE.
                return cli_refused(flavor, lang, ExitCode::FAILURE);
            }
            match prepare(c.data_dir, c.system_dir, None).and_then(|(dirs, config)| {
                // Publishes the catalog only: this command resumes no tidying.
                start_up(&dirs, false);
                cores_cli::run(&c.action, &dirs, &config).map_err(Message::same)
            }) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::FAILURE,
                Err(e) => fail(flavor, lang, &e),
            }
        }
        Ok(cli::Command::Library(l)) => match prepare(l.data_dir, l.system_dir, l.save_dir) {
            Ok((dirs, config)) => {
                // An interrupted ROM tidying is finished before the library opens (ADR 0023 §4.5).
                start_up(&dirs, l.dump_window.is_none());
                let config = settled_config(&dirs, config, lang);
                install_signal_handler();
                let shown = (dirs.clone(), config.clone());
                let clean = |message: &Message| {
                    let nothing = emu_ui::GameContent::NoGame;
                    emu_ui::user_message(&shown.0, &shown.1, None, &nothing, message)
                };
                report(
                    flavor,
                    lang,
                    emu_ui::run_library(emu_ui::LibraryOptions {
                        dirs,
                        config,
                        audio: l.audio,
                        gamepad: l.gamepad,
                        screen: l.screen,
                        dump_window: l.dump_window,
                        wizard: l.wizard,
                    }),
                    clean,
                )
            }
            Err(e) => fail(flavor, lang, &e),
        },
        Ok(cli::Command::Run(c)) => match build_options(*c, lang) {
            Ok(options) => {
                // Before the extraction: Ctrl+C stops it cleanly too.
                install_signal_handler();
                run_game(flavor, options)
            }
            Err(e) => fail(flavor, lang, &e),
        },
        Err(e) => {
            eprintln!("error: {e}\n\n{}", cli::USAGE);
            cli_refused(flavor, lang, ExitCode::from(USAGE_ERROR_CODE))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every combination (ADR 0023 §3): a relaunch needs all five conditions.
    #[test]
    fn console_plan_relaunches_only_a_windowed_gui_without_stdout() {
        for flavor in [Flavor::Gui, Flavor::Console] {
            for bits in 0u8..16 {
                let [has_stdout, window_mode, wanted, is_child] =
                    [0, 1, 2, 3].map(|i| bits & (1 << i) != 0);
                let expected =
                    if flavor == Flavor::Gui && !has_stdout && window_mode && wanted && !is_child {
                        ConsolePlan::Relaunch
                    } else {
                        ConsolePlan::Stay
                    };
                assert_eq!(
                    console_plan(flavor, has_stdout, window_mode, wanted, is_child),
                    expected,
                    "{flavor:?} stdout={has_stdout} window={window_mode} wanted={wanted} child={is_child}"
                );
            }
        }
    }

    #[test]
    fn unknown_option_is_a_usage_error_with_code_2() {
        assert!(cli::parse(["--no-such-option"].map(OsString::from)).is_err());
        assert_eq!(USAGE_ERROR_CODE, 2);
        // Console flavor, and a Gui one with a stdout (tests): the code goes through untouched.
        for flavor in [Flavor::Console, Flavor::Gui] {
            assert_eq!(
                format!(
                    "{:?}",
                    cli_refused(flavor, Lang::En, ExitCode::from(USAGE_ERROR_CODE))
                ),
                format!("{:?}", ExitCode::from(2))
            );
        }
    }

    #[test]
    fn the_language_settled_at_the_start_survives_the_second_reading() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = emu_ui::DataDirs::under(tmp.path());
        let write = |text: &str| std::fs::write(&dirs.config_file, text).unwrap();
        let early = early_config(tmp.path(), Some("en-US"));
        assert_eq!(early.language(), Lang::En);
        // Nothing written, then a file written by the start-up, without a language.
        let settled = || settled_config(&dirs, emu_ui::Config::default(), early.language());
        assert_eq!(settled().ui.language, Some(Lang::En));
        write("[ui]\nwizard_done = true\n");
        assert_eq!(settled().ui.language, Some(Lang::En));
        assert!(settled().ui.wizard_done);
        write("[ui]\nlanguage = \"fr\"\n");
        assert_eq!(settled().ui.language, Some(Lang::Fr));
        // An installation of 8.1, on the same English system.
        write("[ui]\nwizard_done = true\n");
        let early = early_config(tmp.path(), Some("en-US"));
        assert_eq!(early.language(), Lang::Fr);
    }

    /// Their native box is in the language chosen in the interface, and the folder is left as it is.
    #[test]
    fn commands_without_a_folder_follow_the_language_of_the_interface() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config.toml");
        std::fs::write(&config, "[ui]\nlanguage = \"fr\"\n").unwrap();
        let absent = tmp.path().join("absent");
        for args in ["--help", "--version", "--no-such-option"] {
            let command = cli::parse([OsString::from(args)]).ok();
            let root = |standard: &Path| early_root(command.as_ref(), None, Some(standard.into()));
            let early = root(tmp.path()).map(|r| early_config(&r, Some("en-US")));
            assert_eq!(early.map(|c| c.language()), Some(Lang::Fr), "{args}");
            let early = root(&absent).map(|r| early_config(&r, Some("en-US")));
            assert_eq!(early.map(|c| c.language()), Some(Lang::En), "{args}");
        }
        assert!(!absent.exists());
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    /// The native box follows the language; the terminal and the journal stay in English.
    #[test]
    fn a_failure_is_shown_in_the_language_and_logged_in_english() {
        let e = emu_ui::UiError::Runtime(emu_runtime::RuntimeError::NoDiskControl);
        let message = failure_message(&e, Message::clone);
        assert!(message.shown(Lang::Fr).contains("Vérifiez que le core"));
        assert!(message.shown(Lang::En).contains("Check that the core"));
        assert_eq!(message.log(), message.shown(Lang::En));
        // The cause is the same in both.
        let cause = e.to_string();
        assert!(message.shown(Lang::Fr).starts_with(&cause));
        assert!(message.log().starts_with(&cause));
    }

    #[test]
    fn subcommands_never_relaunch() {
        let cores = cli::parse(["--list-cores"].map(std::ffi::OsString::from)).unwrap();
        // Console flavor or a stdout present (tests): never a relaunch, whatever the setting.
        assert_eq!(
            relaunch_for_terminal(
                Flavor::Console,
                Some(&cores),
                &[OsString::from("--list-cores")],
                true
            ),
            Ok(false)
        );
    }
}
