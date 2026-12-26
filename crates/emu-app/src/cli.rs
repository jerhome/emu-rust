//! Hand-written argument parser (no `clap` for a few dozen options). Everything it says is in English.
//! Pure: data directories and `config.toml` are resolved afterwards by `main`. Core ids are only checked
//! syntactically here; `emu_assets::cores::CoreId` validates them when the command runs.

use std::ffi::OsString;
use std::path::PathBuf;

use emu_ui::lang::Message;
use emu_ui::native_text;
use emu_ui::{CoresTab, LibraryScreen, MAX_SCALE, MIN_SCALE, Screen, SettingsTab};

pub const USAGE: &str = "Usage: emu-rust                         opens the game library\n\
                         \x20      emu-rust --core <ID|path> [--rom <file> [--rom <disk 2> ...] | --no-game]\n\
                         \x20                [--data-dir DIR] [--system-dir DIR] [--save-dir DIR] [--scale N]\n\
                         \x20                [--no-audio] [--no-gamepad] [--frames N] [--dump-frame output.png]\n\
                         \x20                [--launch <command|program>] [--no-auto-fast-load]\n\
                         \x20                [--pad-device digital|dualshock]\n\
                         \x20                [--screen menu|keys|options|disks|computer|vkbd|journal] [--dump-window output.png]\n\
                         \x20      emu-rust [--data-dir DIR] [--no-audio] [--no-gamepad] [--wizard]\n\
                         \x20                [--screen library|library-settings|library-help|library-log|cores|\n\
                         \x20                          library-launch|library-tidy|library-tidy-report|\n\
                         \x20                          library-tidy-undo|wizard|custom-add|custom-sheet|\n\
                         \x20                          custom-settings|switch-banner|switch-preview|library-infos|\n\
                         \x20                          library-settings=games|covers|pads|computers|storage|custom|app|\n\
                         \x20                          cores=cores|per-system|bios]\n\
                         \x20                [--dump-window output.png]\n\
                         \x20      emu-rust [--data-dir DIR] --list-cores | --refresh-cores | --update-cores\n\
                         \x20      emu-rust [--data-dir DIR] --install-core <ID|recommended> [--install-core ...]\n\
                         \x20      emu-rust [--data-dir DIR] --remove-core <ID> | --check-bios [ID] | --list-bios\n\
                         \x20      emu-rust [--data-dir DIR] --install-bios emutos[:VARIANT] | generaluser-gs\n\
                         \x20                [--replace-user-bios]\n\
                         \x20      emu-rust [--data-dir DIR] --clear-dos-cache\n\
                         \x20      emu-rust [--data-dir DIR] --import-bios <file> [--bios-name <name> --unverified]\n\
                         \x20                [--replace-user-bios]\n\
                         \x20      emu-rust --version | --help\n\
                         Windows: command-line options go through emu-rust-cli.exe (console); emu-rust.exe is the\n\
                         interface without a console. Example: emu-rust-cli --install-core recommended\n\
                         --core takes the id of an installed core (such as gambatte, puae, puae2021) or the path of\n\
                         a file.\n\
                         --import-bios copies a BIOS you own (Kickstart, TOS...) under the expected name, after\n\
                         checking its hash; an unknown file needs --bios-name (a name listed by --list-bios) and\n\
                         --unverified.\n\
                         --rom repeated: floppy disks of one game, in order; without --rom: start without content\n\
                         (desktop of a computer, such as --core hatari).\n\
                         PC-DOS (--core dosbox_pure): --rom takes an archive (.zip, .7z), an image, a game folder\n\
                         (copied to the cache, never modified) or GAME/PROGRAM.EXE; .conf files are refused.\n\
                         --clear-dos-cache deletes these copies (saves are kept).\n\
                         Mega CD, PlayStation or 3DO CDs: --rom also takes an archive (.zip, .7z) of a single CD;\n\
                         it is first extracted to the cache, then reused.\n\
                         Amstrad CPC / Commodore 64: --launch gives the startup command (such as RUN\"DISC) or the\n\
                         program of the floppy disk to launch (such as INTRO); --no-auto-fast-load turns off the\n\
                         fast loading asked for by the core.\n\
                         PlayStation: --pad-device chooses the controller (digital, or analog DualShock) for this\n\
                         session, without remembering it.\n\
                         --wizard: opens the setup wizard again.\n\
                         --no-gamepad: controllers are ignored (keyboard only). PS4 controller: PS + Options = menu,\n\
                         PS + R1 / L1 = save / load state, PS + R2 held = fast-forward;\n\
                         computers: PS + R3 = virtual keyboard, PS + L3 = next disk.\n\
                         Data folder: --data-dir, else EMU_DATA_DIR, else the standard folder.";

/// `--core` value: a managed core id, or a path as in 0.1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreSpec {
    Managed(String),
    Path(PathBuf),
}

impl CoreSpec {
    /// An id has no separator and no dot (`gambatte`); anything else is a path.
    fn parse(value: &OsString) -> Self {
        let text = value.to_string_lossy();
        // 0.1 compatibility: an existing file (even extension-less) wins over a managed id.
        if looks_like_core_id(&text) && !std::path::Path::new(value).is_file() {
            Self::Managed(text.into_owned())
        } else {
            Self::Path(PathBuf::from(value))
        }
    }
}

fn looks_like_core_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Debug, PartialEq, Eq)]
pub struct Cli {
    pub core: CoreSpec,
    /// Disks of one game in order; empty = no content (`--no-game`, or `--core` alone).
    pub roms: Vec<PathBuf>,
    pub data_dir: Option<PathBuf>,
    pub system_dir: Option<PathBuf>,
    pub save_dir: Option<PathBuf>,
    pub scale: Option<u32>,
    pub audio: bool,
    /// `false` with `--no-gamepad`.
    pub gamepad: bool,
    pub frames: Option<u64>,
    pub dump_frame: Option<PathBuf>,
    pub screen: Option<Screen>,
    pub dump_window: Option<PathBuf>,
    /// `--launch` (design v5.0 §4): checked against the core when it is loaded.
    pub launch: Option<String>,
    /// `false` with `--no-auto-fast-load`.
    pub auto_fast_load: bool,
    /// `--pad-device digital|dualshock` (design v7.0 §3.5): pad mode of this run, over the game's and the
    /// config's; checked against the core's `pad_devices` when it is loaded.
    pub pad_device: Option<String>,
}

/// No `--core`/`--rom`: the library window (also a double-click, or a Finder launch on macOS).
#[derive(Debug, PartialEq, Eq)]
pub struct LibraryCli {
    pub data_dir: Option<PathBuf>,
    pub system_dir: Option<PathBuf>,
    pub save_dir: Option<PathBuf>,
    pub audio: bool,
    pub gamepad: bool,
    pub screen: Option<LibraryScreen>,
    pub dump_window: Option<PathBuf>,
    /// `--wizard`: open the first-run wizard even when it was done.
    pub wizard: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoresAction {
    List,
    Refresh,
    /// Ids or `recommended`, in command-line order.
    Install(Vec<String>),
    Update,
    Remove(String),
    CheckBios(Option<String>),
    ListBios,
    /// `--install-bios id[:variant]`; `replace`: `--replace-user-bios` (backup then replace a user file).
    InstallBios {
        id: String,
        variant: Option<String>,
        replace: bool,
    },
    /// `--clear-dos-cache`: snapshots of the DOS folder games (design v4.0 §4).
    ClearDosCache,
    /// `--import-bios <file>` (design v3.0 §4): `name` = `--bios-name`, `unverified` = `--unverified` (both
    /// needed for an unknown file), `replace` = `--replace-user-bios`.
    ImportBios {
        file: PathBuf,
        name: Option<String>,
        unverified: bool,
        replace: bool,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct CoresCli {
    pub data_dir: Option<PathBuf>,
    /// Used by `--check-bios` (and by the manager for BIOS paths).
    pub system_dir: Option<PathBuf>,
    pub action: CoresAction,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Run(Box<Cli>),
    Library(Box<LibraryCli>),
    Cores(Box<CoresCli>),
    Help,
    Version,
}

/// The hidden argument of the dry-run child (ADR 0025 §5).
pub const DRY_RUN_CHILD_ARG: &str = "--dry-run-child";

/// The request file when the arguments are exactly `--dry-run-child <file>`: the child of a dry run. Looked for
/// before anything else, and by this exact shape only (never mixed with other options).
pub fn dry_run_child_request(args: &[OsString]) -> Option<PathBuf> {
    match args {
        [flag, file] if flag.as_os_str() == DRY_RUN_CHILD_ARG => Some(PathBuf::from(file)),
        _ => None,
    }
}

/// `emu-rust <version>[+<commit>]`.
pub fn version_line() -> String {
    format!("emu-rust {}", emu_ui::full_version())
}

enum ScreenArg {
    Game(Screen),
    Library(LibraryScreen),
}

pub fn parse<I: IntoIterator<Item = OsString>>(args: I) -> Result<Command, String> {
    let mut core = None;
    let mut roms: Vec<PathBuf> = Vec::new();
    let mut no_game = false;
    let mut replace_user_bios = false;
    let mut bios_name: Option<String> = None;
    let mut unverified = false;
    let mut data_dir = None;
    let mut system_dir = None;
    let mut save_dir = None;
    let mut scale = None;
    let mut audio = true;
    let mut gamepad = true;
    let mut frames = None;
    let mut dump_frame = None;
    let mut screen = None;
    let mut dump_window = None;
    let mut launch: Option<String> = None;
    let mut auto_fast_load = true;
    let mut pad_device: Option<String> = None;
    let mut wizard = false;
    let mut actions: Vec<CoresAction> = Vec::new();

    let mut it = args.into_iter().peekable();
    while let Some(arg) = it.next() {
        let name = arg.to_string_lossy().into_owned();
        if name == "--help" || name == "-h" {
            return Ok(Command::Help);
        }
        if name == "--version" || name == "-V" {
            return Ok(Command::Version);
        }
        // Finder (macOS) passes `-psn_0_12345` when launching an app bundle.
        if name.starts_with("-psn_") {
            continue;
        }
        let value = |it: &mut std::iter::Peekable<I::IntoIter>| {
            it.next().ok_or_else(|| format!("{name} expects a value"))
        };
        let text = |it: &mut std::iter::Peekable<I::IntoIter>| {
            value(it).map(|v| v.to_string_lossy().into_owned())
        };
        match name.as_str() {
            "--core" => core = Some(CoreSpec::parse(&value(&mut it)?)),
            "--rom" => roms.push(PathBuf::from(value(&mut it)?)),
            "--no-game" => no_game = true,
            "--list-bios" => actions.push(CoresAction::ListBios),
            "--clear-dos-cache" => actions.push(CoresAction::ClearDosCache),
            "--replace-user-bios" => replace_user_bios = true,
            "--import-bios" => actions.push(CoresAction::ImportBios {
                file: PathBuf::from(value(&mut it)?),
                name: None,
                unverified: false,
                replace: false,
            }),
            "--bios-name" => {
                let n = text(&mut it)?;
                // Names come from the catalogue; checked again when the command runs.
                if n.is_empty()
                    || n.contains("..")
                    || n.starts_with(['/', '\\'])
                    || n.contains('\\')
                {
                    return Err("--bios-name: invalid BIOS name".into());
                }
                bios_name = Some(n);
            }
            "--unverified" => unverified = true,
            "--install-bios" => {
                let spec = text(&mut it)?;
                let (id, variant) = match spec.split_once(':') {
                    Some((id, v)) => (id.to_owned(), Some(v.to_owned())),
                    None => (spec, None),
                };
                let ok = |t: &str| looks_like_core_id(t);
                if !ok(&id) || variant.as_deref().is_some_and(|v| !ok(v)) {
                    return Err(
                        "--install-bios expects an id of --list-bios (such as emutos:192fr, generaluser-gs)"
                            .into(),
                    );
                }
                actions.push(CoresAction::InstallBios {
                    id,
                    variant,
                    replace: false,
                });
            }
            "--data-dir" => data_dir = Some(PathBuf::from(value(&mut it)?)),
            "--dump-frame" => dump_frame = Some(PathBuf::from(value(&mut it)?)),
            "--dump-window" => dump_window = Some(PathBuf::from(value(&mut it)?)),
            "--system-dir" => system_dir = Some(PathBuf::from(value(&mut it)?)),
            "--save-dir" => save_dir = Some(PathBuf::from(value(&mut it)?)),
            "--no-audio" => audio = false,
            "--no-gamepad" => gamepad = false,
            "--no-auto-fast-load" => auto_fast_load = false,
            "--wizard" => wizard = true,
            "--pad-device" => {
                let t = text(&mut it)?;
                if t != "digital" && t != "dualshock" {
                    return Err("--pad-device expects digital or dualshock".into());
                }
                pad_device = Some(t);
            }
            "--launch" => {
                let t = text(&mut it)?;
                if t.trim().is_empty() {
                    return Err("--launch expects a command or a program name".into());
                }
                launch = Some(t);
            }
            "--screen" => {
                let screen_name = value(&mut it)?;
                let screen_name = screen_name.to_string_lossy();
                if let Some(tab) = screen_name
                    .split_once('=')
                    .and_then(|(page, tab)| match page {
                        "library-settings" => {
                            SettingsTab::from_key(tab).map(LibraryScreen::SettingsTab)
                        }
                        "cores" => CoresTab::from_key(tab).map(LibraryScreen::CoresTab),
                        _ => None,
                    })
                {
                    screen = Some(ScreenArg::Library(tab));
                    continue;
                }
                screen = Some(match screen_name.as_ref() {
                    "menu" => ScreenArg::Game(Screen::Menu),
                    "keys" => ScreenArg::Game(Screen::Keys),
                    "options" => ScreenArg::Game(Screen::CoreOptions),
                    "disks" => ScreenArg::Game(Screen::Disks),
                    "computer" => ScreenArg::Game(Screen::Computer),
                    "vkbd" => ScreenArg::Game(Screen::VirtualKeyboard),
                    "journal" => ScreenArg::Game(Screen::Journal),
                    "library" => ScreenArg::Library(LibraryScreen::Home),
                    "library-settings" => ScreenArg::Library(LibraryScreen::Settings),
                    "cores" => ScreenArg::Library(LibraryScreen::Cores),
                    "library-infos" => ScreenArg::Library(LibraryScreen::Infos),
                    "library-help" => ScreenArg::Library(LibraryScreen::Help),
                    "library-log" => ScreenArg::Library(LibraryScreen::Journal),
                    "library-launch" => ScreenArg::Library(LibraryScreen::Launch),
                    "library-tidy" => ScreenArg::Library(LibraryScreen::Tidy),
                    "library-tidy-report" => ScreenArg::Library(LibraryScreen::TidyReport),
                    "library-tidy-undo" => ScreenArg::Library(LibraryScreen::TidyUndo),
                    "wizard" => ScreenArg::Library(LibraryScreen::Wizard),
                    "custom-add" => ScreenArg::Library(LibraryScreen::CustomAdd),
                    "custom-sheet" => ScreenArg::Library(LibraryScreen::CustomSheet),
                    "custom-settings" => ScreenArg::Library(LibraryScreen::CustomSettings),
                    "switch-banner" => ScreenArg::Library(LibraryScreen::SwitchBanner),
                    "switch-preview" => ScreenArg::Library(LibraryScreen::SwitchPreview),
                    _ => {
                        return Err(
                            "--screen expects menu, keys, options, disks, computer, vkbd, journal, library, \
                                    library-settings, library-help, library-log, library-launch, library-tidy, \
                                    library-tidy-report, library-tidy-undo, wizard, custom-add, custom-sheet, \
                                    custom-settings, switch-banner, switch-preview, library-infos, cores, \
                                    library-settings=<games|covers|pads|computers|storage|custom|app> or \
                                    cores=<cores|per-system|bios>"
                                .into(),
                        );
                    }
                });
            }
            "--scale" => {
                let n: u32 = number(&name, &value(&mut it)?)?;
                if !(MIN_SCALE..=MAX_SCALE).contains(&n) {
                    return Err(format!(
                        "--scale must be between {MIN_SCALE} and {MAX_SCALE}"
                    ));
                }
                scale = Some(n);
            }
            "--frames" => frames = Some(number(&name, &value(&mut it)?)?),
            "--list-cores" => actions.push(CoresAction::List),
            "--refresh-cores" => actions.push(CoresAction::Refresh),
            "--update-cores" => actions.push(CoresAction::Update),
            "--remove-core" => {
                actions.push(CoresAction::Remove(core_id_arg(&name, text(&mut it)?)?))
            }
            "--install-core" => {
                let id = text(&mut it)?;
                if id != "recommended" {
                    core_id_arg(&name, id.clone())?;
                }
                match actions.last_mut() {
                    Some(CoresAction::Install(ids)) => ids.push(id),
                    _ => actions.push(CoresAction::Install(vec![id])),
                }
            }
            "--check-bios" => {
                let id = match it.peek() {
                    Some(next) if !next.to_string_lossy().starts_with('-') => {
                        Some(core_id_arg(&name, text(&mut it)?)?)
                    }
                    _ => None,
                };
                actions.push(CoresAction::CheckBios(id));
            }
            _ => return Err(format!("unknown option: {name}")),
        }
    }

    if replace_user_bios {
        match actions.last_mut() {
            Some(
                CoresAction::InstallBios { replace, .. } | CoresAction::ImportBios { replace, .. },
            ) => *replace = true,
            _ => {
                return Err("--replace-user-bios goes with --install-bios or --import-bios".into());
            }
        }
    }
    if bios_name.is_some() || unverified {
        match actions.last_mut() {
            Some(CoresAction::ImportBios {
                name,
                unverified: u,
                ..
            }) => {
                *name = bios_name.take();
                *u = unverified;
            }
            _ => return Err("--bios-name and --unverified go with --import-bios".into()),
        }
    }
    if no_game && !roms.is_empty() {
        return Err("--no-game and --rom cannot be used together".into());
    }
    if no_game && core.is_none() {
        return Err("--no-game needs --core".into());
    }
    let rom = roms.first().cloned();
    if let Some(first) = actions.first() {
        if actions.len() > 1 {
            return Err("only one core management command at a time \
                        (--install-core can be repeated)"
                .into());
        }
        if core.is_some() || rom.is_some() || no_game || screen.is_some() {
            return Err("core management commands cannot be used with \
                        --core, --rom or --screen"
                .into());
        }
        let ignored: Vec<&str> = [
            (save_dir.is_some(), "--save-dir"),
            (!audio, "--no-audio"),
            (!gamepad, "--no-gamepad"),
            (scale.is_some(), "--scale"),
            (frames.is_some(), "--frames"),
            (dump_frame.is_some(), "--dump-frame"),
            (dump_window.is_some(), "--dump-window"),
            (launch.is_some(), "--launch"),
            (!auto_fast_load, "--no-auto-fast-load"),
            (pad_device.is_some(), "--pad-device"),
            (wizard, "--wizard"),
        ]
        .into_iter()
        .filter_map(|(set, name)| set.then_some(name))
        .collect();
        if !ignored.is_empty() {
            return Err(format!(
                "no effect with a core management command: {}",
                ignored.join(", ")
            ));
        }
        return Ok(Command::Cores(Box::new(CoresCli {
            data_dir,
            system_dir,
            action: first.clone(),
        })));
    }

    if core.is_none() && rom.is_none() {
        if scale.is_some() || frames.is_some() || dump_frame.is_some() {
            return Err("--scale, --frames and --dump-frame need --core and --rom".into());
        }
        if launch.is_some() || !auto_fast_load || pad_device.is_some() {
            return Err("--launch, --no-auto-fast-load and --pad-device need --core".into());
        }
        let screen = match screen {
            None => None,
            Some(ScreenArg::Library(s)) => Some(s),
            Some(ScreenArg::Game(_)) => {
                return Err(
                    "--screen menu, keys, options, disks, computer and vkbd need --core".into(),
                );
            }
        };
        return Ok(Command::Library(Box::new(LibraryCli {
            data_dir,
            system_dir,
            save_dir,
            audio,
            gamepad,
            screen,
            dump_window,
            wizard,
        })));
    }

    let screen = match screen {
        None => None,
        Some(ScreenArg::Game(s)) => Some(s),
        Some(ScreenArg::Library(_)) => {
            return Err(
                "--screen library, library-settings, cores, library-launch and library-tidy \
                        are used without --core or --rom"
                    .into(),
            );
        }
    };
    if launch.is_some() && rom.is_none() {
        return Err("--launch needs --rom".into());
    }
    if wizard {
        return Err("--wizard is used without --core or --rom".into());
    }
    Ok(Command::Run(Box::new(Cli {
        core: core.ok_or("--core is required")?,
        roms,
        data_dir,
        system_dir,
        save_dir,
        scale,
        audio,
        gamepad,
        frames,
        dump_frame,
        screen,
        dump_window,
        launch,
        auto_fast_load,
        pad_device,
    })))
}

fn core_id_arg(name: &str, id: String) -> Result<String, String> {
    if looks_like_core_id(&id) {
        Ok(id)
    } else {
        Err(format!("{name}: invalid core id"))
    }
}

/// Data root: `--data-dir`, then `EMU_DATA_DIR` (if non-empty), then the platform data directory. Made
/// absolute (a relative root would otherwise follow the working directory).
pub fn resolve_root(
    cli: Option<PathBuf>,
    env: Option<OsString>,
    standard: Option<PathBuf>,
) -> Result<PathBuf, Message> {
    let root = cli
        .or_else(|| env.filter(|v| !v.is_empty()).map(PathBuf::from))
        .or(standard)
        .ok_or(native_text::NO_DATA_FOLDER)?;
    std::path::absolute(&root).map_err(|e| native_text::folder_refused("--data-dir", &e))
}

fn number<T: std::str::FromStr>(name: &str, v: &OsString) -> Result<T, String> {
    v.to_string_lossy()
        .parse()
        .map_err(|_| format!("{name} expects a positive whole number"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(OsString::from))
    }

    fn child(args: &[&str]) -> Option<PathBuf> {
        dry_run_child_request(&args.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn the_dry_run_child_is_recognised_by_its_exact_shape_only() {
        assert_eq!(
            child(&["--dry-run-child", "r.toml"]),
            Some(PathBuf::from("r.toml"))
        );
        assert_eq!(child(&["--dry-run-child"]), None);
        assert_eq!(child(&["--dry-run-child", "r", "--scale", "2"]), None);
        assert_eq!(child(&["--scale", "2", "--dry-run-child", "r"]), None);
        assert_eq!(child(&["--list-cores"]), None);
        assert_eq!(child(&[]), None);
        // Not a public option: the normal parser refuses it.
        assert!(p(&["--dry-run-child", "r.toml"]).is_err());
    }

    #[test]
    fn defaults() {
        let Command::Run(o) = p(&["--core", "c.so", "--rom", "r.bin"]).unwrap() else {
            panic!()
        };
        assert_eq!(o.scale, None);
        assert!(o.audio);
        assert_eq!(o.frames, None);
        assert_eq!(o.data_dir, None);
        assert_eq!(o.screen, None);
    }

    #[test]
    fn all_options() {
        let Command::Run(o) = p(&[
            "--core",
            "c.so",
            "--rom",
            "r.bin",
            "--scale",
            "2",
            "--frames",
            "600",
            "--dump-frame",
            "o.png",
            "--system-dir",
            "s",
            "--save-dir",
            "v",
            "--data-dir",
            "d",
            "--screen",
            "keys",
            "--dump-window",
            "w.png",
        ])
        .unwrap() else {
            panic!()
        };
        assert_eq!(o.scale, Some(2));
        assert_eq!(o.frames, Some(600));
        assert_eq!(o.dump_frame, Some(PathBuf::from("o.png")));
        assert_eq!(o.system_dir, Some(PathBuf::from("s")));
        assert_eq!(o.save_dir, Some(PathBuf::from("v")));
        assert_eq!(o.data_dir, Some(PathBuf::from("d")));
        assert_eq!(o.screen, Some(Screen::Keys));
        assert_eq!(o.core, CoreSpec::Path(PathBuf::from("c.so")));
        assert_eq!(o.dump_window, Some(PathBuf::from("w.png")));
    }

    #[test]
    fn several_disks_or_none() {
        let Command::Run(o) = p(&["--core", "hatari", "--rom", "a.st", "--rom", "b.st"]).unwrap()
        else {
            panic!()
        };
        assert_eq!(o.roms, vec![PathBuf::from("a.st"), PathBuf::from("b.st")]);
        for args in [
            &["--core", "hatari"][..],
            &["--core", "hatari", "--no-game"],
        ] {
            let Command::Run(o) = p(args).unwrap() else {
                panic!()
            };
            assert!(o.roms.is_empty());
        }
        let Command::Run(o) = p(&["--core", "hatari", "--screen", "vkbd"]).unwrap() else {
            panic!()
        };
        assert_eq!(o.screen, Some(Screen::VirtualKeyboard));
    }

    #[test]
    fn bios_commands() {
        assert_eq!(cores(&["--list-bios"]), CoresAction::ListBios);
        assert_eq!(cores(&["--clear-dos-cache"]), CoresAction::ClearDosCache);
        assert_eq!(
            cores(&["--install-bios", "generaluser-gs"]),
            CoresAction::InstallBios {
                id: "generaluser-gs".into(),
                variant: None,
                replace: false,
            }
        );
        assert_eq!(
            cores(&["--install-bios", "emutos"]),
            CoresAction::InstallBios {
                id: "emutos".into(),
                variant: None,
                replace: false
            }
        );
        assert_eq!(
            cores(&["--install-bios", "emutos:192fr", "--replace-user-bios"]),
            CoresAction::InstallBios {
                id: "emutos".into(),
                variant: Some("192fr".into()),
                replace: true
            }
        );
        assert!(p(&["--replace-user-bios"]).is_err());
        assert_eq!(
            cores(&["--import-bios", "/x/kick.rom"]),
            CoresAction::ImportBios {
                file: PathBuf::from("/x/kick.rom"),
                name: None,
                unverified: false,
                replace: false,
            }
        );
        assert_eq!(
            cores(&[
                "--import-bios",
                "k.rom",
                "--bios-name",
                "kick34005.A500",
                "--unverified",
                "--replace-user-bios"
            ]),
            CoresAction::ImportBios {
                file: PathBuf::from("k.rom"),
                name: Some("kick34005.A500".into()),
                unverified: true,
                replace: true,
            }
        );
        assert!(p(&["--bios-name", "x"]).is_err());
        assert!(p(&["--unverified"]).is_err());
        assert!(p(&["--import-bios", "k", "--bios-name", "../x"]).is_err());
        assert!(p(&["--import-bios", "k", "--bios-name", "/abs"]).is_err());
        assert!(p(&["--import-bios", "k", "--core", "puae"]).is_err());
        assert!(p(&["--install-bios", "../x"]).is_err());
        assert!(p(&["--install-bios", "emutos:a/b"]).is_err());
        assert!(p(&["--install-bios", "emutos", "--rom", "r"]).is_err());
    }

    #[test]
    fn launch_and_fast_load() {
        let Command::Run(o) = p(&[
            "--core",
            "cap32",
            "--rom",
            "s.dsk",
            "--launch",
            "RUN\"SORCERY",
            "--no-auto-fast-load",
        ])
        .unwrap() else {
            panic!()
        };
        assert_eq!(o.launch.as_deref(), Some("RUN\"SORCERY"));
        assert!(!o.auto_fast_load);
        let Command::Run(o) = p(&["--core", "c", "--rom", "r"]).unwrap() else {
            panic!()
        };
        assert!(o.launch.is_none() && o.auto_fast_load);
        assert!(p(&["--core", "cap32", "--launch", "RUN"]).is_err());
        assert!(p(&["--core", "cap32", "--rom", "r", "--launch", " "]).is_err());
        assert!(p(&["--launch", "RUN"]).is_err());
        assert!(p(&["--check-bios", "--no-auto-fast-load"]).is_err());
        assert!(USAGE.contains("emu-rust-cli --install-core recommended"));
        assert!(USAGE.contains("--launch") && USAGE.contains("--no-auto-fast-load"));
    }

    #[test]
    fn no_audio() {
        let Command::Run(o) = p(&["--core", "c", "--rom", "r", "--no-audio"]).unwrap() else {
            panic!()
        };
        assert!(!o.audio);
        assert!(o.gamepad);
    }

    #[test]
    fn no_gamepad() {
        let Command::Run(o) = p(&["--core", "c", "--rom", "r", "--no-gamepad"]).unwrap() else {
            panic!()
        };
        assert!(!o.gamepad && o.audio);
        let Command::Library(l) = p(&["--no-gamepad"]).unwrap() else {
            panic!()
        };
        assert!(!l.gamepad);
        assert!(USAGE.contains("--no-gamepad"));
    }

    #[test]
    fn errors() {
        assert!(p(&["--rom", "r"]).unwrap_err().contains("--core"));
        assert!(p(&["--no-game"]).unwrap_err().contains("--core"));
        assert!(p(&["--core", "c", "--rom", "r", "--no-game"]).is_err());
        assert!(p(&["--core"]).is_err());
        assert!(p(&["--core", "c", "--rom", "r", "--scale", "0"]).is_err());
        assert!(p(&["--core", "c", "--rom", "r", "--scale", "17"]).is_err());
        assert!(p(&["--core", "c", "--rom", "r", "--scale", "4294967295"]).is_err());
        assert!(p(&["--core", "c", "--rom", "r", "--frames", "x"]).is_err());
        assert!(p(&["--core", "c", "--rom", "r", "--screen", "x"]).is_err());
        assert!(p(&["--bogus"]).unwrap_err().contains("unknown option"));
        assert_eq!(p(&["--help"]).unwrap(), Command::Help);
        assert!(
            USAGE.contains(
                "Mega CD, PlayStation or 3DO CDs: --rom also takes an archive (.zip, .7z)"
            )
        );
        assert_eq!(p(&["--version"]).unwrap(), Command::Version);
        assert_eq!(p(&["-V"]).unwrap(), Command::Version);
        assert!(matches!(p(&[]).unwrap(), Command::Library(_)));
        assert!(version_line().starts_with("emu-rust "));
    }

    /// The terminal is in English whatever the language: no accented letter, no French space before a colon.
    #[test]
    fn the_terminal_speaks_english() {
        let errors = [
            &["--bogus"][..],
            &["--core"],
            &["--rom", "r"],
            &["--core", "c", "--scale", "99"],
            &["--core", "c", "--rom", "r", "--frames", "x"],
            &["--check-bios", "--no-audio"],
            &["--screen", "x"],
            &["--remove-core", "a/b"],
        ]
        .map(|args| p(args).unwrap_err());
        for text in errors.iter().map(String::as_str).chain([USAGE]) {
            assert!(text.is_ascii(), "{text}");
            assert!(!text.contains(" :"), "{text}");
        }
    }

    #[test]
    fn root_precedence() {
        let s = |x: &str| Some(PathBuf::from(x));
        let abs = |x: &str| std::path::absolute(x).unwrap();
        let e = |x: &str| Some(OsString::from(x));
        assert_eq!(resolve_root(s("a"), e("b"), s("c")).unwrap(), abs("a"));
        assert_eq!(resolve_root(None, e("b"), s("c")).unwrap(), abs("b"));
        assert_eq!(resolve_root(None, e(""), s("c")).unwrap(), abs("c"));
        assert!(resolve_root(None, None, None).is_err());
    }

    #[test]
    fn core_id_or_path() {
        let core = |c: &str| {
            let Command::Run(o) = p(&["--core", c, "--rom", "r"]).unwrap() else {
                panic!()
            };
            o.core
        };
        assert_eq!(core("gambatte"), CoreSpec::Managed("gambatte".into()));
        assert_eq!(core("./gambatte"), CoreSpec::Path("./gambatte".into()));
        assert!(matches!(core("a/b"), CoreSpec::Path(_)));
        assert!(matches!(core("g.so"), CoreSpec::Path(_)));
        // An existing extension-less file is a path (0.1 behaviour).
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("moncore");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(
            CoreSpec::parse(&file.clone().into_os_string()),
            CoreSpec::Path(file)
        );
    }

    #[test]
    fn library_mode() {
        let Command::Library(l) = p(&["--screen", "library-settings", "--no-audio"]).unwrap()
        else {
            panic!()
        };
        assert_eq!(l.screen, Some(LibraryScreen::Settings));
        assert!(!l.audio);
        let Command::Library(l) = p(&["--screen", "library-launch"]).unwrap() else {
            panic!()
        };
        assert_eq!(l.screen, Some(LibraryScreen::Launch));
        let Command::Library(l) = p(&["-psn_0_12345", "--data-dir", "d"]).unwrap() else {
            panic!()
        };
        assert_eq!(l.data_dir, Some(PathBuf::from("d")));
        assert_eq!(l.screen, None);
        assert!(!l.wizard);
        let Command::Library(l) = p(&["--wizard"]).unwrap() else {
            panic!()
        };
        assert!(l.wizard);
        let Command::Library(l) = p(&["--screen", "wizard"]).unwrap() else {
            panic!()
        };
        assert_eq!(l.screen, Some(LibraryScreen::Wizard));
        for (arg, screen) in [
            ("library-log", LibraryScreen::Journal),
            ("library-help", LibraryScreen::Help),
            ("library-tidy", LibraryScreen::Tidy),
            ("library-tidy-report", LibraryScreen::TidyReport),
            ("library-tidy-undo", LibraryScreen::TidyUndo),
            ("custom-add", LibraryScreen::CustomAdd),
            ("custom-sheet", LibraryScreen::CustomSheet),
            ("custom-settings", LibraryScreen::CustomSettings),
            ("switch-banner", LibraryScreen::SwitchBanner),
            ("switch-preview", LibraryScreen::SwitchPreview),
        ] {
            let Command::Library(l) = p(&["--screen", arg]).unwrap() else {
                panic!()
            };
            assert_eq!(l.screen, Some(screen));
        }
        assert!(p(&["--core", "c", "--rom", "r", "--wizard"]).is_err());
        assert!(p(&["--list-cores", "--wizard"]).is_err());
        let Command::Library(l) = p(&["--screen", "cores"]).unwrap() else {
            panic!()
        };
        assert_eq!(l.screen, Some(LibraryScreen::Cores));
        use {CoresTab as C, SettingsTab as S};
        for (arg, screen) in [
            ("library-infos", LibraryScreen::Infos),
            (
                "library-settings=games",
                LibraryScreen::SettingsTab(S::Games),
            ),
            (
                "library-settings=covers",
                LibraryScreen::SettingsTab(S::Covers),
            ),
            ("library-settings=pads", LibraryScreen::SettingsTab(S::Pads)),
            (
                "library-settings=computers",
                LibraryScreen::SettingsTab(S::Computers),
            ),
            (
                "library-settings=storage",
                LibraryScreen::SettingsTab(S::Storage),
            ),
            (
                "library-settings=custom",
                LibraryScreen::SettingsTab(S::Custom),
            ),
            ("library-settings=app", LibraryScreen::SettingsTab(S::App)),
            ("cores=cores", LibraryScreen::CoresTab(C::Cores)),
            ("cores=per-system", LibraryScreen::CoresTab(C::PerSystem)),
            ("cores=bios", LibraryScreen::CoresTab(C::Bios)),
        ] {
            let Ok(Command::Library(l)) = p(&["--screen", arg]) else {
                panic!("{arg}")
            };
            assert_eq!(l.screen, Some(screen));
        }
        for bad in [
            "cores=covers",
            "library-settings=bios",
            "library=games",
            "cores=",
        ] {
            let error = p(&["--screen", bad]).unwrap_err();
            assert!(
                error.contains("library-settings=") && error.contains("cores="),
                "{error}"
            );
        }
        assert!(matches!(p(&["-psn_0_1"]).unwrap(), Command::Library(_)));
        assert!(p(&["--screen", "menu"]).is_err());
        assert!(p(&["--scale", "2"]).is_err());
        assert!(p(&["--core", "c", "--rom", "r", "--screen", "library"]).is_err());
    }

    fn cores(args: &[&str]) -> CoresAction {
        let Command::Cores(c) = p(args).unwrap() else {
            panic!()
        };
        c.action
    }

    #[test]
    fn cores_commands() {
        assert_eq!(cores(&["--list-cores"]), CoresAction::List);
        assert_eq!(cores(&["--refresh-cores"]), CoresAction::Refresh);
        assert_eq!(cores(&["--update-cores"]), CoresAction::Update);
        assert_eq!(
            cores(&["--remove-core", "gambatte"]),
            CoresAction::Remove("gambatte".into())
        );
        assert_eq!(
            cores(&["--install-core", "recommended"]),
            CoresAction::Install(vec!["recommended".into()])
        );
        assert_eq!(
            cores(&["--install-core", "mesen", "--install-core", "snes9x"]),
            CoresAction::Install(vec!["mesen".into(), "snes9x".into()])
        );
        assert_eq!(cores(&["--check-bios"]), CoresAction::CheckBios(None));
        assert_eq!(
            cores(&["--check-bios", "--data-dir", "d"]),
            CoresAction::CheckBios(None)
        );
        assert_eq!(
            cores(&["--check-bios", "snes9x"]),
            CoresAction::CheckBios(Some("snes9x".into()))
        );
        let Command::Cores(c) = p(&["--data-dir", "d", "--list-cores"]).unwrap() else {
            panic!()
        };
        assert_eq!(c.data_dir, Some(PathBuf::from("d")));
    }

    #[test]
    fn cores_errors() {
        assert!(p(&["--install-core"]).is_err());
        assert!(p(&["--install-core", "../x"]).is_err());
        assert!(p(&["--remove-core", "a/b"]).is_err());
        assert!(p(&["--list-cores", "--update-cores"]).is_err());
        assert!(p(&["--list-cores", "--core", "c", "--rom", "r"]).is_err());
        assert!(p(&["--list-cores", "--screen", "cores"]).is_err());
        for extra in [
            &["--save-dir", "s"][..],
            &["--no-audio"],
            &["--no-gamepad"],
            &["--scale", "2"],
            &["--dump-window", "w.png"],
            &["--frames", "3"],
            &["--dump-frame", "f.png"],
        ] {
            let mut args = vec!["--check-bios"];
            args.extend_from_slice(extra);
            let e = p(&args).unwrap_err();
            assert!(e.contains(extra[0]), "{e}");
        }
    }

    #[test]
    fn cores_command_keeps_system_dir() {
        let Command::Cores(c) = p(&["--system-dir", "bios", "--check-bios"]).unwrap() else {
            panic!()
        };
        assert_eq!(c.system_dir, Some(PathBuf::from("bios")));
        assert_eq!(c.action, CoresAction::CheckBios(None));
    }
}
