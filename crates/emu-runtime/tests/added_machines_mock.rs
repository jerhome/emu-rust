// The mock core only builds on Unix.
#![cfg_attr(not(unix), allow(unused_imports, dead_code))]
// `std::env::set_var` is `unsafe` (edition 2024): the mock core reads its protocol with getenv().
#![allow(unsafe_code)]
#![cfg(unix)]
//! What the runtime owes the preset machines (design v8.6-clavier-souris §7.1): the keyboard by both ways on
//! several ports, a device per port, the mouse, start without content, and writable working copies.
//! The `MOCK_*` variables are process-global: this binary holds a single test running the scenarios in sequence.

#[path = "../../../tests/support/mock_core.rs"]
mod mock_core;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use emu_runtime::{
    CollectSink, ContentSpec, Emulator, EmulatorOptions, InputBackend, JoypadButton, MediaPolicy,
    MediaRules, MediaSet, MouseButton, NullInput, RetroKey, SaveScope, ScriptedInput,
};
use mock_core::Variant;

const VARS: [&str; 6] = [
    "MOCK_CONTROLLERS",
    "MOCK_KEYBOARD",
    "MOCK_MOUSE",
    "MOCK_NO_GAME",
    "MOCK_PORT_INPUT",
    "MOCK_WRITE_CONTENT",
];

const PAD: u32 = 1;
const KEYBOARD: u32 = 3;
/// `RETRO_DEVICE_SUBCLASS(RETRO_DEVICE_KEYBOARD, 0)`: the ZX81 joystick-as-keyboard type of `81`.
const KEYBOARD_SUBCLASS: u32 = 259;

/// Sets exactly `vars` among the mock protocol variables.
fn set_protocol(vars: &[(&str, &str)]) {
    for name in VARS {
        // SAFETY: the only test of this binary; no other thread reads or writes the environment meanwhile.
        unsafe { std::env::remove_var(name) };
    }
    for (name, value) in vars {
        // SAFETY: as above.
        unsafe { std::env::set_var(name, value) };
    }
}

struct Env {
    root: PathBuf,
    _tmp: tempfile::TempDir,
}

impl Env {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        Self {
            root: tmp.path().canonicalize().unwrap(),
            _tmp: tmp,
        }
    }

    fn options(&self, port_devices: Vec<(u32, u32)>) -> EmulatorOptions {
        let data = self.root.join("data");
        EmulatorOptions {
            system_dir: data.join("system"),
            save_dir: data.join("saves"),
            cache_dir: data.join("cache"),
            state_dir: data.join("states"),
            assets_dir: data.join("assets"),
            core_save_scope: SaveScope::Core,
            port_devices,
            ..EmulatorOptions::default()
        }
    }

    fn rom(&self) -> PathBuf {
        let path = self.root.join("Game.bin");
        fs::write(&path, b"rom").unwrap();
        path
    }

    /// Content of the mock's file `name`, wherever the core's save folder is.
    fn saved(&self, name: &str) -> String {
        fn walk(dir: &Path, name: &str, out: &mut String) {
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, name, out);
                } else if path.file_name().is_some_and(|n| n == name) {
                    out.push_str(&fs::read_to_string(&path).unwrap());
                }
            }
        }
        let mut text = String::new();
        walk(&self.root.join("data/saves"), name, &mut text);
        text
    }

    /// Calls of `retro_set_controller_port_device`, in order.
    fn device_calls(&self) -> Vec<String> {
        self.saved("mock-controllers.txt")
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// What the mock read on `port` during the last frame.
    fn port(&self, port: u32) -> String {
        let text = self.saved("mock-ports.txt");
        let prefix = format!("port={port} ");
        text.lines()
            .find(|l| l.starts_with(&prefix))
            .unwrap_or_else(|| panic!("no line for port {port}: {text:?}"))[prefix.len()..]
            .to_owned()
    }
}

/// Register byte of the mock's display (band, cell), from the RGBA frame (gray: R = value).
fn cell(emu: &Emulator, band: usize, cell: usize) -> u8 {
    let frame = emu.frame();
    let width = frame.width() as usize;
    frame.pixels()[((8 * band + 4) * width + 8 * cell + 4) * 4]
}

fn step(emu: &mut Emulator, input: &mut dyn InputBackend) {
    emu.run_frame(input, &mut CollectSink::default()).unwrap();
}

fn key(raw: u16) -> RetroKey {
    RetroKey::new(raw).unwrap()
}

#[test]
fn preset_machines_on_mock_core() {
    let lib = mock_core::build(Variant::Default);
    keyboard_by_both_ways(&lib);
    keyboard_on_port_2(&lib);
    refused_device(&lib);
    mouse_only_when_asked(&lib);
    start_without_game(&lib);
    writable_working_copy(&lib);
    set_protocol(&[]);
}

/// Three declared ports, the third one with a keyboard (fuse).
fn keyboard_by_both_ways(lib: &Path) {
    set_protocol(&[
        ("MOCK_CONTROLLERS", "1;1;1,3"),
        ("MOCK_KEYBOARD", "cb,poll"),
        ("MOCK_PORT_INPUT", "1"),
    ]);
    let env = Env::new();
    let mut emu = Emulator::load(lib, &env.rom(), env.options(Vec::new())).unwrap();
    assert_eq!(emu.controller_types(2).len(), 2);
    // Loading sets the first two ports only: the third keeps the core's own keyboard.
    assert_eq!(env.device_calls(), ["port=0 device=1", "port=1 device=1"]);

    let mut input = ScriptedInput::new().key(key(97), 0..1);
    step(&mut emu, &mut input);
    assert_eq!(cell(&emu, 0, 0), 1, "keyboard event");
    assert_eq!(cell(&emu, 0, 1), 97);
    for port in 0..3 {
        assert!(env.port(port).ends_with("keys=97"), "{}", env.port(port));
    }
    step(&mut emu, &mut input);
    assert_eq!(cell(&emu, 0, 0), 2, "release event");
    for port in 0..3 {
        assert!(env.port(port).ends_with("keys="), "{}", env.port(port));
    }

    emu.set_port_device(2, KEYBOARD).unwrap();
    let calls = env.device_calls();
    assert_eq!(calls.last().unwrap(), &format!("port=2 device={KEYBOARD}"));
    assert_eq!(calls.len(), 3);
}

/// ZX81: the keyboard goes to port 2 while port 1 stays a joypad.
fn keyboard_on_port_2(lib: &Path) {
    set_protocol(&[
        ("MOCK_CONTROLLERS", "1,259;1,259"),
        ("MOCK_PORT_INPUT", "1"),
    ]);
    let env = Env::new();
    let options = env.options(vec![(1, KEYBOARD_SUBCLASS)]);
    let mut emu = Emulator::load(lib, &env.rom(), options).unwrap();
    assert_eq!(
        env.device_calls(),
        ["port=0 device=1", "port=1 device=1", "port=1 device=259"]
    );
    let mut input = ScriptedInput::new()
        .press(0, JoypadButton::A, 0..1)
        .key(key(32), 0..1);
    step(&mut emu, &mut input);
    let pad = 1u32 << JoypadButton::A as u32;
    assert_eq!(env.port(0), format!("device={PAD} pad={pad} keys=32"));
    assert_eq!(
        env.port(1),
        format!("device={KEYBOARD_SUBCLASS} pad=0 keys=32 own=32")
    );
}

fn refused_device(lib: &Path) {
    set_protocol(&[("MOCK_CONTROLLERS", "1,259"), ("MOCK_PORT_INPUT", "1")]);
    let env = Env::new();
    let mut emu = Emulator::load(lib, &env.rom(), env.options(vec![(0, 515)])).unwrap();
    assert_eq!(env.device_calls(), ["port=0 device=1", "port=1 device=1"]);
    let mut input = ScriptedInput::new().press(0, JoypadButton::B, 0..1);
    step(&mut emu, &mut input);
    assert_eq!(env.port(0), format!("device={PAD} pad=1 keys="));
}

/// Mouse motion alone does not make the machine a mouse user: the core has to ask for it.
fn mouse_only_when_asked(lib: &Path) {
    let moving = || ScriptedInput::new().mouse(4, 4, MouseButton::Left.bit(), 0..2);
    for (vars, uses) in [
        (&[("MOCK_KEYBOARD", "poll")][..], false),
        (&[("MOCK_MOUSE", "1")][..], true),
    ] {
        set_protocol(vars);
        let env = Env::new();
        let mut emu = Emulator::load(lib, &env.rom(), env.options(Vec::new())).unwrap();
        let mut input = moving();
        step(&mut emu, &mut input);
        step(&mut emu, &mut input);
        assert_eq!(emu.uses_mouse(), uses, "{vars:?}");
    }
}

/// A machine from the menu (Spectrum): no content, its devices and the keyboard all the same.
fn start_without_game(lib: &Path) {
    set_protocol(&[
        ("MOCK_CONTROLLERS", "1,257"),
        ("MOCK_KEYBOARD", "cb"),
        ("MOCK_NO_GAME", "1"),
        ("MOCK_PORT_INPUT", "1"),
    ]);
    let env = Env::new();
    let mut emu =
        Emulator::load_content(lib, ContentSpec::NoGame, env.options(vec![(0, 257)])).unwrap();
    assert_eq!(
        env.device_calls(),
        ["port=0 device=1", "port=1 device=1", "port=0 device=257"]
    );
    let mut input = ScriptedInput::new().key(key(13), 0..1);
    step(&mut emu, &mut input);
    assert_eq!(cell(&emu, 0, 0), 1);
    assert_eq!(env.port(0), "device=257 pad=0 keys=13");
}

/// The core can write into a working copy even when the user's file is read-only, which stays as it was.
fn writable_working_copy(lib: &Path) {
    set_protocol(&[("MOCK_WRITE_CONTENT", "1")]);
    let env = Env::new();
    let disk = env.rom();
    fs::set_permissions(&disk, fs::Permissions::from_mode(0o444)).unwrap();
    let spec = ContentSpec::Media {
        set: MediaSet {
            name: "Game".into(),
            images: vec![disk.clone()],
            playlist: None,
            launch: None,
        },
        rules: MediaRules::new(MediaPolicy::WorkingCopy),
    };
    let mut emu = Emulator::load_content(lib, spec, env.options(Vec::new())).unwrap();
    step(&mut emu, &mut NullInput);
    let prepared = emu.prepared_media().unwrap().clone();
    let copy = prepared.work_dir.expect("working copy").join("Game.bin");
    drop(emu);
    assert_eq!(fs::read(&copy).unwrap(), b"rommock-wrote\n");
    assert_eq!(fs::read(&disk).unwrap(), b"rom");
    assert_eq!(
        fs::metadata(&disk).unwrap().permissions().mode() & 0o777,
        0o444
    );
}
