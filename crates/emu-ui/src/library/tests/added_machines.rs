//! `[[added_machines]]` of `cores.toml` from the library down to the mock core (design v8.6, keyboard and mouse, §7.3):
//! settings, start mode, virtual keyboard, refusal without the system files, « Ordinateurs » menu.

use std::collections::BTreeMap;

use emu_assets::cores::{AddedInput, AddedMachine, PortDevice};
use emu_library::{CustomSystemDraft, DefinitionOrigin};

use super::added_computers::{CORE, MACHINE, Table, table};
use super::e2e::build;
use super::home_screen::{By, DEVICES, focused, open_computers, press, settled, shows};
use super::*;
use crate::NavKey;
use crate::app::App;
use crate::computer::input::KeyboardMode;
use crate::computer::withheld::tests::MOCK;
use crate::cores_ui::test_machines;
use crate::{GamePreparation, LaunchOptions};

fn in_child(test: &str) -> bool {
    super::in_child(
        module_path!(),
        test,
        &[("MOCK_EXTENSIONS", "dsk"), ("MOCK_WRITE_CONTENT", "1")],
    )
}

/// The entry of the machine of [`table`], which has no database.
fn entry() -> AddedMachine {
    AddedMachine {
        core: CORE.into(),
        ..AddedMachine::default()
    }
}

fn pairs(list: &[(&str, &str)]) -> BTreeMap<String, String> {
    list.iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// The machine with one disk.
fn with_a_disk(machine: AddedMachine) -> Table {
    test_machines::set(vec![machine]);
    let mut t = table(&["dsk"], true, "");
    t.put("Game.dsk", b"disk");
    t.scan();
    t
}

/// Launched from the library with these settings.
fn play(t: &mut Table, config: &Config) -> App {
    let (request, prepared) = t.play().expect("launched");
    let options = LaunchOptions {
        config: config.clone(),
        ..t.options(&request)
    };
    build(options, prepared)
}

fn value(app: &mut App, key: &str) -> String {
    let options = app.emulator().options();
    let option = options.into_iter().find(|o| o.key == key);
    option.unwrap().current
}

const COLOR: &str = "mock_color";
const SPEED: &str = "mock_speed";

#[test]
fn the_settings_of_a_machine_are_under_those_of_the_player() {
    if !in_child("the_settings_of_a_machine_are_under_those_of_the_player") {
        return;
    }
    let mut t = with_a_disk(AddedMachine {
        options: pairs(&[(SPEED, "2")]),
        copy_options: pairs(&[(COLOR, "blue")]),
        ..entry()
    });
    let mut app = play(&mut t, &Config::default());
    assert_eq!(
        (value(&mut app, COLOR), value(&mut app, SPEED)),
        ("blue".into(), "2".into())
    );
    // « Réglages par défaut » of the game, then of every game.
    app.set_game_scope(true);
    app.set_option(COLOR, "red");
    app.set_option(SPEED, "3");
    assert_eq!(app.own_options().len(), 2);
    app.restore_default_options();
    assert_eq!(
        (value(&mut app, COLOR), value(&mut app, SPEED)),
        ("blue".into(), "2".into())
    );
    assert!(app.own_options().is_empty());
    app.set_game_scope(false);
    app.set_option(SPEED, "3");
    app.restore_default_options();
    assert_eq!(
        (value(&mut app, COLOR), value(&mut app, SPEED)),
        ("blue".into(), "2".into())
    );
    assert!(app.detach().config.core_options.is_empty());

    // The default of the core is a choice too, and it is kept.
    app.set_option(COLOR, "red");
    let config = app.detach().config;
    assert_eq!(config.core_options[CORE][COLOR], "red");
    drop(app);
    let mut app = play(&mut t, &config);
    assert_eq!(value(&mut app, COLOR), "red");
    assert_eq!(value(&mut app, SPEED), "2");
    // The setting of the core wins when the game gives its own up.
    app.set_game_scope(true);
    app.set_option(COLOR, "green");
    app.detach();
    drop(app);
    let mut app = play(&mut t, &config);
    assert_eq!(value(&mut app, COLOR), "green");
    app.set_game_scope(true);
    app.restore_default_options();
    assert_eq!(value(&mut app, COLOR), "red");
}

/// The write protection is lifted on the working copy only, never on the file of the player.
#[test]
fn the_settings_of_a_copy_stay_away_from_the_file_of_the_player() {
    if !in_child("the_settings_of_a_copy_stay_away_from_the_file_of_the_player") {
        return;
    }
    let mut t = with_a_disk(AddedMachine {
        options: pairs(&[(SPEED, "2")]),
        copy_options: pairs(&[(COLOR, "blue")]),
        ..entry()
    });
    let mut app = t.session();
    assert_eq!(value(&mut app, COLOR), "blue");
    drop(app);
    let originals = t.originals();
    assert_eq!(originals.len(), 1);
    assert_eq!(originals[0].1, b"disk");
    assert_eq!(
        t.written_copies().len(),
        1,
        "the copy is the one written to"
    );

    let (request, _) = t.play().expect("launched");
    let in_place = LaunchOptions {
        spec: Some(ContentSpec::File(originals[0].0.clone())),
        ..t.options(&request)
    };
    let mut app = build(in_place, None);
    assert_eq!(value(&mut app, COLOR), "red");
    assert_eq!(value(&mut app, SPEED), "2");
    // Nor do the defaults of the game bring them.
    app.set_game_scope(false);
    app.restore_default_options();
    app.set_game_scope(true);
    app.set_option(COLOR, "green");
    app.restore_default_options();
    assert_eq!(value(&mut app, COLOR), "red");
}

/// What the mock core wrote below the saves in its file `name`.
fn noted(t: &Table, name: &str) -> String {
    fn find(dir: &Path, name: &str) -> Option<PathBuf> {
        let entries = std::fs::read_dir(dir).ok()?.map(|e| e.unwrap().path());
        entries.into_iter().find_map(|path| {
            if path.is_dir() {
                find(&path, name)
            } else {
                path.ends_with(name).then_some(path)
            }
        })
    }
    let path = find(&t.dirs.saves, name).unwrap_or_else(|| panic!("no {name}"));
    std::fs::read_to_string(path).unwrap()
}

/// The devices of the ports, the access to the files and the options shown first.
#[test]
fn a_machine_gets_all_that_its_entry_says() {
    let envs = [
        ("MOCK_EXTENSIONS", "dsk"),
        ("MOCK_CONTROLLERS", "1,259;1,259"),
        ("MOCK_PORT_INPUT", "1"),
        ("MOCK_KEYBOARD", "poll"),
        ("MOCK_VFS", "1"),
    ];
    let test = "a_machine_gets_all_that_its_entry_says";
    if !super::in_child(module_path!(), test, &envs) {
        return;
    }
    let mut t = with_a_disk(AddedMachine {
        ports: vec![PortDevice {
            port: 1,
            device: 259,
        }],
        vfs: true,
        featured_options: vec![SPEED.into()],
        ..entry()
    });
    let mut app = play(&mut t, &Config::default());
    assert_eq!(app.featured_keys(), [SPEED]);
    app.frame_with_keys(&[winit::keyboard::KeyCode::Space]);
    drop(app);
    let ports = noted(&t, "mock-ports.txt");
    assert!(ports.contains("device=259 pad=0 keys=32 own=32"), "{ports}");
    let vfs = noted(&t, "mock-vfs.txt");
    assert!(vfs.starts_with("version=3"), "{vfs}");
}

/// F10 opens a menu of the core that lists the folders of the player.
#[test]
fn the_macintosh_core_never_sees_the_key_of_its_menu() {
    let envs = [("MOCK_EXTENSIONS", "dsk"), ("MOCK_PORT_INPUT", "1")];
    let test = "the_macintosh_core_never_sees_the_key_of_its_menu";
    if !super::in_child(module_path!(), test, &envs) {
        return;
    }
    let mut t = with_a_disk(entry());
    let (request, _) = t.play().expect("launched");
    let name = format!("minivmac_libretro{}", std::env::consts::DLL_SUFFIX);
    let core = t.dirs.cores.join(name);
    std::fs::copy(&request.core_path, &core).unwrap();
    let mut app = build(
        LaunchOptions {
            core,
            ..t.options(&request)
        },
        None,
    );
    use winit::keyboard::KeyCode;
    app.frame_with_keys(&[KeyCode::F10, KeyCode::KeyQ]);
    drop(app);
    let ports = noted(&t, "mock-ports.txt");
    assert!(ports.contains("keys=113"), "{ports}");
    assert!(!ports.contains("291"), "{ports}");
}

/// The options to start `request` with a copy of its core under another name, that of a core with rules of its own.
fn under_the_name(t: &Table, request: &LaunchRequest, id: &str) -> LaunchOptions {
    let name = format!("{id}_libretro{}", std::env::consts::DLL_SUFFIX);
    let core = t.dirs.cores.join(name);
    let info = |id: &str| t.dirs.cores.join(format!("info/{id}_libretro.info"));
    if core != request.core_path {
        std::fs::copy(&request.core_path, &core).unwrap();
        std::fs::copy(info(CORE), info(id)).unwrap();
    }
    LaunchOptions {
        core,
        ..t.options(request)
    }
}

/// As the menu of px68k among the keys of its pad.
#[test]
fn a_withheld_value_is_neither_shown_nor_sent() {
    if !in_child("a_withheld_value_is_neither_shown_nor_sent") {
        return;
    }
    let mut t = with_a_disk(entry());
    let (request, _) = t.play().expect("launched");
    let launch = |saved: &[(&str, &str)]| {
        let mut options = under_the_name(&t, &request, MOCK);
        let of_core = &mut options.config.core_options;
        of_core.insert(MOCK.into(), pairs(saved));
        build(options, None)
    };
    // The default of the core, then what the player saved before.
    assert_eq!(value(&mut launch(&[]), COLOR), "green");
    let mut app = launch(&[(COLOR, "blue"), (SPEED, "2")]);
    assert_eq!(value(&mut app, COLOR), "green");
    assert_eq!(value(&mut app, SPEED), "2");
    let color = app.shown_options().iter().find(|o| o.key == COLOR).unwrap();
    let values: Vec<&str> = color.values.iter().map(|v| v.value.as_str()).collect();
    assert_eq!(values, ["green"]);
    assert_eq!((&*color.current, &*color.default), ("green", "green"));
    let speed = app.shown_options().iter().find(|o| o.key == SPEED).unwrap();
    assert_eq!((speed.values.len(), &*speed.default), (3, "1"));

    for game in [true, false] {
        app.set_game_scope(game);
        app.set_option(COLOR, "red");
        assert_eq!(value(&mut app, COLOR), "green");
        app.default_game_options();
        app.restore_default_options();
        assert_eq!(value(&mut app, COLOR), "green");
    }
    assert!(app.own_options().is_empty());
    assert!(app.detach().config.core_options.is_empty());
}

/// px68k starts with the first two disks in its two drives: the last one used would take the place of the second.
#[test]
fn a_core_that_fills_its_drives_does_not_get_the_last_disk_again() {
    let envs = [("MOCK_EXTENSIONS", "dsk|m3u"), ("MOCK_DISK", "ext")];
    let test = "a_core_that_fills_its_drives_does_not_get_the_last_disk_again";
    if !super::in_child(module_path!(), test, &envs) {
        return;
    }
    test_machines::set(vec![entry()]);
    let mut t = table(&["dsk"], true, "supported_extensions = \"dsk|m3u\"");
    for n in 1..=3 {
        t.put(&format!("Game (Disk {n}).dsk"), b"disk");
    }
    t.scan();
    let (request, _) = t.play().expect("launched");
    for (id, again) in [(CORE, true), (MOCK, false)] {
        let start = || build(under_the_name(&t, &request, id), None);
        let mut app = start();
        app.insert_disk(Some(2));
        app.detach();
        drop(app);
        let mut app = start();
        let current = app.emulator().disks().expect("a drive").current();
        assert_eq!(current == Some(2), again, "{id}: {current:?}");
        // The menu knows both drives, and does not put a disk in the two of them.
        let disks = app.shown_disks();
        let expected = if again {
            (Some(2), None)
        } else {
            (Some(1), Some(0))
        };
        assert_eq!((disks.current, disks.other_drive), expected, "{id}");
        if !again {
            app.insert_disk(Some(0));
            let disks = app.shown_disks();
            assert_eq!((disks.current, disks.other_drive), expected);
        }
    }
}

/// The settings of the core are shared by all its machines, whose defaults differ.
#[test]
fn a_choice_for_every_game_is_kept_even_when_it_is_the_default_of_this_one() {
    if !in_child("a_choice_for_every_game_is_kept_even_when_it_is_the_default_of_this_one") {
        return;
    }
    let mut t = with_a_disk(AddedMachine {
        options: pairs(&[("mock_absent", "1")]),
        copy_options: pairs(&[(COLOR, "blue")]),
        ..entry()
    });
    let mut app = play(&mut t, &Config::default());
    // As the screen of the options does, the values are read first.
    app.restore_default_options();
    app.set_option(COLOR, "blue");
    // No other default than that of the core: not written, as before.
    app.set_option(SPEED, "1");
    let config = app.detach().config;
    assert_eq!(config.core_options[CORE], pairs(&[(COLOR, "blue")]));
    drop(app);

    // Opened in its place, the game has the default of the core, which is protected for all.
    let (request, _) = t.play().expect("launched");
    let original = t.originals()[0].0.clone();
    let in_place = LaunchOptions {
        spec: Some(ContentSpec::File(original)),
        ..t.options(&request)
    };
    let mut app = build(in_place, None);
    app.set_option(COLOR, "red");
    let config = app.detach().config;
    assert_eq!(config.core_options[CORE], pairs(&[(COLOR, "red")]));
    drop(app);
    let mut app = play(&mut t, &config);
    assert_eq!(value(&mut app, COLOR), "red");

    // Given up by the player, for the game then for all; the core is only told of what it announced.
    app.set_game_scope(true);
    app.set_option(COLOR, "green");
    app.restore_default_options();
    assert_eq!(value(&mut app, COLOR), "red");
    app.set_game_scope(false);
    app.restore_default_options();
    assert_eq!(value(&mut app, COLOR), "blue");
    assert!(app.detach().config.core_options.is_empty());
    assert!(!app.said().contains("mock_absent"), "{}", app.said());
}

/// Two machines of one core read the same files, as the MSX and the MSX2 of fmsx.
#[test]
fn the_command_line_guesses_no_machine_among_several() {
    if !in_child("the_command_line_guesses_no_machine_among_several") {
        return;
    }
    let speed = |database: Option<&str>, value: &str| AddedMachine {
        database: database.map(str::to_owned),
        options: pairs(&[(SPEED, value)]),
        ..entry()
    };
    const MSX2: &str = "Microsoft - MSX2";
    let mut t = with_a_disk(speed(None, "2"));
    test_machines::set(vec![speed(None, "2"), speed(Some(MSX2), "3")]);
    let (request, _) = t.play().expect("launched");
    let launch = |t: &Table, system: Option<&str>| {
        let options = LaunchOptions {
            game_system: system.map(str::to_owned),
            ..t.options(&request)
        };
        let mut app = build(options, None);
        (value(&mut app, SPEED), app.said())
    };
    // The only machine of the core.
    assert_eq!(launch(&t, None).0, "2");
    add_machine(&t.dirs, (MSX2, "msx2", CORE));
    crate::publish_catalog(&t.dirs);
    let (value, said) = launch(&t, None);
    assert_eq!(value, "1");
    let refused = crate::ui::text::SEVERAL_MACHINES.get(Lang::Fr);
    assert!(said.contains(refused), "{said}");
    for (system, expected) in [(MACHINE, "2"), (MSX2, "3")] {
        let (value, said) = launch(&t, Some(system));
        assert_eq!(value, expected);
        assert!(!said.contains(refused), "{said}");
    }
}

#[test]
fn an_official_machine_takes_nothing_from_an_entry() {
    if !in_child("an_official_machine_takes_nothing_from_an_entry") {
        return;
    }
    let mut t = with_a_disk(AddedMachine {
        options: pairs(&[(SPEED, "2")]),
        keyboard: Some("thomson".into()),
        input: Some(AddedInput::Joystick),
        ..entry()
    });
    let (request, _) = t.play().expect("launched");
    let mut app = build(
        LaunchOptions {
            game_system: Some("Atari - ST".into()),
            computer: true,
            ..t.options(&request)
        },
        None,
    );
    assert_eq!(value(&mut app, SPEED), "1");
    // The keyboard of a core added by the player, as before.
    let session = app.session().unwrap();
    assert_eq!(session, (KeyboardMode::Keyboard, "pc".into()));
}

#[test]
fn a_try_has_the_settings_of_the_launch() {
    if !in_child("a_try_has_the_settings_of_the_launch") {
        return;
    }
    let mut t = with_a_disk(AddedMachine {
        options: pairs(&[(SPEED, "2")]),
        copy_options: pairs(&[(COLOR, "blue")]),
        ..entry()
    });
    t.h.ui.config.custom_systems.works_for_me.clear();
    let seen = t.dirs.root.join("request.txt");
    // `$1`: the request of the dry run.
    let script = r#"cp "$1" "$SEEN"; echo 'outcome = "ran"' > "$(dirname "$1")/result.toml""#;
    t.h.ui.custom.command = Some(crate::DryRunCommand {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), script.into(), "sh".into()],
        env: vec![("SEEN".into(), seen.clone().into())],
    });
    assert!(t.play().is_none(), "the question first");
    let events = t.h.key(Key::Enter);
    t.go_on(events).expect("launched after the try");
    let request = std::fs::read_to_string(seen).unwrap();
    for (key, value) in [(SPEED, "2"), (COLOR, "blue")] {
        assert!(request.contains(&format!("\"{key}\"")), "{request}");
        assert!(request.contains(&format!("\"{value}\"")), "{request}");
    }
}

/// The VFS of a try is not limited to the copy: the core could open the other disks of the player.
#[test]
fn a_computer_that_needs_the_vfs_is_not_tried() {
    if !in_child("a_computer_that_needs_the_vfs_is_not_tried") {
        return;
    }
    let mut t = with_a_disk(AddedMachine {
        vfs: true,
        ..entry()
    });
    t.h.ui.config.custom_systems.works_for_me.clear();
    assert!(t.play().is_none(), "the question first");
    let Some(Dialog::Custom(CustomDialog::Untested { tried, .. })) = &t.h.ui.dialog else {
        panic!("the warning");
    };
    assert_eq!(*tried, Err(super::text::NOT_TRIED_FAILED));
}

#[test]
fn the_start_mode_is_the_one_of_the_machine_until_the_player_chooses() {
    if !in_child("the_start_mode_is_the_one_of_the_machine_until_the_player_chooses") {
        return;
    }
    use crate::config_computer::KeyboardModeSetting as Setting;
    let mut t = with_a_disk(entry());
    let mode = |t: &mut Table, setting| {
        let mut config = Config::default();
        config.computer.keyboard_mode = setting;
        play(t, &config).session().expect("a session").0
    };
    // Without anything said: the keyboard, that of a PC.
    let app = play(&mut t, &Config::default());
    let session = app.session().unwrap();
    assert_eq!(session, (KeyboardMode::Keyboard, "pc".into()));
    drop(app);

    test_machines::set(vec![AddedMachine {
        input: Some(AddedInput::Joystick),
        keyboard: Some("zx_spectrum".into()),
        ..entry()
    }]);
    // The general setting goes before the machine.
    assert_eq!(mode(&mut t, Setting::Keyboard), KeyboardMode::Keyboard);
    let mut app = play(&mut t, &Config::default());
    let session = app.session().unwrap();
    assert_eq!(session, (KeyboardMode::Joystick, "zx_spectrum".into()));
    // Changed in the game, and kept over the general setting.
    app.switch_keyboard_mode();
    app.detach();
    drop(app);
    assert_eq!(mode(&mut t, Setting::Auto), KeyboardMode::Keyboard);
    assert_eq!(mode(&mut t, Setting::Joystick), KeyboardMode::Keyboard);

    test_machines::set(vec![AddedMachine {
        keyboard: Some("no_such_keyboard".into()),
        ..entry()
    }]);
    let app = play(&mut t, &Config::default());
    assert_eq!(app.session().unwrap().1, "pc");
}

/// As the X68000: its core crashes without them.
#[test]
fn a_launch_without_the_files_of_the_core_is_refused() {
    if !in_child("a_launch_without_the_files_of_the_core_is_refused") {
        return;
    }
    let mut t = with_a_disk(entry());
    let (request, _) = t.play().expect("nothing is required");
    test_machines::set(vec![AddedMachine {
        required_files: vec!["keropi/iplrom.dat".into(), "keropi/cgrom.dat".into()],
        ..entry()
    }]);
    let folder = t.dirs.system.join("keropi");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("cgrom.dat"), b"unexpected").unwrap();

    t.h.ui.config.custom_systems.works_for_me.clear();
    assert!(t.play().is_none());
    let Some(Dialog::Message(message)) = &t.h.ui.dialog else {
        panic!("a refusal without any other choice");
    };
    for l in Lang::ALL {
        let shown = message.shown(l);
        assert!(shown.contains("keropi/iplrom.dat"), "{shown}");
        assert!(!shown.contains("cgrom"), "{shown}");
    }
    // The command line, with the added machine or without.
    for system in [t.options(&request).game_system, None] {
        // Not a core: refused before it is opened.
        let options = LaunchOptions {
            game_system: system,
            core: t.dirs.root.join(format!("{CORE}_libretro.so")),
            ..t.options(&request)
        };
        let refused = crate::prepare_game(&options, &mut |_, _| {}).unwrap_err();
        assert!(refused.log().contains("keropi/iplrom.dat"));
        let error = App::build(options, None, true).err().expect("refused");
        assert!(error.to_string().contains("keropi/iplrom.dat"));
    }

    // Any content will do.
    std::fs::write(folder.join("iplrom.dat"), b"unexpected").unwrap();
    assert!(matches!(
        crate::prepare_game(&t.options(&request), &mut |_, _| {}),
        Ok(GamePreparation::NotNeeded)
    ));
    let known = format!("{CORE}@{MACHINE}");
    t.h.ui.config.custom_systems.works_for_me.insert(known);
    assert!(t.play().is_some());
}

/// Those of the contract, in the order of the menu: name and database, id, core.
const MACHINES: [(&str, &str, &str); 8] = [
    ("Acorn - BBC Micro", "bbcmicro", "b2"),
    ("Apple - II", "apple2", "applewin"),
    ("Atari - 8-bit Family", "atari800", "atari800"),
    ("Commodore - 128", "c128", "vice_x128"),
    ("Commodore - VIC-20", "vic20", "vice_xvic"),
    ("NEC - PC-88", "pc88", "quasi88"),
    ("Sinclair - ZX Spectrum", "zxspectrum", "fuse"),
    ("Thomson - MOTO", "thomson", "theodore"),
];

fn add_machine(dirs: &DataDirs, (name, id, core): (&str, &str, &str)) {
    let draft = CustomSystemDraft {
        id: id.into(),
        name: name.into(),
        database: Some(name.into()),
        extensions: vec!["dsk".into()],
        dats: Vec::new(),
        screenscraper: None,
        igdb: None,
        cores: vec![core.into()],
        ignored_firmware: Vec::new(),
        computer: true,
        origin: DefinitionOrigin {
            core: core.into(),
            info_name: None,
            created_by: "8.6.0".into(),
            created_unix: 1_764_028_800,
        },
    };
    std::fs::create_dir_all(&dirs.custom_systems).unwrap();
    let official = emu_library::Catalog::official();
    emu_library::write_custom(&dirs.custom_systems, &draft, &official).unwrap();
}

/// The entries of the open menu below the official ones, which are always there.
fn entries(h: &mut Harness) -> Vec<String> {
    settled(h);
    open_computers(h, By::Keyboard);
    let official = [
        text::DESKTOP_BUTTON,
        text::AMIGA_DESKTOP_BUTTON,
        text::CPC_BASIC_BUTTON,
        text::C64_BASIC_BUTTON,
    ];
    for label in official {
        assert_eq!(focused(h), label.get(Lang::Fr));
        press(h, By::Keyboard, NavKey::Down);
    }
    let mut found: Vec<String> = Vec::new();
    loop {
        let at = focused(h);
        if found.contains(&at) || !MACHINES.iter().any(|m| m.0 == at) {
            break;
        }
        found.push(at);
        press(h, By::Keyboard, NavKey::Down);
    }
    // The menu goes round.
    assert_eq!(focused(h), text::DESKTOP_BUTTON.get(Lang::Fr));
    // None is there without being reachable: greyed.
    for (name, ..) in MACHINES {
        let reached = found.iter().any(|f| f == name);
        assert_eq!(shows(h, name), reached, "{name}: {found:?}");
    }
    press(h, By::Keyboard, NavKey::Back);
    press(h, By::Keyboard, NavKey::Back);
    found
}

#[test]
fn the_menu_has_the_added_machines_whose_core_is_installed() {
    if !in_child("the_menu_has_the_added_machines_whose_core_is_installed") {
        return;
    }
    let mut machines: Vec<AddedMachine> = MACHINES
        .iter()
        .map(|(name, _, core)| AddedMachine {
            core: (*core).into(),
            database: Some((*name).into()),
            no_game: true,
            ..AddedMachine::default()
        })
        .collect();
    test_machines::set(machines.clone());
    let mut h = harness(false);
    // No card behind the menu.
    h.ui.games.clear();
    h.ui.refilter(None);
    let dirs = h.ui.dirs.clone();
    let file = |core: &str| {
        let name = format!("{core}_libretro{}", std::env::consts::DLL_SUFFIX);
        dirs.cores.join(name)
    };
    for (.., core) in MACHINES {
        std::fs::write(file(core), b"core").unwrap();
    }
    assert!(entries(&mut h).is_empty(), "none is added");
    for machine in MACHINES {
        add_machine(&dirs, machine);
    }
    crate::publish_catalog(&dirs);
    let all: Vec<&str> = MACHINES.iter().map(|m| m.0).collect();
    assert_eq!(entries(&mut h), all);
    for (name, id, core) in MACHINES {
        let others: Vec<&str> = all.iter().copied().filter(|n| *n != name).collect();
        std::fs::remove_file(file(core)).unwrap();
        assert_eq!(entries(&mut h), others, "{core} removed");
        std::fs::write(file(core), b"core").unwrap();
        assert_eq!(entries(&mut h), all, "{core} installed again");
        let definition = dirs.custom_systems.join(format!("{id}.toml"));
        let kept = std::fs::read(&definition).unwrap();
        std::fs::remove_file(&definition).unwrap();
        crate::publish_catalog(&dirs);
        assert_eq!(entries(&mut h), others, "{id} removed");
        std::fs::write(&definition, kept).unwrap();
        crate::publish_catalog(&dirs);
    }

    // The last one starts, with the keyboard or the pad.
    for by in DEVICES {
        open_computers(&mut h, by);
        for _ in 0..11 {
            press(&mut h, by, NavKey::Down);
        }
        assert_eq!(focused(&mut h), "Thomson - MOTO");
        press(&mut h, by, NavKey::Activate);
        h.frame(Vec::new());
        let Some(Dialog::Custom(CustomDialog::Accept { request })) = &h.ui.dialog else {
            panic!("{by:?}: not launched");
        };
        assert_eq!(request.content, GameContent::NoGame);
        assert_eq!(request.core.as_str(), "theodore");
        assert_eq!(request.title, "Thomson - MOTO");
        press(&mut h, by, NavKey::Back);
    }

    // An entry that does not start without a game.
    machines[0].no_game = false;
    test_machines::set(machines);
    assert_eq!(entries(&mut h), all[1..]);
}
