//! Added computers (design v8.6-clavier-souris §7.4) with their real cores: keys reach the machine, saves reach the
//! working copy, tapes start alone.
//!
//! Every program used here is built by the test: no file of any maker. The cores that need the player's own ROMs
//! (quasi88, fmsx, bluemsx, np2kai, geartowns, same_cdi, px68k) are only checked for their options; see
//! `docs/essais-ordinateurs-8.6.md` for what was tried by hand.
//!
//! `#[ignore]`: put the Linux or Windows cores of the libretro buildbot in `tests/cores/`, then
//! `cargo test -p emu-runtime --test added_machines_real -- --ignored --test-threads=1`. The `applewin` core of the
//! buildbot needs GLIBCXX 3.4.32: on an older system, run the test binary with a newer loader.
#![cfg(any(target_os = "linux", windows))]

#[path = "../../../tests/support/test_dir.rs"]
mod test_dir;

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use emu_libretro::{Core, CoreConfig};
use emu_runtime::{
    AddedRules, AudioSink, ContentSpec, Emulator, EmulatorOptions, MediaPolicy, MediaRules,
    MediaSet, MultiDisc, RetroKey, SaveScope, ScriptedInput, delete_work_folder,
};
use test_dir::TestDir;

const CORES_TOML: &str = include_str!("../../emu-assets/data/cores.toml");

/// One libretro core at a time in the process (ADR 0008).
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

fn core_path(name: &str) -> PathBuf {
    let suffix = std::env::consts::DLL_SUFFIX;
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("cores")
        .join(format!("{name}_libretro{suffix}"));
    assert!(path.is_file(), "missing core: {}", path.display());
    path
}

/// Counts the samples that are clearly not silence.
#[derive(Default)]
struct Loud(u64);

impl AudioSink for Loud {
    fn push_samples(&mut self, samples: &[i16]) {
        self.0 += samples.iter().filter(|s| s.unsigned_abs() > 200).count() as u64;
    }
}

struct Machine {
    emu: Emulator,
    sound: Loud,
}

#[derive(Default)]
struct Setup<'a> {
    options: &'a [(&'a str, &'a str)],
    ports: &'a [(u32, u32)],
    /// One save folder for each game (`save_scope = "game"`).
    game_saves: bool,
}

impl Machine {
    fn start(core: &str, content: ContentSpec, setup: &Setup<'_>, root: &Path) -> Self {
        fs::create_dir_all(root.join("system")).unwrap();
        let options = EmulatorOptions {
            system_dir: root.join("system"),
            save_dir: root.join("saves"),
            cache_dir: root.join("cache"),
            state_dir: root.join("states"),
            assets_dir: root.join("assets"),
            core_variables: setup
                .options
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            port_devices: setup.ports.to_vec(),
            core_save_scope: if setup.game_saves {
                SaveScope::Game
            } else {
                SaveScope::Core
            },
            ..EmulatorOptions::default()
        };
        let emu = Emulator::load_content(&core_path(core), content, options).unwrap();
        Self {
            emu,
            sound: Loud::default(),
        }
    }

    fn step(&mut self, input: &mut ScriptedInput, frames: u64) {
        for _ in 0..frames {
            self.emu.run_frame(input, &mut self.sound).unwrap();
        }
    }

    fn run(&mut self, frames: u64) {
        self.step(&mut ScriptedInput::new(), frames);
    }

    /// Types chords such as `a` or `lshift+1`, separated by spaces.
    fn type_keys(&mut self, chords: &str) {
        for chord in chords.split_whitespace() {
            let now = self.emu.frame_count();
            let mut input = ScriptedInput::new();
            for (i, name) in chord.split('+').enumerate() {
                let start = now + 2 * i as u64;
                input = input.key(RetroKey::from_name(name).unwrap(), start..start + 6);
            }
            self.step(&mut input, 16);
        }
    }

    fn screen(&self) -> Vec<u8> {
        self.emu.frame().pixels().to_vec()
    }

    fn is_red(&self, x: usize, y: usize) -> bool {
        let frame = self.emu.frame();
        let at = 4 * (y * frame.width() as usize + x);
        let p = &frame.pixels()[at..at + 3];
        u32::from(p[0]) > u32::from(p[1]) + 40 && u32::from(p[0]) > u32::from(p[2]) + 40
    }
}

/// `(core, options, ports)` of the machines that start without a game and need no file of the player.
type NoGame = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static [(u32, u32)],
);

const FUSE: NoGame = ("fuse", &[], &[(0, 257)]);
/// The built-in BASIC is only there to have a prompt that shows what is typed.
const ATARI: NoGame = ("atari800", &[("atari800_internalbasic", "enabled")], &[]);
const THOMSON: NoGame = ("theodore", &[("theodore_autorun", "enabled")], &[]);
const VIC20: NoGame = ("vice_xvic", &[], &[]);
const C128: NoGame = ("vice_x128", &[("vice_keyboard_keymap", "symbolic")], &[]);
const BBC: NoGame = (
    "b2",
    &[
        ("b2_model", "Master 128 (MOS 3.20)"),
        ("b2_autoboot", "true"),
    ],
    &[],
);

/// Screen after `chords`, typed once the machine has started.
fn screen_after((core, options, ports): NoGame, chords: &str, root: &Path) -> Vec<u8> {
    let setup = Setup {
        options,
        ports,
        ..Setup::default()
    };
    let mut machine = Machine::start(core, ContentSpec::NoGame, &setup, root);
    machine.run(300);
    machine.type_keys(chords);
    machine.run(120);
    machine.screen()
}

fn a_key_reaches(machine: NoGame) {
    let _lock = lock();
    let dir = TestDir::new();
    // The same number of frames on both sides: the blinking cursor is at the same point.
    let typed = screen_after(machine, "b", &dir.path().join("typed"));
    let idle = screen_after(machine, "f15", &dir.path().join("idle"));
    assert!(typed != idle, "{}: the key changes nothing", machine.0);
}

#[test]
#[ignore = "real core"]
fn a_key_reaches_the_spectrum() {
    a_key_reaches(FUSE);
}

#[test]
#[ignore = "real core"]
fn a_key_reaches_the_atari_800() {
    a_key_reaches(ATARI);
}

#[test]
#[ignore = "real core"]
fn a_key_reaches_the_thomson() {
    a_key_reaches(THOMSON);
}

#[test]
#[ignore = "real core"]
fn a_key_reaches_the_vic_20() {
    a_key_reaches(VIC20);
}

#[test]
#[ignore = "real core"]
fn a_key_reaches_the_commodore_128() {
    a_key_reaches(C128);
}

#[test]
#[ignore = "real core"]
fn a_key_reaches_the_bbc_micro() {
    a_key_reaches(BBC);
}

fn state_is_written_and_read((core, options, ports): NoGame) {
    let _lock = lock();
    let dir = TestDir::new();
    let setup = Setup {
        options,
        ports,
        ..Setup::default()
    };
    let mut machine = Machine::start(core, ContentSpec::NoGame, &setup, dir.path());
    machine.run(300);
    let state = machine.emu.serialize_state().unwrap();
    machine.run(10);
    machine.emu.unserialize_state(&state).unwrap();
}

/// `b2` is left out: it has no save state.
#[test]
#[ignore = "real core"]
fn states_of_the_machines_without_a_game_are_read_back() {
    for machine in [FUSE, ATARI, THOMSON, VIC20, C128] {
        state_is_written_and_read(machine);
    }
}

/// Quoted strings of a line of `cores.toml`.
fn quoted(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

/// `(core, key, value)` of every option named by the added machines; no value for a featured option.
fn named_options() -> Vec<(String, String, Option<String>)> {
    let mut found = Vec::new();
    for block in CORES_TOML.split("\n[[added_machines]]").skip(1) {
        let mut core = "";
        for line in block.lines() {
            let line = line.split('#').next().unwrap_or_default().trim();
            if line.starts_with("core ") {
                core = quoted(line)[0];
            } else if line.starts_with("options ") || line.starts_with("copy_options ") {
                let inside = line.split_once('{').unwrap().1.trim_end_matches('}');
                for pair in inside.split(", ") {
                    let (key, value) = pair.split_once('=').unwrap();
                    found.push((
                        core.to_owned(),
                        key.trim().to_owned(),
                        Some(quoted(value)[0].to_owned()),
                    ));
                }
            } else if line.starts_with("featured_options ") {
                for key in quoted(line) {
                    found.push((core.to_owned(), key.to_owned(), None));
                }
            }
        }
    }
    found
}

#[test]
#[ignore = "real core"]
fn every_option_of_the_added_machines_is_announced_by_its_core() {
    let _lock = lock();
    let dir = TestDir::new();
    let named = named_options();
    assert!(named.len() > 10, "cores.toml was not read: {named:?}");
    // px68k, unloaded without a game, writes its `sram.dat` in the current folder.
    let sram = Path::new(env!("CARGO_MANIFEST_DIR")).join("sram.dat");
    let had_sram = sram.exists();
    let mut missing = Vec::new();
    let mut loaded: Option<(String, Core)> = None;
    for (name, key, value) in named {
        if loaded.as_ref().is_none_or(|(n, _)| *n != name) {
            drop(loaded.take());
            let config = CoreConfig {
                system_dir: dir.path().to_path_buf(),
                save_dir: dir.path().to_path_buf(),
                assets_dir: dir.path().to_path_buf(),
                variables: Vec::new(),
                provide_vfs: true,
                copy_dir: Some(dir.path().join("copies")),
                fastforward_override: false,
                variable_state_size: false,
            };
            let core = Core::load(&core_path(&name), config).unwrap();
            loaded = Some((name.clone(), core));
        }
        let (_, core) = loaded.as_mut().unwrap();
        let announced = core.options().into_iter().any(|o| {
            o.key == key
                && value
                    .as_ref()
                    .is_none_or(|v| o.values.iter().any(|x| x.value == *v))
        });
        if !announced {
            missing.push(format!("{name}: {key} = {value:?}"));
        }
    }
    drop(loaded);
    if !had_sram {
        let _ = fs::remove_file(&sram);
    }
    assert!(missing.is_empty(), "{missing:#?}");
}

/// A `.p` of the ZX81 holding `program` (BASIC lines) and an empty screen; `run`: offset of the line run at load.
fn zx81_file(program: &[u8], run: Option<u16>) -> Vec<u8> {
    let display = 16509 + u16::try_from(program.len()).unwrap();
    let mut screen = vec![0x76u8];
    for _ in 0..24 {
        screen.extend([0; 32]);
        screen.push(0x76);
    }
    let vars = display + u16::try_from(screen.len()).unwrap();
    let end_line = vars + 1;
    // System variables, saved from address 16393.
    let mut file = vec![0u8; 116];
    let mut word = |address: u16, value: u16| {
        let at = usize::from(address - 16393);
        file[at..at + 2].copy_from_slice(&value.to_le_bytes());
    };
    word(16396, display);
    word(16398, display + 1);
    word(16400, vars);
    word(16404, end_line);
    word(16406, end_line + 4);
    word(16410, end_line + 5);
    word(16412, end_line + 5);
    word(16415, 16477);
    word(16421, 0xFFFF);
    word(16425, run.map_or(display, |offset| 16509 + offset));
    word(16432, 0x0C8D);
    word(16436, 0xF424);
    for (address, value) in [
        (16418u16, 2u8),
        (16423, 0xFF),
        (16424, 55),
        (16440, 188),
        (16441, 33),
        (16442, 24),
        (16443, 0x40),
        (16476, 0x76),
    ] {
        file[usize::from(address - 16393)] = value;
    }
    file.extend_from_slice(program);
    file.extend(screen);
    file.push(0x80);
    file
}

fn zx81_line(number: u16, body: &[u8]) -> Vec<u8> {
    let mut line = number.to_be_bytes().to_vec();
    line.extend(u16::try_from(body.len() + 1).unwrap().to_le_bytes());
    line.extend_from_slice(body);
    line.push(0x76);
    line
}

fn zx81_screen(ports: &[(u32, u32)], chords: &str, root: &Path) -> Vec<u8> {
    fs::create_dir_all(root).unwrap();
    let file = root.join("empty.p");
    fs::write(&file, zx81_file(&[], None)).unwrap();
    let setup = Setup {
        options: &[("81_sound", "auto")],
        ports,
        ..Setup::default()
    };
    let mut machine = Machine::start("81", ContentSpec::File(file), &setup, root);
    machine.run(300);
    machine.type_keys(chords);
    machine.run(60);
    machine.screen()
}

#[test]
#[ignore = "real core"]
fn the_zx81_keyboard_answers_through_port_2_only() {
    let _lock = lock();
    let dir = TestDir::new();
    let keyboard = [(1, 259)];
    let typed = zx81_screen(&keyboard, "p", &dir.path().join("a"));
    let idle = zx81_screen(&keyboard, "f15", &dir.path().join("b"));
    assert!(
        typed != idle,
        "the key changes nothing with the keyboard on port 2"
    );
    let typed = zx81_screen(&[], "p", &dir.path().join("c"));
    let idle = zx81_screen(&[], "f15", &dir.path().join("d"));
    assert!(
        typed == idle,
        "the key is read without the keyboard on port 2"
    );
}

/// Loud samples of a program that plays a tone on the sound chip: through memory (Quicksilva) or ports (Zon X).
fn zx81_tone(option: &str, quicksilva: bool, root: &Path) -> u64 {
    // RAND USR VAL "16514"; line 1 is a REM that holds the machine code.
    let mut code = vec![0xEA];
    for (register, value) in [(7, 0x3E), (0, 0x80), (1, 0x01), (8, 0x0F)] {
        if quicksilva {
            code.extend([
                0x3E, register, 0x32, 0xFF, 0x7F, 0x3E, value, 0x32, 0xFE, 0x7F,
            ]);
        } else {
            code.extend([0x3E, register, 0xD3, 0xCF, 0x3E, value, 0xD3, 0x0F]);
        }
    }
    code.extend([0x18, 0xFE]);
    let rem = zx81_line(1, &code);
    let usr = [0xF9, 0xD4, 0xC5, 0x0B, 0x1D, 0x22, 0x21, 0x1D, 0x20, 0x0B];
    let mut program = rem.clone();
    program.extend(zx81_line(2, &usr));
    fs::create_dir_all(root).unwrap();
    let file = root.join("tone.p");
    let at = u16::try_from(rem.len()).unwrap();
    fs::write(&file, zx81_file(&program, Some(at))).unwrap();
    let options = [("81_sound", option)];
    let setup = Setup {
        options: &options,
        ports: &[],
        ..Setup::default()
    };
    let mut machine = Machine::start("81", ContentSpec::File(file), &setup, root);
    machine.run(300);
    machine.sound.0 = 0;
    machine.run(200);
    machine.sound.0
}

/// `auto`, the value of the data, is the Quicksilva board: a program made for the Zon X stays silent with it.
#[test]
#[ignore = "real core"]
fn the_zx81_sound_set_to_auto_plays_a_quicksilva_tone() {
    let _lock = lock();
    let dir = TestDir::new();
    let at = |name: &str| dir.path().join(name);
    assert!(zx81_tone("auto", true, &at("a")) > 1000);
    assert!(zx81_tone("none", true, &at("b")) == 0);
    assert!(zx81_tone("Zon X-81", false, &at("c")) > 1000);
    assert!(zx81_tone("auto", false, &at("d")) == 0);
}

/// A BASIC tape that runs `10 BORDER 2` as soon as it is loaded.
fn spectrum_tape() -> Vec<u8> {
    let line = [0, 10, 9, 0, 0xE7, b'2', 0x0E, 0, 0, 2, 0, 0, 0x0D];
    let length = u16::try_from(line.len()).unwrap().to_le_bytes();
    let mut header = vec![0x00, 0];
    header.extend_from_slice(b"QA        ");
    header.extend(length);
    header.extend(10u16.to_le_bytes());
    header.extend(length);
    let mut data = vec![0xFF];
    data.extend(line);
    let mut tape = Vec::new();
    for mut block in [header, data] {
        block.push(block.iter().fold(0, |x, b| x ^ b));
        tape.extend(u16::try_from(block.len()).unwrap().to_le_bytes());
        tape.extend(block);
    }
    tape
}

#[test]
#[ignore = "real core"]
fn a_spectrum_tape_starts_without_typing() {
    let _lock = lock();
    let dir = TestDir::new();
    let tape = dir.path().join("qa.tap");
    fs::write(&tape, spectrum_tape()).unwrap();
    let setup = Setup {
        options: FUSE.1,
        ports: FUSE.2,
        ..Setup::default()
    };
    let mut machine = Machine::start("fuse", ContentSpec::File(tape), &setup, dir.path());
    machine.run(900);
    assert!(machine.is_red(2, 2), "the program of the tape did not run");
}

/// An Atari cassette whose only boot record turns the background red.
fn atari_cassette() -> Vec<u8> {
    fn chunk(kind: &str, data: &[u8], aux: u16) -> Vec<u8> {
        let mut chunk = kind.as_bytes().to_vec();
        chunk.extend(u16::try_from(data.len()).unwrap().to_le_bytes());
        chunk.extend(aux.to_le_bytes());
        chunk.extend_from_slice(data);
        chunk
    }
    fn record(control: u8, data: &[u8]) -> Vec<u8> {
        let mut record = vec![0x55, 0x55, control];
        record.extend_from_slice(data);
        record.resize(131, 0);
        let sum = record.iter().fold(0u32, |sum, byte| {
            let sum = sum + u32::from(*byte);
            (sum & 0xFF) + (sum >> 8)
        });
        record.push(u8::try_from(sum).unwrap());
        record
    }
    // The first record follows the usual leader of 20 s. Header (one record at $0700, init $0700), then: LDA #$46; STA COLOR4; STA COLOR2; JMP to itself.
    let boot = [
        0x00, 0x01, 0x00, 0x07, 0x00, 0x07, 0xA9, 0x46, 0x8D, 0xC8, 0x02, 0x8D, 0xC6, 0x02, 0x4C,
        0x0E, 0x07,
    ];
    let mut tape = chunk("FUJI", &[], 0);
    tape.extend(chunk("baud", &[], 600));
    tape.extend(chunk("data", &record(0xFC, &boot), 20_000));
    tape.extend(chunk("data", &record(0xFE, &[]), 250));
    tape
}

/// `rom`: the player's own `ATARIXL.ROM`; without it, the core uses its built-in AltirraOS.
fn atari_tape_starts(options: &[(&str, &str)], rom: Option<&Path>) {
    let _lock = lock();
    let dir = TestDir::new();
    if let Some(rom) = rom {
        fs::create_dir_all(dir.path().join("system")).unwrap();
        fs::copy(rom, dir.path().join("system/ATARIXL.ROM")).unwrap();
    }
    let tape = dir.path().join("boot.cas");
    fs::write(&tape, atari_cassette()).unwrap();
    let setup = Setup {
        options,
        ports: &[],
        ..Setup::default()
    };
    let mut machine = Machine::start("atari800", ContentSpec::File(tape), &setup, dir.path());
    machine.run(5200);
    assert!(
        machine.is_red(160, 120),
        "the program of the cassette did not run"
    );
}

/// Known limit: with the built-in AltirraOS, no cassette starts while `atari800_sioaccel` keeps its default (enabled).
#[test]
#[ignore = "real core"]
fn an_atari_cassette_starts_without_a_system_rom_when_sioaccel_is_disabled() {
    atari_tape_starts(&[("atari800_sioaccel", "disabled")], None);
}

/// Not run without `EMU_ATARIXL_ROM`, the path of the player's own ROM: never copy it to another machine.
#[test]
#[ignore = "real core and ROM of the player"]
fn an_atari_cassette_starts_without_typing_with_the_settings_of_the_data() {
    let Some(rom) = std::env::var_os("EMU_ATARIXL_ROM").map(PathBuf::from) else {
        eprintln!("not run: EMU_ATARIXL_ROM is not set");
        return;
    };
    atari_tape_starts(&[], Some(&rom));
}

/// The user interface sends the right Shift for both Shift keys, because the core ignores the left one.
#[test]
#[ignore = "real core"]
fn only_the_right_shift_of_the_atari_800_shifts() {
    let _lock = lock();
    let dir = TestDir::new();
    let plain = screen_after(ATARI, "2", &dir.path().join("a"));
    let left = screen_after(ATARI, "lshift+2", &dir.path().join("b"));
    let right = screen_after(ATARI, "rshift+2", &dir.path().join("c"));
    assert!(right != plain, "the right Shift does nothing");
    assert!(
        left == plain,
        "the left Shift now shifts: see the layout of the atari800"
    );
}

/// A disk added to the library, played from its working copy.
fn working_copy(disk: &Path) -> ContentSpec {
    let extension = disk.extension().unwrap().to_str().unwrap().to_owned();
    let set = MediaSet {
        name: disk.file_stem().unwrap().to_str().unwrap().to_owned(),
        images: vec![disk.to_path_buf()],
        playlist: None,
        launch: None,
    };
    let rules = MediaRules {
        multi_disc: MultiDisc::One { index: 0 },
        added: Some(AddedRules {
            extensions: vec![extension.clone()],
            disk_images: vec![extension],
        }),
        ..MediaRules::new(MediaPolicy::WorkingCopy)
    };
    ContentSpec::Media { set, rules }
}

/// Every file under `dir` whose extension is `extension`.
fn files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files(&path, extension));
        } else if path.extension().is_some_and(|e| e == extension) {
            found.push(path);
        }
    }
    found
}

/// Formats the disk, saves a BASIC line, then starts again and loads it. Returns the screen after the list.
fn thomson_save_and_load(disk: &Path, options: &[(&str, &str)], root: &Path) -> Vec<u8> {
    let setup = Setup {
        options,
        ports: &[],
        ..Setup::default()
    };
    let mut machine = Machine::start("theodore", working_copy(disk), &setup, root);
    machine.run(900);
    // AZERTY keyboard, named by the position of the keys: q is A, a is Q.
    machine.type_keys("d s k i n i lshift+0 return");
    machine.run(2500);
    machine.type_keys("lshift+1 lshift+0 space p r i n t space lshift+5 return");
    machine.type_keys("s q v e 3 a q 3 return");
    machine.run(900);
    drop(machine);
    let mut machine = Machine::start("theodore", working_copy(disk), &setup, root);
    machine.run(900);
    machine.type_keys("l o q d 3 a q 3 return");
    machine.run(500);
    machine.type_keys("l i s t return");
    machine.run(100);
    machine.screen()
}

#[test]
#[ignore = "real core"]
fn a_thomson_save_is_found_again_and_the_original_is_untouched() {
    let _lock = lock();
    let dir = TestDir::new();
    let disk = dir.path().join("blank.fd");
    let blank = vec![0; 327_680];
    fs::write(&disk, &blank).unwrap();
    let lifted = [
        ("theodore_autorun", "enabled"),
        ("theodore_floppy_write_protect", "disabled"),
    ];
    let saved = thomson_save_and_load(&disk, &lifted, &dir.path().join("lifted"));
    let protected = thomson_save_and_load(&disk, &lifted[..1], &dir.path().join("protected"));
    assert!(saved != protected, "the line is not listed again");
    let copies = files(&dir.path().join("lifted/saves"), "fd");
    assert!(
        copies.iter().any(|c| fs::read(c).unwrap() != blank),
        "nothing written"
    );
    for copy in files(&dir.path().join("protected/saves"), "fd") {
        assert_eq!(fs::read(copy).unwrap(), blank, "written while protected");
    }
    assert_eq!(fs::read(&disk).unwrap(), blank);
}

/// Where the sector written by [`apple_disk`] lies in a `.dsk` (physical sector 1 of track 0).
const APPLE_SECTOR: usize = 0x700;

/// A bootable disk of 140 KiB whose boot sector overwrites another sector of track 0 with zeros.
fn apple_disk() -> Vec<u8> {
    // 6502 code at $0801, X = slot * 16. Waits for the address field of physical sector 1, then writes a data field
    // of 343 nibbles $96, which decodes to 256 zeros.
    const BOOT: &[u8] = &[
        0x8E, 0x00, 0x03, 0xBD, 0x8E, 0xC0, 0xBD, 0x8C, 0xC0, 0x10, 0xFB, 0xC9, 0xD5, 0xD0, 0xF7,
        0xBD, 0x8C, 0xC0, 0x10, 0xFB, 0xC9, 0xAA, 0xD0, 0xF3, 0xBD, 0x8C, 0xC0, 0x10, 0xFB, 0xC9,
        0x96, 0xD0, 0xEA, 0xA0, 0x04, 0xBD, 0x8C, 0xC0, 0x10, 0xFB, 0x88, 0xD0, 0xF8, 0xBD, 0x8C,
        0xC0, 0x10, 0xFB, 0x38, 0x2A, 0x85, 0x00, 0xBD, 0x8C, 0xC0, 0x10, 0xFB, 0x25, 0x00, 0xC9,
        0x01, 0xD0, 0xC7, 0xA0, 0x05, 0xBD, 0x8C, 0xC0, 0x10, 0xFB, 0x88, 0xD0, 0xF8, 0xBD, 0x8D,
        0xC0, 0xBD, 0x8E, 0xC0, 0x30, 0x5D, 0xA9, 0xFF, 0x9D, 0x8F, 0xC0, 0x1D, 0x8C, 0xC0, 0xA9,
        0xFF, 0x20, 0xBD, 0x08, 0xA9, 0xFF, 0x20, 0xBD, 0x08, 0xA9, 0xFF, 0x20, 0xBD, 0x08, 0xA9,
        0xFF, 0x20, 0xBD, 0x08, 0xA9, 0xD5, 0x20, 0xBD, 0x08, 0xA9, 0xAA, 0x20, 0xBD, 0x08, 0xA9,
        0xAD, 0x20, 0xBD, 0x08, 0xA0, 0x00, 0xA9, 0x96, 0x20, 0xBD, 0x08, 0x88, 0xD0, 0xF8, 0xA0,
        0x57, 0xA9, 0x96, 0x20, 0xBD, 0x08, 0x88, 0xD0, 0xF8, 0xA9, 0xDE, 0x20, 0xBD, 0x08, 0xA9,
        0xAA, 0x20, 0xBD, 0x08, 0xA9, 0xEB, 0x20, 0xBD, 0x08, 0xA9, 0xFF, 0x20, 0xBD, 0x08, 0xBD,
        0x8E, 0xC0, 0xBD, 0x8C, 0xC0, 0xA9, 0xD7, 0xD0, 0x05, 0xBD, 0x8E, 0xC0, 0xA9, 0xD0, 0x8D,
        0x00, 0x04, 0xBD, 0x88, 0xC0, 0x4C, 0xBA, 0x08, 0x9D, 0x8D, 0xC0, 0x1D, 0x8C, 0xC0, 0x60,
    ];
    let mut disk = vec![0; 143_360];
    disk[0] = 1;
    disk[1..=BOOT.len()].copy_from_slice(BOOT);
    disk[APPLE_SECTOR..APPLE_SECTOR + 256].fill(0xAA);
    disk
}

/// The root of a test, as the application names its folders: under Windows, never the canonical `\\?\C:\...`.
fn app_root(dir: &TestDir) -> &Path {
    if cfg!(windows) {
        dir.uncanonical_path()
    } else {
        dir.path()
    }
}

fn apple_play(disk: &Path, root: &Path) {
    let setup = Setup {
        options: &[("applewin_floppy_write_protect", "disabled")],
        ports: &[],
        ..Setup::default()
    };
    let mut machine = Machine::start("applewin", working_copy(disk), &setup, root);
    machine.run(900);
}

/// Disk images under `saves` that hold what the game wrote.
fn apple_saves(saves: &Path) -> Vec<PathBuf> {
    files(saves, "dsk")
        .into_iter()
        .filter(|path| fs::read(path).unwrap()[APPLE_SECTOR..APPLE_SECTOR + 256] == [0; 256])
        .collect()
}

#[test]
#[ignore = "real core"]
fn an_apple_ii_save_is_kept_and_the_original_is_untouched() {
    let _lock = lock();
    let dir = TestDir::new();
    let root = app_root(&dir);
    let disk = root.join("qa.dsk");
    fs::write(&disk, apple_disk()).unwrap();
    apple_play(&disk, root);
    let first = apple_saves(&root.join("saves"));
    assert_eq!(first.len(), 1, "{first:?}");
    apple_play(&disk, root);
    assert_eq!(apple_saves(&root.join("saves")), first);
    assert_eq!(fs::read(&disk).unwrap(), apple_disk());
}

/// « Supprimer la copie de travail » removes the save, although `applewin` writes to a second copy that it makes itself
/// in the save folder of the core, outside the folder of the working copies.
#[test]
#[ignore = "real core"]
fn deleting_the_working_copy_removes_the_apple_ii_save() {
    let _lock = lock();
    let dir = TestDir::new();
    let root = app_root(&dir);
    let disk = root.join("qa.dsk");
    fs::write(&disk, apple_disk()).unwrap();
    apple_play(&disk, root);
    let saves = root.join("saves");
    let work = files(&saves, "dsk")
        .into_iter()
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .find(|p| p.extension().is_some_and(|e| e == "disks"))
        .unwrap();
    let core_saves = work.parent().unwrap();
    assert!(delete_work_folder(core_saves, &work, &["qa.dsk".to_owned()]).unwrap());
    let left = apple_saves(&saves);
    assert!(left.is_empty(), "the save is still there: {left:?}");
}

/// Where each disk of [`apple_three`] holds its number, far from the boot and from what the game writes.
const APPLE_MARK: usize = 0x1000;

fn apple_name(number: u8) -> String {
    format!("Game (1989)(Disk {number} of 3)[cr X].dsk")
}

fn apple_three(number: u8) -> Vec<u8> {
    let mut disk = apple_disk();
    disk[APPLE_MARK] = number;
    disk
}

fn apple_zip() -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for number in 1..=3 {
        writer
            .start_file(apple_name(number), zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&apple_three(number)).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// The game in three floppies out of one `.zip`, as the application loads it: a generated list of working copies.
#[test]
#[ignore = "real core"]
fn apple_ii_reads_three_floppies_of_a_zip_and_keeps_the_save() {
    let _lock = lock();
    let dir = TestDir::new();
    let root = app_root(&dir).join("my games");
    fs::create_dir_all(&root).unwrap();
    let name = "Game (1989)[cr X]";
    let zip = root.join(format!("{name}.zip"));
    fs::write(&zip, apple_zip()).unwrap();
    let setup = Setup {
        options: &[("applewin_floppy_write_protect", "disabled")],
        ports: &[],
        ..Setup::default()
    };
    let play = || {
        let extensions = vec!["dsk".to_owned()];
        let rules = MediaRules {
            added: Some(AddedRules {
                extensions: extensions.clone(),
                disk_images: extensions,
            }),
            ..MediaRules::new(MediaPolicy::WorkingCopy)
        };
        let set = MediaSet {
            name: name.to_owned(),
            images: vec![zip.clone()],
            playlist: None,
            launch: None,
        };
        Machine::start("applewin", ContentSpec::Media { set, rules }, &setup, &root)
    };
    let saves = root.join("saves");
    // Folder of the working copies, and the one of the core around it.
    let folders = || {
        let work = files(&saves, "dsk")
            .into_iter()
            .filter_map(|p| p.parent().map(Path::to_path_buf))
            .find(|p| p.extension().is_some_and(|e| e == "disks"))
            .unwrap();
        (work.parent().unwrap().to_path_buf(), work)
    };
    // (number, written by the game) of the copies the core made, in its save folder.
    let own = || {
        let (core_saves, _) = folders();
        let mut found: Vec<(u8, bool)> = fs::read_dir(core_saves)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "dsk"))
            .map(|p| apple_content(&p))
            .collect();
        found.sort_unstable();
        found
    };
    let copies = || {
        let (_, work) = folders();
        [1, 2, 3].map(|n| apple_content(&work.join(apple_name(n))))
    };

    let mut machine = play();
    let slots = machine.emu.disks().expect("disk control").slots().len();
    assert_eq!(slots, 3);
    machine.run(900);
    machine
        .emu
        .set_option("applewin_disk_control_drive", "Drive 2")
        .unwrap();
    let mut disks = machine.emu.disks().unwrap();
    disks.insert(2).unwrap();
    assert_eq!(disks.current(), Some(2));
    machine.run(60);
    assert_eq!(own(), [(1, true), (3, false)]);
    drop(machine);
    let saved = [(1, true), (2, false), (3, false)];
    assert_eq!(copies(), saved);

    // Started again: the core is given what was saved, before the game writes anything.
    let machine = play();
    assert_eq!(own(), [(1, true)]);
    drop(machine);
    assert_eq!(copies(), saved);
    assert_eq!(fs::read(&zip).unwrap(), apple_zip());

    let (core_saves, work) = folders();
    assert!(delete_work_folder(&core_saves, &work, &[]).unwrap());
    let left = apple_saves(&saves);
    assert!(left.is_empty(), "the save is still there: {left:?}");
    let machine = play();
    assert_eq!(own(), [(1, false)]);
    drop(machine);
}

/// (number of the disk, whether the game wrote on it).
fn apple_content(path: &Path) -> (u8, bool) {
    let disk = fs::read(path).unwrap();
    let written = disk[APPLE_SECTOR..APPLE_SECTOR + 256] == [0; 256];
    (disk[APPLE_MARK], written)
}

/// A Z80 program in place of the MSX BIOS: it writes 512 bytes `Q` to sector 2 of the disk through the WD2793.
fn msx_rom_that_writes() -> Vec<u8> {
    let code: &[u8] = &[
        0xF3, // di
        0x3E, 0x82, 0xD3, 0xAB, // the slot register is an output
        0x3E, 0x08, 0xD3, 0xA8, // page 1 = slot 2, the disk controller
        0x3E, 0x80, 0x32, 0xFD, 0x7F, // motor on, drive A
        0xAF, 0x32, 0xFC, 0x7F, // side 0
        0x32, 0xF9, 0x7F, // track 0
        0x3E, 0x02, 0x32, 0xFA, 0x7F, // sector 2
        0x3E, 0xA0, 0x32, 0xF8, 0x7F, // write sector
        0x01, 0x00, 0x02, // ld bc,512
        0x3A, 0xFF, 0x7F, // wait: ld a,(irq and data request)
        0xE6, 0x80, // and $80: 0 when a byte is asked
        0x20, 0xF9, // jr nz,wait
        0x3E, 0x51, 0x32, 0xFB, 0x7F, // one byte
        0x0B, 0x78, 0xB1, // dec bc; ld a,b; or c
        0x20, 0xEF, // jr nz,wait
        0x18, 0xFE, // done
    ];
    let mut rom = vec![0; 16 * 1024];
    rom[..code.len()].copy_from_slice(code);
    rom
}

/// An MSX2 with that program as BIOS a disk controller in slot 2 and 64 KiB of RAM in slot 3, under the name the core picks by itself for a disk.
fn write_msx_machine(system: &Path) {
    let machine = system.join("Machines/MSX2+");
    fs::create_dir_all(&machine).unwrap();
    fs::write(
        machine.join("config.ini"),
        "[Video]\nversion=V9938\nvram size=128kB\n\n[CMOS]\nEnable CMOS=1\nBattery Backed=1\n\n\
         [Subslotted Slots]\nslot 0=0\nslot 1=0\nslot 2=0\nslot 3=0\n\n\
         [External Slots]\nslot A=1 0\nslot B=1 0\n\n[FDC]\nCount=2\n[CPU]\nZ80 Frequency=3579545Hz\n\
         [Board]\ntype=MSX\n[Slots]\n\
         0 0 0 2 20 \"Machines/MSX2+/main.rom\" \"\"\n\
         2 0 2 2 65 \"Machines/MSX2+/disk.rom\" \"\"\n\
         3 0 0 8 22 \"\" \"\"\n",
    )
    .unwrap();
    fs::write(machine.join("main.rom"), msx_rom_that_writes()).unwrap();
    fs::write(machine.join("disk.rom"), vec![0; 16 * 1024]).unwrap();
}

/// « Supprimer la copie de travail » also removes the `.sav` where bluemsx keeps what was written.
#[test]
#[ignore = "real core"]
fn deleting_the_working_copy_removes_the_bluemsx_save() {
    let _lock = lock();
    let dir = TestDir::new();
    let disk = dir.path().join("qa.dsk");
    // A 720 KiB disk with the BIOS parameter block of MSX-DOS.
    let mut blank = vec![0; 737_280];
    blank[..22]
        .copy_from_slice(b"\xEB\xFE\x90QATEST  \x00\x02\x02\x01\x00\x02\x70\x00\xA0\x05\xF9");
    blank[22] = 3;
    blank[24] = 9;
    blank[26] = 2;
    fs::write(&disk, &blank).unwrap();
    write_msx_machine(&dir.path().join("system"));
    let setup = Setup {
        game_saves: true,
        ..Setup::default()
    };
    let saves = dir.path().join("saves");
    let play = || {
        let mut machine = Machine::start("bluemsx", working_copy(&disk), &setup, dir.path());
        machine.run(300);
    };
    play();
    let kept = files(&saves, "sav");
    assert_eq!(kept.len(), 1, "nothing was written: {kept:?}");
    let save = fs::read(&kept[0]).unwrap();
    assert!(
        save.windows(512).any(|w| w == [b'Q'; 512]),
        "{}",
        save.len()
    );
    play();
    assert_eq!(files(&saves, "sav"), kept);
    assert_eq!(fs::read(&disk).unwrap(), blank);
    let work = files(&saves, "dsk")
        .into_iter()
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .find(|p| p.extension().is_some_and(|e| e == "disks"))
        .unwrap();
    assert_eq!(fs::read(work.join("qa.dsk")).unwrap(), blank);
    let core_saves = work.parent().unwrap();
    assert!(delete_work_folder(core_saves, &work, &["qa.dsk".to_owned()]).unwrap());
    let left = files(&saves, "sav");
    assert!(left.is_empty(), "the save is still there: {left:?}");
}
